//! The windows' font (this fork): Inter (`assets/fonts`, SIL Open Font License 1.1, see
//! `assets/fonts/Inter-LICENSE.txt`) for every proportional text of egui: the menus, the
//! dialogs, the GENERATE menu, the status line. Monospace stays egui's own. The panel's labels
//! are drawn in Inter too, as outlines in the art (orb-ui-art's `font.rs`).

use std::sync::Arc;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};

/// Inter Medium: a little heavier than Regular, so the small light-on-dark text stays clear.
pub const INTER: &[u8] = include_bytes!("../../../assets/fonts/Inter-Medium.ttf");

/// Inter SemiBold, the panel's labels' font: the bold texts of the dialogs (titles, buttons).
pub const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf");

/// The family of the bold texts of the dialogs and the menus (`dialog_style.rs`).
pub const BOLD: &str = "Inter SemiBold";

/// The font definitions with Inter first for proportional text, and the bold family.
pub fn definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    fonts
        .font_data
        .insert("Inter".into(), Arc::new(FontData::from_static(INTER)));
    fonts
        .font_data
        .insert(BOLD.into(), Arc::new(FontData::from_static(INTER_SEMIBOLD)));
    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    proportional.insert(0, "Inter".into());
    // the bold family falls back as the proportional one does (symbols, emoji)
    let mut bold = proportional.clone();
    bold[0] = BOLD.into();
    fonts.families.insert(FontFamily::Name(BOLD.into()), bold);
    fonts
}

/// Sets Inter as the context's proportional font and the dialogs' look (once, at the start).
pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(definitions());
    crate::dialog_style::install(ctx);
}
