//! Order 4: the four bytes before, and the bits of this byte known so far, choose one count.
//! Together they are 40 bits: a hash sends them to WAYS neighbouring slots of a table, and each slot keeps, beside its
//! count, CHECK_BITS more bits of the hash. The slot whose check is the context's is its own. Where none is, the
//! context says nothing (0, no opinion either way) and, when the bit is known, takes over the slot that has seen the
//! least: a collision is not taken for evidence.
//!
//! A slot is one 32-bit word: the check on top, a count of 16 bits, and a counter of the bits seen at the
//! bottom. As in order 2, a new count moves fast (its first bit takes it two thirds of the way) and an old one
//! slowly, 1 / (seen + 1.5) of the way until the counter reaches LIMIT.
//!
//! The model gives two predictions: the count's, stretched, and the same scaled by how much the count has
//! seen, so that the mixer can weigh a settled context and a new one apart.

use alloc::vec;
use alloc::vec::Vec;

use crate::context::Context;

pub const OUTPUTS: usize = 2;

/// The counter stops here: from then on a count moves 1 / (LIMIT + 1.5) of the way.
const LIMIT: u32 = 30;

/// The table holds 2^BITS slots.
const BITS: u32 = 24;

const CHECK_BITS: u32 = 11;
const SEEN_BITS: u32 = 5;
const SEEN_MASK: u32 = (1 << SEEN_BITS) - 1;

/// How many slots a context may be in: its hash's, and those whose number differs in the low bits (a power of two).
const WAYS: usize = 4;

/// A slot nobody has taken: a check of 0, a count at one half, nothing seen.
const EMPTY: u32 = 1 << (SEEN_BITS + 15);

/// `count` slots that all hold `word`: every model's table starts here, so that the program, which is counted too,
/// holds the loop that fills one only once.
#[inline(never)]
pub fn filled(word: u32, count: usize) -> Vec<u32> {
    vec![word; count]
}

/// 131072 / (2 seen + 3), for each value of a counter that stops at `limit`: every count, a model's, the refining
/// step's or the frame's, moves 1 / (seen + 1.5) of the way, and each takes its table of rates from here.
#[inline(never)]
pub fn rates(limit: u32) -> Vec<u32> {
    let mut table = filled(0, limit as usize + 1);
    let mut seen = 0;
    for rate in table.iter_mut() {
        *rate = 131072 / (2 * seen + 3);
        seen += 1;
    }
    table
}

/// A count of `top` bits above a counter of `seen_bits` bits, in one word, moved towards `bit` by the rate its
/// counter gives, the counter then raised until it reaches `limit`. Every model's slow counts move this way.
#[inline(never)]
pub fn moved(word: u32, bit: u32, rates: &[u32], top: u32, seen_bits: u32, limit: u32) -> u32 {
    let seen = word & ((1 << seen_bits) - 1);
    let p = ((word >> seen_bits) & ((1 << top) - 1)) as i32;
    // The count goes towards 0 or towards the top of its bits.
    let target = (bit << top) as i32 - bit as i32;
    let moved = p + (((target - p) as i64 * rates.get(seen as usize).copied().unwrap_or(0) as i64) >> 16) as i32;
    let seen = if seen < limit { seen + 1 } else { seen };
    ((moved as u32) << seen_bits) | seen
}

/// A model's two predictions, written where the frame gives them: a slice that the compiler cannot see is of two,
/// taken apart by a pattern, which needs no check of its bounds (every model writes its predictions this way).
#[inline]
pub fn put(out: &mut [i32], first: i32, second: i32) {
    if let [a, b, ..] = out {
        *a = first;
        *b = second;
    }
}

/// The word at `at` of a table, read without a check of its bounds (a slot beyond the table, which no hash gives,
/// would read 0).
#[inline]
pub fn word(table: &[u32], at: usize) -> u32 {
    table.get(at).copied().unwrap_or(0)
}

/// The word at `at` of a table, written without a check of its bounds.
#[inline]
pub fn set(table: &mut [u32], at: usize, word: u32) {
    if let Some(slot) = table.get_mut(at) {
        *slot = word;
    }
}

/// The table of slots with a check, which orders 4, 5, 6 and 8, the pair, the skip and the triple models share: each
/// gives its whole bytes or words, `context`, in 64 bits, and the rest of the work, the hash too, is this one.
pub struct Checked {
    slots: Vec<u32>,
    rates: Vec<u32>,
    /// 64 - log2 of the number of slots.
    shift: u32,
    slot: usize,
    /// The check of the context being coded, already in its place at the top of a word.
    check: u32,
}

impl Checked {
    #[inline(never)]
    pub fn new(bits: u32) -> Self {
        Checked { slots: filled(EMPTY, 1 << bits), rates: rates(LIMIT), shift: 64 - bits, slot: 0, check: 0 }
    }

    /// The bits of this byte known so far are mixed with `context`. The top of the hash chooses the slots, and bits
    /// 21 to 31, which no table's slot number reaches, are the check.
    #[inline(never)]
    pub fn predict(&mut self, context: u64, cx: &Context, out: &mut [i32]) {
        let h = context.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(cx.partial as u64 * 0x632B_E5AB_91C7_4D35);
        let h = (h ^ h >> 32).wrapping_mul(0xD6E8_FEB8_6659_FD93);
        self.check = h as u32 >> (32 - CHECK_BITS) << (32 - CHECK_BITS);
        let first = (h >> self.shift) as usize;
        // The context's own slot is worth 0, the best; another's is worth giving up the less it has seen. The first
        // way is always worth less than u32::MAX, so the loop always sets the slot.
        let mut least = u32::MAX;
        let mut own = 0;
        for way in 0..WAYS {
            let word = word(&self.slots, first ^ way) ^ self.check;
            let worth = if word >> (32 - CHECK_BITS) == 0 { 0 } else { 1 + (word & SEEN_MASK) };
            if worth < least {
                least = worth;
                own = word;
                self.slot = first ^ way;
            }
        }
        // The own slot's word, its check taken off (its count and counter are as stored); none found says 0.
        let said = if least == 0 { cx.scale.stretch((own >> (SEEN_BITS + 4)) & 0xFFF) } else { 0 };
        put(out, said, said * (own & SEEN_MASK) as i32 / LIMIT as i32);
    }

    /// A context that takes a slot over lowers the counters of the slots beside it: one that no context comes back
    /// to is given up in its turn, however much it had seen.
    #[inline(never)]
    pub fn update(&mut self, bit: u32) {
        let mut word = word(&self.slots, self.slot);
        if (word ^ self.check) >> (32 - CHECK_BITS) != 0 {
            for way in 1..WAYS {
                if let Some(near) = self.slots.get_mut(self.slot ^ way) {
                    *near -= (*near & SEEN_MASK != 0) as u32;
                }
            }
            word = EMPTY;
        }
        let word = self.check | moved(word, bit, &self.rates, 16, SEEN_BITS, LIMIT);
        set(&mut self.slots, self.slot, word);
    }
}

pub struct Model {
    table: Checked,
}

impl Model {
    pub fn new() -> Self {
        Model { table: Checked::new(BITS) }
    }

    /// The context has the last four bytes: `history` is not read.
    pub fn predict(&mut self, cx: &Context, _history: &[u8], out: &mut [i32]) {
        self.table.predict(cx.last4 as u64, cx, out);
    }

    pub fn update(&mut self, _cx: &Context, bit: u32) {
        self.table.update(bit);
    }
}
