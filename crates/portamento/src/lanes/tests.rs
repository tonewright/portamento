// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Every kind of processor gives the bits plain arithmetic does.

use super::{portable::Portable, Eight, Processor, Spots, WIDTH};

/// Numbers that look random and are the same every time.
struct Numbers(u64);

impl Numbers {
    fn next(&mut self) -> u32 {
        // Knuth's multiplier, whose high bits are the better ones.
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (self.0 >> 32) as u32
    }

    fn below(&mut self, end: u32) -> u32 {
        ((u64::from(self.next()) * u64::from(end)) >> 32) as u32
    }

    fn floats(&mut self) -> Eight {
        // Of either sign, and mostly near one, with zeros among them.
        Eight(std::array::from_fn(|_| if self.below(16) == 0 { 0.0 } else { (self.next() as i32 as f32) * 2f32.powi(self.below(8) as i32 - 34) }))
    }
}

fn bits_of(eight: Eight) -> [u32; WIDTH] {
    // The sign of a number that is not one differs between processors, and nobody reads it.
    eight.0.map(|value| if value.is_nan() { f32::NAN.to_bits() } else { value.to_bits() })
}

fn matches_plain_arithmetic<P: Processor>() {
    let mut numbers = Numbers(1);
    let stream: Vec<u8> = (0..200).map(|_| numbers.next() as u8).collect();
    for _ in 0..2_000 {
        let [a, b, c, d] = std::array::from_fn(|_| numbers.floats());
        type Binary = fn(Eight, Eight) -> Eight;
        let binary: [(Binary, Binary); 8] = [
            (P::add, Portable::add),
            (P::sub, Portable::sub),
            (P::mul, Portable::mul),
            (P::div, Portable::div),
            (P::and, Portable::and),
            (P::xor, Portable::xor),
            (P::and_not, Portable::and_not),
            (P::equal, Portable::equal),
        ];
        for (n, (ours, plain)) in binary.into_iter().enumerate() {
            assert_eq!(bits_of(ours(a, b)), bits_of(plain(a, b)), "{n} of {a:?} and {b:?}");
        }
        assert_eq!(bits_of(P::sqrt(a)), bits_of(Portable::sqrt(a)));
        let vectors = P::transposed([a, b, c, d]);
        assert_eq!(vectors, Portable::transposed([a, b, c, d]));

        // Any byte can be named by a file, and half are in or just past the numbers that mean something. The places add up past
        // 32 bits at the end.
        let named = std::array::from_fn(|_| numbers.below(256) as u8 % if numbers.below(2) == 0 { 34 } else { 255 });
        assert_eq!(bits_of(P::from_bytes(named)), bits_of(Portable::from_bytes(named)));
        for (components, mark) in [(1, 32), (3, 31), (3, 32), (4, 32)] {
            let at = if numbers.below(4) == 0 { u32::MAX - 100 } else { numbers.below(1_000) };
            assert_eq!(P::places(at, components, named, mark), Portable::places(at, components, named, mark));
        }

        // Some begin inside the stream's last bytes, and some past them.
        let from = numbers.below(stream.len() as u32 * 8 + 100) as usize;
        let spots = Portable::places(numbers.below(500), 3, named, 32).spots;
        assert_eq!(P::one(&stream, from, &spots), Portable::one(&stream, from, &spots));
        assert_eq!(P::three(&stream, from, &spots), Portable::three(&stream, from, &spots));
    }
}

#[test]
fn the_processor_every_target_has_matches_plain_arithmetic() {
    matches_plain_arithmetic::<super::Baseline>();
}

#[cfg(target_arch = "x86_64")]
#[test]
fn avx2_matches_plain_arithmetic() {
    if super::Avx2::is_here() {
        matches_plain_arithmetic::<super::Avx2>();
    }
}

#[test]
fn values_are_big_endian_with_no_padding_and_zeros_past_the_end() {
    let stream = [0b1010_1100, 0b0101_0011, 0b1111_0000];
    let form = |bits: u8, before: u8| bits * 8 + before;
    let spots = Spots { byte: 0, after: [0, 0, 2, 0, 0, 0, 0, 0], form: [form(4, 0), form(5, 3), form(7, 0), 0, 0, 0, 0, 0] };
    let [x, y, z] = Portable::three(&stream, 0, &spots);
    let track = |n: usize| [x.0[n], y.0[n], z.0[n]];
    assert_eq!([track(0), track(1), track(2), track(3)], [[10.0, 12.0, 5.0], [12.0, 10.0, 15.0], [120.0, 0.0, 0.0], [0.0; 3]]);
}
