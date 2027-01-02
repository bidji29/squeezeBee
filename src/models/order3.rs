//! Order 3: the three bytes before, and the bits of this byte known so far, choose one slot.
//! The four values together are 32 bits, too many for a table of their own: a multiplication spreads them
//! over 2^BITS slots. The multiplication sends each context to its own 32-bit value, whose high bits are the
//! slot and whose low bits the slot does not use: CHECK_BITS of them are kept in the slot, so that a context
//! knows the slot for its own. A context that finds another's check there says nothing (one half, either way)
//! and, when the bit is known, takes the slot over from scratch: a collision is not taken for evidence.
//!
//! A slot is one 32-bit word that holds the check, two counts, which adapt at two speeds, and a counter:
//! - on top, the check;
//! - below it, a fast count of FAST_BITS bits, which moves a quarter of the way towards each bit it sees: it
//!   follows what the context did lately;
//! - below it, a slow count of SLOW_BITS bits, which moves fast while it is new and slower as evidence grows,
//!   as order 2's does: 1 / (seen + 1.5) of the way, until the counter reaches LIMIT and the rate stays there;
//! - at the bottom, the counter of the bits seen, SEEN_BITS bits.
//!
//! The model gives both counts as predictions, stretched, and the mixer weighs them.

use alloc::vec::Vec;

use super::order4::{filled, moved, put, rates, set, word};
use crate::context::Context;

pub const OUTPUTS: usize = 2;

/// The fast count moves 1 / 2^FAST of the way.
const FAST: u32 = 2;

/// The counter stops here: from then on the slow count moves 1 / (LIMIT + 1.5) of the way.
const LIMIT: u32 = 63;

const CHECK_BITS: u32 = 8;
const SEEN_BITS: u32 = 6;
const SLOW_BITS: u32 = 12;
const FAST_BITS: u32 = 6;
const FAST_SHIFT: u32 = SEEN_BITS + SLOW_BITS;
const CHECK_SHIFT: u32 = 32 - CHECK_BITS;

/// The table holds 2^BITS slots, 64 MB (measured on the corpus: 2^22 made too many contexts share a slot).
const BITS: u32 = 24;

/// An odd multiplier near 2^32 divided by the golden ratio: it sends the 2^32 contexts each to its own
/// 32-bit value, whose high bits are the slot and whose low bits hold the check.
const SPREAD: u32 = 0x9E37_79B1;

/// A slot that has seen nothing: a check of 0, both counts at one half.
const EMPTY: u32 = (1 << (FAST_SHIFT + FAST_BITS - 1)) | (1 << (SEEN_BITS + SLOW_BITS - 1));

pub struct Model {
    slots: Vec<u32>,
    /// 131072 / (2 seen + 3), for each value of the counter.
    rates: Vec<u32>,
    slot: usize,
    /// The check of the context being coded, already in its place at the top of a word.
    check: u32,
    /// What `own` gave at `predict`: nothing changes the slot before `update`.
    word: u32,
}

impl Model {
    pub fn new() -> Self {
        Model { slots: filled(EMPTY, 1 << BITS), rates: rates(LIMIT), slot: 0, check: 0, word: 0 }
    }

    /// The slot's word if the context is its own, else a slot that has seen nothing.
    fn own(&self) -> u32 {
        let word = word(&self.slots, self.slot);
        if (word ^ self.check) >> CHECK_SHIFT == 0 { word } else { EMPTY }
    }

    /// `history` holds the whole bytes coded so far (this model looks at the last three, which the context has).
    pub fn predict(&mut self, cx: &Context, _history: &[u8], out: &mut [i32]) {
        let spread = ((cx.last4 << 8) | cx.partial).wrapping_mul(SPREAD);
        self.slot = (spread >> (32 - BITS)) as usize;
        self.check = spread << BITS >> CHECK_SHIFT << CHECK_SHIFT;
        let word = self.own();
        self.word = word;
        // Both counts as probabilities out of 4096.
        put(
            out,
            cx.scale.stretch(((word >> FAST_SHIFT) & ((1 << FAST_BITS) - 1)) << (12 - FAST_BITS)),
            cx.scale.stretch((word >> (SEEN_BITS + SLOW_BITS - 12)) & 0xFFF),
        );
    }

    pub fn update(&mut self, _cx: &Context, bit: u32) {
        let word = self.word;
        let fast = (word >> FAST_SHIFT) & ((1 << FAST_BITS) - 1);
        let fast = if bit == 1 { fast + (((1 << FAST_BITS) - fast) >> FAST) } else { fast - (fast >> FAST) };
        // The slow count and the counter move as every model's do.
        let word = self.check | (fast << FAST_SHIFT) | moved(word, bit, &self.rates, SLOW_BITS, SEEN_BITS, LIMIT);
        set(&mut self.slots, self.slot, word);
    }
}
