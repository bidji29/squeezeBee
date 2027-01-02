//! The speech model: whether the text stands inside a quotation. In the novels what is said stands between curly
//! quotes, which the transform writes as the bytes 6 (opening) and 7 (closing), and the words said differ from the
//! words around them, as does the mark that comes next: a closing quote comes only after an opening one.
//!
//! The model keeps that state itself, byte by byte: no quote seen yet, inside, outside. One count is chosen at
//! each bit by the state, the hash of the word being written (the context keeps it), the last byte and the bits
//! of this byte known so far. The count is order 2's kind, in a table of the verse model's, which keeps it.

use super::verse::Counts;
use crate::context::Context;

pub const OUTPUTS: usize = 1;

pub struct Model {
    counts: Counts,
    /// 0: no quote seen yet; 1: inside a quotation; 2: outside, after one closed.
    state: u32,
    base: u32,
}

impl Model {
    pub fn new() -> Self {
        Model { counts: Counts::new(), state: 0, base: 0 }
    }

    /// The context has the word's hash and the last byte: `history` is not read.
    pub fn predict(&mut self, cx: &Context, _history: &[u8], out: &mut [i32]) {
        if cx.bit == 0 {
            let last = cx.last4 & 0xFF;
            if last == 6 {
                self.state = 1;
            } else if last == 7 {
                self.state = 2;
            }
            self.base = cx.word.wrapping_mul(0x2545_F491) ^ (self.state << 8 | last).wrapping_mul(0x7FEB_352D);
        }
        let said = self.counts.predict(self.base, cx);
        if let [first, ..] = out {
            *first = said;
        }
    }

    pub fn update(&mut self, _cx: &Context, bit: u32) {
        self.counts.update(bit);
    }
}
