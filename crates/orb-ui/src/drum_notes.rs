//! This fork: PATTERN EDIT of the drum machines (its title "Rhythm edit"), the window of an
//! 808's or a 909's pattern (notes.rs has the window itself), drawn after the user's mockups
//! (`SVG FILES/INSERT NOTES`).
//!
//! At the left the sounds, the chosen one orange; a row of sixteen steps for each. They are the
//! pattern's own steps, the ones the machine's step buttons write.
//!
//! - A press on an 808's step writes a hit or takes it away. A press on a 909's step does what its
//!   step button does: a hit (orange), a strong one (red), none; with the FLAM button, or Ctrl and
//!   Option, a flam (green). A drag gives the other steps the first one's value. A step pressed
//!   chooses its sound; a hit written is heard (a drag: once a sound), not with Shift.
//! - A press on a sound's name chooses it and plays it (Shift: only chooses).
//! - Under the steps ACCENT, the machine's accent (AC), and the 909's FLAM, of the chosen sound: on
//!   writes a flam, off leaves a hit. A drag over them gives them all the first's value.
//! - The 808's LT / LC .. CP / MA have a name for each of the two sounds. The chosen one (until a
//!   press on one, the one of the panel's switch) is what a press on a step writes, for that step
//!   alone, whatever the switch says; on a hit of the other sound it takes its place, on its own it
//!   takes the hit away. A hit is red, one of the alternate sound orange, with its name; a pale one
//!   is of a hit that follows the panel's switch (an old song's, a step button's), as a right click
//!   lets a hit do again. (`orb_engine::step_own`)
//! - Under them PAN, a knob for each step of the chosen sound: the pan its hit has, with a trail
//!   from the middle to it (red on the 808, orange on the 909), a pale one the FLIP face's pan of
//!   the sound (it follows the panel). A drag up or down gives the step its own pan, which the
//!   sound keeps until its next hit, a double click the middle; a right click lets it follow the
//!   panel again.
//! - Under them the four effects slots' LEDs, of the chosen sound (its name in the FX box): whether
//!   the step's hit goes to the slot's effect, lit or not as the FLIP face's lamp of the sound. A
//!   click switches the step alone, a double click every step as its first click left this one; a
//!   right click, or a press on the FLIP face's lamp (there for every step), is as the lamp again.
//!   A step keeps its effects without the hit. The FLIP face's lamps show what the pattern's hits
//!   have: lit when all of them go to the effect, pale when some do; while it plays, as the last
//!   one heard.

use eframe::egui::{Align2, Color32, Modifiers, Pos2, Rect, Shape, Stroke, Vec2};

use orb_engine::step_own;

use crate::app::App;
use crate::behavior::{self, Mods};
use crate::generate::GREEN;
use crate::model::Event;
use crate::notes::{
    BLACK, DARK, EDGE, GRID_X, GRID_Y, Grab, LIGHT, PAR_DY, PAR_H, PAR_W, Pen, RED, STEP_DX,
    STEP_W, SYMBOL, WHITE,
};
use crate::palette::{INK_DIM, SLATE_DARK};

/// The sounds, as the steps have them (0 the accent), the 808's and the 909's.
pub const SOUNDS: [[&str; 12]; 2] = [
    [
        "AC", "BD", "SD", "LT", "MT", "HT", "RS", "CP", "CB", "CY", "OH", "CH",
    ],
    [
        "AC", "BD", "SD", "LT", "MT", "HT", "RS", "CP", "CH", "OH", "CC", "RC",
    ],
];
/// The rows under the steps, the 808's and the 909's.
pub const PARAMS: [&[&str]; 2] = [&["ACCENT"], &["ACCENT", "FLAM"]];
/// The 808's alternate sounds, from LT's on.
const ALTERNATES: [&str; 5] = ["LC", "MC", "HC", "CL", "MA"];

/// A sound's row; its name's left and width; the parameters' top.
pub(crate) const ROW_H: f32 = 13.5;
const NAME_X: f32 = 22.0;
const NAME_W: f32 = 52.0;
/// A name of the two a sound with an alternate one has.
const HALF_W: f32 = 25.5;
const PAR_Y: f32 = GRID_Y + 11.0 * ROW_H + 8.0;

const ORANGE: Color32 = Color32::from_rgb(0xf0, 0x8a, 0x24);
/// The effects' rows, lower than the parameters' by this; their number.
pub(crate) const FX_GAP: f32 = 3.0;
pub(crate) const SLOTS: usize = 4;
/// The chosen sound's big name, left of the effects' rows: its middle (x) and size.
pub(crate) const BIG_X: f32 = 22.0;
pub(crate) const BIG_SIZE: f32 = 13.0;
/// The R buttons of the pan row and the effects' rows: their left, width and height.
pub(crate) const DICE: (f32, f32, f32) = (42.5, 9.0, 8.5);
/// How likely R turns an effect on at a step, and with two others on there already; how likely
/// it puts a pan hard left or right, and leaves one the panel's (else any pan).
pub(crate) const FX_CHANCE: f64 = 0.3;
pub(crate) const CROWDED_CHANCE: f64 = 0.05;
const HARD_PAN_CHANCE: f64 = 0.45;
const PANEL_PAN_CHANCE: f64 = 0.2;
/// The row of the pan knobs (as tall as a parameter's, the knob as its buttons), their radius, and
/// how much a panel pixel of a drag turns one.
const PAN_DY: f32 = 12.0;
const KNOB_R: f32 = 4.0;
/// How far out of the knob its trail goes; the middle pan, where a double click puts it; the
/// place a double click on the pan row has as a parameter's.
const TRAIL_DR: f32 = 1.2;
const MIDDLE: u8 = 64;
const PAN_ROW: usize = usize::MAX;
const PAN_PER_PX: f32 = 2.0;
/// The effects lamps' LEDs: their radius, and how dark their ring is, lit on the 808 and the
/// 909, and not lit.
pub(crate) const LED_R: f32 = 2.0;
pub(crate) const LED_RING: [u8; 3] = [130, 64, 191];

/// The 808's and the 909's FLIP faces' lamps, on (`flip808lamp_on`, `flip909lamp_on`).
pub(crate) const LAMPS: [Color32; 2] = [
    Color32::from_rgb(0xff, 0x26, 0x1e),
    Color32::from_rgb(0xff, 0x8a, 0x15),
];
/// A second press on an effect's button this soon (seconds) is a double one.
pub(crate) const DOUBLE: f64 = 0.35;
const ORANGE_EDGE: Color32 = Color32::from_rgb(0xc9, 0x63, 0x2a);
/// The 808's red: its first sounds' hits and its big name; its light red: the alternate sounds'
/// hits and the chosen sound's name (`SVG FILES/ARRANGER/1`).
const RED_808: Color32 = Color32::from_rgb(0xe2, 0x41, 0x3b);
const SALMON: Color32 = Color32::from_rgb(0xe7, 0x6e, 0x5d);
const SALMON_EDGE: Color32 = Color32::from_rgb(0xb0, 0x45, 0x3a);
/// The names' plates and their edges.
const PLATES: [(Color32, Color32); 2] = [
    (
        Color32::from_rgb(0xf7, 0xf0, 0xc8),
        Color32::from_rgb(0x8a, 0x85, 0x68),
    ),
    (
        Color32::from_rgb(0xe9, 0xe7, 0xdf),
        Color32::from_rgb(0x9a, 0xa0, 0xa6),
    ),
];

/// The parameters of row `row`'s window, its height.
fn params(row: usize) -> usize {
    PARAMS[row - 2].len()
}

/// Whether sound `inst` of drum machine `row` has an alternate one.
pub(crate) fn has_alternate(row: usize, inst: usize) -> bool {
    row == 2 && step_own::has_alternate(inst)
}

/// The top of parameter `i`'s buttons; after the machine's parameters (and the pan knobs) the
/// effects slots'.
fn param_y(row: usize, i: usize) -> f32 {
    let gap = if i < params(row) {
        0.0
    } else {
        FX_GAP + PAN_DY
    };
    PAR_Y + PAR_DY * i as f32 + gap
}

/// The top of the pan knobs' row, between the machine's parameters and the effects slots.
fn pan_y(row: usize) -> f32 {
    PAR_Y + PAR_DY * params(row) as f32 + FX_GAP
}

/// The effects slot parameter `i` is of.
fn slot_of(row: usize, i: usize) -> Option<usize> {
    i.checked_sub(params(row))
}

/// The middle (y) of R button `which`'s row: the pan row's (0), else effects slot `which - 1`'s.
fn dice_y(row: usize, which: usize) -> f32 {
    let top = match which {
        0 => pan_y(row),
        _ => param_y(row, params(row) + which - 1),
    };
    top + PAR_H / 2.0
}

/// R button `which`'s place.
fn dice_at(row: usize, which: usize) -> (f32, f32, f32, f32) {
    let (x, w, h) = DICE;
    (x, dice_y(row, which) - h / 2.0, w, h)
}

pub(crate) fn height(row: usize) -> f32 {
    param_y(row, params(row) + SLOTS) + 5.0
}

impl App {
    /// The sound of drum machine `row` that is chosen on the panel.
    pub(crate) fn drum_chosen(&self, row: usize) -> usize {
        if row == 2 {
            self.panel.inst808
        } else {
            self.panel.inst909
        }
    }

    /// The value of a step of drum machine `row`'s pattern, selected or not: the edits of this
    /// frame, then the pattern's bytes.
    pub fn drum_step(&self, row: usize, pattern: u8, inst: usize, step: usize) -> u8 {
        let place = 2 + 12 * step + inst;
        let edit = self.panel.events.iter().rev().find_map(|e| match *e {
            Event::PatternByte {
                row: r,
                pattern: p,
                at,
                value,
            } if (r, p, at) == (row, pattern, place) => Some(value),
            _ => None,
        });
        if let Some(v) = edit {
            return v;
        }
        match &self.link {
            Some(link) => link.patterns()[row][194 * pattern as usize + place],
            // a panel alone has only the selected pattern
            None if self.panel.rows[row].pattern != pattern => 0,
            None if row == 2 => u8::from(self.panel.steps808[inst][step]),
            None => self.panel.steps909[inst][step],
        }
    }

    /// Writes a step of drum machine `row`'s pattern, selected or not; a hi-hat of the 909 takes
    /// the other one away.
    pub fn put_drum_step(&mut self, row: usize, pattern: u8, inst: usize, step: usize, value: u8) {
        if self.drum_step(row, pattern, inst, step) == value {
            return;
        }
        self.panel.events.push(Event::PatternByte {
            row,
            pattern,
            at: 2 + 12 * step + inst,
            value,
        });
        if self.panel.rows[row].pattern == pattern {
            if row == 2 {
                self.panel.steps808[inst][step] = value != 0;
            } else {
                self.panel.steps909[inst][step] = value;
            }
        }
        if value == 0 {
            let own = self.panel.step_own(row, pattern, step, inst);
            let own = step_own::with_alternate(own, None);
            self.panel.put_step_own(row, pattern, step, inst, own);
        }
        if row == 3 && value != 0 && (inst == 8 || inst == 9) {
            self.put_drum_step(row, pattern, 17 - inst, step, 0);
        }
    }

    /// The open window's row and pattern.
    pub(crate) fn drum_window(&self) -> Option<(usize, u8)> {
        let n = self.notes.as_ref().filter(|n| n.row >= 2)?;
        Some((n.row, n.pattern))
    }

    /// The place of step `step` of sound `inst` (1..=11; panel pixels).
    pub fn drum_rect(&self, inst: usize, step: usize) -> Option<(f32, f32, f32, f32)> {
        let x = GRID_X + STEP_DX * step as f32;
        self.in_notes((x, GRID_Y + ROW_H * (inst as f32 - 1.0), STEP_W, ROW_H))
    }

    /// The name of sound `inst`.
    pub fn drum_name_rect(&self, inst: usize) -> Option<(f32, f32, f32, f32)> {
        let y = GRID_Y + ROW_H * (inst as f32 - 1.0);
        self.in_notes((NAME_X, y, NAME_W, ROW_H))
    }

    /// The name of one of the two sounds `inst` of the 808 has.
    pub fn drum_half_rect(&self, inst: usize, alternate: bool) -> Option<(f32, f32, f32, f32)> {
        let (x, y, w, h) = self.drum_name_rect(inst)?;
        let dx = if alternate { w - HALF_W } else { 0.0 };
        Some((x + dx, y, HALF_W, h))
    }

    /// The button of parameter `i` ([`PARAMS`], then the effects slots) of step `step`.
    pub fn drum_param_rect(&self, step: usize, i: usize) -> Option<(f32, f32, f32, f32)> {
        let (row, _) = self.drum_window()?;
        let x = GRID_X + STEP_DX * step as f32 + 2.5;
        self.in_notes((x, param_y(row, i), PAR_W, PAR_H))
    }

    /// The pan knob of step `step` of the chosen sound.
    pub fn drum_pan_rect(&self, step: usize) -> Option<(f32, f32, f32, f32)> {
        let (row, _) = self.drum_window()?;
        let x = GRID_X + STEP_DX * step as f32 + STEP_W / 2.0 - KNOB_R;
        let y = pan_y(row) + PAR_H / 2.0 - KNOB_R;
        self.in_notes((x, y, 2.0 * KNOB_R, 2.0 * KNOB_R))
    }

    /// R button `which`'s place (0 the pan row's, else an effect's).
    pub fn drum_dice_rect(&self, which: usize) -> Option<(f32, f32, f32, f32)> {
        let (row, _) = self.drum_window()?;
        self.in_notes(dice_at(row, which))
    }

    /// Whether R button `which` is held, and lit.
    pub fn drum_dice_lit(&self, which: usize) -> bool {
        let grab = self.notes.as_ref().and_then(|n| n.grab);
        grab == Some(Grab::Dice(which))
    }

    /// R: the chosen sound's pans (`which` 0) or its lamps of an effect, at random, at each step
    /// of the pattern. An effect is seldom on where two others are already.
    fn roll_dice(&mut self, row: usize, pattern: u8, which: usize) {
        let inst = self.drum_chosen(row);
        let len = self.notes_len().unwrap_or(16).min(16);
        for s in 0..len {
            if which == 0 {
                let u = self.rng.unit();
                let pan = if u < HARD_PAN_CHANCE {
                    Some(if self.rng.chance(0.5) { 0 } else { 127 })
                } else if u < HARD_PAN_CHANCE + PANEL_PAN_CHANCE {
                    None
                } else {
                    Some(self.rng.below(128) as u8)
                };
                self.put_drum_pan(row, pattern, s, pan);
                continue;
            }
            let slot = which - 1;
            let others = (0..SLOTS).filter(|&o| o != slot);
            let on = |o: &usize| self.drum_lamp((row, pattern), inst, s, *o);
            let chance = match others.filter(on).count() {
                0 | 1 => FX_CHANCE,
                _ => CROWDED_CHANCE,
            };
            let on = self.rng.chance(chance);
            self.put_drum_lamp(row, pattern, s, slot, Some(on));
        }
    }

    /// The pan of a step's hit of sound `inst` (0 left, 127 right), and whether it is the step's
    /// own; else the FLIP face's pan of the sound.
    pub fn drum_pan(&self, (row, pattern): (usize, u8), inst: usize, step: usize) -> (u8, bool) {
        let own = self.panel.step_own(row, pattern, step, inst);
        match step_own::pan(own) {
            Some(pan) => (pan, true),
            None => (self.panel.voice_mix(row - 2).pan[inst], false),
        }
    }

    /// Gives a step's hit of the chosen sound its own pan, or takes it away; the accent has none.
    fn put_drum_pan(&mut self, row: usize, pattern: u8, step: usize, pan: Option<u8>) {
        let inst = self.drum_chosen(row);
        if inst != 0 {
            let own = self.panel.step_own(row, pattern, step, inst);
            let own = step_own::with_pan(own, pan);
            self.panel.put_step_own(row, pattern, step, inst, own);
        }
    }

    /// Whether a hit of sound `inst` goes to effects slot `slot`: the step's own, else the
    /// panel's lamp.
    pub fn drum_lamp(
        &self,
        (row, pattern): (usize, u8),
        inst: usize,
        step: usize,
        slot: usize,
    ) -> bool {
        let own = self.panel.step_own(row, pattern, step, inst);
        let panel = || self.panel_lamp(row, inst, slot);
        step_own::lamp(own, slot).unwrap_or_else(panel)
    }

    /// The FLIP face's lamp of sound `inst`; the accent has none.
    fn panel_lamp(&self, row: usize, inst: usize, slot: usize) -> bool {
        inst != 0 && self.panel.fx_lamp(row - 2, inst, slot)
    }

    /// The pattern of drum machine `row` the FLIP face's lamps are of: the open window's, else
    /// the selected one.
    fn fx_pattern(&self, row: usize) -> u8 {
        (self.drum_window().filter(|w| w.0 == row)).map_or(self.panel.rows[row].pattern, |w| w.1)
    }

    /// The effects lamp of a step of the FLIP face's pattern that plays sound `inst`, for each of
    /// its hits; of every step when the sound has none.
    fn fx_steps(&self, row: usize, inst: usize, slot: usize) -> Vec<(usize, bool)> {
        let pattern = self.fx_pattern(row);
        let lit = self.panel_lamp(row, inst, slot);
        let lamp = |s: usize| {
            let own = self.panel.step_own(row, pattern, s, inst);
            (s, step_own::lamp(own, slot).unwrap_or(lit))
        };
        let len = self.panel.rows[row].len[pattern as usize % 32].clamp(1, 16) as usize;
        let hit = |s: &usize| self.drum_step(row, pattern, inst, *s) != 0;
        let hits: Vec<_> = (0..len).filter(hit).map(lamp).collect();
        if hits.is_empty() {
            (0..len).map(lamp).collect()
        } else {
            hits
        }
    }

    /// How the FLIP face's lamp of sound `inst` and slot `slot` is lit, as the sound's hits in the
    /// pattern go to the effect: all of them, some (`None`) or none. While the pattern plays, as
    /// the last one heard.
    pub fn fx_lit(&self, row: usize, inst: usize, slot: usize) -> Option<bool> {
        let steps = self.fx_steps(row, inst, slot);
        let first = steps.first().is_none_or(|s| s.1);
        if steps.iter().all(|s| s.1 == first) {
            return Some(first);
        }
        let now = match row {
            2 => self.panel.playing_step808,
            _ => self.panel.playing_step909,
        };
        let now = now.filter(|_| self.panel.transport.playing);
        let now = now.filter(|_| self.fx_pattern(row) == self.panel.rows[row].pattern)?;
        let before = steps.iter().rev().find(|s| s.0 <= now);
        before.or(steps.last()).map(|s| s.1)
    }

    /// The pan the FLIP face's knob of sound `inst` shows while its pattern plays: the last hit
    /// heard's own (PATTERN EDIT's); none when that hit has none, or the pattern is still.
    pub fn flip_pan_heard(&self, row: usize, inst: usize) -> Option<u8> {
        let pattern = self.panel.rows[row].pattern;
        let now = match row {
            2 => self.panel.playing_step808,
            _ => self.panel.playing_step909,
        };
        let now = now.filter(|_| self.panel.transport.playing)?;
        let len = self.panel.rows[row].len[pattern as usize % 32].clamp(1, 16) as usize;
        let hits: Vec<_> = (0..len)
            .filter(|&s| self.drum_step(row, pattern, inst, s) != 0)
            .collect();
        let last = hits.iter().rev().find(|&&s| s <= now).or(hits.last())?;
        step_own::pan(self.panel.step_own(row, pattern, *last, inst))
    }

    /// A press on the FLIP face's lamp: off when every hit goes to the effect, else on, for every
    /// step.
    pub(crate) fn press_fx(&mut self, row: usize, inst: usize, slot: usize) {
        let on = !self.fx_steps(row, inst, slot).iter().all(|s| s.1);
        self.panel.set_fx(row - 2, inst, slot, on);
    }

    /// Gives a step its own lamp, or takes it away; one as the panel's is not its own.
    fn put_drum_lamp(&mut self, row: usize, pattern: u8, step: usize, at: usize, on: Option<bool>) {
        let inst = self.drum_chosen(row);
        // the accent has no effects
        if inst != 0 {
            let on = on.filter(|&on| on != self.panel_lamp(row, inst, at));
            let own = self.panel.step_own(row, pattern, step, inst);
            let own = step_own::with_lamp(own, at, on);
            self.panel.put_step_own(row, pattern, step, inst, own);
        }
    }

    /// Whether a step of the 808 plays sound `inst`'s alternate one: its own choice, else the
    /// panel's switch.
    pub fn drum_alternate(&self, pattern: u8, step: usize, inst: usize) -> bool {
        let own = self.panel.step_own(2, pattern, step, inst);
        step_own::has_alternate(inst)
            && step_own::alternate(own).unwrap_or_else(|| self.panel_alternate(inst))
    }

    fn panel_alternate(&self, inst: usize) -> bool {
        let id = format!("tr808.slot{inst}_switch");
        self.panel.switch_position(&id) == 0
    }

    /// Whether the name chosen of sound `inst`'s two, which the 808's window writes, is the
    /// alternate one's.
    pub fn drum_pen(&self, inst: usize) -> bool {
        self.notes_look.alternate[inst].unwrap_or_else(|| self.panel_alternate(inst))
    }

    /// Whether sound `inst`'s name in the window is the alternate one's.
    fn drum_named_alternate(&self, row: usize, inst: usize) -> bool {
        has_alternate(row, inst) && self.drum_pen(inst)
    }

    /// Writes a hit (or none) of the window's sound `inst`: the 808's has the chosen name's sound
    /// for its own.
    fn put_hit(&mut self, row: usize, pattern: u8, inst: usize, step: usize, value: u8) {
        self.put_drum_step(row, pattern, inst, step, value);
        if has_alternate(row, inst) {
            let on = (value != 0).then(|| self.drum_pen(inst));
            self.put_drum_alternate(pattern, step, inst, on);
        }
    }

    /// Gives a step of the 808 its own choice, or takes it away.
    pub(crate) fn put_drum_alternate(
        &mut self,
        pattern: u8,
        step: usize,
        inst: usize,
        on: Option<bool>,
    ) {
        let own = self.panel.step_own(2, pattern, step, inst);
        let own = step_own::with_alternate(own, on);
        self.panel.put_step_own(2, pattern, step, inst, own);
    }

    /// The sound and the step at a place of the window; past the edges the ones at them.
    pub(crate) fn drum_place(&self, p: Pos2) -> (usize, usize) {
        let inst = 1 + ((p.y - GRID_Y) / ROW_H).clamp(0.0, 10.0) as usize;
        let len = self.notes_len().unwrap_or(16) as f32;
        let step = ((p.x - GRID_X) / STEP_DX).clamp(0.0, len - 1.0) as usize;
        (inst, step)
    }

    /// Sound `inst` is the machine's chosen one, and is heard as its name has it, or as a step of
    /// the window's pattern has it.
    fn drum_choose(&mut self, row: usize, inst: usize, heard: bool, step: Option<usize>) {
        self.panel.select_instrument(row == 2, inst);
        if heard {
            let own = step.zip(self.drum_window());
            let own = match own {
                Some((s, (_, p))) => self.panel.step_own(row, p, s, inst),
                None if has_alternate(row, inst) => {
                    step_own::with_alternate(0, Some(self.drum_pen(inst)))
                }
                None => 0,
            };
            self.audition_drum(row == 2, inst, own);
        }
    }

    /// Whether parameter `i` of a step is on.
    fn drum_param(&self, row: usize, pattern: u8, i: usize, step: usize) -> bool {
        if let Some(slot) = slot_of(row, i) {
            let inst = self.drum_chosen(row);
            self.drum_lamp((row, pattern), inst, step, slot)
        } else if i == 0 {
            self.drum_step(row, pattern, 0, step) != 0
        } else {
            self.drum_step(row, pattern, self.drum_chosen(row), step) > 2
        }
    }

    fn put_drum_param(&mut self, row: usize, pattern: u8, i: usize, step: usize, on: bool) {
        if let Some(slot) = slot_of(row, i) {
            self.put_drum_lamp(row, pattern, step, slot, Some(on));
            return;
        }
        if self.drum_param(row, pattern, i, step) == on {
            return;
        }
        let inst = self.drum_chosen(row);
        let (inst, value) = match (i, on) {
            (0, false) => (0, 0),
            // the 808's accent is a hit, the 909's is its strong one, as their buttons write
            (0, true) => (0, row as u8 - 1),
            (_, true) => (inst, 3),
            (_, false) => (inst, 1),
        };
        // the accent has no flam
        if i == 0 || inst != 0 {
            self.put_drum_step(row, pattern, inst, step, value);
        }
    }

    /// A press at a place of the window, in none of its own buttons.
    /// The sound a press at place `p` of a drum machine's window would make (its name, a hit
    /// put on its step), heard now ([`App::notes_hear_at`]). True when something was heard.
    pub(crate) fn drum_hear_at(&mut self, p: Pos2) -> bool {
        let Some((row, pattern)) = self.drum_window() else {
            return false;
        };
        if !(GRID_Y..GRID_Y + 11.0 * ROW_H).contains(&p.y) {
            return false;
        }
        let (inst, step) = self.drum_place(p);
        if (NAME_X..NAME_X + NAME_W).contains(&p.x) {
            let own = if has_alternate(row, inst) {
                step_own::with_alternate(0, Some(p.x >= NAME_X + NAME_W / 2.0))
            } else {
                0
            };
            self.audition_drum(row == 2, inst, own);
            return true;
        }
        let inside = |(x, y, w, h): (f32, f32, f32, f32)| {
            (x..x + w).contains(&p.x) && (y..y + h).contains(&p.y)
        };
        let len = self.notes_len().unwrap_or(16) as f32;
        if (0..=SLOTS).any(|w| inside(dice_at(row, w)))
            || !(GRID_X..GRID_X + STEP_DX * len).contains(&p.x)
        {
            return false;
        }
        // as drum_press puts it: a hit taken away is not heard
        let was = self.drum_step(row, pattern, inst, step);
        let value = if row == 2 {
            let other = has_alternate(row, inst)
                && self.drum_alternate(pattern, step, inst) != self.drum_pen(inst);
            u8::from(was == 0 || other)
        } else {
            let mods = Mods {
                ctrl: false,
                alt: false,
            };
            behavior::tr909_step_value(was, false, self.panel.flam_on(), mods)
        };
        if value == 0 {
            return false;
        }
        let mut own = self.panel.step_own(row, pattern, step, inst);
        if has_alternate(row, inst) {
            own = step_own::with_alternate(own, Some(self.drum_pen(inst)));
        }
        self.audition_drum(row == 2, inst, own);
        true
    }

    pub(crate) fn drum_press(&mut self, p: Pos2, m: Modifiers, now: f64) -> Option<Grab> {
        let (row, pattern) = self.drum_window()?;
        let before = self.notes.as_mut()?.pressed.take();
        let grid = (GRID_Y..GRID_Y + 11.0 * ROW_H).contains(&p.y);
        let (inst, step) = self.drum_place(p);
        if grid && (NAME_X..NAME_X + NAME_W).contains(&p.x) {
            if has_alternate(row, inst) {
                let alternate = p.x >= NAME_X + NAME_W / 2.0;
                self.notes_look.alternate[inst] = Some(alternate);
            }
            self.drum_choose(row, inst, !m.shift, None);
            return Some(Grab::Key(inst as u8));
        }
        let inside = |(x, y, w, h): (f32, f32, f32, f32)| {
            (x..x + w).contains(&p.x) && (y..y + h).contains(&p.y)
        };
        if let Some(which) = (0..=SLOTS).find(|&w| inside(dice_at(row, w))) {
            self.roll_dice(row, pattern, which);
            return Some(Grab::Dice(which));
        }
        let len = self.notes_len()? as f32;
        if !(GRID_X..GRID_X + STEP_DX * len).contains(&p.x) {
            return None;
        }
        if grid {
            let was = self.drum_step(row, pattern, inst, step);
            let value = if row == 2 {
                let other = has_alternate(row, inst)
                    && self.drum_alternate(pattern, step, inst) != self.drum_pen(inst);
                u8::from(was == 0 || other)
            } else {
                let mods = Mods {
                    ctrl: m.ctrl,
                    alt: m.alt,
                };
                behavior::tr909_step_value(was, false, self.panel.flam_on(), mods)
            };
            self.put_hit(row, pattern, inst, step, value);
            self.drum_choose(row, inst, value != 0 && !m.shift, Some(step));
            return Some(Grab::Hits(value, (inst, step)));
        }
        if (pan_y(row)..pan_y(row) + PAN_DY).contains(&p.y) {
            let inst = self.drum_chosen(row);
            if inst == 0 {
                return None;
            }
            // a double click: the middle
            let twice = |(at, then)| at == (step, PAN_ROW) && now - then < DOUBLE;
            if before.is_some_and(twice) {
                self.put_drum_pan(row, pattern, step, Some(MIDDLE));
            } else {
                self.notes.as_mut()?.pressed = Some(((step, PAN_ROW), now));
            }
            let pan = self.drum_pan((row, pattern), inst, step).0;
            return Some(Grab::Pan(step, p.y, pan));
        }
        let i = self.drum_param_at(p, row)?;
        let was = self.drum_param(row, pattern, i, step);
        if slot_of(row, i).is_some() {
            let twice = |(at, then)| at == (step, i) && now - then < DOUBLE;
            if before.is_some_and(twice) {
                for s in 0..16 {
                    self.put_drum_param(row, pattern, i, s, was);
                }
                return Some(Grab::Param(i, was));
            }
            self.notes.as_mut()?.pressed = Some(((step, i), now));
        }
        self.put_drum_param(row, pattern, i, step, !was);
        Some(Grab::Param(i, !was))
    }

    /// A right click at a place of the window: the hit's own sound, the step's own effect or its
    /// own pan goes.
    pub(crate) fn drum_right_press(&mut self, p: Pos2) {
        let Some((row, pattern)) = self.drum_window() else {
            return;
        };
        let len = self.notes_len().unwrap_or(16) as f32;
        let (inst, step) = self.drum_place(p);
        let slot = (self.drum_param_at(p, row)).and_then(|i| slot_of(row, i));
        let pan = (pan_y(row)..pan_y(row) + PAN_DY).contains(&p.y);
        if pan && (GRID_X..GRID_X + STEP_DX * len).contains(&p.x) {
            self.undo.drawing();
            self.put_drum_pan(row, pattern, step, None);
        } else if let Some(slot) = slot {
            if (GRID_X..GRID_X + STEP_DX * len).contains(&p.x) {
                self.undo.drawing();
                self.put_drum_lamp(row, pattern, step, slot, None);
            }
        } else if has_alternate(row, inst)
            && (GRID_Y..GRID_Y + 11.0 * ROW_H).contains(&p.y)
            && (GRID_X..GRID_X + STEP_DX * len).contains(&p.x)
            && self.drum_step(row, pattern, inst, step) != 0
        {
            self.undo.drawing();
            self.put_drum_alternate(pattern, step, inst, None);
        }
    }

    /// The parameter whose row is at a place of the window.
    fn drum_param_at(&self, p: Pos2, row: usize) -> Option<usize> {
        (0..params(row) + SLOTS).find(|&i| {
            let y = param_y(row, i);
            (y..y + PAR_DY).contains(&p.y)
        })
    }

    /// The pointer at a place of the window with the grab held; the grab then.
    pub(crate) fn drum_move(&mut self, p: Pos2, grab: Grab, shift: bool) -> Grab {
        let Some((row, pattern)) = self.drum_window() else {
            return grab;
        };
        let place = self.drum_place(p);
        match grab {
            Grab::Hits(value, at) if at != place => {
                let (inst, step) = place;
                self.put_hit(row, pattern, inst, step, value);
                if inst != at.0 {
                    self.drum_choose(row, inst, value != 0 && !shift, Some(step));
                }
                Grab::Hits(value, place)
            }
            Grab::Param(i, on) => {
                let x = GRID_X..GRID_X + STEP_DX * self.notes_len().unwrap_or(16) as f32;
                if self.drum_param_at(p, row) == Some(i) && x.contains(&p.x) {
                    self.put_drum_param(row, pattern, i, place.1, on);
                }
                grab
            }
            // a click alone leaves it as it was
            Grab::Pan(_, y, _) if (y - p.y).abs() < 1.0 => grab,
            Grab::Pan(step, y, was) => {
                let pan = f32::from(was) + (y - p.y) * PAN_PER_PX;
                let pan = pan.round().clamp(0.0, 127.0) as u8;
                self.put_drum_pan(row, pattern, step, Some(pan));
                // a drag is no click of a double click
                if let Some(n) = &mut self.notes {
                    n.pressed = None;
                }
                grab
            }
            g => g,
        }
    }

    pub(crate) fn paint_drums(&self, pen: &Pen) {
        let Some((row, pattern)) = self.drum_window() else {
            return;
        };
        let p = pen.ui.painter();
        let (mid, right) = (Align2::CENTER_CENTER, Align2::RIGHT_CENTER);
        let chosen = self.drum_chosen(row);
        for (inst, text) in SOUNDS[row - 2].iter().enumerate().skip(1) {
            let y = GRID_Y + ROW_H * (inst as f32 - 1.0);
            let (fill, edge) = if inst == chosen && row == 2 {
                (SALMON, SALMON_EDGE)
            } else if inst == chosen {
                (ORANGE, ORANGE_EDGE)
            } else {
                PLATES[row - 2]
            };
            let key = |x: f32, w: f32, text: &str, (fill, edge), ink| {
                pen.key((x, y + 0.6, w, ROW_H - 1.2), fill, edge);
                pen.word(x + w / 2.0, y + ROW_H / 2.0, mid, text, 6.0, ink);
            };
            if has_alternate(row, inst) {
                let names = [
                    (NAME_X, *text),
                    (NAME_X + NAME_W - HALF_W, ALTERNATES[inst - 3]),
                ];
                for (i, (x, text)) in names.into_iter().enumerate() {
                    let (colors, ink) = if self.drum_pen(inst) == (i == 1) {
                        ((fill, edge), BLACK)
                    } else {
                        ((SLATE_DARK, EDGE), INK_DIM)
                    };
                    key(x, HALF_W, text, colors, ink);
                }
            } else {
                key(NAME_X, NAME_W, text, (fill, edge), BLACK);
            }
            for s in 0..16 {
                let fill = match self.drum_step(row, pattern, inst, s) {
                    _ if self.note_marked(s, inst as u8) == Some(true) => WHITE,
                    0 if s / 4 % 2 == 0 => DARK,
                    0 => LIGHT,
                    // the 808's first sounds red, the alternate ones light red
                    _ if row == 2 && self.drum_alternate(pattern, s, inst) => SALMON,
                    _ if row == 2 => RED_808,
                    1 => ORANGE,
                    2 => RED,
                    _ => GREEN,
                };
                let x = GRID_X + STEP_DX * s as f32;
                let r = pen.at((x, y + 0.6, STEP_W, ROW_H - 1.2));
                p.rect_filled(r, pen.round(2.0), fill);
                // which of its two sounds a hit has, its own or the panel's
                if has_alternate(row, inst) && self.drum_step(row, pattern, inst, s) != 0 {
                    let name = if self.drum_alternate(pattern, s, inst) {
                        ALTERNATES[inst - 3]
                    } else {
                        text
                    };
                    let own = self.panel.step_own(row, pattern, s, inst);
                    let ink = match step_own::alternate(own) {
                        Some(_) => BLACK,
                        None => BLACK.gamma_multiply(0.4),
                    };
                    let (x, y) = (x + STEP_W / 2.0, y + ROW_H / 2.0);
                    pen.word(x, y, mid, name, 5.4, ink);
                }
            }
        }
        for (i, &name) in PARAMS[row - 2].iter().enumerate() {
            let y = param_y(row, i);
            pen.word(GRID_X - 6.0, y + PAR_H / 2.0, right, name, 4.8, INK_DIM);
            for s in 0..16 {
                let on = self.drum_param(row, pattern, i, s);
                let fill = match on {
                    false => SLATE_DARK,
                    true if i == 0 => RED,
                    true => GREEN,
                };
                let x = GRID_X + STEP_DX * s as f32 + 2.5;
                pen.key((x, y, PAR_W, PAR_H), fill, EDGE);
                let c = pen.pt(x + PAR_W / 2.0, y + PAR_H / 2.0);
                let ink = if on { WHITE } else { SYMBOL };
                if i == 0 {
                    let r = Rect::from_center_size(c, Vec2::splat(14.0 * pen.k));
                    crate::app::paint_part_tinted(pen.ui, "gen_sym_accent", r, ink);
                } else {
                    // two strokes, one after the other
                    for (dx, h) in [(-1.8, 3.2), (0.8, 5.2)] {
                        let x = x + PAR_W / 2.0 + dx;
                        let r = (x, y + PAR_H / 2.0 + 2.6 - h, 1.2, h);
                        let ink = if on { BLACK } else { ink };
                        p.rect_filled(pen.at(r), pen.round(0.5), ink);
                    }
                }
            }
        }
        self.paint_pans(pen, (row, pattern));
        self.paint_effects(pen, (row, pattern));
    }

    /// The pan knobs of the chosen sound: its own pan bright, the panel's pale.
    fn paint_pans(&self, pen: &Pen, (row, pattern): (usize, u8)) {
        let y = pan_y(row) + PAR_H / 2.0;
        pen.word(GRID_X - 6.0, y, Align2::RIGHT_CENTER, "PAN", 4.8, INK_DIM);
        let inst = self.drum_chosen(row);
        if inst == 0 {
            return;
        }
        let p = pen.ui.painter();
        let r = KNOB_R * pen.k;
        for s in 0..16 {
            let (pan, own) = self.drum_pan((row, pattern), inst, s);
            let c = pen.pt(GRID_X + STEP_DX * s as f32 + STEP_W / 2.0, y);
            let (trail, ink) = match own {
                true => (LAMPS[row - 2], WHITE),
                false => (LAMPS[row - 2].gamma_multiply(0.35), INK_DIM),
            };
            p.circle(c, r, SLATE_DARK, Stroke::new(0.8 * pen.k, EDGE));
            // from 135 degrees left of the top (0) to 135 right (127)
            let a = (f32::from(pan) / 127.0 - 0.5) * 1.5 * std::f32::consts::PI;
            let at = |a: f32, r: f32| c + Vec2::new(a.sin(), -a.cos()) * r;
            // the trail from the middle (the top) to the pan, left or right, around the knob
            if a.abs() > 0.02 {
                let n = (a.abs() / 0.12).ceil() as usize;
                let trail_r = r + TRAIL_DR * pen.k;
                let points = (0..=n)
                    .map(|i| at(a * i as f32 / n as f32, trail_r))
                    .collect();
                p.add(Shape::line(points, Stroke::new(1.2 * pen.k, trail)));
            }
            p.line_segment([c, at(a, r - 1.0 * pen.k)], Stroke::new(1.2 * pen.k, ink));
        }
    }

    /// The effects' rows of the chosen sound, its big name left of them in the machine's color,
    /// and the R buttons of these rows and the pan row.
    fn paint_effects(&self, pen: &Pen, (row, pattern): (usize, u8)) {
        let (mid, right) = (Align2::CENTER_CENTER, Align2::RIGHT_CENTER);
        let inst = self.drum_chosen(row);
        let name = if self.drum_named_alternate(row, inst) {
            ALTERNATES[inst - 3]
        } else {
            SOUNDS[row - 2][inst]
        };
        let color = if row == 2 { RED_808 } else { ORANGE };
        // beside the second effect's row, as `SVG FILES/ARRANGER/1` has it
        pen.word(BIG_X, dice_y(row, 2), mid, name, BIG_SIZE, color);
        for which in 0..=SLOTS {
            let (x, y, w, h) = dice_at(row, which);
            let (fill, ink) = match self.drum_dice_lit(which) {
                true => (WHITE, BLACK),
                false => (SLATE_DARK, INK_DIM),
            };
            pen.key((x, y, w, h), fill, EDGE);
            pen.word(x + w / 2.0, y + h / 2.0, mid, "R", 5.0, ink);
        }
        for slot in 0..SLOTS {
            let y = param_y(row, params(row) + slot);
            let name = self.panel.slot_name(slot);
            pen.word(GRID_X - 6.0, y + PAR_H / 2.0, right, &name, 4.8, INK_DIM);
            for s in 0..16 {
                let x = GRID_X + STEP_DX * s as f32 + 2.5;
                let on = self.drum_lamp((row, pattern), inst, s, slot);
                // a LED (`SVG FILES/ARRANGER`); the whole button's place is pressed
                let (fill, ring) = match on {
                    true => (LAMPS[row - 2], LED_RING[row - 2]),
                    false => (Color32::from_white_alpha(64), LED_RING[2]),
                };
                let c = pen.pt(x + PAR_W / 2.0, y + PAR_H / 2.0);
                let p = pen.ui.painter();
                p.circle_filled(c, LED_R * pen.k, fill);
                let ring = Stroke::new(0.3 * pen.k, Color32::from_black_alpha(ring));
                p.circle_stroke(c, (LED_R - 0.15) * pen.k, ring);
            }
        }
    }
}
