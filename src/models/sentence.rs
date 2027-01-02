//! The sentence model: where the sentence stands. The last mark of punctuation seen (none yet, a comma, a colon or a
//! semicolon, a full stop, a question mark, an exclamation mark), how many words came since it (0, 1, 2, 3 and
//! more), the word being written so far (its hash, which the context keeps) and the bits of this byte known so far
//! choose one count: the first words after a full stop are not those after a comma. Where no letter of a word is
//! written yet, the last byte stands for it, as in the skip model.
//!
//! The model notes the marks itself, byte by byte. A word is closed by a byte of no word after a letter or a word
//! written as one byte. The slots, their counts, their checks and the two predictions are order 4's (`Checked`).
//! (Measured on the corpus: a line feed taken as a mark, and the word model's slots without a check, did worse.)

use super::order4::Checked;
use crate::context::Context;

pub const OUTPUTS: usize = 2;

/// The table holds 2^BITS slots, 8 MB: memory is near its margin.
const BITS: u32 = 21;

pub struct Model {
    table: Checked,
    /// The last mark seen, 0 if none yet, and how many words came since it, 3 at most.
    mark: u32,
    words: u32,
    /// Whether the last byte was of a word.
    inside: bool,
}

impl Model {
    pub fn new() -> Self {
        Model { table: Checked::new(BITS), mark: 0, words: 0, inside: false }
    }

    /// The context has the word's hash and the last byte: `history` is not read.
    pub fn predict(&mut self, cx: &Context, _history: &[u8], out: &mut [i32]) {
        let last = cx.last4 & 0xFF;
        if cx.bit == 0 && cx.position != 0 {
            let mark = match last {
                0x2C => 1,
                0x3A | 0x3B => 2,
                0x2E => 3,
                0x3F => 4,
                0x21 => 5,
                _ => 0,
            };
            if mark != 0 {
                self.mark = mark;
                self.words = 0;
                self.inside = false;
            } else if cx.word != 0 || last >= 128 {
                self.inside = true;
            } else if self.inside {
                self.inside = false;
                self.words = (self.words + 1).min(3);
            }
        }
        let now = if cx.word == 0 { last } else { cx.word };
        let state = 0x5E00 | self.mark << 2 | self.words;
        self.table.predict((now as u64) << 32 | state as u64, cx, out);
    }

    pub fn update(&mut self, _cx: &Context, bit: u32) {
        self.table.update(bit);
    }
}
