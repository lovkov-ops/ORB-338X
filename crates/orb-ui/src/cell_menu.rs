//! This fork: the right click menu of the arranger's cells and of the PATTERN sections' buttons,
//! and the CUT, COPY and PASTE of cells.
//!
//! A right click on a machine's cell opens a black menu at the pointer: CUT, COPY, PASTE, DELETE
//! and PATTERN EDIT (notes.rs). It is for the chosen cells when the cell is one of them, else for
//! the cell alone (it is outlined). A press beside it and Escape close it. (A Mac's Ctrl click,
//! which is a right click there, chooses one more cell instead: arranger.rs.)
//!
//! On a pattern button (of the shown bank, lit or not, in any mode) it is the pattern's: CUT, COPY,
//! PASTE and DELETE are of what is in it (pattern_clip.rs), and it stays as it is which one is
//! selected; PATTERN EDIT selects it in the pattern mode. The pattern buttons of PATTERN EDIT's
//! window have it too, without that item; a press on the window beside it only closes it.
//!
//! On cells CUT and COPY take the bars' patterns, not what is in the patterns: from the first of
//! the cells to the last, the ones between that are not chosen left out. PASTE puts them from the
//! first of the cells on, into the machine they are from. DELETE is CUT, but what was copied before
//! stays copied. Cmd+X, Cmd+C and Cmd+V (Ctrl) are these
//! while the picker is open (while cells are chosen), else the pattern's (pattern_clip.rs).

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Key, Modifiers, PointerButton, Pos2, Rect, Sense,
    Stroke, Ui, Vec2,
};
use orb_engine::seq::{ARRANGE_BARS, EMPTY};

use crate::app::{App, View};
use crate::generate::GREEN;
use crate::layout::{PANEL_H, PANEL_W};
use crate::palette::{INK, SLATE_DARK};
use crate::pattern_clip::PatternClip;

/// The menu's size, its items' first top, their height, the line's place, the corners.
const W: f32 = 112.0;
const H: f32 = 101.0;
const ITEM_Y: f32 = 4.0;
const ITEM_DY: f32 = 17.0;
const LINE_Y: f32 = 75.0;
const LAST_Y: f32 = 79.0;
/// Its height without PATTERN EDIT.
const SHORT_H: f32 = 2.0 * ITEM_Y + 4.0 * ITEM_DY;
const CORNER: f32 = 5.0;
const TEXT: f32 = 7.4;
const GRAY: Color32 = Color32::from_gray(0x56);

/// The first line of the cells' text on the clipboard.
const HEADER: &str = "ORB-338X cells 1";

/// The menu's items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Cut,
    Copy,
    Paste,
    Delete,
    PatternEdit,
}

impl Item {
    pub const ALL: [Item; 5] = [
        Item::Cut,
        Item::Copy,
        Item::Paste,
        Item::Delete,
        Item::PatternEdit,
    ];
}

/// The open menu: where it is (panel pixels), its row, and its cells' bars and the bar clicked, or
/// its pattern and where that one's button is.
#[derive(Clone, Debug, PartialEq)]
pub struct CellMenu {
    at: (f32, f32),
    pub row: usize,
    pub bars: Vec<usize>,
    pub bar: usize,
    pub pattern: Option<(u8, (f32, f32, f32, f32))>,
    /// It is of PATTERN EDIT's window.
    pub(crate) in_notes: bool,
}

impl CellMenu {
    /// Its items.
    pub fn items(&self) -> &'static [Item] {
        &Item::ALL[..if self.in_notes { 4 } else { 5 }]
    }

    /// Where it is (panel pixels).
    pub(crate) fn rect(&self) -> Rect {
        let h = if self.in_notes { SHORT_H } else { H };
        Rect::from_min_size(self.at.into(), Vec2::new(W, h))
    }
}

/// Copied cells: the machine's row and the bars' patterns (`None` a bar left out).
#[derive(Clone, Debug, PartialEq)]
pub struct CellClip {
    pub row: usize,
    pub cells: Vec<Option<u8>>,
}

impl CellClip {
    /// The text form: a header, the row, the cells (a pattern's number, `.` an empty cell, `-`
    /// one left out).
    pub fn to_text(&self) -> String {
        let one = |c: &Option<u8>| match c {
            None => "-".to_string(),
            Some(EMPTY) => ".".to_string(),
            Some(p) => p.to_string(),
        };
        let cells: Vec<String> = self.cells.iter().map(one).collect();
        format!("{HEADER}\nrow {}\n{}\n", self.row, cells.join(" "))
    }

    /// Reads [`CellClip::to_text`]'s form; any other text is None.
    pub fn from_text(text: &str) -> Option<Self> {
        let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
        if lines.next()? != HEADER {
            return None;
        }
        let row = lines.next()?.strip_prefix("row ")?.parse().ok()?;
        let one = |c: &str| match c {
            "-" => Some(None),
            "." => Some(Some(EMPTY)),
            p => p.parse().ok().filter(|&p: &u8| p < 32).map(Some),
        };
        let cells: Option<Vec<_>> = lines.next()?.split_whitespace().map(one).collect();
        let cells = cells.filter(|c| !c.is_empty() && c.len() <= ARRANGE_BARS)?;
        (row < 4 && lines.next().is_none()).then_some(CellClip { row, cells })
    }
}

impl App {
    /// The open menu of the arranger's cells.
    pub fn cell_menu(&self) -> Option<&CellMenu> {
        self.cell_menu.as_ref()
    }

    /// Opens the menu of cell (`row`, `bar`) at a panel point.
    pub fn open_cell_menu(&mut self, row: usize, bar: usize, at: Pos2) {
        let bars = match self.chosen_cells() {
            Some((r, bars)) if r == row && bars.contains(&bar) => bars,
            _ => vec![bar],
        };
        self.cell_menu = Some(CellMenu {
            at: menu_at(at, H),
            row,
            bars,
            bar,
            pattern: None,
            in_notes: false,
        });
    }

    /// Opens the menu of pattern `pattern` of row `row`, whose button is at `button`.
    pub fn open_pattern_menu(
        &mut self,
        row: usize,
        pattern: u8,
        button: (f32, f32, f32, f32),
        at: Pos2,
    ) {
        self.cell_menu = Some(CellMenu {
            at: menu_at(at, H),
            row,
            bars: Vec::new(),
            bar: 0,
            pattern: Some((pattern, button)),
            in_notes: false,
        });
    }

    /// Opens the menu of pattern `pattern` of row `row` on its button in PATTERN EDIT's window.
    pub(crate) fn open_notes_menu(
        &mut self,
        row: usize,
        pattern: u8,
        button: (f32, f32, f32, f32),
        at: Pos2,
    ) {
        self.open_pattern_menu(row, pattern, button, at);
        if let Some(m) = &mut self.cell_menu {
            m.at = menu_at(at, SHORT_H);
            m.in_notes = true;
        }
    }

    /// Where an item of the open menu is (panel pixels).
    pub fn cell_menu_rect(&self, item: Item) -> Option<(f32, f32, f32, f32)> {
        let m = (self.cell_menu.as_ref()).filter(|m| m.items().contains(&item))?;
        let (x, y) = m.at;
        let dy = match item {
            Item::PatternEdit => LAST_Y,
            i => ITEM_Y + ITEM_DY * i as usize as f32,
        };
        Some((x, y + dy, W, ITEM_DY))
    }

    /// Whether an item of the open menu does something.
    pub fn cell_menu_usable(&self, item: Item) -> bool {
        let Some(m) = (self.cell_menu.as_ref()).filter(|m| m.items().contains(&item)) else {
            return false;
        };
        if m.pattern.is_some() {
            return match item {
                Item::Cut | Item::Copy | Item::Delete => true,
                Item::Paste => self.copied_pattern().is_some_and(|c| c.fits(m.row)),
                Item::PatternEdit => true,
            };
        }
        let cell = |bar: &usize| self.cells(m.row).get(*bar).copied().unwrap_or(EMPTY);
        match item {
            Item::Cut | Item::Copy | Item::Delete => m.bars.iter().any(|b| cell(b) != EMPTY),
            Item::Paste => self.cell_clip.as_ref().is_some_and(|c| c.row == m.row),
            Item::PatternEdit => cell(&m.bar) != EMPTY,
        }
    }

    /// Does an item of the open menu and closes it; an item that does nothing stays open.
    pub fn choose_cell_item(&mut self, item: Item) {
        if !self.cell_menu_usable(item) {
            return;
        }
        let Some(m) = self.cell_menu.take() else {
            return;
        };
        if let Some((p, _)) = m.pattern {
            match item {
                Item::Cut => self.pattern_copy_at(m.row, p, true),
                Item::Copy => self.pattern_copy_at(m.row, p, false),
                Item::Paste => self.pattern_paste_at(m.row, p, None),
                Item::Delete => self.pattern_delete_at(m.row, p),
                Item::PatternEdit => {
                    if !self.panel.transport.song_mode {
                        self.panel.choose_pattern(m.row, p);
                    }
                    self.open_notes(m.row, None, p);
                }
            }
            return;
        }
        match item {
            Item::Cut => self.copy_cells(m.row, &m.bars, true),
            Item::Copy => self.copy_cells(m.row, &m.bars, false),
            Item::Paste => self.paste_cells(m.row, m.bars[0], None),
            Item::Delete => self.put_cells(m.row, &m.bars, EMPTY),
            Item::PatternEdit => {
                if let Some(&p) = self.cells(m.row).get(m.bar) {
                    self.open_notes(m.row, Some(m.bar), p);
                }
            }
        }
    }

    /// Copies the bars `bars` (in order) of row `row`; CUT also empties them.
    pub fn copy_cells(&mut self, row: usize, bars: &[usize], cut: bool) {
        let (Some(&first), Some(&last)) = (bars.first(), bars.last()) else {
            return;
        };
        let of = |b: usize| self.cells(row).get(b).copied().unwrap_or(EMPTY);
        let cells = (first..=last).map(|b| bars.contains(&b).then(|| of(b)));
        let clip = CellClip {
            row,
            cells: cells.collect(),
        };
        self.clip_text = Some(clip.to_text());
        self.cell_clip = Some(clip);
        if cut {
            self.put_cells(row, bars, EMPTY);
        }
    }

    /// Puts copied cells (`clip`, or the app's own copy) from bar `bar` of row `row` on; nothing
    /// when they are another machine's.
    pub fn paste_cells(&mut self, row: usize, bar: usize, clip: Option<CellClip>) {
        let Some(clip) = clip.or_else(|| self.cell_clip.clone()) else {
            return;
        };
        if clip.row != row {
            return;
        }
        for (i, c) in clip.cells.iter().enumerate() {
            if let &Some(c) = c
                && bar + i < ARRANGE_BARS
            {
                self.arrange(row, bar + i, &[c]);
            }
        }
    }

    /// Bars `bars` (in order) of row `row` become `value`.
    pub(crate) fn put_cells(&mut self, row: usize, bars: &[usize], value: u8) {
        for run in bars.chunk_by(|a, b| a + 1 == *b) {
            self.arrange(row, run[0], &vec![value; run.len()]);
        }
    }

    /// The Copy, Cut and Paste events on what the open menu is of, as choosing its items; false
    /// when none is open or the event is none of them.
    fn menu_clipboard(&mut self, ev: &egui::Event) -> bool {
        let Some(m) = self.cell_menu.clone() else {
            return false;
        };
        match ev {
            egui::Event::Copy => self.choose_cell_item(Item::Copy),
            egui::Event::Cut => self.choose_cell_item(Item::Cut),
            egui::Event::Paste(text) => {
                if let Some((p, _)) = m.pattern {
                    let clip = PatternClip::from_text(text).filter(|c| c.fits(m.row));
                    if let Some(clip) = clip {
                        self.pattern_paste_at(m.row, p, Some(clip));
                        self.cell_menu = None;
                    }
                } else if let Some(clip) = CellClip::from_text(text) {
                    self.paste_cells(m.row, m.bar, Some(clip));
                    self.cell_menu = None;
                }
            }
            _ => return false,
        }
        true
    }

    /// The Copy, Cut and Paste events on the open menu's cells or pattern, or on the chosen
    /// cells; false when the event is not theirs (none is chosen, or the text pasted is something
    /// else).
    pub(crate) fn cells_clipboard(&mut self, ev: &egui::Event) -> bool {
        if self.menu_clipboard(ev) {
            return true;
        }
        let Some((row, bars)) = self.chosen_cells().filter(|_| self.arranging()) else {
            return false;
        };
        match ev {
            egui::Event::Copy => self.copy_cells(row, &bars, false),
            egui::Event::Cut => self.copy_cells(row, &bars, true),
            egui::Event::Paste(text) => match CellClip::from_text(text) {
                Some(clip) => self.paste_cells(row, bars[0], Some(clip)),
                None => return false,
            },
            _ => return false,
        }
        true
    }

    /// Whether a panel point is on the open menu.
    pub(crate) fn on_cell_menu(&self, p: Pos2) -> bool {
        self.cell_menu
            .as_ref()
            .is_some_and(|m| m.rect().contains(p))
    }

    /// Draws the open menu and takes its input.
    pub(crate) fn cell_menu_ui(&mut self, ui: &Ui, view: &View) {
        let cells = (self.cell_menu.as_ref()).is_some_and(|m| m.pattern.is_none());
        if cells && !self.arranging() || self.browsing() || self.prompting() || self.error_open() {
            self.cell_menu = None;
        }
        // the window's goes with it
        let gone = |m: &CellMenu| m.in_notes && self.notes().is_none_or(|n| n.row != m.row);
        if self.cell_menu.as_ref().is_some_and(gone) {
            self.cell_menu = None;
        }
        let Some(m) = self.cell_menu.clone() else {
            return;
        };
        let ctx = ui.ctx().clone();
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.cell_menu = None;
            return;
        }
        let k = view.scale;
        let r = m.rect();
        let rect = view.rect(r.min.x, r.min.y, r.width(), r.height());
        let item = |i: Item| {
            let r = self.cell_menu_rect(i);
            r.map_or(Rect::NOTHING, |(x, y, w, h)| view.rect(x, y, w, h))
        };
        // its pattern's button is outlined, as its cells are (the window's by the window)
        if let Some((_, button)) = m.pattern.filter(|_| !m.in_notes) {
            paint_button_outline(ui, view, button);
        }
        let (pressed, hover) = ctx.input(|i| {
            let press = i.events.iter().find_map(|e| match *e {
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    ..
                } => Some((pos, button)),
                _ => None,
            });
            (press, i.pointer.hover_pos())
        });
        egui::Area::new(egui::Id::unique("orb_cell_menu"))
            .order(egui::Order::Tooltip)
            .fixed_pos(rect.min)
            .constrain(false)
            .fade_in(false)
            .show(&ctx, |ui| {
                ui.allocate_exact_size(rect.size(), Sense::click());
                let p = ui.painter();
                let round = |px: f32| CornerRadius::same((px * k).round() as u8);
                p.rect_filled(rect, round(CORNER), Color32::BLACK);
                let line = |x: f32| view.rect(m.at.0 + x, m.at.1 + LINE_Y, 0.0, 0.0).min;
                let stroke = Stroke::new((0.8 * k).max(1.0), GRAY);
                if m.in_notes {
                    // on the window, which is black too
                    p.rect_stroke(rect, round(CORNER), stroke, egui::StrokeKind::Inside);
                } else {
                    p.line_segment([line(4.0), line(W - 4.0)], stroke);
                }
                for &i in m.items() {
                    let r = item(i);
                    let on = self.cell_menu_usable(i);
                    if on && hover.is_some_and(|h| r.contains(h)) {
                        p.rect_filled(r.shrink2(Vec2::new(4.0 * k, k)), round(2.0), SLATE_DARK);
                    }
                    let (word, key) = match i {
                        Item::Cut => ("CUT", Some(&crate::pattern_clip::CUT)),
                        Item::Copy => ("COPY", Some(&crate::pattern_clip::COPY)),
                        Item::Paste => ("PASTE", Some(&crate::pattern_clip::PASTE)),
                        Item::Delete => ("DELETE", None),
                        Item::PatternEdit => ("PATTERN EDIT", None),
                    };
                    let color = match i {
                        _ if !on => GRAY,
                        Item::PatternEdit => GREEN,
                        _ => INK,
                    };
                    let at = r.left_center() + Vec2::new(10.0 * k, 0.0);
                    paint_spaced(ui, at, Align2::LEFT_CENTER, word, TEXT, color, k);
                    if let Some(key) = key {
                        let at = r.right_center() - Vec2::new(10.0 * k, 0.0);
                        let text = crate::shortcuts::text(&ctx, key).replace("Cmd+", "⌘");
                        paint_spaced(ui, at, Align2::RIGHT_CENTER, &text, 6.4, GRAY, k);
                    }
                }
            });
        if let Some((p, button)) = pressed {
            match m.items().iter().copied().find(|&i| item(i).contains(p)) {
                Some(_) if button != PointerButton::Primary => {}
                Some(i) => {
                    self.choose_cell_item(i);
                    ctx.request_repaint();
                }
                None if !rect.contains(p) => self.cell_menu = None,
                None => {}
            }
        }
    }
}

/// The place of a menu `h` high for a click at `at`: inside the panel.
fn menu_at(at: Pos2, h: f32) -> (f32, f32) {
    (at.x.min(PANEL_W - W - 2.0), at.y.min(PANEL_H - h - 2.0))
}

/// The outline of the button the open menu is of.
pub(crate) fn paint_button_outline(ui: &Ui, view: &View, (x, y, w, h): (f32, f32, f32, f32)) {
    let k = view.scale;
    let r = view.rect(x, y, w, h).expand(0.4 * k);
    let stroke = Stroke::new((0.8 * k).max(1.0), GREEN);
    let round = CornerRadius::same((2.2 * k).round() as u8);
    let outside = egui::StrokeKind::Outside;
    ui.painter().rect_stroke(r, round, stroke, outside);
}

/// A word of the arranger's windows, its letters spaced, drawn twice a hair apart (bold as the
/// drawing's).
pub(crate) fn paint_spaced(
    ui: &Ui,
    at: Pos2,
    align: Align2,
    text: &str,
    size: f32,
    color: Color32,
    scale: f32,
) {
    let mut job = egui::text::LayoutJob::default();
    let spacing = 0.05 * size * scale;
    job.append(
        text,
        0.0,
        egui::TextFormat {
            font_id: FontId::proportional(size * scale),
            color,
            extra_letter_spacing: spacing,
            ..Default::default()
        },
    );
    let galley = ui.painter().layout_job(job);
    let bold = 0.03 * size * scale;
    // the last letter's spacing is not part of the word
    let r = align.anchor_size(at, galley.size() - Vec2::new(spacing - bold, 0.0));
    ui.painter().galley(r.min, galley.clone(), color);
    ui.painter()
        .galley(r.min + Vec2::new(bold, 0.0), galley, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cells_text_round_trips_and_other_text_is_refused() {
        let c = CellClip {
            row: 2,
            cells: vec![Some(0), None, Some(EMPTY), Some(31)],
        };
        assert_eq!(CellClip::from_text(&c.to_text()), Some(c.clone()));
        for bad in [
            "".to_string(),
            "hello".to_string(),
            c.to_text().replace("31", "32"),
            c.to_text().replace("row 2", "row 4"),
        ] {
            assert_eq!(CellClip::from_text(&bad), None, "{bad}");
        }
    }
}
