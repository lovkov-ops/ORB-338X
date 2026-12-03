//! The web app (this fork): the panel on a page's canvas, its sound through an audio worklet.
//!
//! The engine runs on the page's main thread, as [`Audio`] beside the panel's [`Link`]: the
//! worklet (`web/fifo-worklet.js`) keeps a short FIFO of frames in the browser's audio thread and
//! asks for more whenever it runs low; each request renders that many frames here and sends
//! them back. No shared memory, so the page needs no special headers (GitHub Pages has none).
//! The browser starts the sound only after a click or a key on the page; until then the
//! context is suspended.

use std::cell::RefCell;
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
                    app.action(|app| app.start(None));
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
