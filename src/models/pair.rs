//! The pair model: the word before (its hash, which the context keeps), the word being written so far (its
//! hash) and the bits of this byte known so far choose one count. After "of " it has seen which words follow
//! "of", and after "of t" which of them start with a t; the word model knows the word so far and not the one
//! before, and the orders see the word before only when it is short enough to be in their bytes.
//!
//! The slots, their counts, their checks, the hash and the two predictions are order 4's (`Checked`). Pairs of words
//! are many and most are seen a few times: a collision taken for evidence would cost more here than anywhere.

use super::order4::Checked;
use crate::context::Context;

pub const OUTPUTS: usize = 2;

/// The table holds 2^BITS slots.
const BITS: u32 = 24;

pub struct Model {
    table: Checked,
}

impl Model {
    pub fn new() -> Self {
        Model { table: Checked::new(BITS) }
    }

    /// The context has the two hashes: `history` is not read.
    pub fn predict(&mut self, cx: &Context, _history: &[u8], out: &mut [i32]) {
        self.table.predict((cx.before as u64) << 32 | cx.word as u64, cx, out);
    }

    pub fn update(&mut self, _cx: &Context, bit: u32) {
        self.table.update(bit);
    }
}
