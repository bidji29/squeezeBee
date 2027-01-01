//! The logistic scale. A probability p of a 1, out of 4096, is `stretch`ed to ln(p / (1 - p)) in steps of 1/256,
//! from -2048 to 2047; `squash` goes back. Predictions are added and weighed on the stretched scale, where a
//! confident model counts for more than a hesitant one, and squashed once, for the coder.
//!
//! Twelve bits are too few where the prediction is nearly sure (the last step before certainty is 1 in 4096,
//! and the steps before it are as coarse): `squash_fine` gives the same probability out of 65536, for the coder.
//!
//! Both are tables, filled when the program starts, with the four operations alone (the program has no
//! mathematical library): the same tables on every machine.

use alloc::boxed::Box;

/// The tables are arrays of a fixed size: an index the compiler sees is below 4096 needs no check of its bounds.
pub struct Scale {
    squash: Box<[u16; 4096]>,
    fine: Box<[u16; 4096]>,
    stretch: Box<[i16; 4096]>,
}

impl Scale {
    pub fn new() -> Self {
        let mut squash = Box::new([0u16; 4096]);
        let mut fine = Box::new([0u16; 4096]);
        for (at, (slot, fine)) in squash.iter_mut().zip(fine.iter_mut()).enumerate() {
            let e = 1.0 + exp(-((at as i32 - 2048) as f64) / 256.0);
            *slot = ((4096.0 / e + 0.5) as u32).clamp(1, 4095) as u16;
            *fine = ((65536.0 / e + 0.5) as u32).clamp(1, 65535) as u16;
        }
        // stretch(p): the first step whose squash reaches p.
        let mut stretch = Box::new([0i16; 4096]);
        let mut d = 0usize;
        for (p, slot) in stretch.iter_mut().enumerate() {
            while d < 4095 && (squash[d] as usize) < p {
                d += 1;
            }
            *slot = (d as i32 - 2048) as i16;
        }
        // A count at the top of its range is as sure as one at the bottom: the far ends are a pair.
        stretch[4095] = 2047;
        Scale { squash, fine, stretch }
    }

    /// The probability, out of 4096 (1 to 4095), of a stretched prediction.
    pub fn squash(&self, d: i32) -> u32 {
        self.squash[(d.clamp(-2048, 2047) + 2048) as usize] as u32
    }

    /// The same probability out of 65536 (1 to 65535): sixteen bits, for the coder.
    pub fn squash_fine(&self, d: i32) -> u32 {
        self.fine[(d.clamp(-2048, 2047) + 2048) as usize] as u32
    }

    /// The stretched prediction (-2048 to 2047) of a probability out of 4096.
    pub fn stretch(&self, p: u32) -> i32 {
        self.stretch[p.min(4095) as usize] as i32
    }
}

/// e to the x, for the few hundred values the tables need: x = k ln 2 + r, the series of e to the r, then k doublings.
fn exp(x: f64) -> f64 {
    const LN2: f64 = 0.693_147_180_559_945_3;
    let k = if x >= 0.0 { (x / LN2 + 0.5) as i32 } else { -((-x / LN2 + 0.5) as i32) };
    let r = x - (k as f64) * LN2;
    let mut term = 1.0;
    let mut sum = 1.0;
    let mut n = 1;
    while n <= 16 {
        term *= r / (n as f64);
        sum += term;
        n += 1;
    }
    let mut doubled = 1.0;
    let mut i = 0;
    while i < k.abs() {
        doubled *= 2.0;
        i += 1;
    }
    if k >= 0 {
        sum * doubled
    } else {
        sum / doubled
    }
}
