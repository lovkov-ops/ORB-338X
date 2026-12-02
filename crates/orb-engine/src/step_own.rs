//! This fork (not the original): what a step of a drum machine has of its own, instead of what
//! the panel has (the app's INSERT NOTES window): the 808's alternate sound (LT or LC ..), the
//! lamps of the effects slots ([`crate::frame::voices`]) of the 808 and the 909, and the pan of
//! the hit ([`pan`]). A hit keeps the lamps and the pan of its step until its voice's next hit.
//!
//! It is beside the patterns, whose bytes stay the original's: a value for every sound of every
//! step. 0, as everywhere in a song of the original's, is a step that follows the panel.

/// The values of a drum machine: 32 patterns, 16 steps, 12 sounds (0, the accent, has none).
pub const LEN: usize = 32 * 16 * 12;

/// A drum machine's values ([`at`]).
pub type StepOwn = Box<[u16; LEN]>;

/// The bits of the alternate sound: 1 the first one (LT), 2 the alternate (LC).
const ALT: u16 = 3;

/// The bits of slot 0's lamp: 1 off, 2 on; the other slots' are the next ones.
const LAMP: u16 = 3 << LAMP_AT;
const LAMP_AT: usize = 2;

/// The bits of every slot's lamp.
const LAMPS: u16 = 0b1111_1111 << LAMP_AT;

/// The bits of the pan: 0 as the panel's, 1..=[`PANS`] one of the pans from left to right.
const PAN_AT: usize = 10;
const PAN: u16 = 0b11_1111 << PAN_AT;
/// How many pans a step has of its own (the middle one 64, as the panel's knob).
pub const PANS: u16 = 63;

/// The bits a value can have.
const ALL: u16 = ALT | LAMPS | PAN;

/// Every step follows the panel.
pub fn none() -> StepOwn {
    Box::new([0; LEN])
}

/// Where the value of sound `inst` of a pattern's step is.
pub fn at(pattern: u8, step: usize, inst: usize) -> Option<usize> {
    (pattern < 32 && step < 16 && inst < 12).then_some(12 * (16 * pattern as usize + step) + inst)
}

/// Whether a value has the alternate sound; `None`: as the panel's switch.
pub fn alternate(v: u16) -> Option<bool> {
    match v & ALT {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

/// `v` with the alternate sound, with the first one, or as the panel's switch.
pub fn with_alternate(v: u16, on: Option<bool>) -> u16 {
    v & !ALT | on.map_or(0, |on| 1 + u16::from(on))
}

/// Whether sound `inst` (the 808's LT, MT, HT, RS, CP) has an alternate one.
pub fn has_alternate(inst: usize) -> bool {
    (3..=7).contains(&inst)
}

/// The pan of a value (0 left .. 64 the middle .. 127 right); `None`: as the panel's.
pub fn pan(v: u16) -> Option<u8> {
    let f = (v & PAN) >> PAN_AT;
    (f > 0)
        .then(|| ((u32::from(f) - 1) * 127 + 31) / 62)
        .map(|p| p as u8)
}

/// `v` with the pan nearest to `pan` (0..=127), or as the panel's.
pub fn with_pan(v: u16, pan: Option<u8>) -> u16 {
    let f = pan.map_or(0, |p| (u16::from(p.min(127)) * 62 + 63) / 127 + 1);
    v & !PAN | f << PAN_AT
}

/// `v` without what no step has.
pub fn valid(v: u16) -> u16 {
    let v = v & ALL;
    let v = with_alternate(v, alternate(v));
    (0..4).fold(v, |v, s| with_lamp(v, s, lamp(v, s)))
}

/// Whether a value has effects slot `s`'s lamp on; `None`: as the panel's.
pub fn lamp(v: u16, s: usize) -> Option<bool> {
    match v >> (2 * s) & LAMP {
        x if x == LAMP => None,
        0 => None,
        x => Some(x >> LAMP_AT == 2),
    }
}

/// `v` with effects slot `s`'s lamp on, off, or as the panel's.
pub fn with_lamp(v: u16, s: usize, on: Option<bool>) -> u16 {
    let bits = on.map_or(0, |on| 1 + u16::from(on));
    v & !(LAMP << (2 * s)) | bits << (LAMP_AT + 2 * s)
}

/// The lamps alone.
pub fn lamps_of(v: u16) -> u16 {
    v & LAMPS
}

/// The lamps a hit has (bit s the slot s), those of the panel being `panel`.
pub fn lamps(v: u16, panel: u8) -> u8 {
    (0..4).fold(panel, |l, s| match lamp(v, s) {
        Some(true) => l | 1 << s,
        Some(false) => l & !(1 << s),
        None => l,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_has_the_sound_and_the_lamps() {
        assert_eq!(lamps(0, 0b0101), 0b0101);
        let v = with_lamp(with_lamp(2, 0, Some(false)), 3, Some(true));
        assert_eq!(v, 2 | 1 << 2 | 2 << 8);
        assert_eq!(alternate(v), Some(true));
        assert_eq!(
            [0, 1, 2, 3].map(|s| lamp(v, s)),
            [Some(false), None, None, Some(true)]
        );
        assert_eq!(lamps(v, 0b0101), 0b1100);
        assert_eq!(with_lamp(with_lamp(v, 0, None), 3, None), 2);
        assert_eq!(lamps_of(v), v & !3);
        // what no step has goes
        assert_eq!(valid(u16::MAX), with_pan(0, Some(127)));
        assert_eq!(valid(v | 3 << 4), v);
        // the pan, the middle and the ends as the panel's knob
        assert_eq!(pan(v), None);
        for p in [0, 64, 127] {
            assert_eq!(pan(with_pan(v, Some(p))), Some(p));
        }
        assert_eq!(
            pan(with_pan(v, Some(30))).map(|p| p.abs_diff(30) <= 1),
            Some(true)
        );
        let w = with_pan(v, Some(10));
        assert_eq!(
            (alternate(w), lamps(w, 0b0101), valid(w)),
            (Some(true), 0b1100, w)
        );
        assert_eq!(with_pan(w, None), v);
        assert_eq!(PANS as usize, (PAN >> PAN_AT) as usize);
    }
}
