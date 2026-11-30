//! This fork: INSERT NOTES of the drum machines, the window of an 808's or a 909's pattern
//! (notes.rs has the window itself), drawn after the user's mockups (`SVG FILES/INSERT NOTES`).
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

use eframe::egui::{Align2, Color32, Modifiers, Pos2, Rect, Vec2};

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
/// The rows under the steps; FLAM only the 909 has.
pub const PARAMS: [&str; 2] = ["ACCENT", "FLAM"];

/// A sound's row; its name's left and width; the parameters' top.
const ROW_H: f32 = 13.5;
const NAME_X: f32 = 22.0;
const NAME_W: f32 = 52.0;
const PAR_Y: f32 = GRID_Y + 11.0 * ROW_H + 8.0;

const ORANGE: Color32 = Color32::from_rgb(0xf0, 0x8a, 0x24);
const ORANGE_EDGE: Color32 = Color32::from_rgb(0xc9, 0x63, 0x2a);
/// The 808's steps, four by four, as its buttons; the names' plates and their edges.
const QUARTERS: [Color32; 4] = [RED, ORANGE, Color32::from_rgb(0xf2, 0xc5, 0x31), WHITE];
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
    row - 1
}

pub(crate) fn height(row: usize) -> f32 {
    PAR_Y + PAR_DY * params(row) as f32 + 9.0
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
        if row == 3 && value != 0 && (inst == 8 || inst == 9) {
            self.put_drum_step(row, pattern, 17 - inst, step, 0);
        }
    }

    /// The open window's row and pattern.
    fn drum_window(&self) -> Option<(usize, u8)> {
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

    /// The button of parameter `i` ([`PARAMS`]) of step `step`.
    pub fn drum_param_rect(&self, step: usize, i: usize) -> Option<(f32, f32, f32, f32)> {
        let x = GRID_X + STEP_DX * step as f32 + 2.5;
        self.in_notes((x, PAR_Y + PAR_DY * i as f32, PAR_W, PAR_H))
    }

    /// The sound and the step at a place of the window; past the edges the ones at them.
    fn drum_place(&self, p: Pos2) -> (usize, usize) {
        let inst = 1 + ((p.y - GRID_Y) / ROW_H).clamp(0.0, 10.0) as usize;
        let len = self.notes_len().unwrap_or(16) as f32;
        let step = ((p.x - GRID_X) / STEP_DX).clamp(0.0, len - 1.0) as usize;
        (inst, step)
    }

    /// Sound `inst` is the machine's chosen one, and is heard.
    fn drum_choose(&mut self, row: usize, inst: usize, heard: bool) {
        self.panel.select_instrument(row == 2, inst);
        if heard {
            self.audition_drum(row == 2, inst);
        }
    }

    /// Whether parameter `i` of a step is on.
    fn drum_param(&self, row: usize, pattern: u8, i: usize, step: usize) -> bool {
        if i == 0 {
            self.drum_step(row, pattern, 0, step) != 0
        } else {
            self.drum_step(row, pattern, self.drum_chosen(row), step) > 2
        }
    }

    fn put_drum_param(&mut self, row: usize, pattern: u8, i: usize, step: usize, on: bool) {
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
    pub(crate) fn drum_press(&mut self, p: Pos2, m: Modifiers) -> Option<Grab> {
        let (row, pattern) = self.drum_window()?;
        let grid = (GRID_Y..GRID_Y + 11.0 * ROW_H).contains(&p.y);
        let (inst, step) = self.drum_place(p);
        if grid && (NAME_X..NAME_X + NAME_W).contains(&p.x) {
            self.drum_choose(row, inst, !m.shift);
            return Some(Grab::Key(inst as u8));
        }
        let len = self.notes_len()? as f32;
        if !(GRID_X..GRID_X + STEP_DX * len).contains(&p.x) {
            return None;
        }
        if grid {
            let was = self.drum_step(row, pattern, inst, step);
            let value = if row == 2 {
                u8::from(was == 0)
            } else {
                let mods = Mods {
                    ctrl: m.ctrl,
                    alt: m.alt,
                };
                behavior::tr909_step_value(was, false, self.panel.flam_on(), mods)
            };
            self.put_drum_step(row, pattern, inst, step, value);
            self.drum_choose(row, inst, value != 0 && !m.shift);
            return Some(Grab::Hits(value, (inst, step)));
        }
        let i = self.drum_param_at(p, row)?;
        let on = !self.drum_param(row, pattern, i, step);
        self.put_drum_param(row, pattern, i, step, on);
        Some(Grab::Param(i, on))
    }

    /// The parameter whose row is at a place of the window.
    fn drum_param_at(&self, p: Pos2, row: usize) -> Option<usize> {
        let i = ((p.y - PAR_Y) / PAR_DY).floor();
        (0.0..params(row) as f32).contains(&i).then_some(i as usize)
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
                self.put_drum_step(row, pattern, inst, step, value);
                if inst != at.0 {
                    self.drum_choose(row, inst, value != 0 && !shift);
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
            let (fill, edge) = if inst == chosen {
                (ORANGE, ORANGE_EDGE)
            } else {
                PLATES[row - 2]
            };
            let name = (NAME_X, y + 0.6, NAME_W, ROW_H - 1.2);
            pen.key(name, fill, edge);
            pen.word(
                NAME_X + NAME_W / 2.0,
                y + ROW_H / 2.0,
                mid,
                text,
                6.0,
                BLACK,
            );
            for s in 0..16 {
                let fill = match self.drum_step(row, pattern, inst, s) {
                    0 if s / 4 % 2 == 0 => DARK,
                    0 => LIGHT,
                    _ if row == 2 => QUARTERS[s / 4],
                    1 => ORANGE,
                    2 => RED,
                    _ => GREEN,
                };
                let x = GRID_X + STEP_DX * s as f32;
                let r = pen.at((x, y + 0.6, STEP_W, ROW_H - 1.2));
                p.rect_filled(r, pen.round(2.0), fill);
            }
        }
        for (i, name) in PARAMS.into_iter().enumerate().take(params(row)) {
            let y = PAR_Y + PAR_DY * i as f32;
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
    }
}
