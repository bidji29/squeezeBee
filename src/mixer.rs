//! The mixer: makes one prediction of all the models' predictions for the bit to come.
//!
//! Each model has a weight, and the mixed prediction is the weighted sum of the models' stretched predictions.
//! After each bit, every weight moves by the error of the mixed prediction times what its model said: a model
//! that pushed the right way counts for more next time, one that pushed the wrong way for less.
//!
//! What a model is worth depends on where the coding stands, so there are several sets of weights, each chosen
//! by a small context of its own (see `choose`). Each set makes its own mixed prediction; the mixer's answer is
//! a second layer's weighted sum of them, its weights chosen by the kinds of the last three bytes and the bits of this
//! byte known so far, starting at the plain average and learning slowly (measured on the whole corpus: some 2,900
//! bytes smaller than the average, before its code). What a set learns from is the error of a prediction that lies
//! between its own and their average, a quarter its own and three quarters the average (see `update`): the sets
//! learn mostly to complete one another, and the part of its own keeps each from drifting where the others make up
//! for it.
//!
//! It works for any number of inputs: every weight starts at START, more than the plain average (measured: the
//! inputs are cautious, and what they say together is surer than their average). Each set has one input more than
//! the models give, a constant (BIAS), weighed and learnt like the others: it lets a set lean one way in its
//! context whatever the models say.
//!
//! The first set is chosen by where the line and the word stand (see `place`): the column as the data shows it,
//! how far that is from the width of the line before, and how many letters the word being written has. None of
//! the bytes just before says that: near the width a line feed comes where a space would have, and a long word
//! is less likely to go on there than a short one. (It took the place of a set chosen by the byte three back:
//! measured on the whole corpus, some 0.18 % smaller.)
//!
//! The fourth set is chosen by what the match model says (how sure its learnt prediction is, in four classes,
//! the first when it has no match, and which bit it foretells), by the kind of each of the last two bytes (its
//! three high bits), and by the bits of this byte known so far. Where a sure match holds, the other models count
//! for little; where there is none, they are all there is.
//!
//! The fifth set is chosen by which of the long contexts have an opinion (see HIGH), and by the bits of this byte
//! known so far: a context never seen says 0, and the others must then count for more.
//!
//! The sixth set is chosen by the two bytes before the last two (a hash of them, in 312 classes, so that its
//! weights stay under 8 MB), and by the bits of this byte known so far: what the models are worth a little further
//! back than the other sets look. With six sets, the rate falls from a lower start to a higher least one (FAST,
//! LEAST). (Measured on the whole corpus: some 2,450 bytes smaller, net of its code.)
//!
//! What is done for each set is written once and called (`say`, `learn`): the program is counted too.

use alloc::vec;
use alloc::vec::Vec;

use crate::context::Context;
use crate::models::{order2, order3, order4, order6, pair};

/// How many sets of weights are chosen at each bit, each by its own context.
const SETS: usize = 6;

/// How many contexts each chooser tells apart.
const SIZES: [usize; SETS] = [256 * 256, 256 * 256, 256 * 256, 512 * 256, 64 * 256, 312 * 256];

/// Where the match model's first prediction is among the inputs: the models come in the order of their names.
const REPEAT: usize = order2::OUTPUTS + order3::OUTPUTS + order4::OUTPUTS + order6::OUTPUTS + pair::OUTPUTS;

/// Where the counts of orders 4, 5 and 8 and of the pair, skip and triple models are among the inputs, unscaled: each
/// is 0 when its context has not been seen. (A model added or taken away before them moves these places.)
const HIGH: [usize; 6] = [3, 5, 10, 11, 15, 17];

/// A weight of 1 is 2^16; every weight starts at a sixth.
const ONE: i32 = 1 << 16;
const START: i32 = ONE / 6;

/// The constant input each set has after the models' own (1, in steps of 1/256), its weight learnt like theirs.
const BIAS: i32 = 256;

/// The error (out of 2^16) times the input (steps of 1/256) is shifted down by this much before it moves a weight.
const RATE: u32 = 13;

/// The rate starts high and falls as a weight set learns: an update moves its weights by `FAST / (count + 1)`
/// times the base rate, the count being how many updates that set (that one context of its chooser) has had,
/// and never by less than `LEAST` times it, a least rate below the base one that keeps adapting. Both are in
/// sixteenths. (Sets that learn from a shared error move together, so both are lower than sets that each learnt
/// alone needed: measured on the whole corpus.)
const FAST: i64 = 96;
const LEAST: i64 = 4;
/// The count stops here: past it the rate is the least one for good.
const CAP: u16 = 1023;

/// How many contexts the second layer tells apart: the kinds of the last three bytes (their three high bits), and
/// the bits of this byte known so far (its weights some 3 MB).
const TOP: usize = 512 * 256;

/// The second layer's error (out of 2^16) times a set's prediction is shifted down by this much, with `train`'s
/// own shift, before it moves a weight: it learns slowly (measured: slower or faster, some 600 bytes larger).
const TOP_SLOW: u32 = 1;

pub struct Mixer {
    inputs: usize,
    /// All the weights: for each set, for each of its contexts, one weight per input.
    weights: Vec<i32>,
    /// For each set, for each of its contexts, how many updates its weights have had.
    counts: Vec<u16>,
    /// Where each set's contexts start in `weights`.
    bases: [usize; SETS],
    /// The inputs of the bit being coded.
    seen: Vec<i32>,
    /// Where the weights chosen for this bit start, for each set, and what each set predicted (stretched).
    chosen: [usize; SETS],
    said: [i32; SETS],
    /// The second layer: for each of its contexts, one weight per set, all starting at the plain average.
    top: Vec<i32>,
    /// Where the second layer's weights chosen for this bit start, and what it predicted (stretched).
    top_at: usize,
    mixed: i32,
}

impl Mixer {
    /// A mixer for `inputs` predictions at each bit.
    pub fn new(inputs: usize) -> Self {
        let inputs = inputs + 1;
        let mut bases = [0; SETS];
        let mut total = 0;
        let mut slots = 0;
        for set in 0..SETS {
            slots += SIZES[set];
            bases[set] = total;
            total += SIZES[set] * inputs;
        }
        Mixer {
            inputs,
            weights: vec![START; total],
            counts: vec![0; slots],
            bases,
            seen: vec![BIAS; inputs],
            chosen: [0; SETS],
            said: [0; SETS],
            top: vec![ONE / SETS as i32; TOP * SETS],
            top_at: 0,
            mixed: 0,
        }
    }

    /// The context each set of weights is chosen by: the place in the line and the word, or one of the last two
    /// whole bytes, or the match model's word with the kinds of the last two, or which long contexts have been
    /// seen, or a hash of the third and fourth bytes back, and the bits of the current byte known so far (which also
    /// give the bit's place). Last, the second layer's: the kinds of the last three bytes and the bits known so far.
    fn choose(cx: &Context, inputs: &[i32]) -> [usize; SETS + 1] {
        let partial = cx.partial as usize;
        let byte = |back: u32| ((cx.last4 >> (8 * back)) & 0xFF) as usize;
        // An input that is not there says 0: `get`, where an index would need a check of its bounds.
        let said = inputs.get(REPEAT).copied().unwrap_or(0);
        let sure = ((said.unsigned_abs() as usize + 511) >> 9).min(3) | if said > 0 { 4 } else { 0 };
        let kinds = (byte(1) >> 5) << 3 | (byte(0) >> 5);
        let mut held = 0;
        for at in HIGH {
            held = held * 2 + (inputs.get(at).copied().unwrap_or(0) != 0) as usize;
        }
        [
            (place(cx) << 8) | partial,
            (byte(0) << 8) | partial,
            (byte(1) << 8) | partial,
            (sure << 14) | (kinds << 8) | partial,
            (held << 8) | partial,
            ((((((cx.last4 >> 16) & 0xFFFF).wrapping_mul(0x9E37_79B1) as u64) * 312) >> 32) as usize) << 8 | partial,
            (byte(2) >> 5) << 14 | (kinds << 8) | partial,
        ]
    }

    /// One stretched prediction from the models' stretched predictions.
    pub fn mix(&mut self, cx: &Context, inputs: &[i32]) -> i32 {
        let n = self.inputs;
        for (seen, input) in self.seen.iter_mut().zip(inputs) {
            *seen = *input;
        }
        let contexts = Self::choose(cx, inputs);
        for set in 0..SETS {
            self.say(set, self.bases[set] + contexts[set] * n);
        }
        let at = contexts[SETS] * SETS;
        self.top_at = at;
        let dot = self.top.get(at..at + SETS).map_or(0, |w| dot(w, &self.said));
        self.mixed = ((dot >> 16) as i32).clamp(-2047, 2047);
        self.mixed
    }

    /// What one set says, with its weights that start at `at`.
    #[inline(never)]
    fn say(&mut self, set: usize, at: usize) -> i32 {
        self.chosen[set] = at;
        let dot = self.weights.get(at..at + self.inputs).map_or(0, |weights| dot(weights, &self.seen));
        let said = ((dot >> 16) as i32).clamp(-2047, 2047);
        self.said[set] = said;
        said
    }

    /// Told the bit that came, before the context moves on. The second layer learns from the error of what it said.
    /// Each set learns from the error of a quarter of what it said and three quarters of what they all said, their
    /// plain average, on the stretched scale (measured: taught by the second layer's answer, or more by their own
    /// error, the sets did worse).
    pub fn update(&mut self, cx: &Context, bit: u32) {
        let error = ((bit << 16) as i32 - cx.scale.squash_fine(self.mixed) as i32) as i64;
        let at = self.top_at;
        if let Some(weights) = self.top.get_mut(at..at + SETS) {
            train(weights, &self.said, error >> TOP_SLOW);
        }
        let all = self.said.iter().sum::<i32>() / SETS as i32;
        for set in 0..SETS {
            self.learn(cx.scale.squash_fine((self.said[set] + all * 3) >> 2), set, bit);
        }
    }

    /// One set is told the bit, for which it gave a 1 the probability `p`, out of 65536.
    #[inline(never)]
    fn learn(&mut self, p: u32, set: usize, bit: u32) {
        let n = self.inputs;
        let error = ((bit << 16) as i32) - p as i32;
        let at = self.chosen[set];
        let slot = if n == 0 { 0 } else { at / n };
        let Some(count) = self.counts.get_mut(slot) else { return };
        let seen = *count;
        if seen < CAP {
            *count = seen + 1;
        }
        let speed = (FAST / (seen as i64 + 1)).max(LEAST);
        if let Some(weights) = self.weights.get_mut(at..at + n) {
            train(weights, &self.seen, error as i64 * speed);
        }
    }
}

/// Where the line and the word stand, in 256 classes: the column as the data shows it, in steps of eight (16
/// classes, the last for 120 and beyond); how far it is still from the width of the line before, in steps of four
/// (4 classes, the last for 12 and more); and how many letters the word being written has (0, 1 or 2, 3 or 4, 5 and
/// more), of the last seven bytes, a word of the transform counting for one.
fn place(cx: &Context) -> usize {
    let mut letters = 0;
    while letters < 7 {
        let b = (cx.last8 >> (8 * letters)) as u32 & 0xFF;
        if !((b | 0x20).wrapping_sub(0x61) < 26 || b == 0x27 || b == 4 || b >= 128) {
            break;
        }
        letters += 1;
    }
    let column = (cx.shown.min(127) >> 3) as usize;
    let left = (cx.above_shown.saturating_sub(cx.shown) as usize).min(15) >> 2;
    column << 4 | left << 2 | ((letters + 1) >> 1).min(3)
}

/// The weighted sum of the inputs.
#[inline(never)]
fn dot(weights: &[i32], inputs: &[i32]) -> i64 {
    let mut dot = 0i64;
    for (w, x) in weights.iter().zip(inputs.iter()) {
        dot += *w as i64 * *x as i64;
    }
    dot
}

/// Each weight moves by its input times `step` (the error times the speed).
#[inline(never)]
fn train(weights: &mut [i32], inputs: &[i32], step: i64) {
    for (w, x) in weights.iter_mut().zip(inputs.iter()) {
        *w += ((*x as i64 * step) >> (RATE + 4)) as i32;
    }
}
