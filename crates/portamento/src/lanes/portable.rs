use std::array::from_fn;

macro_rules! binary {
    ($($name:ident $op:tt),*) => {$(
        #[inline(always)]
        pub fn $name(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
            from_fn(|n| a[n] $op b[n])
        }
    )*};
}
binary!(add +, sub -, mul *, div /);

macro_rules! bitwise {
    ($($name:ident $op:expr),*) => {$(
        #[inline(always)]
        pub fn $name(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
            let op: fn(u32, u32) -> u32 = $op;
            from_fn(|n| f32::from_bits(op(a[n].to_bits(), b[n].to_bits())))
        }
    )*};
}
bitwise!(and |a, b| a & b, xor |a, b| a ^ b, and_not |a, b| a & !b);

/// All the bits of each lane that is equal.
#[inline(always)]
pub fn equal(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    from_fn(|n| f32::from_bits(if a[n] == b[n] { u32::MAX } else { 0 }))
}

#[inline(always)]
pub fn sqrt(a: [f32; 4]) -> [f32; 4] {
    a.map(f32::sqrt)
}

#[inline(always)]
pub fn from_bytes(bytes: [u8; 4]) -> [f32; 4] {
    bytes.map(f32::from)
}

#[inline(always)]
pub fn from_ints(ints: [i32; 4]) -> [f32; 4] {
    ints.map(|n| n as f32)
}

#[inline(always)]
pub fn transposed(rows: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    from_fn(|n| rows.map(|row| row[n]))
}

/// The parts of [`super::Places`], with two to the power of each one's bits in place of its scale. Whole floats have no
/// bits here.
#[inline(always)]
pub fn places(mut at: u32, components: u32, bits: [u8; 4], raw_mark: u8) -> ([u32; 4], u32, u8, [f32; 4]) {
    let (mut first, mut raw, mut powers) = ([0; 4], 0, [1.0; 4]);
    for (n, bits) in bits.into_iter().enumerate() {
        first[n] = at;
        if bits == raw_mark {
            raw |= 1 << n;
            at += components * 32;
        } else {
            powers[n] = f32::from_bits((u32::from(bits) + 127) << 23);
            at += components * u32::from(bits);
        }
    }
    (first, at, raw, powers)
}
