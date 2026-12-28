use super::sections::Rotations;
use super::{Transform, Transforms};
use crate::bits;
use crate::lanes::Lanes;
use crate::packed::{dot, normalized, with_w, Four, Pack};
use crate::timeline::{Key, Recent, Span, Timeline};

/// Decodes poses of one clip.
#[derive(Debug)]
pub struct Player<'c, 'a> {
    clip: &'c Transforms<'a>,
    /// How the tracks are packed in the segment decoded last.
    packs: Vec<Pack<3>>,
    segment: Option<u32>,
    recent: Recent<Four>,
}

impl<'c, 'a> Player<'c, 'a> {
    pub(super) fn new(clip: &'c Transforms<'a>) -> Self {
        let fours = clip.sections.fours();
        Self { clip, packs: vec![Pack::default(); fours], segment: None, recent: Recent::new(fours) }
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
        let Self { clip, packs, segment, recent } = self;
        let [first, second] = recent.load(span, |key, values| {
            if *segment != Some(key.segment) {
                clip.sections.packs(timeline, key.segment as usize, clip.header.version.raw_mark(), packs);
                *segment = Some(key.segment);
            }
            unpack(clip, timeline, packs, key, values);
        });

        let [rotations, translations, _] = clip.sections.parts;
        let (rotated, moved) = clip.moving.split_at(rotations.tracks);
        let (moved, scaled) = moved.split_at(translations.tracks);
        let alpha = Lanes::splat(span.alpha);
        let mut fours = first.iter().zip(second);
        for (tracks, (first, second)) in rotated.chunks(4).zip(fours.by_ref()) {
            let four = if span.alpha == 0.0 { *first } else { between_rotations(first, second, alpha) };
            for (track, rotation) in tracks.iter().zip(Lanes::transposed(normalized(four))) {
                out[*track as usize].rotation = rotation;
            }
        }
        let mut vectors = |tracks: &[u32], part: fn(&mut Transform) -> &mut [f32; 3]| {
            for (tracks, (first, second)) in tracks.chunks(4).zip(fours.by_ref()) {
                let four = if span.alpha == 0.0 { *first } else { std::array::from_fn(|n| first[n].lerp(second[n], alpha)) };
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

fn unpack(clip: &Transforms, timeline: &Timeline, packs: &[Pack<3>], key: Key, out: &mut [Four]) {
    let (stream, from) = timeline.stream(key);
    let fours = clip.sections.parts[0].fours();
    let tracks = packs.iter().zip(&clip.ranges).zip(&mut *out);
    for (n, ((pack, range), out)) in tracks.enumerate() {
        let [x, y, z] = pack.unpack(range, stream, from);
        *out = if n >= fours { [x, y, z, Lanes::default()] } else { with_w([x, y, z]) };
    }
    if clip.sections.rotations == Rotations::Whole {
        for (pack, out) in packs.iter().zip(out).take(fours) {
            for n in 0..4 {
                out[3].0[n] = bits::raw::<4>(stream, from + pack.at[n] as usize)[3];
            }
        }
    }
}
