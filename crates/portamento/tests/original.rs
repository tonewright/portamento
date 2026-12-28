// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Every way the original stores a clip decodes to the original's own bits, on whichever processor this runs.

use clips::{MADE, MADE_POSES};
use portamento::{Bulk, Database, FloatMemory, FloatPlayer, Floats, Transform, TransformMemory, TransformPlayer, Transforms};

#[test]
fn every_kind_of_clip_decodes_to_the_bits_the_original_gives() {
    let mut poses = clips::poses(MADE_POSES);
    // One player and one memory for all of them, as a program that goes through many clips has.
    let (mut transform_player, mut float_player) = (TransformPlayer::new(), FloatPlayer::new());
    let (mut transform_memory, mut float_memory) = (TransformMemory::default(), FloatMemory::default());
    for clip in clips::clips(MADE) {
        let expected = poses.next().unwrap();
        assert!(!expected.is_empty(), "{}", clip.name);
        let bulk = if clip.bulk.is_empty() { Bulk::Inline } else { Bulk::Joined(clip.bulk) };
        let database = (!clip.database.is_empty()).then(|| Database::read(clip.database, bulk).unwrap());
        let database = database.as_ref();
        let transforms = (!clip.transforms.is_empty()).then(|| Transforms::read_in(&mut transform_memory, clip.transforms, database).unwrap());
        let floats = (!clip.floats.is_empty()).then(|| Floats::read_in(&mut float_memory, clip.floats, database).unwrap());
        for row in expected {
            let mut ours = vec![row[0]];
            if let Some(clip) = &transforms {
                let mut out = vec![Transform::default(); clip.tracks()];
                transform_player.pose(clip, row[0], &mut out);
                ours.extend(out.into_iter().flat_map(<[f32; 10]>::from));
            }
            if let Some(clip) = &floats {
                let mut out = vec![0.0; clip.pose_len()];
                float_player.pose(clip, row[0], &mut out);
                ours.extend(out);
            }
            let bits = |values: &[f32]| values.iter().map(|value| value.to_bits()).collect::<Vec<_>>();
            assert_eq!(bits(&ours), bits(&row), "{} at {}", clip.name, row[0]);
        }
        transform_memory = transforms.map_or(transform_memory, Transforms::into_memory);
        float_memory = floats.map_or(float_memory, Floats::into_memory);
    }
    assert!(poses.next().is_none());
}
