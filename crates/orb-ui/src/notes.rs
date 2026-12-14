//! This fork: PATTERN EDIT, the window of a bass synth's pattern (a right click on an arranger's
//! cell or on a pattern button, cell_menu.rs), drawn after the user's mockups (`SVG FILES/INSERT
//! NOTES`).
//!
//! At the left an upright keyboard, the notes of the synth's scale lit as on the panel; in the
//! middle the sixteen steps, a row per note. A note is the step's note with its DOWN and UP, so
//! there are three octaves. What is written here is the pattern's own steps, the ones the synth's
//! keys and buttons write: each shows at once what the other changed.
//!
//! - A press on an empty place writes a note there (a step has one); a drag draws. A click on a
//!   note takes it away, a drag moves it to another step or note. Without Shift it is heard.
//! - A press on a key of the keyboard plays it.
//! - Under each step DOWN, UP, ACCENT and SLIDE; a drag over them gives them all the first's value.
//! - Under them the four effects slots' lamps of each step, and their R buttons (bass_fx.rs).
//! - The line at the pattern's end is dragged: the pattern's STEPS. Steps after it are dim and take
//!   no clicks.
//! - The keyboard, ZOOM and All notes / Scale only stay as the window was left: the next window (of
//!   that synth, for the keyboard) opens so.
//! - ZOOM, its arrows up and down: an octave (1X), that octave and half of one above and below it,
//!   where there are notes (2X), three octaves (3X); the rows share the whole height. The wheel
//!   moves them by a key.
//! - All notes / Scale only (this fork's words): Scale only, only the notes of the scale have rows
//!   (a green dash is where a note that is not in it would be). It only shows: before a scale and a
//!   key are chosen it is gray and does nothing (the window shows All notes). SCALE and KEY are the
//!   GENERATE menu's (generate.rs).
//! - At the top the machine, and its patterns: A to D the bank, 1 to 8 the pattern, as the
//!   machine's own PATTERN buttons (a press on those does not close the window). In the pattern
//!   mode they are the same choice, wherever it is made. While the song says what plays (SNG and
//!   ARR) the window's choose only what is edited, and it stays when the song goes on to another
//!   pattern; a press of a machine's own button there is the window's pattern too. A right click on
//!   a pattern's opens its menu: CUT, COPY, PASTE and DELETE (cell_menu.rs).
//! - A drag of the right button marks the notes (a drum machine's hits) in its rectangle; they are
//!   moved, and taken away, together (marks.rs). A right click without a drag is as before.
//! - A drag of the top moves the window; only CLOSE closes it (a click beside it does what it does
//!   there, Escape closes its open list), and opening another song or mod. It stays open under the
//!   GENERATE menu.
//!
//! A drum machine's window has its sounds instead of the notes (drum_notes.rs).

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect,
    Sense, Stroke, Ui, Vec2,
};

use crate::app::{App, View};
use crate::cell_menu::{paint_button_outline, paint_spaced};
use crate::drum_notes;
use crate::generate::{self, Field, GREEN};
use crate::layout::{PANEL_H, PANEL_W};
use crate::model::{Panel, Step303};
use crate::palette::{AMBER, INK, INK_DIM, SLATE_DARK};
use crate::scale::{KEYS, SCALES, key_in};

/// The window's width, a synth's window's height; its top's line.
pub const W: f32 = 528.0;
pub const H: f32 = 267.0;
const TOP: f32 = 23.5;
/// The keyboard's left and width; the steps' left and width; the rows' top and height together.
const KEYS_X: f32 = 8.0;
const KEYS_W: f32 = 66.0;
pub(crate) const GRID_X: f32 = 80.0;
pub(crate) const STEP_DX: f32 = 27.0;
pub(crate) const STEP_W: f32 = 26.0;
pub(crate) const GRID_Y: f32 = 34.0;
const GRID_H: f32 = 168.0;
/// The parameters' top, their rows, a button.
pub(crate) const PAR_Y: f32 = 210.0;
pub(crate) const PAR_DY: f32 = 12.0;
pub(crate) const PAR_H: f32 = 10.0;
pub(crate) const PAR_W: f32 = 21.0;
/// A synth's end line's bottom, and how near a press takes hold of it.
const END_Y: f32 = 256.0;
const END_HIT: f32 = 3.0;
/// The buttons: x, y, width, height.
const SCALE_AT: (f32, f32, f32, f32) = (8.0, 5.0, 58.0, 16.0);
const FIELD_AT: [(f32, f32, f32, f32); 2] = [(73.0, 4.0, 85.0, 18.0), (159.0, 4.0, 35.0, 18.0)];
const ZOOM_AT: (f32, f32, f32, f32) = (8.0, 210.0, 28.0, 46.0);
/// ZOOM's arrows (this fork, `SVG FILES/ARRANGER/1`): up, the next place (more octaves), and down.
const ZOOM_UP: (f32, f32, f32, f32) = (14.0, 221.5, 16.0, 10.0);
const ZOOM_DOWN: (f32, f32, f32, f32) = (14.0, 245.5, 16.0, 10.0);
const CLOSE_AT: (f32, f32, f32, f32) = (482.0, 3.0, 42.0, 20.0);
/// The second synth's window's left: right of its PATTERN buttons.
const SECOND_X: f32 = 70.0;
/// The patterns' buttons, the panel's: where the banks' and the patterns' start, how far apart they
/// are, their top, width and height.
const BANK_X: f32 = 290.0;
const PATTERN_X: f32 = 356.0;
const PICK_DX: f32 = 15.0;
const PICK_Y: f32 = 4.5;
const PICK_W: f32 = 14.0;
const PICK_H: f32 = 15.0;
/// The line after KEY, and the middle of the machine's name: between it and bank A's button.
const KEY_END: f32 = 194.0;
const MACHINE_X: f32 = (KEY_END + BANK_X) / 2.0;
/// A trackpad's points for a notch of the wheel, which moves the keyboard a key; one that rests
/// this long (seconds) starts again.
const NOTCH: f32 = 16.0;
const WHEEL_REST: f64 = 0.5;
/// The highest note: three octaves and the C over them.
pub(crate) const TOP_NOTE: u8 = 36;

pub(crate) const DARK: Color32 = Color32::from_rgb(0x30, 0x39, 0x45);
pub(crate) const LIGHT: Color32 = Color32::from_rgb(0x3b, 0x46, 0x56);
pub(crate) const LINE: Color32 = Color32::from_gray(0x56);
pub(crate) const EDGE: Color32 = Color32::from_rgb(0x25, 0x2c, 0x36);
pub(crate) const SYMBOL: Color32 = Color32::from_rgb(0x6c, 0x7a, 0x8e);
pub(crate) const WHITE: Color32 = Color32::from_rgb(0xfb, 0xfb, 0xf8);
pub(crate) const BLACK: Color32 = Color32::from_rgb(0x1b, 0x1c, 0x1e);
const NOTE: Color32 = Color32::from_rgb(0xc9, 0xcb, 0xd1);
pub(crate) const RED: Color32 = generate::RED;
/// The keyboard's keys of the scale, white and black, a little less bright than the panel's
/// (this fork, `SVG FILES/ARRANGER/1`); the ones not in it white and black as ever; a key's edge.
const SCALE_WHITE: Color32 = Color32::from_rgb(0x9c, 0xd8, 0xe2);
const SCALE_BLACK: Color32 = Color32::from_rgb(0x3c, 0x95, 0xa0);
const KEY_EDGE: Color32 = Color32::from_rgb(0x8b, 0x90, 0x98);
/// A chosen scale's and key's name: a light cyan, only just not white.
const CHOSEN: Color32 = Color32::from_rgb(0xc6, 0xf0, 0xf4);

/// The parameters' rows: the name and the art's symbol.
pub const PARAMS: [(&str, &str); 4] = [
    ("DOWN", "gen_sym_down"),
    ("UP", "gen_sym_up"),
    ("ACCENT", "gen_sym_accent"),
    ("SLIDE", "gen_sym_slide"),
];
/// ZOOM's places.
pub const ZOOMS: [&str; 3] = ["1X", "2X", "3X"];

/// How the window was left: the next one opens so.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// The place of ZOOM.
    pub zoom: usize,
    /// Scale only (only once a scale and its key are chosen; without them the window shows all
    /// the notes, and Scale only again once they are).
    pub scale_on: bool,
    /// Each synth's keyboard as its window was left: the lowest note of 1X and where the wheel
    /// moved the rows. A window opens so again.
    keys: [Option<(u8, Option<Moved>)>; 2],
    /// The 808's sounds whose name was chosen of the two: the alternate one's or not.
    pub alternate: [Option<bool>; 12],
}

/// What a press in the window does until its release.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Grab {
    /// A key of the keyboard, or a drum machine's sound.
    Key(u8),
    /// Notes are drawn; the last one's step and note.
    Draw(usize, u8),
    /// A note that is moved: the steps as they were, its step, its note, the place it is at now,
    /// and whether it moved.
    Move {
        was: [Step303; 16],
        step: usize,
        note: u8,
        at: (usize, u8),
        moved: bool,
    },
    /// The buttons of a parameter that get this value.
    Param(usize, bool),
    /// A drum machine's steps that get this value; the last one's sound and step.
    Hits(u8, (usize, usize)),
    /// A drum machine's step's pan knob: its step, where it was pressed (y) and its pan then.
    Pan(usize, f32, u8),
    /// A drum machine's R button, lit while it is held: the pan row's (0) or an effect's.
    Dice(usize),
    End,
    /// The window, where on it.
    Window(Vec2),
    /// The right button, until it moves: where it was pressed.
    Right(Pos2),
    /// The rectangle that marks, its corners.
    Mark(Pos2, Pos2),
    /// The marked notes, where the press took hold of them.
    Marked(Pos2),
}

/// The open window.
#[derive(Clone, Debug, PartialEq)]
pub struct Notes {
    /// The machine's row and its pattern.
    pub row: usize,
    pub pattern: u8,
    /// The window's place (panel pixels).
    pub at: Pos2,
    /// The bank the window's buttons show while the song says what plays, and the one the
    /// machine's showed at the end of the last frame.
    bank: u8,
    pub(crate) bank_seen: u8,
    /// Whether the song said what plays in the last frame.
    song: bool,
    /// The lowest note of 1X (0 to 24).
    pub octave: u8,
    /// Where the wheel moved the rows.
    moved: Option<Moved>,
    pub(crate) grab: Option<Grab>,
    /// The place of the window the grab was last at.
    last: Pos2,
    wheel: f32,
    wheel_at: f64,
    /// The button pressed last (its step and parameter) and when, for a double click.
    pub(crate) pressed: Option<((usize, usize), f64)>,
    /// Opened in this frame: the click that opened it is not one on it or beside it.
    fresh: bool,
    /// The grab is the right button's.
    pub(crate) right: bool,
    /// The notes that are marked.
    pub(crate) marks: Option<crate::marks::NoteMarks>,
}

/// The lowest and the highest row after the wheel, for the ZOOM and the scale it was moved in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Moved {
    zoom: usize,
    mask: Option<u16>,
    range: (u8, u8),
}

/// The place of the window's button of bank `i`, of its pattern button `i`.
fn bank_at(i: usize) -> (f32, f32, f32, f32) {
    (BANK_X + PICK_DX * i as f32, PICK_Y, PICK_W, PICK_H)
}

fn pattern_at(i: usize) -> (f32, f32, f32, f32) {
    (PATTERN_X + PICK_DX * i as f32, PICK_Y, PICK_W, PICK_H)
}

impl App {
    /// Whether the panel's point `p` is in the open PATTERN EDIT window.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn over_notes(&self, p: Pos2) -> bool {
        self.notes.as_ref().is_some_and(|n| {
            let q = p - n.at.to_vec2();
            q.x >= 0.0 && q.y >= 0.0 && q.x < W && q.y < height(n.row)
        })
    }
}

/// The height of row `row`'s window, and its end line's bottom.
pub(crate) fn height(row: usize) -> f32 {
    if row < 2 {
        crate::bass_fx::HEIGHT
    } else {
        drum_notes::height(row)
    }
}

fn end_y(row: usize) -> f32 {
    height(row) - (H - END_Y)
}

/// A step's note with its DOWN and UP, 0 the lowest.
pub fn pitch(s: &Step303) -> u8 {
    12 + s.note.min(12) + 12 * u8::from(s.up) - 12 * u8::from(s.down)
}

/// `s` with the note `p` (0..=36): its DOWN and UP stay when the note is in their octave.
pub(crate) fn with_pitch(s: &Step303, p: u8) -> Step303 {
    let base = 12 + 12 * u8::from(s.up) - 12 * u8::from(s.down);
    let (up, down) = if (base..=base + 12).contains(&p) {
        (s.up, s.down)
    } else {
        (p > 24, p < 12)
    };
    let base = 12 + 12 * u8::from(up) - 12 * u8::from(down);
    Step303 {
        note: p - base,
        up,
        down,
        rest: false,
        ..*s
    }
}

/// Parameter `i` ([`PARAMS`]) of a step.
fn param(s: &mut Step303, i: usize) -> &mut bool {
    match i {
        0 => &mut s.down,
        1 => &mut s.up,
        2 => &mut s.accent,
        _ => &mut s.slide,
    }
}

fn is_black(p: u8) -> bool {
    matches!(p % 12, 1 | 3 | 6 | 8 | 10)
}

pub(crate) fn inside(p: Pos2, (x, y, w, h): (f32, f32, f32, f32)) -> bool {
    Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h)).contains(p)
}

/// What the window is drawn with: its place, and the panel pixel's size.
pub(crate) struct Pen<'a> {
    pub ui: &'a Ui,
    pub view: &'a View,
    pub k: f32,
    pub at: Pos2,
}

impl Pen<'_> {
    pub fn at(&self, (x, y, w, h): (f32, f32, f32, f32)) -> Rect {
        self.view.rect(self.at.x + x, self.at.y + y, w, h)
    }

    pub fn pt(&self, x: f32, y: f32) -> Pos2 {
        self.at((x, y, 0.0, 0.0)).min
    }

    pub fn round(&self, px: f32) -> CornerRadius {
        CornerRadius::same((px * self.k).round() as u8)
    }

    pub fn line(&self, w: f32, c: Color32) -> Stroke {
        Stroke::new((w * self.k).max(1.0), c)
    }

    pub fn word(&self, x: f32, y: f32, a: Align2, t: &str, size: f32, c: Color32) {
        paint_spaced(self.ui, self.pt(x, y), a, t, size, c, self.k);
    }

    pub fn key(&self, r: (f32, f32, f32, f32), fill: Color32, edge: Color32) {
        let stroke = self.line(0.6, edge);
        let inside = egui::StrokeKind::Inside;
        (self.ui.painter()).rect(self.at(r), self.round(2.2), fill, stroke, inside);
    }
}

impl Panel {
    /// Pattern `pattern` of row `row`, selected or not, has `len` (1..=16) steps.
    pub fn set_pattern_len(&mut self, row: usize, pattern: u8, len: u8) {
        let len = len.clamp(1, 16);
        let now = &mut self.rows[row].len[pattern as usize];
        if *now != len {
            *now = len;
            self.events.push(crate::model::Event::PatternByte {
                row,
                pattern,
                at: 1,
                value: len,
            });
        }
    }
}

impl App {
    /// The open window.
    pub fn notes(&self) -> Option<&Notes> {
        self.notes.as_ref()
    }

    /// Opens the window of pattern `pattern` of machine `row`, which bar `bar` plays (a cell's):
    /// the song is at that bar (while it does not play), so the machine's own controls show the
    /// pattern too.
    pub fn open_notes(&mut self, row: usize, bar: Option<usize>, pattern: u8) {
        if row >= 4 || pattern >= 32 {
            return;
        }
        self.panel.focus = row;
        if let Some(bar) = bar {
            self.panel.start_at(bar);
        }
        self.arranger.pick = None;
        self.generate_open = None;
        self.generate_list = None;
        // the open window's keyboard is kept as it is left
        self.keep_notes_keys();
        let kept = self.notes_look.keys.get(row).copied().flatten();
        let octave = if row < 2 {
            kept.map_or_else(|| self.notes_octave_of(row, pattern), |k| k.0)
        } else {
            // a sound is chosen
            self.panel
                .select_instrument(row == 2, self.drum_chosen(row).max(1));
            12
        };
        // the machine's own controls stay in view: under the first synth, over the second's
        // knobs, over the drum machines
        let y = match row {
            0 => 168.0,
            1 => PANEL_H - height(1) - 2.0,
            // (the transport stays in view)
            2 => 52.0,
            _ => 393.0 - height(3),
        };
        // an open window of the same machine stays where it is; every window shows the notes as
        // the last one was left
        let open = self.notes.as_ref().filter(|n| n.row == row);
        // (the second synth's, as tall as it is with the effects rows, right of its PATTERN
        // buttons, which it would cover)
        let x = match row {
            1 => SECOND_X,
            _ => (PANEL_W - W) / 2.0,
        };
        let at = open.map_or(Pos2::new(x, y), |n| n.at);
        self.notes = Some(Notes {
            row,
            pattern,
            at,
            bank: pattern / 8,
            bank_seen: self.panel.rows[row].bank,
            song: self.panel.transport.song_mode,
            octave,
            moved: kept.and_then(|k| k.1),
            grab: None,
            last: Pos2::ZERO,
            wheel: 0.0,
            wheel_at: 0.0,
            pressed: None,
            fresh: true,
            right: false,
            marks: None,
        });
    }

    /// The octave the most notes of synth `row`'s pattern are in, the middle one first.
    fn notes_octave_of(&self, row: usize, pattern: u8) -> u8 {
        let steps = self.panel.synth[row].patterns[pattern as usize];
        let count = |o: u8| {
            let on = |s: &&Step303| !s.rest && (o..=o + 12).contains(&pitch(s));
            steps.iter().filter(on).count()
        };
        let mut octave = 12;
        for o in [0, 24] {
            if count(o) > count(octave) {
                octave = o;
            }
        }
        octave
    }

    /// The window's pattern is `pattern`.
    fn turn_notes(&mut self, pattern: u8) {
        let Some(row) = self.notes.as_ref().map(|n| n.row) else {
            return;
        };
        let octave = if row < 2 {
            self.notes_octave_of(row, pattern)
        } else {
            12
        };
        if let Some(n) = &mut self.notes {
            n.pattern = pattern;
            n.bank = pattern / 8;
            n.octave = octave;
            n.moved = None;
            n.grab = None;
            n.pressed = None;
        }
    }

    /// The window goes to the pattern chosen on the panel: in the pattern mode the machine's,
    /// while the song says what plays only one that was pressed now.
    fn follow_pattern(&mut self) {
        let song = self.panel.transport.song_mode;
        let Some(n) = &mut self.notes else {
            return;
        };
        let row = n.row;
        let bank = self.panel.rows[row].bank;
        if bank != std::mem::replace(&mut n.bank_seen, bank) {
            n.bank = bank;
        }
        let to = if !song {
            Some(self.panel.rows[row].pattern)
        } else {
            // (a panel without an engine keeps its events)
            let events = self.link.as_ref().map(|_| self.panel.events.iter().rev());
            events.and_then(|mut e| {
                e.find_map(|e| match *e {
                    crate::model::Event::Pattern { row: r, pattern } if r == row => Some(pattern),
                    _ => None,
                })
            })
        };
        // a bank shown in the song mode is the machine's again
        if std::mem::replace(&mut n.song, song) && !song {
            n.bank = bank;
        }
        if let Some(p) = to.filter(|p| *p != n.pattern) {
            self.turn_notes(p);
        }
    }

    /// The bank the window's buttons show.
    pub fn notes_bank(&self) -> Option<u8> {
        let n = self.notes.as_ref()?;
        Some(if self.panel.transport.song_mode {
            n.bank
        } else {
            self.panel.rows[n.row].bank
        })
    }

    /// A press on the window's bank `bank`.
    fn press_notes_bank(&mut self, bank: u8, now: f64) {
        let Some(n) = &mut self.notes else {
            return;
        };
        if self.panel.transport.song_mode {
            n.bank = bank;
        } else {
            let letter = char::from(b'A' + bank);
            let id = format!("pattern{}.bank{letter}", n.row + 1);
            self.panel.press(&id, now);
        }
    }

    /// A press on the window's pattern button `i` (0 to 7).
    fn press_notes_pattern(&mut self, i: u8) {
        let (Some(bank), Some(row)) = (self.notes_bank(), self.notes.as_ref().map(|n| n.row))
        else {
            return;
        };
        let pattern = 8 * bank + i;
        if !self.panel.transport.song_mode {
            self.panel.choose_pattern(row, pattern);
        }
        if self.notes.as_ref().is_some_and(|n| n.pattern != pattern) {
            self.turn_notes(pattern);
        }
    }

    pub fn close_notes(&mut self) {
        self.keep_notes_keys();
        if self.notes.take().is_some() {
            self.generate_list = None;
        }
    }

    /// The open synth window's keyboard, kept for the next window of its synth.
    fn keep_notes_keys(&mut self) {
        if let Some(n) = self.notes.as_ref().filter(|n| n.row < 2) {
            self.notes_look.keys[n.row] = Some((n.octave, n.moved));
        }
    }

    /// Whether a panel point is on the open window or its list.
    pub(crate) fn on_notes(&self, p: Pos2) -> bool {
        let Some(n) = &self.notes else {
            return false;
        };
        let on = |r: Option<(f32, f32, f32, f32)>| r.is_some_and(|r| inside(p, r));
        inside(p, (n.at.x, n.at.y, W, height(n.row))) || on(self.notes_list_rect())
    }

    /// Whether a drag in the window edits (one step of Undo, undo.rs).
    pub(crate) fn notes_drag(&self) -> bool {
        (self.notes.as_ref())
            .and_then(|n| n.grab.as_ref())
            .is_some_and(|g| !matches!(g, Grab::Key(_) | Grab::Window(_)))
    }

    /// The scale's notes, while SCALE is on.
    pub(crate) fn notes_mask(&self) -> Option<u16> {
        let n = self.notes.as_ref().filter(|n| n.row < 2)?;
        let mask = self.scale_keys.get(n.row).mask();
        mask.filter(|_| self.notes_look.scale_on)
    }

    /// The lowest and the highest note shown.
    fn notes_range(&self) -> (u8, u8) {
        let (zoom, mask) = (self.notes_look.zoom, self.notes_mask());
        let moved = self.notes.as_ref().and_then(|n| n.moved);
        if let Some(m) = moved.filter(|m| m.zoom == zoom && m.mask == mask) {
            return m.range;
        }
        let octave = self.notes.as_ref().map_or(12, |n| n.octave);
        match zoom {
            0 => (octave, octave + 12),
            1 => (octave.saturating_sub(6), (octave + 18).min(TOP_NOTE)),
            _ => (0, TOP_NOTE),
        }
    }

    /// The notes that have rows, from the top down.
    pub fn notes_rows(&self) -> Vec<u8> {
        let (lo, hi) = self.notes_range();
        let mask = self.notes_mask();
        let on = |p: &u8| mask.is_none_or(|m| key_in(m, *p as usize));
        (lo..=hi).rev().filter(on).collect()
    }

    /// Where a place of the window's is on the panel.
    pub(crate) fn in_notes(
        &self,
        (x, y, w, h): (f32, f32, f32, f32),
    ) -> Option<(f32, f32, f32, f32)> {
        let at = self.notes.as_ref()?.at;
        Some((at.x + x, at.y + y, w, h))
    }

    /// The place of step `step` and note `p` (panel pixels), while it has a row.
    pub fn note_rect(&self, step: usize, p: u8) -> Option<(f32, f32, f32, f32)> {
        let rows = self.notes_rows();
        let i = rows.iter().position(|&q| q == p)?;
        let h = GRID_H / rows.len() as f32;
        let x = GRID_X + STEP_DX * step as f32;
        self.in_notes((x, GRID_Y + h * i as f32, STEP_W, h))
    }

    /// The key of note `p` at the left.
    pub fn note_key_rect(&self, p: u8) -> Option<(f32, f32, f32, f32)> {
        let (_, y, _, h) = self.note_rect(0, p)?;
        Some((self.notes.as_ref()?.at.x + KEYS_X, y, KEYS_W, h))
    }

    /// The button of parameter `i` ([`PARAMS`]) of step `step`.
    pub fn note_param_rect(&self, step: usize, i: usize) -> Option<(f32, f32, f32, f32)> {
        let x = GRID_X + STEP_DX * step as f32 + 2.5;
        self.in_notes((x, PAR_Y + PAR_DY * i as f32, PAR_W, PAR_H))
    }

    /// The end line's place, and the window's buttons.
    pub fn notes_end_rect(&self) -> Option<(f32, f32, f32, f32)> {
        let x = GRID_X + STEP_DX * self.notes_len()? as f32 - 0.5;
        let h = end_y(self.notes.as_ref()?.row) - GRID_Y + 7.0;
        self.in_notes((x - END_HIT, GRID_Y - 7.0, 2.0 * END_HIT, h))
    }

    pub fn notes_close_rect(&self) -> Option<(f32, f32, f32, f32)> {
        self.in_notes(CLOSE_AT)
    }

    /// The window's button of bank `i` (0 to 3).
    pub fn notes_bank_rect(&self, i: usize) -> Option<(f32, f32, f32, f32)> {
        self.in_notes(bank_at(i))
    }

    /// The window's pattern button `i` (0 to 7).
    pub fn notes_pattern_rect(&self, i: usize) -> Option<(f32, f32, f32, f32)> {
        self.in_notes(pattern_at(i))
    }

    pub fn notes_zoom_rect(&self) -> Option<(f32, f32, f32, f32)> {
        self.in_notes(ZOOM_AT)
    }

    pub fn notes_scale_rect(&self) -> Option<(f32, f32, f32, f32)> {
        self.in_notes(SCALE_AT)
    }

    pub fn notes_field_rect(&self, field: Field) -> Option<(f32, f32, f32, f32)> {
        self.in_notes(FIELD_AT[field as usize])
    }

    /// The open list of SCALE or KEY, under its field.
    pub fn notes_list_rect(&self) -> Option<(f32, f32, f32, f32)> {
        self.notes.as_ref()?;
        let l = self
            .generate_list
            .filter(|_| self.generate_open.is_none())?;
        let (x, y, w, h) = self.notes_field_rect(l.field)?;
        Some((x, y + h, w, generate::list_h(&self.scale_keys, &l)?))
    }

    pub(crate) fn notes_len(&self) -> Option<usize> {
        let n = self.notes.as_ref()?;
        let len = self.panel.rows[n.row].len[n.pattern as usize];
        Some(len.clamp(1, 16) as usize)
    }

    pub(crate) fn notes_steps(&self) -> Option<[Step303; 16]> {
        let n = self.notes.as_ref()?;
        Some(self.panel.synth[n.row].patterns[n.pattern as usize])
    }

    pub(crate) fn put_notes(&mut self, steps: [Step303; 16]) {
        if let Some(n) = &self.notes {
            (self.panel).set_pattern_303_at(n.row, n.pattern, steps);
        }
    }

    /// The sound a press at panel point `at` would make in the window (a key's note, a note
    /// written on an empty place, a drum's name or hit), heard now: the web app holds a finger's
    /// press back until it is known to be a tap, a drag or a long press, but not its sound
    /// (web.rs). True when something was heard: the press, when it is given, is then not heard
    /// again ([`App::heard_early`]).
    pub fn notes_hear_at(&mut self, at: Pos2) -> bool {
        let heard = self.notes_hear(at);
        self.heard_early = heard;
        heard
    }

    fn notes_hear(&mut self, at: Pos2) -> bool {
        let Some(n) = &self.notes else {
            return false;
        };
        if n.grab.is_some() || n.marks.is_some() {
            return false;
        }
        let (row, pattern) = (n.row, n.pattern);
        let p = at - n.at.to_vec2();
        let Some(len) = self.notes_len() else {
            return false;
        };
        let end = GRID_X + STEP_DX * len as f32 - 0.5;
        if p.y < TOP || (p.x - end).abs() <= END_HIT {
            return false;
        }
        if row >= 2 {
            return self.drum_hear_at(p);
        }
        if !(GRID_Y..GRID_Y + GRID_H).contains(&p.y) {
            return false;
        }
        let (step, note) = self.note_place(p);
        if (KEYS_X..KEYS_X + KEYS_W).contains(&p.x) {
            self.audition_note(row, pattern, with_pitch(&Step303::default(), note));
            return true;
        }
        let Some(steps) = self.notes_steps() else {
            return false;
        };
        // a press on a note takes hold of it, unheard
        if !(GRID_X..end).contains(&p.x) || (!steps[step].rest && pitch(&steps[step]) == note) {
            return false;
        }
        self.audition_note(row, pattern, with_pitch(&steps[step], note));
        true
    }

    /// Step `step` is the synth's edit step, and is heard.
    fn note_chosen(&mut self, step: usize, heard: bool) {
        let Some(n) = &self.notes else {
            return;
        };
        self.panel.choose_edit_step(n.row, step);
        if heard {
            self.panel.audition = Some((n.row, n.pattern, step, true));
        }
    }

    /// The step and the note at a place of the window; past the grid's edges the ones at them.
    pub(crate) fn note_place(&self, p: Pos2) -> (usize, u8) {
        let rows = self.notes_rows();
        let h = GRID_H / rows.len().max(1) as f32;
        let last = rows.len().saturating_sub(1);
        let i = ((p.y - GRID_Y) / h).clamp(0.0, last as f32) as usize;
        let len = self.notes_len().unwrap_or(16) as f32;
        let step = ((p.x - GRID_X) / STEP_DX).clamp(0.0, len - 1.0) as usize;
        (step, rows.get(i).copied().unwrap_or(12))
    }

    /// A press on All notes / Scale only: the other; nothing before a scale and a key are chosen.
    pub fn press_notes_scale(&mut self) {
        let Some(row) = self.notes.as_ref().map(|n| n.row) else {
            return;
        };
        if self.scale_keys.get(row).mask().is_some() {
            self.notes_look.scale_on = !self.notes_look.scale_on;
        }
    }

    /// A press on one of ZOOM's arrows: the next place up (more octaves) or down, none past the
    /// ends.
    pub fn press_notes_zoom_by(&mut self, up: bool) {
        let z = self.notes_look.zoom;
        let z = if up {
            (z + 1).min(ZOOMS.len() - 1)
        } else {
            z.saturating_sub(1)
        };
        if z != self.notes_look.zoom {
            self.press_notes_zoom_to(z);
        }
    }

    fn press_notes_zoom_to(&mut self, z: usize) {
        self.notes_look.zoom = z;
        if let Some(n) = &mut self.notes {
            n.moved = None;
        }
    }

    /// ZOOM's arrow up or down.
    pub fn notes_zoom_arrow_rect(&self, up: bool) -> Option<(f32, f32, f32, f32)> {
        self.in_notes(if up { ZOOM_UP } else { ZOOM_DOWN })
    }

    /// ZOOM's next place, round (the tests').
    pub fn press_notes_zoom(&mut self) {
        self.press_notes_zoom_to((self.notes_look.zoom + 1) % ZOOMS.len());
    }

    /// The keyboard a key up or down: as many rows, one that comes at one end and one that goes
    /// at the other. With SCALE on a key is one of the scale.
    fn notes_key_on(&mut self, up: bool) {
        let mask = self.notes_mask();
        let on = |q: &u8| mask.is_none_or(|m| key_in(m, *q as usize));
        let keys: Vec<u8> = (0..=TOP_NOTE).filter(on).collect();
        let (lo, hi) = self.notes_range();
        let rows = keys.iter().filter(|&&q| (lo..=hi).contains(&q)).count();
        let first = keys.iter().filter(|&&q| q < lo).count();
        let to = if up { first + 1 } else { first.wrapping_sub(1) };
        if rows == 0 || to > keys.len() - rows {
            return;
        }
        let zoom = self.notes_look.zoom;
        if let Some(n) = &mut self.notes {
            let by = i32::from(keys[to]) - i32::from(keys[first]);
            n.octave = (i32::from(n.octave) + by).clamp(0, 24) as u8;
            let range = (keys[to], keys[to + rows - 1]);
            n.moved = Some(Moved { zoom, mask, range });
        }
    }

    /// The wheel over the window: `d` notches (up more than 0).
    fn notes_wheel(&mut self, d: f32, now: f64) {
        let Some(n) = self.notes.as_mut().filter(|n| n.row < 2) else {
            return;
        };
        if d * n.wheel < 0.0 || now - n.wheel_at > WHEEL_REST {
            n.wheel = 0.0;
        }
        let sum = n.wheel + d;
        let keys = (sum + 0.01 * d.signum()).trunc();
        n.wheel = sum - keys;
        n.wheel_at = now;
        for _ in 0..keys.abs().min(f32::from(TOP_NOTE)) as usize {
            self.notes_key_on(keys > 0.0);
        }
    }

    /// A press at a place of the window.
    fn notes_press(&mut self, p: Pos2, m: Modifiers, now: f64) -> Option<Grab> {
        let row = self.notes.as_ref()?.row;
        self.undo.drawing();
        if inside(p, CLOSE_AT) {
            self.close_notes();
            return None;
        }
        if row < 2 && inside(p, SCALE_AT) {
            self.press_notes_scale();
            return None;
        }
        for field in [Field::Scale, Field::Key] {
            if row < 2 && inside(p, FIELD_AT[field as usize]) {
                self.press_field(row, field);
                return None;
            }
        }
        if let Some(i) = (0..4).find(|&i| inside(p, bank_at(i))) {
            self.press_notes_bank(i as u8, now);
            return None;
        }
        if let Some(i) = (0..8).find(|&i| inside(p, pattern_at(i))) {
            self.press_notes_pattern(i as u8);
            return None;
        }
        if p.y < TOP {
            return Some(Grab::Window(p.to_vec2()));
        }
        if row < 2 && inside(p, ZOOM_AT) {
            if inside(p, ZOOM_UP) {
                self.press_notes_zoom_by(true);
            } else if inside(p, ZOOM_DOWN) {
                self.press_notes_zoom_by(false);
            }
            return None;
        }
        let len = self.notes_len()?;
        let end = GRID_X + STEP_DX * len as f32 - 0.5;
        if (p.x - end).abs() <= END_HIT && (GRID_Y - 7.0..end_y(row)).contains(&p.y) {
            return Some(Grab::End);
        }
        if row >= 2 {
            return self.drum_press(p, m, now);
        }
        if let Some(grab) = self.bass_fx_press(p, now) {
            return grab;
        }
        let grid = (GRID_Y..GRID_Y + GRID_H).contains(&p.y);
        if grid && (KEYS_X..KEYS_X + KEYS_W).contains(&p.x) {
            let note = self.note_place(p).1;
            let s = with_pitch(&Step303::default(), note);
            let pattern = self.notes.as_ref()?.pattern;
            self.audition_note(row, pattern, s);
            return Some(Grab::Key(note));
        }
        if !(GRID_X..end).contains(&p.x) {
            return None;
        }
        let steps = self.notes_steps()?;
        if grid {
            let (step, note) = self.note_place(p);
            if !steps[step].rest && pitch(&steps[step]) == note {
                self.note_chosen(step, false);
                return Some(Grab::Move {
                    was: steps,
                    step,
                    note,
                    at: (step, note),
                    moved: false,
                });
            }
            self.draw_note(step, note, !m.shift);
            return Some(Grab::Draw(step, note));
        }
        let (step, i) = self.note_param_at(p)?;
        let mut s = steps[step];
        let on = !*param(&mut s, i);
        self.put_param(step, i, on);
        self.note_chosen(step, false);
        Some(Grab::Param(i, on))
    }

    /// The step and the parameter whose button is at a place of the window.
    fn note_param_at(&self, p: Pos2) -> Option<(usize, usize)> {
        let i = ((p.y - PAR_Y) / PAR_DY).floor();
        let step = ((p.x - GRID_X) / STEP_DX).floor();
        let len = self.notes_len()? as f32;
        ((0.0..4.0).contains(&i) && (0.0..len).contains(&step))
            .then_some((step as usize, i as usize))
    }

    fn put_param(&mut self, step: usize, i: usize, on: bool) {
        if let Some(mut steps) = self.notes_steps() {
            *param(&mut steps[step], i) = on;
            self.put_notes(steps);
        }
    }

    /// Step `step` becomes the note `note`.
    fn draw_note(&mut self, step: usize, note: u8, heard: bool) {
        if let Some(mut steps) = self.notes_steps() {
            steps[step] = with_pitch(&steps[step], note);
            self.put_notes(steps);
            self.note_chosen(step, heard);
        }
    }

    /// The pointer moved to a place of the window with the grab held: what is drawn goes to every
    /// step on the way, however fast it is (heard only at its end).
    fn notes_move(&mut self, p: Pos2, shift: bool) {
        let Some(n) = &mut self.notes else {
            return;
        };
        let from = std::mem::replace(&mut n.last, p);
        if let Some(Grab::Draw(..) | Grab::Hits(..) | Grab::Param(..)) = n.grab {
            // places less than a row's height apart
            let k = ((p - from).length() / 6.0).floor().min(200.0) as usize;
            for i in 1..=k {
                let q = from + (p - from) * (i as f32 / (k + 1) as f32);
                self.notes_move_to(q, true);
            }
        }
        self.notes_move_to(p, shift);
    }

    fn notes_move_to(&mut self, p: Pos2, shift: bool) {
        let Some(grab) = self.notes.as_ref().and_then(|n| n.grab) else {
            return;
        };
        let place = self.note_place(p);
        let drums = self.notes.as_ref().is_some_and(|n| n.row >= 2);
        let grab = match grab {
            Grab::Hits(..) | Grab::Param(..) | Grab::Pan(..) if drums => {
                self.drum_move(p, grab, shift)
            }
            Grab::Draw(step, note) if (step, note) != place => {
                self.draw_note(place.0, place.1, !shift);
                Grab::Draw(place.0, place.1)
            }
            Grab::Move {
                was,
                step,
                note,
                at,
                ..
            } if at != place => {
                let mut steps = was;
                steps[step] = Step303::default();
                steps[place.0] = with_pitch(&was[step], place.1);
                if place == (step, note) {
                    steps = was;
                }
                self.put_notes(steps);
                self.note_chosen(place.0, !shift);
                Grab::Move {
                    was,
                    step,
                    note,
                    at: place,
                    moved: true,
                }
            }
            Grab::Param(..) if self.bass_fx_move(p, grab) => grab,
            Grab::Param(i, on) => {
                if let Some((step, j)) = self.note_param_at(p)
                    && i == j
                {
                    self.put_param(step, i, on);
                }
                grab
            }
            Grab::End => {
                let len = ((p.x - GRID_X + 0.5) / STEP_DX).round().clamp(1.0, 16.0);
                if let Some(n) = &self.notes {
                    (self.panel).set_pattern_len(n.row, n.pattern, len as u8);
                }
                grab
            }
            Grab::Right(from) if p.distance(from) >= 1.5 => Grab::Mark(from, p),
            Grab::Mark(from, _) => Grab::Mark(from, p),
            Grab::Marked(from) => {
                self.move_note_marks(from, p);
                grab
            }
            Grab::Window(on) => {
                if let Some(n) = &mut self.notes {
                    let to = n.at + p.to_vec2() - on;
                    let x = to.x.clamp(60.0 - W, PANEL_W - 60.0);
                    n.at = Pos2::new(x, to.y.clamp(0.0, PANEL_H - TOP));
                }
                grab
            }
            g => g,
        };
        if let Some(n) = &mut self.notes {
            n.grab = Some(grab);
        }
    }

    /// The grab's end: a click on a note takes it away.
    fn notes_release(&mut self) {
        let grab = self.notes.as_mut().and_then(|n| n.grab.take());
        match grab {
            Some(Grab::Mark(from, to)) => self.mark_notes(from, to),
            Some(Grab::Right(at)) => {
                self.unmark_notes();
                if self.drum_window().is_some() {
                    self.drum_right_press(at);
                }
            }
            _ => {}
        }
        if let Some(Grab::Move {
            step, moved: false, ..
        }) = grab
            && let Some(mut steps) = self.notes_steps()
        {
            steps[step] = Step303::default();
            self.put_notes(steps);
        }
    }

    /// Draws the open window and takes its input. `menu` is where its menu was as the frame began
    /// (cell_menu.rs): a press on it, or on the window beside it, is not the window's.
    pub(crate) fn notes_ui(&mut self, ui: &Ui, view: &View, now: f64, menu: Option<Rect>) {
        if self.notes.is_none() {
            return;
        }
        self.follow_pattern();
        let ctx = ui.ctx().clone();
        let free = !self.browsing() && !self.prompting() && !self.error_open();
        self.follow_note_marks();
        let marked = (self.notes.as_ref()).is_some_and(|n| n.marks.is_some() && n.grab.is_none());
        let key = |k| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if free && marked && self.generate_list.is_none() {
            if key(Key::Escape) {
                self.unmark_notes();
            } else if key(Key::Delete) || key(Key::Backspace) {
                self.take_note_marks();
            }
        }
        if marked {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                crate::arranger::BLINK / 4.0,
            ));
        }
        // Escape closes its open list; the window closes only by CLOSE
        if free && self.notes_list_rect().is_some() && key(Key::Escape) {
            self.generate_list = None;
            return;
        }
        let before = self.scale_keys;
        let list = (self.notes_list_rect()).map(|(x, y, w, h)| view.rect(x, y, w, h));
        let at = self.notes.as_ref().map_or(Pos2::ZERO, |n| n.at);
        let row = self.notes.as_ref().map_or(0, |n| n.row);
        let rect = view.rect(at.x, at.y, W, height(row));
        let shown = egui::Area::new(egui::Id::unique("orb_notes"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .constrain(false)
            .fade_in(false)
            .show(&ctx, |ui| {
                let (_, r) = ui.allocate_exact_size(rect.size(), Sense::click_and_drag());
                self.paint_notes(ui, view);
                r
            });
        let over = shown.inner.contains_pointer();
        let hover = ctx.input(|i| i.pointer.hover_pos());
        if over && let Some(p) = hover {
            let q = view.to_panel(p) - at.to_vec2();
            let end = GRID_X + STEP_DX * self.notes_len().unwrap_or(16) as f32 - 0.5;
            if (q.x - end).abs() <= END_HIT && (GRID_Y - 7.0..end_y(row)).contains(&q.y) {
                ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
        }
        if let Some(lr) = list {
            self.show_list(&ctx, view, lr, hover);
        }
        let fresh = (self.notes.as_mut()).is_some_and(|n| std::mem::take(&mut n.fresh));
        if free && !fresh {
            // a press beside it closes its list (the window closes only by CLOSE)
            if self.notes_left(&ctx, view, rect.expand(1.5 * view.scale), list.or(menu)) {
                self.generate_list = self.generate_list.filter(|_| self.generate_open.is_some());
            }
            self.notes_input(&ctx, view, over, (list, menu.is_some()), now);
        }
        // the scale and the key are the song's (an .rbsx keeps them)
        if self.scale_keys != before {
            self.doc.modified = true;
        }
    }

    /// Whether a point of the screen is on the PATTERN buttons of the window's machine.
    fn on_own_patterns(&self, view: &View, pos: Pos2) -> bool {
        let Some(n) = &self.notes else {
            return false;
        };
        let section = format!("pattern{}", n.row + 1);
        let p = view.to_panel(pos);
        self.ctls.iter().any(|c| {
            c.section == section
                && (c.name().starts_with("pattern") || c.name().starts_with("bank"))
                && inside(p, (c.x, c.y, c.w, c.h))
        })
    }

    /// Whether a press is beside the window (`rect`) and its list.
    fn notes_left(&self, ctx: &egui::Context, view: &View, rect: Rect, list: Option<Rect>) -> bool {
        let held = self.notes.as_ref().is_some_and(|n| n.grab.is_some());
        // its machine's patterns are the window's too
        let own = |pos: Pos2, b: PointerButton| {
            b == PointerButton::Primary && self.on_own_patterns(view, pos)
        };
        let beside = |pos: Pos2| !rect.contains(pos) && !list.is_some_and(|lr| lr.contains(pos));
        !held
            && ctx.input(|i| {
                i.events.iter().any(|e| match *e {
                    egui::Event::PointerButton {
                        pos,
                        button,
                        pressed: true,
                        ..
                    } => beside(pos) && !own(pos, button),
                    _ => false,
                })
            })
    }

    /// A right press at a place of the window: on a pattern's button it opens its menu.
    fn notes_pattern_menu(&mut self, p: Pos2) -> bool {
        let Some(n) = self.notes.as_ref().filter(|n| n.grab.is_none()) else {
            return false;
        };
        let Some(i) = (0..8).find(|&i| inside(p, pattern_at(i))) else {
            return false;
        };
        // under the buttons, which stay in view
        let (row, at) = (n.row, n.at + Vec2::new(p.x, TOP + 1.0));
        let pattern = 8 * self.notes_bank().unwrap_or(0) + i as u8;
        if let Some(button) = self.in_notes(pattern_at(i)) {
            self.generate_list = None;
            self.open_notes_menu(row, pattern, button, at);
        }
        true
    }

    /// The frame's events one by one, as the arranger takes them.
    fn notes_input(
        &mut self,
        ctx: &egui::Context,
        view: &View,
        over: bool,
        (list, menu): (Option<Rect>, bool),
        now: f64,
    ) {
        let (events, primary, secondary, latest, shift) = ctx.input(|i| {
            (
                i.events.clone(),
                i.pointer.primary_down(),
                i.pointer.secondary_down(),
                i.pointer.latest_pos(),
                i.modifiers.shift,
            )
        });
        let right = |app: &App| app.notes.as_ref().is_some_and(|n| n.right);
        // a place of the window's; the window moves with a drag of it
        let place = |app: &App, pos: Pos2| {
            let at = app.notes.as_ref().map_or(Pos2::ZERO, |n| n.at);
            view.to_panel(pos) - at.to_vec2()
        };
        for e in events {
            match e {
                egui::Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers,
                } => {
                    let p = place(self, pos);
                    if right(self) {
                        // the right button's grab goes on
                    } else if !pressed {
                        self.notes_move(p, modifiers.shift);
                        self.notes_release();
                    } else if menu {
                        // only the menu's
                    } else if let Some(lr) = list.filter(|lr| lr.contains(pos)) {
                        self.press_list(lr, pos, view);
                    } else {
                        let fields = FIELD_AT.into_iter().any(|f| inside(p, f));
                        let scale = inside(p, SCALE_AT);
                        // (the GENERATE menu's own list is its own)
                        if !(over && (fields || scale)) && self.generate_open.is_none() {
                            self.generate_list = None;
                        }
                        let h = height(self.notes.as_ref().map_or(0, |n| n.row));
                        if over && inside(p, (0.0, 0.0, W, h)) {
                            let grab = match self.press_note_marks(p) {
                                Some(grab) => grab,
                                None => self.notes_press(p, modifiers, now),
                            };
                            if let Some(n) = &mut self.notes {
                                n.grab = grab;
                                n.last = p;
                            }
                            ctx.request_repaint();
                        }
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: PointerButton::Secondary,
                    pressed: true,
                    ..
                } if over => {
                    let p = place(self, pos);
                    let free = self.notes.as_ref().is_some_and(|n| n.grab.is_none());
                    if free && !menu && self.in_note_grid(p) {
                        // a drag marks, a click is as ever on the release
                        if let Some(n) = &mut self.notes {
                            n.grab = Some(Grab::Right(p));
                            n.right = true;
                            n.last = p;
                        }
                    } else if !self.notes_pattern_menu(p) && !menu {
                        self.drum_right_press(p);
                        self.bass_fx_right(p);
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: PointerButton::Secondary,
                    pressed: false,
                    ..
                } if right(self) => {
                    let p = place(self, pos);
                    self.notes_move(p, false);
                    self.notes_release();
                    if let Some(n) = &mut self.notes {
                        n.right = false;
                    }
                }
                egui::Event::PointerMoved(pos) => {
                    let p = place(self, pos);
                    self.notes_move(p, shift);
                }
                egui::Event::MouseWheel { unit, delta, .. } if over => {
                    let d = match unit {
                        MouseWheelUnit::Point => delta.y / NOTCH,
                        // a fast wheel's lines are one notch all the same
                        _ if delta.y == 0.0 => 0.0,
                        _ => delta.y.signum(),
                    };
                    self.notes_wheel(d, now);
                }
                _ => {}
            }
        }
        let down = if right(self) { secondary } else { primary };
        if down {
            if let Some(pos) = latest {
                let p = place(self, pos);
                self.notes_move(p, shift);
            }
        } else if let Some(n) = &mut self.notes {
            // a release the window did not see
            n.grab = None;
            n.right = false;
        }
        match self.notes.as_ref().and_then(|n| n.grab) {
            Some(Grab::Mark(..)) => ctx.set_cursor_icon(egui::CursorIcon::Crosshair),
            Some(Grab::Marked(_)) => ctx.set_cursor_icon(egui::CursorIcon::Grabbing),
            _ => {}
        }
    }

    fn paint_notes(&self, ui: &Ui, view: &View) {
        let (Some(n), Some(len)) = (self.notes.as_ref(), self.notes_len()) else {
            return;
        };
        let pen = &Pen {
            ui,
            view,
            k: view.scale,
            at: n.at,
        };
        let Pen { ui, .. } = *pen;
        let p = ui.painter();
        let at = |r| pen.at(r);
        let pt = |x: f32, y: f32| pen.pt(x, y);
        let round = |px: f32| pen.round(px);
        let line = |w: f32, c: Color32| pen.line(w, c);
        let word = |x: f32, y: f32, a: Align2, t: &str, size: f32, c: Color32| {
            pen.word(x, y, a, t, size, c);
        };
        let (mid, right) = (Align2::CENTER_CENTER, Align2::RIGHT_CENTER);
        let h = height(n.row);
        p.rect_filled(at((-1.5, -1.5, W + 3.0, h + 3.0)), round(6.0), EDGE);
        p.rect_filled(at((0.0, 0.0, W, h)), round(5.0), Color32::BLACK);
        p.line_segment([pt(4.0, TOP), pt(W - 4.0, TOP)], line(0.6, LINE));

        // the top: the machine, its patterns, CLOSE
        let machine = ["303 1", "303 2", "808", "909"][n.row.min(3)];
        word(MACHINE_X, 13.0, mid, machine, 7.0, INK);
        let bank = self.notes_bank().unwrap_or(0);
        for (i, letter) in ["A", "B", "C", "D"].into_iter().enumerate() {
            let state = if i as u8 == bank { "on" } else { "off" };
            crate::app::paint_part(ui, &format!("bank_btn_{letter}_{state}"), at(bank_at(i)));
        }
        for i in 0..8 {
            let q = 8 * bank + i as u8;
            let state = match q == n.pattern {
                true => "on",
                false if self.panel.filled[n.row][q as usize] => "off",
                false => "empty",
            };
            let part = format!("pat_btn_{}_{state}", i + 1);
            crate::app::paint_part(ui, &part, at(pattern_at(i)));
            let menu = self.cell_menu().filter(|m| m.in_notes);
            if menu.is_some_and(|m| m.pattern.is_some_and(|(p, _)| p == q)) {
                let (x, y, w, h) = pattern_at(i);
                paint_button_outline(ui, view, (n.at.x + x, n.at.y + y, w, h));
            }
        }
        word(W - 10.0, 13.0, right, "Close", 7.0, INK);

        // the steps' numbers, the one that plays white
        let plays = (self.panel.transport.playing && self.panel.rows[n.row].pattern == n.pattern)
            .then(|| self.playing_step(n.row))
            .flatten();
        for s in 0..16 {
            let x = GRID_X + STEP_DX * s as f32;
            if plays == Some(s) {
                p.rect_filled(at((x + 6.0, 25.5, STEP_W - 12.0, 7.0)), round(2.0), WHITE);
            }
            let color = match s {
                _ if plays == Some(s) => BLACK,
                _ if s < len => INK_DIM,
                _ => LIGHT,
            };
            let t = (s + 1).to_string();
            word(x + STEP_W / 2.0, 29.0, mid, &t, 4.6, color);
        }

        if n.row < 2 {
            self.paint_bass(pen);
            self.paint_keys(ui, view, &self.notes_rows(), self.notes_mask().is_some());
        } else {
            let left = Align2::LEFT_CENTER;
            word(10.0, 13.0, left, "Rhythm edit", 7.0, INK_DIM);
            self.paint_drums(pen);
        }

        // the pattern's end
        let end = GRID_X + STEP_DX * len as f32 - 0.5;
        if len < 16 {
            let r = (
                end,
                GRID_Y,
                STEP_DX * (16 - len) as f32,
                end_y(n.row) - GRID_Y,
            );
            p.rect_filled(at(r), 0.0, Color32::from_black_alpha(158));
        }
        p.line_segment(
            [pt(end, GRID_Y - 4.0), pt(end, end_y(n.row))],
            line(1.1, AMBER),
        );
        let t = [
            (end - 3.2, GRID_Y - 6.5),
            (end + 3.2, GRID_Y - 6.5),
            (end, GRID_Y - 1.5),
        ];
        let t = t.map(|(x, y)| pt(x, y)).to_vec();
        p.add(egui::Shape::convex_polygon(t, AMBER, Stroke::NONE));
        if let Some(Grab::Mark(a, b)) = n.grab {
            let r = Rect::from_two_pos(a, b);
            let r = at((r.min.x, r.min.y, r.width(), r.height()));
            crate::arranger::paint_mark(&p.with_clip_rect(at((0.0, 0.0, W, h))), r);
        }
    }

    /// The step row `row` plays.
    fn playing_step(&self, row: usize) -> Option<usize> {
        match row {
            0 | 1 => self.panel.playing_step303[row],
            2 => self.panel.playing_step808,
            _ => self.panel.playing_step909,
        }
    }

    /// A synth's window: SCALE and KEY, the notes, the parameters.
    fn paint_bass(&self, pen: &Pen) {
        let (Some(n), Some(steps)) = (self.notes.as_ref(), self.notes_steps()) else {
            return;
        };
        let Pen { ui, k, .. } = *pen;
        let p = ui.painter();
        let at = |r| pen.at(r);
        let pt = |x: f32, y: f32| pen.pt(x, y);
        let round = |px: f32| pen.round(px);
        let line = |w: f32, c: Color32| pen.line(w, c);
        let word = |x: f32, y: f32, a: Align2, t: &str, size: f32, c: Color32| {
            pen.word(x, y, a, t, size, c);
        };
        let key = |r: (f32, f32, f32, f32), fill: Color32, edge: Color32| pen.key(r, fill, edge);
        let (mid, right) = (Align2::CENTER_CENTER, Align2::RIGHT_CENTER);
        // the top: All notes / Scale only, SCALE and KEY
        let choice = self.scale_keys.get(n.row);
        let mask = choice.mask();
        let on = self.notes_mask().is_some();
        let (x, y, w, h) = SCALE_AT;
        let c = (x + w / 2.0, y + h / 2.0);
        let ink = if mask.is_some() { INK } else { SYMBOL };
        key(SCALE_AT, SLATE_DARK, EDGE);
        let t = if on { "Scale only" } else { "All notes" };
        word(c.0, c.1, mid, t, 6.4, ink);
        for x in [72.0, 158.0, KEY_END] {
            p.line_segment([pt(x, 6.0), pt(x, 20.0)], line(0.8, LINE));
        }
        let fields = [
            (
                choice.scale.map(|s| generate::title_case(SCALES[s].0)),
                "Scale",
            ),
            (choice.key.map(|k| KEYS[k].to_string()), "Key"),
        ];
        for (f, (chosen, name)) in [Field::Scale, Field::Key].into_iter().zip(fields) {
            let usable = generate::usable(&self.scale_keys, n.row, f);
            let (x, y, w, h) = FIELD_AT[f as usize];
            let (t, color) = match chosen {
                Some(t) => (t, CHOSEN),
                None => (name.to_string(), if usable { INK } else { LINE }),
            };
            word(x + w / 2.0, y + h / 2.0, mid, &t, 7.0, color);
        }
        let rows = self.notes_rows();
        let h = GRID_H / rows.len().max(1) as f32;
        let corner = round((h / 4.0).min(1.6));

        // the grid
        for (i, &q) in rows.iter().enumerate() {
            let y = GRID_Y + h * i as f32;
            for s in 0..16 {
                let r = at((GRID_X + STEP_DX * s as f32, y + 0.35, STEP_W, h - 0.7));
                let fill = if s / 4 % 2 == 0 { DARK } else { LIGHT };
                p.rect_filled(r, corner, fill);
                // all the notes: the ones not in the scale dark, without one the black keys'
                let dark = match mask {
                    _ if on => 0,
                    Some(m) if !key_in(m, q as usize) => 120,
                    Some(_) => 0,
                    None if is_black(q) => 51,
                    None => 0,
                };
                if dark > 0 {
                    p.rect_filled(r, corner, Color32::from_black_alpha(dark));
                }
            }
        }
        for (s, st) in steps.iter().enumerate().filter(|(_, st)| !st.rest) {
            let x = GRID_X + STEP_DX * s as f32;
            let q = pitch(st);
            let Some(i) = rows.iter().position(|&r| r == q) else {
                let (lo, hi) = self.notes_range();
                if (lo..=hi).contains(&q) {
                    // not in the scale: where its row would be
                    let i = rows.iter().filter(|&&r| r > q).count();
                    let y = GRID_Y + h * i as f32 - 0.8;
                    p.rect_filled(at((x + 5.0, y, STEP_W - 10.0, 1.6)), round(0.8), GREEN);
                } else {
                    let (y, d) = if q < lo {
                        (GRID_Y + GRID_H - 1.6, 1.0)
                    } else {
                        (GRID_Y + 1.6, -1.0)
                    };
                    let c = x + STEP_W / 2.0;
                    let t = [(c - 3.5, y - 3.5 * d), (c + 3.5, y - 3.5 * d), (c, y)];
                    let t = t.map(|(x, y)| pt(x, y)).to_vec();
                    p.add(egui::Shape::convex_polygon(t, GREEN, Stroke::NONE));
                }
                continue;
            };
            let y = GRID_Y + h * i as f32;
            let lit = self.note_marked(s, q) == Some(true);
            let fill = match st.accent {
                _ if lit => WHITE,
                true => RED,
                false => NOTE,
            };
            p.rect_filled(at((x, y + 0.35, STEP_W, h - 0.7)), corner, fill);
            // named at every zoom
            let ink = if st.accent && !lit { WHITE } else { BLACK };
            let name = KEYS[q as usize % 12];
            let size = (h * 0.8).min(5.4);
            word(x + STEP_W / 2.0, y + h / 2.0, mid, name, size, ink);
        }
        // the slides, to the next step's note
        for s in (0..15).filter(|&s| steps[s].slide && !steps[s].rest && !steps[s + 1].rest) {
            let y_of = |st: &Step303| {
                let i = rows.iter().position(|&r| r == pitch(st))?;
                Some(GRID_Y + h * (i as f32 + 0.5))
            };
            if let (Some(a), Some(b)) = (y_of(&steps[s]), y_of(&steps[s + 1])) {
                let x = GRID_X + STEP_DX * (s + 1) as f32 - 0.5;
                let path = [(x - 1.8, a), (x, a), (x, b), (x + 1.8, b)];
                let path = path.map(|(x, y)| pt(x, y)).to_vec();
                p.line(path, line(1.3, GREEN));
            }
        }

        // the parameters
        for (i, (name, symbol)) in PARAMS.into_iter().enumerate() {
            let y = PAR_Y + PAR_DY * i as f32;
            word(GRID_X - 6.0, y + PAR_H / 2.0, right, name, 4.8, INK_DIM);
            for (s, st) in steps.iter().enumerate() {
                let on = *param(&mut { *st }, i);
                let x = GRID_X + STEP_DX * s as f32 + 2.5;
                key(
                    (x, y, PAR_W, PAR_H),
                    if on { RED } else { SLATE_DARK },
                    EDGE,
                );
                let c = at((x + PAR_W / 2.0, y + PAR_H / 2.0, 0.0, 0.0)).min;
                let r = Rect::from_center_size(c, Vec2::splat(14.0 * k));
                crate::app::paint_part_tinted(ui, symbol, r, if on { WHITE } else { SYMBOL });
            }
        }
        // ZOOM: its name, the arrows and the place between them
        let x = ZOOM_AT.0 + ZOOM_AT.2 / 2.0;
        word(x, PAR_Y + 5.5, mid, "ZOOM", 5.6, INK);
        for (r, up) in [(ZOOM_UP, true), (ZOOM_DOWN, false)] {
            key(r, SLATE_DARK, EDGE);
            let (cx, cy) = (r.0 + r.2 / 2.0, r.1 + r.3 / 2.0);
            let (dy, h) = if up { (-1.6, 3.2) } else { (1.6, -3.2) };
            let t = vec![
                pt(cx, cy + dy),
                pt(cx + 2.4, cy + dy + h),
                pt(cx - 2.4, cy + dy + h),
            ];
            p.add(egui::Shape::convex_polygon(t, WHITE, Stroke::NONE));
        }
        let zoom = ZOOMS[self.notes_look.zoom];
        word(x, PAR_Y + 29.5, mid, zoom, 6.4, WHITE);
        self.paint_bass_fx(pen);
    }

    /// The keyboard: with SCALE on the scale's keys, else all, the scale's lit.
    fn paint_keys(&self, ui: &Ui, view: &View, rows: &[u8], on: bool) {
        let Some(n) = self.notes.as_ref() else {
            return;
        };
        let k = view.scale;
        let mask = self.scale_keys.get(n.row).mask();
        let lit = |q: u8| mask.is_some_and(|m| key_in(m, q as usize));
        let held = match n.grab {
            Some(Grab::Key(q)) => Some(q),
            _ => None,
        };
        let h = GRID_H / rows.len().max(1) as f32;
        let top = |i: usize| GRID_Y + h * i as f32;
        let whole = view.rect(n.at.x + KEYS_X, n.at.y + GRID_Y, KEYS_W, GRID_H);
        // the half keys at the ends are cut off
        let p = ui.painter().with_clip_rect(whole);
        let draw = |y: f32, w: f32, h: f32, fill: Color32, edge: Color32| {
            let r = view.rect(n.at.x + KEYS_X, n.at.y + y, w, h);
            let round = CornerRadius::same((k * (h / 6.0).min(1.2)).round() as u8);
            let stroke = Stroke::new((0.5 * k).max(1.0), edge);
            p.rect(r, round, fill, stroke, egui::StrokeKind::Inside);
        };
        let (black_w, name_w) = (KEYS_W * 0.6, KEYS_W - 4.0);
        if on {
            // the scale's keys alone, each the whole width
            for (i, &q) in rows.iter().enumerate() {
                let fill = match is_black(q) {
                    _ if held == Some(q) => GREEN,
                    true => SCALE_BLACK,
                    false => SCALE_WHITE,
                };
                draw(top(i) + 0.3, KEYS_W, h - 0.6, fill, KEY_EDGE);
            }
        } else {
            // the white ones, to the middles of the black ones beside them, also of the ones
            // just outside
            let (first, last) = (rows.first().copied(), rows.last().copied());
            let (hi, lo) = (first.unwrap_or(0) as i32, last.unwrap_or(0) as i32);
            for q in lo - 1..=hi + 1 {
                let c = q.rem_euclid(12) as u8;
                if is_black(c) {
                    continue;
                }
                let y = GRID_Y + h * (hi - q) as f32;
                let half = |other: i32| {
                    if is_black(other.rem_euclid(12) as u8) {
                        h / 2.0
                    } else {
                        0.0
                    }
                };
                let (up, down) = (half(q + 1), half(q - 1));
                let (fill, edge) = match lit(c) {
                    _ if held.map(i32::from) == Some(q) => (GREEN, KEY_EDGE),
                    true => (SCALE_WHITE, KEY_EDGE),
                    false => (WHITE, KEY_EDGE),
                };
                draw(y - up + 0.2, KEYS_W, h + up + down - 0.4, fill, edge);
            }
            for (i, &q) in rows.iter().enumerate().filter(|(_, q)| is_black(**q)) {
                let fill = match lit(q) {
                    _ if held == Some(q) => GREEN,
                    true => SCALE_BLACK,
                    false => BLACK,
                };
                draw(top(i) + 0.3, black_w, h - 0.6, fill, Color32::BLACK);
            }
        }
        // the names, the sharps' too, at every zoom
        let size = (h * 0.82).min(5.2);
        for (i, &q) in rows.iter().enumerate() {
            let c = q % 12 == 0;
            let mut t = KEYS[q as usize % 12].to_string();
            if c {
                t += &(q / 12 + 1).to_string();
            }
            let ink = match is_black(q) {
                false => BLACK,
                true if on || lit(q) => WHITE,
                true => INK_DIM,
            };
            let x = if is_black(q) && !on {
                black_w - 4.0
            } else {
                name_w
            };
            let y = top(i) + h / 2.0;
            let at = view.rect(n.at.x + KEYS_X + x, n.at.y + y, 0.0, 0.0).min;
            let right = Align2::RIGHT_CENTER;
            paint_spaced(ui, at, right, &t, size, ink, k);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_keeps_its_octave_buttons_when_it_is_in_their_octave() {
        for p in 0..=TOP_NOTE {
            let s = with_pitch(&Step303::default(), p);
            assert!(!s.rest);
            assert_eq!(pitch(&s), p);
            assert!(s.note <= 12);
        }
        let high = Step303 {
            note: 5,
            up: true,
            accent: true,
            rest: false,
            ..Step303::default()
        };
        // the C between the octaves is either's
        let c = with_pitch(&high, 24);
        assert_eq!((c.note, c.up, c.accent), (0, true, true));
        let c = with_pitch(&Step303::default(), 24);
        assert_eq!((c.note, c.up), (12, false));
        // both buttons: the middle octave
        let both = Step303 { down: true, ..high };
        assert_eq!(pitch(&both), 17);
    }
}
