//! This fork (not the original): the effects lamps of a 303's steps (the app's PATTERN EDIT):
//! whether the synth's sound goes to each of the four effects slots while a step plays. A bit
//! set is a slot it does not go to; 0, every step of a song of the original's, goes to all of
//! them, as the mixer's knobs say. A lamp that changes fades ([`FADE`]), so the synth's note,
//! which goes on over the step, does not click; an effect's tail goes on.
//!
//! It is beside the patterns, whose bytes stay the original's.

/// The values of a 303: 32 patterns, 16 steps.
pub const LEN: usize = 32 * 16;

/// The effects slots.
pub const SLOTS: usize = 4;

/// The samples a lamp's change fades over (about 6 ms).
pub const FADE: usize = 256;

/// A 303's values ([`at`]).
pub type StepFx = Box<[u8; LEN]>;

/// Every step goes to every slot.
pub fn none() -> StepFx {
    Box::new([0; LEN])
}

/// Where the value of a pattern's step is.
pub fn at(pattern: u8, step: usize) -> Option<usize> {
    (pattern < 32 && step < 16).then_some(16 * pattern as usize + step)
}

/// Whether a value's step does not go to slot `slot`.
pub fn is_off(v: u8, slot: usize) -> bool {
    slot < SLOTS && v & (1 << slot) != 0
}

/// `v` with slot `slot`'s lamp off or on.
pub fn with_off(v: u8, slot: usize, off: bool) -> u8 {
    if slot >= SLOTS {
        return v;
    }
    let bit = 1 << slot;
    if off { v | bit } else { v & !bit }
}

/// `v` without what no step has.
pub fn valid(v: u8) -> u8 {
    v & ((1 << SLOTS) - 1)
}

/// The gains of a 303's slots, which follow its lamps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gates {
    gains: [f64; SLOTS],
}

impl Default for Gates {
    fn default() -> Self {
        Gates {
            gains: [1.0; SLOTS],
        }
    }
}

impl Gates {
    /// Whether every slot has all of the sound and keeps it with lamps `off`: nothing to do.
    pub fn open(&self, off: u8) -> bool {
        valid(off) == 0 && self.gains.iter().all(|&g| g == 1.0)
    }

    /// The next `out[slot].len()` gains of each slot, toward the lamps `off`.
    pub fn run(&mut self, off: u8, out: &mut [[f64; crate::frame::BLOCK]; SLOTS]) {
        let step = 1.0 / FADE as f64;
        for (slot, (g, o)) in self.gains.iter_mut().zip(out.iter_mut()).enumerate() {
            let to = if is_off(off, slot) { 0.0 } else { 1.0 };
            for x in o.iter_mut() {
                *g = if *g < to {
                    (*g + step).min(to)
                } else {
                    (*g - step).max(to)
                };
                *x = *g;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::BLOCK;

    #[test]
    fn a_lamp_is_a_bit() {
        let v = with_off(0, 2, true);
        assert!(is_off(v, 2) && !is_off(v, 1));
        assert_eq!(with_off(v, 2, false), 0);
        assert_eq!(valid(0xFF), 0x0F);
        assert_eq!(at(31, 15), Some(LEN - 1));
        assert_eq!(at(32, 0), None);
    }

    #[test]
    fn a_lamp_fades() {
        let mut g = Gates::default();
        assert!(g.open(0));
        let mut out = [[0.0; BLOCK]; SLOTS];
        g.run(0b10, &mut out);
        assert!(!g.open(0));
        assert_eq!(out[0], [1.0; BLOCK]);
        assert!(out[1][0] < 1.0 && out[1][0] > 0.99);
        assert!(out[1].windows(2).all(|w| w[1] < w[0]));
        for _ in 0..FADE / BLOCK {
            g.run(0b10, &mut out);
        }
        assert_eq!(out[1][BLOCK - 1], 0.0);
        for _ in 0..=FADE / BLOCK {
            g.run(0, &mut out);
        }
        assert!(g.open(0));
    }
}
