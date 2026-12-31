//! Order 5: the five bytes before, and the bits of this byte known so far, choose one count.
//!
//! The slots, their counts, their checks, the hash and the two predictions are order 4's (`Checked`).

use super::order4::Checked;
use crate::context::Context;

pub const OUTPUTS: usize = 2;

/// The table holds 2^BITS slots, as many as order 4's (measured, with one slot for each hash: 2^20 and 2^22 did
/// less well).
const BITS: u32 = 24;

pub struct Model {
    table: Checked,
}

impl Model {
    pub fn new() -> Self {
        Model { table: Checked::new(BITS) }
    }

    /// The context has the last eight bytes: `history` is not read.
    pub fn predict(&mut self, cx: &Context, _history: &[u8], out: &mut [i32]) {
        self.table.predict(cx.last8 << 24, cx, out);
    }

    pub fn update(&mut self, _cx: &Context, bit: u32) {
        self.table.update(bit);
    }
}
