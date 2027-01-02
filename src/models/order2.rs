//! Order 2: the two bytes before, and the bits of this byte known so far, choose one slot among 2^24.
//!
//! A slot is one 32-bit word that holds two counts, which adapt at two speeds, and a counter:
//! - on top, a fast count of 10 bits, which moves 1 / 2^FAST of the way towards each bit it sees: it follows
//!   what the context did lately;
//! - below it, a slow count of 16 bits, which moves fast while it is new and slower as evidence grows: its first
//!   bit takes it two thirds of the way, the next ones 1 / (seen + 1.5) of the way, until the counter reaches
//!   LIMIT and the rate stays there;
//! - at the bottom, the counter of the bits seen, 6 bits.
//!
//! The model gives one prediction, the average of both counts stretched: the mixer reads some models by their
//! place among the predictions, and this file comes first, so one prediction more would move all the others.
//!
//! The counter also says how much this model's word is worth beside the longer contexts': where a count has
//! seen little, the longer contexts have seen less and this one is listened to; where it has seen much, they
//! know better. So the stretched prediction is scaled down, from 56/64 for a new count to 24/64 at LIMIT.
//!
//! A model is a file of this folder. The build finds it by its name, with no list to add it to. It gives:
//! `OUTPUTS`, how many predictions it makes at each bit; `Model::new()`; `predict`, which writes its predictions,
//! stretched, for the bit to come; `update`, which is told that bit before the context moves on.

use alloc::vec::Vec;

use super::order4::{filled, moved, rates, set, word};
use crate::context::Context;

pub const OUTPUTS: usize = 1;

/// The fast count moves 1 / 2^FAST of the way.
const FAST: u32 = 1;

/// The counter stops here: from then on the slow count moves 1 / (LIMIT + 1.5) of the way.
const LIMIT: u32 = 60;

const SEEN_BITS: u32 = 6;
const SEEN_MASK: u32 = (1 << SEEN_BITS) - 1;
const SLOW_BITS: u32 = 16;
const FAST_SHIFT: u32 = SEEN_BITS + SLOW_BITS;
const FAST_BITS: u32 = 32 - FAST_SHIFT;

/// A slot that has seen nothing: both counts at one half.
const EMPTY: u32 = (1 << 31) | (1 << (FAST_SHIFT - 1));

pub struct Model {
    counts: Vec<u32>,
    /// 65536 / (seen + 1.5), for each value of the counter.
    rates: Vec<u32>,
    slot: usize,
    /// The slot's word, as `predict` read it: nothing changes it before `update`.
    word: u32,
}

impl Model {
    pub fn new() -> Self {
        Model { counts: filled(EMPTY, 1 << 24), rates: rates(LIMIT), slot: 0, word: 0 }
    }

    /// `history` holds the whole bytes coded so far (this model looks at the last two, which the context has).
    pub fn predict(&mut self, cx: &Context, _history: &[u8], out: &mut [i32]) {
        self.slot = (((cx.last4 & 0xFFFF) as usize) << 8) | cx.partial as usize;
        let word = word(&self.counts, self.slot);
        self.word = word;
        let seen = (word & SEEN_MASK) as i32;
        // Both counts as probabilities out of 4096, stretched, and their average.
        let fast = cx.scale.stretch((word >> FAST_SHIFT) << (12 - FAST_BITS));
        let slow = cx.scale.stretch((word >> (FAST_SHIFT - 12)) & 0xFFF);
        out[0] = (fast + slow) / 2 * (56 - 32 * seen / LIMIT as i32) / 64;
    }

    pub fn update(&mut self, _cx: &Context, bit: u32) {
        let word = self.word;
        let fast = word >> FAST_SHIFT;
        let fast = if bit == 1 { fast + (((1 << FAST_BITS) - fast) >> FAST) } else { fast - (fast >> FAST) };
        // The slow count and the counter move as every model's do.
        set(&mut self.counts, self.slot, (fast << FAST_SHIFT) | moved(word, bit, &self.rates, SLOW_BITS, SEEN_BITS, LIMIT));
    }
}
