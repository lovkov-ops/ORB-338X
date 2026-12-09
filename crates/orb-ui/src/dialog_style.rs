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

/// The family of the bold texts: the titles and the buttons (Inter SemiBold, [`crate::fonts`]).
pub fn bold() -> FontFamily {
    FontFamily::Name(crate::fonts::BOLD.into())
}

/// The card's shadow (`0 8px 16px rgba(0, 0, 0, .5)`).
fn shadow() -> Shadow {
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

/// A drop menu's style (`.drop-menu`): its entries without a fill until the pointer is on one,
/// then `#404040` with 4 px corners; 4 px above and below a text, 8 px beside it.
pub fn menu_style(style: &mut Style) {
    egui::containers::menu::menu_style(style);
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(SIZE, FontFamily::Proportional),
    );
    style.spacing.button_padding = vec2(8.0, 4.0);
    style.spacing.item_spacing.y = 2.0;
    let w = &mut style.visuals.widgets;
    for wv in [&mut w.hovered, &mut w.active, &mut w.open] {
        wv.weak_bg_fill = LINE;
        wv.bg_fill = LINE;
        wv.corner_radius = CornerRadius::same(ROW_ROUND);
    }
    w.inactive.corner_radius = CornerRadius::same(ROW_ROUND);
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
