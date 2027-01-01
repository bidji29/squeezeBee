//! The word model: the word being written so far (its hash, which the context keeps) and the bits of this byte
//! known so far choose one slot. After "ki" it has seen what follows "ki" at the start of a word, whatever
//! came before the word; orders 2 and 3 see only the last letters, and not where the word began.
//!
//! A slot is one 32-bit word that holds two counts, which adapt at two speeds, and a counter, as order 3's does:
//! - on top, a fast count of FAST_BITS bits, which moves 1 / 2^FAST of the way towards each bit it sees: it
//!   follows what the context did lately;
//! - below it, a slow count of SLOW_BITS bits, which moves fast while it is new and slower as evidence grows:
//!   1 / (seen + 1.5) of the way, until the counter reaches LIMIT and the rate stays there;
//! - at the bottom, the counter of the bits seen, 6 bits.
//! The hash and the bits are spread over 2^BITS slots by a multiplication, as in order 3, and two contexts that
//! land on the same slot share it.
//!
//! The model gives both counts as predictions, stretched, and the mixer weighs them. As in order 2, the counter
//! says what the predictions are worth beside the others': both are scaled from 96/64 for a new slot down to
//! 48/64 at LIMIT (measured on the corpus: the best of those tried, as is FAST).

use alloc::vec::Vec;

use super::order4::{filled, moved, put, rates, set, word};
use crate::context::Context;

pub const OUTPUTS: usize = 2;

/// The fast count moves 1 / 2^FAST of the way.
const FAST: u32 = 3;

/// The counter stops here: from then on the slow count moves 1 / (LIMIT + 1.5) of the way.
const LIMIT: u32 = 60;

const SEEN_BITS: u32 = 6;
const SEEN_MASK: u32 = (1 << SEEN_BITS) - 1;
const SLOW_BITS: u32 = 16;
const FAST_SHIFT: u32 = SEEN_BITS + SLOW_BITS;
const FAST_BITS: u32 = 32 - FAST_SHIFT;

/// The table holds 2^BITS slots, 128 MB (measured on the corpus: words and their bits are many, and 2^22 and 2^24
/// slots made them share more than this).
const BITS: u32 = 25;

/// An odd multiplier that sends each 32-bit context to its own 32-bit value, whose high bits are the slot.
const SPREAD: u32 = 0x9E37_79B1;

/// A slot that has seen nothing: both counts at one half.
const EMPTY: u32 = (1 << 31) | (1 << (FAST_SHIFT - 1));

pub struct Model {
    slots: Vec<u32>,
    /// 131072 / (2 seen + 3), for each value of the counter.
    rates: Vec<u32>,
    slot: usize,
    /// The slot of the same context and whether the word began with a capital (CAP or UP before it).
    second: usize,
    capital: u32,
}

impl Model {
    pub fn new() -> Self {
        Model { slots: filled(EMPTY, 1 << BITS), rates: rates(LIMIT), slot: 0, second: 0, capital: 0 }
    }

    fn at(&self, slot: usize) -> (u32, i32) {
        let word = word(&self.slots, slot);
        (word, 96 - 48 * (word & SEEN_MASK) as i32 / LIMIT as i32)
    }

    /// The context has the word's hash: `history` is not read. The slow count comes from the word's own slot,
    /// the fast one from the slot that also knows the capital (measured on the corpus: better than the capital
    /// in the one slot, or the slow count from the second).
    pub fn predict(&mut self, cx: &Context, _history: &[u8], out: &mut [i32]) {
        if cx.word == 0 && cx.partial == 1 {
            // The transform's markers: CAP is 2, UP is 3.
            self.capital = (cx.last4 & 0xFE == 2) as u32;
        }
        let context = cx.word.wrapping_add(cx.partial.wrapping_mul(0x632B_E5AB));
        self.slot = (context.wrapping_mul(SPREAD) >> (32 - BITS)) as usize;
        let second = context ^ (self.capital + 1).wrapping_mul(0x7F4A_7C15);
        self.second = (second.wrapping_mul(SPREAD) >> (32 - BITS)) as usize;
        let (own, worth) = self.at(self.slot);
        let (known, known_worth) = self.at(self.second);
        // Both counts as probabilities out of 4096.
        put(
            out,
            cx.scale.stretch((known >> (FAST_SHIFT - 12)) & 0xFFF) * known_worth / 64,
            cx.scale.stretch(own >> (32 - 12)) * worth / 64,
        );
    }

    fn step(&mut self, slot: usize, bit: u32) {
        let word = word(&self.slots, slot);
        let fast = word >> FAST_SHIFT;
        let fast = if bit == 1 { fast + (((1 << FAST_BITS) - fast) >> FAST) } else { fast - (fast >> FAST) };
        // The slow count and the counter move as every model's do.
        let word = (fast << FAST_SHIFT) | moved(word, bit, &self.rates, SLOW_BITS, SEEN_BITS, LIMIT);
        set(&mut self.slots, slot, word);
    }

    pub fn update(&mut self, _cx: &Context, bit: u32) {
        self.step(self.slot, bit);
        if self.second != self.slot {
            self.step(self.second, bit);
        }
    }
}
