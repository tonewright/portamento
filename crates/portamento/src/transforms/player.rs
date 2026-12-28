// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use super::sections::{Rotations, Sections};
use super::{Transform, Transforms};
use crate::bits;
use crate::lanes::{best, Baseline, Eight, Lanes, Processor, Work, WIDTH};
use crate::packed::{dot, held, normalized, stored, with_w, Vectors, Pack, Range};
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
    recent: Recent<Vectors>,
}

impl<'c, 'a> Player<'c, 'a> {
    pub(super) fn new(clip: &'c Transforms<'a>) -> Self {
        let eights = clip.sections.eights();
        Self { clip, packs: vec![Pack::default(); eights], segment: None, has_raw: false, recent: Recent::new(eights) }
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
    out: &'a mut [Vectors],
}

impl Work for Decode<'_> {
    #[inline(always)]
    fn run<P: Processor>(self) {
        let Self { sections, ranges, packs, stream, from, out } = self;
        let rotations = sections.parts[0].eights();
        let (rotated, moved) = out.split_at_mut(rotations);
        let tracks = packs.iter().zip(ranges);
        for ((pack, range), out) in tracks.clone().zip(rotated) {
            *out = with_w(pack.unpack::<P>(range, stream, from));
        }
        for ((pack, range), out) in tracks.skip(rotations).zip(moved) {
            let [x, y, z] = pack.unpack::<P>(range, stream, from);
            *out = [x.0, y.0, z.0, Eight::default()];
        }
    }
}

/// The tracks that are whole floats, which are rare unless a clip has no others.
fn decode_raw(sections: &Sections, packs: &[Pack<3>], stream: &[u8], from: usize, out: &mut [Vectors]) {
    let rotations = sections.parts[0].eights();
    for (n, (pack, out)) in packs.iter().zip(out).enumerate().filter(|(_, (pack, _))| pack.raw != 0) {
        pack.place_raw(stream, from, out);
        if n >= rotations {
            continue;
        }
        if sections.rotations == Rotations::Whole {
            out[3] = Eight(pack.at.map(|at| bits::raw::<1>(stream, from + at as usize + 3 * bits::WHOLE as usize)[0]));
        } else {
            let [x, y, z, _] = *out;
            *out = with_w([x, y, z].map(Lanes::<Baseline>::of));
        }
    }
}

/// Place every moving track between two samples.
struct Blend<'a> {
    clip: &'a Transforms<'a>,
    first: &'a [Vectors],
    second: &'a [Vectors],
    alpha: f32,
    out: &'a mut [Transform],
}

impl Work for Blend<'_> {
    #[inline(always)]
    fn run<P: Processor>(self) {
        let Self { clip, first, second, alpha, out } = self;
        let [rotations, translations, _] = clip.sections.parts;
        let (rotated, moved) = clip.moving.split_at(rotations.tracks);
        let (moved, scaled) = moved.split_at(translations.tracks);
        let still = alpha == 0.0;
        let alpha = Lanes::<P>::splat(alpha);
        let mut samples = first.iter().zip(second);
        for (tracks, (first, second)) in rotated.chunks(WIDTH).zip(samples.by_ref()) {
            let first = held::<P>(*first);
            let between = if still { at_first(first) } else { between_rotations(first, held(*second), alpha) };
            for (track, rotation) in tracks.iter().zip(P::transposed(stored(normalized(between)))) {
                out[*track as usize].rotation = rotation;
            }
        }
        let mut vectors = |tracks: &[u32], part: fn(&mut Transform) -> &mut [f32; 3]| {
            for (tracks, (first, second)) in tracks.chunks(WIDTH).zip(samples.by_ref()) {
                let first = held::<P>(*first);
                let between = if still { at_first(first) } else { between_vectors(first, held(*second), alpha) };
                for (track, [x, y, z, _]) in tracks.iter().zip(P::transposed(stored(between))) {
                    *part(&mut out[*track as usize]) = [x, y, z];
                }
            }
        };
        vectors(moved, |transform| &mut transform.translation);
        vectors(scaled, |transform| &mut transform.scale);
    }
}

#[inline(always)]
fn between_vectors<P: Processor>(from: [Lanes<P>; 4], to: [Lanes<P>; 4], alpha: Lanes<P>) -> [Lanes<P>; 4] {
    let ([x, y, z, w], [to_x, to_y, to_z, to_w]) = (from, to);
    [x.lerp(to_x, alpha), y.lerp(to_y, alpha), z.lerp(to_z, alpha), w.lerp(to_w, alpha)]
}

/// What blending gives at the first of two samples, which leaves no zero negative.
#[inline(always)]
fn at_first<P: Processor>([x, y, z, w]: [Lanes<P>; 4]) -> [Lanes<P>; 4] {
    let zero = Lanes::splat(0.0);
    [x + zero, y + zero, z + zero, w + zero]
}

/// The straight line between two rotations, the shorter way around, and not yet of unit length.
#[inline(always)]
fn between_rotations<P: Processor>(from: [Lanes<P>; 4], to: [Lanes<P>; 4], alpha: Lanes<P>) -> [Lanes<P>; 4] {
    let side = dot(from, to);
    let [x, y, z, w] = to;
    between_vectors(from, [x.flipped_by(side), y.flipped_by(side), z.flipped_by(side), w.flipped_by(side)], alpha)
}
