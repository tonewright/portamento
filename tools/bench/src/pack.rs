//! A file of many clips: `PACK`, their count, then for each four sizes (transforms, floats, database, its samples), the
//! length of its name, the name, and the four parts at multiples of 16 from the file's start.

pub struct Clip<'a> {
    pub name: &'a str,
    pub transforms: &'a [u8],
    pub floats: &'a [u8],
    pub database: &'a [u8],
    pub bulk: &'a [u8],
}

pub fn clips(bytes: &[u8]) -> Vec<Clip<'_>> {
    let mut at = 8;
    let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    (0..u32_at(4))
        .map(|_| {
            let sizes: [usize; 5] = std::array::from_fn(|n| u32_at(at + n * 4));
            at += 20;
            let name = std::str::from_utf8(&bytes[at..at + sizes[4]]).unwrap();
            at += sizes[4];
            let [transforms, floats, database, bulk] = std::array::from_fn(|n| {
                let from = at.next_multiple_of(16);
                at = from + sizes[n];
                &bytes[from..at]
            });
            Clip { name, transforms, floats, database, bulk }
        })
        .collect()
}
