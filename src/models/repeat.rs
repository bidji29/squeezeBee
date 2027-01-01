//! The match model: where the last bytes were last seen, and the byte that followed them there.
//!
//! An index sends a hash of the last SEED bytes to the places just after their last two occurrences. Two
//! matches are held. While one of them is missing, or kept after a miss, each new byte looks its places up; a
//! place found, that the other match is not already at, is checked by walking back from it, which gives the true
//! length of the match
//! (up to REACH). While a match is held, each new byte either agrees with the byte the match foretold, and the
//! match grows by one, or does not: at its first miss it is kept, going on from the byte after it with its
//! length counted again from there, in counts of its own; at a second one before the index finds it whole again,
//! it is dropped. The other one, if it foretold that byte, goes on. (Measured: kept after more misses, worse.)
//!
//! The byte foretold is the longer match's. During a byte, as long as the bits coded agree with it, the model
//! says the bit that byte has next. How sure it is, is learnt: a count of how often the foretold bit came true,
//! chosen by the length of the match (in a few classes), by what the other match says (there is none, it
//! foretells the same byte, or another, and then whether it is a short one) and by how many bits of this byte
//! have already agreed. When there is no match, or the byte has already parted from the foretold one, it says
//! nothing (0).
//!
//! It gives two predictions: the learnt one, and one from a count chosen by the foretold byte itself and the
//! byte before, so that the mixer can tell a repeat that usually holds here from one that usually breaks.
//!
//! The history is the one the frame gives to `predict` (the whole bytes coded so far): the model keeps the
//! index and no second copy of the bytes.

use alloc::vec;
use alloc::vec::Vec;

use super::order4::put;
use crate::context::Context;

pub const OUTPUTS: usize = 2;

/// How many of the last bytes are hashed to find an earlier place.
const SEED: usize = 7;

/// The index holds 2^BITS pairs of places.
const BITS: u32 = 22;

/// A match is not measured beyond this length.
const REACH: usize = 400;

/// The classes of length.
const CLASSES: usize = 32;

/// Each bit moves a count 1 / 2^RATE of the way.
const RATE: u32 = 6;

/// The second count's table: 2^SIDE_BITS counts.
const SIDE_BITS: u32 = 16;

/// What the other match says of the byte foretold: there is none, it foretells the same byte, or another one
/// (a match shorter than WEIGHTY, or not).
const VIEWS: usize = 4;
const WEIGHTY: usize = 12;

pub struct Model {
    /// For each hash, the last two places: the most recent first.
    index: Vec<u32>,
    /// How often the foretold bit came true, out of 65536: for each view of the other match, for each class of
    /// length, for each bit of a byte.
    sure: Vec<u16>,
    /// The same, chosen by the foretold byte, the byte before and the bit.
    side: Vec<u16>,
    /// The two matches held: the place in the history of the byte each foretells, and its length (0: none).
    place: [usize; 2],
    length: [usize; 2],
    /// For each, 1 if it was kept after a miss (its length is then counted from the miss), 0 if unbroken.
    kept: [u8; 2],
    /// The length of the longer one, whether it is kept after a miss, and what the other one says of its byte.
    longer: usize,
    broken: usize,
    view: usize,
    /// The byte the longer one foretells, with a leading 1 (0 when there is no match).
    foretold: u32,
    /// For the bit being coded: the bit foretold (2: none), and the two counts it was read from.
    expected: u32,
    slot: usize,
    side_slot: usize,
}

fn class(length: usize) -> usize {
    if length < 16 {
        length
    } else if length < 32 {
        16 + (length - 16) / 4
    } else if length < 96 {
        20 + (length - 32) / 16
    } else {
        (24 + (length - 96) / 40).min(CLASSES - 1)
    }
}

impl Model {
    pub fn new() -> Self {
        Model {
            index: vec![0; 2 << BITS],
            sure: vec![49152; 2 * VIEWS * CLASSES * 8],
            side: vec![49152; 1 << SIDE_BITS],
            place: [0; 2],
            length: [0; 2],
            kept: [0; 2],
            longer: 0,
            broken: 0,
            view: 0,
            foretold: 0,
            expected: 2,
            slot: 0,
            side_slot: 0,
        }
    }

    /// At the start of a byte: moves the matches on, or looks for one, and notes the place of the last bytes.
    fn step(&mut self, cx: &Context, history: &[u8]) {
        // The history is read by `get`, which needs no check of its bounds: every place read is in it.
        let n = history.len();
        let at = |place: usize| history.get(place).copied();
        for m in 0..2 {
            if self.length[m] > 0 {
                self.place[m] += 1;
                if at(self.place[m] - 1) == history.last().copied() {
                    if self.length[m] < REACH {
                        self.length[m] += 1;
                    }
                } else {
                    // Kept after its first miss: it goes on from the byte after it, counted again from there.
                    self.length[m] = (self.kept[m] == 0) as usize;
                    self.kept[m] = 1;
                }
            }
        }
        if n >= SEED {
            let seed = cx.last8 & ((1u64 << (8 * SEED)) - 1);
            let slot = ((seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - BITS)) as usize) << 1;
            let Some([first, second]) = self.index.get_mut(slot..slot + 2) else { return };
            let places = [*first as usize, *second as usize];
            *second = *first;
            *first = n as u32;
            // A slot is open while it holds no match, or one kept after a miss: whatever the index finds is longer
            // (the same place too, once SEED bytes past the miss have been seen: it is then whole again).
            for found in places {
                let free = if self.length[0] == 0 || (self.length[1] > 0 && self.kept[0] > 0) { 0 } else { 1 };
                if found == 0 || (self.length[free] > 0 && self.kept[free] == 0) || (self.length[1 - free] > 0 && self.place[1 - free] == found) {
                    continue;
                }
                let mut length = 0;
                while length < REACH && length < found && at(found - 1 - length) == at(n - 1 - length) {
                    length += 1;
                }
                if length >= SEED {
                    self.length[free] = length;
                    self.place[free] = found;
                    self.kept[free] = 0;
                }
            }
        }
        // The longer of the two; of two as long, the one at the more recent place.
        let long = if self.length[1] > self.length[0] || (self.length[1] == self.length[0] && self.place[1] > self.place[0]) {
            1
        } else {
            0
        };
        let byte = |m: usize| if self.length[m] > 0 { at(self.place[m]).unwrap_or(0) as u32 | 256 } else { 0 };
        self.longer = self.length[long];
        self.broken = self.kept[long] as usize;
        self.foretold = byte(long);
        let other = byte(1 - long);
        self.view = if other == 0 {
            0
        } else if other == self.foretold {
            1
        } else if self.length[1 - long] < WEIGHTY {
            2
        } else {
            3
        };
    }

    pub fn predict(&mut self, cx: &Context, history: &[u8], out: &mut [i32]) {
        if cx.bit == 0 {
            self.step(cx, history);
        }
        let bit = cx.bit;
        if self.foretold >> (8 - bit) != cx.partial {
            self.expected = 2;
            put(out, 0, 0);
            return;
        }
        self.expected = (self.foretold >> (7 - bit)) & 1;
        self.slot = ((self.broken * VIEWS + self.view) * CLASSES + class(self.longer)) * 8 + bit as usize;
        let h = ((self.foretold & 0xFF) << 8 | (cx.last4 & 0xFF)).wrapping_mul(0x9E37_79B1) >> (32 - SIDE_BITS + 3);
        self.side_slot = ((h << 3) | bit) as usize;
        let count = |table: &[u16], at: usize| cx.scale.stretch(table.get(at).copied().unwrap_or(0) as u32 >> 4);
        let first = count(&self.sure, self.slot);
        let second = count(&self.side, self.side_slot);
        if self.expected == 1 {
            put(out, first, second);
        } else {
            put(out, -first, -second);
        }
    }

    pub fn update(&mut self, _cx: &Context, bit: u32) {
        if self.expected == 2 {
            return;
        }
        let came = bit == self.expected;
        for count in [self.sure.get_mut(self.slot), self.side.get_mut(self.side_slot)].into_iter().flatten() {
            let p = *count as u32;
            *count = if came { p + ((65535 - p) >> RATE) } else { p - (p >> RATE) } as u16;
        }
    }
}
