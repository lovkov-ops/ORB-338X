//! This fork's arranger: the mode switch's third place. It is the song mode's other view: the
//! song's bars as a grid at the top bar's right, where the song mode has BAR, START, LENGTH and
//! the logo.
//!
//! A row per machine (the 303s, the 808, the 909), then the four effects slots and the master,
//! four rows at a time, each with its icon (automation's button, green while its row is zoomed), a
//! green lamp when the song moves something of the row's, and its name; a column per bar, sixteen
//! at a time. A run of cells with the same pattern is joined, the first shown has the name. A
//! machine's cell holds the pattern its bar plays; an empty one is silent: the machine is off there
//! (its track's ENABLED is 0, the PATTERN sections' on lights follow the bars and take no clicks
//! here). The effects' and the master's rows have no patterns; they are the automation's.
//!
//! - A click on a cell opens the picker under the grid: the 32 patterns, the ones with something in
//!   them white, the others gray, the cell's green. A press on one puts it into the cell and
//!   chooses the next bar's (the picker stays where it is, its keys under the pointer). It stays
//!   open, whatever is done in the top bar, until its Close, Escape or a click under the top bar
//!   beside it (the click does what it does there).
//! - The machine with the focus is the chosen one. A click on one of its cells chooses it; an open
//!   picker is always the chosen machine's, also when it is chosen elsewhere on the panel.
//! - A click on a cell is also where the song starts to play ([`crate::model::Transport::start`]):
//!   stopped, the position goes there; playing, it plays on, and Stop goes there. Stop again goes
//!   to the song's start, as ever.
//! - More cells of a row: a Cmd click (Ctrl) chooses one more, or one less, a Shift click all from
//!   the first chosen to it (the chosen ones are outlined in green). The picker's keys, and its
//!   Empty, are for all of them; after a key the one after the last of them is chosen.
//! - The brackets are the loop, amber while LOOP is on. A drag of one moves it to another bar's
//!   edge, at least a bar from the other. The zoomed view only shows them.
//! - A click on a machine's name chooses the machine.
//! - Near the left and the right end of a pattern (of a run of it) an arrow shows: a drag from
//!   there repeats it over the cells it crosses, that way, until the release. A drag from its
//!   middle is a click. A Shift drag, from anywhere, empties the cells.
//! - A click on a row's icon, or a double click on one of its cells (on an effect's lane), zooms:
//!   three bars, that one in the middle (the song's first bar at the left), their sixteen steps
//!   each, and the row's parameters a song can move (`automation.rs`) in a list at the left. A
//!   click in the list chooses one (green), whose changes the song has are the green line; a click
//!   on another row's icon shows that row. A click on the zoomed row's icon (a Shift click on the
//!   steps, Escape) goes back to the patterns. A double click in the list takes all the parameter's
//!   automation away, the points and what was recorded: it stays at its value at the start.
//! - On the zoomed steps a press shows a point of the chosen parameter at the step, with its line
//!   and its value, a drag moves it, the release puts it there. A drag of a point moves it, a
//!   double click on it takes it away. The values go from point to point in a line, to the first
//!   one from the song's start; after the last one they stay. Near the middle of the line between
//!   two points (of what shows of it) a square appears: a drag of it bends the line through the
//!   pointer's height, a double click on it straightens it. So does an Option drag up or down, and
//!   an Option double click, anywhere on the line. A switch's values do not move in between.
//! - A press held there a while without a move ([`HOLD`]), or the right button, then a drag draws a
//!   rectangle: the points in it are marked, they blink. Held on the line (this fork, for a touch
//!   screen, which has no Option) the press takes hold of the line instead: its two points blink
//!   until the release and a drag up or down bends it. A drag of one of them moves them all, over
//!   the others, one they come to rest on goes; Delete or Backspace takes them away. A click beside
//!   them, or Escape, only unmarks them.
//! - A right click on a machine's cell opens its menu: CUT, COPY, PASTE, DELETE and PATTERN EDIT
//!   (cell_menu.rs, notes.rs), at the release. A drag of the right button marks the patterns in its
//!   rectangle, they blink; a drag of one of them moves them all to other bars, each in its row,
//!   over the others (a cell they come to rest on is theirs). Delete or Backspace empties them; a
//!   click beside them, or Escape, only unmarks them.
//! - A row that is off (its channel muted, its effect off) is dim.
//! - The wheel moves the rows up and down, and the bars with Shift or sideways; the bar under the
//!   grid is dragged, as is the one at its right for the rows.
//!
//! The cells are the machines' track events (`orb_engine::seq::cells`), so a song arranged here
//! is the song the SONG mode plays, records into and saves. It ends with the last bar that has a
//! pattern in any row (`orb_engine::seq::Sequencer::end`).

use std::collections::BTreeSet;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Key, Modifiers, Pos2, Rect, Sense, Stroke, Ui,
    Vec2,
};
use orb_engine::seq::{ARRANGE_BARS, EMPTY};

use crate::app::{App, View, paint_part};
use crate::automation::{
    BEND, Key as LaneKey, Lane, Param, Point, STEP, Shape, curve, params, put, shift, shift_marked,
    take, value_at,
};
use crate::layout::Ctl;
use crate::model::BAR;
use crate::palette::{BG, INK, INK_DIM};

/// The rows: the four machines, the four effects slots and the master.
pub const ROWS: usize = 9;
/// The rows shown at once.
pub const SHOWN_ROWS: usize = 4;
/// The bars shown at once.
pub const SHOWN_BARS: usize = 16;

/// The grid's place in the panel: its background, a row's and a bar's places.
const AREA: (f32, f32, f32, f32) = (282.0, 1.0, 326.0, 48.0);
const ROW_Y: f32 = 2.0;
const ROW_DY: f32 = 11.0;
const CELL_H: f32 = 10.0;
const HEAD_X: f32 = 284.0;
const HEAD_W: f32 = 12.0;
/// A row's lamp: its middle, its radius.
const LAMP_X: f32 = 299.0;
const LAMP_R: f32 = 1.0;
/// The names' middle.
const NAME_X: f32 = 312.5;
const CELL_X: f32 = 330.0;
const CELL_DX: f32 = 17.0;
const CELL_W: f32 = 16.0;
/// How far from a pattern's end a drag repeats it, and the arrow there: how far its tip is from
/// the end, how long and how high it is.
const END_HIT: f32 = 4.0;
const ARROW: (f32, f32, f32) = (1.0, 2.4, 5.0);
/// The bars' scrollbar (its thumb's smallest width) and the rows'.
const HBAR: (f32, f32, f32, f32) = (330.0, 47.0, 271.0, 2.0);
const HTHUMB: f32 = 24.0;
const VBAR: (f32, f32, f32, f32) = (603.0, 2.0, 2.0, 43.0);
/// The zoomed view: the bars it shows, the list's box, its first line, its lines, its scrollbar;
/// the steps' place, a step's, a beat's and a bar's width.
pub const ZOOM_BARS: usize = 3;
const LIST: (f32, f32, f32, f32) = (298.0, 2.0, 32.0, 43.0);
const LIST_Y: f32 = 3.0;
const LIST_DY: f32 = 5.0;
pub const LIST_ROWS: usize = 8;
const LIST_BAR_X: f32 = 327.0;
/// The lamp of an automated parameter in the list: its middle's place and its radius.
const AUTO_LAMP_X: f32 = 324.6;
const AUTO_LAMP_R: f32 = 0.9;
const STEP_X: f32 = 332.1;
const STEP_W: f32 = 4.4;
const STEP_DX: f32 = 5.4;
const BEAT_DX: f32 = 22.5;
const BAR_DX: f32 = 90.0;
/// The line's highest and lowest place.
const LINE_Y: (f32, f32) = (4.0, 43.0);
/// How near a press takes hold of a point, a point's radius, an Option drag's bend a pixel.
const POINT_HIT: f32 = 3.0;
const POINT_R: f32 = 1.55;
const BEND_DRAG: f32 = 4.0;
/// A line's square: its side, how near the pointer it shows and how near a press takes hold of it.
const SQUARE: f32 = 2.6;
const SQUARE_SHOWS: f32 = 10.0;
const SQUARE_HIT: f32 = 3.4;
/// The loop's brackets: their top and bottom, the arms there, how near a press takes hold of one.
const LOOP_Y: (f32, f32) = (1.0, 46.0);
const LOOP_ARMS: (f32, f32) = (4.0, 3.0);
const LOOP_HIT: f32 = 2.0;
/// The brackets' line, and the playhead's: as thick.
const LOOP_W: f32 = 1.0;
/// The picker: its size, where its left is from its cell's, its top, its keys.
const PICK_W: f32 = 160.0;
const PICK_H: f32 = 112.0;
const PICK_DX: f32 = 88.0;
const PICK_Y: f32 = 53.0;
const KEY_X: f32 = 28.0;
const KEY_DX: f32 = 16.0;
const KEY_Y: f32 = 6.0;
const KEY_DY: f32 = 21.0;
const KEY_W: f32 = 14.0;
const KEY_H: f32 = 15.0;
/// How long (seconds) a press on the zoomed steps is held, how near its place, until it marks the
/// points.
pub const HOLD: f64 = 0.4;
const STILL: f32 = 1.5;
/// How near the line a held press takes hold of it (panel pixels).
const LINE_HIT: f32 = 2.5;
/// How long what is marked is dark, and light, as it blinks.
pub(crate) const BLINK: f64 = 0.25;
/// A second click on a cell, a point or a line of the list this soon (seconds) is a double one.
const DOUBLE: f64 = 0.45;
/// How long a click's picker waits for a second click: a little more than a double click's
/// usual pace, which a slower one still zooms (shutting the picker).
const PICK_WAIT: f64 = 0.3;
/// The wheel's points for a row.
const WHEEL_ROW: f32 = 24.0;

const DARK: Color32 = Color32::from_rgb(0x30, 0x39, 0x45);
const LIGHT: Color32 = Color32::from_rgb(0x3b, 0x46, 0x56);
const LANE: Color32 = Color32::from_rgb(0x26, 0x2d, 0x37);
const LABEL: Color32 = Color32::from_rgb(0x1b, 0x1c, 0x1e);
const ICON: Color32 = Color32::from_rgb(0x2d, 0x35, 0x41);
const CHOSEN: Color32 = Color32::from_rgb(0x53, 0xd8, 0x6a);
const WHITE: Color32 = Color32::from_rgb(0xfb, 0xfb, 0xf8);
/// The loop's brackets with LOOP on and off.
const LOOP: [Color32; 2] = [
    Color32::from_rgb(0xff, 0xb0, 0x00),
    Color32::from_rgb(0x9a, 0xa7, 0xb8),
];
const THUMB: Color32 = Color32::from_rgb(0x5f, 0x68, 0x76);

/// A row's color: its header, and a machine's cells.
/// How much farther from a scrollbar a press still takes hold of it (panel pixels): a finger
/// is wider than the mouse's arrow (the web app on a touch screen).
fn reach() -> f32 {
    #[cfg(target_arch = "wasm32")]
    if crate::web::touch_active() {
        return 4.0;
    }
    0.0
}

/// How far a press may move and still be held still (panel pixels): a finger trembles more.
fn still() -> f32 {
    STILL + reach()
}

/// Where the bars' scrollbar begins (from the top) and the rows' (from the left): presses there
/// take hold of them.
fn bar_edges() -> (f32, f32) {
    (HBAR.1 - 1.5 - reach(), VBAR.0 - 0.5 - reach())
}

fn color(row: usize) -> Color32 {
    match row {
        0 | 1 => Color32::from_rgb(0xc9, 0xcb, 0xd1),
        2 => Color32::from_rgb(0xe2, 0x41, 0x3b),
        3 => Color32::from_rgb(0xf0, 0x8a, 0x24),
        4..8 => Color32::from_rgb(0x4d, 0x87, 0xd8),
        _ => Color32::from_rgb(0xcd, 0xb5, 0x4a),
    }
}

/// A pattern's name: A1..D8.
pub fn name(p: u8) -> String {
    format!("{}{}", char::from(b'A' + p / 8), p % 8 + 1)
}

/// A pattern's left or right end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Left,
    Right,
}

/// What a press on the grid does until its release.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grab {
    /// From a cell of a row: its value fills the cells up to the pointer's bar.
    Cells {
        row: usize,
        from: usize,
        to: usize,
        value: u8,
        /// A press without Shift on an empty cell or a pattern's middle: its drag does nothing.
        click: bool,
        /// The pattern's end it is from: the way the drag goes.
        end: Option<End>,
        /// With Shift, with Cmd (Ctrl): without a drag it chooses more cells.
        shift: bool,
        command: bool,
    },
    /// A press on the lane of a row without patterns, at a bar.
    Lane(usize, usize),
    /// The zoomed view: a Shift press on its steps, a press in its list (a line of it), on the
    /// list's scrollbar (where on the thumb).
    Steps,
    /// A new point of the chosen parameter, until the release: where it was pressed and when, and
    /// the place it is at.
    New {
        from: Pos2,
        then: f64,
        at: Pos2,
    },
    /// The right button, until it moves: where it was pressed.
    Right(Pos2),
    /// The rectangle that marks: its corners, and whether a press held drew it.
    Mark {
        from: Pos2,
        to: Pos2,
        held: bool,
    },
    /// The marked points: which of them the press is on, and where.
    Marked(usize, Pos2),
    /// The marked cells, where the press took hold of them.
    MarkedCells(Pos2),
    /// A point of the chosen parameter that moves with the pointer, and where on it.
    Point(usize, Vec2),
    /// The line to a point, bent by the pointer: the place it started at and its bend there.
    Bend(usize, f32, i8),
    /// A line's square: the line to which point, the tick it is at, where on it, and the place
    /// pressed.
    Square(usize, i32, Vec2, Pos2),
    List(usize),
    ListBar(f32),
    /// A row's icon, its name.
    Head(usize),
    Name(usize),
    /// A bracket of the loop (its end's), where on it and where pressed, and whether it moved.
    Loop {
        end: bool,
        on: f32,
        at: Pos2,
        moved: bool,
    },
    /// The bars' scrollbar, where on the thumb (panel pixels), and the rows'.
    Bars(f32),
    Rows(f32),
}

/// Points that are marked, of the lane `key` while it has these points; as a drag of them began.
#[derive(Clone, Debug, PartialEq)]
struct Marked {
    key: LaneKey,
    points: Vec<Point>,
    which: Vec<usize>,
    was: (Vec<Point>, Vec<usize>),
}

/// Cells that are marked, (row, bar), while the rows have these bars; as a drag of them began.
#[derive(Clone, Debug, PartialEq)]
struct CellMarks {
    cells: [Vec<u8>; 4],
    which: Vec<(usize, usize)>,
    was: ([Vec<u8>; 4], Vec<(usize, usize)>),
}

/// The arranger's view.
#[derive(Clone, Debug, Default)]
pub struct Arranger {
    /// The first row and bar shown.
    pub top: usize,
    pub left: usize,
    /// The cell whose picker is open, the first chosen one of its row, and the others' bars.
    pub pick: Option<(usize, usize)>,
    more: BTreeSet<usize>,
    /// The picker's left where it stays while its keys go on from bar to bar.
    pick_x: Option<f32>,
    grab: Option<Grab>,
    /// The grab is the right button's.
    right: bool,
    /// The points that are marked, and the cells.
    marked: Option<Marked>,
    cell_marks: Option<CellMarks>,
    /// The end of a pattern the pointer is at, or drags: its row and bar.
    pub arrow: Option<(usize, usize, End)>,
    /// SELECT MULTIPLE's first cell (row, bar), blinking until a press on another cell of its row
    /// (cell_menu.rs); whether it takes presses yet (not the one that chose it).
    select_from: Option<(usize, usize, bool)>,
    /// The cell (or a lane's bar) clicked last and when, for a double click.
    clicked: Option<(usize, usize, f64)>,
    /// Whether that click's picker is still to open: a double click's time after it, when no
    /// second click zoomed it.
    pick_soon: bool,
    /// The wheel's movement not shown yet: bars, rows.
    wheel: Vec2,
    /// The position the view followed last.
    position: i32,
    /// The zoomed view's first bar, while it shows.
    pub zoom: Option<usize>,
    /// The zoomed view's row, and the focus it has followed.
    pub lane: usize,
    lane_focus: usize,
    /// Each row's chosen parameter (its control) and its list's first line.
    chosen: [Option<String>; ROWS],
    list_top: [usize; ROWS],
    /// The point pressed last and when, and the line (an Option press), for a double click.
    clicked_point: Option<(usize, f64)>,
    clicked_line: Option<(usize, f64)>,
    /// The list's line clicked last (its row, its number) and when.
    clicked_param: Option<((usize, usize), f64)>,
}

impl App {
    /// The mode switch's places (this fork): 0 pattern, 1 song, 2 the arranger. The arranger's
    /// first opening on a song whose machines' tracks have nothing after its start empties its
    /// bars (they would hold the start's pattern to the last bar a song can have): a new song's,
    /// the app's start's, an autosaved or saved one never arranged, a ReBirth song made in
    /// pattern mode. A song with bars of its own keeps them.
    pub fn set_mode(&mut self, pos: u8) {
        let song = self.panel.transport.song_mode;
        if pos == 0 {
            self.panel.transport.start = None;
            if song {
                self.panel.set_switch("transport.mode", 0);
                self.start_values(false);
            }
            return;
        }
        if pos == 2
            && let Some(link) = &mut self.link
            && !link.arranged()
        {
            link.forward(&mut self.panel);
            let empty = link.untouched();
            let cells: &[u8] = if empty { &[EMPTY; ARRANGE_BARS] } else { &[] };
            for row in 0..4 {
                link.arrange(row, 0, cells);
            }
            self.undo_follow_cells();
        }
        if !song {
            // the song starts with the knobs' values, not with where an LFO has them now
            self.lfo_pause();
            self.panel.set_switch("transport.mode", 1);
            self.start_values(true);
        }
        self.panel.transport.arranger = pos == 2;
        self.panel.transport.start = None;
        if pos == 2 {
            self.arranger.pick = None;
            self.arranger.grab = None;
            self.arranger.zoom = None;
            self.show_position();
        }
    }

    /// Between the modes' settings and the song's start, where there are points (the others are
    /// the engine's): the song's become the panel's (`to_song`), or the panel's the song's.
    fn start_values(&mut self, to_song: bool) {
        let all: Vec<Param> = (0..ROWS)
            .flat_map(|r| params(r, &self.panel.slot_codes(), self.panel.comp_id))
            .collect();
        for par in all {
            let key = (par.device.id(), par.ctrl);
            let now = self.value_of(&par);
            let Some(link) = &mut self.link else {
                return;
            };
            let Some(lane) = link.lanes().get(&key) else {
                continue;
            };
            let start = value_at(&lane.under, 0);
            link.forward(&mut self.panel);
            if !to_song {
                // (an insert's knob: its key too)
                if let Some(knob) = par.id.strip_suffix("_wet") {
                    let p = crate::behavior::knob_from_engine(start.into());
                    self.panel.set_knob(knob, p);
                    link.forward(&mut self.panel);
                    continue;
                }
                link.send_value(&par.id, start);
                self.panel.adopt(&par.id, i32::from(start));
                self.lfo_around(&par.id, start);
            } else if link.set_start(key, now) {
                self.doc.modified = true;
            }
        }
    }

    /// A parameter's value on the panel.
    fn value_of(&self, par: &Param) -> u8 {
        // an insert's amount is its knob's
        let v = match par.id.strip_suffix("_wet") {
            Some(knob) => Some(crate::behavior::knob_send(self.panel.knob(knob)) as u8),
            None => self.panel.value(&par.id),
        };
        v.unwrap_or(par.min)
    }

    /// The arranger's view (its scroll, the cell its picker is for).
    pub fn arranger_view(&self) -> &Arranger {
        &self.arranger
    }

    /// The bars of machine row `row` (0..=3).
    pub fn cells(&self, row: usize) -> &[u8] {
        self.link.as_ref().map_or(&[], |l| l.cells(row))
    }

    /// Bars `bar..` of machine row `row` become `cells`, an edit of the song (Undo has it).
    pub fn arrange(&mut self, row: usize, bar: usize, cells: &[u8]) {
        let end = (bar + cells.len()).min(ARRANGE_BARS);
        let Some(link) = &mut self.link else {
            return;
        };
        if row >= 4 || bar >= end || link.cells(row)[bar..end] == cells[..end - bar] {
            return;
        }
        link.forward(&mut self.panel);
        link.arrange(row, bar, &cells[..end - bar]);
        self.undo.seen_cells(row, link.cells(row));
        self.undo.edited = true;
        self.doc.modified = true;
    }

    /// Where the cell of row `row` and bar `bar` is (panel pixels), while it is shown.
    pub fn cell_rect(&self, row: usize, bar: usize) -> Option<(f32, f32, f32, f32)> {
        let r = row.checked_sub(self.arranger.top)?;
        let b = bar.checked_sub(self.arranger.left)?;
        (r < SHOWN_ROWS && b < SHOWN_BARS).then(|| {
            let x = CELL_X + CELL_DX * b as f32;
            (x, ROW_Y + ROW_DY * r as f32, CELL_W, CELL_H)
        })
    }

    /// The picker while it is open (panel pixels).
    pub fn picker_rect(&self) -> Option<(f32, f32, f32, f32)> {
        let (_, bar) = self.arranger.pick.filter(|_| self.arranging())?;
        let x = CELL_X + CELL_DX * (bar as f32 - self.arranger.left as f32) - PICK_DX;
        let x = self.arranger.pick_x.unwrap_or(x);
        let (l, w) = (AREA.0, AREA.2);
        Some((x.clamp(l, l + w - PICK_W), PICK_Y, PICK_W, PICK_H))
    }

    /// The picker's key of pattern `p`, and its CLOSE.
    pub fn picker_key_rect(&self, p: u8) -> Option<(f32, f32, f32, f32)> {
        let (x, y, ..) = self.picker_rect()?;
        let (col, bank) = ((p % 8) as f32, (p / 8) as f32);
        let (kx, ky) = (x + KEY_X + KEY_DX * col, y + KEY_Y + KEY_DY * bank);
        Some((kx, ky, KEY_W, KEY_H))
    }

    /// The picker's Empty, which empties the marked cells, else the chosen ones (its word starts
    /// at the keys' left).
    pub fn picker_delete_rect(&self) -> Option<(f32, f32, f32, f32)> {
        let (x, y, ..) = self.picker_rect()?;
        Some((x + KEY_X, y + 93.0, 34.0, 15.0))
    }

    /// The chosen cells, one row's, while its picker is open: the row and the bars, in order.
    pub fn chosen_cells(&self) -> Option<(usize, Vec<usize>)> {
        let (row, bar) = self.arranger.pick?;
        let mut bars = self.arranger.more.clone();
        bars.insert(bar);
        Some((row, bars.into_iter().collect()))
    }

    /// Cell (`row`, `bar`) alone is the chosen one.
    fn choose_cell(&mut self, row: usize, bar: usize) {
        self.panel.focus = row;
        self.arranger.pick = Some((row, bar));
        self.arranger.pick_x = None;
        self.arranger.more.clear();
    }

    /// A key of the picker: its pattern in the chosen cells, the next bar's cell chosen.
    fn pick_key(&mut self, pattern: u8) {
        let (Some((row, bars)), Some((x, ..))) = (self.chosen_cells(), self.picker_rect()) else {
            return;
        };
        self.put_cells(row, &bars, pattern);
        let next = bars.last().map_or(0, |b| b + 1).min(ARRANGE_BARS - 1);
        self.choose_cell(row, next);
        self.arranger.pick_x = Some(x);
        // in view
        let most = next.saturating_sub(SHOWN_BARS - 1);
        self.arranger.left = self.arranger.left.clamp(most, next);
    }

    /// A Cmd click: the cell is one more of the chosen ones, or no more one of them (the last
    /// one's picker closes).
    fn choose_one_more(&mut self, row: usize, bar: usize) {
        match self.arranger.pick {
            Some((r, first)) if r == row => {
                let more = &mut self.arranger.more;
                if bar == first {
                    let next = more.first().copied();
                    self.arranger.pick = next.map(|b| (row, b));
                    if let Some(b) = next {
                        more.remove(&b);
                    }
                } else if !more.remove(&bar) {
                    more.insert(bar);
                }
            }
            _ => self.choose_cell(row, bar),
        }
    }

    /// A Shift click: the cells from the first chosen one to this one are the chosen ones.
    fn choose_to(&mut self, row: usize, bar: usize) {
        match self.arranger.pick {
            Some((r, first)) if r == row => {
                let more = first.min(bar)..=first.max(bar);
                self.arranger.more = more.filter(|&b| b != first).collect();
            }
            _ => self.choose_cell(row, bar),
        }
    }

    /// The chosen cells become `value`.
    fn put_chosen(&mut self, value: u8) {
        let Some((row, bars)) = self.chosen_cells() else {
            return;
        };
        self.put_cells(row, &bars, value);
    }

    pub fn picker_close_rect(&self) -> Option<(f32, f32, f32, f32)> {
        let (x, y, ..) = self.picker_rect()?;
        Some((x + 122.0, y + 93.0, 34.0, 15.0))
    }

    /// Whether the arranger shows.
    pub(crate) fn arranging(&self) -> bool {
        self.panel.transport.arranger && self.panel.transport.song_mode
    }

    /// Whether a panel point is on the arranger or its picker.
    pub(crate) fn on_arranger(&self, p: Pos2) -> bool {
        let on = |(x, y, w, h): (f32, f32, f32, f32)| {
            Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h)).contains(p)
        };
        let on = on(AREA) || self.picker_rect().is_some_and(on);
        (self.arranging() && on) || self.on_cell_menu(p) || self.on_notes(p)
    }

    /// SELECT MULTIPLE (cell_menu.rs): cell (`row`, `bar`) blinks, the first of the cells to
    /// choose; the picker closes.
    pub(crate) fn start_select(&mut self, row: usize, bar: usize) {
        self.arranger.pick = None;
        self.arranger.more.clear();
        self.arranger.select_from = Some((row, bar, false));
    }

    /// SELECT MULTIPLE stops (another menu opens).
    pub(crate) fn stop_select(&mut self) {
        self.arranger.select_from = None;
    }

    /// A press at `p` (`here`: on the arranger) while SELECT MULTIPLE waits: on a cell of its row
    /// the cells from the first to it are chosen and their menu opens; a scrollbar scrolls; any
    /// other press stops it.
    fn select_to(&mut self, p: Pos2, here: bool) {
        let Some((row, first, _)) = self.arranger.select_from else {
            return;
        };
        if here && let Some(grab @ (Grab::Bars(_) | Grab::Rows(_))) = self.grab_at(p, false, false)
        {
            self.arranger.grab = Some(grab);
            return;
        }
        self.arranger.select_from = None;
        match self.grid_cell(p).filter(|_| here) {
            Some((r, bar)) if r == row => {
                let bars = (first.min(bar)..=first.max(bar)).collect();
                self.open_multiple_menu(row, bars, bar, p);
            }
            _ => {}
        }
    }

    /// The first bar shown and how many are.
    fn shown(&self) -> (usize, usize) {
        match self.arranger.zoom {
            Some(bar) => (bar, ZOOM_BARS),
            None => (self.arranger.left, SHOWN_BARS),
        }
    }

    fn set_first(&mut self, bar: usize) {
        match &mut self.arranger.zoom {
            Some(z) => *z = bar,
            None => self.arranger.left = bar,
        }
    }

    /// Shows the zoomed view of `row` with bar `bar` in its middle (the song's first bar is
    /// its first).
    pub fn zoom(&mut self, row: usize, bar: usize) {
        self.arranger.pick = None;
        self.arranger.clicked = None;
        self.arranger.zoom = Some(
            bar.saturating_sub(ZOOM_BARS / 2)
                .min(ARRANGE_BARS - ZOOM_BARS),
        );
        self.choose_lane(row);
    }

    /// The patterns again, with the zoomed bar in view.
    pub fn unzoom(&mut self) {
        if let Some(bar) = self.arranger.zoom.take() {
            let left = self.arranger.left;
            if !(left..left + SHOWN_BARS).contains(&(bar + ZOOM_BARS / 2)) {
                self.arranger.left = bar.min(ARRANGE_BARS - SHOWN_BARS);
            }
        }
    }

    /// The zoomed view's row becomes `row`, a machine also the chosen one.
    fn choose_lane(&mut self, row: usize) {
        if row < 4 {
            self.panel.focus = row;
        }
        self.arranger.lane = row.min(ROWS - 1);
        self.arranger.lane_focus = self.panel.focus;
    }

    /// The parameters of row `row`.
    pub fn row_params(&self, row: usize) -> Vec<Param> {
        params(row, &self.panel.slot_codes(), self.panel.comp_id)
    }

    /// The zoomed row's parameters.
    pub fn lane_params(&self) -> Vec<Param> {
        self.row_params(self.arranger.lane)
    }

    /// The zoomed row's chosen parameter.
    pub fn lane_param(&self) -> Option<Param> {
        let id = self.arranger.chosen[self.arranger.lane].as_ref()?;
        self.lane_params().into_iter().find(|p| p.id == *id)
    }

    /// Chooses parameter `i` of the zoomed row's list.
    pub fn choose_param(&mut self, i: usize) {
        if let Some(p) = self.lane_params().into_iter().nth(i) {
            self.arranger.chosen[self.arranger.lane] = Some(p.id);
        }
    }

    /// Chooses the parameter control `c` of the panel moves, its row and its line of the list;
    /// nothing when a song cannot move it.
    pub(crate) fn choose_control(&mut self, c: &Ctl) {
        // the 303's and the drums' flag buttons have their knobs' names
        let kind = c.kind.as_str();
        let kinds = [
            "knob", "lfoknob", "fader", "hswitch", "vswitch", "toggle", "chanled", "radio",
            "repeat", "display",
        ];
        if !kinds.contains(&kind) {
            return;
        }
        let id = match kind {
            "repeat" => (c.id.strip_suffix("_up")).or(c.id.strip_suffix("_down")),
            // a DIST's kind's lamps
            "radio" => c.id.strip_suffix(|n: char| n.is_ascii_digit()),
            _ => None,
        };
        let id = id.unwrap_or(&c.id);
        // an insert's knob is its amount
        let is = |p: &Param| p.id == id || p.id.strip_suffix("_wet") == Some(id);
        let found = (0..ROWS).find_map(|row| {
            let i = params(row, &self.panel.slot_codes(), self.panel.comp_id)
                .iter()
                .position(is)?;
            Some((row, i))
        });
        if let Some((row, i)) = found {
            self.choose_lane(row);
            self.choose_param(i);
            let top = &mut self.arranger.list_top[row];
            *top = (*top).clamp((i + 1).saturating_sub(LIST_ROWS), i);
            self.arranger.clicked_param = None;
        }
    }

    /// A click on line `i` of the list chooses its parameter, a second one soon after takes away
    /// everything the song moves it to.
    fn click_param(&mut self, i: usize, now: f64) {
        let here = (self.arranger.lane, i);
        let last = self.arranger.clicked_param.take();
        self.choose_param(i);
        if last.is_some_and(|(at, t)| at == here && now - t < DOUBLE) {
            self.clear_param();
        } else {
            self.arranger.clicked_param = Some((here, now));
        }
    }

    /// Takes away the chosen parameter's automation, its points and what was recorded, in the
    /// whole song, an edit of it (Undo has it): it stays at its value at the song's start.
    pub fn clear_param(&mut self) {
        let (Some(key), Some(par)) = (self.lane_key(), self.lane_param()) else {
            return;
        };
        let Some(link) = &mut self.link else {
            return;
        };
        self.undo.drawing();
        link.forward(&mut self.panel);
        if let Some(start) = link.clear_lane(key) {
            self.lfo_around(&par.id, start);
            self.undo.edited = true;
            self.doc.modified = true;
        }
    }

    /// What the song moves the chosen parameter to.
    pub fn lane_curve(&self) -> Vec<(i32, u8)> {
        match (self.lane_param(), &self.link) {
            // an insert's amount is its knob's: 0 while its key is off
            (Some(p), Some(link)) if p.id.ends_with("_wet") => {
                let l = link.values((p.device.id(), p.ctrl), 0);
                if l.iter().all(|e| e.0 <= 0) {
                    Vec::new()
                } else {
                    l
                }
            }
            (Some(p), Some(link)) => curve(&link.loaded_tracks()[p.device as usize], p.ctrl),
            _ => Vec::new(),
        }
    }

    /// The chosen parameter's lane's key.
    fn lane_key(&self) -> Option<LaneKey> {
        self.lane_param().map(|p| (p.device.id(), p.ctrl))
    }

    /// Whether parameter `par` has automation (points): the list lights a green lamp by it.
    pub fn automated(&self, par: &Param) -> bool {
        let key = (par.device.id(), par.ctrl);
        self.link
            .as_ref()
            .and_then(|l| l.lanes().get(&key))
            .is_some_and(|l| !l.points.is_empty())
    }

    /// The chosen parameter's lane, if it has points.
    pub fn lane(&self) -> Option<&Lane> {
        self.link.as_ref()?.lanes().get(&self.lane_key()?)
    }

    /// The chosen parameter's points.
    pub fn points(&self) -> &[Point] {
        self.lane().map_or(&[], |l| &l.points)
    }

    /// The chosen parameter's points become `points`, an edit of the song (Undo has it).
    pub fn set_points(&mut self, points: &[Point]) {
        let (Some(key), Some(par)) = (self.lane_key(), self.lane_param()) else {
            return;
        };
        if points == self.points() {
            return;
        }
        let start = self.value_of(&par);
        let Some(link) = &mut self.link else {
            return;
        };
        link.forward(&mut self.panel);
        if link.set_points(key, points, start) {
            self.undo.edited = true;
            self.doc.modified = true;
        }
    }

    /// Where in the zoomed view a tick and a value of the chosen parameter are (panel pixels).
    pub fn point_at(&self, tick: i32, value: f32) -> Pos2 {
        let first = self.arranger.zoom.unwrap_or(0);
        let x = STEP_X + BAR_DX * (tick as f32 / BAR as f32 - first as f32);
        let (lo, hi) = (self.lane_param()).map_or((0, 127), |p| (p.min, p.max));
        let part = (value - f32::from(lo)) / f32::from(hi - lo).max(1.0);
        let y = LINE_Y.1 - (LINE_Y.1 - LINE_Y.0) * part.clamp(0.0, 1.0);
        Pos2::new(x, y)
    }

    /// The tick (a step's) and the value at a place of the zoomed view, inside it.
    fn place_at(&self, p: Pos2) -> (i32, u8) {
        let first = self.arranger.zoom.unwrap_or(0) as i32;
        let steps = ((p.x - STEP_X) / BAR_DX * 16.0).round() as i32;
        let tick = first * BAR + steps.clamp(0, 16 * ZOOM_BARS as i32 - 1) * STEP;
        let (lo, hi) = (self.lane_param()).map_or((0, 127), |p| (p.min, p.max));
        let part = ((LINE_Y.1 - p.y) / (LINE_Y.1 - LINE_Y.0)).clamp(0.0, 1.0);
        let value = f32::from(lo) + part * f32::from(hi - lo);
        (tick, value.round() as u8)
    }

    /// The point at a place of the zoomed view.
    fn point_under(&self, p: Pos2) -> Option<usize> {
        let from = |q: &Point| self.point_at(q.tick, f32::from(q.value)).distance(p);
        let (i, q) =
            (self.points().iter().enumerate()).min_by(|a, b| from(a.1).total_cmp(&from(b.1)))?;
        (from(q) <= POINT_HIT).then_some(i)
    }

    /// The squares of the lines that show: the point a line goes to, the square's tick (the
    /// middle of what shows of the line) and its place.
    pub fn squares(&self) -> Vec<(usize, i32, Pos2)> {
        let (Some(first), Some(lane), Some(par)) =
            (self.arranger.zoom, self.lane(), self.lane_param())
        else {
            return Vec::new();
        };
        if par.max - par.min == 1 {
            return Vec::new();
        }
        let view = (first as i32 * BAR, (first + ZOOM_BARS) as i32 * BAR);
        let mut out = Vec::new();
        let mut from = (0, value_at(&lane.under, 0));
        for (i, q) in lane.points.iter().enumerate() {
            let (t0, a) = std::mem::replace(&mut from, (q.tick, q.value));
            let (lo, hi) = (t0.max(view.0), q.tick.min(view.1));
            // a level line has nothing to bend
            if !matches!(q.shape, Shape::Line(_)) || a == q.value || hi - lo < 2 * STEP {
                continue;
            }
            let t = (lo + hi) / 2;
            out.push((i, t, self.point_at(t, lane.at(f64::from(t)) as f32)));
        }
        out
    }

    /// The square within `reach` of a place of the zoomed view.
    fn square_near(&self, p: Pos2, reach: f32) -> Option<(usize, i32, Pos2)> {
        let from = |q: &(usize, i32, Pos2)| q.2.distance(p);
        let near = self
            .squares()
            .into_iter()
            .min_by(|a, b| from(a).total_cmp(&from(b)))?;
        (from(&near) <= reach).then_some(near)
    }

    /// A press held still on the zoomed steps for [`HOLD`], from then on (before any move): on
    /// the line it takes hold of it (a drag bends it, its two points blink); elsewhere a drag
    /// draws the rectangle that marks points.
    fn hold_steps(&mut self, ctx: &egui::Context, now: f64) {
        if matches!(self.arranger.grab, Some(Grab::Bend(..))) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(BLINK / 2.0));
        }
        let Some(Grab::New { from, then, at }) = self.arranger.grab else {
            return;
        };
        // moved: it is a point
        if then == f64::MAX || at.distance(from) >= still() {
            return;
        }
        let left = then + HOLD - now;
        if left > 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
            return;
        }
        self.arranger.grab = Some(self.held(from, from));
    }

    /// What a press at `from` held still for [`HOLD`] becomes, with the pointer at `to`: the bend
    /// grab of the line there, else the rectangle that marks points.
    fn held(&self, from: Pos2, to: Pos2) -> Grab {
        match self.line_under(from) {
            Some((i, bend)) => Grab::Bend(i, from.y, bend),
            None => {
                let held = true;
                Grab::Mark { from, to, held }
            }
        }
    }

    /// The line of the chosen parameter at a panel point of the steps: the point it goes to and
    /// its bend. None for a switch (no line between) and past the last point.
    fn line_under(&self, p: Pos2) -> Option<(usize, i8)> {
        let par = self.lane_param()?;
        if par.max - par.min == 1 {
            return None;
        }
        let lane = self.lane()?;
        let x = (p.x - STEP_X) / BAR_DX + self.arranger.zoom? as f32;
        let tick = (x.max(0.0) * BAR as f32) as i32;
        let i = lane.next(tick)?;
        let y = self.point_at(tick, lane.at(f64::from(tick)) as f32).y;
        if (y - p.y).abs() > LINE_HIT + reach() {
            return None;
        }
        let bend = match lane.points[i].shape {
            Shape::Line(b) => b,
            _ => 0,
        };
        Some((i, bend))
    }

    /// The bend of the line to point `i` that has it nearest to the height `y` at `tick`.
    fn bend_to(&self, i: usize, tick: i32, y: f32) -> Option<i8> {
        let mut lane = self.lane()?.clone();
        lane.points.get(i)?;
        let mut best = (f32::MAX, 0);
        for bend in -BEND..=BEND {
            lane.points[i].shape = Shape::Line(bend);
            let at = self.point_at(tick, lane.at(f64::from(tick)) as f32).y;
            if (at - y).abs() < best.0 {
                best = ((at - y).abs(), bend);
            }
        }
        Some(best.1)
    }

    /// A press on the zoomed view's steps.
    fn press_steps(&mut self, p: Pos2, shift: bool, alt: bool, now: f64) -> Option<Grab> {
        if shift {
            return Some(Grab::Steps);
        }
        let par = self.lane_param()?;
        self.undo.drawing();
        let (last, line) = (
            self.arranger.clicked_point.take(),
            self.arranger.clicked_line.take(),
        );
        let again = |l: Option<(usize, f64)>, i| l.is_some_and(|(j, t)| j == i && now - t < DOUBLE);
        let mut points = self.points().to_vec();
        if alt {
            let x = (p.x - STEP_X) / BAR_DX + self.arranger.zoom.unwrap_or(0) as f32;
            let i = self.lane()?.next((x.max(0.0) * BAR as f32) as i32)?;
            if par.max - par.min == 1 {
                return None;
            }
            if again(line, i) {
                points[i].shape = Shape::Line(0);
                self.set_points(&points);
                return None;
            }
            self.arranger.clicked_line = Some((i, now));
            let bend = match points[i].shape {
                Shape::Line(b) => b,
                _ => 0,
            };
            return Some(Grab::Bend(i, p.y, bend));
        }
        if let Some(i) = self.point_under(p) {
            if again(last, i) {
                take(&mut points, i);
                self.set_points(&points);
                return None;
            }
            self.arranger.clicked_point = Some((i, now));
            let at = self.point_at(points[i].tick, f32::from(points[i].value));
            return Some(Grab::Point(i, at - p));
        }
        if let Some((i, tick, at)) = self.square_near(p, SQUARE_HIT) {
            if again(line, i) {
                points[i].shape = Shape::Line(0);
                self.set_points(&points);
                return None;
            }
            self.arranger.clicked_line = Some((i, now));
            return Some(Grab::Square(i, tick, at - p, p));
        }
        Some(Grab::New {
            from: p,
            then: now,
            at: p,
        })
    }

    /// Where line `n` (0..[`LIST_ROWS`]) of the zoomed view's list is (panel pixels).
    pub fn param_rect(&self, n: usize) -> (f32, f32, f32, f32) {
        let w = LIST_BAR_X - LIST.0 - 0.5;
        (LIST.0, LIST_Y + LIST_DY * n as f32, w, LIST_DY)
    }

    /// Where step `step` (0..16) of the zoomed view's bar `bar` (0..[`ZOOM_BARS`]) is.
    pub fn step_rect(&self, bar: usize, step: usize) -> (f32, f32, f32, f32) {
        let x = BAR_DX * bar as f32 + BEAT_DX * (step / 4) as f32 + STEP_DX * (step % 4) as f32;
        (STEP_X + x, ROW_Y, STEP_W, ROW_DY * SHOWN_ROWS as f32 - 1.0)
    }

    /// The list's first line and how far it scrolls.
    fn list_top(&self) -> (usize, usize) {
        let room = self.lane_params().len().saturating_sub(LIST_ROWS);
        (self.arranger.list_top[self.arranger.lane].min(room), room)
    }

    /// The first line the list shows.
    pub fn list_first(&self) -> usize {
        self.list_top().0
    }

    /// The list's scrollbar's thumb (top, height), if the list scrolls.
    fn list_thumb(&self) -> Option<(f32, f32)> {
        let (top, room) = self.list_top();
        let (y, all) = (LIST.1 + 1.0, LIST.3 - 2.0);
        let h = (all * LIST_ROWS as f32 / (LIST_ROWS + room) as f32).max(8.0);
        (room > 0).then(|| (y + (all - h) * top as f32 / room as f32, h))
    }

    /// The bars the grid can show: to the last bar with a pattern and a bit more.
    fn bars(&self) -> usize {
        let last = (0..4)
            .filter_map(|r| self.cells(r).iter().rposition(|&c| c != EMPTY))
            .max()
            .unwrap_or(0);
        // a song that was not made here plays on to its last bar
        let last = if last + 1 == ARRANGE_BARS { 0 } else { last };
        let now = (self.panel.transport.position / BAR).max(0) as usize;
        let (first, n) = self.shown();
        let first = first + n;
        (last.max(now).max(first) + 16).clamp(64, ARRANGE_BARS)
    }

    /// Scrolls the bars so that the position shows.
    fn show_position(&mut self) {
        let now = self.panel.transport.position;
        self.arranger.position = now;
        let bar = (now / BAR).max(0) as usize;
        let (left, n) = self.shown();
        if !(left..left + n).contains(&bar) {
            self.set_first(bar.min(ARRANGE_BARS - n));
        }
    }

    /// The view follows the position: a page on when it leaves the view it was in, and always
    /// when it was moved while stopped.
    fn follow_position(&mut self) {
        let t = &self.panel.transport;
        let was = (self.arranger.position / BAR).max(0) as usize;
        if t.position == self.arranger.position {
            return;
        }
        let (left, n) = self.shown();
        let shown = left..left + n;
        if (!t.playing || shown.contains(&was)) && self.arranger.grab.is_none() {
            self.show_position();
        }
        self.arranger.position = self.panel.transport.position;
    }

    /// The bars' scrollbar's thumb (panel pixels: left, width) and the bars it moves over.
    fn bars_thumb(&self) -> (f32, f32, usize) {
        let total = self.bars();
        let (left, n) = self.shown();
        let w = (HBAR.2 * n as f32 / total as f32).max(HTHUMB);
        let room = total - n;
        let x = HBAR.0 + (HBAR.2 - w) * (left as f32 / room.max(1) as f32).min(1.0);
        (x, w, room)
    }

    /// The rows' scrollbar's thumb (top, height).
    fn rows_thumb(&self) -> (f32, f32) {
        let h = VBAR.3 * SHOWN_ROWS as f32 / ROWS as f32;
        let room = (ROWS - SHOWN_ROWS) as f32;
        let y = VBAR.1 + (VBAR.3 - h) * self.arranger.top as f32 / room;
        (y, h)
    }

    /// The row and the bar at a panel point of the grid; past its edges the ones at them.
    fn cell_at(&self, p: Pos2) -> (usize, usize) {
        let r = ((p.y - ROW_Y + 0.5) / ROW_DY).clamp(0.0, SHOWN_ROWS as f32 - 0.01) as usize;
        let b = ((p.x - CELL_X + 0.5) / CELL_DX).clamp(0.0, SHOWN_BARS as f32 - 0.01) as usize;
        let bar = (self.arranger.left + b).min(ARRANGE_BARS - 1);
        (self.arranger.top + r, bar)
    }

    /// The arranger in the top bar, and its picker.
    pub(crate) fn arranger_ui(&mut self, ui: &mut Ui, view: &View, now: f64) {
        if self.browsing() || self.prompting() || self.error_open() {
            self.arranger.pick = None;
        }
        if self.browsing() || self.prompting() || self.error_open() {
            self.arranger.select_from = None;
        }
        if !self.arranging() {
            self.arranger.pick = None;
            self.arranger.grab = None;
            self.arranger.select_from = None;
            return;
        }
        self.follow_position();
        self.pick_when_due(ui, view, now);
        // the zoomed row is a machine chosen elsewhere; Escape shows the patterns again
        if self.arranger.zoom.is_some() {
            if self.arranger.lane_focus != self.panel.focus {
                self.choose_lane(self.panel.focus);
            }
            let free = !self.browsing()
                && !self.prompting()
                && !self.error_open()
                && self.generate_list.is_none()
                && self.cell_menu.is_none()
                && self.notes.is_none();
            let key = |k| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
            self.follow_marked();
            if self.arranger.marked.is_some() && self.arranger.grab.is_none() && free {
                if key(Key::Escape) {
                    self.arranger.marked = None;
                } else if key(Key::Delete) || key(Key::Backspace) {
                    self.take_marked();
                }
            }
            if free && key(Key::Escape) {
                self.unzoom();
            }
        }
        if self.arranger.zoom.is_none() {
            self.arranger.marked = None;
        } else {
            self.arranger.cell_marks = None;
        }
        self.follow_cell_marks();
        let free = !self.browsing()
            && !self.prompting()
            && !self.error_open()
            && self.cell_menu.is_none()
            && self.notes.is_none();
        if self.arranger.cell_marks.is_some() && self.arranger.grab.is_none() && free {
            let key = |k| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
            if key(Key::Escape) {
                self.arranger.cell_marks = None;
            } else if key(Key::Delete) || key(Key::Backspace) {
                self.take_cell_marks();
            }
        }
        // an open picker is the chosen machine's, at the same bar
        if let Some((row, bar)) = self.arranger.pick
            && row != self.panel.focus
        {
            self.choose_cell(self.panel.focus, bar);
        }
        if self.arranger.pick.is_none() {
            self.arranger.more.clear();
        }
        let area = view.rect(AREA.0, AREA.1, AREA.2, AREA.3);
        let r = ui.interact(
            area,
            egui::Id::unique("orb_arranger"),
            Sense::click_and_drag(),
        );
        if self.arranger.zoom.is_some()
            || self.arranger.select_from.is_some()
                && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.arranger.select_from = None;
        }
        self.arranger_input(ui, view, &r, now);
        self.hold_steps(ui.ctx(), now);
        self.arranger_wheel(ui, view, &r);
        // SELECT MULTIPLE's cell blinks; from the next frame on a press ends it
        if let Some((_, _, armed)) = &mut self.arranger.select_from {
            *armed = true;
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(BLINK / 2.0));
        }
        let grid = self.arranger.zoom.is_none() && r.hovered();
        let over = r.hover_pos().map(|p| view.to_panel(p));
        let over = over.filter(|p| grid && p.y < bar_edges().0 && self.bracket_near(*p).is_some());
        if over.is_some() || matches!(self.arranger.grab, Some(Grab::Loop { .. })) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        // a pattern's end: the arrow
        let m = ui.input(|i| i.modifiers);
        let at = r.hover_pos().map(|p| view.to_panel(p));
        self.arranger.arrow = self.arrow_at(at, m.shift, m.command || m.ctrl);
        self.paint_arranger(ui, view);
        if let Some(Grab::Mark { from, to, .. }) = self.arranger.grab {
            let rect = Rect::from_two_pos(from, to);
            let rect = view.rect(rect.min.x, rect.min.y, rect.width(), rect.height());
            paint_mark(&ui.painter().with_clip_rect(area), rect);
        }
        self.picker(ui, view);
    }

    /// The frame's button events one by one: a quick click (a trackpad's tap), or a whole
    /// double click, comes in one frame.
    fn arranger_input(&mut self, ui: &Ui, view: &View, r: &egui::Response, now: f64) {
        let (events, primary, secondary, at) = ui.input(|i| {
            (
                i.events.clone(),
                i.pointer.primary_down(),
                i.pointer.secondary_down(),
                i.pointer.latest_pos(),
            )
        });
        // not under a window or a menu
        let over = r.contains_pointer() || r.is_pointer_button_down_on();
        for e in events {
            match e {
                // the right button on the zoomed steps marks points
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Secondary,
                    pressed: true,
                    modifiers,
                } if over
                    && !modifiers.ctrl
                    && r.rect.contains(pos)
                    && self.arranger.grab.is_none()
                    && (self.on_steps(view.to_panel(pos))
                        || self.grid_cell(view.to_panel(pos)).is_some()) =>
                {
                    self.cell_menu = None;
                    self.arranger.grab = Some(Grab::Right(view.to_panel(pos)));
                    self.arranger.right = true;
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Secondary,
                    pressed: false,
                    ..
                } if self.arranger.right => {
                    self.move_grab(view.to_panel(pos), now);
                    self.release(now);
                    self.arranger.right = false;
                }
                // a Ctrl click of a Mac's mouse is its second button's
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Secondary,
                    pressed: true,
                    modifiers,
                } if modifiers.ctrl && over && r.rect.contains(pos) => {
                    if let Some(Grab::Cells { row, from, .. }) =
                        self.grab_at(view.to_panel(pos), false, true)
                    {
                        self.pick_now();
                        self.arranger.clicked = None;
                        self.choose_one_more(row, from);
                    }
                }
                // a right click on a cell: its menu (cell_menu.rs)
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Secondary,
                    pressed: true,
                    ..
                } if over && r.rect.contains(pos) => {
                    let p = view.to_panel(pos);
                    match self.grab_at(p, false, true) {
                        Some(Grab::Cells { row, from, .. }) => self.open_cell_menu(row, from, p),
                        _ => self.cell_menu = None,
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers,
                } => {
                    let p = view.to_panel(pos);
                    let here = over && r.rect.contains(pos);
                    let steps = here && self.on_steps(p);
                    if self.arranger.right {
                        // the right button's grab goes on
                    } else if !pressed {
                        self.move_grab(p, now);
                        self.release(now);
                    } else if self.arranger.select_from.is_some_and(|s| s.2) {
                        self.select_to(p, here);
                    } else if let Some(grab) = self.press_cell_marks(p, here) {
                        self.arranger.grab = grab;
                    } else if let Some(grab) = self.press_marked(p, steps) {
                        // a press beside them only unmarks them
                        if here {
                            self.arranger.grab = grab;
                        }
                    } else if here {
                        self.arranger.grab = if steps {
                            self.press_steps(p, modifiers.shift, modifiers.alt, now)
                        } else {
                            self.grab_at(p, modifiers.shift, modifiers.command || modifiers.ctrl)
                        };
                    }
                }
                egui::Event::PointerMoved(pos) => self.move_grab(view.to_panel(pos), now),
                _ => {}
            }
        }
        let down = if self.arranger.right {
            secondary
        } else {
            primary
        };
        if down {
            if let Some(p) = at {
                self.move_grab(view.to_panel(p), now);
            }
        } else {
            // a release the window did not see
            self.arranger.grab = None;
            self.arranger.right = false;
        }
        match self.arranger.grab {
            Some(Grab::New { then, .. }) => {
                let left = (then + HOLD - now).clamp(0.0, HOLD);
                let left = std::time::Duration::from_secs_f64(left + 0.005);
                ui.ctx().request_repaint_after(left);
            }
            Some(Grab::Mark { .. }) => ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair),
            Some(Grab::Marked(..) | Grab::MarkedCells(_)) => {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            _ => {}
        }
        if self.arranger.marked.is_some() || self.arranger.cell_marks.is_some() {
            let next = std::time::Duration::from_secs_f64(BLINK / 4.0);
            ui.ctx().request_repaint_after(next);
        }
    }

    /// Whether a place is on the zoomed view's steps.
    /// Whether a right press at the panel's point `p` does something in the arranger: on the
    /// zoomed steps or on the cells (the web app's long press, web.rs).
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn arranger_right_place(&self, p: Pos2) -> bool {
        self.arranging() && (self.on_steps(p) || self.grid_cell(p).is_some())
    }

    /// Whether a panel point is on the zoomed view's steps (the web app: a finger's long press
    /// there is the arranger's own hold, not the right button).
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn arranger_on_steps(&self, p: Pos2) -> bool {
        self.arranging() && self.on_steps(p)
    }

    fn on_steps(&self, p: Pos2) -> bool {
        self.arranger.zoom.is_some()
            && p.x >= LIST.0 + LIST.2
            && p.x < bar_edges().1
            && p.y < bar_edges().0
    }

    /// A press while points are marked: on one of them it takes hold of them all, beside them it
    /// unmarks them, on the steps (`steps`) nothing else. None: it is as any press.
    fn press_marked(&mut self, p: Pos2, steps: bool) -> Option<Option<Grab>> {
        let m = self.arranger.marked.as_mut()?;
        let point = |q: &Point| (q.tick, f32::from(q.value));
        let places: Vec<_> = m.which.iter().map(|&i| point(&m.points[i])).collect();
        m.was = (m.points.clone(), m.which.clone());
        let from = |&(t, v): &(i32, f32)| self.point_at(t, v).distance(p);
        let near = (places.iter().enumerate())
            .map(|(n, at)| (n, from(at)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        match near {
            Some((n, d)) if steps && d <= POINT_HIT => {
                self.undo.drawing();
                Some(Some(Grab::Marked(n, p)))
            }
            _ => {
                self.arranger.marked = None;
                steps.then_some(None)
            }
        }
    }

    /// The cell (row, bar) of any row at a place of the grid's cells, not zoomed.
    fn grid_cell(&self, p: Pos2) -> Option<(usize, usize)> {
        let (bottom, right) = bar_edges();
        let on = p.x >= CELL_X - 0.5 && p.x < right && p.y < bottom;
        (on && self.arranger.zoom.is_none()).then(|| self.cell_at(p))
    }

    /// The machine's cell (row, bar) at a place of the patterns' grid.
    fn machine_cell(&self, p: Pos2) -> Option<(usize, usize)> {
        if self.arranger.zoom.is_some() {
            return None;
        }
        match self.grab_cell(p, false, true)? {
            Grab::Cells { row, from, .. } if row < 4 => Some((row, from)),
            _ => None,
        }
    }

    /// Marks the patterns in a rectangle.
    fn mark_cells(&mut self, from: Pos2, to: Pos2) {
        let rect = Rect::from_two_pos(from, to);
        let mut which = Vec::new();
        let left = self.arranger.left;
        for row in (self.arranger.top..self.arranger.top + SHOWN_ROWS).filter(|&r| r < 4) {
            for bar in left..(left + SHOWN_BARS).min(ARRANGE_BARS) {
                let Some((x, y, w, h)) = self.cell_rect(row, bar) else {
                    continue;
                };
                let cell = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h));
                if self.cells(row).get(bar).is_some_and(|&c| c != EMPTY) && cell.intersects(rect) {
                    which.push((row, bar));
                }
            }
        }
        let cells = std::array::from_fn(|r| self.cells(r).to_vec());
        self.arranger.cell_marks = (!which.is_empty()).then(|| CellMarks {
            was: (cells.clone(), which.clone()),
            cells,
            which,
        });
    }

    /// The marked cells, (row, bar).
    pub fn marked_cells(&self) -> &[(usize, usize)] {
        self.arranger.cell_marks.as_ref().map_or(&[], |m| &m.which)
    }

    /// Cells that are no more the rows' (an undo, a recording) are not marked.
    fn follow_cell_marks(&mut self) {
        let same = |m: &CellMarks| (0..4).all(|r| m.cells[r] == self.cells(r));
        if self.arranger.cell_marks.as_ref().is_some_and(|m| !same(m)) {
            self.arranger.cell_marks = None;
        }
    }

    /// A press while cells are marked: on one of them it takes hold of them all, beside them in
    /// the grid it only unmarks them. None: it is as any press (they are unmarked).
    fn press_cell_marks(&mut self, p: Pos2, here: bool) -> Option<Option<Grab>> {
        self.arranger.cell_marks.as_ref()?;
        // the picker's Empty empties them
        let on = |(x, y, w, h): (f32, f32, f32, f32)| {
            Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h)).contains(p)
        };
        if self.picker_delete_rect().is_some_and(on) {
            return Some(None);
        }
        let at = self.machine_cell(p).filter(|_| here);
        let m = self.arranger.cell_marks.as_mut()?;
        if at.is_some_and(|at| m.which.contains(&at)) {
            m.was = (m.cells.clone(), m.which.clone());
            self.undo.drawing();
            return Some(Some(Grab::MarkedCells(p)));
        }
        self.arranger.cell_marks = None;
        let grid = here && self.arranger.zoom.is_none() && p.x >= CELL_X - 0.5 && p.y < HBAR.1;
        grid.then_some(None)
    }

    /// The marked cells moved from where the press took hold of them to `p`.
    fn move_cell_marks(&mut self, from: Pos2, p: Pos2) {
        let Some(m) = self.arranger.cell_marks.clone() else {
            return;
        };
        let (cells, which) = &m.was;
        let bars = which.iter().map(|w| w.1 as i32);
        let (lo, hi) = (bars.clone().min().unwrap_or(0), bars.max().unwrap_or(0));
        let last = ARRANGE_BARS as i32 - 1;
        let by = self.cell_at(p).1 as i32 - self.cell_at(from).1 as i32;
        let by = by.clamp(-lo, last - hi);
        let to = |bar: usize| (bar as i32 + by) as usize;
        let mut out = cells.clone();
        for &(row, bar) in which {
            out[row][bar] = EMPTY;
        }
        for &(row, bar) in which {
            out[row][to(bar)] = cells[row][bar];
        }
        for (row, out) in out.iter().enumerate() {
            let now = self.cells(row).to_vec();
            let differs = |i: &usize| now.get(*i) != out.get(*i);
            if let (Some(a), Some(b)) = (
                (0..out.len()).find(differs),
                (0..out.len()).rev().find(differs),
            ) {
                self.arrange(row, a, &out[a..=b]);
            }
        }
        let cells = std::array::from_fn(|r| self.cells(r).to_vec());
        if let Some(m) = &mut self.arranger.cell_marks {
            m.cells = cells;
            m.which = which.iter().map(|&(row, bar)| (row, to(bar))).collect();
        }
    }

    /// Empties the marked cells.
    fn take_cell_marks(&mut self) {
        let Some(m) = self.arranger.cell_marks.take() else {
            return;
        };
        self.undo.drawing();
        for row in 0..4 {
            let bars: Vec<usize> = m.which.iter().filter(|w| w.0 == row).map(|w| w.1).collect();
            self.put_cells(row, &bars, EMPTY);
        }
    }

    /// Whether a drag of marked cells goes on (one step of Undo, undo.rs).
    pub(crate) fn cells_drag(&self) -> bool {
        matches!(self.arranger.grab, Some(Grab::MarkedCells(_)))
    }

    /// Marks the points in a rectangle.
    fn mark(&mut self, from: Pos2, to: Pos2) {
        let rect = Rect::from_two_pos(from, to);
        let points = self.points().to_vec();
        let inside = |p: &Point| rect.contains(self.point_at(p.tick, f32::from(p.value)));
        let which: Vec<usize> = (0..points.len()).filter(|&i| inside(&points[i])).collect();
        self.arranger.marked = self
            .lane_key()
            .filter(|_| !which.is_empty())
            .map(|key| Marked {
                key,
                was: (points.clone(), which.clone()),
                points,
                which,
            });
    }

    /// Points that are no more the lane's (an undo, another parameter) are not marked.
    fn follow_marked(&mut self) {
        let key = self.lane_key();
        let is = |m: &Marked| Some(m.key) == key && m.points == self.points();
        if self.arranger.marked.as_ref().is_some_and(|m| !is(m)) {
            self.arranger.marked = None;
        }
    }

    /// Takes the marked points away.
    fn take_marked(&mut self) {
        let Some(m) = self.arranger.marked.take() else {
            return;
        };
        self.undo.drawing();
        let mut points = m.points;
        for &i in m.which.iter().rev() {
            take(&mut points, i);
        }
        self.set_points(&points);
    }

    /// The marked points (their numbers).
    pub fn marked_points(&self) -> &[usize] {
        self.arranger.marked.as_ref().map_or(&[], |m| &m.which)
    }

    /// Whether a press shows the new point it puts (only once it has moved).
    pub fn shows_new_point(&self) -> bool {
        self.new_lane().is_some()
    }

    /// The lane as it is with the new point that a press shows once moved, and which point that
    /// is.
    fn new_lane(&self) -> Option<(Lane, usize)> {
        // held still it is not drawn: it may become a marquee (put where let go)
        let Some(Grab::New { at, then, .. }) = self.arranger.grab else {
            return None;
        };
        if then != f64::MAX {
            return None;
        }
        let par = self.lane_param()?;
        let mut lane = self.lane().cloned().unwrap_or_else(|| {
            let mut under = self.lane_curve();
            if under.first().is_none_or(|e| e.0 > 0) {
                under.insert(0, (0, self.value_of(&par)));
            }
            Lane {
                points: Vec::new(),
                under,
            }
        });
        let (tick, value) = self.place_at(at);
        let i = put(&mut lane.points, tick, value, par.max - par.min == 1);
        Some((lane, i))
    }

    /// Puts the new point of a press where it is let go.
    fn put_new(&mut self, at: Pos2, now: f64) {
        let Some(par) = self.lane_param() else {
            return;
        };
        self.undo.drawing();
        let mut points = self.points().to_vec();
        let (tick, value) = self.place_at(at);
        let i = put(&mut points, tick, value, par.max - par.min == 1);
        self.set_points(&points);
        // a second click there takes it away again
        self.arranger.clicked_point = Some((i, now));
    }

    /// The pointer at `p` with the grab held.
    fn move_grab(&mut self, p: Pos2, now: f64) {
        match self.arranger.grab {
            Some(Grab::New { from, then, at }) => {
                let still = at.distance(from) < still() && p.distance(from) < still();
                self.arranger.grab = Some(if still && now - then >= HOLD {
                    self.held(from, p)
                } else {
                    // a hand that trembles draws no line
                    let at = if still { from } else { p };
                    // once moved it stays a point
                    let then = if still { then } else { f64::MAX };
                    Grab::New { from, then, at }
                });
            }
            Some(Grab::Right(from)) if p.distance(from) >= STILL => {
                let held = false;
                self.arranger.grab = Some(Grab::Mark { from, to: p, held });
            }
            Some(Grab::Mark { from, held, .. }) => {
                self.arranger.grab = Some(Grab::Mark { from, to: p, held });
            }
            Some(Grab::MarkedCells(from)) => self.move_cell_marks(from, p),
            Some(Grab::Marked(_, from)) => {
                let (Some(par), Some(m)) = (self.lane_param(), &self.arranger.marked) else {
                    return;
                };
                let (a, b) = (self.place_at(from), self.place_at(p));
                let by = (b.0 - a.0, i32::from(b.1) - i32::from(a.1));
                let range = (par.min, par.max);
                let (points, which) = shift_marked(&m.was.0, &m.was.1, by, range);
                self.set_points(&points);
                let points = self.points().to_vec();
                if let Some(m) = &mut self.arranger.marked {
                    (m.points, m.which) = (points, which);
                }
            }
            Some(Grab::Cells {
                row,
                from,
                value,
                click,
                end,
                shift,
                command,
                ..
            }) => {
                let at = self.cell_at(p).1;
                let to = match end {
                    _ if click => from,
                    Some(End::Left) => at.min(from),
                    Some(End::Right) => at.max(from),
                    None => at,
                };
                self.arranger.grab = Some(Grab::Cells {
                    row,
                    from,
                    to,
                    value,
                    click,
                    end,
                    shift,
                    command,
                });
            }
            Some(Grab::Point(i, on)) => {
                let (tick, value) = self.place_at(p + on);
                let mut points = self.points().to_vec();
                if i < points.len() {
                    shift(&mut points, i, tick, value);
                    if points != self.points() {
                        self.arranger.clicked_point = None;
                        self.set_points(&points);
                    }
                }
            }
            Some(Grab::Bend(i, y, from)) => {
                let mut points = self.points().to_vec();
                let bend = f32::from(from) + (y - p.y) * BEND_DRAG;
                let most = f32::from(BEND);
                let shape = Shape::Line(bend.clamp(-most, most).round() as i8);
                if (p.y - y).abs() >= 0.5 && i < points.len() && points[i].shape != shape {
                    points[i].shape = shape;
                    self.arranger.clicked_line = None;
                    self.set_points(&points);
                }
            }
            Some(Grab::Square(i, tick, on, from)) => {
                let mut points = self.points().to_vec();
                if (p.y - from.y).abs() >= 0.5
                    && let Some(bend) = self.bend_to(i, tick, p.y + on.y)
                    && points[i].shape != Shape::Line(bend)
                {
                    points[i].shape = Shape::Line(bend);
                    self.arranger.clicked_line = None;
                    self.set_points(&points);
                }
            }
            Some(Grab::Loop { end, on, at, moved }) if moved || (p.x - at.x).abs() >= 1.5 => {
                let moved = true;
                self.arranger.grab = Some(Grab::Loop { end, on, at, moved });
                // one step of Undo, however long it takes
                self.panel.held = Some("transport.loop_at".into());
                let bar = ((p.x + on - CELL_X + 0.5) / CELL_DX).round();
                let bar = bar.clamp(0.0, SHOWN_BARS as f32) as i32;
                self.panel.move_loop(end, self.arranger.left as i32 + bar);
            }
            Some(Grab::ListBar(on)) => {
                let (_, room) = self.list_top();
                if let Some((_, h)) = self.list_thumb() {
                    let y = (p.y - on - LIST.1 - 1.0) / (LIST.3 - 2.0 - h);
                    let top = (y.clamp(0.0, 1.0) * room as f32).round() as usize;
                    self.arranger.list_top[self.arranger.lane] = top;
                }
            }
            Some(Grab::Bars(on)) => {
                let (_, w, room) = self.bars_thumb();
                let x = (p.x - on - HBAR.0) / (HBAR.2 - w);
                self.set_first((x.clamp(0.0, 1.0) * room as f32).round() as usize);
            }
            Some(Grab::Rows(on)) => {
                let (_, h) = self.rows_thumb();
                let y = (p.y - on - VBAR.1) / (VBAR.3 - h);
                let room = (ROWS - SHOWN_ROWS) as f32;
                self.arranger.top = (y.clamp(0.0, 1.0) * room).round() as usize;
            }
            _ => {}
        }
    }

    /// The grab's end.
    fn release(&mut self, now: f64) {
        match self.arranger.grab.take() {
            Some(Grab::Cells {
                row,
                from,
                to,
                value,
                click,
                shift,
                command,
                ..
            }) => {
                if command {
                    self.pick_now();
                    self.arranger.clicked = None;
                    self.choose_one_more(row, from);
                } else if shift && from == to {
                    self.pick_now();
                    self.arranger.clicked = None;
                    self.choose_to(row, from);
                } else if from != to {
                    let (lo, hi) = (from.min(to), from.max(to));
                    self.arrange(row, lo, &vec![value; hi - lo + 1]);
                    // an open picker is then the cell's the drag repeated
                    self.panel.focus = row;
                    if !(value == EMPTY && !click) && self.arranger.pick.is_some() {
                        self.choose_cell(row, from);
                    }
                    self.arranger.clicked = None;
                } else {
                    self.click_cell(row, from, now);
                }
            }
            Some(Grab::Lane(row, bar)) if self.clicked_again(row, bar, now) => self.zoom(row, bar),
            Some(Grab::Lane(row, bar)) => {
                self.arranger.pick_soon = false;
                self.arranger.clicked = Some((row, bar, now));
            }
            Some(Grab::Steps) => self.unzoom(),
            Some(Grab::New { at, .. }) => self.put_new(at, now),
            // a slow click
            Some(Grab::Mark {
                from,
                to,
                held: true,
            }) if from.distance(to) < still() => self.put_new(from, now),
            Some(Grab::Mark { from, to, .. }) if self.arranger.zoom.is_some() => {
                self.mark(from, to)
            }
            Some(Grab::Mark { from, to, .. }) => self.mark_cells(from, to),
            Some(Grab::Right(_)) if self.arranger.zoom.is_some() => self.arranger.marked = None,
            // a right click on a cell: its menu (cell_menu.rs)
            Some(Grab::Right(at)) => {
                self.arranger.cell_marks = None;
                match self.machine_cell(at).or_else(|| self.grid_cell(at)) {
                    Some((row, bar)) => self.open_cell_menu(row, bar, at),
                    None => self.cell_menu = None,
                }
            }
            Some(Grab::List(n)) => self.click_param(n, now),
            Some(Grab::Head(row)) => self.click_head(row),
            Some(Grab::Name(row)) if row < 4 => self.panel.focus = row,
            // a click on a bracket is one on the cell under it
            Some(Grab::Loop { at, moved, .. }) if !moved && at.x >= CELL_X - 0.5 => {
                self.arranger.grab = self.grab_cell(at, false, false);
                self.release(now);
            }
            _ => {}
        }
    }

    /// A click on a row's icon zooms it: at the open picker's bar, else the position's (the first
    /// one shown when that is out of view). Zoomed, it shows that row, or the patterns again when
    /// it is the zoomed one.
    fn click_head(&mut self, row: usize) {
        if self.arranger.zoom.is_some() {
            if row == self.arranger.lane {
                self.unzoom();
            } else {
                self.choose_lane(row);
            }
            return;
        }
        let left = self.arranger.left;
        let now = (self.panel.transport.position / BAR).max(0) as usize;
        let bar = match self.arranger.pick {
            Some((_, bar)) => bar,
            None if (left..left + SHOWN_BARS).contains(&now) => now.min(ARRANGE_BARS - 1),
            None => left,
        };
        self.zoom(row, bar);
    }

    /// What a press at `p` takes hold of.
    fn grab_at(&self, p: Pos2, shift: bool, command: bool) -> Option<Grab> {
        let (bottom, right) = bar_edges();
        if p.y >= bottom {
            let (x, w, _) = self.bars_thumb();
            let on = if (x..x + w).contains(&p.x) {
                p.x - x
            } else {
                w / 2.0
            };
            return Some(Grab::Bars(on));
        }
        if p.x >= right {
            let (y, h) = self.rows_thumb();
            let on = if (y..y + h).contains(&p.y) {
                p.y - y
            } else {
                h / 2.0
            };
            return Some(Grab::Rows(on));
        }
        if p.x < HEAD_X + HEAD_W + 0.5 {
            return Some(Grab::Head(self.cell_at(p).0));
        }
        if self.arranger.zoom.is_some() {
            if p.x >= LIST_BAR_X - reach() {
                let (y, h) = self.list_thumb()?;
                let on = if (y..y + h).contains(&p.y) {
                    p.y - y
                } else {
                    h / 2.0
                };
                return Some(Grab::ListBar(on));
            }
            let n = ((p.y - LIST_Y) / LIST_DY).floor();
            return (0.0..LIST_ROWS as f32)
                .contains(&n)
                .then(|| Grab::List(self.list_top().0 + n as usize));
        }
        if !shift
            && !command
            && let Some(end) = self.bracket_near(p)
        {
            let on = self.bracket_x(end)? - p.x;
            let (at, moved) = (p, false);
            return Some(Grab::Loop { end, on, at, moved });
        }
        if p.x < CELL_X - 0.5 {
            return Some(Grab::Name(self.cell_at(p).0));
        }
        self.grab_cell(p, shift, command)
    }

    /// What a press at `p` on the grid's cells takes hold of.
    fn grab_cell(&self, p: Pos2, shift: bool, command: bool) -> Option<Grab> {
        let (row, bar) = self.cell_at(p);
        if row >= 4 {
            return (!shift && !command).then_some(Grab::Lane(row, bar));
        }
        let held = *self.cells(row).get(bar)?;
        let value = if shift { EMPTY } else { held };
        let end = (!shift && !command).then(|| self.end_at(p)).flatten();
        Some(Grab::Cells {
            row,
            from: bar,
            to: bar,
            value,
            click: command || (!shift && end.is_none()),
            end,
            shift,
            command,
        })
    }

    /// The end of a pattern that is at `p` of the grid, of a run's cells the first's left and the
    /// last's right one.
    fn end_at(&self, p: Pos2) -> Option<End> {
        let (row, bar) = self.cell_at(p);
        let cells = self.cells(row);
        let held = *cells.get(bar).filter(|c| **c != EMPTY)?;
        let same = |b: Option<usize>| b.and_then(|b| cells.get(b)) == Some(&held);
        let x = p.x - CELL_X - CELL_DX * (bar - self.arranger.left) as f32;
        if x < END_HIT && !same(bar.checked_sub(1)) {
            return Some(End::Left);
        }
        (x >= CELL_W - END_HIT && !same(Some(bar + 1))).then_some(End::Right)
    }

    /// The end of a pattern the pointer is at (`p`, over the grid), or drags.
    fn arrow_at(&self, p: Option<Pos2>, shift: bool, command: bool) -> Option<(usize, usize, End)> {
        let (row, bar, end) = match self.arranger.grab {
            Some(Grab::Cells { row, to, end, .. }) => (row, to, end?),
            Some(_) => return None,
            None => {
                let at = p.filter(|_| self.arranger.zoom.is_none())?;
                match self.grab_at(at, shift, command)? {
                    Grab::Cells { row, to, end, .. } => (row, to, end?),
                    _ => return None,
                }
            }
        };
        Some((row, bar, end))
    }

    /// Whether the song moves something of row `row`'s (its lamp): a parameter of its list has
    /// points, or changes that were recorded.
    pub fn row_moves(&self, row: usize) -> bool {
        let Some(link) = &self.link else {
            return false;
        };
        let keys: Vec<(usize, LaneKey)> = self
            .row_params(row)
            .iter()
            .map(|p| (p.device as usize, (p.device.id(), p.ctrl)))
            .collect();
        let pointed = |k: &LaneKey| link.lanes().get(k).is_some_and(|l| !l.points.is_empty());
        if keys.iter().any(|(_, k)| pointed(k)) {
            return true;
        }
        let mut tracks = link.loaded_tracks().iter().enumerate();
        tracks.any(|(d, events)| {
            let mut own = [false; 256];
            for (_, k) in keys.iter().filter(|(i, _)| *i == d) {
                own[k.1 as usize] = true;
            }
            events.iter().any(|e| e.tick > 0 && own[e.ctrl as usize])
        })
    }

    /// The bar the loop starts at or (`end`) ends before.
    fn loop_bar(&self, end: bool) -> i32 {
        let t = &self.panel.transport;
        (if end { t.loop_end } else { t.loop_start }) / BAR
    }

    /// Where a bracket of the loop is in the grid or the zoomed view, while it shows.
    pub fn bracket_x(&self, end: bool) -> Option<f32> {
        let (first, n) = self.shown();
        let bar = self.loop_bar(end) - first as i32;
        let (lo, hi) = (i32::from(end), n as i32 - i32::from(!end));
        (lo..=hi)
            .contains(&bar)
            .then_some(match self.arranger.zoom {
                Some(_) => STEP_X - 0.5 + BAR_DX * bar as f32,
                None => CELL_X - 0.5 + CELL_DX * bar as f32,
            })
    }

    /// The bracket (is it the end's?) a press at `p` of the grid takes hold of.
    fn bracket_near(&self, p: Pos2) -> Option<bool> {
        let near = |end: &bool| {
            self.bracket_x(*end)
                .is_some_and(|x| (p.x - x).abs() <= LOOP_HIT)
        };
        [true, false].into_iter().find(near)
    }

    /// The on switch of an effects slot's effect; none for the master.
    fn lane_switch(&self, row: usize) -> Option<String> {
        let slot = row.checked_sub(4)?;
        let (kind, second) = crate::automation::slot_effect(&self.panel.slot_codes(), slot)?;
        Some(format!("{kind}{}.on", if second { "_b" } else { "" }))
    }

    /// Whether a row is on: its channel plays, its effect is on.
    pub fn row_on(&self, row: usize) -> bool {
        if row < 4 {
            return self.panel.channel_active(row);
        }
        self.lane_switch(row)
            .is_none_or(|id| self.panel.toggle_on(&id))
    }

    /// Where row `row`'s icon is (panel pixels), while it is shown.
    pub fn head_rect(&self, row: usize) -> Option<(f32, f32, f32, f32)> {
        let r = row.checked_sub(self.arranger.top)?;
        (r < SHOWN_ROWS).then_some((HEAD_X, ROW_Y + ROW_DY * r as f32, HEAD_W, CELL_H))
    }

    /// Whether the cell (or the lane's bar) was clicked just before: a double click.
    fn clicked_again(&self, row: usize, bar: usize, now: f64) -> bool {
        (self.arranger.clicked).is_some_and(|(r, b, t)| (r, b) == (row, bar) && now - t < DOUBLE)
    }

    /// A click on a cell opens its picker when no second one comes soon (`PICK_WAIT`), at once
    /// when a picker is open already; a second one soon after zooms it. The song plays from the
    /// cell's bar at once.
    fn click_cell(&mut self, row: usize, bar: usize, now: f64) {
        if self.clicked_again(row, bar, now) {
            self.arranger.pick_soon = false;
            self.zoom(row, bar);
        } else {
            self.panel.start_at(bar);
            self.arranger.clicked = Some((row, bar, now));
            self.arranger.pick_soon = true;
            if self.arranger.pick.is_some() {
                self.pick_now();
            }
        }
    }

    /// The picker of the cell clicked last at once, if it is still to open (a Command or Shift
    /// click, which chooses more cells with it, comes before its time).
    pub(crate) fn pick_now(&mut self) {
        if std::mem::take(&mut self.arranger.pick_soon)
            && let Some((row, bar, _)) = self.arranger.clicked
            && self.arranger.zoom.is_none()
        {
            self.choose_cell(row, bar);
        }
    }

    /// The picker of the cell clicked last, once no second click can come; a click elsewhere
    /// in the meantime (which forgets the click) leaves it shut.
    fn pick_when_due(&mut self, ui: &Ui, view: &View, now: f64) {
        if !self.arranger.pick_soon {
            return;
        }
        // a press under the top bar, as it shuts an open picker
        let pressed = ui.input(|i| i.pointer.press_origin().filter(|_| i.pointer.any_pressed()));
        if pressed.is_some_and(|p| view.to_panel(p).y >= AREA.1 + AREA.3 + 1.0) {
            self.arranger.pick_soon = false;
            return;
        }
        match self.arranger.clicked {
            Some((row, bar, t)) if now - t >= PICK_WAIT => {
                self.arranger.pick_soon = false;
                if self.arranger.zoom.is_none() {
                    self.choose_cell(row, bar);
                }
            }
            Some((.., t)) => {
                let wait = PICK_WAIT - (now - t);
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(wait));
            }
            None => self.arranger.pick_soon = false,
        }
    }

    fn arranger_wheel(&mut self, ui: &Ui, view: &View, r: &egui::Response) {
        if !r.hovered() {
            self.arranger.wheel = Vec2::ZERO;
            return;
        }
        // two fingers move the rows and the bars with them, at once (not smoothed: their scroll
        // ends with their release, where the pointer leaves)
        #[cfg(target_arch = "wasm32")]
        let fingers = self.web.fingers;
        #[cfg(not(target_arch = "wasm32"))]
        let fingers = false;
        let d = ui.input(|i| {
            if !fingers {
                return i.smooth_scroll_delta();
            }
            let wheel = |e: &egui::Event| match e {
                egui::Event::MouseWheel { delta, .. } => Some(*delta),
                _ => None,
            };
            i.raw
                .events
                .iter()
                .filter_map(wheel)
                .fold(Vec2::ZERO, |a, b| a + b)
        });
        let room = self.bars_thumb().2 as i32;
        let (first, _) = self.shown();
        // over the zoomed view's list the wheel scrolls the list
        let over = ui
            .input(|i| i.pointer.latest_pos())
            .map(|p| view.to_panel(p));
        let list = self.arranger.zoom.is_some()
            && over.is_some_and(|p| (LIST.0..LIST.0 + LIST.2).contains(&p.x));
        let (line, lines) = self.list_top();
        let lane = self.arranger.lane;
        let a = &mut self.arranger;
        let row = match (fingers, list) {
            (false, _) => WHEEL_ROW,
            (true, false) => ROW_DY * view.scale,
            (true, true) => LIST_DY * view.scale,
        };
        a.wheel -= d / Vec2::new(r.rect.width() * CELL_DX / AREA.2, row);
        let (dx, dy) = (a.wheel.x.trunc(), a.wheel.y.trunc());
        a.wheel -= Vec2::new(dx, dy);
        if dx != 0.0 {
            let bar = (first as i32 + dx as i32).clamp(0, room) as usize;
            match &mut a.zoom {
                Some(z) => *z = bar,
                None => a.left = bar,
            }
        }
        if dy != 0.0 && list {
            let to = line as i32 + dy as i32;
            a.list_top[lane] = to.clamp(0, lines as i32) as usize;
        } else if dy != 0.0 {
            let top = a.top as i32 + dy as i32;
            a.top = top.clamp(0, (ROWS - SHOWN_ROWS) as i32) as usize;
        }
    }

    fn paint_arranger(&self, ui: &Ui, view: &View) {
        let p = ui.painter();
        let k = view.scale;
        p.rect_filled(view.rect(AREA.0, AREA.1, AREA.2, AREA.3), 0.0, BG);
        let round = |px: f32| CornerRadius::same((px * k).round() as u8);
        // the top bar ends at the arranger, its corners round
        p.rect_filled(view.rect(AREA.0 - 4.0, AREA.1, 5.0, AREA.3), 0.0, BG);
        let edge = CornerRadius {
            nw: 0,
            sw: 0,
            ..round(3.0)
        };
        p.rect_filled(view.rect(AREA.0 - 8.0, AREA.1, 8.0, AREA.3), edge, LIGHT);
        for row in self.arranger.top..self.arranger.top + SHOWN_ROWS {
            let y = ROW_Y + ROW_DY * (row - self.arranger.top) as f32;
            let on = self.row_on(row);
            // a row that is off: its colors sunk into the background
            let fade = |c: Color32| if on { c } else { c.lerp_to_gamma(BG, 0.65) };
            let head = view.rect(HEAD_X, y, HEAD_W, CELL_H);
            let zoomed = self.arranger.zoom.is_some();
            let chosen = zoomed && row == self.arranger.lane;
            let fill = if chosen { CHOSEN } else { fade(color(row)) };
            p.rect_filled(head, round(2.0), fill);
            paint_icon(ui, view, y, if chosen { WHITE } else { ICON });
            if zoomed {
                continue;
            }
            if self.row_moves(row) {
                let at = view.rect(LAMP_X, y, 0.0, CELL_H).center();
                p.circle_filled(at, LAMP_R * k, CHOSEN);
            }
            let at = view.rect(NAME_X, y, 0.0, CELL_H).center();
            let name_of = match row {
                0 | 1 => format!("303 {}", row + 1),
                2 => "808".into(),
                3 => "909".into(),
                _ => self.lane_name(row),
            };
            let ink = fade(color(row));
            paint_word(ui, at, Align2::CENTER_CENTER, &name_of, 5.0, ink, k);
            if row >= 4 {
                let w = CELL_DX * SHOWN_BARS as f32 - 1.0;
                p.rect_filled(view.rect(CELL_X, y, w, CELL_H), round(2.0), LANE);
                continue;
            }
            let cells = self.cells(row);
            // a bar's pattern, as a drag would leave it
            let cell_of = |bar: usize| match self.arranger.grab {
                Some(Grab::Cells {
                    row: r,
                    from,
                    to,
                    value,
                    ..
                }) if r == row && (from.min(to)..=from.max(to)).contains(&bar) => value,
                _ => cells.get(bar).copied().unwrap_or(EMPTY),
            };
            for bar in self.arranger.left..(self.arranger.left + SHOWN_BARS).min(ARRANGE_BARS) {
                let x = CELL_X + CELL_DX * (bar - self.arranger.left) as f32;
                let rect = view.rect(x, y, CELL_W, CELL_H);
                let cell = cell_of(bar);
                if cell == EMPTY {
                    let fill = if bar / 4 % 2 == 0 { DARK } else { LIGHT };
                    p.rect_filled(rect, round(2.0), fill);
                    let n = (bar + 1).to_string();
                    paint_word(
                        ui,
                        rect.center(),
                        Align2::CENTER_CENTER,
                        &n,
                        5.0,
                        INK_DIM,
                        k,
                    );
                } else {
                    p.rect_filled(rect, round(2.0), fade(color(row)));
                    // joined to the one before it when that is the same one
                    if bar > self.arranger.left && cell_of(bar - 1) == cell {
                        let link = view.rect(x - 1.1, y + 2.0, 1.2, 6.0);
                        p.rect_filled(link, 0.0, fade(color(row)));
                    } else {
                        let n = name(cell);
                        paint_word(ui, rect.center(), Align2::CENTER_CENTER, &n, 5.4, LABEL, k);
                    }
                }
                if let Some((_, _, end)) =
                    (self.arranger.arrow).filter(|a| (a.0, a.1) == (row, bar))
                {
                    let (tip, long, high) = ARROW;
                    let (tip, base) = match end {
                        End::Left => (x + tip, x + tip + long),
                        End::Right => (x + CELL_W - tip, x + CELL_W - tip - long),
                    };
                    let mid = y + CELL_H / 2.0;
                    let t = [
                        (tip, mid),
                        (base, mid - high / 2.0),
                        (base, mid + high / 2.0),
                    ];
                    let t = t.map(|(x, y)| view.rect(x, y, 0.0, 0.0).min).to_vec();
                    p.add(egui::Shape::convex_polygon(t, LABEL, Stroke::NONE));
                }
                if self.marked_cells().contains(&(row, bar)) {
                    let dark = self.blink_time % (2.0 * BLINK) < BLINK;
                    let color = if dark { WHITE } else { CHOSEN };
                    let stroke = Stroke::new((1.3 * k).max(1.5), color);
                    p.rect_stroke(rect, round(2.0), stroke, egui::StrokeKind::Inside);
                    continue;
                }
                if self
                    .arranger
                    .select_from
                    .is_some_and(|(r, b, _)| (r, b) == (row, bar))
                {
                    if self.blink_time % (2.0 * BLINK) >= BLINK {
                        let stroke = Stroke::new((1.0 * k).max(1.2), CHOSEN);
                        p.rect_stroke(rect, round(2.0), stroke, egui::StrokeKind::Inside);
                    }
                    continue;
                }
                let pick = self.arranger.pick;
                let menu = self.cell_menu();
                if pick == Some((row, bar))
                    || menu.is_some_and(|m| m.row == row && m.bars.contains(&bar))
                    || (pick.is_some_and(|p| p.0 == row) && self.arranger.more.contains(&bar))
                {
                    let stroke = Stroke::new((0.8 * k).max(1.0), CHOSEN);
                    p.rect_stroke(rect, round(2.0), stroke, egui::StrokeKind::Inside);
                }
            }
        }
        if let Some(first) = self.arranger.zoom {
            self.paint_zoom(ui, view, first);
        }
        let color = LOOP[usize::from(!self.panel.transport.looping)];
        for end in [false, true] {
            let Some(x) = self.bracket_x(end) else {
                continue;
            };
            let arm = |len: f32| x + if end { -len } else { len };
            let line = [
                (arm(LOOP_ARMS.0), LOOP_Y.0),
                (x, LOOP_Y.0),
                (x, LOOP_Y.1),
                (arm(LOOP_ARMS.1), LOOP_Y.1),
            ];
            let line = line.map(|(x, y)| view.rect(x, y, 0.0, 0.0).min);
            // as thick as the playhead's line
            p.line(line.to_vec(), Stroke::new(LOOP_W * k, color));
        }
        let (x, w, _) = self.bars_thumb();
        p.rect_filled(view.rect(x, HBAR.1, w, HBAR.3), round(1.0), THUMB);
        let (y, h) = self.rows_thumb();
        p.rect_filled(view.rect(VBAR.0, y, VBAR.2, h), round(0.5), THUMB);
        // the playhead: the song's position
        let (left, n) = self.shown();
        let t = self.panel.transport.position as f32 / BAR as f32 - left as f32;
        if (0.0..n as f32).contains(&t) {
            let x = match self.arranger.zoom {
                Some(_) => STEP_X - 0.5 + BAR_DX * t,
                None => CELL_X - 0.5 + CELL_DX * t,
            };
            p.rect_filled(view.rect(x - LOOP_W / 2.0, 1.0, LOOP_W, 45.5), 0.0, WHITE);
        }
    }

    /// The zoomed view from bar `first`: the list, the steps and the chosen parameter's line.
    fn paint_zoom(&self, ui: &Ui, view: &View, first: usize) {
        let p = ui.painter();
        let k = view.scale;
        let round = |px: f32| CornerRadius::same((px * k).round() as u8);
        p.rect_filled(
            view.rect(LIST.0, LIST.1, LIST.2, LIST.3),
            round(3.0),
            Color32::BLACK,
        );
        let list = self.lane_params();
        let chosen = self.lane_param();
        let (top, _) = self.list_top();
        let word = |n: usize, text: &str, color: Color32| {
            let (x, y, _, h) = self.param_rect(n);
            let at = view.rect(x + 1.8, y, 0.0, h).left_center();
            paint_word(ui, at, Align2::LEFT_CENTER, text, 4.2, color, k);
        };
        for (n, par) in list.iter().skip(top).take(LIST_ROWS).enumerate() {
            let is = chosen.as_ref() == Some(par);
            word(n, &par.label, if is { CHOSEN } else { WHITE });
            // automated: a green lamp at the right, left of the scrollbar, one under another
            if self.automated(par) {
                let (_, y, _, h) = self.param_rect(n);
                let at = view.rect(AUTO_LAMP_X, y + h / 2.0, 0.0, 0.0).min;
                p.circle_filled(at, AUTO_LAMP_R * k, crate::generate::GREEN);
            }
        }
        if list.is_empty() {
            word(3, "NOTHING", INK_DIM);
            word(4, "TO MOVE", INK_DIM);
        }
        if let Some((y, h)) = self.list_thumb() {
            p.rect_filled(view.rect(LIST_BAR_X, y, 2.0, h), round(1.0), THUMB);
        }
        for bar in 0..ZOOM_BARS {
            let fill = if (first + bar).is_multiple_of(2) {
                DARK
            } else {
                LIGHT
            };
            for step in 0..16 {
                let (x, ..) = self.step_rect(bar, step);
                for row in 0..SHOWN_ROWS {
                    let y = ROW_Y + ROW_DY * row as f32;
                    p.rect_filled(view.rect(x, y, STEP_W, CELL_H), round(1.5), fill);
                }
            }
            // the bar's number at its start
            let (x, ..) = self.step_rect(bar, 0);
            let at = view.rect(x + 1.0, ROW_Y, 0.0, CELL_H);
            let n = (first + bar + 1).to_string();
            paint_word(ui, at.center(), Align2::LEFT_CENTER, &n, 5.0, INK_DIM, k);
        }
        let Some(par) = chosen else { return };
        let x_of = |tick: i32| self.point_at(tick, 0.0).x;
        let y_of = |v: u8| self.point_at(0, f32::from(v)).y;
        let (lo, hi) = (first as i32 * BAR, (first + ZOOM_BARS) as i32 * BAR);
        let at = |q: Pos2| view.rect(q.x, q.y, 0.0, 0.0).min;
        let stroke = Stroke::new((0.6 * k).max(1.0), CHOSEN);
        let new = self.new_lane();
        if let Some(lane) = new.as_ref().map(|(l, _)| l).or(self.lane()) {
            let dark = ui.input(|i| i.time) % (2.0 * BLINK) < BLINK;
            let mut line: Vec<Pos2> = Vec::new();
            let mut was = 0.0;
            for t in (lo..hi).step_by(6) {
                let v = lane.at(f64::from(t)) as f32;
                // a value that stays until here, then is another one
                let to = lane.next(t - 1).map(|i| lane.points[i].shape);
                if !line.is_empty() && v != was && !matches!(to, Some(Shape::Line(_))) {
                    line.push(at(self.point_at(t, was)));
                }
                // two points at a place: the line goes to the first one, and from there to the
                // other
                if let [first, _, ..] = lane.points_at(t) {
                    line.push(at(self.point_at(t, f32::from(first.value))));
                }
                line.push(at(self.point_at(t, v)));
                was = v;
            }
            line.push(at(self.point_at(hi - 6, was)));
            p.line(line, stroke);
            for (i, q) in lane.points.iter().enumerate() {
                if !(lo..hi).contains(&q.tick) {
                    continue;
                }
                let c = self.point_at(q.tick, f32::from(q.value));
                let is_new = new.as_ref().is_some_and(|&(_, j)| j == i);
                let marked = self.marked_points().iter().position(|&j| j == i);
                // the line held to bend it: its two points blink, as marked ones
                let bent =
                    matches!(self.arranger.grab, Some(Grab::Bend(j, ..)) if j == i || j == i + 1);
                let (r, color) = match marked {
                    Some(_) if dark => (POINT_R * 1.25, WHITE),
                    Some(_) => (POINT_R * 1.25, CHOSEN),
                    None if bent && dark => (POINT_R * 1.25, WHITE),
                    None if bent => (POINT_R * 1.25, CHOSEN),
                    None => (POINT_R, CHOSEN),
                };
                p.circle_filled(at(c), r * k, if is_new { LABEL } else { color });
                if is_new {
                    p.circle_stroke(at(c), r * k, stroke);
                }
                let held = match self.arranger.grab {
                    Some(Grab::Point(j, _)) => j == i,
                    Some(Grab::Marked(n, _)) => marked == Some(n),
                    _ => is_new,
                };
                if held {
                    let text = if par.max - par.min == 1 {
                        ["OFF", "ON"][usize::from(q.value > par.min)].to_string()
                    } else {
                        q.value.to_string()
                    };
                    // beside the point, inside the view
                    let right = c.x < STEP_X + BAR_DX * ZOOM_BARS as f32 - 18.0;
                    let dx = if right { 4.0 } else { -4.0 };
                    let align = if right {
                        Align2::LEFT_CENTER
                    } else {
                        Align2::RIGHT_CENTER
                    };
                    let y = c.y.clamp(ROW_Y + 3.0, ROW_Y + 40.0);
                    let place = at(Pos2::new(c.x + dx, y));
                    let font = FontId::proportional(4.6 * k);
                    let galley = p.layout_no_wrap(text.clone(), font, WHITE);
                    let back = align.anchor_size(place, galley.size()).expand(0.8 * k);
                    p.rect_filled(back, round(1.0), LABEL);
                    paint_word(ui, place, align, &text, 4.6, WHITE, k);
                }
            }
            let square = match self.arranger.grab {
                Some(Grab::Square(i, ..)) => self.squares().into_iter().find(|q| q.0 == i),
                None => ui
                    .input(|i| i.pointer.hover_pos())
                    .map(|q| view.to_panel(q))
                    .filter(|&q| self.point_under(q).is_none())
                    .and_then(|q| self.square_near(q, SQUARE_SHOWS)),
                _ => None,
            };
            if let Some((.., c)) = square {
                let half = SQUARE / 2.0;
                let rect = view.rect(c.x - half, c.y - half, SQUARE, SQUARE);
                let stroke = Stroke::new((0.6 * k).max(1.0), CHOSEN);
                p.rect(rect, 0.0, LABEL, stroke, egui::StrokeKind::Middle);
            }
            return;
        }
        let events = self.lane_curve();
        // the value at the view's start, then each change in it: the value holds between them
        let before = events.partition_point(|e| e.0 <= lo);
        let Some(&(_, mut v)) = events.get(before.saturating_sub(1)) else {
            return;
        };
        let mut line = vec![(x_of(lo), y_of(v))];
        for &(t, to) in events[before..].iter().take_while(|e| e.0 < hi) {
            line.push((x_of(t), y_of(v)));
            line.push((x_of(t), y_of(to)));
            v = to;
        }
        line.push((x_of(hi) - 1.0, y_of(v)));
        let line = line.iter().map(|&(x, y)| at(Pos2::new(x, y)));
        p.line(line.collect(), stroke);
    }

    /// The name of an effects slot's row, as the panel's knobs have it, or the master's.
    fn lane_name(&self, row: usize) -> String {
        let Some(&fx) = self.panel.slots.get(row - 4) else {
            return "MASTER".into();
        };
        let kind = crate::model::FX_KINDS.get(fx as usize);
        let name = kind.map_or(String::new(), |k| crate::automation::label_of(k));
        if crate::model::is_second_of_two(&self.panel.slot_codes(), row - 4) {
            format!("{name} 2")
        } else {
            name
        }
    }

    /// The picker of the chosen cell, and its input.
    fn picker(&mut self, ui: &mut Ui, view: &View) {
        let (Some((row, bar)), Some((x, y, w, h))) = (self.arranger.pick, self.picker_rect())
        else {
            return;
        };
        let ctx = ui.ctx().clone();
        let rect = view.rect(x, y, w, h);
        let close = self.picker_close_rect();
        // the event's own point: a button that is up again in the same frame has no press origin
        let pressed = ctx.input(|i| {
            i.events.iter().find_map(|e| match *e {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } => Some(pos),
                _ => None,
            })
        });
        let hit = |p: Pos2, r: Option<(f32, f32, f32, f32)>| {
            r.is_some_and(|(x, y, w, h)| view.rect(x, y, w, h).contains(p))
        };
        // the menu over it and the notes' window take Escape first
        if self.cell_menu.is_none()
            && self.notes.is_none()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.arranger.pick = None;
            return;
        }
        let of = |bar: usize| self.cells(row).get(bar).copied().unwrap_or(EMPTY);
        // the chosen cells' pattern, if they have one and the same
        let cell = of(bar);
        let same = self.arranger.more.iter().all(|&b| of(b) == cell);
        let cell = if same { cell } else { EMPTY };
        let delete = self.picker_delete_rect();
        let filled = self.panel.filled[row];
        let k = view.scale;
        let round = |px: f32| CornerRadius::same((px * k).round() as u8);
        let shown = egui::Area::new(egui::Id::unique("orb_arranger_picker"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .constrain(false)
            .fade_in(false)
            .show(&ctx, |ui| {
                let (_, r) = ui.allocate_exact_size(rect.size(), Sense::click());
                let p = ui.painter();
                p.rect_filled(rect, round(5.0), Color32::BLACK);
                p.rect_filled(
                    view.rect(x + 6.0, y + 6.0, 4.0, 78.0),
                    round(2.0),
                    color(row),
                );
                for bank in 0..4u8 {
                    let at = view.rect(x + 19.0, y + 13.5 + KEY_DY * bank as f32, 0.0, 0.0);
                    let letter = char::from(b'A' + bank).to_string();
                    let c = Align2::CENTER_CENTER;
                    paint_word(ui, at.min, c, &letter, 8.0, INK_DIM, k);
                }
                for n in 0..32u8 {
                    let state = if n == cell {
                        "pick"
                    } else if filled[n as usize] {
                        "off"
                    } else {
                        "empty"
                    };
                    if let Some((x, y, w, h)) = self.picker_key_rect(n) {
                        let part = format!("pat_btn_{}_{state}", n % 8 + 1);
                        paint_part(ui, &part, view.rect(x, y, w, h));
                    }
                }
                if let Some((x, y, w, h)) = delete {
                    let at = view.rect(x, y, w, h).left_center();
                    paint_word(ui, at, Align2::LEFT_CENTER, "Empty", 7.0, INK, k);
                }
                if let Some((x, y, w, h)) = close {
                    let at = view.rect(x, y, w, h).center();
                    paint_word(ui, at, Align2::CENTER_CENTER, "Close", 7.0, INK, k);
                }
                r
            });
        // a click under the top bar beside it closes it (not one on a menu over the panel)
        if let Some(pos) = pressed
            && !shown.inner.contains_pointer()
            && !rect.contains(pos)
        {
            let p = view.to_panel(pos);
            if p.y >= AREA.1 + AREA.3 + 1.0 && !self.on_cell_menu(p) {
                self.arranger.pick = None;
                return;
            }
        }
        // a press on the picker itself, not on a window over it
        if let Some(p) = pressed.filter(|_| shown.inner.contains_pointer()) {
            if hit(p, close) {
                self.arranger.pick = None;
            } else if hit(p, delete) {
                // the marked cells, else the chosen ones
                if self.arranger.cell_marks.is_some() {
                    self.take_cell_marks();
                } else {
                    self.put_chosen(EMPTY);
                }
                ctx.request_repaint();
            } else if let Some(k) = (0..32).find(|&k| hit(p, self.picker_key_rect(k))) {
                self.pick_key(k);
                ctx.request_repaint();
            }
        }
    }
}

/// A rectangle that marks what is in it.
pub(crate) fn paint_mark(p: &egui::Painter, rect: Rect) {
    let stroke = Stroke::new(1.0, CHOSEN);
    p.rect(
        rect,
        0.0,
        CHOSEN.gamma_multiply(0.15),
        stroke,
        egui::StrokeKind::Inside,
    );
}

/// The curve sign on a row's header, the row at `y` (`SVG FILES/ARRANGER/arranger automation
/// buttons.svg`).
fn paint_icon(ui: &Ui, view: &View, y: f32, color: Color32) {
    let p = ui.painter();
    let dots = [(3.5, 6.5), (5.5, 3.5), (8.5, 5.5)];
    let dots = dots.map(|(x, dy)| view.rect(HEAD_X + x, y + dy, 0.0, 0.0).min);
    p.line(dots.to_vec(), Stroke::new(0.6 * view.scale, color));
    for d in dots {
        p.circle_filled(d, view.scale, color);
    }
}

/// A word in the panel's font, drawn twice a hair apart (bold as the drawing's).
fn paint_word(ui: &Ui, at: Pos2, align: Align2, text: &str, size: f32, color: Color32, scale: f32) {
    let galley =
        ui.painter()
            .layout_no_wrap(text.into(), FontId::proportional(size * scale), color);
    let bold = 0.2 * scale;
    let r = align.anchor_size(at, galley.size() + Vec2::new(bold, 0.0));
    ui.painter().galley(r.min, galley.clone(), color);
    ui.painter()
        .galley(r.min + Vec2::new(bold, 0.0), galley, color);
}
