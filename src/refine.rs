//! The refining step: the last look at the mixed probability before the coder takes it. A step here can learn
//! that, in some context, what the mixer calls 3000 in 4096 comes true more often, or less.
//!
//! The mixed probability is stretched and cut into buckets. A table keeps, for each small context and each cut,
//! the probability that a 1 came when the mixed prediction was near that cut; what it says for a prediction is
//! the line between the two cuts around it. After each bit, the two cuts move towards the bit, each by its share
//! of the line, and fast at first, then more slowly as the cut has seen more bits.
//!
//! There are several tables, each with a context of its own (see `choose`), and one with no context at all: that
//! one says what the mixed prediction is worth everywhere, which the frame already learns for itself. So the
//! step gives the coder only what the contexts add: the average of what the tables with a context say, less what
//! the one without says.

use alloc::vec;
use alloc::vec::Vec;

use crate::context::Context;
use crate::models::order4::rates;

/// The stretched scale (4096 steps) is cut every 2^STEP steps.
const STEP: u32 = 7;
const CUTS: usize = (4096 >> STEP) + 1;

/// How many tables have a context.
const TABLES: usize = 3;

/// The bits of each table's context; the last table (index TABLES) has none.
const BITS: [u32; TABLES + 1] = [16, 20, 20, 0];

/// A cut is a probability out of 2^22 in the high bits, and in the low ten how many bits it has learnt from.
/// A cut that has seen n bits moves 1 / (n + 1.5) of the way, times its share of the line, and no more slowly
/// than 1 / LIMIT of it.
const LIMITS: [u32; TABLES + 1] = [255, 255, 255, 1023];

/// Where the counts start: a new cut is trusted as if it had seen this many bits.
const START: u32 = 2;

pub struct Refine {
    tables: [Vec<u32>; TABLES + 1],
    /// One over n + 1.5, out of 2^16, for each count.
    over: Vec<u32>,
    /// For the bit being coded: where each table's first cut is, and how far past it the prediction was.
    at: [usize; TABLES + 1],
    part: u32,
}

impl Refine {
    pub fn new() -> Self {
        let scale = Context::new().scale;
        let mut row = [0u32; CUTS];
        for (cut, slot) in row.iter_mut().enumerate() {
            *slot = scale.squash_fine(((cut as i32) << STEP) - 2048) << 16 | START;
        }
        let table = |bits: u32| {
            let mut t = vec![0u32; CUTS << bits];
            for chunk in t.chunks_mut(CUTS) {
                chunk.copy_from_slice(&row);
            }
            t
        };
        Refine {
            tables: [table(BITS[0]), table(BITS[1]), table(BITS[2]), table(BITS[3])],
            over: rates(1023),
            at: [0; TABLES + 1],
            part: 0,
        }
    }

    /// The context of each table: the bits of the current byte with the last byte, with a hash of the last two
    /// bytes, with a hash of the word being written and the kind of the last byte.
    fn choose(cx: &Context) -> [usize; TABLES + 1] {
        let partial = cx.partial;
        let one = (cx.last4 & 0xFF) << 8 | partial;
        let two = (cx.last4 & 0xFFFF).wrapping_mul(0x9E37_79B1).wrapping_add(partial.wrapping_mul(0xC2B2_AE35))
            >> (32 - BITS[1]);
        let last = cx.last4 & 0xFF;
        let kind = if last >= 128 { 6 } else if last == 10 { 4 } else if last == 32 { 3 }
            else if last.wrapping_sub(0x61) < 26 { 0 } else if last.wrapping_sub(0x41) < 26 { 1 }
            else if last.wrapping_sub(0x30) < 10 { 2 } else { 5 };
        let key = cx.word ^ (kind + 1u32).wrapping_mul(0x9E37_79B1);
        let three = key.wrapping_mul(0x85EB_CA6B).wrapping_add(partial.wrapping_mul(0xC2B2_AE35))
            >> (32 - BITS[2]);
        [one as usize, two as usize, three as usize, 0]
    }

    /// What the contexts add to the probability of the bit to come, out of 65536, for a mixed prediction (stretched,
    /// as the mixer gives it: a probability out of 4096 would lose what tells the nearly sure ones apart).
    pub fn refine(&mut self, cx: &Context, mixed: i32) -> i32 {
        let d = (mixed.clamp(-2048, 2047) + 2048) as u32;
        let cut = (d >> STEP) as usize;
        let part = d & ((1 << STEP) - 1);
        self.part = part;
        let contexts = Self::choose(cx);
        let mut said = [0i32; TABLES + 1];
        for t in 0..=TABLES {
            let at = contexts[t] * CUTS + cut;
            self.at[t] = at;
            said[t] = line(&self.tables[t], at, part, STEP);
        }
        let mut sum = 0;
        for &s in said[..TABLES].iter() {
            sum += s - said[TABLES];
        }
        sum / TABLES as i32
    }

    /// Told the bit that came, before the context moves on.
    pub fn update(&mut self, _cx: &Context, bit: u32) {
        for t in 0..=TABLES {
            learn(&mut self.tables[t], self.at[t], self.part, STEP, LIMITS[t], &self.over, bit);
        }
    }
}

/// The probability, out of 65536, on the line between the two cuts at `at`, `part` steps out of 2^step past the first.
/// The frame's own correction reads and teaches its lines by this function and the next: one copy of each.
#[inline(never)]
pub fn line(table: &[u32], at: usize, part: u32, step: u32) -> i32 {
    (((table[at] >> 16) * ((1 << step) - part) + (table[at + 1] >> 16) * part) >> step) as i32
}

/// The two cuts at `at` move towards the bit, each by its share of the line.
#[inline(never)]
pub fn learn(table: &mut [u32], at: usize, part: u32, step: u32, limit: u32, over: &[u32], bit: u32) {
    let target = if bit == 1 { (1i64 << 22) - 1 } else { 0 };
    let mut share = (1i64 << step) - part as i64;
    for slot in table[at..at + 2].iter_mut() {
        let count = *slot & 1023;
        let p = (*slot >> 10) as i64;
        let p = p + (((target - p) * over[count as usize] as i64 * share) >> (16 + step));
        *slot = (p as u32) << 10 | if count < limit { count + 1 } else { count };
        share = part as i64;
    }
}
