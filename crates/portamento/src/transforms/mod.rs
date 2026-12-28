// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tracks of rotations, translations and scales.

mod player;
mod sections;
mod vectors;

pub use player::TransformPlayer;

use crate::bytes::{row, words, Bytes, WORD};
use crate::lanes::{Baseline, Lanes, Processor, WIDTH};
use crate::packed::Range;
use crate::timeline::{Layout, Timeline};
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
    /// Which part of each track is at rest, constant or moving: [`KINDS`] to a word.
    kinds: &'a [u8],
    /// None where there is nothing to decode.
    timeline: Option<Timeline<'a>>,
}

/// How many tracks a word says the kind of, in two bits each, the first in the highest. The low one says constant, and the
/// high one moving.
const KINDS: usize = 16;
const ALL_CONSTANT: u32 = 0x5555_5555;
const ALL_MOVING: u32 = 0xaaaa_aaaa;

/// Go through the tracks of a word, the `n`th of its part, that have one of the bits of `mask`.
fn each_of(mut word: u32, mask: u32, n: usize, mut with: impl FnMut(u32)) {
    word &= mask;
    while word != 0 {
        let bit = word.leading_zeros();
        word &= !((1 << 31) >> bit);
        with((n * KINDS) as u32 + bit / 2);
    }
}

/// The header of the tracks' own kind, as it is stored.
struct Fields {
    segments: usize,
    packed: usize,
    moving: [usize; 3],
    constant: [usize; 3],
    database: usize,
    segment_headers: usize,
    kinds: usize,
    constants: usize,
    ranges: usize,
}

impl Fields {
    const SIZE: usize = 52;

    fn read(bytes: Bytes) -> Result<Self, Error> {
        let [segments, packed, r, t, s, cr, ct, cs, database, segment_headers, kinds, constants, ranges] =
            bytes.u32s(0)?.map(|n| n as usize);
        let (moving, constant) = ([r, t, s], [cr, ct, cs]);
        Ok(Self { segments, packed, moving, constant, database, segment_headers, kinds, constants, ranges })
    }
}

impl<'a> Transforms<'a> {
    /// Read a buffer of transform tracks, and `database` if part of them was split into one.
    pub fn read(bytes: &'a [u8], database: Option<&Database<'a>>) -> Result<Self, Error> {
        let header = Header::read(bytes)?;
        if header.kind != Kind::Transform {
            return Err(Error::OtherKind(header.kind));
        }
        let source = Bytes(Bytes(bytes).slice(0, header.size)?).from(Header::END)?;
        let flags = header.flags;
        let at_rest = Transform { scale: [flags.default_scale(); 3], ..Transform::default() };
        let parts = if flags.has_scale() { 3 } else { 2 };
        // All rotations, then translations, then scales.
        let part_size = header.tracks.div_ceil(KINDS) * WORD;
        if header.tracks == 0 || header.samples == 0 {
            // The kinds are there all the same, which bounds what a false number of tracks can take.
            source.slice(0, part_size * parts)?;
            let (still, sections) = (vec![at_rest; header.tracks], Sections::default());
            return Ok(Self { header, still, moving: Vec::new(), sections, ranges: Vec::new(), kinds: &[], timeline: None });
        }
        let fields = Fields::read(source)?;
        let rotations = Rotations::from_format(flags.rotation_format())?;

        let kinds = source.slice(fields.kinds, part_size * parts)?;
        let mut still = vec![at_rest; header.tracks];
        let mut moving = Vec::with_capacity(fields.moving.iter().sum::<usize>().min(header.tracks * parts));
        let mut constants = Constants { rest: source.from(fields.constants)?, rotations };
        let mut constant = Vec::with_capacity(header.tracks);
        for (part, kinds) in kinds.chunks_exact(part_size).enumerate() {
            let before = moving.len();
            constant.clear();
            for (n, word) in words(kinds).enumerate() {
                each_of(word, ALL_CONSTANT, n, |track| constant.push(track));
                each_of(word, ALL_MOVING, n, |track| moving.push(track));
            }
            if [constant.last(), moving[before..].last()].into_iter().flatten().any(|track| *track as usize >= header.tracks) {
                return Err(Error::Inconsistent("a track past the last is not at rest"));
            }
            if constant.len() != fields.constant[part] || moving.len() - before != fields.moving[part] {
                return Err(Error::Inconsistent("the tracks are not of the kinds that were counted"));
            }
            constants.place(part, &constant, &mut still)?;
        }

        if parts == 2 && fields.moving[2] + fields.constant[2] > 0 {
            return Err(Error::Inconsistent("tracks without scales have some"));
        }
        let sections = Sections::new(rotations, flags, fields.moving);
        if fields.packed != sections.packed() {
            return Err(Error::Inconsistent("the packed tracks are not as many as were counted"));
        }
        let layout = Layout {
            segments: fields.segments,
            firsts: Fields::SIZE,
            headers: fields.segment_headers,
            database: fields.database,
            samples_at: |data| sections.samples_at(data, fields.segments > 1),
        };
        let timeline = Timeline::read(&header, source.0, &layout, database)?;
        if !sections.fit(&timeline) {
            return Err(Error::Inconsistent("a sample is shorter than its whole floats"));
        }
        let ranges = sections.clip_ranges(source.from(fields.ranges)?)?;
        Ok(Self { header, still, moving, sections, ranges, kinds, timeline: Some(timeline) })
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
        let part_size = self.header.tracks.div_ceil(KINDS) * WORD;
        let parts = if self.timeline.is_some() { self.kinds.chunks_exact(part_size) } else { [].chunks_exact(1) };
        let mut given = [false; 3];
        for (part, kinds) in parts.enumerate() {
            given[part] = true;
            for (n, word) in words(kinds).enumerate() {
                // Moved to the low bits, those of a track that is neither constant nor moving.
                each_of(!(word | word >> 1), ALL_CONSTANT, n, |track| {
                    let track = track as usize;
                    if let (Some(to), Some(from)) = (self.still.get_mut(track), pose.get(track)) {
                        to.take_part(part, from);
                    }
                });
            }
        }
        for part in (0..3).filter(|part| !given[*part]) {
            self.still.iter_mut().zip(pose).for_each(|(to, from)| to.take_part(part, from));
        }
    }

    #[track_caller]
    fn check(&self, pose: &[Transform]) {
        assert!(pose.len() == self.tracks(), "a slice of {} transforms for a clip of {} tracks", pose.len(), self.tracks());
    }

    #[cfg(test)]
    pub(crate) fn timeline(&self) -> Option<&Timeline<'a>> {
        self.timeline.as_ref()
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

/// The values of what does not move, read in the order they are stored.
struct Constants<'a> {
    rest: Bytes<'a>,
    rotations: Rotations,
}

impl Constants<'_> {
    /// The sizes of a rotation stored whole, and of three components.
    const FOUR: usize = 4 * WORD;
    const THREE: usize = 3 * WORD;

    fn place(&mut self, part: usize, tracks: &[u32], out: &mut [Transform]) -> Result<(), Error> {
        match (part, self.rotations) {
            (0, Rotations::Whole) => {
                let values = self.rest.take(tracks.len() * Self::FOUR)?;
                for (track, value) in tracks.iter().zip(values.chunks_exact(Self::FOUR)) {
                    out[*track as usize].rotation = row(value);
                }
            }
            (0, _) => {
                let values = self.rest.take(tracks.len() * Self::THREE)?;
                for (tracks, values) in tracks.chunks(WIDTH).zip(values.chunks(WIDTH * Self::THREE)) {
                    let rotations = Baseline::transposed(with_w(by_fours::<3>(values).map(Lanes::<Baseline>::of)));
                    for (track, rotation) in tracks.iter().zip(rotations) {
                        out[*track as usize].rotation = rotation;
                    }
                }
            }
            _ => {
                let values = self.rest.take(tracks.len() * Self::THREE)?;
                for (track, value) in tracks.iter().zip(values.chunks_exact(Self::THREE)) {
                    let out = &mut out[*track as usize];
                    let to = if part == 1 { &mut out.translation } else { &mut out.scale };
                    let [x, y, z, _] = row(value);
                    *to = [x, y, z];
                }
            }
        }
        Ok(())
    }
}
