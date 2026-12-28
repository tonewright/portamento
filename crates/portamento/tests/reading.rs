// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a caller can rely on when it opens a buffer and asks for poses.

use clips::{Clip, MADE};
use portamento::{is_intact, Bulk, Database, DatabaseHeader, Error, FloatPlayer, Floats, Header, Kind, Transform, TransformPlayer, Transforms};

/// Where the header of a buffer of tracks has each of its fields, and where it ends.
const TAG: usize = 8;
const VERSION: usize = 12;
const KIND: usize = 15;
const TRACKS: usize = 16;
const SAMPLES: usize = 20;
const FLAGS: usize = 28;
const HEADER: usize = 32;

/// Where the header of a database ends.
const DATABASE_HEADER: usize = 64;

const WORD: usize = 4;

fn clip(name: &str) -> Clip<'static> {
    clips::clips(MADE).into_iter().find(|clip| clip.name == name).unwrap()
}

fn apart(clip: &Clip<'static>, tiers: [bool; 2]) -> Database<'static> {
    let header = DatabaseHeader::read(clip.database).unwrap();
    assert!(!header.is_inline);
    let (medium, lowest) = (&clip.bulk[..header.medium], &clip.bulk[header.medium.next_multiple_of(WORD)..]);
    assert_eq!(lowest.len(), header.lowest);
    let bulk = Bulk::Apart { medium: tiers[0].then_some(medium), lowest: tiers[1].then_some(lowest) };
    Database::read(clip.database, bulk).unwrap()
}

fn poses(clip: &Transforms) -> Vec<Vec<Transform>> {
    let mut player = TransformPlayer::new();
    (0..clip.header().samples)
        .map(|sample| {
            let mut out = vec![Transform::default(); clip.tracks()];
            player.sample(clip, sample, &mut out);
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
    assert!(is_intact(&bytes));
    *bytes.last_mut().unwrap() ^= 1;
    assert!(!is_intact(&bytes));

    let mut database = clip("split, samples apart").database.to_vec();
    assert!(is_intact(&database));
    *database.last_mut().unwrap() ^= 1;
    assert!(!is_intact(&database));
}

#[test]
fn a_buffer_that_is_not_what_was_asked_for_gives_an_error_that_says_so() {
    let (bones, curves) = (clip("one segment").transforms, clip("one float").floats);
    let refused = |error: Error| error.to_string();
    assert_eq!(refused(Transforms::read(curves, None).unwrap_err()), "the buffer holds tracks of 1 floats");
    assert_eq!(refused(Floats::read(bones, None).unwrap_err()), "the buffer holds transforms");
    assert!(matches!(Transforms::read(&bones[..bones.len() - 1], None), Err(Error::Truncated)));

    let with = |changes: &[(usize, u8)]| {
        let mut bytes = bones.to_vec();
        changes.iter().for_each(|(at, value)| bytes[*at] = *value);
        Header::read(&bytes).unwrap_err()
    };
    assert_eq!(with(&[(TAG, 0)]), Error::Tag(0xac11_ac00));
    assert_eq!(with(&[(KIND, 9)]), Error::UnknownKind(9));
    assert_eq!(refused(with(&[(VERSION, 11)])), "ACL 2.2 is not supported");
    // The tag of ACL 1 has 10 where the later one has 11.
    assert_eq!(refused(with(&[(TAG, 0x10), (TAG + 2, 0x10), (VERSION, 3)])), "ACL 1.1 is not supported");
}

#[test]
fn scales_counted_in_a_clip_that_has_none_take_no_memory() {
    let mut bytes = clip("one segment").transforms.to_vec();
    // The flag of packed scales, and the count of moving ones, which is the fifth word after the header.
    bytes[FLAGS] &= !(1 << 2);
    bytes[HEADER + 4 * WORD..][..WORD].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(Transforms::read(&bytes, None), Err(Error::Inconsistent(_))));
}

#[test]
fn a_track_moves_or_is_constant_and_there_is_none_past_the_last() {
    for name in ["one segment", "split, samples apart"] {
        let clip = clip(name);
        let header = Header::read(clip.transforms).unwrap();
        // Offsets count from the end of the header, and that of the kinds is the eleventh word after it.
        let kinds = &clip.transforms[HEADER + 10 * WORD..][..WORD];
        let at = HEADER + u32::from_le_bytes(kinds.try_into().unwrap()) as usize;
        let database = (!clip.database.is_empty()).then(|| apart(&clip, [true, true]));
        let refused = |byte: usize, bits: u8| {
            let mut bytes = clip.transforms.to_vec();
            bytes[byte] |= bits;
            matches!(Transforms::read(&bytes, database.as_ref()), Err(Error::Inconsistent(_)))
        };
        // Sixteen tracks to a word, of which the lowest byte has the last four.
        assert!(refused(at, 0b1100_0000));
        assert!(!header.tracks.is_multiple_of(16) && refused(at + header.tracks / 16 * WORD, 1));
    }
}

#[test]
fn a_split_clip_needs_the_database_it_was_split_into() {
    let split = clip("split, samples apart");
    assert!(matches!(Transforms::read(split.transforms, None), Err(Error::NeedsDatabase)));
    assert!(matches!(Database::read(split.database, Bulk::Inline), Err(Error::Inconsistent(_))));

    let other = clip("one float, split by HoYoverse");
    let other = Database::read(other.database, Bulk::Joined(other.bulk)).unwrap();
    assert!(matches!(Transforms::read(split.transforms, Some(&other)), Err(Error::OtherDatabase)));

    // A later build of the clip has the same place in the database, and another hash.
    let mut rebuilt = split.transforms.to_vec();
    rebuilt[WORD] ^= 1;
    let database = apart(&split, [true, true]);
    assert!(matches!(Transforms::read(&rebuilt, Some(&database)), Err(Error::OtherDatabase)));
}

#[test]
fn chunks_that_name_the_same_segments_again_and_again_take_no_memory() {
    let split = clip("split, samples apart");
    let mut database = split.database.to_vec();
    // The medium tier's chunks are counted after the seal, the tag and the version, and listed after the header, in two words
    // each.
    database[4 * WORD..][..WORD].copy_from_slice(&1000u32.to_le_bytes());
    let row = database[DATABASE_HEADER..][..2 * WORD].to_vec();
    database.truncate(DATABASE_HEADER);
    // One for each of them, and room for what else the header names.
    database.extend(row.repeat(1002));
    let size = (database.len() as u32).to_le_bytes();
    database[..WORD].copy_from_slice(&size);
    assert!(matches!(Database::read(&database, Bulk::Joined(split.bulk)), Err(Error::Inconsistent(_))));
}

#[test]
fn a_row_of_no_segment_hides_none_after_it() {
    let split = clip("split, samples apart");
    let samples = Header::read(split.transforms).unwrap().samples;
    // The very last sample is never split off.
    let last = |bulk: &[u8]| {
        let database = Database::read(split.database, Bulk::Joined(bulk)).unwrap();
        poses(&Transforms::read(split.transforms, Some(&database)).unwrap()).split_off(samples - 4)
    };
    let mut bulk = split.bulk.to_vec();
    // Three words begin a chunk, and the last of a row's five says which segment it is of. This clip's rows are after the four
    // of another.
    bulk[(3 + 4 * 5 + 4) * WORD] += 1;
    assert_eq!(last(&bulk), last(split.bulk));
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
    let read = Transforms::read(clip("several segments").transforms, None).unwrap();
    let samples = poses(&read);
    let mut player = TransformPlayer::new();
    let mut out = vec![Transform::default(); read.tracks()];
    for (time, sample) in [(-1.0, 0), (f32::NAN, 0), (0.0, 0), (100.0, 96), (f32::INFINITY, 96)] {
        player.pose(&read, time, &mut out);
        assert_eq!(out, samples[sample], "at {time}");
    }
    player.sample(&read, usize::MAX, &mut out);
    assert_eq!(out, samples[96]);
}

#[test]
fn a_clip_that_wraps_goes_from_its_last_sample_to_its_first() {
    let bytes = clip("wraps").transforms;
    let read = Transforms::read(bytes, None).unwrap();
    let samples = poses(&read);
    // The last of the 45 samples made was the first again, and was left out.
    assert_eq!(samples.len(), 44);
    let mut player = TransformPlayer::new();
    let mut at = |sample: f32| {
        let mut out = vec![Transform::default(); read.tracks()];
        player.pose(&read, sample / 30.0, &mut out);
        out
    };
    assert_eq!(at(44.0), samples[0]);
    let between = at(43.5)[2].translation[1];
    let ends = [samples[43][2].translation[1], samples[0][2].translation[1]];
    assert!((between - (ends[0] + ends[1]) / 2.0).abs() < 1.0e-3 && ends[0] != ends[1], "{between} between {ends:?}");

    // ACL 2.0 has no such clips, and the flag means nothing there.
    let mut older = bytes.to_vec();
    older[VERSION] = 7;
    let header = Header::read(&older).unwrap();
    assert!(!header.wraps() && header.duration() < read.header().duration());
}

#[test]
fn bones_without_a_value_take_the_pose_the_skeleton_rests_in() {
    let mut read = Transforms::read(clip("standing").transforms, None).unwrap();
    assert!(!read.header().has_plain_rest());
    let above = Transform { translation: [0.0, 7.0, 0.0], ..Transform::default() };
    read.rest_at(&[above; 3]);
    let last = poses(&read).pop().unwrap();
    assert_eq!(last[..2], [above; 2]);
    // The bone that moves has a value of its own.
    assert!((last[2].translation[1] - 8.9).abs() < 0.01, "{last:?}");

    // One that is constant, and scales that no bone has.
    let mut read = Transforms::read(clip("one segment").transforms, None).unwrap();
    assert!(read.header().has_plain_rest());
    let before = poses(&read)[0].clone();
    let elsewhere = Transform { rotation: [1.0, 0.0, 0.0, 0.0], translation: [1.0, 2.0, 3.0], scale: [4.0; 3] };
    read.rest_at(&[elsewhere; 9]);
    let after = &poses(&read)[0];
    assert_eq!(after[0], elsewhere);
    assert_eq!(after[1], Transform { scale: [4.0; 3], ..before[1] });
}

#[test]
fn floats_of_the_first_version_of_2_1_have_the_bits_of_2_0() {
    // Only so do the tracks add up to the size of a sample that such clips state, and the original reads them wrongly.
    let mut bytes = clip("one float, by ACL 2.0").floats.to_vec();
    let values = |bytes: &[u8]| {
        let read = Floats::read(bytes, None).unwrap();
        let mut out = vec![0.0; read.pose_len()];
        FloatPlayer::new().sample(&read, 7, &mut out);
        out
    };
    let expected = values(&bytes);
    bytes[VERSION] = 8;
    assert_eq!(values(&bytes), expected);
    bytes[VERSION] = 9;
    assert!(matches!(Floats::read(&bytes, None), Err(Error::Inconsistent(_))));
}

#[test]
fn a_clip_without_samples_is_all_at_rest() {
    let mut bytes = clip("scaled").transforms.to_vec();
    bytes[SAMPLES..][..WORD].fill(0);
    let read = Transforms::read(&bytes, None).unwrap();
    let mut out = vec![Transform { scale: [9.0; 3], ..Transform::default() }; read.tracks()];
    TransformPlayer::new().pose(&read, 1.0, &mut out);
    assert_eq!(out, vec![Transform::default(); 35]);
    // A false number of tracks takes no memory that the buffer does not account for.
    bytes[TRACKS..][..WORD].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(Transforms::read(&bytes, None), Err(Error::Truncated)));
}

#[test]
#[should_panic(expected = "a slice of 3 transforms for a clip of 9 tracks")]
fn a_slice_of_another_length_is_a_mistake_of_the_program() {
    let read = Transforms::read(clip("one segment").transforms, None).unwrap();
    TransformPlayer::new().pose(&read, 0.0, &mut [Transform::default(); 3]);
}
