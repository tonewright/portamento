// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Every way the original stores a clip decodes to the original's own bits, on whichever processor this runs.

use clips::{Clip, MADE, MADE_POSES};
use portamento::{Bulk, Database, Floats, Transform, Transforms};

fn database<'a>(clip: &Clip<'a>) -> Option<Database<'a>> {
    let bulk = if clip.bulk.is_empty() { Bulk::Inline } else { Bulk::Joined(clip.bulk) };
    (!clip.database.is_empty()).then(|| Database::read(clip.database, bulk).unwrap())
}

#[test]
fn every_kind_of_clip_decodes_to_the_bits_the_original_gives() {
    let mut poses = clips::poses(MADE_POSES);
    for clip in clips::clips(MADE) {
        let expected = poses.next().unwrap();
        assert!(!expected.rows.is_empty(), "{}", clip.name);
        let database = database(&clip);
        let transforms = (!clip.transforms.is_empty()).then(|| Transforms::read(clip.transforms, database.as_ref()).unwrap());
        let floats = (!clip.floats.is_empty()).then(|| Floats::read(clip.floats, database.as_ref()).unwrap());
        let mut of_transforms = transforms.as_ref().map(Transforms::player);
        let mut of_floats = floats.as_ref().map(Floats::player);
        for row in expected.rows {
            let mut ours = vec![row[0]];
            if let Some(player) = &mut of_transforms {
                let mut out = vec![Transform::default(); expected.transforms / 10];
                player.pose(row[0], &mut out);
                ours.extend(out.iter().flat_map(|t| t.rotation.into_iter().chain(t.translation).chain(t.scale)));
            }
            if let Some(player) = &mut of_floats {
                let mut out = vec![0.0; row.len() - ours.len()];
                player.pose(row[0], &mut out);
                ours.extend(out);
            }
            let bits = |values: &[f32]| values.iter().map(|value| value.to_bits()).collect::<Vec<_>>();
            assert_eq!(bits(&ours), bits(&row), "{} at {}", clip.name, row[0]);
        }
    }
    assert!(poses.next().is_none());
}
