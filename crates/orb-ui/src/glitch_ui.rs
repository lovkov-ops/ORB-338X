//! This fork: GLTCH's face (`orb_engine::glitch`, the user's drawing), the first one's and the
//! second one's (two slots hold one each): its steps, a bar of them at a time in two rows of
//! eight, the pages' keys and the SIZE knob.
//!
//! A click on an empty place makes a step as long as its size (SIZE's), a click on a step
//! chooses it: it blinks yellow and SIZE sets its size. A drag makes it longer or shorter, over
//! the row's end too; a double click takes it away. SIZE's label shows the size of the step
//! under the pointer, or of the chosen one. The R-S switch is the chosen step's kind (or the
//! next new one's): a Stutter's step is striped, and the small knob between SIZE and CHANCE is
//! GATE (a Stutter's) or the RANGE switch (a Repeater's, of nine places: the sizes a random
//! step chooses from; dim but at RND) as the switch is. RANGE's label shows its range while the
//! pointer is on it.

use std::time::Duration;

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Response, Sense, Shape, Stroke, Ui};
use orb_engine::glitch::{
    BARS, COUNT, Cell, FIRST_CHANCE, FIRST_GATE, FIRST_RANGE, FIRST_SIZE, Glitch, PAGE, RANDOM,
    STEPS, STUTTER_SIZES, stutter_size,
};

use crate::app::{App, View, paint_part, paint_part_rotated, primary_press};
use crate::behavior;
use crate::layout::Ctl;
use crate::model::Panel;

/// The sections of the first GLTCH and of the second one.
pub const SECTIONS: [&str; COUNT] = ["glitch", "glitch_b"];

/// Which GLTCH section `sec` is.
pub fn instance(sec: &str) -> Option<usize> {
    SECTIONS.iter().position(|&s| s == sec)
}

/// GLTCH `i`'s control `name`, and channel `c`'s knob of it.
pub fn id(i: usize, name: &str) -> String {
    format!("{}.{name}", SECTIONS[i])
}

pub fn send_id(i: usize, c: usize) -> String {
    format!("mixer{}.{}", c + 1, SECTIONS[i])
}

/// The steps' colors by size (the drawing's); the random one red.
const COLORS: [Color32; 13] = {
    const MAGENTA: Color32 = Color32::from_rgb(229, 77, 229);
    const BLUE: Color32 = Color32::from_rgb(76, 127, 230);
    const CYAN: Color32 = Color32::from_rgb(77, 217, 229);
    const GREEN: Color32 = Color32::from_rgb(76, 230, 102);
    const LIME: Color32 = Color32::from_rgb(192, 224, 31);
    const AMBER: Color32 = Color32::from_rgb(255, 170, 0);
    const ORANGE: Color32 = Color32::from_rgb(255, 106, 0);
    const RED: Color32 = Color32::from_rgb(255, 59, 47);
    [
        MAGENTA, BLUE, CYAN, CYAN, GREEN, GREEN, LIME, LIME, AMBER, AMBER, ORANGE, ORANGE, RED,
    ]
};
/// The screen, a place without a step, the chosen step.
const SCREEN: Color32 = Color32::from_rgb(26, 14, 14);
const EMPTY: Color32 = Color32::from_rgb(58, 35, 23);
const CHOSEN: Color32 = Color32::from_rgb(255, 240, 70);
/// The locator on a step: black, half opaque.
const LOCATOR: Color32 = Color32::from_black_alpha(128);
/// The locator on an empty place: #fdb42f, a quarter opaque (premultiplied).
const LOCATOR_EMPTY: Color32 = Color32::from_rgba_premultiplied(63, 45, 12, 64);

/// The places on the screen: the first one's corner, their size and distance, a row.
const CELL_X: f32 = 1.5;
const CELL_Y: f32 = 1.5;
const CELL: f32 = 8.0;
const PITCH: f32 = 9.0;
const ROW: usize = 8;

/// Half a blink of the chosen step (seconds).
const BLINK: f64 = 0.3;

/// The steps and what of them shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Steps {
    pub cells: [Cell; STEPS],
    /// The page shown, a bar (0..4): the one that plays, or the one edited.
    pub page: usize,
    /// A bar's key pressed: its bar stays shown, edited, until the key is pressed again.
    pub edit: bool,
    /// The sixteenth the steps are at while the song plays (the locator).
    pub at: Option<usize>,
    /// The step chosen: where it starts.
    pub chosen: Option<usize>,
    /// The length the chosen step was given: a longer size makes it longer only as long as it
    /// has that size.
    want: u8,
    /// The size of the next new step (SIZE with no step chosen).
    pub size: u8,
    /// RANGE: the chosen step's, or the next new one's.
    pub range: u8,
}

impl Default for Steps {
    fn default() -> Self {
        Steps {
            cells: [Cell::default(); STEPS],
            page: 0,
            edit: false,
            at: None,
            chosen: None,
            want: 1,
            size: FIRST_SIZE,
            range: FIRST_RANGE,
        }
    }
}

impl Panel {
    /// GLTCH `i`'s settings and steps as the panel has them.
    pub fn glitch(&self, i: usize) -> Glitch {
        let knob = |id: &str| behavior::knob_send(self.knob(id)).clamp(0, 127) as u8;
        Glitch {
            on: self.toggle_on(&id(i, "on")),
            send: std::array::from_fn(|c| knob(&send_id(i, c))),
            cells: self.glitch_steps[i].cells,
        }
    }

    /// The panel's GLTCH `i` as `g` (a song's settings: rbsx.rs), without an event.
    pub fn put_glitch(&mut self, i: usize, g: &Glitch) {
        self.put_toggle(&id(i, "on"), g.on);
        let sends = (0..4).map(|c| (send_id(i, c), g.send[c]));
        // GATE and CHANCE: a new step's
        let knobs = [(id(i, "gate"), FIRST_GATE), (id(i, "chance"), FIRST_CHANCE)];
        for (id, v) in sends.chain(knobs) {
            // a knob already at the value keeps its position (the middle is 500, not 504)
            if behavior::knob_send(self.knob(&id)) != i32::from(v) {
                self.put_knob(&id, behavior::knob_from_engine(v.into()));
            }
        }
        self.glitch_steps[i] = Steps {
            cells: g.cells,
            ..Default::default()
        };
    }

    /// GLTCH `i`'s steps as an Undo brings them back.
    pub(crate) fn restore_glitch(&mut self, i: usize, cells: &[Cell; STEPS]) {
        self.edit_glitch(i, |g| g.cells = *cells);
        let s = &mut self.glitch_steps[i];
        s.chosen = s.chosen.filter(|&at| cells[at].len > 0);
        if let Some(at) = s.chosen {
            (s.want, s.size, s.range) = (cells[at].len, cells[at].size, cells[at].range);
            self.put_step_knobs(i, &cells[at]);
        }
    }

    /// Changes GLTCH `i`'s steps, an edit of the song when they differ after it.
    fn edit_glitch(&mut self, i: usize, f: impl FnOnce(&mut Glitch)) {
        let mut g = self.glitch(i);
        f(&mut g);
        if g.cells != self.glitch_steps[i].cells {
            self.glitch_steps[i].cells = g.cells;
            self.set_event(&id(i, "steps"), 0);
        }
    }

    /// Chooses GLTCH `i`'s step at `at`: SIZE is its size, the R-S switch its kind, GATE,
    /// CHANCE and RANGE its.
    pub fn choose_glitch(&mut self, i: usize, at: usize) {
        let s = &mut self.glitch_steps[i];
        let c = s.cells[at];
        (s.chosen, s.want, s.size, s.range) = (Some(at), c.len, c.size, c.range);
        self.put_switch(&id(i, "mode"), c.stutter.into());
        self.put_step_knobs(i, &c);
    }

    /// GLTCH `i`'s GATE and CHANCE knobs at step `c`'s, without an event.
    fn put_step_knobs(&mut self, i: usize, c: &Cell) {
        for (name, v) in [("gate", c.gate), ("chance", c.chance)] {
            let id = id(i, name);
            if behavior::knob_send(self.knob(&id)) != i32::from(v) {
                self.put_knob(&id, behavior::knob_from_engine(v.into()));
            }
        }
    }

    /// A GLTCH's GATE or CHANCE knob `id` moved: the chosen step's GATE or CHANCE too (with
    /// none chosen the knob is the next new step's).
    pub(crate) fn follow_glitch_knob(&mut self, knob: &str) {
        let Some((i, gate)) = (0..COUNT).find_map(|i| {
            let gate = knob == id(i, "gate");
            (gate || knob == id(i, "chance")).then_some((i, gate))
        }) else {
            return;
        };
        let Some(at) = self.glitch_steps[i].chosen else {
            return;
        };
        let v = behavior::knob_send(self.knob(knob)).clamp(0, 127) as u8;
        self.edit_glitch(i, |g| {
            let c = &mut g.cells[at];
            if gate { c.gate = v } else { c.chance = v }
        });
    }

    /// GLTCH `i`'s GATE and CHANCE knobs' values, a new step's.
    fn step_knobs(&self, i: usize) -> (u8, u8) {
        let knob = |name: &str| behavior::knob_send(self.knob(&id(i, name))).clamp(0, 127) as u8;
        (knob("gate"), knob("chance"))
    }

    /// Whether GLTCH `i`'s R-S switch is at S: the chosen step is a Stutter's, or the next new
    /// one will be.
    pub fn glitch_stutter(&self, i: usize) -> bool {
        self.switch_position(&id(i, "mode")) != 0
    }

    /// GLTCH `i`'s R-S switch: the chosen step's kind, or the next new one's (on S, SIZE at
    /// the nearest size a Stutter's step has).
    pub fn set_glitch_mode(&mut self, i: usize, stutter: bool) {
        self.put_switch(&id(i, "mode"), stutter.into());
        let s = &mut self.glitch_steps[i];
        if stutter {
            s.size = stutter_size(s.size);
        }
        if let Some(at) = s.chosen {
            self.edit_glitch(i, |g| g.set_stutter(at, stutter));
            let s = &mut self.glitch_steps[i];
            s.size = s.cells[at].size;
        }
    }

    /// A new step of GLTCH `i` at `at`, of SIZE's size (or the nearest shorter one there is
    /// room for), the R-S switch's kind, the GATE and CHANCE knobs' values and RANGE's, chosen.
    pub fn add_glitch(&mut self, i: usize, at: usize) -> bool {
        let (size, range) = (self.glitch_steps[i].size, self.glitch_steps[i].range);
        let stutter = self.glitch_stutter(i);
        let (gate, chance) = self.step_knobs(i);
        let mut added = false;
        self.edit_glitch(i, |g| {
            added = g.add(at, size, stutter);
            if added {
                let c = &mut g.cells[at];
                (c.gate, c.chance, c.range) = (gate, chance, range);
            }
        });
        if added {
            self.choose_glitch(i, at);
            // its length is its size's until a drag gives it one
            self.glitch_steps[i].want = 1;
        }
        added
    }

    pub fn remove_glitch(&mut self, i: usize, at: usize) {
        self.edit_glitch(i, |g| g.remove(at));
        self.glitch_steps[i].chosen = None;
    }

    /// GLTCH `i`'s step at `at` as long as `len`, its size and its room permitting.
    pub fn resize_glitch(&mut self, i: usize, at: usize, len: u8) {
        self.edit_glitch(i, |g| g.resize(at, len));
        self.glitch_steps[i].want = self.glitch_steps[i].cells[at].len;
    }

    /// GLTCH `i`'s SIZE: the chosen step's size, or the next new one's (on S, one a Stutter's
    /// step has).
    pub fn set_glitch_size(&mut self, i: usize, size: u8) {
        let size = if self.glitch_stutter(i) {
            stutter_size(size)
        } else {
            size.min(RANDOM)
        };
        let Some(at) = self.glitch_steps[i].chosen else {
            self.glitch_steps[i].size = size;
            return;
        };
        let want = self.glitch_steps[i].want;
        self.edit_glitch(i, |g| g.set_size(at, size, want));
        self.glitch_steps[i].size = self.glitch_steps[i].cells[at].size;
    }

    /// GLTCH `i`'s RANGE: the chosen step's, or the next new one's.
    pub fn set_glitch_range(&mut self, i: usize, range: u8) {
        let range = range.min(FIRST_RANGE);
        self.glitch_steps[i].range = range;
        if let Some(at) = self.glitch_steps[i].chosen {
            self.edit_glitch(i, |g| g.cells[at].range = range);
        }
    }

    /// Whether GLTCH `i`'s RANGE turns: on R with SIZE at RND (else it is dim).
    pub fn glitch_range_on(&self, i: usize) -> bool {
        !self.glitch_stutter(i) && self.glitch_steps[i].size >= RANDOM
    }

    /// A press on GLTCH `i`'s bar key `name` (`bar1`..`bar4`): that bar shown and edited; the
    /// edited one's again: the bar that plays shown again.
    pub(crate) fn press_glitch(&mut self, i: usize, name: &str) {
        let Some(bar) = bar_key(name) else {
            return;
        };
        let s = &mut self.glitch_steps[i];
        if s.edit && s.page == bar {
            s.edit = false;
            s.chosen = None;
            self.follow_glitch(i);
        } else {
            if s.page != bar {
                s.chosen = None;
            }
            (s.page, s.edit) = (bar, true);
        }
    }

    /// GLTCH `i`'s bar that plays shown, unless one is edited (the first while stopped).
    pub(crate) fn follow_glitch(&mut self, i: usize) {
        let s = &mut self.glitch_steps[i];
        if !s.edit {
            s.page = s.at.map_or(0, |at| at / PAGE);
        }
    }

    /// How GLTCH `i`'s bar key `name` looks: `edit` (orange) for the bar edited, `play` (its
    /// number orange) for the bar that plays (while one is edited too; stopped and none edited,
    /// the first), else `off`.
    pub fn glitch_bar_look(&self, i: usize, name: &str) -> &'static str {
        let s = &self.glitch_steps[i];
        let plays = s.at.map(|at| at / PAGE).or((!s.edit).then_some(s.page));
        match bar_key(name) {
            Some(bar) if bar == s.page && s.edit => "edit",
            Some(bar) if Some(bar) == plays => "play",
            _ => "off",
        }
    }
}

/// What the pointer does on GLTCH's face.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hand {
    drag: Option<Drag>,
    /// The step the last press made: a double click there made it and keeps it.
    made: Option<usize>,
    /// The size of the step under the pointer.
    hover: Option<u8>,
    /// SIZE is under the pointer or turns.
    knob: bool,
    turn: Option<Turn>,
    /// RANGE is under the pointer or turns (while it can).
    range: bool,
    range_turn: Option<Turn>,
}

impl Hand {
    /// A step is dragged.
    pub(crate) fn dragging(&self) -> bool {
        self.drag.is_some()
    }
}

/// A press on a step.
#[derive(Clone, Copy, Debug)]
struct Drag {
    /// The step, the place it was pressed at and its length then.
    at: usize,
    from: usize,
    len: u8,
    /// Whether it was chosen already, and whether this press made it.
    chosen: bool,
    made: bool,
    moved: bool,
}

/// A press on SIZE: the knob's place and the pointer's height then.
#[derive(Clone, Copy, Debug)]
struct Turn {
    p0: i32,
    y0: f32,
    fine: bool,
}

/// The bar of a bar key's name (`bar1`: 0).
pub fn bar_key(name: &str) -> Option<usize> {
    let n: usize = name.strip_prefix("bar")?.parse().ok()?;
    (1..=BARS).contains(&n).then(|| n - 1)
}

/// The place under `p` (from the screen's corner), past a row's end the next row's.
fn place(p: egui::Vec2, page: usize) -> usize {
    let row = usize::from(p.y >= CELL_Y + PITCH - 0.5);
    let col = ((p.x - CELL_X + 0.5) / PITCH).floor().max(0.0) as usize;
    page * PAGE + row * ROW + col
}

/// The knob's place for a size, and back: thirteen places, or on S (`stutter`) eight, those of
/// [`STUTTER_SIZES`].
fn knob_of(size: u8, stutter: bool) -> i32 {
    let (place, last) = if stutter {
        let size = stutter_size(size);
        let place = STUTTER_SIZES.iter().position(|&s| s == size).unwrap_or(0);
        (place as i32, STUTTER_SIZES.len() as i32 - 1)
    } else {
        (i32::from(size.min(RANDOM)), i32::from(RANDOM))
    };
    behavior::KNOB_MAX * place / last
}

fn size_of(p: i32, stutter: bool) -> u8 {
    let max = behavior::KNOB_MAX;
    let last = if stutter {
        STUTTER_SIZES.len() as i32 - 1
    } else {
        i32::from(RANDOM)
    };
    let place = ((p * last + max / 2) / max).clamp(0, last) as usize;
    if stutter {
        STUTTER_SIZES[place]
    } else {
        place as u8
    }
}

/// The part of a step on a page: the places (0..16, its end not in it) in each row, and whether
/// it comes from before the piece and goes on after it.
fn pieces(at: usize, len: usize, page: usize, end: usize) -> Vec<(usize, usize, bool, bool)> {
    let to = (at + len).min(end);
    (0..PAGE / ROW)
        .map(|r| page * PAGE + r * ROW)
        .filter_map(|first| {
            let (a, b) = (at.max(first), to.min(first + ROW));
            (a < b).then(|| (a - page * PAGE, b - page * PAGE, a > at, b < to))
        })
        .collect()
}

fn pressed_now(ui: &Ui, r: &Response) -> bool {
    r.is_pointer_button_down_on() || (r.clicked() && ui.input(|i| i.pointer.primary_pressed()))
}

impl App {
    fn glitch_hit(&self, ui: &mut Ui, c: &Ctl, rect: Rect) -> Response {
        let id = egui::Id::unique(("hit", &c.kind, &c.id));
        ui.interact(rect, id, Sense::click_and_drag())
    }

    /// The steps' screen.
    pub(crate) fn glitch_steps(&mut self, ui: &mut Ui, view: &View, c: &Ctl, rect: Rect, now: f64) {
        let i = instance(&c.section).unwrap_or(0);
        // a press anywhere but on the face lets the chosen step go
        if self.panel.glitch_steps[i].chosen.is_some()
            && let Some(p) = ui.input(primary_press)
        {
            let p = view.to_panel(p);
            let face = Rect::from_min_size(Pos2::new(c.x - 4.0, c.y - 21.5), [82.0, 90.0].into());
            if !face.contains(p) {
                self.panel.glitch_steps[i].chosen = None;
            }
        }
        let r = self.glitch_hit(ui, c, rect);
        let page = self.panel.glitch_steps[i].page;
        let under = |p: Pos2| place(view.to_panel(p) - Pos2::new(c.x, c.y), page);
        let pointer = ui.input(|i| i.pointer.latest_pos());
        let down = r.is_pointer_button_down_on();
        if pressed_now(ui, &r)
            && self.glitch_hand[i].drag.is_none()
            && let Some(p) = ui.input(|i| primary_press(i).or(i.pointer.press_origin()))
        {
            let last = (page + 1) * PAGE - 1;
            self.press_glitch_step(i, under(p).min(last));
        }
        if let Some(mut d) = self.glitch_hand[i].drag {
            self.panel.held = Some(c.id.clone());
            // (the release too: a quick drag's last move comes with it)
            if let Some(p) = pointer {
                let by = under(p) as i32 - d.from as i32;
                d.moved |= by != 0;
                if d.moved {
                    let len = (i32::from(d.len) + by).clamp(1, STEPS as i32);
                    self.panel.resize_glitch(i, d.at, len as u8);
                }
            }
            self.glitch_hand[i].drag = down.then_some(d);
            if !down {
                self.release_glitch_step(i, &r, d);
            }
        }
        // what is under the pointer
        let g = self.panel.glitch(i);
        let over = r.hover_pos().map(under).filter(|&at| at < STEPS);
        let over = over.and_then(|at| g.step_at(at));
        self.glitch_hand[i].hover = over.map(|at| g.cells[at].size);
        if over.is_some() || self.glitch_hand[i].drag.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }

        paint_part(ui, &c.part, rect);
        self.paint_glitch(i, ui, view, c, &g, now);
    }

    /// A press on GLTCH `i`'s place `at`: the step there is chosen, or a new one made.
    fn press_glitch_step(&mut self, i: usize, at: usize) {
        let g = self.panel.glitch(i);
        // (any bar: a step past the last one with a step makes them more)
        if at >= STEPS {
            return;
        }
        // each press is a step of Undo
        self.undo.drawing();
        let (start, made) = match g.step_at(at) {
            Some(s) => (s, false),
            None if self.panel.add_glitch(i, at) => (at, true),
            None => return,
        };
        let chosen = !made && self.panel.glitch_steps[i].chosen == Some(start);
        if !made && !chosen {
            self.panel.choose_glitch(i, start);
        }
        let len = self.panel.glitch_steps[i].cells[start].len;
        self.glitch_hand[i].drag = Some(Drag {
            at: start,
            from: at,
            len: len.min(g.room(start).max(1)),
            chosen,
            made,
            moved: false,
        });
        if made {
            self.glitch_hand[i].made = Some(start);
        }
    }

    /// The end of a press: a click on the chosen step lets it go, a double click on a step
    /// takes it away (its first click did not make it).
    fn release_glitch_step(&mut self, i: usize, r: &Response, d: Drag) {
        if d.made {
            return;
        }
        let made = self.glitch_hand[i].made.take() == Some(d.at);
        if r.double_clicked() {
            if !made {
                self.undo.drawing();
                self.panel.remove_glitch(i, d.at);
            }
        } else if d.chosen && !d.moved {
            self.panel.glitch_steps[i].chosen = None;
        }
    }

    fn paint_glitch(&self, i: usize, ui: &Ui, view: &View, c: &Ctl, g: &Glitch, now: f64) {
        let page = self.panel.glitch_steps[i].page;
        let p = ui.painter();
        // places `a..b` of a row
        let at = |a: usize, b: usize| {
            let (x, y) = ((a % ROW) as f32 * PITCH, (a / ROW) as f32 * PITCH);
            let w = (b - a) as f32 * PITCH - (PITCH - CELL);
            view.rect(c.x + CELL_X + x, c.y + CELL_Y + y, w, CELL)
        };
        let round = CornerRadius::same((0.6 * view.scale).round().clamp(1.0, 4.0) as u8);
        let first = page * PAGE;
        for i in (0..PAGE).filter(|i| g.step_at(first + i).is_none()) {
            p.rect_filled(at(i, i + 1), round, EMPTY);
        }
        let lit = (now / BLINK) as i64 % 2 == 0;
        for (s, cell) in g.cells.iter().enumerate().filter(|(_, c)| c.len > 0) {
            let chosen = self.panel.glitch_steps[i].chosen == Some(s);
            let color = match COLORS.get(cell.size as usize) {
                _ if chosen && lit => CHOSEN,
                Some(&color) => color,
                None => continue,
            };
            for (a, b, from, on) in pieces(s, cell.len as usize, page, STEPS) {
                let r = at(a, b);
                let stroke = Stroke::new(0.6 * view.scale, color);
                let fill = SCREEN.lerp_to_gamma(color, 0.5);
                p.rect(r, round, fill, stroke, egui::StrokeKind::Inside);
                // a Stutter's step: thin stripes across it
                if cell.stutter {
                    let line = Stroke::new(0.5 * view.scale, color);
                    let n = ((r.width() / (2.0 * view.scale)) as usize).max(1);
                    let inner = r.shrink(1.0 * view.scale);
                    for k in 1..n {
                        let x = r.min.x + k as f32 * r.width() / n as f32;
                        p.line_segment(
                            [Pos2::new(x, inner.min.y), Pos2::new(x, inner.max.y)],
                            line,
                        );
                    }
                }
                // it comes from the row before, it goes on in the next
                let marks = [
                    (from, r.min.x + 2.0 * view.scale),
                    (on, r.max.x - 4.0 * view.scale),
                ];
                for (there, x) in marks {
                    if there {
                        let (w, h) = (2.0 * view.scale, 1.5 * view.scale);
                        let y = r.center().y;
                        let tip = vec![
                            Pos2::new(x, y - h),
                            Pos2::new(x + w, y),
                            Pos2::new(x, y + h),
                        ];
                        p.add(Shape::convex_polygon(tip, Color32::BLACK, Stroke::NONE));
                    }
                }
            }
        }
        // the locator: the sixteenth that plays, a step's darker by half, an empty place's
        // yellow
        if let Some(s) = self.panel.glitch_steps[i].at
            && s / PAGE == page
        {
            let r = at(s % PAGE, s % PAGE + 1).shrink(0.6 * view.scale);
            let color = if g.step_at(s).is_some() {
                LOCATOR
            } else {
                LOCATOR_EMPTY
            };
            p.rect_filled(r, round, color);
        }
        if self.panel.glitch_steps[i].chosen.is_some() {
            let left = BLINK - now.rem_euclid(BLINK);
            let left = Duration::from_secs_f64(left.max(0.01));
            ui.ctx().request_repaint_after(left);
        }
    }

    /// The SIZE knob: thirteen places, or eight on S, no arc.
    pub(crate) fn glitch_size_knob(&mut self, ui: &mut Ui, view: &View, c: &Ctl, rect: Rect) {
        let i = instance(&c.section).unwrap_or(0);
        let r = self.glitch_hit(ui, c, rect);
        let down = r.is_pointer_button_down_on();
        self.glitch_hand[i].knob = r.hovered() || down;
        if self.glitch_hand[i].knob {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        let pointer = ui.input(|i| i.pointer.latest_pos());
        if down && let Some(p) = pointer.map(|p| view.to_panel(p)) {
            self.panel.held = Some(c.id.clone());
            if self.glitch_hand[i].turn.is_none() {
                self.undo.drawing();
            }
            let size = self.panel.glitch_steps[i].size;
            let stutter = self.panel.glitch_stutter(i);
            let t = *self.glitch_hand[i].turn.get_or_insert_with(|| Turn {
                p0: knob_of(size, stutter),
                y0: ui
                    .input(|i| i.pointer.press_origin())
                    .map_or(p.y, |p| view.to_panel(p).y),
                fine: ui.input(|i| i.modifiers.shift),
            });
            let v = behavior::knob_drag(t.p0, t.y0, p.y, behavior::knob_span(&c.id), t.fine);
            self.panel.set_glitch_size(i, size_of(v, stutter));
        } else {
            self.glitch_hand[i].turn = None;
        }
        if r.double_clicked() {
            self.panel.set_glitch_size(i, FIRST_SIZE);
        }
        let k = crate::art::knob_design(&c.part);
        paint_part(ui, &format!("{}_body", k.name), rect);
        let size = self.panel.glitch_steps[i].size;
        let place = knob_of(size, self.panel.glitch_stutter(i));
        let angle = behavior::knob_angle(place).to_radians();
        let pivot = egui::Vec2::new(k.cx / k.w, k.cy / k.h);
        let pointer = format!("{}_pointer", k.name);
        paint_part_rotated(ui, &pointer, rect, Some((angle, pivot)));
    }

    /// The RANGE switch (this fork): nine places, the one it is at a lit dot; dim, and turning
    /// not, but on R with SIZE at RND.
    pub(crate) fn glitch_range_knob(&mut self, ui: &mut Ui, view: &View, c: &Ctl, rect: Rect) {
        let i = instance(&c.section).unwrap_or(0);
        let on = self.panel.glitch_range_on(i);
        let r = self.glitch_hit(ui, c, rect);
        let down = on && r.is_pointer_button_down_on();
        self.glitch_hand[i].range = on && (r.hovered() || down);
        if self.glitch_hand[i].range {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        let last = i32::from(FIRST_RANGE);
        let pointer = ui.input(|i| i.pointer.latest_pos());
        if down && let Some(p) = pointer.map(|p| view.to_panel(p)) {
            self.panel.held = Some(c.id.clone());
            if self.glitch_hand[i].range_turn.is_none() {
                self.undo.drawing();
            }
            let range = i32::from(self.panel.glitch_steps[i].range);
            let t = *self.glitch_hand[i].range_turn.get_or_insert_with(|| Turn {
                p0: behavior::KNOB_MAX * range / last,
                y0: ui
                    .input(|i| i.pointer.press_origin())
                    .map_or(p.y, |p| view.to_panel(p).y),
                fine: ui.input(|i| i.modifiers.shift),
            });
            let v = behavior::knob_drag(t.p0, t.y0, p.y, behavior::knob_span(&c.id), t.fine);
            let max = behavior::KNOB_MAX;
            let place = ((v * last + max / 2) / max).clamp(0, last);
            self.panel.set_glitch_range(i, place as u8);
        } else {
            self.glitch_hand[i].range_turn = None;
        }
        if on && r.double_clicked() {
            self.panel.set_glitch_range(i, FIRST_RANGE);
        }
        let range = self.panel.glitch_steps[i].range.min(FIRST_RANGE);
        // dim: half of it
        let tint = if on {
            Color32::WHITE
        } else {
            Color32::from_white_alpha(110)
        };
        let k = crate::art::knob_design(&c.part);
        crate::app::paint_part_tinted(ui, &format!("glitchrange_{range}"), rect, tint);
        crate::app::paint_part_tinted(ui, &format!("{}_body", k.name), rect, tint);
        let angle = (-150.0 + 37.5 * f32::from(range)).to_radians();
        let pivot = egui::Vec2::new(k.cx / k.w, k.cy / k.h);
        let pointer = format!("{}_pointer", k.name);
        crate::app::paint_part_rotated_tinted(ui, &pointer, rect, (angle, pivot), tint);
    }

    /// The size GLTCH `i`'s SIZE label shows: the step's under the pointer, or the chosen
    /// one's, or the knob's while the pointer is on it.
    pub fn glitch_label_size(&self, i: usize) -> Option<u8> {
        let s = &self.panel.glitch_steps[i];
        let chosen = s.chosen.map(|at| s.cells[at].size);
        let knob = self.glitch_hand[i].knob.then_some(s.size);
        knob.or(self.glitch_hand[i].hover).or(chosen)
    }

    /// SIZE's label, or the middle knob's: GATE or RANGE as the switch is (RANGE's range while
    /// the pointer is on it).
    pub(crate) fn glitch_label(&self, ui: &Ui, c: &Ctl, rect: Rect) {
        let i = instance(&c.section).unwrap_or(0);
        let stutter = self.panel.glitch_stutter(i);
        let name = match self.glitch_label_size(i) {
            // the SIZE knob's dots: its thirteen places, or the eight on S
            _ if c.name() == "dots" => {
                ["glitchdots_r", "glitchdots_s"][usize::from(stutter)].into()
            }
            _ if c.name() == "gate_label" && stutter => "glitchlbl_gate".into(),
            _ if c.name() == "gate_label" && self.glitch_hand[i].range => {
                format!(
                    "glitchlbl_r{}",
                    self.panel.glitch_steps[i].range.min(FIRST_RANGE)
                )
            }
            _ if c.name() == "gate_label" => "glitchlbl_range".into(),
            _ if c.name() == "chance_label" => "glitchlbl_chance".into(),
            Some(size) => format!("glitchlbl_{size}"),
            None => "glitchlbl_size".to_string(),
        };
        paint_part(ui, &name, rect);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orb_engine::glitch::min_len;

    #[test]
    fn a_new_panels_glitch_is_a_new_songs() {
        let mut p = Panel::new();
        assert_eq!(p.glitch(0), Glitch::default());
        let mut g = Glitch {
            on: false,
            send: [1, 64, 126, 127],
            ..Default::default()
        };
        g.cells[15] = Cell {
            len: 3,
            size: 12,
            stutter: true,
            chance: 30,
            gate: 127,
            range: 2,
        };
        p.put_glitch(0, &g);
        assert_eq!(p.glitch(0), g);
        assert!(p.events.is_empty());
    }

    #[test]
    fn the_places_under_the_pointer() {
        let v = egui::Vec2::new;
        assert_eq!(place(v(1.5, 1.5), 0), 0);
        assert_eq!(place(v(9.4, 5.0), 0), 0);
        assert_eq!(place(v(10.5, 5.0), 0), 1);
        assert_eq!(place(v(71.0, 5.0), 0), 7);
        // past the row's end the next row, and the next page
        assert_eq!(place(v(80.0, 5.0), 0), 8);
        assert_eq!(place(v(-9.0, 15.0), 0), 8);
        assert_eq!(place(v(80.0, 15.0), 0), 16);
        assert_eq!(place(v(2.0, 15.0), 1), 24);
    }

    #[test]
    fn the_size_knobs_places() {
        for s in 0..=RANDOM {
            assert_eq!(size_of(knob_of(s, false), false), s);
            assert_eq!(size_of(knob_of(s, true), true), stutter_size(s));
        }
        assert_eq!(
            (size_of(0, false), size_of(behavior::KNOB_MAX, false)),
            (0, RANDOM)
        );
        // on S eight places, the ends 1/64 and RND
        assert_eq!(
            (size_of(0, true), size_of(behavior::KNOB_MAX, true)),
            (1, RANDOM)
        );
        let places: Vec<i32> = STUTTER_SIZES.iter().map(|&s| knob_of(s, true)).collect();
        assert_eq!(places, [0, 142, 285, 428, 571, 714, 857, 1000]);
    }

    #[test]
    fn s_keeps_a_stutters_sizes() {
        let mut p = Panel::new();
        p.set_glitch_size(0, 0);
        p.set_glitch_mode(0, true);
        assert_eq!(p.glitch_steps[0].size, 1, "1/128 on S is 1/64");
        p.set_glitch_size(0, 10);
        assert_eq!(p.glitch_steps[0].size, 7, "no 1/2T on S");
        p.set_glitch_mode(0, false);
        p.set_glitch_size(0, 11);
        assert!(p.add_glitch(0, 0));
        assert_eq!(p.glitch_steps[0].cells[0].size, 11);
        // the chosen step to S: 1/8, as SIZE
        p.set_glitch_mode(0, true);
        let c = p.glitch_steps[0].cells[0];
        assert!(c.stutter && c.size == 7 && p.glitch_steps[0].size == 7);
    }

    #[test]
    fn a_step_over_a_rows_end_is_in_pieces() {
        assert_eq!(
            pieces(6, 4, 0, 16),
            [(6, 8, false, true), (8, 10, true, false)]
        );
        // over the page's end, on each page
        assert_eq!(pieces(14, 4, 0, 32), [(14, 16, false, true)]);
        assert_eq!(pieces(14, 4, 1, 32), [(0, 2, true, false)]);
        // with 16 steps it ends with the bar
        assert_eq!(pieces(14, 4, 0, 16), [(14, 16, false, false)]);
        assert!(pieces(0, 4, 1, 32).is_empty());
    }

    /// The R-S switch: the chosen step's kind, or the next new one's; GATE shows at S, RANGE at
    /// R, CHANCE at both.
    #[test]
    fn each_step_its_kind() {
        let mut p = Panel::new();
        let knob = |p: &Panel, name: &str| {
            let c = crate::layout::controls().into_iter();
            let c = c.into_iter().find(|c| c.id == id(0, name)).unwrap();
            !p.hidden(&c)
        };
        p.put_slot(2, orb_engine::frame::FX_GLITCH);
        assert!(!p.glitch_stutter(0) && knob(&p, "range") && !knob(&p, "gate"));
        assert!(knob(&p, "chance"));
        assert!(p.add_glitch(0, 0));
        p.set_glitch_mode(0, true);
        assert!(p.glitch_steps[0].cells[0].stutter, "the chosen one");
        assert!(knob(&p, "gate") && !knob(&p, "range") && knob(&p, "chance"));
        // no step chosen: the next new one's
        p.glitch_steps[0].chosen = None;
        p.events.clear();
        p.set_glitch_mode(0, false);
        assert!(p.events.is_empty() && p.glitch_steps[0].cells[0].stutter);
        assert!(p.add_glitch(0, 4) && !p.glitch_steps[0].cells[4].stutter);
        p.glitch_steps[0].chosen = None;
        p.set_glitch_mode(0, true);
        assert!(p.add_glitch(0, 8) && p.glitch_steps[0].cells[8].stutter);
        // choosing a step shows its kind
        p.choose_glitch(0, 4);
        assert!(!p.glitch_stutter(0));
        p.choose_glitch(0, 0);
        assert!(p.glitch_stutter(0));
    }

    /// RANGE: the chosen step's, or the next new one's; it turns on R with SIZE at RND.
    #[test]
    fn each_step_its_range() {
        let mut p = Panel::new();
        assert!(!p.glitch_range_on(0), "a new song's SIZE is 1/32");
        p.set_glitch_size(0, RANDOM);
        assert!(p.glitch_range_on(0));
        p.set_glitch_range(0, 3);
        assert!(p.add_glitch(0, 0));
        assert_eq!(p.glitch_steps[0].cells[0].range, 3, "the next new one's");
        p.set_glitch_range(0, 6);
        assert_eq!(p.glitch_steps[0].cells[0].range, 6, "the chosen one's");
        p.glitch_steps[0].chosen = None;
        p.set_glitch_range(0, 1);
        assert_eq!(p.glitch_steps[0].cells[0].range, 6);
        p.choose_glitch(0, 0);
        assert_eq!(p.glitch_steps[0].range, 6, "choosing a step shows its");
        p.set_glitch_mode(0, true);
        assert!(!p.glitch_range_on(0), "a Stutter's has none");
    }

    /// The chosen step's length follows its size until it was given one.
    #[test]
    fn sizes_and_lengths() {
        let mut p = Panel::new();
        assert!(p.add_glitch(0, 0) && !p.add_glitch(0, 0));
        let cell = |p: &Panel, at: usize| p.glitch_steps[0].cells[at];
        assert_eq!(
            cell(&p, 0),
            Cell {
                len: 1,
                size: FIRST_SIZE,
                ..Cell::default()
            }
        );
        p.set_glitch_size(0, 10);
        assert_eq!(cell(&p, 0).len, min_len(10));
        p.set_glitch_size(0, 4);
        assert_eq!(cell(&p, 0).len, 1);
        p.resize_glitch(0, 0, 5);
        p.set_glitch_size(0, 10);
        p.set_glitch_size(0, 4);
        assert_eq!(cell(&p, 0).len, 5);
        // no longer than to the next step
        assert!(p.add_glitch(0, 6));
        p.resize_glitch(0, 0, 16);
        assert_eq!(cell(&p, 0).len, 6);
        // the bars: the one that plays shown (the first while stopped), its number orange
        let looks = |p: &Panel| {
            (1..=4)
                .map(|n| p.glitch_bar_look(0, &format!("bar{n}")))
                .collect::<Vec<_>>()
        };
        assert_eq!(looks(&p), ["play", "off", "off", "off"]);
        p.glitch_steps[0].at = Some(21);
        p.follow_glitch(0);
        assert_eq!(looks(&p), ["off", "play", "off", "off"]);
        // a key: its bar shown and edited, the key orange; the bar that plays still lit
        assert_eq!(p.glitch(0).steps(), 16);
        p.press("glitch.bar3", 0.0);
        assert_eq!(looks(&p), ["off", "play", "edit", "off"]);
        p.glitch_steps[0].at = Some(40);
        assert_eq!(looks(&p), ["off", "off", "edit", "off"]);
        p.glitch_steps[0].at = None;
        assert_eq!(looks(&p), ["off", "off", "edit", "off"]);
        p.glitch_steps[0].at = Some(21);
        p.follow_glitch(0);
        assert_eq!(
            (p.glitch_steps[0].page, p.glitch_steps[0].chosen),
            (2, None)
        );
        // another key: that bar edited; the edited one's again: the bar that plays
        p.press("glitch.bar4", 0.0);
        assert_eq!(looks(&p), ["off", "play", "off", "edit"]);
        p.press("glitch.bar4", 0.0);
        assert_eq!(looks(&p), ["off", "play", "off", "off"]);
        p.press("glitch.bar3", 0.0);
        // a step there makes them three
        assert!(p.add_glitch(0, 34));
        assert_eq!(p.glitch(0).steps(), 48);
        p.remove_glitch(0, 34);
        assert_eq!(p.glitch(0).steps(), 16);
        assert_eq!(
            (bar_key("bar4"), bar_key("bar5"), bar_key("long")),
            (Some(3), None, None)
        );
        // the second one: its own
        assert_eq!(p.glitch_bar_look(1, "bar1"), "play");
        assert!(p.add_glitch(1, 0));
        assert_eq!(p.glitch(1).cells[0].len, 1);
        assert_eq!(p.glitch(0).cells[0].len, 6);
        let set = |id: &str| crate::model::Event::Set {
            id: id.into(),
            value: 0,
        };
        assert!(p.events.contains(&set("glitch_b.steps")));
    }
}
