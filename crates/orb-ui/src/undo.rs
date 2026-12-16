//! This fork: the Edit menu's Undo and Redo (Cmd+Z, Shift+Cmd+Z; Ctrl elsewhere) of every edit
//! of the song: the controls, the patterns, the arranger's bars and points, the effects' slots,
//! SOLO and MUTE, the tempo, the loop, the LFOs' buttons and the GENERATE menu's choices. Not play,
//! stop, the position and record, the mode, the pattern selection, the views, the song mode's
//! recorded changes, or opening a song, a mod or a kit (opening a song or a mod forgets the
//! history).
//!
//! A frame with input keeps the state from before it ([`State`]); at the frame's end a state
//! that differs is one step of the history, but a knob's, a fader's or a display's drag (or a
//! held arrow of the tempo or the loop) is one step however long it takes. Undo and Redo send the
//! engine only what differs, as the controls' own changes would, so a song that plays goes on.

use eframe::egui::{self, Ui};
use orb_engine::step_fx::StepFx;
use orb_engine::step_own::StepOwn;

use crate::app::App;
use crate::automation::{Key, Points, erase};
use crate::lfo::Mode;
use crate::link::Cleared;
use crate::model::{Edits, Event};
use crate::scale::ScaleKeys;

/// How many steps the history keeps.
pub const LIMIT: usize = 100;
/// How long after its last change a knob's or a fader's next change is still the same step
/// (seconds), when it is not held.
pub const SAME_STEP: f64 = 1.0;

/// What an undo brings back.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    panel: Edits,
    /// The link's pattern arrays (every pattern of the four rows); empty without a player.
    patterns: [Vec<u8>; 4],
    /// What the drum machines' steps have of their own (`orb_engine::step_own`).
    step_own: [StepOwn; 2],
    /// The effects lamps of the 303s' steps (`orb_engine::step_fx`).
    step_fx: [StepFx; 2],
    /// The rows' bars (arranger.rs); empty without a player.
    cells: [Vec<u8>; 4],
    /// The automation's points (automation.rs).
    points: Points,
    /// The automation taken away as a whole ([`crate::link::Link::clear_lane`]).
    cleared: Cleared,
    menus: Menus,
}

/// The part of a [`State`] the app keeps, which sends the engine nothing: the LFOs' buttons
/// and the GENERATE menu's choices (its scale and key, its rows' buttons).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Menus {
    lfo_mode: [[Mode; 5]; 2],
    scale_keys: ScaleKeys,
    op_sel: [[[bool; 5]; 2]; 3],
    op_done: [[bool; 2]; 3],
    generated: [bool; 2],
}

/// The undo and redo steps.
#[derive(Debug, Default)]
pub struct History {
    undo: Vec<State>,
    redo: Vec<State>,
    /// The state at the start of a frame with input, compared at its end.
    before: Option<State>,
    /// Whether the panel made an edit this frame ([`App::note_edits`]): a state that changed
    /// without one is the engine's (a song's recorded changes), no step.
    pub(crate) edited: bool,
    /// The knob or fader of the last step and when it last moved.
    group: Option<(String, f64)>,
    /// The rows' bars as last seen: one that differs without an edit of the arranger is the
    /// engine's (a recording's).
    seen: [Vec<u8>; 4],
}

/// The history's step of the points a press on the automation's lines moves.
const DRAWN: &str = "arranger.points";
/// The step a press in the notes' window edits.
const NOTES: &str = "notes";
/// The step a drag of the arranger's marked cells edits.
const CELLS: &str = "arranger.cells";
/// The steps a drag on GLTCH's steps or a turn of its SIZE, GATE, CHANCE or RANGE knob edits
/// (the last three edit the chosen step too).
const GLITCH: [&str; 10] = [
    "glitch.steps",
    "glitch.size",
    "glitch.gate",
    "glitch.chance",
    "glitch.range",
    "glitch_b.steps",
    "glitch_b.size",
    "glitch_b.gate",
    "glitch_b.chance",
    "glitch_b.range",
];

impl History {
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// How many steps there are to undo.
    pub fn len(&self) -> usize {
        self.undo.len()
    }

    pub fn is_empty(&self) -> bool {
        self.undo.is_empty()
    }

    /// Forgets every step (a song or a mod opened); the frame's state too.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Row `row`'s bars after an edit of the arranger.
    pub(crate) fn seen_cells(&mut self, row: usize, cells: &[u8]) {
        self.seen[row] = cells.to_vec();
    }

    /// Bars the engine changed (a recording's pattern changes, a new song's bars emptied) are
    /// no step, so every state has them: an undo of something else does not bring the old
    /// ones back.
    fn follow_cells(&mut self, row: usize, now: &[u8]) {
        if self.seen[row] == now {
            return;
        }
        let was = std::mem::replace(&mut self.seen[row], now.to_vec());
        if was.len() != now.len() {
            return;
        }
        let states = self.undo.iter_mut().chain(&mut self.redo);
        for s in states.chain(&mut self.before) {
            for (i, c) in s.cells[row].iter_mut().enumerate() {
                if was[i] != now[i] {
                    *c = now[i];
                }
            }
        }
    }

    /// A recording over parameter `key`'s points in `lo..hi` is no step either: every state
    /// loses the ones there.
    fn follow_recorded(&mut self, key: Key, lo: i32, hi: i32) {
        let states = self.undo.iter_mut().chain(&mut self.redo);
        for s in states.chain(&mut self.before) {
            if let Some(p) = s.points.get_mut(&key) {
                erase(p, lo, hi);
                if p.is_empty() {
                    s.points.remove(&key);
                }
            }
        }
    }

    /// A press on the automation's lines, or on a display: what it changes is a step of its own.
    pub(crate) fn drawing(&mut self) {
        self.group = None;
    }

    fn push(&mut self, s: State) {
        self.undo.push(s);
        if self.undo.len() > LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
}

/// Whether a frame's input may edit: a click, a key, a held button.
fn has_input(i: &egui::InputState) -> bool {
    i.pointer.any_down()
        || i.events.iter().any(|e| {
            matches!(
                e,
                egui::Event::PointerButton { .. }
                    | egui::Event::Key { .. }
                    | egui::Event::MouseWheel { .. }
                    | egui::Event::Text(_)
                    | egui::Event::Paste(_)
                    | egui::Event::Copy
                    | egui::Event::Cut
            )
        })
}

impl App {
    /// The state now; the panel's pending edits go to the pattern arrays first.
    fn undo_state(&mut self) -> State {
        self.note_edits();
        if let Some(link) = &mut self.link {
            link.forward(&mut self.panel);
        }
        State {
            panel: self.panel.edits(),
            patterns: self
                .link
                .as_ref()
                .map(|l| l.patterns().clone())
                .unwrap_or_default(),
            step_own: self.panel.step_own.clone(),
            step_fx: self.panel.step_fx.clone(),
            cells: self
                .link
                .as_ref()
                .map(|l| std::array::from_fn(|r| l.cells(r).to_vec()))
                .unwrap_or_default(),
            points: self.link.as_ref().map(|l| l.points()).unwrap_or_default(),
            cleared: (self.link.as_ref())
                .map(|l| l.cleared().clone())
                .unwrap_or_default(),
            menus: Menus {
                lfo_mode: self.lfo_mode,
                scale_keys: self.scale_keys,
                op_sel: self.op_sel,
                op_done: self.op_done,
                generated: self.generated,
            },
        }
    }

    /// Takes the bars the engine changed ([`History::follow_cells`]).
    pub(crate) fn undo_follow_cells(&mut self) {
        if let Some(link) = &mut self.link {
            for (key, lo, hi) in link.take_recorded() {
                self.undo.follow_recorded(key, lo, hi);
            }
            for r in 0..4 {
                self.undo.follow_cells(r, link.cells(r));
            }
        }
    }

    /// The start of a frame: the state before its input, if it has any.
    pub(crate) fn undo_frame_start(&mut self, ui: &Ui) {
        self.undo.edited = false;
        self.undo.before = None;
        // a press some time after the last change is a new step, also on the same control
        let (pressed, now) = ui.input(|i| (i.pointer.any_pressed(), i.time));
        if pressed && (self.undo.group.as_ref()).is_some_and(|(_, t)| now - t >= SAME_STEP) {
            self.undo.group = None;
        }
        self.undo_follow_cells();
        if ui.input(has_input) || self.any_key_held() {
            self.undo.before = Some(self.undo_state());
        }
    }

    /// The end of a frame: the state before it is a step of the history when the frame
    /// changed it (a knob's or a fader's drag: the step its first change made).
    pub(crate) fn undo_frame_end(&mut self, now: f64) {
        let Some(before) = self.undo.before.take() else {
            return;
        };
        let after = self.undo_state();
        let menus = after.menus != before.menus;
        if after == before || !(self.undo.edited || menus) {
            return;
        }
        let one = after
            .panel
            .one_control_from(&before.panel)
            .filter(|_| after.patterns == before.patterns && after.step_own == before.step_own)
            .filter(|_| after.step_fx == before.step_fx)
            .filter(|_| after.cells == before.cells && !menus)
            .filter(|_| after.points == before.points);
        // the points a press moves are one step (the panel's knobs may move with them)
        let one = if after.cleared != before.cleared {
            None
        } else if after.points != before.points {
            Some(DRAWN.to_string())
        } else if self.notes_drag() {
            // a drag in the notes' window (notes.rs)
            Some(NOTES.to_string())
        } else if self.cells_drag() {
            // a drag of the arranger's marked cells
            Some(CELLS.to_string())
        } else if let Some(id) = self.panel.held.as_ref()
            && self.panel.display(id).is_some()
        {
            // a drag on a display
            Some(id.clone())
        } else if let Some(id) = self.panel.held.as_ref()
            && GLITCH.contains(&id.as_str())
        {
            Some(id.clone())
        } else {
            one
        };
        let same = match (&one, &self.undo.group) {
            (Some(id), Some((g, t))) => {
                id == g
                    && (id == DRAWN
                        || id == NOTES
                        || id == CELLS
                        || self.panel.held.as_deref() == Some(id)
                        || now - t < SAME_STEP)
            }
            _ => false,
        };
        if !same {
            self.undo.push(before);
        }
        self.undo.group = one.map(|id| (id, now));
    }

    /// Edit > Undo: the state before the last step.
    pub fn undo(&mut self) {
        self.undo_redo(false);
    }

    /// Edit > Redo: the state the last undo left.
    pub fn redo(&mut self) {
        self.undo_redo(true);
    }

    fn undo_redo(&mut self, redo: bool) {
        let from = if redo {
            &mut self.undo.redo
        } else {
            &mut self.undo.undo
        };
        let Some(to) = from.pop() else {
            return;
        };
        let now = self.undo_state();
        if redo {
            self.undo.undo.push(now);
        } else {
            self.undo.redo.push(now);
        }
        self.restore_state(&to);
        self.undo.group = None;
        self.doc.modified = true;
        // the frame's own input is not a step: its end compares with the state brought back
        if self.undo.before.is_some() {
            self.undo.before = Some(self.undo_state());
        }
    }

    /// Brings `s` back, sending the engine what differs.
    fn restore_state(&mut self, s: &State) {
        self.lfo_mode = s.menus.lfo_mode;
        self.scale_keys = s.menus.scale_keys;
        self.op_sel = s.menus.op_sel;
        self.op_done = s.menus.op_done;
        self.generated = s.menus.generated;
        // an open list's items may no longer be the ones offered
        self.generate_list = None;
        self.panel.restore(&s.panel);
        // an LFO that runs moves around the knob's value brought back
        for c in crate::layout::controls() {
            if c.kind == "knob" && c.section.starts_with("tb303_") {
                self.lfo_knob_moved(&c.id);
            }
        }
        for (k, then) in s.step_own.iter().enumerate() {
            for (i, &v) in then.iter().enumerate() {
                (self.panel).put_step_own(k + 2, (i / 192) as u8, i / 12 % 16, i % 12, v);
            }
        }
        for (k, then) in s.step_fx.iter().enumerate() {
            for (i, &v) in then.iter().enumerate() {
                (self.panel).put_step_fx(k, (i / 16) as u8, i % 16, v);
            }
        }
        let Some(link) = &mut self.link else {
            return;
        };
        for (row, then) in s.patterns.iter().enumerate() {
            let now = &link.patterns()[row];
            if now.len() != then.len() || then.is_empty() {
                continue;
            }
            let plen = then.len() / 32;
            for (i, (&a, &b)) in now.iter().zip(then).enumerate() {
                if a != b {
                    self.panel.events.push(Event::PatternByte {
                        row,
                        pattern: (i / plen) as u8,
                        at: i % plen,
                        value: b,
                    });
                }
            }
        }
        link.forward(&mut self.panel);
        for (row, then) in s.cells.iter().enumerate() {
            let now = link.cells(row);
            let differs = |(a, b): (&u8, &u8)| a != b;
            let lo = now.iter().zip(then).position(differs);
            let hi = now.iter().zip(then).rposition(differs);
            if let (Some(lo), Some(hi)) = (lo, hi) {
                link.arrange(row, lo, &then[lo..=hi]);
                self.undo.seen_cells(row, link.cells(row));
            }
        }
        if *link.cleared() != s.cleared {
            link.set_cleared(&s.cleared);
        }
        let now = link.points();
        for key in now.keys().chain(s.points.keys()) {
            let then = s.points.get(key).map_or(&[][..], |p| p);
            if now.get(key).map_or(&[][..], |p| p) != then {
                link.set_points(*key, then, 0);
            }
        }
        // the rows' on switches and patterns follow the song's bars, not the state's moment
        if self.panel.transport.song_mode && link.arranged() {
            for row in 0..4 {
                link.arrange(row, 0, &[]);
            }
        }
        link.refresh_views(&mut self.panel);
    }
}
