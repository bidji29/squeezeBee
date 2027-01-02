//! Order 1: the byte before, and the bits of this byte known so far, choose one probability among 2^16.
//! Each is a count of 22 bits kept with a small counter of the bits it has seen (10 bits, in one 32-bit word), which
//! moves as order 2's did: 1 / (seen + 1.5) of the way, until the counter reaches LIMIT.
//!
//! It took the place of order 2, the model that paid least (measured on the whole corpus, each model left out in
//! turn: order 2 alone cost 1,779 bytes). Its contexts are few and each sees much, so the counter goes to the top of
//! its bits, and its prediction goes to the mixer as it is, unscaled (both measured: 60 and scaled, as order 2's,
//! did 1,034 bytes worse).

use alloc::vec::Vec;

use super::order4::{filled, moved, rates};
use crate::context::Context;

pub const OUTPUTS: usize = 1;

/// The counter stops here: from then on a count moves 1 / (LIMIT + 1.5) of the way.
const LIMIT: u32 = 1023;

/// The low bits of a word hold the counter, the 22 above them the count.
const SEEN_BITS: u32 = 10;

pub struct Model {
    counts: Vec<u32>,
    /// 131072 / (2 seen + 3), for each value of the counter.
    rates: Vec<u32>,
    slot: usize,
}

impl Model {
    pub fn new() -> Self {
        Model { counts: filled(1 << 31, 1 << 16), rates: rates(LIMIT), slot: 0 }
    }

    /// The context has the last byte: `history` is not read.
    pub fn predict(&mut self, cx: &Context, _history: &[u8], out: &mut [i32]) {
        self.slot = (((cx.last4 & 0xFF) as usize) << 8) | cx.partial as usize;
        out[0] = cx.scale.stretch(self.counts[self.slot] >> 20);
    }

    pub fn update(&mut self, _cx: &Context, bit: u32) {
        self.counts[self.slot] = moved(self.counts[self.slot], bit, &self.rates, 22, SEEN_BITS, LIMIT);
    }
}
