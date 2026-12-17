//! The web app (this fork): the panel on a page's canvas, its sound through an audio worklet.
//!
//! The engine runs on the page's main thread, as [`Audio`] beside the panel's [`Link`]: the
//! worklet (`web/fifo-worklet.js`) keeps a short FIFO of frames in the browser's audio thread and
//! asks for more whenever it runs low; each request renders that many frames here and sends
//! them back. No shared memory, so the page needs no special headers (GitHub Pages has none).
//! The browser starts the sound only after a click or a key on the page; until then the
//! context is suspended.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;
use orb_engine::tables::Tables;
use orb_player::Audio;
use orb_player::output::Health;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AudioContext, AudioContextOptions, AudioWorkletNode, AudioWorkletNodeOptions, MessageEvent,
};

use crate::app::App;
use crate::link::Link;
use crate::model::Panel;
use crate::session;
use crate::settings::Settings;

/// The frames the worklet keeps ahead (70 ms at 44.1 kHz).
const TARGET: u32 = 3072;
/// The frames of one request: one engine call.
const CHUNK: u32 = orb_player::CALL_FRAMES as u32;
/// The most frames one request may ask (the worklet's FIFO).
const MAX_FRAMES: usize = 16384;

/// Shows `text` in the page's note over the canvas, or hides the note for `None`.
fn note(text: Option<&str>) {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    if let Some(el) = doc.get_element_by_id("note") {
        match text {
            Some(t) => {
                el.set_text_content(Some(t));
                let _ = el
                    .unchecked_ref::<web_sys::HtmlElement>()
                    .style()
                    .set_property("display", "flex");
            }
            None => {
                let _ = el
                    .unchecked_ref::<web_sys::HtmlElement>()
                    .style()
                    .set_property("display", "none");
            }
        }
    }
}

/// The running sound: the context, the worklet node and its callbacks, alive for the page.
struct Sound {
    _ctx: AudioContext,
    _node: AudioWorkletNode,
    _closures: Vec<Box<dyn std::any::Any>>,
}

/// Starts the sound: the context at 44.1 kHz, the worklet, and the engine answering it.
async fn start_sound(audio: Audio, health: Health) -> Result<Sound, JsValue> {
    let opts = AudioContextOptions::new();
    opts.set_sample_rate(orb_player::RATE as f32);
    opts.set_latency_hint(&JsValue::from_str("interactive"));
    let ctx = AudioContext::new_with_context_options(&opts)?;
    JsFuture::from(ctx.audio_worklet()?.add_module("fifo-worklet.js")?).await?;

    let nopts = AudioWorkletNodeOptions::new();
    nopts.set_number_of_inputs(0);
    nopts.set_number_of_outputs(1);
    nopts.set_output_channel_count(&js_sys::Array::of1(&JsValue::from(2)));
    let p = js_sys::Object::new();
    js_sys::Reflect::set(&p, &"target".into(), &TARGET.into())?;
    js_sys::Reflect::set(&p, &"chunk".into(), &CHUNK.into())?;
    nopts.set_processor_options(Some(&p));
    let node = AudioWorkletNode::new_with_options(&ctx, "orb-fifo", &nopts)?;
    node.connect_with_audio_node(&ctx.destination())?;

    let port = node.port()?;
    let reply = port.clone();
    let audio = RefCell::new(audio);
    let mut buf = Vec::new();
    let mut left = Vec::new();
    let mut right = Vec::new();
    let on_request = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
        let n = (e.data().as_f64().unwrap_or(0.0) as usize).min(MAX_FRAMES);
        if n == 0 {
            return;
        }
        buf.resize(2 * n, 0.0f32);
        audio.borrow_mut().render_f32(&mut buf);
        health.data(health.now());
        left.clear();
        right.clear();
        for lr in buf.as_chunks::<2>().0 {
            left.push(lr[0]);
            right.push(lr[1]);
        }
        let l = js_sys::Float32Array::from(&left[..]);
        let r = js_sys::Float32Array::from(&right[..]);
        let msg = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&msg, &"l".into(), &l);
        let _ = js_sys::Reflect::set(&msg, &"r".into(), &r);
        let transfer = js_sys::Array::of2(&l.buffer(), &r.buffer());
        let _ = reply.post_message_with_transferable(&msg, &transfer);
    });
    port.set_onmessage(Some(on_request.as_ref().unchecked_ref()));

    // the browser lets the sound start only from a click, a touch or a key
    let resume_ctx = ctx.clone();
    let on_gesture = Closure::<dyn FnMut(web_sys::Event)>::new(move |_e: web_sys::Event| {
        if resume_ctx.state() != web_sys::AudioContextState::Running {
            let _ = resume_ctx.resume();
        }
    });
    let window = web_sys::window().ok_or("no window")?;
    for ev in ["pointerdown", "keydown", "touchend"] {
        window.add_event_listener_with_callback_and_bool(
            ev,
            on_gesture.as_ref().unchecked_ref(),
            true,
        )?;
    }
    Ok(Sound {
        _ctx: ctx,
        _node: node,
        _closures: vec![Box::new(on_request), Box::new(on_gesture)],
    })
}

// ---- the files ------------------------------------------------------------------------

/// The web app's folders on its disk (`orb_fs`), kept in the browser.
pub const SONGS: &str = "/Songs";
pub const MODS: &str = "/Mods";
pub const EXPORTS: &str = "/Exports";
/// Where a folder of the computer appears (`/Computer/<its name>`); not kept in the browser:
/// its files are the computer's.
pub const COMPUTER: &str = "/Computer";
/// The settings file (`settings::default_file`).
pub const SETTINGS: &str = "/Settings/ui.toml";
/// The song as it was when the page was left (autosave): its bytes and what it was.
const AUTOSAVE_SONG: &str = "/Autosave/song.rbsx";
const AUTOSAVE_STATE: &str = "/Autosave/state.txt";
/// How often the song is autosaved (seconds).
const AUTOSAVE_EVERY: f64 = 2.0;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = orbStore, js_name = loadAll)]
    fn store_load_all() -> js_sys::Promise;
    #[wasm_bindgen(js_namespace = orbStore, js_name = put)]
    fn store_put(path: &str, bytes: js_sys::Uint8Array);
    #[wasm_bindgen(js_namespace = orbStore, js_name = mkdir)]
    fn store_mkdir(path: &str);
    #[wasm_bindgen(js_namespace = orbStore, js_name = del)]
    fn store_del(path: &str);
    #[wasm_bindgen(js_namespace = orbFiles, js_name = pick)]
    fn files_pick(accept: &str, multiple: bool, folder: bool) -> js_sys::Promise;
    #[wasm_bindgen(js_namespace = orbFiles, js_name = download)]
    fn files_download(name: &str, bytes: js_sys::Uint8Array);
    #[wasm_bindgen(js_namespace = orbFiles, js_name = share)]
    fn files_share(name: &str, bytes: js_sys::Uint8Array);
    #[wasm_bindgen(js_namespace = orbFiles, js_name = canSaveAs)]
    fn files_can_save_as() -> bool;
    #[wasm_bindgen(js_namespace = orbFiles, js_name = canOpen)]
    fn files_can_open() -> bool;
    #[wasm_bindgen(js_namespace = orbFiles, js_name = open)]
    fn files_open() -> js_sys::Promise;
    #[wasm_bindgen(js_namespace = orbFiles, js_name = keep)]
    fn files_keep();
    #[wasm_bindgen(js_namespace = orbFiles, js_name = saveAs)]
    fn files_save_as(suggested: &str, rbs_first: bool) -> js_sys::Promise;
    #[wasm_bindgen(js_namespace = orbFiles, js_name = writeTo)]
    fn files_write_to(handle: &JsValue, bytes: js_sys::Uint8Array) -> js_sys::Promise;
    #[wasm_bindgen(js_namespace = orbTouch, js_name = isActive)]
    pub(crate) fn touch_active() -> bool;
    #[wasm_bindgen(js_namespace = orbTouch, js_name = isTwo)]
    fn touch_two() -> bool;
    #[wasm_bindgen(js_namespace = orbTouch, js_name = isCoarse)]
    fn touch_coarse() -> bool;
    #[wasm_bindgen(js_namespace = orbDisk, js_name = supported)]
    fn disk_supported() -> bool;
    #[wasm_bindgen(js_namespace = orbDisk, js_name = choose)]
    fn disk_choose() -> js_sys::Promise;
    #[wasm_bindgen(js_namespace = orbDisk, js_name = restore)]
    fn disk_restore(ask: bool) -> js_sys::Promise;
    #[wasm_bindgen(js_namespace = orbDisk, js_name = rescan)]
    fn disk_rescan() -> js_sys::Promise;
    #[wasm_bindgen(js_namespace = orbDisk, js_name = write)]
    fn disk_write(rel: &str, bytes: js_sys::Uint8Array) -> js_sys::Promise;
    #[wasm_bindgen(js_namespace = orbDisk, js_name = remove)]
    fn disk_remove(rel: &str) -> js_sys::Promise;
    #[wasm_bindgen(js_namespace = orbDisk, js_name = mkdir)]
    fn disk_mkdir(rel: &str) -> js_sys::Promise;
}

/// What the app does on its next frame, from the page's async work.
enum Event {
    /// Files the picker brought.
    Picked {
        kind: Kind,
        paths: Vec<PathBuf>,
        skipped: Vec<String>,
    },
    /// A computer folder was read (its place on the disk, its songs).
    Mounted(PathBuf, usize),
    /// The browser for a song, after the computer folder was read again.
    OpenSong,
    /// "Save to Local Machine As...": the name the browser's Save dialog chose and its file.
    SaveLocal(String, JsValue),
    /// "Save to Local Machine As...": the app's window for the name (the dialog failed).
    SaveAsWindow,
    /// An error for the message box.
    Fail(String),
}

thread_local! {
    static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    static CTX: RefCell<Option<egui::Context>> = const { RefCell::new(None) };
    /// The computer folder on the disk (`/Computer/<name>`), while it is read.
    static MOUNT: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    /// The name of an earlier visit's computer folder the browser must ask for again.
    static ASK: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The song "Save to Local Machine As..." put in a file of the computer (Chrome, Edge): its
    /// place on the disk and that file; each save of the song writes the file too.
    static LOCAL: RefCell<Option<(PathBuf, JsValue)>> = const { RefCell::new(None) };
    /// The song the Open dialog of "Open from Local Machine..." gave (Chrome, Edge), on the disk,
    /// and its file: once it is the open song, its saves write the file too (as `LOCAL`).
    static OPENED: RefCell<Option<(PathBuf, JsValue)>> = const { RefCell::new(None) };
    /// The song "Save to Local Machine As..." is saving for a download (Safari, Firefox).
    static DOWNLOAD: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

fn send(e: Event) {
    EVENTS.with(|v| v.borrow_mut().push(e));
    CTX.with(|c| {
        if let Some(c) = &*c.borrow() {
            c.request_repaint();
        }
    });
}

/// The computer folder's place on the disk while it is read.
pub fn mounted() -> Option<PathBuf> {
    MOUNT.with(|m| m.borrow().clone())
}

/// Whether a finger is the page's pointer (a phone or a tablet; a computer's is the mouse).
pub(crate) fn coarse_pointer() -> bool {
    touch_coarse()
}

/// Whether the browser can open a folder of the computer (Chrome, Edge).
pub fn folders_supported() -> bool {
    disk_supported()
}

/// The name of an earlier visit's computer folder that needs the browser's permission again.
pub fn folder_to_reconnect() -> Option<String> {
    ASK.with(|a| a.borrow().clone())
}

/// `rel` with only plain names (no root, `.` or `..`); None when nothing is left.
fn plain(rel: &str) -> Option<PathBuf> {
    let p: PathBuf = Path::new(rel)
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(n) => Some(n),
            _ => None,
        })
        .collect();
    (!p.as_os_str().is_empty()).then_some(p)
}

/// Puts the songs of a computer folder (`entries`: relative path and bytes, or `None` for a
/// folder) on the disk as `/Computer/<name>`; the songs counted.
fn mount(name: &str, entries: &JsValue) -> (PathBuf, usize) {
    let root = Path::new(COMPUTER).join(plain(name).unwrap_or_else(|| "Folder".into()));
    orb_fs::forget_tree(Path::new(COMPUTER));
    orb_fs::preload(&root, None);
    let mut songs = 0;
    for e in js_sys::Array::from(entries).iter() {
        let e = js_sys::Array::from(&e);
        let Some(rel) = e.get(0).as_string().as_deref().and_then(plain) else {
            continue;
        };
        let bytes = e.get(1).dyn_ref::<js_sys::Uint8Array>().map(|a| a.to_vec());
        songs += usize::from(bytes.is_some());
        orb_fs::preload(&root.join(rel), bytes);
    }
    MOUNT.with(|m| *m.borrow_mut() = Some(root.clone()));
    ASK.with(|a| *a.borrow_mut() = None);
    (root, songs)
}

/// The answer of `orbDisk.choose` or `restore`: mounts a folder that was read, notes one that
/// needs asking.
fn take_folder(v: &JsValue) -> Option<(PathBuf, usize)> {
    if v.is_null() || v.is_undefined() {
        return None;
    }
    let name = js_sys::Reflect::get(v, &"name".into()).ok()?.as_string()?;
    let entries = js_sys::Reflect::get(v, &"entries".into()).ok()?;
    if entries.is_undefined() {
        ASK.with(|a| *a.borrow_mut() = Some(name));
        return None;
    }
    Some(mount(&name, &entries))
}

/// File > "Open Computer Folder...": the folder the user picks (or, with `reconnect`, the one
/// of an earlier visit, after the browser asks) becomes the songs' place.
pub fn open_folder(reconnect: bool) {
    wasm_bindgen_futures::spawn_local(async move {
        let p = if reconnect {
            disk_restore(true)
        } else {
            disk_choose()
        };
        match JsFuture::from(p).await {
            Ok(v) => {
                if let Some((root, n)) = take_folder(&v) {
                    send(Event::Mounted(root, n));
                }
            }
            Err(e) => send(Event::Fail(format!(
                "The computer folder could not be opened: {}",
                js_error(&e)
            ))),
        }
    });
}

/// File > Open... with a computer folder: reads it again (a song saved there by another
/// program shows), then opens the browser.
pub fn open_song_browser() {
    let Some(root) = mounted() else {
        send(Event::OpenSong);
        return;
    };
    wasm_bindgen_futures::spawn_local(async move {
        if let Ok(entries) = JsFuture::from(disk_rescan()).await
            && let Some(name) = root.file_name().and_then(|n| n.to_str())
        {
            mount(name, &entries);
        }
        send(Event::OpenSong);
    });
}

fn js_error(e: &JsValue) -> String {
    e.as_string()
        .or_else(|| {
            js_sys::Reflect::get(e, &"message".into())
                .ok()
                .and_then(|m| m.as_string())
        })
        .unwrap_or_else(|| format!("{e:?}"))
}

/// A change of the disk to the computer folder: the write happens in the page, in order; an
/// error goes to the message box.
fn to_computer(c: &orb_fs::Change) {
    let Some(root) = mounted() else { return };
    let rel = |p: &Path| {
        p.strip_prefix(&root)
            .ok()
            .map(|r| r.to_string_lossy().into_owned())
    };
    let promise = match c {
        orb_fs::Change::Put(p, b) => {
            rel(p).map(|r| disk_write(&r, js_sys::Uint8Array::from(&b[..])))
        }
        orb_fs::Change::Remove(p) => rel(p).map(|r| disk_remove(&r)),
        orb_fs::Change::Dir(p) => rel(p).filter(|r| !r.is_empty()).map(|r| disk_mkdir(&r)),
    };
    if let Some(promise) = promise {
        wasm_bindgen_futures::spawn_local(async move {
            if let Err(e) = JsFuture::from(promise).await {
                send(Event::Fail(format!(
                    "Writing to the computer folder failed: {}",
                    js_error(&e)
                )));
            }
        });
    }
}

/// Reads the stored disk into `orb_fs` and stores every later change.
async fn load_disk() {
    if let Ok(list) = JsFuture::from(store_load_all()).await {
        for e in js_sys::Array::from(&list).iter() {
            let e = js_sys::Array::from(&e);
            let Some(path) = e.get(0).as_string() else {
                continue;
            };
            // (an older page's computer folder is never the browser's)
            if Path::new(&path).starts_with(COMPUTER) {
                continue;
            }
            let bytes = e.get(1).dyn_ref::<js_sys::Uint8Array>().map(|a| a.to_vec());
            orb_fs::preload(Path::new(&path), bytes);
        }
    }
    for d in [SONGS, MODS, EXPORTS] {
        orb_fs::preload(Path::new(d), None);
        store_mkdir(d);
    }
    // the computer folder of an earlier visit, when the browser still allows it
    if let Ok(v) = JsFuture::from(disk_restore(false)).await {
        take_folder(&v);
    }
    orb_fs::set_hook(Box::new(|c| {
        let path = match c {
            orb_fs::Change::Put(p, _) | orb_fs::Change::Remove(p) | orb_fs::Change::Dir(p) => p,
        };
        if path.starts_with(COMPUTER) {
            to_computer(c);
            return;
        }
        match c {
            orb_fs::Change::Put(p, b) => {
                // an export only passes through the disk on its way to the downloads
                if !p.starts_with(EXPORTS) {
                    store_put(&p.to_string_lossy(), js_sys::Uint8Array::from(&b[..]));
                }
            }
            orb_fs::Change::Remove(p) => store_del(&p.to_string_lossy()),
            orb_fs::Change::Dir(p) => store_mkdir(&p.to_string_lossy()),
        }
    }));
}

/// What the file picker brings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// File > "Open from Local Machine...": one song, opened at once.
    Songs,
    Mods,
    /// A folder of songs (Safari, Firefox: a copy in the Songs folder).
    Folder,
}

/// Opens the browser's file picker; the files go to the Songs or Mods folder and the app
/// opens them on its next frame (`App::web_frame`).
pub fn pick(kind: Kind) {
    wasm_bindgen_futures::spawn_local(async move {
        let (exts, dir): (&[&str], &str) = match kind {
            Kind::Songs | Kind::Folder => (&["rbs", "rbsx"], SONGS),
            Kind::Mods => (&["rbm"], MODS),
        };
        let folder = kind == Kind::Folder;
        let multiple = kind != Kind::Songs;
        let accept = exts.iter().map(|x| format!(".{x}")).collect::<Vec<_>>();
        // a song: the browser's own Open dialog where it has one (its file can be saved again)
        let promise = if kind == Kind::Songs && files_can_open() {
            files_open()
        } else {
            files_pick(&accept.join(","), multiple, folder)
        };
        let Ok(list) = JsFuture::from(promise).await else {
            return;
        };
        let mut paths = Vec::new();
        let mut skipped = Vec::new();
        for e in js_sys::Array::from(&list).iter() {
            let e = js_sys::Array::from(&e);
            let name = e.get(0).as_string().unwrap_or_default();
            let bytes = js_sys::Uint8Array::new(&e.get(1)).to_vec();
            let handle = Some(e.get(2)).filter(|h| !h.is_undefined());
            let ext = Path::new(&name)
                .extension()
                .and_then(|x| x.to_str())
                .map(str::to_ascii_lowercase);
            // a file: its name only; a folder's file: its path in the folder, never above it
            let file = if folder {
                plain(&name)
            } else {
                Path::new(&name).file_name().map(PathBuf::from)
            };
            match (ext, file) {
                (Some(x), Some(f)) if exts.contains(&x.as_str()) => {
                    let p = Path::new(dir).join(f);
                    // the Open dialog's file: Save writes it too; any other file of the same name
                    // that came: the computer's earlier file is not its
                    LOCAL.with(|l| {
                        let mut l = l.borrow_mut();
                        if l.as_ref().is_some_and(|(q, _)| *q == p) {
                            *l = None;
                        }
                    });
                    OPENED.with(|o| *o.borrow_mut() = handle.map(|h| (p.clone(), h)));
                    match orb_fs::write(&p, &bytes) {
                        Ok(()) => paths.push(p),
                        Err(e) => skipped.push(format!("{name}: {e}")),
                    }
                }
                _ => skipped.push(name),
            }
        }
        if paths.is_empty() && skipped.is_empty() {
            return;
        }
        send(Event::Picked {
            kind,
            paths,
            skipped,
        });
    });
}

/// Sends a file to the computer's downloads, under the name of `path`.
pub fn download(path: &Path, bytes: &[u8]) {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "ORB-338X".into());
    files_download(&name, js_sys::Uint8Array::from(bytes));
}

/// The song dialogs' Share: the song at `path` goes to the system's Share window (a download
/// where the browser has none).
pub fn share(path: &Path) {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "ORB-338X".into());
    match orb_fs::read(path) {
        Ok(bytes) => files_share(&name, js_sys::Uint8Array::from(&bytes[..])),
        Err(e) => send(Event::Fail(format!(
            "{}: cannot share: {e}",
            path.display()
        ))),
    }
}

/// The open song was renamed or deleted in the song dialogs: the computer's file it saved to
/// (Open from Local Machine) keeps its own name, so it is no longer the song's.
pub fn song_moved(from: &Path) {
    for cell in [&LOCAL, &OPENED] {
        cell.with(|c| {
            let mut c = c.borrow_mut();
            if c.as_ref().is_some_and(|(p, _)| p == from) {
                *c = None;
            }
        });
    }
}

/// A finished export: the file goes to the downloads and leaves the disk.
pub fn deliver_export(path: &Path) {
    if let Ok(bytes) = orb_fs::read(path) {
        download(path, &bytes);
    }
    let _ = orb_fs::remove_file(path);
}

// ---- "Save to Local Machine As..." ---------------------------------------------------

/// A song saved to `path` with `bytes`: when "Save to Local Machine As..." (or the Open dialog
/// of "Open from Local Machine...") chose a file of the computer for it, the bytes go there too
/// (or to the downloads); the status line then. A song only in the browser's disk says so: a
/// clearing of the site's data takes it.
pub(crate) fn saved(path: &Path, bytes: &[u8]) -> Option<String> {
    files_keep();
    let name = path
        .file_name()
        .map_or_else(|| "ORB-338X".into(), |n| n.to_string_lossy().into_owned());
    if DOWNLOAD.with(|d| d.borrow().as_deref() == Some(path)) {
        DOWNLOAD.with(|d| d.borrow_mut().take());
        files_download(&name, js_sys::Uint8Array::from(bytes));
        return Some(format!("Downloaded {name} to the computer"));
    }
    let handle = LOCAL.with(|l| {
        l.borrow()
            .as_ref()
            .filter(|(p, _)| p == path)
            .map(|(_, h)| h.clone())
    });
    let Some(handle) = handle else {
        // a connected folder's song goes to the computer folder as ever
        return (!path.starts_with(COMPUTER)).then(|| {
            format!(
                "Saved {name} in this browser only (a copy: File > Save to Local Machine As...)"
            )
        });
    };
    let promise = files_write_to(&handle, js_sys::Uint8Array::from(bytes));
    let failed = name.clone();
    wasm_bindgen_futures::spawn_local(async move {
        if let Err(e) = JsFuture::from(promise).await {
            send(Event::Fail(format!(
                "Saving {failed} on the computer failed: {}",
                js_error(&e)
            )));
        }
    });
    Some(format!("Saved {name} on the computer"))
}

/// The app's window for "Save to Local Machine As..." where the browser has no Save dialog of
/// its own (Safari, Firefox): the song's name and format; the song goes to the downloads.
pub(crate) struct SaveAs {
    name: String,
    rbs: bool,
    focus: bool,
}

/// The extension of a song's file: `rbs` or `rbsx`.
fn song_ext(p: &Path) -> Option<&'static str> {
    let e = p.extension()?.to_str()?;
    if e.eq_ignore_ascii_case("rbs") {
        Some("rbs")
    } else if e.eq_ignore_ascii_case(crate::rbsx::EXTENSION) {
        Some(crate::rbsx::EXTENSION)
    } else {
        None
    }
}

impl App {
    /// The song's name without its extension, and whether its file is an `.rbs`.
    fn local_name(&self) -> (String, bool) {
        let rbs = self.doc.path.as_deref().and_then(song_ext) == Some("rbs");
        let name = self.doc.name();
        let stem = Path::new(&name)
            .file_stem()
            .map_or_else(|| name.clone(), |s| s.to_string_lossy().into_owned());
        (stem, rbs)
    }

    /// File > "Save to Local Machine As...": the browser's own Save dialog where it has one
    /// (Chrome, Edge), else the app's window for the name (Safari, Firefox: a download).
    pub(crate) fn save_local_as(&mut self) {
        if !files_can_save_as() {
            self.save_local_as_window();
            return;
        }
        let (stem, rbs) = self.local_name();
        let ext = if rbs { "rbs" } else { crate::rbsx::EXTENSION };
        let promise = files_save_as(&format!("{stem}.{ext}"), rbs);
        wasm_bindgen_futures::spawn_local(async move {
            match JsFuture::from(promise).await {
                Ok(v) if v.is_null() || v.is_undefined() => {}
                Ok(v) => {
                    let get = |k: &str| js_sys::Reflect::get(&v, &k.into()).ok();
                    let name = get("name").and_then(|n| n.as_string()).unwrap_or_default();
                    match get("handle") {
                        Some(h) => send(Event::SaveLocal(name, h)),
                        None => send(Event::SaveAsWindow),
                    }
                }
                Err(e) => {
                    // a dialog the browser did not open: the app's window instead
                    web_sys::console::warn_1(&e);
                    send(Event::SaveAsWindow);
                }
            }
        });
    }

    /// Opens the app's window of "Save to Local Machine As..." on the song's name.
    fn save_local_as_window(&mut self) {
        let (name, rbs) = self.local_name();
        self.web.save_as = Some(SaveAs {
            name,
            rbs,
            focus: true,
        });
    }

    /// Saves the song as `name` in the Songs folder, and to the computer: into `handle` (the
    /// file the browser's Save dialog chose), or else as a download.
    fn save_local(&mut self, name: &str, handle: Option<JsValue>) {
        let Some(file) = plain(name).and_then(|p| p.file_name().map(PathBuf::from)) else {
            self.fail("The song needs a name.");
            return;
        };
        let mut path = Path::new(SONGS).join(&file);
        if song_ext(&path).is_none() {
            path = Path::new(SONGS).join(format!(
                "{}.{}",
                file.to_string_lossy(),
                crate::rbsx::EXTENSION
            ));
        }
        match handle {
            Some(h) => LOCAL.with(|l| *l.borrow_mut() = Some((path.clone(), h))),
            None => DOWNLOAD.with(|d| *d.borrow_mut() = Some(path.clone())),
        }
        self.save_to(&path);
        // (a save that failed downloads nothing later)
        DOWNLOAD.with(|d| d.borrow_mut().take());
    }

    /// Whether the window of "Save to Local Machine As..." is open.
    pub(crate) fn web_saving(&self) -> bool {
        self.web.save_as.is_some()
    }

    /// Draws the window of "Save to Local Machine As..." (Safari, Firefox): Enter saves,
    /// Escape cancels.
    pub(crate) fn save_as_ui(&mut self, ctx: &egui::Context) {
        use crate::dialog_style as style;
        use egui::{Color32, Frame, Id, Key, Margin, Modal, RichText};
        let Some(mut w) = self.web.save_as.take() else {
            return;
        };
        let mut save = ctx.input(|i| i.key_pressed(Key::Enter));
        let mut cancel = ctx.input(|i| i.key_pressed(Key::Escape));
        // the user's save-dialog.html and save-song-dialog.html's Name row (dialog_style.rs)
        Modal::new(Id::unique("orb_save_local"))
            .frame(Frame::NONE)
            .backdrop_color(Color32::from_black_alpha(170))
            .show(ctx, |ui| {
                style::card(ui, 400.0, |ui| {
                    style::title(ui, "Save to Local Machine As");
                    Frame::new()
                        .inner_margin(Margin {
                            left: style::PAD,
                            right: style::PAD,
                            top: 0,
                            bottom: 15,
                        })
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                ui.label(RichText::new("Name").color(style::TEXT_DIM));
                                let edit = egui::TextEdit::singleline(&mut w.name)
                                    .margin(7.0)
                                    .text_color(style::TEXT_DIM)
                                    .desired_width((ui.available_width() - 130.0).max(80.0));
                                let r = ui.add(edit);
                                if std::mem::take(&mut w.focus) {
                                    r.request_focus();
                                }
                                if style::button(ui, ".rbsx", !w.rbs).clicked() {
                                    w.rbs = false;
                                }
                                if style::button(ui, ".rbs", w.rbs).clicked() {
                                    w.rbs = true;
                                }
                            });
                        });
                    style::body(
                        ui,
                        "An .rbsx keeps this app's settings with the song (GENERATE, the \
                         effects, the automation's points); an .rbs is a plain ReBirth song. \
                         The song goes to the browser's downloads.",
                    );
                    style::actions(ui, |ui| {
                        if style::button(ui, "Save", true).clicked() {
                            save = true;
                        }
                        if style::button(ui, "Cancel", false).clicked() {
                            cancel = true;
                        }
                    });
                });
            });
        if cancel {
            return;
        }
        // the format chosen, whatever extension the name was given
        let name = w.name.trim();
        let stem = match song_ext(Path::new(name)) {
            Some(_) => Path::new(name)
                .file_stem()
                .map_or_else(String::new, |s| s.to_string_lossy().into_owned()),
            None => name.to_string(),
        };
        if !save || stem.trim().is_empty() {
            self.web.save_as = Some(w);
            return;
        }
        let ext = if w.rbs { "rbs" } else { crate::rbsx::EXTENSION };
        self.save_local(&format!("{stem}.{ext}"), None);
    }
}

// ---- a long press: the right button ---------------------------------------------------

/// How long a finger stays still for the right button (seconds).
const LONG_PRESS: f64 = 0.45;
/// How long a finger's press waits for a second finger while the panel is zoomed in (seconds).
const SECOND_FINGER: f64 = 0.08;
/// How far a finger may move and still be a tap or a long press (points).
const SLOP: f32 = 10.0;
/// How far a finger may move in a tap, and between the two taps of a double tap (points); how
/// long after the first a second tap makes it a double tap (seconds). A mouse: egui's 6 and 0.3.
const TAP_DIST: f32 = 14.0;
const DOUBLE_TAP: f64 = 0.45;

/// A finger's press where the right button does something.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hold {
    None,
    /// Held back: a tap (the release comes), a drag (the finger moves), a second finger (a
    /// scroll) or, where a right click does something (`long`), a long press.
    Waiting {
        pos: egui::Pos2,
        t0: f64,
        modifiers: egui::Modifiers,
        long: bool,
    },
    /// The held press is dropped, and the finger's release: two fingers scroll, or the long
    /// press was a right click (its menu opens while the finger is still down, as in a phone's
    /// apps).
    Dropped,
    /// The long press is the right button until the finger is lifted: on PATTERN EDIT's notes,
    /// where a right drag marks them.
    Right,
}

fn button(pos: egui::Pos2, right: bool, pressed: bool, modifiers: egui::Modifiers) -> egui::Event {
    let button = if right {
        egui::PointerButton::Secondary
    } else {
        egui::PointerButton::Primary
    };
    egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers,
    }
}

impl App {
    /// Whether a right press at the screen's point `pos` does something: on a pattern button
    /// (its menu, PATTERN EDIT), on the arranger's cells and steps, in PATTERN EDIT's window.
    /// Whether a screen point is on the arranger's zoomed steps: a press there waits only for a
    /// second finger, and a long press is the arranger's own (it marks points, or bends a line).
    fn on_steps_at(&self, pos: egui::Pos2) -> bool {
        self.web
            .view
            .is_some_and(|v| self.arranger_on_steps(v.to_panel(pos)))
    }

    /// Whether a screen point is on PATTERN EDIT's notes, where the right button's drag marks
    /// them: a long press there keeps the right button down until the finger is lifted.
    fn right_drag_place(&self, pos: egui::Pos2) -> bool {
        let (Some(view), Some(n)) = (self.web.view, self.notes.as_ref()) else {
            return false;
        };
        self.in_note_grid(view.to_panel(pos) - n.at.to_vec2())
    }

    fn right_place(&self, pos: egui::Pos2) -> bool {
        let Some(view) = self.web.view else {
            return false;
        };
        let p = view.to_panel(pos);
        let on =
            |c: &crate::layout::Ctl| p.x >= c.x && p.y >= c.y && p.x < c.x + c.w && p.y < c.y + c.h;
        self.over_notes(p)
            || self.arranger_right_place(p)
            || self
                .ctls
                .iter()
                .any(|c| crate::app::pattern_button(&c.id).is_some() && on(c))
    }

    /// Whether a screen point is on a control whose press is heard at once: a bass synth's key
    /// or a drum machine's legend or name row. Zoomed in, a press there is not held back for a
    /// second finger (a two-finger scroll that starts there plays it).
    fn sound_place(&self, pos: egui::Pos2) -> bool {
        let Some(view) = self.web.view else {
            return false;
        };
        let p = view.to_panel(pos);
        let on =
            |x: f32, y: f32, w: f32, h: f32| p.x >= x && p.y >= y && p.x < x + w && p.y < y + h;
        let key = |id: &str| {
            id.split_once('.').is_some_and(|(dev, k)| {
                dev.starts_with("tb303_")
                    && k.strip_prefix("key")
                        .is_some_and(|n| n.parse::<u8>().is_ok())
            })
        };
        self.ctls
            .iter()
            .any(|c| key(&c.id) && on(c.x, c.y, c.w, c.h))
            || (self.instrument_areas().iter())
                .any(|&(_, o, [x, y, w, h], _)| on(o.0 + x, o.1 + y, w, h))
    }

    /// The input of a frame, before egui reads it: a finger has no right button, so where one
    /// does something a press is held back. Lifted soon it is a tap; moved, the press and the
    /// drag; held still for [`LONG_PRESS`], the right button's press (and its release when
    /// the finger is lifted, its drag in between). A second finger first: a scroll (the page
    /// sends the wheel), no press.
    pub(crate) fn web_raw_input(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        use egui::{Event, PointerButton};
        let now = raw.time.unwrap_or(0.0);
        self.web.fingers = touch_two();
        // a finger's two taps are farther apart and slower than a mouse's double click
        let touch = touch_active();
        ctx.options_mut(|o| {
            let (dist, delay) = if touch {
                (TAP_DIST, DOUBLE_TAP)
            } else {
                (6.0, 0.3)
            };
            o.input_options.max_click_dist = dist;
            o.input_options.max_double_click_delay = delay;
        });
        // a sound heard as the finger came down that the press given last frame did not make
        if std::mem::take(&mut self.web.given) {
            self.heard_early = false;
        }
        // a second finger: a scroll, so the first finger's press (not given yet) never comes
        if matches!(self.web.hold, Hold::Waiting { .. }) && self.web.fingers {
            self.web.hold = Hold::Dropped;
            self.heard_early = false;
        }
        let mut out = Vec::with_capacity(raw.events.len() + 2);
        for e in std::mem::take(&mut raw.events) {
            match (self.web.hold, e) {
                (
                    Hold::Dropped,
                    Event::PointerButton {
                        button: PointerButton::Primary,
                        pressed: false,
                        ..
                    },
                ) => self.web.hold = Hold::None,
                // the finger lifted: the right button's release
                (
                    Hold::Right,
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: false,
                        modifiers,
                    },
                ) => {
                    out.push(button(pos, true, false, modifiers));
                    self.web.hold = Hold::None;
                }
                (
                    Hold::None,
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers,
                    },
                ) if touch_active()
                    && (self.right_place(pos) || (self.zoom_in && !self.sound_place(pos))) =>
                {
                    // zoomed in, two fingers scroll the panel: any press waits a moment for a
                    // second finger (the controls under the first one stay as they are)
                    self.web.hold = Hold::Waiting {
                        pos,
                        t0: now,
                        modifiers,
                        long: self.right_place(pos) && !self.on_steps_at(pos),
                    };
                    // what the press is going to be waits; its sound does not
                    if let Some(view) = self.web.view {
                        self.notes_hear_at(view.to_panel(pos));
                    }
                }
                (Hold::Waiting { pos, modifiers, .. }, Event::PointerMoved(p)) => {
                    if p.distance(pos) > SLOP {
                        out.push(button(pos, false, true, modifiers));
                        self.web.hold = Hold::None;
                        self.web.given = true;
                    }
                    out.push(Event::PointerMoved(p));
                }
                (
                    Hold::Waiting { pos, modifiers, .. },
                    e @ Event::PointerButton {
                        button: PointerButton::Primary,
                        pressed: false,
                        ..
                    },
                ) => {
                    out.push(button(pos, false, true, modifiers));
                    out.push(e);
                    self.web.hold = Hold::None;
                    self.web.given = true;
                }
                (_, e) => out.push(e),
            }
        }
        if let Hold::Waiting {
            pos,
            t0,
            modifiers,
            long: false,
        } = self.web.hold
        {
            let left = t0 + SECOND_FINGER - now;
            if left <= 0.0 {
                out.push(Event::PointerMoved(pos));
                out.push(button(pos, false, true, modifiers));
                self.web.hold = Hold::None;
                self.web.given = true;
            } else {
                self.web.wake = Some(left);
            }
        }
        if let Hold::Waiting {
            pos,
            t0,
            modifiers,
            long: true,
        } = self.web.hold
        {
            let left = t0 + LONG_PRESS - now;
            if left <= 0.0 {
                out.push(Event::PointerMoved(pos));
                out.push(button(pos, true, true, modifiers));
                // on the notes the finger's drag marks them; elsewhere a menu opens at once
                if self.right_drag_place(pos) {
                    self.web.hold = Hold::Right;
                } else {
                    out.push(button(pos, true, false, modifiers));
                    self.web.hold = Hold::Dropped;
                }
                self.heard_early = false;
            } else {
                self.web.wake = Some(left);
            }
        }
        raw.events = out;
    }
}

/// The autosave's state line: how the song was left.
fn autosave_state(app: &App) -> String {
    let path = app
        .doc
        .path
        .as_deref()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let what = if app.doc.modified {
        "modified"
    } else {
        "saved"
    };
    format!("{what}\n{path}\n")
}

/// The song the page left, as the app's start opens it: a saved song from its file when it is
/// there, else the autosaved song with its file name and its unsaved changes. While Options >
/// "Load DEMO Pattern at Startup" is on, the start is the demo song instead, as on the desktop.
fn restore(app: &mut App) {
    if app.settings.demo_song {
        app.start_default();
        return;
    }
    let Ok(state) = orb_fs::read_to_string(AUTOSAVE_STATE) else {
        app.start_default();
        return;
    };
    let mut lines = state.lines();
    let modified = lines.next() == Some("modified");
    let path = lines.next().filter(|l| !l.is_empty()).map(PathBuf::from);
    if !modified
        && let Some(p) = path.clone().filter(|p| orb_fs::is_file(p))
        && let Ok(o) = session::open_song(&p)
    {
        app.start(Some((p, o)));
        return;
    }
    if let Ok(bytes) = orb_fs::read(AUTOSAVE_SONG) {
        let label = path
            .as_deref()
            .map_or("Untitled".to_string(), |p| p.display().to_string());
        if let Ok(opened) = session::open_bytes(&bytes, &label) {
            app.refresh_mods();
            app.adopt_as(path, opened, None);
            app.doc.modified = modified;
            return;
        }
    }
    app.start_default();
}

/// The web app's part of a frame: the picked files, and the autosave.
pub(crate) struct WebState {
    /// Where the panel was drawn in the last frame (a long press looks there).
    pub(crate) view: Option<crate::app::View>,
    /// A finger's press held back for a long press (`App::web_raw_input`).
    hold: Hold,
    /// Two fingers are down this frame: the wheel is their scroll (`App::arranger_wheel`).
    pub(crate) fingers: bool,
    /// The press held back was given last frame: a sound heard early that it did not make is
    /// forgotten (`App::heard_early`).
    given: bool,
    /// The held press's wait ends in this many seconds: a frame then (`App::web_frame`; a
    /// repaint asked for in the input hook is lost when the frame begins).
    wake: Option<f64>,
    /// The window of "Save to Local Machine As..." (Safari, Firefox).
    save_as: Option<SaveAs>,
    last_save: f64,
    last_state: String,
    last_song: Option<Vec<u8>>,
}

impl App {
    pub(crate) fn web_frame(&mut self, ctx: &egui::Context) {
        if let Some(left) = self.web.wake.take() {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
        CTX.with(|c| {
            if c.borrow().is_none() {
                *c.borrow_mut() = Some(ctx.clone());
            }
        });
        for e in EVENTS.with(|v| std::mem::take(&mut *v.borrow_mut())) {
            match e {
                Event::Picked {
                    kind,
                    paths,
                    skipped,
                } => self.picked(kind, paths, skipped),
                Event::Mounted(root, n) => {
                    self.settings.last_song_dir = Some(root.clone());
                    let _ = self.settings.save();
                    let name = root
                        .file_name()
                        .map_or(String::new(), |f| f.to_string_lossy().into());
                    let songs = if n == 1 { "song" } else { "songs" };
                    self.status = Some(format!(
                        "Computer folder {name}: {n} {songs}. Open and Save use it."
                    ));
                    self.open_browser(crate::browser::Mode::OpenSong);
                }
                Event::OpenSong => self.open_browser(crate::browser::Mode::OpenSong),
                Event::SaveLocal(name, handle) => self.save_local(&name, Some(handle)),
                Event::SaveAsWindow => self.save_local_as_window(),
                Event::Fail(m) => self.fail(m),
            }
        }
        // the Open dialog's song is open (perhaps after a question): its file is the song's
        OPENED.with(|o| {
            let mut o = o.borrow_mut();
            if o.as_ref()
                .is_some_and(|(p, _)| self.doc.path.as_deref() == Some(p))
            {
                let file = o.take();
                LOCAL.with(|l| *l.borrow_mut() = file);
            }
        });
        // another song open: the computer's file is no longer the song's
        LOCAL.with(|l| {
            let mut l = l.borrow_mut();
            if l.as_ref()
                .is_some_and(|(p, _)| self.doc.path.as_deref() != Some(p))
            {
                *l = None;
            }
        });
        self.autosave(ctx);
    }

    fn picked(&mut self, kind: Kind, paths: Vec<PathBuf>, skipped: Vec<String>) {
        if !skipped.is_empty() && kind != Kind::Folder {
            let (what, how) = match kind {
                Kind::Mods => ("mods (.rbm)", "uploaded"),
                _ => ("songs (.rbs, .rbsx)", "opened"),
            };
            self.fail(format!("Not {how}, not {what}:\n{}", skipped.join("\n")));
        }
        match kind {
            Kind::Songs => {
                if let [one] = &paths[..] {
                    self.open_song(one);
                } else if !paths.is_empty() {
                    self.status = Some(format!(
                        "{} songs uploaded to {SONGS}: File > Open... opens them",
                        paths.len()
                    ));
                }
            }
            Kind::Folder => {
                // the browser opens in the folder that came
                let top = paths
                    .first()
                    .and_then(|p| p.strip_prefix(SONGS).ok())
                    .and_then(|r| r.components().next())
                    .map(|c| Path::new(SONGS).join(c));
                self.status = Some(format!("{} songs uploaded to {SONGS}", paths.len()));
                if let Some(t) = top.filter(|t| orb_fs::is_dir(t)) {
                    self.settings.last_song_dir = Some(t);
                    self.open_browser(crate::browser::Mode::OpenSong);
                } else if paths.is_empty() {
                    self.fail("No songs (.rbs, .rbsx) in that folder.");
                }
            }
            Kind::Mods => {
                self.refresh_mods();
                if let [one] = &paths[..] {
                    self.use_kit(orb_cli::mods::Kit::Mod(one.clone()));
                } else if !paths.is_empty() {
                    self.status = Some(format!(
                        "{} mods uploaded: the Mods menu lists them",
                        paths.len()
                    ));
                }
            }
        }
    }

    /// Keeps the song in the browser every few seconds, so a reload or a closed tab loses
    /// nothing: the song's bytes (whatever its file, which may be a computer folder's that the
    /// next visit cannot read yet) and whether it had unsaved changes.
    fn autosave(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if now - self.web.last_save < AUTOSAVE_EVERY {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(AUTOSAVE_EVERY));
            return;
        }
        self.web.last_save = now;
        if self.link.is_none() || self.browsing() {
            return;
        }
        let state = autosave_state(self);
        // a song without changes is written once
        if self.doc.modified || state != self.web.last_state {
            let gen_state = self.gen_state();
            let bytes = self.song_for_save().and_then(|s| {
                crate::rbsx::attach(&s, &gen_state)
                    .write()
                    .map_err(|e| e.to_string())
            });
            if let Ok(b) = bytes
                && self.web.last_song.as_ref() != Some(&b)
            {
                let _ = orb_fs::write(AUTOSAVE_SONG, &b);
                self.web.last_song = Some(b);
            }
        }
        // (saving the song may have found the engine's newer tracks: an edit)
        let state = autosave_state(self);
        if state != self.web.last_state {
            let _ = orb_fs::write(AUTOSAVE_STATE, state.as_bytes());
            self.web.last_state = state;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(AUTOSAVE_EVERY));
    }
}

impl Default for WebState {
    fn default() -> Self {
        WebState {
            view: None,
            hold: Hold::None,
            fingers: false,
            given: false,
            wake: None,
            save_as: None,
            last_save: 0.0,
            last_state: String::new(),
            last_song: None,
        }
    }
}

/// The page's entry: the panel on the canvas `#orb`, the engine, the sound.
pub fn start() {
    std::panic::set_hook(Box::new(|info| {
        let text = format!("ORB-338X stopped: {info}");
        web_sys::console::error_1(&text.clone().into());
        note(Some(&format!("{text}\n\nReload the page to start again.")));
    }));
    // this fork's engine settings, as the desktop app sets them (main.rs)
    orb_engine::frame::set_fork_drum_gain(true);
    orb_engine::frame::set_fork_shared_modes(true);
    orb_engine::frame::set_fork_master_limit(true);

    let samples = Some(rbm::standard::builtin_samples());
    let (link, audio) = Link::new(Arc::new(Tables::new()), samples.clone());
    let health = Health::started();
    let app_health = health.clone();

    wasm_bindgen_futures::spawn_local(async move {
        match start_sound(audio, health).await {
            // alive for the whole page
            Ok(sound) => std::mem::forget(sound),
            Err(e) => web_sys::console::error_1(&e),
        }
    });

    wasm_bindgen_futures::spawn_local(async move {
        // the songs, mods and settings the browser kept
        load_disk().await;
        let Some(canvas) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id("orb"))
            .and_then(|c| c.dyn_into::<web_sys::HtmlCanvasElement>().ok())
        else {
            note(Some("ORB-338X: the page has no canvas."));
            return;
        };
        let runner = eframe::WebRunner::new();
        let started = runner
            .start(
                canvas,
                eframe::WebOptions::default(),
                Box::new(move |cc| {
                    cc.egui_ctx.set_theme(egui::ThemePreference::Dark);
                    crate::fonts::install(&cc.egui_ctx);
                    let mut app = App::with_link(Panel::new(), link, None);
                    app.samples = samples;
                    app.audio_health = Some(app_health);
                    app.menu = true;
                    app.enable_logo_anim();
                    app.settings = Settings::load();
                    // the web app's folders unless the user chose others
                    if app.settings.songs_dir.is_none() {
                        app.settings.songs_dir = Some(SONGS.into());
                    }
                    if app.settings.mods_dir.is_none() {
                        app.settings.mods_dir = Some(MODS.into());
                    }
                    app.action(restore);
                    Ok(Box::new(app))
                }),
            )
            .await;
        match started {
            Ok(()) => note(None),
            Err(e) => {
                web_sys::console::error_1(&e);
                note(Some(&format!("ORB-338X could not start: {e:?}")));
            }
        }
        // the runner lives as long as the page
        std::mem::forget(runner);
    });
}
