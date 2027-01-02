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

use alloc::vec::Vec;

use crate::context::Context;
use crate::logistic::Scale;
use crate::models::order4::rates;

/// The stretched scale (4096 steps) is cut every 2^STEP steps.
const STEP: u32 = 7;
const CUTS: usize = (4096 >> STEP) + 1;

/// How many tables have a context.
const TABLES: usize = 3;

/// The bits of each table's context; the last table (index TABLES) has none.
const BITS: [u32; TABLES + 1] = [16, 15, 20, 0];

/// A cut is a probability out of 2^22 in the high bits, and in the low ten how many bits it has learnt from.
/// A cut that has seen n bits moves 1 / (n + 1.5) of the way, times its share of the line, and no more slowly
/// than 1 / LIMIT of it.
const LIMITS: [u32; TABLES + 1] = [255, 255, 255, 1023];

/// All the tables are one vector, one after the other: where each starts, and (last) the length of them all. Each
/// starts at a whole row of CUTS, so a slot's cut is its place modulo CUTS.
const FROM: [usize; TABLES + 2] = {
    let mut from = [0; TABLES + 2];
    let mut t = 0;
    while t <= TABLES {
        from[t + 1] = from[t] + (CUTS << BITS[t]);
        t += 1;
    }
    from
};

/// Where the counts start: a new cut is trusted as if it had seen this many bits.
const START: u32 = 2;

pub struct Refine {
    tables: Vec<u32>,
    /// One over n + 1.5, out of 2^16, for each count.
    over: Vec<u32>,
    /// For the bit being coded: where each table's first cut is, and how far past it the prediction was.
    at: [usize; TABLES + 1],
    part: u32,
}

impl Refine {
    pub fn new() -> Self {
        let scale = Scale::new();
        Refine {
            tables: (0..FROM[TABLES + 1])
                .map(|at| scale.squash_fine((((at % CUTS) as i32) << STEP) - 2048) << 16 | START)
                .collect(),
            over: rates(1023),
            at: [0; TABLES + 1],
            part: 0,
        }
    }

    /// The context of each table: the bits of the current byte with the last byte; the byte the match model
    /// foretells, while the bits of this byte agree with it, with how many of them are known and a coarse length of
    /// the match (else the bits of this byte alone); a hash of the last three bytes with the bits of this byte.
    fn choose(cx: &Context) -> [usize; TABLES + 1] {
        let partial = cx.partial;
        let one = (cx.last4 & 0xFF) << 8 | partial;
        let f = cx.foretold.get();
        let foretold = if (f & 0x1FF) >> (8 - cx.bit) != partial {
            partial
        } else {
            256 + ((f >> 9) << 11 | (f & 0xFF) << 3 | cx.bit)
        };
        let three = (cx.last4 & 0xFF_FFFF).wrapping_mul(0x85EB_CA6B).wrapping_add(partial.wrapping_mul(0xC2B2_AE35))
            >> (32 - BITS[2]);
        [one as usize, foretold as usize, three as usize, 0]
    }

    /// What the contexts add to the probability of the bit to come, out of 65536, for a mixed prediction (stretched,
    /// as the mixer gives it: a probability out of 4096 would lose what tells the nearly sure ones apart).
    pub fn refine(&mut self, cx: &Context, mixed: i32) -> i32 {
        let d = (mixed.clamp(-2048, 2047) + 2048) as u32;
        self.part = d & ((1 << STEP) - 1);
        let contexts = Self::choose(cx);
        let mut said = [0i32; TABLES + 1];
        for t in 0..=TABLES {
            self.at[t] = FROM[t] + contexts[t] * CUTS + (d >> STEP) as usize;
            said[t] = line(&self.tables, self.at[t], self.part, STEP);
        }
        (said[..TABLES].iter().sum::<i32>() - TABLES as i32 * said[TABLES]) / TABLES as i32
    }

    /// Told the bit that came, before the context moves on.
    pub fn update(&mut self, _cx: &Context, bit: u32) {
        for t in 0..=TABLES {
            learn(&mut self.tables, self.at[t], self.part, STEP, LIMITS[t], &self.over, bit);
        }
    }
}

/// The probability, out of 65536, on the line between the two cuts at `at`, `part` steps out of 2^step past the first.
/// The frame's own correction reads and teaches its lines by this function and the next: one copy of each.
/// The two cuts are taken once, as a slice of two (`get`, which needs no check of its bounds).
#[inline(never)]
pub fn line(table: &[u32], at: usize, part: u32, step: u32) -> i32 {
    let Some(&[below, above]) = table.get(at..at + 2) else { return 0 };
    (((below >> 16) * ((1 << step) - part) + (above >> 16) * part) >> step) as i32
}

/// The two cuts at `at` move towards the bit, each by its share of the line.
#[inline(never)]
pub fn learn(table: &mut [u32], at: usize, part: u32, step: u32, limit: u32, over: &[u32], bit: u32) {
    let target = if bit == 1 { (1i64 << 22) - 1 } else { 0 };
    let mut share = (1i64 << step) - part as i64;
    for slot in table.get_mut(at..at + 2).into_iter().flatten() {
        let count = *slot & 1023;
        let p = (*slot >> 10) as i64;
        let p = p + (((target - p) * over.get(count as usize).copied().unwrap_or(0) as i64 * share) >> (16 + step));
        *slot = (p as u32) << 10 | if count < limit { count + 1 } else { count };
        share = part as i64;
    }
}
