// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Every way the original stores a clip decodes to the original's own bits, on whichever processor this runs.

use clips::{MADE, MADE_POSES};
use portamento::{Bulk, Database, FloatPlayer, Floats, Transform, TransformPlayer, Transforms};

#[test]
fn every_kind_of_clip_decodes_to_the_bits_the_original_gives() {
    let mut poses = clips::poses(MADE_POSES);
    // One player for all of them, as a program that goes through many clips has.
    let (mut transform_player, mut float_player) = (TransformPlayer::new(), FloatPlayer::new());
    for clip in clips::clips(MADE) {
        let expected = poses.next().unwrap();
        assert!(!expected.rows.is_empty(), "{}", clip.name);
        let bulk = if clip.bulk.is_empty() { Bulk::Inline } else { Bulk::Joined(clip.bulk) };
        let database = (!clip.database.is_empty()).then(|| Database::read(clip.database, bulk).unwrap());
        let transforms = (!clip.transforms.is_empty()).then(|| Transforms::read(clip.transforms, database.as_ref()).unwrap());
        let floats = (!clip.floats.is_empty()).then(|| Floats::read(clip.floats, database.as_ref()).unwrap());
        for row in expected.rows {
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
    }
    assert!(poses.next().is_none());
}
