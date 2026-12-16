//! The look of the dialogs and the drop menus (this fork): the user's HTML/CSS examples
//! (`style.css` with `save-dialog.html`, `open-song-dialog.html`, `save-song-dialog.html` and
//! `drop-menu.html`) in egui's terms. A dialog is a dark grey card with a lighter border, a thin
//! black outline and a shadow; its buttons are grey, the one that answers it teal; the boxes
//! that hold a text or a list are near black; a chosen place is amber, as the panel's lamps.
//! [`install`] gives every window, menu and widget these colors; the dialogs take their parts
//! (the card, the title, the row of buttons) from here.

use eframe::egui::{
    self, Align, Button, Color32, CornerRadius, FontFamily, FontId, Frame, Layout, Margin,
    Response, RichText, Shadow, Stroke, Style, TextStyle, Ui, vec2,
};

use crate::palette::AMBER;

/// The card of a dialog and of a drop menu (`.dialog`, `.drop-menu`: `#272727`).
pub const FILL: Color32 = Color32::from_rgb(0x27, 0x27, 0x27);
/// The card's border and the lines between its parts (`#404040`), the fill of a button.
pub const LINE: Color32 = Color32::from_rgb(0x40, 0x40, 0x40);
/// A button under the pointer (`#505050`).
pub const BUTTON_HOVER: Color32 = Color32::from_rgb(0x50, 0x50, 0x50);
/// The boxes of a text and of a list, a button held down (`#111111`).
pub const WELL: Color32 = Color32::from_rgb(0x11, 0x11, 0x11);
/// A row of a list under the pointer (`#303030`).
pub const ROW_HOVER: Color32 = Color32::from_rgb(0x30, 0x30, 0x30);
/// The titles, the buttons' and the lists' texts.
pub const TEXT: Color32 = Color32::WHITE;
/// The dialog's text and its labels (`#bebebe`).
pub const TEXT_DIM: Color32 = Color32::from_rgb(0xbe, 0xbe, 0xbe);
/// An entry that cannot be chosen now (`#808080`).
pub const TEXT_OFF: Color32 = Color32::from_rgb(0x80, 0x80, 0x80);
/// The button that answers the dialog (`hsl(184, 70%, 40%)`).
pub const FOCUS: Color32 = Color32::from_rgb(0x1f, 0xa4, 0xad);
/// It under the pointer (`hsl(184, 50%, 50%)`).
pub const FOCUS_HOVER: Color32 = Color32::from_rgb(0x40, 0xb7, 0xbf);
/// It held down (`hsl(184, 70%, 25%)`).
pub const FOCUS_DOWN: Color32 = Color32::from_rgb(0x13, 0x66, 0x6c);
/// A chosen place, a folder (`#ffb000`, the panel's amber).
pub const CHOSEN: Color32 = AMBER;

/// The corners of a card (12 px), of a button and a box (8 px) and of a row (4 px).
pub const CARD_ROUND: u8 = 12;
pub const BUTTON_ROUND: u8 = 8;
pub const ROW_ROUND: u8 = 4;
/// The space around a dialog's parts (20 px).
pub const PAD: i8 = 20;
/// The text size (10 pt).
pub const SIZE: f32 = 13.0;
/// A drop menu's least width (`.drop-menu`).
pub const MENU_W: f32 = 200.0;

/// The family of the bold texts: the titles and the buttons (Inter SemiBold, [`crate::fonts`]).
pub fn bold() -> FontFamily {
    FontFamily::Name(crate::fonts::BOLD.into())
}

/// The card's shadow (`0 8px 16px rgba(0, 0, 0, .5)`).
pub fn shadow() -> Shadow {
    Shadow {
        offset: [0, 8],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(128),
    }
}

/// Every window, menu and widget in these colors (once, at the start, with the fonts).
pub fn install(ctx: &egui::Context) {
    ctx.style_mut_of(egui::Theme::Dark, apply);
}

/// [`install`]'s changes to a style.
pub fn apply(style: &mut Style) {
    for (ts, family) in [
        (TextStyle::Body, FontFamily::Proportional),
        (TextStyle::Button, bold()),
    ] {
        style.text_styles.insert(ts, FontId::new(SIZE, family));
    }
    style.spacing.button_padding = vec2(16.0, 7.0);
    style.spacing.item_spacing = vec2(8.0, 8.0);
    style.spacing.menu_margin = Margin::symmetric(10, 5);
    style.spacing.window_margin = Margin::same(PAD);
    let v = &mut style.visuals;
    v.window_fill = FILL;
    v.window_stroke = Stroke::new(1.0, LINE);
    v.window_corner_radius = CornerRadius::same(CARD_ROUND);
    v.window_shadow = shadow();
    v.menu_corner_radius = CornerRadius::same(CARD_ROUND);
    v.popup_shadow = shadow();
    v.extreme_bg_color = WELL;
    v.text_edit_bg_color = Some(WELL);
    v.selection.bg_fill = LINE;
    v.selection.stroke = Stroke::new(1.0, CHOSEN);
    let round = CornerRadius::same(BUTTON_ROUND);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = FILL;
    w.noninteractive.weak_bg_fill = FILL;
    w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_DIM);
    w.noninteractive.corner_radius = round;
    for (wv, fill) in [
        (&mut w.inactive, LINE),
        (&mut w.hovered, BUTTON_HOVER),
        (&mut w.active, WELL),
        (&mut w.open, LINE),
    ] {
        wv.bg_fill = fill;
        wv.weak_bg_fill = fill;
        wv.bg_stroke = Stroke::NONE;
        wv.fg_stroke = Stroke::new(1.0, TEXT);
        wv.corner_radius = round;
        wv.expansion = 0.0;
    }
}

/// The menu bar (the user's `menu bar.svg`): black, no border, 22 px; its entries 18 px tall,
/// 8 px beside their text and 2 px apart, a #505050 pill under the pointer.
pub const BAR_FILL: Color32 = Color32::BLACK;
pub const BAR_ITEM_H: f32 = 18.0;

/// The menu bar's frame: its entries 3 px from the left, in the middle of its height.
pub fn bar_frame() -> Frame {
    let y = ((crate::menu::MENU_H - BAR_ITEM_H) / 2.0) as i8;
    Frame::NONE.fill(BAR_FILL).inner_margin(Margin {
        left: 3,
        right: 3,
        top: y,
        bottom: y,
    })
}

/// The menu bar's entries' style.
pub fn bar_style(style: &mut Style) {
    egui::containers::menu::menu_style(style);
    style.spacing.button_padding = vec2(8.0, 0.0);
    style.spacing.item_spacing.x = 2.0;
    style.spacing.interact_size.y = BAR_ITEM_H;
    let pill = CornerRadius::same((BAR_ITEM_H / 2.0) as u8);
    let w = &mut style.visuals.widgets;
    for wv in [&mut w.hovered, &mut w.active, &mut w.open] {
        wv.weak_bg_fill = BUTTON_HOVER;
        wv.bg_fill = BUTTON_HOVER;
        wv.bg_stroke = Stroke::NONE;
        wv.expansion = 0.0;
    }
    for wv in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        wv.corner_radius = pill;
        wv.fg_stroke.color = TEXT;
    }
}

/// The menu bar's Zoom key's magnifier (the user's `zoom in.svg`, `zoom out.svg`), 14 px, at
/// `c`: a ring, its handle, a minus, and a plus for Zoom In.
pub fn paint_zoom_icon(p: &egui::Painter, c: egui::Pos2, zoom_in: bool, color: Color32) {
    let line = Stroke::new(1.0, color);
    let o = c - vec2(7.0, 7.0);
    let at = |x: f32, y: f32| o + vec2(x, y);
    p.circle_stroke(at(7.0, 7.0), 6.5, line);
    p.line_segment([at(12.0, 12.0), at(13.4, 13.4)], line);
    p.circle_filled(at(13.4, 13.4), 0.5, color);
    p.line_segment([at(4.0, 7.0), at(10.0, 7.0)], line);
    if zoom_in {
        p.line_segment([at(7.0, 4.0), at(7.0, 10.0)], line);
    }
}

/// A drop menu entry's height: 24 px, or 32 px where a finger is the pointer (the web app on a
/// phone or a tablet).
pub fn menu_item_h() -> f32 {
    #[cfg(target_arch = "wasm32")]
    if crate::web::coarse_pointer() {
        return 32.0;
    }
    24.0
}

/// A drop menu's style (`.drop-menu`): its entries without a fill until the pointer is on one,
/// then `#404040` with 4 px corners; 4 px above and below a text, 8 px beside it.
pub fn menu_style(style: &mut Style) {
    egui::containers::menu::menu_style(style);
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(SIZE, FontFamily::Proportional),
    );
    // an entry 24 px tall on a computer, 32 px on a phone or a tablet (a finger's), 8 px beside
    // its text, 2 px apart; `.drop-menu`: 5 px 10 px around them
    style.spacing.button_padding = vec2(8.0, 0.0);
    style.spacing.interact_size.y = menu_item_h();
    style.spacing.item_spacing.y = 2.0;
    style.spacing.menu_margin = Margin::symmetric(10, 5);
    let w = &mut style.visuals.widgets;
    for wv in [&mut w.hovered, &mut w.active, &mut w.open] {
        wv.weak_bg_fill = LINE;
        wv.bg_fill = LINE;
        wv.corner_radius = CornerRadius::same(ROW_ROUND);
        wv.expansion = 0.0;
    }
    w.inactive.corner_radius = CornerRadius::same(ROW_ROUND);
    for wv in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        wv.fg_stroke.color = TEXT;
    }
    // `.inactive`: #808080 on the menu's #272727
    style.visuals.disabled_alpha = 0.41;
    // the line between the groups (`ul`'s border-bottom), 2 px from the items
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
}

/// A menu's least width (`.drop-menu`'s 200 px less its 10 px sides): call first in a menu.
pub fn menu_width(ui: &mut Ui) {
    ui.set_min_width(MENU_W - 20.0);
}

/// A menu row with a check box (`radio`: a round button) before its text, a row as the
/// others: 32 px high, 8 px in, #404040 under the pointer.
pub fn menu_check(ui: &mut Ui, on: bool, radio: bool, text: &str) -> Response {
    let font = FontId::new(SIZE, FontFamily::Proportional);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, TEXT);
    // as wide as its text needs, the menu's least width or the menu's other rows
    let w = (8.0 + 14.0 + 8.0 + galley.size().x + 8.0)
        .max(MENU_W - 20.0)
        .max(ui.min_rect().width());
    let (rect, r) = ui.allocate_exact_size(vec2(w, 32.0), egui::Sense::click());
    let p = ui.painter();
    if r.hovered() {
        p.rect_filled(rect, ROW_ROUND, LINE);
    }
    let mark = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 8.0 + 7.0, rect.center().y),
        vec2(14.0, 14.0),
    );
    let fill = if r.hovered() { BUTTON_HOVER } else { LINE };
    if radio {
        p.circle_filled(mark.center(), 7.0, fill);
        if on {
            p.circle_filled(mark.center(), 3.0, TEXT);
        }
    } else {
        p.rect_filled(mark, 3, fill);
        if on {
            let s = Stroke::new(1.6, TEXT);
            let c = mark.center();
            p.line_segment([c + vec2(-3.5, 0.0), c + vec2(-1.0, 3.0)], s);
            p.line_segment([c + vec2(-1.0, 3.0), c + vec2(4.0, -3.5)], s);
        }
    }
    let at = egui::pos2(mark.right() + 8.0, rect.center().y - galley.size().y / 2.0);
    p.galley(at, galley, TEXT);
    r
}

/// The line between a menu's groups, 2 px from the items above and below it.
pub fn menu_line(ui: &mut Ui) {
    ui.add(egui::Separator::default().spacing(1.0));
}

/// The card of a dialog: the border, the black outline around it and the shadow; no margin
/// (the parts give their own, [`title`], [`body`], [`actions`]).
pub fn card<R>(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(Color32::BLACK)
        .corner_radius(CORNER_OUTLINE)
        .inner_margin(Margin::same(1))
        .shadow(shadow())
        .show(ui, |ui| {
            Frame::new()
                .fill(FILL)
                .stroke(Stroke::new(1.0, LINE))
                .corner_radius(CornerRadius::same(CARD_ROUND))
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    add(ui)
                })
                .inner
        })
        .inner
}

/// The outline's corners: the card's and its 1 px.
const CORNER_OUTLINE: CornerRadius = CornerRadius::same(CARD_ROUND + 1);

/// A small dialog's title (`.title`): white, bold, 20 px from the card's top and sides.
pub fn title(ui: &mut Ui, text: &str) {
    Frame::new()
        .inner_margin(Margin {
            left: PAD,
            right: 12,
            top: PAD,
            bottom: 15,
        })
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(TEXT).family(bold()).size(SIZE));
        });
}

/// A big dialog's title bar (`.header`): white, bold, 11 px above and below, a line under it.
pub fn header(ui: &mut Ui, text: &str) {
    Frame::new()
        .inner_margin(Margin::symmetric(PAD, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).color(TEXT).family(bold()).size(SIZE));
        });
    line(ui);
}

/// A window's frame (Song Information, About, ...): the dialogs' card with no margin, its
/// header and content set their own ([`window_header`], [`window_body`]).
pub fn window_frame() -> Frame {
    Frame::new()
        .fill(FILL)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(CARD_ROUND))
        .shadow(shadow())
}

/// A window's header: its title as the dialogs' ([`header`]), with the room of the close
/// button at its right. Call [`window_close`] after the content, which draws the button and
/// the line under the header across the window's final width.
pub fn window_header(ui: &mut Ui, text: &str) -> egui::Rect {
    let r = Frame::new()
        .inner_margin(Margin {
            left: PAD,
            right: PAD + CLOSE as i8 + 8,
            top: 9,
            bottom: 9,
        })
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(TEXT).family(bold()).size(SIZE));
        })
        .response
        .rect;
    ui.add_space(1.0);
    r
}

/// The size of a window's close button.
const CLOSE: f32 = 16.0;

/// After a window's content: the line under its header (`header`, from [`window_header`]) and
/// the close button at the header's right. True when the button was clicked.
pub fn window_close(ui: &mut Ui, header: egui::Rect) -> bool {
    window_close_button(ui, header).clicked()
}

/// [`window_close`]'s button, for a dialog that keeps its place (the error box).
pub fn window_close_button(ui: &mut Ui, header: egui::Rect) -> Response {
    let full = ui.min_rect();
    let y = header.bottom() + 0.5;
    ui.painter()
        .hline(full.left()..=full.right(), y, Stroke::new(1.0, LINE));
    let rect = egui::Rect::from_center_size(
        egui::pos2(
            full.right() - f32::from(PAD) - CLOSE / 2.0,
            header.center().y,
        ),
        vec2(CLOSE, CLOSE),
    );
    let r = ui.interact(
        rect,
        ui.scope_id().with("orb_window_close"),
        egui::Sense::click(),
    );
    let p = ui.painter();
    if r.hovered() {
        p.rect_filled(rect.expand(2.0), ROW_ROUND, LINE);
    }
    let c = rect.shrink(4.0);
    let s = Stroke::new(1.5, if r.hovered() { TEXT } else { TEXT_DIM });
    p.line_segment([c.left_top(), c.right_bottom()], s);
    p.line_segment([c.left_bottom(), c.right_top()], s);
    r.on_hover_text("Close window")
}

/// A line between the parts of a window's content, 10 px from them.
pub fn line_in(ui: &mut Ui) {
    ui.add(egui::Separator::default().spacing(20.0));
}

/// A window's content, 20 px from its sides and its header's line.
pub fn window_body<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .inner_margin(Margin::same(PAD))
        .show(ui, add)
        .inner
}

/// A small dialog's text (`.content p`): light grey, wrapped, 20 px from the sides.
pub fn body(ui: &mut Ui, text: &str) {
    Frame::new()
        .inner_margin(Margin {
            left: PAD,
            right: PAD,
            top: 0,
            bottom: 15,
        })
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(TEXT_DIM).size(SIZE));
        });
}

/// The row of buttons at the bottom of a dialog (`.actions`): a line above it, 20 px around
/// it (always 20: the row is as tall as its buttons, the dialog not taller than its parts),
/// the buttons at the right in the order `add` gives them, 8 px apart.
pub fn actions<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    line(ui);
    Frame::new()
        .inner_margin(Margin::same(PAD))
        .show(ui, |ui| {
            // top-aligned: a centered row would take the window's free height around itself
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                add(ui)
            })
            .inner
        })
        .inner
}

/// A line across the card, between two of its parts.
pub fn line(ui: &mut Ui) {
    let r = ui.available_rect_before_wrap();
    let y = r.top() + 0.5;
    ui.painter()
        .hline(r.left()..=r.right(), y, Stroke::new(1.0, LINE));
    ui.add_space(1.0);
}

/// A dialog's button: grey, or teal for the one that answers it (`button.focus`).
pub fn button(ui: &mut Ui, text: &str, focus: bool) -> Response {
    if !focus {
        return ui.add(Button::new(RichText::new(text).color(TEXT)));
    }
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for (wv, fill) in [
            (&mut w.inactive, FOCUS),
            (&mut w.hovered, FOCUS_HOVER),
            (&mut w.active, FOCUS_DOWN),
        ] {
            wv.bg_fill = fill;
            wv.weak_bg_fill = fill;
        }
        ui.add(Button::new(RichText::new(text).color(TEXT)))
    })
    .inner
}
