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

// The first words hold the counts and offsets.
const HEAD: usize = 64;

#[test]
fn a_buffer_cut_short_or_with_a_wrong_number_never_panics() {
    for (name, reader) in READERS {
        for seed in seeds(name) {
            for part in 0..16 {
                reader(&seed[..seed.len() * part / 16]);
            }
            for word in 0..HEAD.min(seed.len() / 4) {
                let mut spoilt = seed.clone();
                let number = u32::from_le_bytes(seed[word * 4..][..4].try_into().unwrap());
                for wrong in [0, 1, number.wrapping_add(1), number.wrapping_sub(1), number ^ 1 << 16, 1 << 20, 1 << 31, u32::MAX] {
                    spoilt[word * 4..][..4].copy_from_slice(&wrong.to_le_bytes());
                    reader(&spoilt);
                }
            }
        }
    }
}
