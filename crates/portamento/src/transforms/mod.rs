// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tracks of rotations, translations and scales.

mod player;
mod sections;

pub use player::Player;

use crate::bytes::{row, Bytes};
use crate::lanes::{Baseline, Eight, Lanes, Processor, WIDTH};
use crate::packed::{with_w, Range};
use crate::timeline::{Layout, Timeline};
use crate::{Database, Error, Header, Kind};
use sections::{Rotations, Sections};

/// A bone's place against its parent.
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

/// A clip of transform tracks, read and checked, whose samples are still packed.
#[derive(Debug)]
pub struct Transforms<'a> {
    header: Header,
    /// What does not move, and the defaults of what does.
    still: Vec<Transform>,
    /// Which track each moving rotation, translation and scale belongs to, in that order.
    moving: Vec<u32>,
    sections: Sections,
    /// The range over the whole clip of each eight moving tracks.
    ranges: Vec<Range<3>>,
    /// None where there is nothing to decode.
    timeline: Option<Timeline<'a>>,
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
        if let Kind::Floats(width) = header.kind {
            return Err(Error::Kind(width - 1));
        }
        let bytes = Bytes(bytes).slice(0, header.size)?;
        let flags = header.flags;
        let at_rest = Transform { scale: [flags.default_scale(); 3], ..Transform::default() };
        if header.tracks == 0 || header.samples == 0 {
            Bytes(bytes).slice(0, header.tracks)?;
            let still = vec![at_rest; header.tracks];
            return Ok(Self { header, still, moving: Vec::new(), sections: Sections::default(), ranges: Vec::new(), timeline: None });
        }
        let source = Bytes(bytes).from(Header::END)?;
        let fields = Fields::read(source)?;
        let rotations = Rotations::from_format(flags.rotation_format())?;

        // Two bits say what each track's part is, sixteen parts to a word: all rotations, then translations, then scales.
        let words = header.tracks.div_ceil(16);
        let parts = if flags.has_scale() { 3 } else { 2 };
        let kinds = source.slice(fields.kinds, words * 4 * parts)?;
        let mut still = vec![at_rest; header.tracks];
        let mut moving = Vec::with_capacity(fields.moving.iter().sum::<usize>().min(header.tracks * parts));
        let mut constants = Constants { rest: source.from(fields.constants)?.0, rotations };
        let mut constant = Vec::with_capacity(header.tracks);
        for (part, kinds) in kinds.chunks_exact(words * 4).enumerate() {
            let before = moving.len();
            constant.clear();
            for (n, word) in kinds.chunks_exact(4).enumerate() {
                let word = u32::from_le_bytes([word[0], word[1], word[2], word[3]]);
                // The low bit of each pair says constant, and the high one moving.
                for (mask, list) in [(0x5555_5555, &mut constant), (0xaaaa_aaaa, &mut moving)] {
                    let mut left = word & mask;
                    while left != 0 {
                        let bit = left.leading_zeros();
                        left &= !((1 << 31) >> bit);
                        list.push(n as u32 * 16 + bit / 2);
                    }
                }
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
        let ranges = sections.clip_ranges(source.from(fields.ranges)?)?;
        let layout = Layout {
            segments: fields.segments,
            firsts: Fields::SIZE,
            headers: fields.segment_headers,
            database: fields.database,
            samples_at: |data| sections.samples_at(data, fields.segments > 1),
        };
        let timeline = Timeline::read(&header, source.0, &layout, database)?;
        Ok(Self { header, still, moving, sections, ranges, timeline: Some(timeline) })
    }

    /// What the buffer says of itself.
    pub fn header(&self) -> &Header {
        &self.header
    }

    /// How many tracks a pose has.
    pub fn tracks(&self) -> usize {
        self.still.len()
    }

    /// Something to decode poses with. It remembers the samples it decoded last, so keep one for as long as the clip
    /// plays.
    pub fn player(&self) -> Player<'_, 'a> {
        Player::new(self)
    }
}

/// The values of what does not move, read in the order they are stored.
struct Constants<'a> {
    rest: &'a [u8],
    rotations: Rotations,
}

impl Constants<'_> {
    fn take(&mut self, size: usize) -> Result<&[u8], Error> {
        let (taken, rest) = self.rest.split_at_checked(size).ok_or(Error::Truncated)?;
        self.rest = rest;
        Ok(taken)
    }

    fn place(&mut self, part: usize, tracks: &[u32], out: &mut [Transform]) -> Result<(), Error> {
        if part > 0 {
            let values = self.take(tracks.len() * 12)?;
            for (track, value) in tracks.iter().zip(values.chunks_exact(12)) {
                let out = &mut out[*track as usize];
                let to = if part == 1 { &mut out.translation } else { &mut out.scale };
                let [x, y, z, _] = row(value);
                *to = [x, y, z];
            }
            return Ok(());
        }
        let whole = self.rotations == Rotations::Whole;
        let values = self.take(tracks.len() * if whole { 16 } else { 12 })?;
        if whole {
            for (track, value) in tracks.iter().zip(values.chunks_exact(16)) {
                out[*track as usize].rotation = row(value);
            }
            return Ok(());
        }
        for (tracks, values) in tracks.chunks(WIDTH).zip(values.chunks(WIDTH * 12)) {
            // One component of up to four tracks at a time.
            let mut components = [Eight::default(); 3];
            for (half, four) in values.chunks(4 * 12).enumerate() {
                for (eight, bytes) in components.iter_mut().zip(four.chunks_exact(four.len() / 3)) {
                    eight.0[half * 4..][..4].copy_from_slice(&row(bytes));
                }
            }
            let rotations = Baseline::transposed(with_w(components.map(Lanes::<Baseline>::of)));
            for (track, rotation) in tracks.iter().zip(rotations) {
                out[*track as usize].rotation = rotation;
            }
        }
        Ok(())
    }
}
