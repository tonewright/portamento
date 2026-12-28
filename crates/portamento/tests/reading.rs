// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a caller can rely on when it opens a buffer and asks for poses.

use clips::{Clip, MADE};
use portamento::{Bulk, Database, Error, Floats, Header, Kind, Transform, Transforms};

fn clip(name: &str) -> Clip<'static> {
    clips::clips(MADE).into_iter().find(|clip| clip.name == name).unwrap()
}

fn apart(clip: &Clip<'static>, tiers: [bool; 2]) -> Database<'static> {
    // The sizes of the tiers are the seventh and eighth words after the size and the hash.
    let size = |word: usize| u32::from_le_bytes(clip.database[8 + word * 4..][..4].try_into().unwrap()) as usize;
    let (medium, low) = (&clip.bulk[..size(8)], &clip.bulk[size(8).next_multiple_of(4)..]);
    Database::read(clip.database, Bulk::Apart([tiers[0].then_some(medium), tiers[1].then_some(low)])).unwrap()
}

fn poses(clip: &Transforms) -> Vec<Vec<Transform>> {
    let mut player = clip.player();
    (0..clip.header().samples)
        .map(|sample| {
            let mut out = vec![Transform::default(); clip.tracks()];
            player.sample(sample, &mut out);
            out
        })
        .collect()
}

#[test]
fn a_header_says_what_a_buffer_holds_before_it_is_read() {
    let several = clip("several segments").transforms;
    let header = Header::read(several).unwrap();
    assert_eq!((header.kind, header.tracks, header.samples, header.rate), (Kind::Transform, 21, 97, 30.0));
    assert_eq!(header.size, several.len());
    assert_eq!(header.duration(), 3.2);
    assert_eq!(Header::read(clip("three floats").floats).unwrap().kind, Kind::Floats(3));
}

#[test]
fn a_changed_byte_is_found_by_the_hash() {
    let mut bytes = clip("one segment").transforms.to_vec();
    let header = Header::read(&bytes).unwrap();
    assert!(header.verify(&bytes));
    *bytes.last_mut().unwrap() ^= 1;
    assert!(!header.verify(&bytes));

    let mut database = clip("split, samples apart").database.to_vec();
    assert!(Database::verify(&database));
    database[40] ^= 1;
    assert!(!Database::verify(&database));
}

#[test]
fn a_buffer_that_is_not_what_was_asked_for_gives_an_error_that_says_so() {
    let (bones, curves) = (clip("one segment").transforms, clip("one float").floats);
    assert!(matches!(Transforms::read(curves, None), Err(Error::Kind(_))));
    assert!(matches!(Floats::read(bones, None), Err(Error::Kind(_))));
    assert!(matches!(Transforms::read(&bones[..bones.len() - 1], None), Err(Error::Truncated)));

    let with = |at: usize, value: u8| {
        let mut bytes = bones.to_vec();
        bytes[at] = value;
        Header::read(&bytes).unwrap_err()
    };
    assert_eq!(with(8, 0), Error::Tag(0xac11_ac00));
    assert_eq!(with(12, 11), Error::Version(11));
}

#[test]
fn scales_counted_in_a_clip_that_has_none_take_no_memory() {
    let mut bytes = clip("one segment").transforms.to_vec();
    // The flag of packed scales, and the count of moving ones.
    bytes[28] &= !(1 << 2);
    bytes[32 + 16..][..4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(Transforms::read(&bytes, None), Err(Error::Inconsistent(_))));
}

#[test]
fn a_split_clip_needs_the_database_it_was_split_into() {
    let split = clip("split, samples apart");
    assert!(matches!(Transforms::read(split.transforms, None), Err(Error::NeedsDatabase)));
    assert!(matches!(Database::read(split.database, Bulk::Inline), Err(Error::Inconsistent(_))));

    let other = clip("one float, split by HoYoverse");
    let other = Database::read(other.database, Bulk::Joined(other.bulk)).unwrap();
    assert!(matches!(Transforms::read(split.transforms, Some(&other)), Err(Error::OtherDatabase)));
}

#[test]
fn a_split_clip_plays_without_a_tier_and_no_further_from_its_samples_with_more_of_them() {
    let split = clip("split, samples apart");
    let whole = apart(&split, [true, true]);
    let whole = poses(&Transforms::read(split.transforms, Some(&whole)).unwrap());
    let off = |tiers| {
        let database = apart(&split, tiers);
        let some = poses(&Transforms::read(split.transforms, Some(&database)).unwrap());
        let apart = |a: &Transform, b: &Transform| a.translation.iter().zip(b.translation).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        some.iter().flatten().zip(whole.iter().flatten()).map(|(a, b)| apart(a, b)).fold(0.0, f32::max)
    };
    let (none, medium) = (off([false, false]), off([true, false]));
    assert!(none > 0.0 && medium > 0.0 && medium <= none, "{none} {medium}");
    assert_eq!(off([true, true]), 0.0);
}

#[test]
fn a_time_outside_the_clip_gives_its_nearest_end() {
    let bytes = clip("several segments").transforms;
    let read = Transforms::read(bytes, None).unwrap();
    let samples = poses(&read);
    let mut player = read.player();
    let mut out = vec![Transform::default(); read.tracks()];
    for (time, sample) in [(-1.0, 0), (f32::NAN, 0), (0.0, 0), (100.0, 96)] {
        player.pose(time, &mut out);
        assert_eq!(out, samples[sample], "at {time}");
    }
    player.sample(usize::MAX, &mut out);
    assert_eq!(out, samples[96]);
}

#[test]
fn a_clip_that_wraps_goes_from_its_last_sample_to_its_first() {
    let read = clip("wraps");
    let read = Transforms::read(read.transforms, None).unwrap();
    let samples = poses(&read);
    // The last of the 45 samples made was the first again, and was left out.
    assert_eq!(samples.len(), 44);
    let mut player = read.player();
    let mut at = |sample: f32| {
        let mut out = vec![Transform::default(); read.tracks()];
        player.pose(sample / 30.0, &mut out);
        out
    };
    assert_eq!(at(44.0), samples[0]);
    let between = at(43.5)[2].translation[1];
    let ends = [samples[43][2].translation[1], samples[0][2].translation[1]];
    assert!((between - (ends[0] + ends[1]) / 2.0).abs() < 1.0e-3 && ends[0] != ends[1], "{between} between {ends:?}");
}
