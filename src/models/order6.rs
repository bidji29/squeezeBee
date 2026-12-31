//! Order 6: the six bytes before, and the bits of this byte known so far, choose one count.
//!
//! The slots, their counts, their checks, the hash and the two predictions are order 4's (`Checked`).

use super::order4::Checked;
use crate::context::Context;

pub const OUTPUTS: usize = 2;

/// The table holds 2^BITS slots: few, so that a context keeps its slot only while it is recent (measured, with four
/// slots looked at: 2^15, 2^18 and 2^22 did less well).
const BITS: u32 = 14;

pub struct Model {
    table: Checked,
}

impl Model {
    pub fn new() -> Self {
        Model { table: Checked::new(BITS) }
    }

    /// The context has the last eight bytes: `history` is not read.
    pub fn predict(&mut self, cx: &Context, _history: &[u8], out: &mut [i32]) {
        self.table.predict(cx.last8 << 16, cx, out);
    }

    pub fn update(&mut self, _cx: &Context, bit: u32) {
        self.table.update(bit);
    }
}
