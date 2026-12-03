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
/// The settings file (`settings::default_file`).
pub const SETTINGS: &str = "/Settings/ui.toml";
/// The song as it was when the page was left (autosave): its file and what it was.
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
    fn files_pick(accept: &str, multiple: bool) -> js_sys::Promise;
    #[wasm_bindgen(js_namespace = orbFiles, js_name = download)]
    fn files_download(name: &str, bytes: js_sys::Uint8Array);
}

/// Reads the stored disk into `orb_fs` and stores every later change.
async fn load_disk() {
    if let Ok(list) = JsFuture::from(store_load_all()).await {
        for e in js_sys::Array::from(&list).iter() {
            let e = js_sys::Array::from(&e);
            let Some(path) = e.get(0).as_string() else {
                continue;
            };
            let v = e.get(1);
            let bytes = v.dyn_ref::<js_sys::Uint8Array>().map(|a| a.to_vec());
            orb_fs::preload(Path::new(&path), bytes);
        }
    }
    for d in [SONGS, MODS, EXPORTS] {
        orb_fs::preload(Path::new(d), None);
        store_mkdir(d);
    }
    orb_fs::set_hook(Box::new(|c| match c {
        orb_fs::Change::Put(p, b) => {
            // an export only passes through the disk on its way to the downloads
            if !p.starts_with(EXPORTS) {
                store_put(&p.to_string_lossy(), js_sys::Uint8Array::from(&b[..]));
            }
        }
        orb_fs::Change::Remove(p) => store_del(&p.to_string_lossy()),
        orb_fs::Change::Dir(p) => store_mkdir(&p.to_string_lossy()),
    }));
}

/// What the file picker brings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Songs,
    Mods,
}

/// Files the picker brought, for the app's next frame.
struct Picked {
    kind: Kind,
    paths: Vec<PathBuf>,
    skipped: Vec<String>,
}

thread_local! {
    static PICKED: RefCell<Vec<Picked>> = const { RefCell::new(Vec::new()) };
    static CTX: RefCell<Option<egui::Context>> = const { RefCell::new(None) };
}

/// Opens the browser's file picker; the files go to the Songs or Mods folder and the app
/// opens them on its next frame (`App::web_frame`).
pub fn pick(kind: Kind) {
    wasm_bindgen_futures::spawn_local(async move {
        let (exts, dir): (&[&str], &str) = match kind {
            Kind::Songs => (&["rbs", "rbsx"], SONGS),
            Kind::Mods => (&["rbm"], MODS),
        };
        let Ok(list) = JsFuture::from(files_pick("", true)).await else {
            return;
        };
        let mut paths = Vec::new();
        let mut skipped = Vec::new();
        for e in js_sys::Array::from(&list).iter() {
            let e = js_sys::Array::from(&e);
            let name = e.get(0).as_string().unwrap_or_default();
            let bytes = js_sys::Uint8Array::new(&e.get(1)).to_vec();
            let ext = Path::new(&name)
                .extension()
                .and_then(|x| x.to_str())
                .map(str::to_ascii_lowercase);
            // the name only, never a folder the name could climb to
            let file = Path::new(&name).file_name().map(PathBuf::from);
            match (ext, file) {
                (Some(x), Some(f)) if exts.contains(&x.as_str()) => {
                    let p = Path::new(dir).join(f);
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
        PICKED.with(|p| {
            p.borrow_mut().push(Picked {
                kind,
                paths,
                skipped,
            })
        });
        CTX.with(|c| {
            if let Some(c) = &*c.borrow() {
                c.request_repaint();
            }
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

/// A finished export: the file goes to the downloads and leaves the disk.
pub fn deliver_export(path: &Path) {
    if let Ok(bytes) = orb_fs::read(path) {
        download(path, &bytes);
    }
    let _ = orb_fs::remove_file(path);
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

/// The song the page left, as the app's start opens it: the autosaved song with its file and
/// unsaved changes, or the file it had.
fn restore(app: &mut App) {
    let Ok(state) = orb_fs::read_to_string(AUTOSAVE_STATE) else {
        app.start(None);
        return;
    };
    let mut lines = state.lines();
    let modified = lines.next() == Some("modified");
    let path = lines.next().filter(|l| !l.is_empty()).map(PathBuf::from);
    if modified && let Ok(bytes) = orb_fs::read(AUTOSAVE_SONG) {
        let label = path
            .as_deref()
            .map_or("Untitled".to_string(), |p| p.display().to_string());
        if let Ok(opened) = session::open_bytes(&bytes, &label) {
            app.refresh_mods();
            app.adopt_as(path, opened, None);
            app.doc.modified = true;
            return;
        }
    }
    match path.filter(|p| orb_fs::is_file(p)) {
        Some(p) => match session::open_song(&p) {
            Ok(o) => app.start(Some((p, o))),
            Err(_) => app.start(None),
        },
        None => app.start(None),
    }
}

/// The web app's part of a frame: the picked files, and the autosave.
pub(crate) struct WebState {
    last_save: f64,
    last_state: String,
    last_song: Option<Vec<u8>>,
}

impl App {
    pub(crate) fn web_frame(&mut self, ctx: &egui::Context) {
        CTX.with(|c| {
            if c.borrow().is_none() {
                *c.borrow_mut() = Some(ctx.clone());
            }
        });
        for p in PICKED.with(|p| std::mem::take(&mut *p.borrow_mut())) {
            if !p.skipped.is_empty() {
                let what = match p.kind {
                    Kind::Songs => "songs (.rbs, .rbsx)",
                    Kind::Mods => "mods (.rbm)",
                };
                self.fail(format!(
                    "Not uploaded, not {what}:\n{}",
                    p.skipped.join("\n")
                ));
            }
            match p.kind {
                Kind::Songs => {
                    if let [one] = &p.paths[..] {
                        self.open_song(one);
                    } else if !p.paths.is_empty() {
                        self.status = Some(format!(
                            "{} songs uploaded to {SONGS}: File > Open... opens them",
                            p.paths.len()
                        ));
                    }
                }
                Kind::Mods => {
                    self.refresh_mods();
                    if let [one] = &p.paths[..] {
                        self.use_kit(orb_cli::mods::Kit::Mod(one.clone()));
                    } else if !p.paths.is_empty() {
                        self.status = Some(format!(
                            "{} mods uploaded: the Mods menu lists them",
                            p.paths.len()
                        ));
                    }
                }
            }
        }
        self.autosave(ctx);
    }

    /// Keeps the song in the browser every few seconds, so a reload or a closed tab loses
    /// nothing: unsaved changes go to the autosave file, which the next start opens.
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
        if self.doc.modified {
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
        } else {
            self.web.last_song = None;
        }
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
