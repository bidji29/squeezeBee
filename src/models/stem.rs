//! The stem model: how the word before ended. Its last two letters (-ed, -ly, -s, -ng, 's) say much of what kind
//! of word comes next, and they are shared by many words that the pair model, which reads the whole word before,
//! sees each only a few times.
//!
//! The model notes those letters itself, byte by byte: the last two bytes of a word (letters and apostrophes), or
//! of the letters a byte from 128 up stands for, with those that follow it; a byte of no word closes the word, and
//! its ending becomes the one of the word before. That ending, the hash of the word being written (the context
//! keeps it) and the bits of this byte known so far choose one slot of a table of order 4's kind (`Checked`).

use alloc::vec::Vec;

use super::order4::{filled, Checked};
use crate::context::Context;
use crate::transform;

pub const OUTPUTS: usize = 2;

/// The table holds 2^BITS slots, 8 MB.
const BITS: u32 = 21;

pub struct Model {
    table: Checked,
    /// For each byte from 128 up, the last two letters of the word it stands for, in lower case, and a mark.
    ends: Vec<u32>,
    /// The last two bytes of the word being written and a mark, 0 if none.
    current: u32,
    /// The last two bytes of the word before and a mark, 0 if none yet.
    ending: u32,
}

/// The byte as the ending keeps it: a letter in lower case, an apostrophe as it is; 0 if the byte is of no word.
fn letter(byte: u32) -> u32 {
    if (byte | 0x20).wrapping_sub(0x61) < 26 {
        byte | 0x20
    } else if byte == 0x27 || byte == 4 {
        byte
    } else {
        0
    }
}

impl Model {
    pub fn new() -> Self {
        let mut ends = filled(0, 128);
        for (at, end) in ends.iter_mut().enumerate() {
            for &byte in transform::inverse(alloc::vec![(at + 128) as u8]).iter() {
                *end = (*end << 8 | letter(byte as u32)) & 0xFFFF;
            }
            *end |= 0x10000;
        }
        Model { table: Checked::new(BITS), ends, current: 0, ending: 0 }
    }

    /// The context has the word's hash and the last byte: `history` is not read.
    pub fn predict(&mut self, cx: &Context, _history: &[u8], out: &mut [i32]) {
        if cx.bit == 0 && cx.position > 0 {
            let last = cx.last4 & 0xFF;
            if letter(last) != 0 {
                self.current = (self.current << 8 | letter(last)) & 0xFFFF | 0x10000;
            } else if last >= 128 {
                self.current = self.ends[(last - 128) as usize];
            } else if self.current != 0 {
                self.ending = self.current;
                self.current = 0;
            }
        }
        self.table.predict((self.ending as u64) << 32 | cx.word as u64, cx, out);
    }

    pub fn update(&mut self, _cx: &Context, bit: u32) {
        self.table.update(bit);
    }
}
