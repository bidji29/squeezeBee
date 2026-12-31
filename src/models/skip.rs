//! The skip model: the word before the last one (its hash, which the context keeps), the word being written so far
//! (its hash) and the bits of this byte known so far choose one count. The last word is left out: after "the king
//! of" and "the queen of" the triple model has two contexts and the pair model only "of", where this one has "the"
//! and what follows two words later. Where no letter of a word is written yet, the last byte stands for it: a space,
//! a mark, or a word written as one byte.
//!
//! The slots, their counts and their checks are order 4's (`Checked`), as in the pair and the triple models, and so
//! are the two predictions: the count's, stretched, and the same scaled by how much the count has seen.

use super::order4::Checked;
use crate::context::Context;

pub const OUTPUTS: usize = 2;

/// The table holds 2^BITS slots.
const BITS: u32 = 24;

pub struct Model {
    table: Checked,
    /// What the whole bytes say of the context, worked out at a byte's start.
    base: u32,
}

impl Model {
    pub fn new() -> Self {
        Model { table: Checked::new(BITS), base: 0 }
    }

    /// The context has the two hashes and the last byte: `history` is not read.
    pub fn predict(&mut self, cx: &Context, _history: &[u8], out: &mut [i32]) {
        if cx.bit == 0 {
            let now = if cx.word == 0 { cx.last4 & 0xFF } else { cx.word };
            self.base = (cx.before2.rotate_left(13) ^ now).wrapping_mul(0x9E37_79B1);
        }
        self.table.predict(self.base, cx, out);
    }

    pub fn update(&mut self, _cx: &Context, bit: u32) {
        self.table.update(bit);
    }
}
