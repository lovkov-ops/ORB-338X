//! The bundled desktop UI (milestone m-3): the song window of the original, drawn from the
//! SVG art set `assets/ui` with egui, with the original's widget behavior
//! (docs/ui_spec.md). `model` holds the state and the events the engine must hear; `link`
//! turns them into the original panel's messages and the real-time player's commands and
//! takes the player's snapshot back into the panel (task-045); `session` opens songs and the
//! built-in kit; `behavior` is the widgets' interaction math; `app` is the window.

pub mod about;
pub mod app;
pub mod arranger;
pub mod art;
pub mod audition;
pub mod automation;
pub mod bass_fx;
pub mod behavior;
pub mod browser;
pub mod cell_menu;
pub mod crash;
pub mod dialog_style;
pub mod document;
pub mod drum_notes;
pub mod error_box;
pub mod fonts;
pub mod generate;
pub mod glitch_ui;
pub mod info;
pub mod key_help;
pub mod keys;
pub mod kit_menu;
pub mod layout;
pub mod lfo;
pub mod link;
pub mod logo_anim;
pub mod marks;
pub mod menu;
pub mod mod_info;
pub mod model;
pub mod notes;
#[cfg(not(target_arch = "wasm32"))]
pub mod os_open;
pub mod palette;
pub mod pattern_clip;
pub mod random;
pub mod rbsx;
pub mod scale;
pub mod session;
pub mod settings;
pub mod shortcuts;
pub mod startup;
pub mod undo;
pub mod update;
pub mod version;
#[cfg(target_arch = "wasm32")]
pub mod web;
