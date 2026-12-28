use super::sections::{Rotations, Sections};
use super::{Transform, Transforms};
use crate::bits;
use crate::lanes::{best, Lanes, Unpack, Work};
use crate::packed::{dot, normalized, with_w, Four, Pack, Range};
use crate::timeline::{Recent, Span, Timeline};

/// Decodes poses of one clip.
#[derive(Debug)]
pub struct Player<'c, 'a> {
    clip: &'c Transforms<'a>,
    /// How the tracks are packed in the segment decoded last.
    packs: Vec<Pack<3>>,
    segment: Option<u32>,
    /// Whether any track there is whole floats.
    has_raw: bool,
    recent: Recent<Four>,
}

impl<'c, 'a> Player<'c, 'a> {
    pub(super) fn new(clip: &'c Transforms<'a>) -> Self {
        let fours = clip.sections.fours();
        Self { clip, packs: vec![Pack::default(); fours], segment: None, has_raw: false, recent: Recent::new(fours) }
    }

    /// The pose at a time in seconds, blended from the samples around it. A time outside the clip gives the nearest
    /// one inside.
    ///
    /// # Panics
    ///
    /// If `out` does not hold as many transforms as the clip has tracks.
    pub fn pose(&mut self, time: f32, out: &mut [Transform]) {
        out.copy_from_slice(&self.clip.still);
        if let Some(timeline) = &self.clip.timeline {
            self.place(timeline, &timeline.at(time), out);
        }
    }

    /// The pose of one sample. One past the last gives the last.
    ///
    /// # Panics
    ///
    /// If `out` does not hold as many transforms as the clip has tracks.
    pub fn sample(&mut self, sample: usize, out: &mut [Transform]) {
        out.copy_from_slice(&self.clip.still);
        if let Some(timeline) = &self.clip.timeline {
            self.place(timeline, &timeline.sample(sample), out);
        }
    }

    fn place(&mut self, timeline: &Timeline, span: &Span, out: &mut [Transform]) {
        let Self { clip, packs, segment, has_raw, recent } = self;
        let [first, second] = recent.load(span, |key, values| {
            if *segment != Some(key.segment) {
                clip.sections.packs(timeline, key.segment as usize, clip.header.version.raw_mark(), packs);
                *has_raw = packs.iter().any(|pack| pack.raw != 0);
                *segment = Some(key.segment);
            }
            let (stream, from) = timeline.stream(key);
            best(Decode { sections: &clip.sections, ranges: &clip.ranges, packs, stream, from, out: &mut *values });
            if *has_raw {
                decode_raw(&clip.sections, packs, stream, from, values);
            }
        });

        best(Blend { clip, first, second, alpha: span.alpha, out });
    }
}

/// Decode every moving track of one sample.
struct Decode<'a> {
    sections: &'a Sections,
    ranges: &'a [Range<3>],
    packs: &'a [Pack<3>],
    stream: &'a [u8],
    from: usize,
    out: &'a mut [Four],
}

impl Work for Decode<'_> {
    #[inline(always)]
    fn run<U: Unpack>(self) {
        let Self { sections, ranges, packs, stream, from, out } = self;
        let rotations = sections.parts[0].fours();
        let (rotated, moved) = out.split_at_mut(rotations);
        let tracks = packs.iter().zip(ranges);
        for ((pack, range), out) in tracks.clone().zip(rotated) {
            *out = with_w(pack.unpack::<U>(range, stream, from));
        }
        for ((pack, range), out) in tracks.skip(rotations).zip(moved) {
            let [x, y, z] = pack.unpack::<U>(range, stream, from);
            *out = [x, y, z, Lanes::default()];
        }
    }
}

/// The tracks that are whole floats, which are rare unless a clip has no others.
fn decode_raw(sections: &Sections, packs: &[Pack<3>], stream: &[u8], from: usize, out: &mut [Four]) {
    let rotations = sections.parts[0].fours();
    for (n, (pack, out)) in packs.iter().zip(out).enumerate().filter(|(_, (pack, _))| pack.raw != 0) {
        pack.place_raw(stream, from, out);
        if n < rotations {
            let [x, y, z, w] = with_w([out[0], out[1], out[2]]);
            let whole = sections.rotations == Rotations::Whole;
            *out = [x, y, z, if whole { Lanes(pack.at.map(|at| bits::raw::<1>(stream, from + at as usize + 96)[0])) } else { w }];
        }
    }
}

/// Place every moving track between two samples.
struct Blend<'a> {
    clip: &'a Transforms<'a>,
    first: &'a [Four],
    second: &'a [Four],
    alpha: f32,
    out: &'a mut [Transform],
}

impl Work for Blend<'_> {
    #[inline(always)]
    fn run<U: Unpack>(self) {
        let Self { clip, first, second, alpha, out } = self;
        let [rotations, translations, _] = clip.sections.parts;
        let (rotated, moved) = clip.moving.split_at(rotations.tracks);
        let (moved, scaled) = moved.split_at(translations.tracks);
        let still = alpha == 0.0;
        let alpha = Lanes::splat(alpha);
        let mut fours = first.iter().zip(second);
        for (tracks, (first, second)) in rotated.chunks(4).zip(fours.by_ref()) {
            let four = if still { *first } else { between_rotations(first, second, alpha) };
            for (track, rotation) in tracks.iter().zip(Lanes::transposed(normalized(four))) {
                out[*track as usize].rotation = rotation;
            }
        }
        let mut vectors = |tracks: &[u32], part: fn(&mut Transform) -> &mut [f32; 3]| {
            for (tracks, (first, second)) in tracks.chunks(4).zip(fours.by_ref()) {
                let four = if still { *first } else { std::array::from_fn(|n| first[n].lerp(second[n], alpha)) };
                for (track, [x, y, z, _]) in tracks.iter().zip(Lanes::transposed(four)) {
                    *part(&mut out[*track as usize]) = [x, y, z];
                }
            }
        };
        vectors(moved, |transform| &mut transform.translation);
        vectors(scaled, |transform| &mut transform.scale);
    }
}

/// The straight line between two rotations, the shorter way around, and not yet of unit length.
#[inline(always)]
fn between_rotations(from: &Four, to: &Four, alpha: Lanes) -> Four {
    let side = dot(from, to);
    std::array::from_fn(|n| from[n].lerp(to[n].flipped_by(side), alpha))
}
