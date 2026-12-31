//! Order 8: the eight bytes before, and the bits of this byte known so far, choose one count.
//!
//! The slots, their counts, their checks and the hash are order 4's (`Checked`).
//!
//! Two predictions, as order 4's, in the other order: the count scaled by how much it has seen first, then the
//! count's own, stretched (measured: a little better first, where the mixer's fourth set reads one input).

use super::order4::Checked;
use crate::context::Context;

pub const OUTPUTS: usize = 2;

/// The table holds 2^BITS slots, 256 MB: many, since an order-8 context is rare (measured, with one slot for each
/// hash: 2^22, 2^24 and 2^25 did less well, and 2^16 or 2^18 worse than no model at all).
const BITS: u32 = 26;

pub struct Model {
    table: Checked,
}

impl Model {
    pub fn new() -> Self {
        Model { table: Checked::new(BITS) }
    }

    /// The context has the last eight bytes: `history` is not read.
    pub fn predict(&mut self, cx: &Context, _history: &[u8], out: &mut [i32]) {
        self.table.predict(cx.last8, cx, out);
        out.swap(0, 1);
    }

    pub fn update(&mut self, _cx: &Context, bit: u32) {
        self.table.update(bit);
    }
}
