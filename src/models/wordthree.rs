//! The third-word model: the third and the second word before the one being written (their hashes), the word being
//! written so far (its hash) and the bits of this byte known so far choose one count. The last word is left out, as
//! in the skip model, which has the second word alone: this one has a word earlier too. (The third word alone, with
//! the second left out as well, was measured on the corpus: 915 bytes saved, where this saves 1,054.) Where no letter
//! of a word is written yet, the last byte stands for it, as in the skip model.
//!
//! The context keeps the hashes of the two words before; this model keeps the third itself. It watches each byte as
//! it comes, as the context does: a byte of no word that closes a word moves `before2` back, and the one it held
//! before is the third word.
//!
//! The slots, their counts, their checks, the hash and the two predictions are order 4's (`Checked`), as in the pair,
//! skip and triple models.

use super::order4::Checked;
use crate::context::Context;

pub const OUTPUTS: usize = 2;

/// The table holds 2^BITS slots, 8 MB.
const BITS: u32 = 21;

pub struct Model {
    table: Checked,
    /// The hash of the third word before the one being written, 0 if none yet.
    before3: u32,
    /// What the context's `before2` was at the byte before.
    was: u32,
    /// Whether a word is open: a byte of a word, or a word written as one byte, came since the last other byte.
    open: bool,
}

impl Model {
    pub fn new() -> Self {
        Model { table: Checked::new(BITS), before3: 0, was: 0, open: false }
    }

    /// The context has the word's hash and the last byte: `history` is not read.
    pub fn predict(&mut self, cx: &Context, _history: &[u8], out: &mut [i32]) {
        if cx.bit == 0 {
            let byte = cx.last4 & 0xFF;
            if is_word(byte) || byte >= 128 {
                self.open = true;
            } else if self.open {
                self.before3 = self.was;
                self.open = false;
            }
            self.was = cx.before2;
        }
        let now = if cx.word == 0 { cx.last4 & 0xFF } else { cx.word };
        self.table.predict(((self.before3.wrapping_mul(0x7FEB_352D) ^ cx.before2) as u64) << 32 | now as u64, cx, out);
    }

    pub fn update(&mut self, _cx: &Context, bit: u32) {
        self.table.update(bit);
    }
}

/// A byte of a word, as the context counts it: a letter, or an apostrophe (the plain one, or the curly one as the
/// transform writes it).
fn is_word(byte: u32) -> bool {
    (byte | 0x20).wrapping_sub(0x61) < 26 || byte == 0x27 || byte == 4
}
