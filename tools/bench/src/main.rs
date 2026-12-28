// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Compares the poses of a file of clips with those the original decoder wrote, or times the same work that
//! `tools/original` times.

use portamento::{
    Bulk, Database, DatabaseHeader, Error, FloatMemory, FloatPlayer, Floats, Header, Transform, TransformMemory, TransformPlayer, Transforms,
};
use std::process::ExitCode;
use std::time::Instant;

const USAGE: &str = "usage: bench compare <pack> <poses>
       bench open|every|play|seek <pack> [passes]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let read = |path: &str| std::fs::read(path).unwrap_or_else(|error| panic!("{path}: {error}"));
    let usage = || {
        eprintln!("{USAGE}");
        ExitCode::FAILURE
    };
    match args[..] {
        ["compare", pack, poses] => {
            // A difference is told from a mistake in the arguments, which gives 1.
            if compare(&clips::clips(&read(pack)), &read(poses)) { ExitCode::SUCCESS } else { ExitCode::from(2) }
        }
        [mode @ ("open" | "every" | "play" | "seek"), pack, ref passes @ ..] => {
            let passes = match passes {
                [] => 5,
                [passes] => passes.parse().unwrap_or(0),
                _ => 0,
            };
            if passes == 0 {
                return usage();
            }
            time(mode, &clips::clips(&read(pack)), passes);
            ExitCode::SUCCESS
        }
        _ => usage(),
    }
}

/// Both kinds of tracks of a clip, as games store them side by side.
struct Clip<'a> {
    transforms: Option<Transforms<'a>>,
    floats: Option<Floats<'a>>,
}

/// What a clip is read in, and its memory once it is done with.
#[derive(Default)]
struct Memory {
    transforms: TransformMemory,
    floats: FloatMemory,
}

#[derive(Default)]
struct Player {
    transforms: TransformPlayer,
    floats: FloatPlayer,
}

/// Room for any clip's pose.
struct Pose {
    transforms: Vec<Transform>,
    floats: Vec<f32>,
}

impl<'a> Clip<'a> {
    fn read(clip: &clips::Clip<'a>, memory: &mut Memory) -> Result<Self, Error> {
        let some = |bytes: &'a [u8]| (!bytes.is_empty()).then_some(bytes);
        let database = some(clip.database).map(|bytes| {
            let bulk = if DatabaseHeader::read(bytes)?.is_inline { Bulk::Inline } else { Bulk::Joined(clip.bulk) };
            Database::read(bytes, bulk)
        });
        let database = database.transpose()?;
        Ok(Self {
            transforms: some(clip.transforms).map(|bytes| Transforms::read_in(&mut memory.transforms, bytes, database.as_ref())).transpose()?,
            floats: some(clip.floats).map(|bytes| Floats::read_in(&mut memory.floats, bytes, database.as_ref())).transpose()?,
        })
    }

    fn into_memory(self) -> Memory {
        Memory {
            transforms: self.transforms.map(Transforms::into_memory).unwrap_or_default(),
            floats: self.floats.map(Floats::into_memory).unwrap_or_default(),
        }
    }

    fn header(&self) -> &Header {
        self.transforms.as_ref().map(Transforms::header).or(self.floats.as_ref().map(Floats::header)).expect("a clip has tracks")
    }

    fn sizes(&self) -> (usize, usize) {
        (self.transforms.as_ref().map_or(0, Transforms::tracks), self.floats.as_ref().map_or(0, Floats::pose_len))
    }
}

impl Player {
    fn pose(&mut self, clip: &Clip, time: f32, pose: &mut Pose) {
        let (tracks, floats) = clip.sizes();
        if let Some(clip) = &clip.transforms { self.transforms.pose(clip, time, &mut pose.transforms[..tracks]) }
        if let Some(clip) = &clip.floats { self.floats.pose(clip, time, &mut pose.floats[..floats]) }
    }
}

impl Pose {
    fn for_each<'c>(clips: impl IntoIterator<Item = &'c Clip<'c>>) -> Self {
        let most = clips.into_iter().map(Clip::sizes).fold((0, 0), |a, b| (a.0.max(b.0), a.1.max(b.1)));
        Self { transforms: vec![Transform::default(); most.0], floats: vec![0.0; most.1] }
    }
}

/// How many values were compared, how many of them have the same bits, and how far off the worst is.
#[derive(Clone, Copy, Default)]
struct Found {
    values: u64,
    same: u64,
    worst: f32,
}

/// Whether every clip the original reads has its poses.
fn compare(clips: &[clips::Clip], poses: &[u8]) -> bool {
    let poses: Vec<_> = clips::poses(poses).collect();
    assert_eq!(clips.len(), poses.len(), "the poses are of another file of clips");
    let mut found = [Found::default(); 2];
    let (mut wrong, mut refused, mut only_there) = (0, 0, 0);
    let mut player = Player::default();
    for (clip, poses) in clips.iter().zip(poses) {
        let read = match Clip::read(clip, &mut Memory::default()) {
            Ok(read) => read,
            Err(error) => {
                refused += 1;
                if !poses.is_empty() {
                    only_there += 1;
                    println!("{}: {error}, which the original reads", clip.name);
                }
                continue;
            }
        };
        let mut pose = Pose::for_each([&read]);
        let before = found;
        for row in &poses {
            player.pose(&read, row[0], &mut pose);
            let ours = pose.transforms.iter().flat_map(|transform| <[f32; 10]>::from(*transform)).map(|value| (0, value));
            let ours: Vec<_> = ours.chain(pose.floats.iter().map(|value| (1, *value))).collect();
            assert_eq!(row.len(), 1 + ours.len(), "{}", clip.name);
            for ((kind, ours), theirs) in ours.into_iter().zip(&row[1..]) {
                let (found, apart) = (&mut found[kind], (ours - theirs).abs());
                found.values += 1;
                found.same += u64::from(ours.to_bits() == theirs.to_bits());
                if apart > found.worst || apart.is_nan() { found.worst = apart }
            }
        }
        if found.iter().zip(before).any(|(now, before)| now.values - now.same > before.values - before.same) {
            wrong += 1;
            println!("{} differs: {:?}", clip.name, read.header());
        }
    }
    for (kind, Found { values, same, worst }) in ["transforms", "floats"].iter().zip(found) {
        println!("{kind}: {values} values, {} with other bits, {worst} off at most", values - same);
    }
    println!("{} clips, {wrong} with a difference, {refused} refused", clips.len());
    wrong + only_there == 0
}

/// Poses a second, and the time of the one pose of `open`. These and the numbers of `seek` are as in `original.cpp`.
const POSES: f32 = 60.0;
const FIRST: f32 = 0.1;

fn time(mode: &str, clips: &[clips::Clip], passes: usize) {
    let read: Vec<_> = clips.iter().filter_map(|clip| Clip::read(clip, &mut Memory::default()).ok()).collect();
    let mut pose = Pose::for_each(&read);
    let mut players: Vec<_> = read.iter().map(|clip| (clip, Player::default())).collect();
    let (mut opener, mut memory) = (Player::default(), Memory::default());
    let mut bones = 0;
    let mut times: Vec<f64> = (0..passes)
        .map(|_| {
            bones = 0;
            let from = Instant::now();
            if mode == "open" {
                for clip in clips {
                    let Ok(clip) = Clip::read(clip, &mut memory) else { continue };
                    opener.pose(&clip, FIRST, &mut pose);
                    bones += clip.sizes().0;
                    memory = clip.into_memory();
                }
                return from.elapsed().as_secs_f64() * 1e3;
            }
            for (clip, player) in &mut players {
                let header = clip.header();
                let duration = header.samples.saturating_sub(1) as f32 / header.rate;
                let mut seed = 1u32;
                let poses = if mode == "every" { header.samples } else { ((duration * POSES) as usize).max(1) };
                for n in 0..poses {
                    let time = match mode {
                        "every" => n as f32 / header.rate,
                        "play" => n as f32 / POSES,
                        _ => {
                            // The high 24 bits of a linear congruential generator, as a part of the duration.
                            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                            duration * (seed >> 8) as f32 / (1 << 24) as f32
                        }
                    };
                    player.pose(clip, time, &mut pose);
                }
                bones += poses * clip.sizes().0;
            }
            from.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    times.sort_by(f64::total_cmp);
    let median = times[times.len() / 2];
    println!("{mode}: median {median:.3} ms, least {:.3}, most {:.3}; {bones} bones, {:.2} ns a bone", times[0], times[times.len() - 1], median * 1e6 / bones as f64);
}
