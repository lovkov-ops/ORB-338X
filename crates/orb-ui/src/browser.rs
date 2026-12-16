//! The in-app file browser (task-046): a modal overlay drawn with egui, used instead of any
//! native dialog to open and save songs (`.rbs`), to choose the export target (path and format
//! `.wav`, `.flac` or `.ogg`, the containers `orb render` writes) and to choose an RBM mod.
//!
//! A component for the menu (task-047). The caller makes a [`Browser`] for a [`Mode`], calls
//! [`Browser::show`] every frame while it is open, and acts on the [`Poll`] it returns:
//!
//! ```ignore
//! let mut browser = Browser::new(Mode::OpenSong, &settings);
//! // every frame:
//! match browser.show(ctx, &mut settings) {
//!     Poll::Open => {}
//!     Poll::Chosen(path) => { /* load, save or export `path` */ }
//!     Poll::Cancelled => { /* drop the browser */ }
//! }
//! ```
//!
//! What it does: lists a folder (folders first, then the files of the mode's extensions, or
//! every file with "All files"), navigates by mouse (click, double click, the Up button, the
//! places and the recent folders on the left) and by keyboard (Up/Down/PageUp/PageDown/Home/End
//! select, Enter opens a folder or accepts a file, Backspace and Alt+Up go to the parent,
//! Ctrl/Cmd+L edits the path, typing a letter jumps to the next name that starts with it, Esc
//! cancels). The save and export modes have a name field and ask before replacing a file; every
//! problem (a folder that cannot be read, a bad name, a missing folder, a mod orb cannot load) is
//! shown in the dialog. A mod that is not recrypted is listed and marked "needs orb mod recrypt"
//! (docs/rbm.md section 12.4); it cannot be chosen. The folders (songs, mods, recent) are kept
//! in [`Settings`].

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align, Color32, Context, Event, Frame, Id, Key, Layout, Margin, Modal, Modifiers, Rect,
    RichText, Sense, Stroke, TextEdit, Ui, Vec2,
};

use crate::dialog_style as style;
use crate::palette::AMBER;
use crate::settings::{self, Settings};
use crate::shortcuts;

// The art's palette (crates/orb-ui-art/src/svg.rs `pal`); the colors the windows share are in
// `crate::palette`.
const RED: Color32 = Color32::from_rgb(0xe2, 0x41, 0x3b);

/// A row of the list and of the side panel (this fork: 24 px as the menus' rows, 32 where a
/// finger is the pointer: `dialog_style::menu_item_h`).
fn row_h() -> f32 {
    style::menu_item_h()
}
/// The path row: the Up button and the path field.
const PATH_H: f32 = 30.0;
/// The margin of the dialog's parts.
const PAD: f32 = style::PAD as f32;
/// The side panel's width (`.side-panel`) and the space between it and the list.
const SIDE_W: f32 = 130.0;
/// The space between two rows of the list and of the side panel.
const ROW_GAP: f32 = 2.0;
/// A side panel's section title ("Places") and the space before the second one.
const SECTION_H: f32 = 30.0;
const SECTION_GAP: f32 = 8.0;
/// The side panel's folder buttons, the space above them and between them.
const SIDE_BUTTON_H: f32 = 46.0;
/// The side panel's parts that keep their size: its top (10), the space above the buttons (20),
/// the buttons and its bottom (20).
const SIDE_FIXED: f32 = 10.0 + 20.0 + 2.0 * SIDE_BUTTON_H + 8.0 + 20.0;
/// The small texts: the extensions beside All files, the side panel's section titles.
const SMALL: f32 = 9.5;
const SECTION: f32 = 11.0;

/// The folders the song dialogs list in their top folder (the web app's disk: its songs and
/// the autosaved song; not the mods, the exports or the settings).
const TOP_FOLDERS: [&str; 2] = ["Autosave", "Songs"];

/// What the browser is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// An existing `.rbs` or `.rbsx` song.
    OpenSong,
    /// An `.rbs` or `.rbsx` song to write (an existing file is replaced after a confirmation).
    SaveSong,
    /// The audio file to write: `.wav`, `.flac` or `.ogg`.
    Export,
    /// An existing `.rbm` mod.
    ChooseMod,
}

impl Mode {
    fn title(self) -> &'static str {
        match self {
            Mode::OpenSong => "Open song",
            Mode::SaveSong => "Save song",
            Mode::Export => "Export audio",
            Mode::ChooseMod => "Choose mod",
        }
    }

    fn button(self) -> &'static str {
        match self {
            Mode::OpenSong | Mode::ChooseMod => "Open",
            Mode::SaveSong => "Save",
            Mode::Export => "Export",
        }
    }

    fn writes(self) -> bool {
        matches!(self, Mode::SaveSong | Mode::Export)
    }
}

/// The container of an exported file, chosen by the extension as `orb render` does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    Wav,
    Flac,
    Ogg,
}

impl ExportFormat {
    pub const ALL: [ExportFormat; 3] = [ExportFormat::Wav, ExportFormat::Flac, ExportFormat::Ogg];

    pub fn extension(self) -> &'static str {
        match self {
            ExportFormat::Wav => "wav",
            ExportFormat::Flac => "flac",
            ExportFormat::Ogg => "ogg",
        }
    }

    pub fn from_extension(ext: Option<&str>) -> Option<Self> {
        let ext = ext?.to_ascii_lowercase();
        Self::ALL.into_iter().find(|f| f.extension() == ext)
    }

    /// The format a chosen export path asks for.
    pub fn of_path(path: &Path) -> Option<Self> {
        Self::from_extension(path.extension().and_then(|e| e.to_str()))
    }
}

/// What a frame of the browser decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Poll {
    /// Still open.
    Open,
    /// The user chose this path (for the writing modes: after the overwrite confirmation).
    Chosen(PathBuf),
    /// The user closed it without choosing.
    Cancelled,
}

/// Whether a mod file is usable by orb.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModStatus {
    Ready,
    /// Parses, but is not recrypted (docs/rbm.md section 12.4).
    NeedsRecrypt,
    /// Not an RBM file.
    Invalid(String),
}

impl ModStatus {
    /// Reads the mod at `path` the way `orb` does to decide whether it can load its samples.
    pub fn of(path: &Path) -> Self {
        let data = match orb_fs::read(path) {
            Ok(d) => d,
            Err(e) => return ModStatus::Invalid(format!("cannot read: {e}")),
        };
        let rbm = match rbm::Rbm::parse(data) {
            Ok(r) => r,
            Err(e) => return ModStatus::Invalid(e.to_string()),
        };
        match rbm::KeyTable::embedded(&rbm) {
            Some(t) if rbm.slots_covered(&t) => ModStatus::Ready,
            _ => ModStatus::NeedsRecrypt,
        }
    }
}

#[derive(Clone, Debug)]
struct Entry {
    name: String,
    path: PathBuf,
    dir: bool,
    size: u64,
}

pub struct Browser {
    mode: Mode,
    dir: PathBuf,
    path_text: String,
    name: String,
    format: ExportFormat,
    /// Save As: the song format buttons (this fork): `.rbs` instead of the default `.rbsx`.
    song_rbs: bool,
    show_all: bool,
    entries: Vec<Entry>,
    selected: Option<usize>,
    error: Option<String>,
    /// The errors of the settings writes (the recent-folder note, "Use as ... folder"): they
    /// are not about the dialog's input, the app shows them in its error box
    /// ([`Browser::take_failures`], task-130).
    failures: Vec<String>,
    /// A path that exists and waits for the overwrite confirmation.
    confirm: Option<PathBuf>,
    mods: HashMap<PathBuf, ModStatus>,
    scroll: f32,
    view_h: f32,
    /// The dialog's height without the list's (the header, the path, the options, the
    /// buttons), from the last frame: the list takes the rest of 80% of the screen.
    fixed_h: Option<f32>,
    /// Where the dialog was drawn in the last frame.
    card: Rect,
    scroll_to_selected: bool,
    first_frame: bool,
    /// Where the widgets were drawn in the last frame, by name (`row:NAME`, `place:LABEL`,
    /// `button:LABEL`): lets tests (and a UI test driver) click them.
    hits: Vec<(String, Rect)>,
    /// Only the list of songs (the web app's Open and Save As): no places or recent folders on
    /// the left; a chosen song can be renamed, deleted or shared under the list.
    songs_only: bool,
    /// The song dialogs' top folder (the web app's `/`): only [`TOP_FOLDERS`] are listed there.
    top: Option<PathBuf>,
    /// The song being renamed and the name typed for it.
    renaming: Option<(PathBuf, String)>,
    /// Rename has just started: its field takes the keyboard.
    rename_focus: bool,
    /// The song waiting for the delete confirmation.
    deleting: Option<PathBuf>,
    /// The songs renamed (to the new path) or deleted (`None`) since the last
    /// [`Browser::take_moved`]: the open song may be one of them.
    moved: Vec<(PathBuf, Option<PathBuf>)>,
    /// The songs to share since the last [`Browser::take_shares`] (the system's Share window).
    shares: Vec<PathBuf>,
}

impl Browser {
    /// A browser for `mode`, starting in the folder of the last file chosen in its kind (songs
    /// and export share one, mods have their own) while it exists, else the songs folder
    /// (songs, export) or the mods folder (mods) of `settings`, else the documents folder.
    pub fn new(mode: Mode, settings: &Settings) -> Self {
        let (last, configured) = match mode {
            Mode::ChooseMod => (&settings.last_mod_dir, &settings.mods_dir),
            _ => (&settings.last_song_dir, &settings.songs_dir),
        };
        let dir = [last, configured]
            .into_iter()
            .flatten()
            .find(|d| orb_fs::is_dir(d))
            .cloned()
            .unwrap_or_else(settings::documents_dir);
        // the web app: an export passes through its own folder on the way to the downloads
        #[cfg(target_arch = "wasm32")]
        let dir = if matches!(mode, Mode::Export) {
            PathBuf::from(crate::web::EXPORTS)
        } else {
            dir
        };
        let mut b = Self {
            mode,
            dir: dir.clone(),
            path_text: String::new(),
            name: String::new(),
            format: ExportFormat::Wav,
            song_rbs: false,
            show_all: false,
            entries: Vec::new(),
            selected: None,
            error: None,
            failures: Vec::new(),
            confirm: None,
            mods: HashMap::new(),
            scroll: 0.0,
            view_h: 0.0,
            fixed_h: None,
            card: Rect::NOTHING,
            scroll_to_selected: false,
            first_frame: true,
            hits: Vec::new(),
            songs_only: cfg!(target_arch = "wasm32")
                && matches!(mode, Mode::OpenSong | Mode::SaveSong),
            top: (cfg!(target_arch = "wasm32") && matches!(mode, Mode::OpenSong | Mode::SaveSong))
                .then(|| PathBuf::from("/")),
            renaming: None,
            rename_focus: false,
            deleting: None,
            moved: Vec::new(),
            shares: Vec::new(),
        };
        b.go(dir);
        b
    }

    /// Only the list of songs, with Rename, Delete and Share for the chosen one (the web app's
    /// song dialogs do this by themselves; tests ask for it).
    pub fn with_songs_only(mut self, on: bool) -> Self {
        self.songs_only = on;
        self
    }

    /// The folder where only [`TOP_FOLDERS`] are listed (the web app's `/`; tests choose
    /// another).
    pub fn with_top(mut self, dir: &Path) -> Self {
        self.top = Some(dir.to_path_buf());
        self.reload();
        self
    }

    /// An explicit start-folder override: starts in `dir` when it is a folder, whatever the
    /// settings remember. The app does not use it; tests do.
    pub fn with_dir(mut self, dir: &Path) -> Self {
        if orb_fs::is_dir(dir) {
            self.go(dir.to_path_buf());
        }
        self
    }

    /// The suggested file name of a writing mode ("song.rbs"); an export takes the format from
    /// its extension.
    pub fn with_name(mut self, name: &str) -> Self {
        self.name = name.to_string();
        let ext = Path::new(name).extension().and_then(|e| e.to_str());
        if let Some(f) = ExportFormat::from_extension(ext) {
            self.format = f;
        }
        if self.mode == Mode::SaveSong && ext.is_some_and(|e| e.eq_ignore_ascii_case("rbs")) {
            self.song_rbs = true;
        }
        self
    }

    /// Save As starting on the `.rbs` button instead of `.rbsx` (a song opened from an `.rbs`).
    pub fn with_song_rbs(mut self, rbs: bool) -> Self {
        self.song_rbs = rbs;
        self
    }

    /// The extension of the song format button that is on: `rbs` or `rbsx`.
    pub fn song_extension(&self) -> &'static str {
        if self.song_rbs {
            "rbs"
        } else {
            crate::rbsx::EXTENSION
        }
    }

    /// The song format buttons: chooses `.rbs` or `.rbsx` and puts that extension on the name.
    pub fn set_song_rbs(&mut self, rbs: bool) {
        self.song_rbs = rbs;
        let name = self.name.trim();
        if !name.is_empty() {
            let p = Path::new(name);
            let stem = match p.extension().and_then(|e| e.to_str()) {
                Some(e)
                    if e.eq_ignore_ascii_case("rbs")
                        || e.eq_ignore_ascii_case(crate::rbsx::EXTENSION) =>
                {
                    p.file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default()
                }
                _ => name.to_string(),
            };
            self.name = format!("{stem}.{}", self.song_extension());
        }
    }

    /// The rectangle a widget had in the last frame (`row:NAME`, `place:LABEL`,
    /// `recent:LABEL`, `button:LABEL`).
    /// Where the dialog was drawn in the last frame.
    pub fn rect(&self) -> Rect {
        self.card
    }

    pub fn hit(&self, name: &str) -> Option<Rect> {
        self.hits.iter().find(|(n, _)| n == name).map(|(_, r)| *r)
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The text of the dialog's error line, if any.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The path waiting for the overwrite confirmation, if any.
    pub fn pending_overwrite(&self) -> Option<&Path> {
        self.confirm.as_deref()
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn set_name(&mut self, name: &str) {
        self.name = name.to_string();
    }

    pub fn format(&self) -> ExportFormat {
        self.format
    }

    /// The listed entries' names, in order (folders first).
    pub fn names(&self) -> Vec<&str> {
        self.entries.iter().map(|e| e.name.as_str()).collect()
    }

    pub fn selected_name(&self) -> Option<&str> {
        self.selected.map(|i| self.entries[i].name.as_str())
    }

    pub fn set_show_all(&mut self, all: bool) {
        self.show_all = all;
        self.reload();
    }

    /// The extensions the mode lists (lowercase).
    fn extensions(&self) -> Vec<&'static str> {
        match self.mode {
            // the .rbsx keeps the GENERATE menu too (rbsx.rs)
            Mode::OpenSong | Mode::SaveSong => vec!["rbs", "rbsx"],
            Mode::Export => vec![self.format.extension()],
            Mode::ChooseMod => vec!["rbm"],
        }
    }

    /// Lists `dir` and makes it the current folder; on an error the folder stays and the error
    /// is shown.
    pub fn go(&mut self, dir: PathBuf) {
        let dir = clean(dir);
        match self.read_entries(&dir) {
            Ok(entries) => {
                self.dir = dir;
                self.path_text = self.dir.display().to_string();
                self.entries = entries;
                self.selected = None;
                self.scroll = 0.0;
                self.error = None;
                self.confirm = None;
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn reload(&mut self) {
        let dir = self.dir.clone();
        let keep = self.selected_name().map(str::to_string);
        self.go(dir);
        self.selected = keep.and_then(|n| self.entries.iter().position(|e| e.name == n));
    }

    fn read_entries(&self, dir: &Path) -> Result<Vec<Entry>, String> {
        let rd =
            orb_fs::read_dir(dir).map_err(|e| format!("{}: cannot open: {e}", dir.display()))?;
        let exts = self.extensions();
        let top = self.top.as_deref() == Some(dir);
        let mut out = Vec::new();
        for e in rd {
            let Some(name) = e.path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            // (a link to a folder is a folder: `orb_fs::read_dir` follows links)
            let path = e.path.clone();
            let dir = e.is_dir;
            if top && !(dir && TOP_FOLDERS.contains(&name.as_str())) {
                continue;
            }
            if !dir && !self.show_all {
                let ext = path
                    .extension()
                    .and_then(|x| x.to_str())
                    .map(str::to_ascii_lowercase);
                if !ext.is_some_and(|x| exts.contains(&x.as_str())) {
                    continue;
                }
            }
            out.push(Entry {
                name,
                path,
                dir,
                size: e.len,
            });
        }
        out.sort_by_key(|e| (!e.dir, e.name.to_lowercase()));
        Ok(out)
    }

    /// Goes to the parent folder, selecting the folder that was left.
    pub fn up(&mut self) {
        let Some(parent) = self.dir.parent().map(Path::to_path_buf) else {
            return;
        };
        let left = self
            .dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned());
        self.go(parent);
        self.selected = left.and_then(|n| self.entries.iter().position(|e| e.name == n));
        self.scroll_to_selected = true;
    }

    /// Moves the selection by `delta` rows (clamped); `None` selects the first or last.
    pub fn move_selection(&mut self, delta: isize) {
        if self.entries.is_empty() {
            return;
        }
        let last = self.entries.len() as isize - 1;
        let from = self
            .selected
            .map_or(if delta > 0 { -1 } else { last + 1 }, |i| i as isize);
        self.select((from + delta).clamp(0, last) as usize);
    }

    pub fn select(&mut self, i: usize) {
        self.selected = Some(i);
        self.scroll_to_selected = true;
        self.confirm = None;
        self.renaming = None;
        self.deleting = None;
        self.error = None;
        let e = &self.entries[i];
        if !e.dir && self.mode.writes() {
            self.name = e.name.clone();
            if let Some(f) = ExportFormat::of_path(&e.path) {
                self.format = f;
            }
        }
    }

    /// Selects the first entry after the selection whose name starts with `prefix`
    /// (case-insensitive).
    pub fn type_ahead(&mut self, prefix: &str) {
        let p = prefix.to_lowercase();
        let n = self.entries.len();
        let start = self.selected.map_or(0, |i| i + 1);
        if let Some(i) = (0..n)
            .map(|k| (start + k) % n)
            .find(|&i| self.entries[i].name.to_lowercase().starts_with(&p))
        {
            self.select(i);
        }
    }

    /// Replaces the extension of the name with the one of `format` (the export format buttons).
    pub fn set_format(&mut self, format: ExportFormat) {
        self.format = format;
        if !self.name.is_empty() {
            let stem = Path::new(&self.name)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.name = format!("{stem}.{}", format.extension());
        }
        self.reload();
    }

    /// Enter on the path bar: a folder is entered, a file is chosen.
    pub fn go_to_text(&mut self, settings: &mut Settings) -> Poll {
        let text = self.path_text.trim();
        let p = expand_home(text);
        let p = if p.is_relative() { self.dir.join(p) } else { p };
        if orb_fs::is_dir(&p) {
            self.go(p);
            Poll::Open
        } else if orb_fs::is_file(&p) && !self.mode.writes() {
            self.finish(p, settings)
        } else if orb_fs::is_file(&p) {
            self.error = Some(format!(
                "{text} is a file; type its name in the Name field, or enter a folder here."
            ));
            Poll::Open
        } else {
            self.error = Some(format!("{}: no such folder", text));
            Poll::Open
        }
    }

    /// Enter (or a double click) on the list: enters the selected folder, accepts the selected
    /// file or the typed name.
    pub fn activate(&mut self, settings: &mut Settings) -> Poll {
        if let Some(i) = self.selected
            && self.entries[i].dir
        {
            let p = self.entries[i].path.clone();
            self.go(p);
            return Poll::Open;
        }
        self.accept(settings)
    }

    /// The path the dialog would choose now, or why it cannot.
    pub fn target(&self) -> Result<PathBuf, String> {
        if !self.mode.writes() {
            return match self.selected.map(|i| &self.entries[i]) {
                Some(e) if !e.dir => Ok(e.path.clone()),
                _ => Err("Select a file first.".into()),
            };
        }
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Type a file name.".into());
        }
        if let Some(c) = name
            .chars()
            .find(|c| c.is_control() || "/\\:*?\"<>|".contains(*c))
        {
            return Err(format!("The name cannot contain {c:?}."));
        }
        let ext = Path::new(name).extension().and_then(|e| e.to_str());
        let name = match self.mode {
            // a name with .rbs or .rbsx keeps it; any other gets the extension of the format
            // button that is on (.rbsx by default, which keeps the GENERATE menu too, rbsx.rs)
            Mode::SaveSong => {
                if ext.is_some_and(|e| {
                    e.eq_ignore_ascii_case("rbs") || e.eq_ignore_ascii_case(crate::rbsx::EXTENSION)
                }) {
                    name.to_string()
                } else {
                    format!("{name}.{}", self.song_extension())
                }
            }
            _ => match (ext, ExportFormat::from_extension(ext)) {
                (_, Some(_)) => name.to_string(),
                (None, _) => format!("{name}.{}", self.format.extension()),
                (Some(_), None) => {
                    return Err("The extension must be .wav, .flac or .ogg.".into());
                }
            },
        };
        Ok(self.dir.join(name))
    }

    /// Validates the target and chooses it; an existing file of a writing mode first asks
    /// (see [`Browser::pending_overwrite`]).
    pub fn accept(&mut self, settings: &mut Settings) -> Poll {
        let path = match self.target() {
            Ok(p) => p,
            Err(e) => {
                self.error = Some(e);
                return Poll::Open;
            }
        };
        if self.mode.writes() {
            if orb_fs::is_dir(&path) {
                self.error = Some(format!("{} is a folder.", path.display()));
                return Poll::Open;
            }
            if !orb_fs::is_dir(&self.dir) {
                self.error = Some(format!(
                    "{}: the folder does not exist.",
                    self.dir.display()
                ));
                return Poll::Open;
            }
            if orb_fs::readonly(&self.dir) {
                self.error = Some(format!("{}: the folder is read-only.", self.dir.display()));
                return Poll::Open;
            }
            if orb_fs::exists(&path) {
                self.error = None;
                self.confirm = Some(path);
                return Poll::Open;
            }
        }
        self.finish(path, settings)
    }

    /// Yes to the overwrite question.
    pub fn confirm_overwrite(&mut self, settings: &mut Settings) -> Poll {
        match self.confirm.take() {
            Some(p) => self.finish(p, settings),
            None => Poll::Open,
        }
    }

    /// No to the overwrite question.
    pub fn decline_overwrite(&mut self) {
        self.confirm = None;
    }

    /// The chosen song (not a folder).
    fn chosen_song(&self) -> Option<PathBuf> {
        let e = &self.entries[self.selected?];
        (!e.dir).then(|| e.path.clone())
    }

    /// Rename: the chosen song's name becomes a field to type in.
    pub fn start_rename(&mut self) {
        if let Some(p) = self.chosen_song() {
            let name = p
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into());
            self.deleting = None;
            self.error = None;
            self.renaming = Some((p, name));
            self.rename_focus = true;
        }
    }

    /// The name typed for the song being renamed.
    pub fn set_rename_text(&mut self, name: &str) {
        if let Some((_, n)) = &mut self.renaming {
            *n = name.to_string();
        }
    }

    /// Whether a song is being renamed.
    pub fn renaming(&self) -> bool {
        self.renaming.is_some()
    }

    /// Back from Rename, nothing renamed.
    pub fn cancel_rename(&mut self) {
        self.renaming = None;
        self.error = None;
    }

    /// OK on Rename: the song gets the typed name (its own extension when the name has none of
    /// a song); a bad name or one taken is shown and the field stays.
    pub fn finish_rename(&mut self) {
        let Some((from, typed)) = self.renaming.clone() else {
            return;
        };
        let name = typed.trim();
        if name.is_empty() {
            self.error = Some("Type a name.".into());
            return;
        }
        if let Some(c) = name
            .chars()
            .find(|c| c.is_control() || "/\\:*?\"<>|".contains(*c))
        {
            self.error = Some(format!("The name cannot contain {c:?}."));
            return;
        }
        let song = |e: &str| e.eq_ignore_ascii_case("rbs") || e.eq_ignore_ascii_case("rbsx");
        let name = match Path::new(name).extension().and_then(|e| e.to_str()) {
            Some(e) if song(e) => name.to_string(),
            _ => match from.extension().and_then(|e| e.to_str()) {
                Some(e) => format!("{name}.{e}"),
                None => name.to_string(),
            },
        };
        let to = from.with_file_name(&name);
        if to == from {
            self.cancel_rename();
            return;
        }
        if orb_fs::exists(&to) {
            self.error = Some(format!("{name} already exists."));
            return;
        }
        if let Err(e) = orb_fs::rename(&from, &to) {
            self.error = Some(format!("{}: cannot rename: {e}", from.display()));
            return;
        }
        self.renaming = None;
        self.error = None;
        self.moved.push((from, Some(to)));
        self.go(self.dir.clone());
        if let Some(i) = self.entries.iter().position(|e| e.name == name) {
            self.select(i);
        }
    }

    /// Delete: asks first.
    pub fn ask_delete(&mut self) {
        if let Some(p) = self.chosen_song() {
            self.renaming = None;
            self.error = None;
            self.deleting = Some(p);
        }
    }

    /// The song waiting for the delete confirmation, if any.
    pub fn pending_delete(&self) -> Option<&Path> {
        self.deleting.as_deref()
    }

    /// Yes to the delete question: the song is gone.
    pub fn confirm_delete(&mut self) {
        let Some(p) = self.deleting.take() else {
            return;
        };
        if let Err(e) = orb_fs::remove_file(&p) {
            self.error = Some(format!("{}: cannot delete: {e}", p.display()));
            return;
        }
        self.moved.push((p, None));
        self.go(self.dir.clone());
    }

    /// No to the delete question.
    pub fn decline_delete(&mut self) {
        self.deleting = None;
    }

    /// Share: the chosen song goes to the system's Share window ([`Browser::take_shares`]).
    pub fn share(&mut self) {
        if let Some(p) = self.chosen_song() {
            self.shares.push(p);
        }
    }

    /// The songs renamed (to the new path) or deleted (`None`) since the last call.
    pub fn take_moved(&mut self) -> Vec<(PathBuf, Option<PathBuf>)> {
        std::mem::take(&mut self.moved)
    }

    /// The songs to share since the last call.
    pub fn take_shares(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.shares)
    }

    fn finish(&mut self, path: PathBuf, settings: &mut Settings) -> Poll {
        if self.mode == Mode::ChooseMod {
            match ModStatus::of(&path) {
                ModStatus::Ready => {}
                ModStatus::NeedsRecrypt => {
                    self.error = Some(format!(
                        "{}: not recrypted. Run `orb mod recrypt --rb20ful RB20FUL.DAT FILE \
                         -o OUT.rbm` once and choose OUT.rbm.",
                        path.display()
                    ));
                    return Poll::Open;
                }
                ModStatus::Invalid(e) => {
                    self.error = Some(format!("{}: {e}", path.display()));
                    return Poll::Open;
                }
            }
        } else if !self.mode.writes() && !orb_fs::is_file(&path) {
            self.error = Some(format!("{}: no such file.", path.display()));
            return Poll::Open;
        }
        if let Some(dir) = path.parent() {
            settings.note_recent(dir);
            let last = match self.mode {
                Mode::ChooseMod => &mut settings.last_mod_dir,
                _ => &mut settings.last_song_dir,
            };
            *last = Some(dir.to_path_buf());
            if let Err(e) = settings.save() {
                // The choice stands; the failed note does not block it, the app shows it.
                self.failures.push(e);
            }
        }
        Poll::Chosen(path)
    }

    fn mod_status(&mut self, path: &Path) -> ModStatus {
        self.mods
            .entry(path.to_path_buf())
            .or_insert_with(|| ModStatus::of(path))
            .clone()
    }

    /// Draws the dialog over the app and handles its input for one frame.
    pub fn show(&mut self, ctx: &Context, settings: &mut Settings) -> Poll {
        let name_id = Id::unique("orb_browser_name");
        let path_id = Id::unique("orb_browser_path");
        let rename_id = Id::unique("orb_browser_rename");
        let mut poll = Poll::Open;
        let screen = ctx.content_rect();
        let width = (screen.width() - 24.0).clamp(300.0, 640.0);
        // the list as tall as the side panel needs (`.file-list`'s flex-grow), within the
        // screen: the header, the path, the options and the buttons take the rest
        let side_h = if self.songs_only {
            0.0
        } else {
            side_height(settings, 1.0)
        };
        let around = PAD + PATH_H + 10.0 + PAD;
        // Only the list's height gives: the dialog is at most 80% of the screen high, the
        // header, the path, the options and the buttons keep their fixed sizes (measured in the
        // last frame) and the list scrolls in what is left.
        let fixed = self.fixed_h.unwrap_or(260.0);
        let list_h = (side_h - around)
            .max(270.0)
            .min(screen.height() * 0.8 - fixed)
            .max(row_h() + 20.0)
            // the side panel's least (its places packed to 60%, over its two buttons): only
            // the file list scrolls, so a low screen may take the dialog over 80%, not over the
            // screen
            .max(if self.songs_only {
                0.0
            } else {
                (side_height(settings, 0.6) - around).min(screen.height() - 20.0 - fixed)
            });

        self.hits.clear();
        // Keys first, so the widgets do not take them.
        let path_focus = ctx.memory(|m| m.has_focus(path_id));
        let name_focus = ctx.memory(|m| m.has_focus(name_id));
        let typing = path_focus || name_focus || self.renaming.is_some();
        let key = |k: Key, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
        if self.deleting.is_some() {
            // as the overwrite question: only Y deletes
            let yes = key(Key::Y, Modifiers::NONE);
            let no = key(Key::Enter, Modifiers::NONE)
                || key(Key::Escape, Modifiers::NONE)
                || key(Key::N, Modifiers::NONE);
            ctx.input_mut(|i| i.events.retain(|e| !matches!(e, Event::Text(_))));
            if yes {
                self.confirm_delete();
            } else if no {
                self.decline_delete();
            }
        } else if self.renaming.is_some() {
            // Enter is the field's (`Browser::song_actions`): it ends the typing first
            if key(Key::Escape, Modifiers::NONE) {
                self.cancel_rename();
            }
        } else if self.confirm.is_some() {
            // The safe answer is the default: Enter, Esc and N go back, only Y replaces. The
            // typed letters must not reach the Name field behind the question.
            let yes = key(Key::Y, Modifiers::NONE);
            let no = key(Key::Enter, Modifiers::NONE)
                || key(Key::Escape, Modifiers::NONE)
                || key(Key::N, Modifiers::NONE);
            ctx.input_mut(|i| i.events.retain(|e| !matches!(e, Event::Text(_))));
            if yes {
                poll = self.confirm_overwrite(settings);
            } else if no {
                self.decline_overwrite();
            }
        } else {
            if key(Key::Escape, Modifiers::NONE) {
                return Poll::Cancelled;
            }
            if key(Key::ArrowDown, Modifiers::NONE) {
                self.move_selection(1);
            }
            if key(Key::ArrowUp, Modifiers::NONE) {
                self.move_selection(-1);
            }
            let page = (self.view_h / (row_h() + ROW_GAP)).max(2.0) as isize - 1;
            if key(Key::PageDown, Modifiers::NONE) {
                self.move_selection(page);
            }
            if key(Key::PageUp, Modifiers::NONE) {
                self.move_selection(-page);
            }
            if !typing && key(Key::Home, Modifiers::NONE) && !self.entries.is_empty() {
                self.select(0);
            }
            if !typing && key(Key::End, Modifiers::NONE) && !self.entries.is_empty() {
                self.select(self.entries.len() - 1);
            }
            if key(Key::ArrowUp, Modifiers::ALT)
                || (!typing && key(Key::Backspace, Modifiers::NONE))
            {
                self.up();
            }
            if ctx.input_mut(|i| i.consume_shortcut(&shortcuts::EDIT_PATH)) {
                ctx.memory_mut(|m| m.request_focus(path_id));
            }
            if key(Key::Enter, Modifiers::NONE) {
                poll = if path_focus {
                    self.go_to_text(settings)
                } else if name_focus {
                    self.accept(settings)
                } else {
                    self.activate(settings)
                };
            }
            if !typing {
                let typed: String = ctx.input(|i| {
                    i.events
                        .iter()
                        .filter_map(|e| match e {
                            Event::Text(t) => Some(t.as_str()),
                            _ => None,
                        })
                        .collect()
                });
                if !typed.trim().is_empty() {
                    self.type_ahead(typed.trim());
                }
            }
        }
        if poll != Poll::Open {
            return poll;
        }

        // the user's open-song-dialog.html and save-song-dialog.html (dialog_style.rs)
        let modal = Modal::new(Id::unique("orb_browser"))
            .frame(Frame::NONE)
            .backdrop_color(Color32::from_black_alpha(170));
        let first = std::mem::take(&mut self.first_frame);
        let resp = modal.show(ctx, |ui| {
            style::card(ui, width, |ui| {
                style::header(ui, self.mode.title());
                Frame::new()
                    .inner_margin(Margin::symmetric(style::PAD, 0))
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            // the side panel as tall as the path, the list and their margins
                            let body_h = PAD + PATH_H + 10.0 + list_h + PAD;
                            if !self.songs_only {
                                self.sidebar(ui, settings, body_h);
                            }
                            let main = Frame::new().inner_margin(Margin {
                                left: if self.songs_only { 0 } else { style::PAD },
                                right: 0,
                                top: style::PAD,
                                bottom: style::PAD,
                            });
                            let r = main.show(ui, |ui| {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 10.0;
                                    self.path_row(ui, path_id);
                                    if self.draw_list(ui, list_h) {
                                        poll = self.activate(settings);
                                    }
                                });
                            });
                            if !self.songs_only {
                                // `.main`'s border-left
                                let rect = r.response.rect;
                                ui.painter().vline(
                                    rect.left() + 0.5,
                                    rect.top()..=rect.bottom(),
                                    Stroke::new(1.0, style::LINE),
                                );
                            }
                        });
                    });
                style::line(ui);
                Frame::new()
                    .inner_margin(Margin::same(style::PAD))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 10.0;
                        if self.songs_only {
                            self.song_actions(ui, rename_id);
                        }
                        if self.mode.writes() {
                            self.name_row(ui, name_id);
                            if first {
                                ui.memory_mut(|m| m.request_focus(name_id));
                            }
                        }
                        self.view_options(ui);
                    });
                self.buttons(ui, settings, &mut poll);
            });
        });
        self.card = resp.response.rect;
        let card_h = self.card.height();
        let fixed = card_h - list_h;
        if self.fixed_h.is_none_or(|f| (f - fixed).abs() > 0.5) {
            // the parts' sizes changed (the first frame, a message under the list): once more
            self.fixed_h = Some(fixed);
            ctx.request_repaint();
        }
        if resp.should_close() && self.confirm.is_none() && poll == Poll::Open {
            return Poll::Cancelled;
        }
        poll
    }

    /// Under the list (the web app's song dialogs): Rename, Delete and Share for the chosen
    /// song, or the name field of Rename, or the delete question.
    fn song_actions(&mut self, ui: &mut Ui, rename_id: Id) {
        let name = |p: &Path| {
            p.file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into())
        };
        if let Some(p) = self.deleting.clone() {
            ui.colored_label(AMBER, format!("Delete {}? It cannot be undone.", name(&p)));
            ui.horizontal(|ui| {
                let yes = ui.button("Delete  (Y)");
                self.hits.push(("button:Delete song".into(), yes.rect));
                if yes.clicked() {
                    self.confirm_delete();
                }
                let back = ui.button("Back  (Enter, Esc, N)");
                self.hits.push(("button:Back".into(), back.rect));
                if back.clicked() {
                    self.decline_delete();
                }
            });
            return;
        }
        if let Some((p, mut text)) = self.renaming.clone() {
            let mut done = false;
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Rename {}", name(&p))).color(style::TEXT_DIM));
                let w = (ui.available_width() - 120.0).max(60.0);
                let r = ui.add(
                    TextEdit::singleline(&mut text)
                        .id(rename_id)
                        .desired_width(w),
                );
                if std::mem::take(&mut self.rename_focus) {
                    r.request_focus();
                    // the name without its extension is selected: typing replaces it
                    let stem = Path::new(&text)
                        .file_stem()
                        .map_or(0, |s| s.to_string_lossy().chars().count());
                    let mut st = egui::text_edit::TextEditState::load(ui.ctx(), rename_id)
                        .unwrap_or_default();
                    let range = egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(stem),
                    );
                    st.cursor.set_char_range(Some(range));
                    st.store(ui.ctx(), rename_id);
                }
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let ok = ui.button("OK");
                self.hits.push(("button:OK".into(), ok.rect));
                done = ok.clicked() || enter;
                let back = ui.button("Cancel");
                self.hits.push(("button:Cancel rename".into(), back.rect));
                if back.clicked() {
                    self.renaming = None;
                }
            });
            if self.renaming.is_some() {
                self.set_rename_text(&text);
                if done {
                    self.finish_rename();
                }
            }
            return;
        }
        let song = self.chosen_song().is_some();
        ui.horizontal(|ui| {
            for label in ["Rename", "Delete", "Share"] {
                let b = ui.add_enabled(song, egui::Button::new(label));
                self.hits.push((format!("button:{label}"), b.rect));
                if b.clicked() {
                    match label {
                        "Rename" => self.start_rename(),
                        "Delete" => self.ask_delete(),
                        _ => self.share(),
                    }
                }
            }
        });
    }

    /// Up and the path field (`.folder-nav`).
    fn path_row(&mut self, ui: &mut Ui, path_id: Id) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let up = ui.add_enabled_ui(self.dir.parent().is_some(), |ui| {
                style::button(ui, "Up", false)
            });
            if up
                .inner
                .on_hover_text("Parent folder (Backspace, Alt+Up)")
                .clicked()
            {
                self.up();
            }
            let r = ui.add(
                TextEdit::singleline(&mut self.path_text)
                    .id(path_id)
                    .text_color(style::TEXT_DIM)
                    .margin(Margin::same(7))
                    .desired_width(f32::INFINITY),
            );
            let tip = format!(
                "{} edits the path; Enter goes there",
                shortcuts::text(ui.ctx(), &shortcuts::EDIT_PATH)
            );
            r.on_hover_text(tip);
        });
    }

    /// The places, the recent folders and the two folder buttons (`.side-panel`), `height`
    /// tall (it scrolls when they need more).
    fn sidebar(&mut self, ui: &mut Ui, settings: &mut Settings, height: f32) {
        let size = Vec2::new(SIDE_W + PAD, height);
        ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
            ui.set_min_size(size);
            Frame::new()
                .inner_margin(Margin {
                    left: 0,
                    right: style::PAD,
                    top: 10,
                    bottom: style::PAD,
                })
                .show(ui, |ui| {
                    ui.set_width(SIDE_W);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    // a low window packs the places closer, down to 60%: only the file list
                    // scrolls
                    let rows = places(settings).len() + settings.recent.len().max(1);
                    let k = ((height - SIDE_FIXED) / side_lists_h(rows)).clamp(0.6, 1.0);
                    // (on a very low screen, packed, they scroll: the dialog stays on it)
                    egui::ScrollArea::vertical()
                        .id_salt("orb_browser_side")
                        .max_height((height - SIDE_FIXED).max(row_h()))
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = ROW_GAP * k;
                            self.side_entries(ui, settings, k);
                        });
                    ui.add_space(20.0);
                    self.side_buttons(ui, settings);
                });
        });
    }

    /// The places and the recent folders, their rows and gaps `k` of their full size.
    fn side_entries(&mut self, ui: &mut Ui, settings: &mut Settings, k: f32) {
        let places = places(settings);
        section(ui, "Places", k);
        for (label, p) in places {
            let r = side_row(ui, &label, self.dir == p, k).on_hover_text(p.display().to_string());
            self.hits.push((format!("place:{label}"), r.rect));
            if r.clicked() {
                self.go(p);
            }
        }
        ui.add_space(SECTION_GAP * k);
        section(ui, "Recent folders", k);
        let recent = settings.recent.clone();
        if recent.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.label(RichText::new("none yet").color(style::TEXT_DIM));
            });
        }
        for p in recent {
            let label = p.file_name().map_or_else(
                || p.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            let r = side_row(ui, &label, self.dir == p, k).on_hover_text(p.display().to_string());
            self.hits.push((format!("recent:{label}"), r.rect));
            if r.clicked() {
                self.go(p);
            }
        }
    }

    /// Use as songs folder and Use as mods folder, one under the other.
    fn side_buttons(&mut self, ui: &mut Ui, settings: &mut Settings) {
        ui.spacing_mut().item_spacing.y = 8.0;
        // the two lines of their text centered, as in the user's dialog
        let wide = |ui: &mut Ui, text: &str| {
            let (rect, r) =
                ui.allocate_exact_size(Vec2::new(SIDE_W, SIDE_BUTTON_H), Sense::click());
            let v = ui.style().interact(&r);
            ui.painter()
                .rect_filled(rect, v.corner_radius, v.weak_bg_fill);
            let font = egui::TextStyle::Button.resolve(ui.style());
            let mut job = egui::text::LayoutJob::simple(
                text.to_owned(),
                font,
                style::TEXT,
                rect.width() - 16.0,
            );
            job.halign = Align::Center;
            let galley = ui.painter().layout_job(job);
            let at = egui::pos2(rect.center().x, rect.center().y - galley.size().y / 2.0);
            ui.painter().galley(at, galley, style::TEXT);
            r
        };
        let b = wide(ui, "Use as songs folder");
        self.hits
            .push(("button:Use as songs folder".into(), b.rect));
        if b.clicked() {
            settings.songs_dir = Some(self.dir.clone());
            self.save_settings(settings);
        }
        let b = wide(ui, "Use as mods folder");
        self.hits.push(("button:Use as mods folder".into(), b.rect));
        if b.clicked() {
            settings.mods_dir = Some(self.dir.clone());
            self.save_settings(settings);
        }
    }

    fn save_settings(&mut self, settings: &Settings) {
        if let Err(e) = settings.save() {
            self.failures.push(e);
        }
    }

    /// The errors of the settings writes since the last call. The inline error line stays for
    /// what is wrong with the dialog's input ("not a folder", "no such file", read-only).
    pub fn take_failures(&mut self) -> Vec<String> {
        std::mem::take(&mut self.failures)
    }

    /// Draws the list; true when a row was double clicked.
    fn draw_list(&mut self, ui: &mut Ui, height: f32) -> bool {
        let mut activated = false;
        let mut clicked = None;
        let n = self.entries.len();
        ui.allocate_ui(Vec2::new(ui.available_width(), height), |ui| {
            // `.file-list`: a near black box, 10 px inside it
            let well = Frame::new()
                .fill(style::WELL)
                .corner_radius(style::BUTTON_ROUND)
                .inner_margin(Margin {
                    left: 10,
                    right: 10,
                    top: 12,
                    bottom: 12,
                });
            well.show(ui, |ui| {
                let height = height - 24.0;
                // the user's dialog: 32 px rows 2 px apart
                ui.spacing_mut().item_spacing.y = ROW_GAP;
                ui.set_min_size(Vec2::new(ui.available_width(), height));
                let mut area = egui::ScrollArea::vertical()
                    .id_salt("orb_browser_list")
                    .auto_shrink([false, false])
                    .max_height(height);
                if self.scroll_to_selected {
                    if let Some(i) = self.selected {
                        let top = i as f32 * (row_h() + ROW_GAP);
                        let mut off = self.scroll;
                        if top < off {
                            off = top;
                        } else if top + row_h() > off + self.view_h {
                            off = top + row_h() - self.view_h;
                        }
                        area = area.vertical_scroll_offset(off.max(0.0));
                    }
                    self.scroll_to_selected = false;
                }
                let out = area.show_rows(ui, row_h(), n, |ui, range| {
                    for i in range {
                        let e = self.entries[i].clone();
                        let is_mod = self.mode == Mode::ChooseMod && !e.dir;
                        let status = is_mod.then(|| self.mod_status(&e.path));
                        let (rect, r) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), row_h()),
                            Sense::click(),
                        );
                        self.hits.push((format!("row:{}", e.name), rect));
                        let round = style::ROW_ROUND;
                        if self.selected == Some(i) {
                            ui.painter().rect_filled(rect, round, style::LINE);
                        } else if r.hovered() {
                            ui.painter().rect_filled(rect, round, style::ROW_HOVER);
                        }
                        let font = egui::FontId::proportional(style::SIZE);
                        let (label, color) = if e.dir {
                            (format!("{}/", e.name), style::CHOSEN)
                        } else if matches!(status, Some(ModStatus::NeedsRecrypt)) {
                            (e.name.clone(), AMBER)
                        } else if matches!(status, Some(ModStatus::Invalid(_))) {
                            (e.name.clone(), RED)
                        } else {
                            (e.name.clone(), style::TEXT)
                        };
                        let p = ui.painter();
                        p.text(
                            rect.left_center() + Vec2::new(8.0, 0.0),
                            egui::Align2::LEFT_CENTER,
                            label,
                            font.clone(),
                            color,
                        );
                        let right = match &status {
                            Some(ModStatus::NeedsRecrypt) => {
                                Some(("needs orb mod recrypt".to_string(), AMBER))
                            }
                            Some(ModStatus::Invalid(_)) => Some(("not a mod".to_string(), RED)),
                            _ if !e.dir => Some((human_size(e.size), style::TEXT_DIM)),
                            _ => None,
                        };
                        if let Some((t, c)) = right {
                            p.text(
                                rect.right_center() - Vec2::new(8.0, 0.0),
                                egui::Align2::RIGHT_CENTER,
                                t,
                                egui::FontId::proportional(11.0),
                                c,
                            );
                        }
                        if r.clicked() {
                            clicked = Some(i);
                        }
                        if r.double_clicked() {
                            activated = true;
                        }
                    }
                });
                self.scroll = out.state.clamped_offset().y;
                self.view_h = out.inner_rect.height();
                if n == 0 {
                    ui.painter().text(
                        out.inner_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "no matching files",
                        egui::FontId::proportional(style::SIZE),
                        style::TEXT_DIM,
                    );
                }
            });
        });
        if let Some(i) = clicked {
            // A click does not move the view: the row is under the pointer already.
            self.select(i);
            self.scroll_to_selected = false;
        }
        activated
    }

    /// The name field of Save As and Export, and the formats beside it (`.file-options`).
    fn name_row(&mut self, ui: &mut Ui, name_id: Id) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(RichText::new("Name").color(style::TEXT_DIM));
            let w = ui.available_width()
                - match self.mode {
                    Mode::Export => 190.0,
                    Mode::SaveSong => 128.0,
                    _ => 0.0,
                };
            ui.add(
                TextEdit::singleline(&mut self.name)
                    .id(name_id)
                    .text_color(style::TEXT_DIM)
                    .margin(Margin::same(7))
                    .desired_width(w.max(60.0)),
            );
            if self.mode == Mode::Export {
                for f in ExportFormat::ALL {
                    // the web app has no Ogg Vorbis encoder (orb-cli's encode.rs)
                    if cfg!(target_arch = "wasm32") && f == ExportFormat::Ogg {
                        continue;
                    }
                    let on = self.format == f;
                    if style::button(ui, f.extension(), on).clicked() && !on {
                        self.set_format(f);
                    }
                }
            }
            // the song format (this fork): .rbsx keeps the GENERATE and LFO settings, .rbs is
            // the original's format
            if self.mode == Mode::SaveSong {
                for (rbs, label) in [(false, ".rbsx"), (true, ".rbs")] {
                    let on = self.song_rbs == rbs;
                    let r = style::button(ui, label, on).on_hover_text(if rbs {
                        "ReBirth song: the original's format, without the GENERATE and LFO \
                         settings"
                    } else {
                        "ORB-338X song: keeps the GENERATE and LFO settings too"
                    });
                    self.hits.push((format!("button:{label}"), r.rect));
                    if r.clicked() && !on {
                        self.set_song_rbs(rbs);
                    }
                }
            }
        });
    }

    /// All files and the extensions shown (`.view-options`), the overwrite question, the
    /// error line.
    fn view_options(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let mut all = self.show_all;
            let text = RichText::new("All files").color(style::TEXT_DIM);
            if ui.checkbox(&mut all, text).changed() {
                self.set_show_all(all);
            }
            let exts = self
                .extensions()
                .iter()
                .map(|e| format!("*.{e}"))
                .collect::<Vec<_>>();
            ui.label(
                RichText::new(exts.join(", "))
                    .color(style::TEXT_DIM)
                    .size(SMALL),
            );
        });
        if let Some(path) = &self.confirm {
            ui.colored_label(
                AMBER,
                format!(
                    "{} already exists. Replace it?",
                    path.file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
                ),
            );
        } else if let Some(e) = &self.error {
            ui.colored_label(RED, e.as_str());
        }
    }

    /// The dialog's buttons (`.actions`): Cancel and the mode's button, or the answers of the
    /// overwrite question.
    fn buttons(&mut self, ui: &mut Ui, settings: &mut Settings, poll: &mut Poll) {
        style::actions(ui, |ui| {
            if self.confirm.is_some() {
                let back = style::button(ui, "Back  (Enter, Esc, N)", false);
                self.hits.push(("button:Back".into(), back.rect));
                if back.clicked() {
                    self.decline_overwrite();
                }
                let replace = style::button(ui, "Replace  (Y)", true);
                self.hits.push(("button:Replace".into(), replace.rect));
                if replace.clicked() {
                    *poll = self.confirm_overwrite(settings);
                }
                return;
            }
            if style::button(ui, self.mode.button(), true).clicked() {
                *poll = self.activate(settings);
            }
            if style::button(ui, "Cancel", false).clicked() {
                *poll = Poll::Cancelled;
            }
        });
    }
}

/// A section title of the side panel (`.section-title`): small, bold, light grey.
/// The side panel's places: Songs, Mods, Documents (the web app: Exports, and Computer when a
/// folder is mounted) and Home.
fn places(settings: &Settings) -> Vec<(String, PathBuf)> {
    let mut places: Vec<(String, PathBuf)> = Vec::new();
    let songs = settings
        .songs_dir
        .clone()
        .unwrap_or_else(settings::documents_dir);
    let mods = settings
        .mods_dir
        .clone()
        .unwrap_or_else(settings::documents_dir);
    places.push(("Songs".into(), songs));
    places.push(("Mods".into(), mods));
    // the web app's disk has no Documents; its exports pass through their own folder
    if cfg!(target_arch = "wasm32") {
        #[cfg(target_arch = "wasm32")]
        {
            places.push(("Exports".into(), PathBuf::from(crate::web::EXPORTS)));
            if let Some(c) = crate::web::mounted() {
                places.insert(0, ("Computer".into(), c));
            }
        }
    } else {
        places.push(("Documents".into(), settings::documents_dir()));
    }
    if let Some(h) = settings::home_dir() {
        places.push(("Home".into(), h));
    }
    places
}

/// The side panel's height with its places and recent folders `k` of their full size (the
/// user's save-song-dialog: 32 px rows 2 px apart, 30 px section titles).
fn side_height(settings: &Settings, k: f32) -> f32 {
    let rows = places(settings).len() + settings.recent.len().max(1);
    SIDE_FIXED + k * side_lists_h(rows)
}

/// The places and the recent folders at their full size: two titles, the space between them,
/// the rows.
fn side_lists_h(rows: usize) -> f32 {
    2.0 * (SECTION_H + ROW_GAP) + SECTION_GAP + rows as f32 * (row_h() + ROW_GAP) - ROW_GAP
}

fn section(ui: &mut Ui, text: &str, k: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(SIDE_W, SECTION_H * k), Sense::hover());
    ui.painter().text(
        egui::pos2(rect.left() + 8.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        egui::FontId::new(SECTION, style::bold()),
        style::TEXT_DIM,
    );
}

/// A place of the side panel (`.side-panel li`): white, `#404040` under the pointer, and
/// amber on it when it is the folder shown.
fn side_row(ui: &mut Ui, text: &str, chosen: bool, k: f32) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::new(SIDE_W, row_h() * k), Sense::click());
    if chosen || r.hovered() {
        ui.painter()
            .rect_filled(rect, style::ROW_ROUND, style::LINE);
    }
    let color = if chosen { style::CHOSEN } else { style::TEXT };
    let font = egui::FontId::proportional(style::SIZE);
    let galley = ui
        .painter()
        .layout(text.to_owned(), font, color, rect.width() - 16.0);
    let at = egui::pos2(rect.left() + 8.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().with_clip_rect(rect).galley(at, galley, color);
    r
}

/// `/a/b/../c` without the dots, so the path bar stays short (no link resolution).
fn clean(p: PathBuf) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                if !out.pop() {
                    out.push(c);
                }
            }
            std::path::Component::CurDir => {}
            _ => out.push(c),
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}

fn expand_home(s: &str) -> PathBuf {
    if let (Some(rest), Some(h)) = (s.strip_prefix('~'), settings::home_dir())
        && (rest.is_empty() || rest.starts_with(['/', '\\']))
    {
        return h.join(rest.trim_start_matches(['/', '\\']));
    }
    PathBuf::from(s)
}

fn human_size(n: u64) -> String {
    if n < 10_000 {
        format!("{n} B")
    } else if n < 10_000_000 {
        format!("{:.0} kB", n as f64 / 1000.0)
    } else {
        format!("{:.1} MB", n as f64 / 1e6)
    }
}
