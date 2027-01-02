//! The frame: what a message is, and the loop that codes the data one bit at a time.
//!
//! A message is the length of the transformed text (four bytes, the low one first), then the arithmetic coder's
//! bytes. For each bit, in the same order when encoding and when decoding: every model predicts, the mixer makes
//! one prediction of theirs, the refining step has a last look, the coder codes the bit with that probability, and
//! all of them are told the bit. The coder's probability is out of 65536, and learnt (see STEP).
//!
//! The frame's last step adds two corrections to what it learnt: the refining step's, and its own, from the six
//! bytes before (see DEEP_BITS), each with a fixed weight (see REFINED and DEEPER).

use alloc::vec;
use alloc::vec::Vec;

use crate::coder::{Decoder, Encoder};
use crate::context::Context;
use crate::mixer::Mixer;
use crate::models;
use crate::refine::{learn, line, Refine};
use crate::transform;

/// What the stretched scale says and what comes true are not quite the same, least of all where the prediction
/// is nearly sure, and there a sixteen-bit probability is worth having only if it is the right one. So the frame
/// learns it: the stretched scale is cut every 2^STEP steps, and at each cut it keeps the probability, out of
/// 2^30, that a 1 came when the mixed prediction was near that cut. Between two cuts, the line between them.
const STEP: u32 = 6;
const NODES: usize = 4096 >> STEP;

/// Each bit moves the two cuts around the prediction towards it, each by its share of the line, times 4 / 2^RATE
/// (measured on the whole corpus: some 200 bytes smaller than moving the nearest cut alone 1 / 2^RATE of the way).
const RATE: u32 = 12;

/// The six bytes before, with the bits of this byte, choose a line of DEEP_CUTS cuts among 2^DEEP_BITS (a hash:
/// two contexts that land on the same line share it). A line says what the mixed prediction comes to in that
/// context: the stretched scale is cut every 2^DEEP_STEP steps (few cuts: a line is seldom seen, and must learn
/// fast), each cut a probability out of 2^22 with, in the low ten bits, how many bits it has learnt from, as
/// the refining step keeps its own. What the line says, less what the frame learnt without a context, is the
/// frame's own correction.
const DEEP_BITS: u32 = 23;
const DEEP_STEP: u32 = 9;
const DEEP_CUTS: usize = (4096 >> DEEP_STEP) + 1;

/// A cut that has seen n bits moves 1 / (n + 1.5) of the way, times its share of the line, until n is DEEP_LIMIT.
const DEEP_LIMIT: u32 = 255;

/// The weights of the two corrections, in sixteenths (and both corrections in steps of 1/65536): the refining
/// step's, and the frame's own. They are the pair a search over a grid of them found best on the corpus.
const REFINED: i32 = 10;
const DEEPER: i32 = 4;

struct Predictor {
    cx: Context,
    models: models::Set,
    mixer: Mixer,
    refine: Refine,
    inputs: [i32; models::INPUTS],
    /// The learnt probabilities at the cuts, out of 2^30; they start as the scale's own.
    learnt: [u32; NODES + 1],
    /// The cut below the last mixed prediction, and how far above it the prediction was.
    node: usize,
    part: u32,
    /// The lines of the six bytes before, and one over n + 1.5, out of 2^16, for each count.
    deep: Vec<u32>,
    over: Vec<u32>,
    /// For the bit being coded: where its line's first cut is, and how far past it the prediction was.
    deep_at: usize,
    deep_part: u32,
}

impl Predictor {
    fn new() -> Self {
        let cx = Context::new();
        let mut deep = vec![0u32; DEEP_CUTS << DEEP_BITS];
        for (at, slot) in deep.iter_mut().enumerate() {
            *slot = cx.scale.squash_fine((((at % DEEP_CUTS) as i32) << DEEP_STEP) - 2048) << 16 | 2;
        }
        let mut learnt = [0; NODES + 1];
        for (node, slot) in learnt.iter_mut().enumerate() {
            *slot = cx.scale.squash_fine(((node as i32) << STEP) - 2048) << 14;
        }
        Predictor {
            cx,
            models: models::Set::new(),
            mixer: Mixer::new(models::INPUTS),
            refine: Refine::new(),
            inputs: [0; models::INPUTS],
            learnt,
            node: 0,
            part: 0,
            deep,
            over: models::order4::rates(DEEP_LIMIT),
            deep_at: 0,
            deep_part: 0,
        }
    }

    /// The probability, out of 65536, that the bit to come is 1; `history` is the whole bytes coded so far.
    fn predict(&mut self, history: &[u8]) -> u32 {
        self.models.predict(&self.cx, history, &mut self.inputs);
        let mixed = self.mixer.mix(&self.cx, &self.inputs);
        let refined = self.refine.refine(&self.cx, mixed);
        let d = (mixed.clamp(-2048, 2047) + 2048) as u32;
        self.node = (d >> STEP) as usize;
        self.part = d & ((1 << STEP) - 1);
        let whole = 1u32 << STEP;
        let below = self.learnt[self.node] as u64 * (whole - self.part) as u64;
        let above = self.learnt[self.node + 1] as u64 * self.part as u64;
        let seen = ((below + above) >> (STEP + 14)) as i32;
        let hash = ((cx_six(&self.cx).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32) as u32)
            ^ self.cx.partial.wrapping_mul(0xC2B2_AE35);
        self.deep_at = (hash >> (32 - DEEP_BITS)) as usize * DEEP_CUTS + (d >> DEEP_STEP) as usize;
        self.deep_part = d & ((1 << DEEP_STEP) - 1);
        let deeper = line(&self.deep, self.deep_at, self.deep_part, DEEP_STEP) - seen;
        (seen + (refined * REFINED + deeper * DEEPER) / 16).clamp(1, 65535) as u32
    }

    fn update(&mut self, bit: u32) {
        self.models.update(&self.cx, bit);
        self.mixer.update(&self.cx, bit);
        self.refine.update(&self.cx, bit);
        // The two cuts around the prediction (`get_mut`: no check of its bounds, and the node is below NODES).
        let target = if bit == 1 { 1i64 << 30 } else { 0 };
        let mut share = (1i64 << STEP) - self.part as i64;
        for slot in self.learnt.get_mut(self.node..self.node + 2).into_iter().flatten() {
            *slot = (*slot as i64 + (((target - *slot as i64) * share) >> (RATE + STEP - 2))) as u32;
            share = self.part as i64;
        }
        learn(&mut self.deep, self.deep_at, self.deep_part, DEEP_STEP, DEEP_LIMIT, &self.over, bit);
        self.cx.push(bit);
    }
}

/// The six whole bytes before.
fn cx_six(cx: &Context) -> u64 {
    cx.last8 & 0xFFFF_FFFF_FFFF
}

/// What one pass over the text does with each bit: code it, or read it back.
enum Way<'a> {
    Encode(Encoder),
    Decode(Decoder<'a>),
}

/// One pass over `size` bytes, bit by bit, in the same order for both ways: the one loop they share.
/// The text is read from `text`, or, when decoding (`text` is then empty), read back into `back`.
fn pass(text: &[u8], back: &mut Vec<u8>, size: usize, way: &mut Way) {
    let mut predictor = Predictor::new();
    for at in 0..size {
        // The text is empty, or longer than `at` (`get`: no check of its bounds, and no other answer).
        let known = text.get(at).copied().unwrap_or(0) as u32;
        let mut byte = 0;
        for shift in (0..8).rev() {
            let p = predictor.predict(if text.is_empty() { back } else { text.get(..at).unwrap_or(text) });
            let mut bit = (known >> shift) & 1;
            match way {
                Way::Encode(coder) => coder.code(bit, p),
                Way::Decode(coder) => bit = coder.decode(p),
            }
            predictor.update(bit);
            byte = (byte << 1) | bit;
        }
        if text.is_empty() {
            back.push(byte as u8);
        }
    }
    // The predictor is not taken apart: the program ends soon after, and the code that would free each of its
    // tables, one by one, is counted in the program.
    core::mem::forget(predictor);
}

/// The message for the data.
pub fn encode(data: &[u8]) -> Vec<u8> {
    let text = transform::forward(data);
    let mut out = Vec::with_capacity(text.len() / 2 + 64);
    out.extend_from_slice(&(text.len() as u32).to_le_bytes());
    let mut way = Way::Encode(Encoder::new(out));
    pass(&text, &mut Vec::new(), text.len(), &mut way);
    match way {
        Way::Encode(coder) => coder.finish(),
        _ => Vec::new(),
    }
}

/// The data, from its message.
pub fn decode(message: &[u8]) -> Vec<u8> {
    if message.len() < 4 {
        return Vec::new();
    }
    let size = u32::from_le_bytes([message[0], message[1], message[2], message[3]]) as usize;
    let mut text = Vec::with_capacity(size);
    pass(&[], &mut text, size, &mut Way::Decode(Decoder::new(&message[4..])));
    transform::inverse(text)
}
