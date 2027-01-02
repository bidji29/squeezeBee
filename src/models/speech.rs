//! The speech model: whether the text stands inside a quotation. In the novels what is said stands between curly
//! quotes, which the transform writes as the bytes 6 (opening) and 7 (closing), and the words said differ from the
//! words around them, as does the mark that comes next: a closing quote comes only after an opening one.
//!
//! The model keeps that state itself, byte by byte: no quote seen yet, inside, outside. Two counts are kept at
//! each bit: one chosen by the state, the hash of the word being written (the context keeps it), the last byte and
//! the bits of this byte known so far; the other by all that and the word before as well. The second gives the
//! prediction once it has been seen often enough, the first until then. The counts are order 2's kind, scaled by
//! their counter as in the verse model, and share one table.

use alloc::vec::Vec;

use super::order4::{filled, moved, rates};
use crate::context::Context;

pub const OUTPUTS: usize = 1;

/// The counter stops here: from then on the count moves 1 / (LIMIT + 1.5) of the way.
const LIMIT: u32 = 60;

/// The low bits of a word hold the counter, the 22 above them the count.
const SEEN_BITS: u32 = 10;
const SEEN_MASK: u32 = (1 << SEEN_BITS) - 1;

/// The table holds 2^BITS counts, 16 MB.
const BITS: u32 = 22;

/// The second count gives the prediction from this many updates on.
const TRUST: u32 = 16;

/// An odd multiplier that sends each 32-bit context to its own 32-bit value, whose high bits are the slot.
const SPREAD: u32 = 0x9E37_79B1;

pub struct Model {
    counts: Vec<u32>,
    /// 131072 / (2 seen + 3), for each value of the counter.
    rates: Vec<u32>,
    /// 0: no quote seen yet; 1: inside a quotation; 2: outside, after one closed.
    state: u32,
    base: u32,
    base2: u32,
    slot: usize,
    slot2: usize,
}

impl Model {
    pub fn new() -> Self {
        Model {
            counts: filled(1 << 31, 1 << BITS),
            rates: rates(LIMIT),
            state: 0,
            base: 0,
            base2: 0,
            slot: 0,
            slot2: 0,
        }
    }

    /// The context has the word's hash, the word before's and the last byte: `history` is not read.
    pub fn predict(&mut self, cx: &Context, _history: &[u8], out: &mut [i32]) {
        if cx.bit == 0 {
            let last = cx.last4 & 0xFF;
            if last == 6 {
                self.state = 1;
            } else if last == 7 {
                self.state = 2;
            }
            self.base = cx.word.wrapping_mul(0x2545_F491) ^ (self.state << 8 | last).wrapping_mul(0x7FEB_352D);
            self.base2 = self.base ^ cx.before.wrapping_add(1).wrapping_mul(0x9E3D_2C8B);
        }
        let partial = cx.partial.wrapping_mul(0x632B_E5AB);
        self.slot = (self.base.wrapping_add(partial).wrapping_mul(SPREAD) >> (32 - BITS)) as usize;
        self.slot2 = (self.base2.wrapping_add(partial).wrapping_mul(SPREAD) >> (32 - BITS)) as usize;
        let second = self.counts[self.slot2];
        let word = if (second & SEEN_MASK) >= TRUST { second } else { self.counts[self.slot] };
        let seen = (word & SEEN_MASK) as i32;
        out[0] = cx.scale.stretch(word >> 20) * (96 - 48 * seen / LIMIT as i32) / 64;
    }

    pub fn update(&mut self, _cx: &Context, bit: u32) {
        self.counts[self.slot] = moved(self.counts[self.slot], bit, &self.rates, 22, SEEN_BITS, LIMIT);
        self.counts[self.slot2] = moved(self.counts[self.slot2], bit, &self.rates, 22, SEEN_BITS, LIMIT);
    }
}
