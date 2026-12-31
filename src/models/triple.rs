//! The triple model: the two words before (their hashes, which the context keeps), the word being written so far
//! (its hash) and the bits of this byte known so far choose one count. The pair model knows one word before; after
//! "I pray you" or "said Mr. " this one has seen what follows the two words, where the pair model mixes every
//! word that ever followed the last one.
//!
//! The slots, their counts, their checks, the hash and the two predictions are order 4's (`Checked`). Triples of words
//! are many more than pairs and most are seen once or twice, so a count says little until it has seen a few bits.

use super::order4::Checked;
use crate::context::Context;

pub const OUTPUTS: usize = 2;

/// The table holds 2^BITS slots, as the pair model's.
const BITS: u32 = 24;

pub struct Model {
    table: Checked,
}

impl Model {
    pub fn new() -> Self {
        Model { table: Checked::new(BITS) }
    }

    /// The context has the three hashes: `history` is not read.
    pub fn predict(&mut self, cx: &Context, _history: &[u8], out: &mut [i32]) {
        let words = cx.before2.wrapping_mul(0x7FEB_352D) ^ cx.before;
        self.table.predict((words as u64) << 32 | cx.word as u64, cx, out);
    }

    pub fn update(&mut self, _cx: &Context, bit: u32) {
        self.table.update(bit);
    }
}
