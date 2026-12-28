// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a player keeps from one pose to the next.

use crate::packed::Pack;
use crate::timeline::{Key, Span, Timeline};

/// The last two samples decoded, and how the segment decoded last is packed. Playing forwards or backwards decodes each
/// sample once, however many poses fall between two of them.
#[derive(Clone, Debug, Default)]
pub(crate) struct Kept<const C: usize, T> {
    clip: Option<u64>,
    segment: Option<u32>,
    packs: Vec<Pack<C>>,
    samples: [(Option<Key>, Vec<T>); 2],
}

impl<const C: usize, T: Copy + Default> Kept<C, T> {
    /// Both samples of a span of a clip with so many `eights` of moving tracks. `prepare` says how a segment is packed, and
    /// `decode` unpacks one sample of it; each is asked only for what is not at hand.
    pub fn load(
        &mut self,
        timeline: &Timeline,
        eights: usize,
        span: &Span,
        prepare: impl Fn(u32, &mut [Pack<C>]),
        decode: impl Fn(&[Pack<C>], Key, &mut [T]),
    ) -> [&[T]; 2] {
        let Self { clip, segment, packs, samples } = self;
        if *clip != Some(timeline.id) {
            (*clip, *segment) = (Some(timeline.id), None);
            packs.resize(eights, Pack::default());
            for (held, values) in &mut *samples {
                *held = None;
                values.resize(eights, T::default());
            }
        }
        let [first, second] = span.keys;
        if samples[0].0 != Some(first) && (samples[1].0 == Some(first) || samples[0].0 == Some(second)) {
            samples.swap(0, 1);
        }
        // The second is not looked at where the pose falls on the first.
        let wanted = if span.alpha == 0.0 { 1 } else { 2 };
        for ((held, values), key) in samples.iter_mut().zip([first, second]).take(wanted) {
            if *held != Some(key) {
                if *segment != Some(key.segment) {
                    prepare(key.segment, packs);
                    *segment = Some(key.segment);
                }
                decode(packs, key, values);
                *held = Some(key);
            }
        }
        [&samples[0].1, &samples[1].1]
    }
}
