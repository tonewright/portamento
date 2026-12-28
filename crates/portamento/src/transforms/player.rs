// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use super::sections::{Rotations, Sections};
use super::vectors::{dot, held, normalized, stored, with_w, Vectors};
use super::{Transform, Transforms};
use crate::bits;
use crate::kept::Kept;
use crate::lanes::{best, Baseline, Eight, Lanes, Processor, Work, WIDTH};
use crate::packed::{Pack, Range};
use crate::timeline::{Key, Span, Timeline};

/// Decodes poses of [`Transforms`].
///
/// It keeps the samples it decoded last, and decodes them again only when it is given another clip. So keep one for each clip
/// that plays, or for each thread that goes through many clips: its memory is used again.
#[derive(Clone, Debug, Default)]
pub struct TransformPlayer(Kept<3, Vectors>);

impl TransformPlayer {
    /// A player that has decoded nothing yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// The pose of `clip` at a time in seconds, blended from the samples around it. A time outside the clip gives the nearest
    /// one inside.
    ///
    /// # Panics
    ///
    /// If `out` does not hold as many transforms as the clip has tracks.
    #[track_caller]
    pub fn pose(&mut self, clip: &Transforms, time: f32, out: &mut [Transform]) {
        self.place(clip, |timeline| timeline.at(time), out);
    }

    /// The pose of `clip` at one of its samples. A sample that was left out of the clip is blended from its neighbours, and a
    /// number past the last sample gives the last.
    ///
    /// # Panics
    ///
    /// If `out` does not hold as many transforms as the clip has tracks.
    #[track_caller]
    pub fn sample(&mut self, clip: &Transforms, sample: usize, out: &mut [Transform]) {
        self.place(clip, |timeline| timeline.sample(sample), out);
    }

    #[track_caller]
    fn place(&mut self, clip: &Transforms, when: impl Fn(&Timeline) -> Span, out: &mut [Transform]) {
        clip.check(out);
        out.copy_from_slice(&clip.still);
        let Some(timeline) = &clip.timeline else { return };
        let (span, sections) = (when(timeline), &clip.sections);
        let prepare = |segment, packs: &mut [_]| sections.packs(timeline, segment, clip.header.version.raw_mark(), packs);
        let decode = |packs: &[_], key: Key, out: &mut [_]| {
            let (stream, from) = timeline.stream(key);
            best(Decode { sections, ranges: &clip.ranges, packs, stream, from, out: &mut *out });
            decode_raw(sections, packs, stream, from, out);
        };
        let [first, second] = self.0.load(timeline, sections.eights(), &span, prepare, decode);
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
            out[3] = Eight(std::array::from_fn(|n| bits::raw::<1>(stream, pack.spots.first(from, n) + 3 * bits::WHOLE as usize)[0]));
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
            let between = if still { unblended(first) } else { between_rotations(first, held(*second), alpha) };
            for (track, rotation) in tracks.iter().zip(P::transposed(stored(normalized(between)))) {
                out[*track as usize].rotation = rotation;
            }
        }
        blend_vectors(moved, samples.by_ref(), alpha, still, |track, vector| out[track].translation = vector);
        blend_vectors(scaled, samples, alpha, still, |track, vector| out[track].scale = vector);
    }
}

#[inline(always)]
fn blend_vectors<'a, P: Processor>(
    tracks: &[u32],
    samples: impl Iterator<Item = (&'a Vectors, &'a Vectors)>,
    alpha: Lanes<P>,
    still: bool,
    mut set: impl FnMut(usize, [f32; 3]),
) {
    for (tracks, (first, second)) in tracks.chunks(WIDTH).zip(samples) {
        let first = held::<P>(*first);
        let between = if still { unblended(first) } else { between_vectors(first, held(*second), alpha) };
        for (track, [x, y, z, _]) in tracks.iter().zip(P::transposed(stored(between))) {
            set(*track as usize, [x, y, z]);
        }
    }
}

#[inline(always)]
fn unblended<P: Processor>([x, y, z, w]: [Lanes<P>; 4]) -> [Lanes<P>; 4] {
    [x.unblended(), y.unblended(), z.unblended(), w.unblended()]
}

#[inline(always)]
fn between_vectors<P: Processor>(from: [Lanes<P>; 4], to: [Lanes<P>; 4], alpha: Lanes<P>) -> [Lanes<P>; 4] {
    let ([x, y, z, w], [to_x, to_y, to_z, to_w]) = (from, to);
    [x.lerp(to_x, alpha), y.lerp(to_y, alpha), z.lerp(to_z, alpha), w.lerp(to_w, alpha)]
}

/// The straight line between two rotations, the shorter way around, and not yet of unit length.
#[inline(always)]
fn between_rotations<P: Processor>(from: [Lanes<P>; 4], to: [Lanes<P>; 4], alpha: Lanes<P>) -> [Lanes<P>; 4] {
    let side = dot(from, to);
    let [x, y, z, w] = to;
    between_vectors(from, [x.flipped_by(side), y.flipped_by(side), z.flipped_by(side), w.flipped_by(side)], alpha)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_clip_played_either_way_decodes_each_sample_once() {
        let clips = clips::clips(clips::MADE);
        let clip = clips.iter().find(|clip| clip.name == "several segments").unwrap();
        let clip = Transforms::read(clip.transforms, None).unwrap();
        let timeline = clip.timeline.as_ref().unwrap();
        let samples = clip.header().samples;
        let (prepared, decoded) = (Cell::new(0), Cell::new(0));
        let mut kept = Kept::<3, u8>::default();
        let mut play = |quarters: &mut dyn Iterator<Item = usize>| {
            for quarter in quarters {
                let span = timeline.at(quarter as f32 / 4.0 / clip.header().rate);
                kept.load(timeline, 1, &span, |_, _| prepared.set(prepared.get() + 1), |_, _, _| decoded.set(decoded.get() + 1));
            }
            (prepared.take(), decoded.take())
        };
        let last = (samples - 1) * 4;
        let segments = timeline.segments.len();
        assert_eq!(play(&mut (0..=last)), (segments, samples));
        // Two samples are still at hand.
        let (_, back) = play(&mut (0..=last).rev());
        assert!((samples - 2..=samples).contains(&back), "{back} of {samples}");
    }
}
