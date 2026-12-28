// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Runs every reader of Portamento over arbitrary bytes, with one function for each. A reader may refuse its input, but must
//! not panic, hang, or give another pose the second time.

use portamento::{Bulk, Database, Floats, Header, Transform, Transforms};

/// A reader over arbitrary bytes, which returns whether it accepted them.
pub type Reader = fn(&[u8]) -> bool;

/// Every reader, with the name of its fuzz target.
pub const READERS: [(&str, Reader); 2] = [("clip", clip), ("split", split)];

/// The bytes as one buffer of tracks.
pub fn clip(bytes: &[u8]) -> bool {
    both(bytes, None)
}

/// The bytes as a buffer of tracks, a database and its samples, as [`joined`] makes them.
pub fn split(bytes: &[u8]) -> bool {
    let Some((sizes, rest)) = bytes.split_first_chunk::<8>() else { return false };
    let [first, second] = [0, 4].map(|at| u32::from_le_bytes([sizes[at], sizes[at + 1], sizes[at + 2], sizes[at + 3]]) as usize);
    let (tracks, rest) = rest.split_at(first % (rest.len() + 1));
    let (database, bulk) = rest.split_at(second % (rest.len() + 1));
    Database::verify(database);
    let (medium, low) = bulk.split_at(bulk.len() / 2);
    let kinds = [Bulk::Inline, Bulk::Joined(bulk), Bulk::Apart([Some(medium), None]), Bulk::Apart([None, Some(low)])];
    kinds.map(|bulk| Database::read(database, bulk).is_ok_and(|database| both(tracks, Some(&database)))).contains(&true)
}

/// The input of [`split`].
pub fn joined(tracks: &[u8], database: &[u8], bulk: &[u8]) -> Vec<u8> {
    let size = |bytes: &[u8]| (bytes.len() as u32).to_le_bytes();
    [&size(tracks)[..], &size(database), tracks, database, bulk].concat()
}

/// Valid inputs of a reader: the clips made for the tests.
pub fn seeds(reader: &str) -> Vec<Vec<u8>> {
    let clips = clips::clips(clips::MADE);
    let clips = clips.iter().filter(|clip| clip.database.is_empty() == (reader == "clip"));
    let tracks = |clip: &clips::Clip| [clip.transforms, clip.floats].concat();
    clips.map(|clip| if reader == "clip" { tracks(clip) } else { joined(&tracks(clip), clip.database, clip.bulk) }).collect()
}

fn both(bytes: &[u8], database: Option<&Database>) -> bool {
    let transforms = Transforms::read(bytes, database).map(|clip| {
        let mut out = vec![Transform::default(); clip.tracks()];
        let mut decode = |player: &mut portamento::transforms::Player, when| {
            match when {
                When::Time(time) => player.pose(time, &mut out),
                When::Sample(sample) => player.sample(sample, &mut out),
            }
            out.iter().flat_map(|t| t.rotation.into_iter().chain(t.translation).chain(t.scale)).map(f32::to_bits).collect()
        };
        let mut player = clip.player();
        hold(clip.header(), |when| [decode(&mut player, when), decode(&mut clip.player(), when)]);
    });
    let floats = Floats::read(bytes, database).map(|clip| {
        let mut out = vec![0.0; clip.values()];
        let mut decode = |player: &mut portamento::floats::Player, when| {
            match when {
                When::Time(time) => player.pose(time, &mut out),
                When::Sample(sample) => player.sample(sample, &mut out),
            }
            out.iter().map(|value| value.to_bits()).collect()
        };
        let mut player = clip.player();
        hold(clip.header(), |when| [decode(&mut player, when), decode(&mut clip.player(), when)]);
    });
    transforms.is_ok() || floats.is_ok()
}

#[derive(Clone, Copy, Debug)]
enum When {
    Time(f32),
    Sample(usize),
}

/// That a player that has decoded other samples gives the poses a new one does.
fn hold(header: &Header, mut used_and_new: impl FnMut(When) -> [Vec<u32>; 2]) {
    let samples = header.samples;
    let whole = [0, 1, samples / 2, samples.saturating_sub(1), samples, usize::MAX].map(When::Sample);
    let between = [0.5, 1.5, 0.25, samples as f32 * 0.7, samples as f32 - 1.5, 1.0e9, -1.0, f32::NAN];
    for when in between.map(|sample| When::Time(sample / header.rate)).into_iter().chain(whole).chain([When::Time(0.0)]) {
        let [used, new] = used_and_new(when);
        assert!(used == new, "{when:?}");
    }
}
