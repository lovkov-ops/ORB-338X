//! This fork: the effects lamps of a bass synth's PATTERN EDIT (notes.rs), as a drum machine's
//! window has them (drum_notes.rs): under DOWN, UP, ACCENT and SLIDE a row for each of the four
//! effects slots, a LED a step. Lit, the synth's sound goes to the slot's effect while the step
//! plays, as much as the mixer's knob sends; not lit, it does not (`orb_engine::step_fx`, which
//! fades the change). Every lamp is lit until one is put out, so a song sounds as ever.
//!
//! - A click switches the step's lamp; a drag gives the steps on the way the first one's value; a
//!   double click gives every step of the row the value the first click left.
//! - A right click lights it again.
//! - R, left of a row: the row's lamps at random, about one in three lit.

use eframe::egui::{Align2, Color32, Pos2, Stroke};

use orb_engine::step_fx;

use crate::app::App;
use crate::drum_notes::{
    BIG_SIZE, BIG_X, DICE, DOUBLE, FX_CHANCE, FX_GAP, LAMPS, LED_R, LED_RING, SLOTS,
};
use crate::notes::{EDGE, GRID_X, Grab, PAR_DY, PAR_H, PAR_W, PAR_Y, Pen, STEP_DX, WHITE};
use crate::palette::{INK_DIM, SLATE_DARK};

/// The first effects row's top, under the four parameters.
const FX_Y: f32 = PAR_Y + 4.0 * PAR_DY + FX_GAP;
/// The window's height with the effects rows.
pub(crate) const HEIGHT: f32 = FX_Y + SLOTS as f32 * PAR_DY + 5.0;
/// A parameter's number (`Grab::Param`) of the first effects row: after the four.
const FIRST: usize = 4;
/// The lamps' red (the 303's LEDs), lit and its ring's darkness, and not lit.
const LIT: Color32 = LAMPS[0];
const RING: [u8; 2] = [LED_RING[0], LED_RING[2]];

/// The top of slot `slot`'s row.
fn row_y(slot: usize) -> f32 {
    FX_Y + PAR_DY * slot as f32
}

/// Slot `slot`'s R button.
fn dice_at(slot: usize) -> (f32, f32, f32, f32) {
    let (x, w, h) = DICE;
    (x, row_y(slot) + PAR_H / 2.0 - h / 2.0, w, h)
}

fn inside(p: Pos2, (x, y, w, h): (f32, f32, f32, f32)) -> bool {
    (x..x + w).contains(&p.x) && (y..y + h).contains(&p.y)
}

impl App {
    /// Whether a step of synth `row`'s pattern goes to slot `slot`'s effect.
    pub fn bass_lamp(&self, row: usize, pattern: u8, step: usize, slot: usize) -> bool {
        !step_fx::is_off(self.panel.step_fx(row, pattern, step), slot)
    }

    fn put_bass_lamp(&mut self, row: usize, pattern: u8, step: usize, slot: usize, on: bool) {
        let v = self.panel.step_fx(row, pattern, step);
        let v = step_fx::with_off(v, slot, !on);
        self.panel.put_step_fx(row, pattern, step, v);
    }

    /// The open synth window's row and pattern.
    fn bass_window(&self) -> Option<(usize, u8)> {
        let n = self.notes.as_ref().filter(|n| n.row < 2)?;
        Some((n.row, n.pattern))
    }

    /// The step and the slot of the lamp at a place of the window, in the pattern.
    fn bass_fx_at(&self, p: Pos2) -> Option<(usize, usize)> {
        let slot = ((p.y - FX_Y) / PAR_DY).floor();
        let step = ((p.x - GRID_X) / STEP_DX).floor();
        let len = self.notes_len()? as f32;
        ((0.0..SLOTS as f32).contains(&slot) && (0.0..len).contains(&step))
            .then_some((step as usize, slot as usize))
    }

    /// A slot's R button's place in the window (tests press it).
    pub fn bass_dice_rect(&self, slot: usize) -> Option<(f32, f32, f32, f32)> {
        self.bass_window()?;
        self.in_notes(dice_at(slot))
    }

    /// A lamp's place in the window (tests press it).
    pub fn bass_lamp_rect(&self, step: usize, slot: usize) -> Option<(f32, f32, f32, f32)> {
        self.bass_window()?;
        let x = GRID_X + STEP_DX * step as f32 + 2.5;
        self.in_notes((x, row_y(slot), PAR_W, PAR_H))
    }

    /// A press at a place of the window: `None` when it is not on the lamps or their R buttons,
    /// else the grab it starts.
    pub(crate) fn bass_fx_press(&mut self, p: Pos2, now: f64) -> Option<Option<Grab>> {
        let (row, pattern) = self.bass_window()?;
        if let Some(slot) = (0..SLOTS).find(|&s| inside(p, dice_at(s))) {
            self.roll_bass_dice(row, pattern, slot);
            return Some(Some(Grab::Dice(slot)));
        }
        if p.y < FX_Y {
            return None;
        }
        let Some((step, slot)) = self.bass_fx_at(p) else {
            return Some(None);
        };
        let before = self.notes.as_mut()?.pressed.take();
        let i = FIRST + slot;
        let was = self.bass_lamp(row, pattern, step, slot);
        // a double click: the whole row as the first click left this one
        let twice = |(at, then)| at == (step, i) && now - then < DOUBLE;
        if before.is_some_and(twice) {
            for s in 0..16 {
                self.put_bass_lamp(row, pattern, s, slot, was);
            }
            return Some(Some(Grab::Param(i, was)));
        }
        self.notes.as_mut()?.pressed = Some(((step, i), now));
        self.put_bass_lamp(row, pattern, step, slot, !was);
        Some(Some(Grab::Param(i, !was)))
    }

    /// The pointer at a place of the window with a lamps' grab held (`Grab::Param` of an
    /// effects row): the lamp there gets its value. False for another grab.
    pub(crate) fn bass_fx_move(&mut self, p: Pos2, grab: Grab) -> bool {
        let (Some((row, pattern)), Grab::Param(i, on)) = (self.bass_window(), grab) else {
            return false;
        };
        let Some(slot) = i.checked_sub(FIRST) else {
            return false;
        };
        if let Some((step, s)) = self.bass_fx_at(p)
            && s == slot
        {
            self.put_bass_lamp(row, pattern, step, slot, on);
        }
        true
    }

    /// A right click at a place of the window: the lamp there is lit again.
    pub(crate) fn bass_fx_right(&mut self, p: Pos2) {
        if let (Some((row, pattern)), Some((step, slot))) = (self.bass_window(), self.bass_fx_at(p))
        {
            self.undo.drawing();
            self.put_bass_lamp(row, pattern, step, slot, true);
        }
    }

    /// R: slot `slot`'s lamps at random, at each step of the pattern, lit as likely as a drum
    /// machine's (the others' lamps, lit until one is put out, do not make it less likely).
    fn roll_bass_dice(&mut self, row: usize, pattern: u8, slot: usize) {
        let len = self.notes_len().unwrap_or(16).min(16);
        for s in 0..len {
            let on = self.rng.chance(FX_CHANCE);
            self.put_bass_lamp(row, pattern, s, slot, on);
        }
    }

    /// The effects rows: each slot's name, its R button and its lamps, "FX" left of them.
    pub(crate) fn paint_bass_fx(&self, pen: &Pen) {
        let Some((row, pattern)) = self.bass_window() else {
            return;
        };
        let (mid, right) = (Align2::CENTER_CENTER, Align2::RIGHT_CENTER);
        let big_y = (row_y(1) + row_y(2) + PAR_H) / 2.0;
        pen.word(BIG_X, big_y, mid, "FX", BIG_SIZE, LIT);
        let grab = self.notes.as_ref().and_then(|n| n.grab);
        for slot in 0..SLOTS {
            let y = row_y(slot);
            let name = self.panel.slot_name(slot);
            pen.word(GRID_X - 6.0, y + PAR_H / 2.0, right, &name, 4.8, INK_DIM);
            let (x, dy, w, h) = dice_at(slot);
            let (fill, ink) = match grab == Some(Grab::Dice(slot)) {
                true => (WHITE, crate::notes::BLACK),
                false => (SLATE_DARK, INK_DIM),
            };
            pen.key((x, dy, w, h), fill, EDGE);
            pen.word(x + w / 2.0, dy + h / 2.0, mid, "R", 5.0, ink);
            for s in 0..16 {
                let x = GRID_X + STEP_DX * s as f32 + 2.5;
                let on = self.bass_lamp(row, pattern, s, slot);
                let (fill, ring) = match on {
                    true => (LIT, RING[0]),
                    false => (Color32::from_white_alpha(64), RING[1]),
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
