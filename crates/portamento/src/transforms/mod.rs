// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tracks of rotations, translations and scales.

mod player;
mod sections;
mod vectors;

pub use player::TransformPlayer;

use crate::bytes::{floats, Bytes, WORD};
use crate::motion::Motion;
use crate::lanes::{Baseline, Lanes, Processor, WIDTH};
use crate::packed::Range;
use crate::timeline::{Layout, Segment, Timeline};
use crate::{Database, Error, Header, Kind};
use sections::{by_fours, Rotations, Sections};
use vectors::with_w;

/// A bone's place against its parent: ten floats in a row, in the order of the fields.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Transform {
    /// A unit quaternion: `x`, `y`, `z`, `w`.
    pub rotation: [f32; 4],
    /// `x`, `y`, `z`.
    pub translation: [f32; 3],
    /// `x`, `y`, `z`.
    pub scale: [f32; 3],
}

impl Default for Transform {
    fn default() -> Self {
        Self { rotation: [0.0, 0.0, 0.0, 1.0], translation: [0.0; 3], scale: [1.0; 3] }
    }
}

impl From<Transform> for [f32; 10] {
    fn from(Transform { rotation: [x, y, z, w], translation: [tx, ty, tz], scale: [sx, sy, sz] }: Transform) -> Self {
        [x, y, z, w, tx, ty, tz, sx, sy, sz]
    }
}

/// A clip of transform tracks, read and checked, whose samples are still packed.
#[derive(Clone, Debug)]
pub struct Transforms<'a> {
    header: Header,
    /// What does not move, and the defaults of what does.
    still: Vec<Transform>,
    /// Which track each moving rotation, translation and scale belongs to, in that order.
    moving: Vec<u32>,
    sections: Sections,
    /// The range over the whole clip of each eight moving tracks.
    ranges: Vec<Range<3>>,
    /// What the rotations, the translations and the scales do, as far as there are any.
    motion: [Option<Motion<'a>>; 3],
    /// None where there is nothing to decode.
    timeline: Option<Timeline<'a>>,
}

/// Memory for [`Transforms`], so that a program that reads many clips in turn takes it once.
///
/// It is empty at first. [`Transforms::read_in`] takes what it has, and [`Transforms::into_memory`] gives it back.
#[derive(Clone, Debug, Default)]
pub struct TransformMemory {
    still: Vec<Transform>,
    moving: Vec<u32>,
    ranges: Vec<Range<3>>,
    segments: Vec<Segment>,
}

impl<'a> Transforms<'a> {
    /// Read a buffer of transform tracks, and `database` if part of them was split into one.
    pub fn read(bytes: &'a [u8], database: Option<&Database<'a>>) -> Result<Self, Error> {
        Self::read_in(&mut TransformMemory::default(), bytes, database)
    }

    /// The same, with the memory of a clip that was read before.
    pub fn read_in(memory: &mut TransformMemory, bytes: &'a [u8], database: Option<&Database<'a>>) -> Result<Self, Error> {
        let header = Header::read(bytes)?;
        if header.kind != Kind::Transform {
            return Err(Error::OtherKind(header.kind));
        }
        let source = Bytes(Bytes(bytes).slice(0, header.size)?).from(Header::END)?;
        let flags = header.flags;
        let at_rest = Transform { scale: [flags.default_scale(); 3], ..Transform::default() };
        let parts = if flags.has_scale() { 3 } else { 2 };
        let TransformMemory { mut still, mut moving, mut ranges, segments: rows } = std::mem::take(memory);
        still.clear();
        moving.clear();
        ranges.clear();
        if header.tracks == 0 || header.samples == 0 {
            // How they move is there all the same, which bounds what a false number of tracks can take.
            source.slice(0, Motion::size(header.tracks) * parts)?;
            still.resize(header.tracks, at_rest);
            return Ok(Self { header, still, moving, sections: Sections::default(), ranges, motion: [None; 3], timeline: None });
        }
        // Thirteen words, and then the first sample of each segment.
        const SIZE: usize = 13 * WORD;
        let [segments, packed, r, t, s, cr, ct, cs, database_row, headers, motion_at, constants, ranges_at] = source.u32s(0)?.map(|n| n as usize);
        let (counts, constant) = ([r, t, s], [cr, ct, cs]);
        let sections = Sections::new(Rotations::from_format(flags.rotation_format())?, flags, counts);

        // All rotations, then translations, then scales.
        let mut motion = [None; 3];
        for (part, motion) in motion.iter_mut().enumerate().take(parts) {
            *motion = Some(Motion::read(source.from(motion_at)?, part * Motion::size(header.tracks), header.tracks)?);
        }
        still.resize(header.tracks, at_rest);
        moving.reserve(counts.iter().sum::<usize>().min(header.tracks * parts));
        let mut constants = source.from(constants)?;
        for (part, motion) in motion.iter().flatten().enumerate() {
            let before = moving.len();
            motion.moving(&mut moving);
            let values = constants.take(constant[part].saturating_mul(sections.components(part) as usize * WORD))?;
            let placed = match (part, sections.rotations) {
                (0, Rotations::Whole) => place(*motion, vectors::<16, 4>(values), &mut still, |to, value| to.rotation = value),
                (0, _) => place(*motion, without_w(values), &mut still, |to, value| to.rotation = value),
                (1, _) => place(*motion, vectors::<12, 3>(values), &mut still, |to, value| to.translation = value),
                _ => place(*motion, vectors::<12, 3>(values), &mut still, |to, value| to.scale = value),
            };
            if !placed || moving.len() - before != counts[part] {
                return Err(Error::Inconsistent("the tracks do not move as they were counted"));
            }
        }

        if parts == 2 && counts[2] + constant[2] > 0 {
            return Err(Error::Inconsistent("tracks without scales have some"));
        }
        if packed != sections.packed() {
            return Err(Error::Inconsistent("the packed tracks are not as many as were counted"));
        }
        let samples_at = |data| sections.samples_at(data, segments > 1);
        let layout = Layout { segments, firsts: SIZE, headers, database: database_row, samples_at };
        let timeline = Timeline::read(&header, source.0, &layout, database, rows)?;
        if !sections.fit(&timeline) {
            return Err(Error::Inconsistent("a sample is shorter than its whole floats"));
        }
        sections.clip_ranges(source.from(ranges_at)?, &mut ranges)?;
        Ok(Self { header, still, moving, sections, ranges, motion, timeline: Some(timeline) })
    }

    /// The memory the clip was read in, for [another](Self::read_in).
    pub fn into_memory(self) -> TransformMemory {
        let segments = self.timeline.map(|timeline| timeline.segments).unwrap_or_default();
        TransformMemory { still: self.still, moving: self.moving, ranges: self.ranges, segments }
    }

    /// What the buffer says of itself.
    pub fn header(&self) -> &Header {
        &self.header
    }

    /// How many tracks a pose has.
    pub fn tracks(&self) -> usize {
        self.still.len()
    }

    /// Take the pose of a skeleton at rest for what the clip has no value for. A clip whose header does not say it has a
    /// [plain rest](Header::has_plain_rest) needs it.
    ///
    /// # Panics
    ///
    /// If `pose` does not hold as many transforms as the clip has tracks.
    #[track_caller]
    pub fn rest_at(&mut self, pose: &[Transform]) {
        self.check(pose);
        for (part, motion) in self.motion.iter().enumerate() {
            let mut take = |track: usize| {
                if let (Some(to), Some(from)) = (self.still.get_mut(track), pose.get(track)) {
                    to.take_part(part, from);
                }
            };
            match motion {
                Some(motion) => motion.at_rest(take),
                None => (0..pose.len()).for_each(&mut take),
            }
        }
    }

    #[track_caller]
    fn check(&self, pose: &[Transform]) {
        assert!(pose.len() == self.tracks(), "a slice of {} transforms for a clip of {} tracks", pose.len(), self.tracks());
    }

}

impl Transform {
    /// Copy the rotation, the translation or the scale.
    fn take_part(&mut self, part: usize, from: &Self) {
        match part {
            0 => self.rotation = from.rotation,
            1 => self.translation = from.translation,
            _ => self.scale = from.scale,
        }
    }
}

/// Give each constant track its value. Whether there are as many of the one as of the other.
#[inline(always)]
fn place<V>(motion: Motion, mut values: impl Iterator<Item = V>, to: &mut [Transform], set: impl Fn(&mut Transform, V)) -> bool {
    motion.place(&mut values, to, set) && values.next().is_none()
}

/// Vectors stored one after another, each of so many `BYTES`.
fn vectors<const BYTES: usize, const N: usize>(values: &[u8]) -> impl Iterator<Item = [f32; N]> + '_ {
    values.as_chunks::<BYTES>().0.iter().map(floats)
}

/// Rotations stored as three floats, by fours.
fn without_w(values: &[u8]) -> impl Iterator<Item = [f32; 4]> + '_ {
    // Not in the closure, which would then be too long to be inlined.
    fn eight(values: &[u8]) -> [[f32; 4]; WIDTH] {
        let [x, y, z] = by_fours(values);
        Baseline::transposed(with_w([Lanes::<Baseline>::of(x), Lanes::of(y), Lanes::of(z)]))
    }
    values.chunks(WIDTH * 3 * WORD).flat_map(eight).take(values.len() / (3 * WORD))
}
