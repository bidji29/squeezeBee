//! The speech model: where the text stands, which the bytes just before do not say. It follows the text byte by
//! byte and keeps two things:
//! - whether it stands inside a quotation. In the novels what is said stands between curly quotes, which the
//!   transform writes as the bytes 6 (opening) and 7 (closing), and the words said differ from the words around
//!   them, as does the mark that comes next: a closing quote comes only after an opening one;
//! - where the sentence stands: the last mark of punctuation, in two classes (one that ends a sentence, one within
//!   it), and how many words came since it, up to FAR (a space or a line feed ends a word). A sentence that just
//!   began starts otherwise than one long under way, and a long one is nearer its end. Measured on the corpus:
//!   each mark a class of its own, or one class for all, and FAR at 3 or 15, did worse.
//!
//! Two counts are chosen at each bit, both by the hash of the word being written (the context keeps it), the last
//! byte and the bits of this byte known so far: one by the quotation alone, one by the sentence too. The counts are
//! order 2's kind, in tables of the verse model's, which keeps them.

use super::order4::put;
use super::verse::Counts;
use crate::context::Context;

pub const OUTPUTS: usize = 2;

/// More words than this since the last mark are taken for this many.
const FAR: u32 = 7;

/// The marks, as bits of the bytes below 64: all of them, and those within a sentence (, ; :).
const MARKS: u64 = 1 << 0x2E | 1 << 0x21 | 1 << 0x3F | WITHIN;
const WITHIN: u64 = 1 << 0x2C | 1 << 0x3B | 1 << 0x3A;

pub struct Model {
    tables: [Counts; OUTPUTS],
    /// 0: no quote seen yet; 1: inside a quotation; 2: outside, after one closed.
    state: u32,
    /// The class of the last mark: 0 none yet, 1 one that ends a sentence, 2 one within it.
    mark: u32,
    /// The words since that mark.
    since: u32,
    bases: [u32; OUTPUTS],
}

impl Model {
    pub fn new() -> Self {
        Model { tables: [Counts::new(), Counts::new()], state: 0, mark: 0, since: 0, bases: [0; OUTPUTS] }
    }

    /// The context has the word's hash and the last byte: `history` is not read.
    pub fn predict(&mut self, cx: &Context, _history: &[u8], out: &mut [i32]) {
        if cx.bit == 0 {
            let last = cx.last4 & 0xFF;
            if last == 0x20 || last == 0x0A {
                self.since = FAR.min(self.since + 1);
            } else if last < 64 && MARKS >> last & 1 != 0 {
                self.mark = 1 + (WITHIN >> last & 1) as u32;
                self.since = 0;
            } else if last == 6 || last == 7 {
                self.state = last - 5;
            }
            let word = cx.word.wrapping_mul(0x2545_F491);
            let said = self.state << 8 | last;
            self.bases = [
                word ^ said.wrapping_mul(0x7FEB_352D),
                word ^ (said | 1 << 20 | self.mark << 16 | self.since << 12).wrapping_mul(0x7FEB_352D),
            ];
        }
        let [said, sentence] = &mut self.tables;
        put(out, said.predict(self.bases[0], cx), sentence.predict(self.bases[1], cx));
    }

    pub fn update(&mut self, _cx: &Context, bit: u32) {
        for table in self.tables.iter_mut() {
            table.update(bit);
        }
    }
}
