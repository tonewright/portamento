// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! The readers accept what the fuzzer starts from, and survive simple damage to it.

use spoilt::{seeds, READERS};

#[test]
fn every_seed_is_accepted_by_its_reader() {
    for (name, reader) in READERS {
        let seeds = seeds(name);
        assert!(!seeds.is_empty(), "{name}");
        for (n, seed) in seeds.iter().enumerate() {
            assert!(reader(seed), "seed {n} of {name}");
        }
    }
}

// The first words of a buffer hold its counts and offsets, and a clip's segments follow them.
const HEAD: usize = 64;

/// Where the buffers begin in an input of `split`: the clip, the database, and its samples.
fn buffers(name: &str, seed: &[u8]) -> Vec<usize> {
    if name == "clip" {
        return vec![0];
    }
    let size = |at: usize| u32::from_le_bytes(seed[at..][..4].try_into().unwrap()) as usize;
    // Two sizes come first, in a word each.
    vec![0, 8, 8 + size(0), 8 + size(0) + size(4)]
}

#[test]
fn a_buffer_cut_short_or_with_a_wrong_number_never_panics() {
    for (name, reader) in READERS {
        for seed in seeds(name) {
            for part in 0..16 {
                reader(&seed[..seed.len() * part / 16]);
            }
            let mut spoilt = seed.clone();
            for at in buffers(name, &seed).into_iter().flat_map(|from| (from..).step_by(4).take(HEAD)) {
                let Some(whole) = seed.get(at..at + 4) else { break };
                let number = u32::from_le_bytes(whole.try_into().unwrap());
                for wrong in [0, 1, number.wrapping_add(1), number.wrapping_sub(1), number ^ 1 << 16, 1 << 20, 1 << 31, u32::MAX] {
                    spoilt[at..at + 4].copy_from_slice(&wrong.to_le_bytes());
                    reader(&spoilt);
                }
                spoilt[at..at + 4].copy_from_slice(whole);
            }
        }
    }
}
