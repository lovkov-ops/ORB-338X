//! This fork (not the original): what a step of a drum machine has of its own, instead of what
//! the panel has (the app's INSERT NOTES window): the 808's alternate sound (LT or LC ..).
//!
//! It is beside the patterns, whose bytes stay the original's: a value for every sound of every
//! step. 0, as everywhere in a song of the original's, is a step that follows the panel.

/// The values of a drum machine: 32 patterns, 16 steps, 12 sounds (0, the accent, has none).
pub const LEN: usize = 32 * 16 * 12;

/// A drum machine's values ([`at`]).
pub type StepOwn = Box<[u16; LEN]>;

/// The bits of the alternate sound: 1 the first one (LT), 2 the alternate (LC).
const ALT: u16 = 3;

/// The bits a value can have.
const ALL: u16 = ALT;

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

/// `v` without what no step has.
pub fn valid(v: u16) -> u16 {
    let v = v & ALL;
    with_alternate(v, alternate(v))
}
