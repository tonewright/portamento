// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! `compare <pack> <poses>` compares every value with those the original decoder wrote, and `every`, `play`, `seek` and
//! `open` with `<pack> [passes]` time the work the original's own program times.

use portamento::{floats, transforms, Bulk, Database, Floats, Transform, Transforms};
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let bytes = std::fs::read(&args[1]).expect("the pack can be read");
    let clips = clips::clips(&bytes);
    match args[0].as_str() {
        "compare" => compare(&clips, &std::fs::read(&args[2]).expect("the poses can be read")),
        mode => time(mode, &clips, args.get(2).map_or(5, |n| n.parse().expect("a number of passes"))),
    }
}

fn database<'a>(clip: &clips::Clip<'a>) -> Option<Database<'a>> {
    let read = || Database::read(clip.database, Bulk::Inline).or_else(|_| Database::read(clip.database, Bulk::Joined(clip.bulk)));
    (!clip.database.is_empty()).then(|| read().expect(clip.name))
}

/// Both kinds of tracks of a clip, as games store them side by side.
struct Clip<'a> {
    transforms: Option<Transforms<'a>>,
    floats: Option<Floats<'a>>,
}

struct Player<'c, 'a> {
    transforms: Option<transforms::Player<'c, 'a>>,
    floats: Option<floats::Player<'c, 'a>>,
}

impl<'a> Clip<'a> {
    fn read(clip: &clips::Clip<'a>, database: Option<&Database<'a>>) -> Result<Self, portamento::Error> {
        let some = |bytes: &'a [u8]| (!bytes.is_empty()).then_some(bytes);
        Ok(Self {
            transforms: some(clip.transforms).map(|bytes| Transforms::read(bytes, database)).transpose()?,
            floats: some(clip.floats).map(|bytes| Floats::read(bytes, database)).transpose()?,
        })
    }

    fn header(&self) -> &portamento::Header {
        self.transforms.as_ref().map(Transforms::header).or(self.floats.as_ref().map(Floats::header)).expect("tracks")
    }

    fn sizes(&self) -> (usize, usize) {
        (self.transforms.as_ref().map_or(0, Transforms::tracks), self.floats.as_ref().map_or(0, Floats::values))
    }

    fn player(&self) -> Player<'_, 'a> {
        Player { transforms: self.transforms.as_ref().map(Transforms::player), floats: self.floats.as_ref().map(Floats::player) }
    }
}

impl Player<'_, '_> {
    fn pose(&mut self, time: f32, transforms: &mut [Transform], floats: &mut [f32]) {
        if let Some(player) = &mut self.transforms { player.pose(time, transforms) }
        if let Some(player) = &mut self.floats { player.pose(time, floats) }
    }

    fn sample(&mut self, sample: usize, transforms: &mut [Transform], floats: &mut [f32]) {
        if let Some(player) = &mut self.transforms { player.sample(sample, transforms) }
        if let Some(player) = &mut self.floats { player.sample(sample, floats) }
    }
}

fn compare(clips: &[clips::Clip], poses: &[u8]) {
    // For transforms and floats: how many values, how many of them equal, and how far off the worst is.
    let mut found = [(0u64, 0u64, 0f32); 2];
    let (mut off, mut refused) = (0, 0);
    for (clip, poses) in clips.iter().zip(clips::poses(poses)) {
        let database = database(clip);
        let read = match Clip::read(clip, database.as_ref()) {
            Ok(read) => read,
            Err(error) => {
                refused += 1;
                if !poses.rows.is_empty() { println!("{}: {error}, which the original reads", clip.name) }
                continue;
            }
        };
        let mut player = read.player();
        let (tracks, floats) = read.sizes();
        let (mut out, mut values) = (vec![Transform::default(); tracks], vec![0.0; floats]);
        let (mut worst, mut wrong) = (0f32, false);
        for row in &poses.rows {
            player.pose(row[0], &mut out, &mut values);
            let ours = out.iter().flat_map(|t| t.rotation.iter().chain(&t.translation).chain(&t.scale)).map(|v| (0, *v));
            assert_eq!(row.len(), 1 + tracks * 10 + floats, "{}", clip.name);
            for ((kind, ours), theirs) in ours.chain(values.iter().map(|v| (1, *v))).zip(&row[1..]) {
                let same = ours.to_bits() == theirs.to_bits();
                let apart = (ours - theirs).abs();
                wrong |= !same;
                let further = |than: f32| if apart > than || apart.is_nan() { apart } else { than };
                let (values, equal, most) = found[kind];
                found[kind] = (values + 1, equal + u64::from(same), further(most));
                worst = further(worst);
            }
        }
        if wrong {
            off += 1;
            if off < 6 { println!("{} is {worst} off: {:?}", clip.name, read.header()) }
        }
    }
    for (kind, (values, equal, worst)) in ["transforms", "floats"].iter().zip(found) {
        println!("{kind}: {values} values, {} not equal, {worst} off at most", values - equal);
    }
    println!("{} clips, {off} with a difference, {refused} refused", clips.len());
}

fn time(mode: &str, clips: &[clips::Clip], passes: usize) {
    let databases: Vec<_> = clips.iter().map(database).collect();
    let read: Vec<_> = clips.iter().zip(&databases).filter_map(|(clip, database)| Clip::read(clip, database.as_ref()).ok()).collect();
    let mut players: Vec<_> = read.iter().map(|clip| (clip, clip.player())).collect();
    let most = read.iter().map(Clip::sizes).fold((0, 0), |a, b| (a.0.max(b.0), a.1.max(b.1)));
    let (mut out, mut values) = (vec![Transform::default(); most.0], vec![0.0; most.1]);
    let mut bones = 0;
    let mut times: Vec<f64> = (0..passes)
        .map(|_| {
            bones = 0;
            let from = Instant::now();
            if mode == "read" {
                for clip in clips {
                    let database = database(clip);
                    let Ok(clip) = Clip::read(clip, database.as_ref()) else { continue };
                    bones += std::hint::black_box(&clip).sizes().0;
                }
            }
            if mode == "open" {
                for clip in clips {
                    let database = database(clip);
                    let Ok(clip) = Clip::read(clip, database.as_ref()) else { continue };
                    let (tracks, floats) = clip.sizes();
                    clip.player().pose(0.1, &mut out[..tracks], &mut values[..floats]);
                    bones += tracks;
                }
            }
            for (clip, player) in players.iter_mut().filter(|_| mode != "open" && mode != "read") {
                let (tracks, floats) = clip.sizes();
                let (out, values) = (&mut out[..tracks], &mut values[..floats]);
                let header = clip.header();
                let duration = header.samples.saturating_sub(1) as f32 / header.rate;
                let mut seed = 1u32;
                let poses = if mode == "every" { header.samples } else { ((duration * 60.0) as usize).max(1) };
                for n in 0..poses {
                    match mode {
                        "every" => player.sample(n, out, values),
                        "play" => player.pose(n as f32 / 60.0, out, values),
                        _ => {
                            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                            player.pose(duration * (seed >> 8) as f32 / 16777216.0, out, values);
                        }
                    }
                }
                bones += poses * tracks;
            }
            from.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    times.sort_by(f64::total_cmp);
    let median = times[times.len() / 2];
    println!("{mode}: median {median:.1} ms, least {:.1}, most {:.1}; {bones} bones, {:.2} ns a bone", times[0], times[times.len() - 1], median * 1e6 / bones as f64);
}
