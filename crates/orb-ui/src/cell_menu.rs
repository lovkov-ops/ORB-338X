//! This fork: the right click menu of the arranger's cells and of the PATTERN sections' buttons,
//! and the CUT, COPY and PASTE of cells.
//!
//! A right click on a machine's cell opens a black menu at the pointer: CUT, COPY, PASTE, DELETE
//! and PATTERN EDIT (notes.rs). It is for the chosen cells when the cell is one of them, else for
//! the cell alone (it is outlined). A press beside it and Escape close it. (A Mac's Ctrl click,
//! which is a right click there, chooses one more cell instead: arranger.rs.)
//!
//! SELECT MULTIPLE (this fork; a touch screen has no Shift) closes it and the cell's green outline
//! blinks: a press on another cell of its row chooses the cells from the one to the other, and
//! the menu opens again for them with only CUT, COPY, PASTE and DELETE (the rest gray). A press on
//! another row, beside the cells, or Escape stops it (the scrollbars still scroll).
//!
//! Under them, SET LOOP START and SET LOOP END (this fork) put the loop's start at the bar's
//! beginning or its end at the bar's end; when that would cross the other side, that one goes too,
//! a bar left between. On an effect's or the master's cell the menu has only these two.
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
use crate::dialog_style as style;
use crate::generate::GREEN;
use crate::layout::{PANEL_H, PANEL_W};
use crate::model::BAR;
use crate::pattern_clip::PatternClip;

/// The menu in points, as the drop menus (the user's drop-menu.html, dialog_style.rs): 200
/// wide, 5 above and below its items and 10 beside them, the items 32 high and 2 apart with 2
/// more around the line between two groups. It does not scale with the panel.
const W: f32 = style::MENU_W;
const PAD_X: f32 = 10.0;
const PAD_Y: f32 = 5.0;
const ITEM_H: f32 = 32.0;
const GAP: f32 = 2.0;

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
    SelectMultiple,
    LoopStart,
    LoopEnd,
}

impl Item {
    pub const ALL: [Item; 8] = [
        Item::Cut,
        Item::Copy,
        Item::Paste,
        Item::Delete,
        Item::PatternEdit,
        Item::SelectMultiple,
        Item::LoopStart,
        Item::LoopEnd,
    ];

    /// What the menu shows.
    fn word(self) -> &'static str {
        match self {
            Item::Cut => "Cut",
            Item::Copy => "Copy",
            Item::Paste => "Paste",
            Item::Delete => "Delete",
            Item::PatternEdit => "Pattern Edit",
            Item::SelectMultiple => "Select Multiple",
            Item::LoopStart => "Set Loop Start",
            Item::LoopEnd => "Set Loop End",
        }
    }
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
    /// It is of the cells SELECT MULTIPLE chose: only CUT, COPY, PASTE and DELETE do something.
    pub(crate) multiple: bool,
    /// The panel's points per panel pixel when it opened: its size is in points.
    pub(crate) scale: f32,
}

impl CellMenu {
    /// Its items.
    pub fn items(&self) -> &'static [Item] {
        if self.in_notes {
            &Item::ALL[..4]
        } else if self.pattern.is_some() {
            &Item::ALL[..5]
        } else if self.loop_only() {
            &Item::ALL[6..]
        } else {
            &Item::ALL
        }
    }

    /// It is an effect's or the master's cell's, with only the loop's items.
    fn loop_only(&self) -> bool {
        self.pattern.is_none() && self.row >= 4
    }

    /// Its items in groups, a line between two groups.
    fn groups(&self) -> &'static [&'static [Item]] {
        use Item::*;
        if self.in_notes {
            &[&[Cut, Copy, Paste, Delete]]
        } else if self.pattern.is_some() {
            &[&[Cut, Copy, Paste, Delete], &[PatternEdit]]
        } else if self.loop_only() {
            &[&[LoopStart, LoopEnd]]
        } else {
            &[
                &[Cut, Copy, Paste, Delete, SelectMultiple],
                &[PatternEdit],
                &[LoopStart, LoopEnd],
            ]
        }
    }

    /// Its items' tops and its lines' places below its own top, and its height, in points.
    fn layout(&self) -> (Vec<(Item, f32)>, Vec<f32>, f32) {
        let (mut items, mut lines) = (Vec::new(), Vec::new());
        let mut y = PAD_Y + GAP;
        for (n, g) in self.groups().iter().enumerate() {
            if n > 0 {
                lines.push(y + 0.5);
                y += 1.0 + GAP;
            }
            for &i in g.iter() {
                items.push((i, y));
                y += ITEM_H + GAP;
            }
        }
        (items, lines, y + PAD_Y)
    }

    /// Its height in points.
    fn height(&self) -> f32 {
        self.layout().2
    }

    /// Where it is (panel pixels).
    pub(crate) fn rect(&self) -> Rect {
        Rect::from_min_size(self.at.into(), Vec2::new(W, self.height()) / self.scale)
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

    /// Opens the menu of cell (`row`, `bar`) at a panel point; an effect's or the master's
    /// (`row` 4 on) has only the loop's items.
    pub fn open_cell_menu(&mut self, row: usize, bar: usize, at: Pos2) {
        // a click's picker still to open is open for it
        self.pick_now();
        self.stop_select();
        let bars = match self.chosen_cells() {
            Some((r, bars)) if r == row && bars.contains(&bar) => bars,
            _ => vec![bar],
        };
        let mut m = CellMenu {
            at: (0.0, 0.0),
            row,
            bars,
            bar,
            pattern: None,
            in_notes: false,
            multiple: false,
            scale: self.view_scale,
        };
        m.at = menu_at(at, &m);
        self.cell_menu = Some(m);
    }

    /// Opens the menu of the cells `bars` of row `row` that SELECT MULTIPLE chose, the last
    /// pressed `bar`, at a panel point.
    pub(crate) fn open_multiple_menu(
        &mut self,
        row: usize,
        bars: Vec<usize>,
        bar: usize,
        at: Pos2,
    ) {
        let mut m = CellMenu {
            at: (0.0, 0.0),
            row,
            bars,
            bar,
            pattern: None,
            in_notes: false,
            multiple: true,
            scale: self.view_scale,
        };
        m.at = menu_at(at, &m);
        self.cell_menu = Some(m);
    }

    /// Opens the menu of pattern `pattern` of row `row`, whose button is at `button`.
    pub fn open_pattern_menu(
        &mut self,
        row: usize,
        pattern: u8,
        button: (f32, f32, f32, f32),
        at: Pos2,
    ) {
        let mut m = CellMenu {
            at: (0.0, 0.0),
            row,
            bars: Vec::new(),
            bar: 0,
            pattern: Some((pattern, button)),
            in_notes: false,
            multiple: false,
            scale: self.view_scale,
        };
        m.at = menu_at(at, &m);
        self.cell_menu = Some(m);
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
            m.in_notes = true;
            m.at = menu_at(at, m);
        }
    }

    /// Where an item of the open menu is (panel pixels).
    pub fn cell_menu_rect(&self, item: Item) -> Option<(f32, f32, f32, f32)> {
        let m = (self.cell_menu.as_ref()).filter(|m| m.items().contains(&item))?;
        let (x, y) = m.at;
        let (items, _, _) = m.layout();
        let top = items.iter().find(|e| e.0 == item)?.1;
        let k = m.scale;
        Some((
            x + PAD_X / k,
            y + top / k,
            (W - 2.0 * PAD_X) / k,
            ITEM_H / k,
        ))
    }

    /// Whether an item of the open menu does something.
    pub fn cell_menu_usable(&self, item: Item) -> bool {
        let Some(m) = (self.cell_menu.as_ref()).filter(|m| m.items().contains(&item)) else {
            return false;
        };
        if m.multiple && !matches!(item, Item::Cut | Item::Copy | Item::Paste | Item::Delete) {
            return false;
        }
        if let Item::LoopStart | Item::LoopEnd | Item::SelectMultiple = item {
            return true;
        }
        if m.pattern.is_some() {
            return match item {
                Item::Paste => self.copied_pattern().is_some_and(|c| c.fits(m.row)),
                _ => true,
            };
        }
        let cell = |bar: &usize| self.cells(m.row).get(*bar).copied().unwrap_or(EMPTY);
        match item {
            Item::Cut | Item::Copy | Item::Delete => m.bars.iter().any(|b| cell(b) != EMPTY),
            Item::Paste => self.cell_clip.as_ref().is_some_and(|c| c.row == m.row),
            Item::PatternEdit => cell(&m.bar) != EMPTY,
            Item::LoopStart | Item::LoopEnd | Item::SelectMultiple => true,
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
        if let Item::LoopStart | Item::LoopEnd = item {
            self.loop_at_bar(item == Item::LoopEnd, m.bar);
            return;
        }
        if item == Item::SelectMultiple {
            self.start_select(m.row, m.bar);
            return;
        }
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
                Item::SelectMultiple | Item::LoopStart | Item::LoopEnd => {}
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
            Item::SelectMultiple | Item::LoopStart | Item::LoopEnd => {}
        }
    }

    /// The loop starts at bar `bar`'s beginning, or (`end`) ends at its end; the other side goes
    /// too when it would be crossed, a bar left between. One step of Undo.
    pub fn loop_at_bar(&mut self, end: bool, bar: usize) {
        let bar = bar as i32;
        let t = &self.panel.transport;
        let (start, stop) = (t.loop_start, t.loop_end);
        self.undo.drawing();
        if end {
            if (bar + 1) * BAR <= start {
                self.panel.move_loop(false, bar);
            }
            self.panel.move_loop(true, bar + 1);
        } else {
            if bar * BAR >= stop {
                self.panel.move_loop(true, bar + 1);
            }
            self.panel.move_loop(false, bar);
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
        // the menu in points at its panel place (the user's drop menus, dialog_style.rs)
        let (items, lines, height) = m.layout();
        let top = view.rect(m.at.0, m.at.1, 0.0, 0.0).min;
        let rect = Rect::from_min_size(top, Vec2::new(W, height));
        let item = |i: Item| {
            let y = items.iter().find(|e| e.0 == i).map_or(0.0, |e| e.1);
            Rect::from_min_size(
                top + Vec2::new(PAD_X, y),
                Vec2::new(W - 2.0 * PAD_X, ITEM_H),
            )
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
                let round = CornerRadius::same(style::CARD_ROUND);
                p.add(style::shadow().as_shape(rect, round));
                // `.drop-menu`: #272727, a #404040 border and a black outline around it
                p.rect(
                    rect.expand(1.0),
                    CornerRadius::same(style::CARD_ROUND + 1),
                    Color32::BLACK,
                    Stroke::NONE,
                    egui::StrokeKind::Inside,
                );
                p.rect(
                    rect,
                    round,
                    style::FILL,
                    Stroke::new(1.0, style::LINE),
                    egui::StrokeKind::Inside,
                );
                for y in &lines {
                    let y = rect.min.y + y;
                    let x = rect.min.x + PAD_X..=rect.max.x - PAD_X;
                    p.hline(x, y, Stroke::new(1.0, style::LINE));
                }
                for &i in m.items() {
                    let r = item(i);
                    let on = self.cell_menu_usable(i);
                    if on && hover.is_some_and(|h| r.contains(h)) {
                        p.rect_filled(r, style::ROW_ROUND, style::LINE);
                    }
                    let key = match i {
                        Item::Cut => Some(&crate::pattern_clip::CUT),
                        Item::Copy => Some(&crate::pattern_clip::COPY),
                        Item::Paste => Some(&crate::pattern_clip::PASTE),
                        _ => None,
                    };
                    let font = FontId::proportional(style::SIZE);
                    let color = if on { style::TEXT } else { style::TEXT_OFF };
                    let at = r.left_center() + Vec2::new(8.0, 0.0);
                    p.text(at, Align2::LEFT_CENTER, i.word(), font.clone(), color);
                    if let Some(key) = key {
                        let at = r.right_center() - Vec2::new(8.0, 0.0);
                        let text = crate::shortcuts::text(&ctx, key);
                        let weak = ui.visuals().weak_text_color();
                        p.text(at, Align2::RIGHT_CENTER, text, font, weak);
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

/// The place of menu `m` for a click at `at`: inside the panel.
fn menu_at(at: Pos2, m: &CellMenu) -> (f32, f32) {
    let size = Vec2::new(W, m.height()) / m.scale;
    (
        at.x.min(PANEL_W - size.x - 2.0).max(0.0),
        at.y.min(PANEL_H - size.y - 2.0).max(0.0),
    )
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
    // whole screen pixels: text lands on them, and a part of one made some words bold, some not
    let ppp = ui.ctx().pixels_per_point();
    let bold = (0.03 * size * scale * ppp).round().max(1.0) / ppp;
    // the last letter's spacing is not part of the word
    let r = align.anchor_size(at, galley.size() - Vec2::new(spacing - bold, 0.0));
    let r = Rect::from_min_size((r.min * ppp).round() / ppp, r.size());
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
