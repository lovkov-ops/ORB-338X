//! The panel wired to a real player (task-045), headless: synthetic pointer events run through
//! `App::show` on the panel at 1:1, the link sends the original panel's messages to a real
//! `orb_player::Player`, and the test drives the audio callback (`Audio::render_i16`) itself, one
//! engine call (1024 frames) at a time. What the panel sent is read from `Link::log` and compared
//! with the messages of `docs/song_load.md` section 4.10; what the engine did is read from the
//! snapshot and from the engine's pattern arrays.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
use orb_engine::frame::{MORE, WET};
use orb_engine::samples::SampleSet;
use orb_engine::song::Device;
use orb_engine::tables::Tables;
use orb_player::{Audio, CALL_FRAMES, Snapshot};
use orb_ui::app::App;
use orb_ui::arranger::SHOWN_BARS;
use orb_ui::behavior;
use orb_ui::layout::{self, PANEL_H, PANEL_W};
use orb_ui::link::{Link, Msg};
use orb_ui::model::{BAR, Panel};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn tables() -> Arc<Tables> {
    static T: OnceLock<Arc<Tables>> = OnceLock::new();
    T.get_or_init(|| Arc::new(Tables::new())).clone()
}

/// The built-in kit orb embeds.
fn samples() -> Arc<SampleSet> {
    rbm::standard::builtin_samples()
}

struct Harness {
    ctx: egui::Context,
    app: App,
    audio: Audio,
    time: f64,
    pos: Pos2,
}

impl Harness {
    /// A panel on a new empty song.
    fn new() -> Self {
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);
        let (mut link, audio) = Link::new(tables(), Some(samples()));
        link.log = Some(vec![]);
        let mut h = Self {
            ctx,
            app: App::with_link(Panel::new(), link, None),
            audio,
            time: 0.0,
            pos: Pos2::ZERO,
        };
        h.calls(1);
        h.take_log();
        h
    }

    /// A panel on a corpus song (`tests/songs/...`), loaded and (as the menu will) made current.
    fn with_song(path: &str) -> Self {
        let mut h = Self::new();
        h.load(path);
        h
    }

    fn load(&mut self, path: &str) {
        let song = orb_ui::session::load_song(&root().join(path)).unwrap();
        let link = self.app.link.as_mut().unwrap();
        link.load(&song, Some(samples()), &mut self.app.panel)
            .unwrap();
        self.calls(2);
        self.take_log();
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.frame_mods(events, Modifiers::NONE);
    }

    fn frame_mods(&mut self, mut events: Vec<Event>, modifiers: Modifiers) {
        self.time += 0.016;
        events.insert(0, Event::ModifiersChanged(modifiers));
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(PANEL_W, PANEL_H))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(input, |ui| app.show(ui));
        out.textures_delta.clear();
    }

    /// Runs `n` engine calls (the audio callback), then a UI frame that takes the snapshot.
    /// Returns the output.
    fn calls(&mut self, n: usize) -> Vec<i16> {
        let mut out = vec![0i16; 2 * CALL_FRAMES * n];
        for c in out.chunks_mut(2 * CALL_FRAMES) {
            self.audio.render_i16(c);
        }
        self.frame(vec![]);
        out
    }

    fn snap(&mut self) -> Snapshot {
        *self.app.link.as_mut().unwrap().player().snapshot()
    }

    /// The messages sent since the last call.
    fn take_log(&mut self) -> Vec<Msg> {
        std::mem::take(self.app.link.as_mut().unwrap().log.as_mut().unwrap())
    }

    /// The engine's pattern array of row `r`.
    fn engine_patterns(&mut self, r: usize) -> Vec<u8> {
        self.audio.current_mut().frame.devices.channels[r]
            .patterns_mut()
            .unwrap()
            .to_vec()
    }

    /// The center of control `id` where a new song draws it (this fork: an effect's controls
    /// in the slot that holds it, the reverb's in the fourth).
    fn center(id: &str) -> Pos2 {
        let c = layout::controls().into_iter().find(|c| c.id == id).unwrap();
        let dy = orb_ui::model::Panel::new().slot_dy(&c.section, c.name());
        Pos2::new(c.x + c.w / 2.0, c.y + dy + c.h / 2.0)
    }

    fn center_of(kind: &str, id: &str) -> Pos2 {
        let c = layout::controls()
            .into_iter()
            .find(|c| c.id == id && c.kind == kind)
            .unwrap();
        let dy = orb_ui::model::Panel::new().slot_dy(&c.section, c.name());
        Pos2::new(c.x + c.w / 2.0, c.y + dy + c.h / 2.0)
    }

    fn move_to(&mut self, p: Pos2) {
        self.pos = p;
        self.frame(vec![Event::PointerMoved(p)]);
    }

    fn down(&mut self, mods: Modifiers) {
        let pos = self.pos;
        self.frame_mods(
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: mods,
            }],
            mods,
        );
    }

    fn up(&mut self) {
        let pos = self.pos;
        self.frame(vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
    }

    /// A click that is over in one frame (a trackpad's tap).
    fn tap(&mut self) {
        let pos = self.pos;
        let events = [true, false].map(|pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        self.frame(events.to_vec());
    }

    fn click_at(&mut self, p: Pos2) {
        self.move_to(p);
        self.down(Modifiers::NONE);
        self.up();
    }

    /// A click on the mode switch's place `pos` (0 pattern, 1 song, 2 the arranger).
    fn click_mode(&mut self, pos: usize) {
        let c = Self::center("transport.mode");
        self.move_to(c + Vec2::new(23.0 * (pos as f32 - 1.0), 0.0));
        self.down(Modifiers::NONE);
        self.up();
    }

    fn click(&mut self, id: &str) {
        self.click_at(Self::center(id));
    }

    /// Two clicks on the knob `id` within 0.1 s: a double click. Waits 0.4 s first, for the
    /// clicks before it to expire.
    fn double_click_knob(&mut self, id: &str) {
        for _ in 0..25 {
            self.frame(vec![]);
        }
        let p = Self::center_of("knob", id);
        self.click_at(p);
        self.click_at(p);
    }

    /// Drags a knob or fader `dy` panel pixels up (negative: down) from its center.
    fn drag(&mut self, id: &str, dy: f32) {
        let start = Self::center(id);
        self.move_to(start);
        self.down(Modifiers::NONE);
        self.move_to(start - Vec2::new(0.0, dy));
        self.up();
    }

    /// Presses a key for one frame.
    fn key(&mut self, key: egui::Key) {
        let ev = |pressed| Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![ev(true)]);
        self.frame(vec![ev(false)]);
    }
}

/// A device message.
fn dev(d: Device, sub: u8, data: &[u8]) -> Msg {
    Msg::Device {
        dev: d.id(),
        sub,
        data: data.to_vec(),
    }
}

fn global(id: u8, value: u32) -> Msg {
    Msg::Global { id, value }
}

// ---- the list of controls and what they send -----------------------------------------------

/// The `{ctrl, v}` sub of the devices that have one (`docs/song_load.md` section 4.10).
fn sub_of(d: Device) -> u8 {
    match d {
        Device::Tb303_1 | Device::Tb303_2 => 40,
        Device::Tr808 => 57,
        Device::Tr909 => 74,
        Device::Delay => 84,
        Device::Distortion => 92,
        Device::Compressor => 102,
        Device::Pcf => 114,
        Device::Mixer => unreachable!(),
    }
}

/// Every knob, fader and switch that sends a device `{ctrl, v}` (docs/ui_spec.md sections 5 to
/// 9): control id, device, controller.
fn param_controls() -> Vec<(String, Device, u8)> {
    use Device::*;
    let mut v: Vec<(String, Device, u8)> = vec![];
    for (k, d) in [(1, Tb303_1), (2, Tb303_2)] {
        for (n, c) in [
            ("wave", 8),
            ("tune", 2),
            ("cutoff", 3),
            ("reso", 4),
            ("envmod", 5),
            ("decay", 6),
            ("accent", 7),
            // this fork: the sub-oscillator
            ("sub", orb_engine::tb303::SUB),
        ] {
            v.push((format!("tb303_{k}.{n}"), d, c));
        }
    }
    let tr808 = [
        ("ac_level", 2),
        ("bd_level", 3),
        ("bd_tone", 4),
        ("bd_decay", 5),
        ("sd_level", 6),
        ("sd_tone", 7),
        ("sd_snappy", 8),
        ("lt_level", 9),
        ("lt_tuning", 10),
        ("slot3_switch", 11),
        ("mt_level", 12),
        ("mt_tuning", 13),
        ("slot4_switch", 14),
        ("ht_level", 15),
        ("ht_tuning", 16),
        ("slot5_switch", 17),
        ("rs_level", 18),
        ("slot6_switch", 19),
        ("cp_level", 20),
        ("slot7_switch", 21),
        ("cb_level", 22),
        ("cy_level", 23),
        ("cy_tone", 24),
        ("cy_decay", 25),
        ("oh_level", 26),
        ("oh_decay", 27),
        ("ch_level", 28),
    ];
    for (n, c) in tr808 {
        v.push((format!("tr808.{n}"), Tr808, c));
    }
    let tr909 = [
        ("ac_level", 2),
        ("bd_level", 3),
        ("bd_tune", 4),
        ("bd_attack", 5),
        ("bd_decay", 6),
        ("sd_level", 7),
        ("sd_tune", 8),
        ("sd_tone", 9),
        ("sd_snappy", 10),
        ("lt_level", 11),
        ("lt_tune", 12),
        ("lt_decay", 13),
        ("mt_level", 14),
        ("mt_tune", 15),
        ("mt_decay", 16),
        ("ht_level", 17),
        ("ht_tune", 18),
        ("ht_decay", 19),
        ("rs_level", 20),
        ("cp_level", 21),
        ("hh_level", 22),
        ("ch_decay", 23),
        ("oh_decay", 24),
        ("cc_level", 25),
        ("cc_tune", 26),
        ("rc_level", 27),
        ("rc_tune", 28),
        ("flam", 29),
    ];
    for (n, c) in tr909 {
        v.push((format!("tr909.{n}"), Tr909, c));
    }
    for (id, d, c) in [
        ("delay.on", Delay, 0),
        ("delay.triplet", Delay, 2),
        ("delay.feedback", Delay, 3),
        ("delay.pan", Delay, 4),
        ("dist.on", Distortion, 0),
        ("dist.amount", Distortion, 1),
        ("dist.shape", Distortion, 2),
        ("pcf.on", Pcf, 0),
        ("pcf.freq", Pcf, 1),
        ("pcf.q", Pcf, 2),
        ("pcf.amt", Pcf, 3),
        ("pcf.dec", Pcf, 5),
        ("pcf.mode", Pcf, 6),
    ] {
        v.push((id.to_string(), d, c));
    }
    v
}

/// The controls with no message: UI state, a display, a meter, or sent by other paths (listed in
/// the test that checks them).
const OTHER: &[&str] = &["tr808.mod_view", "tr909.flam_button", "tr909.flam"];

/// The engine's value of a device's controller in a snapshot: its live byte, or this fork's
/// 303 sub-oscillator level, which is not in the block.
fn engine_value(s: &orb_player::Snapshot, d: Device, ctrl: u8) -> u8 {
    match (d, ctrl) {
        (Device::Tb303_1, orb_engine::tb303::SUB) => s.sub[0],
        (Device::Tb303_2, orb_engine::tb303::SUB) => s.sub[1],
        _ => s.live[d as usize].as_slice()[live_index(d, ctrl)],
    }
}

/// The live byte index of a device's controller in the snapshot's live block.
fn live_index(d: Device, ctrl: u8) -> usize {
    if d == Device::Tr909 {
        orb_engine::tr909::internal_index(ctrl as usize)
    } else {
        ctrl as usize
    }
}

#[test]
fn every_knob_fader_and_switch_sends_its_device_message_and_the_engine_takes_it() {
    let mut h = Harness::new();
    let mut checked = vec![];
    for (id, d, ctrl) in param_controls() {
        let c = layout::controls()
            .into_iter()
            .find(|c| c.id == id && !(c.kind == "trigger"))
            .unwrap();
        h.take_log();
        match c.kind.as_str() {
            // up, or down from the top
            "knob" => {
                let up = h.app.panel.knob(&id) < 500;
                h.drag(&id, if up { 20.0 } else { -20.0 })
            }
            "hswitch" | "vswitch" => {
                // the half that changes the value
                let one = h.app.panel.switch(&id) == 1;
                let (fx, fy) = if c.kind == "hswitch" {
                    (if one { 0.25 } else { 0.75 }, 0.5)
                } else {
                    (0.5, if one { 0.25 } else { 0.75 })
                };
                h.click_at(Pos2::new(c.x + c.w * fx, c.y + c.h * fy));
            }
            "fader" => {
                let up = h.app.panel.fader(&id) < 500;
                h.drag(&id, if up { 12.0 } else { -12.0 })
            }
            "toggle" => h.click(&id),
            k => panic!("{id}: kind {k}"),
        }
        let value = match c.kind.as_str() {
            // (this fork) the 303's TUNE sends its semitone's value
            "knob" if orb_ui::behavior::is_tune(&id) => h.app.panel.value(&id).unwrap() as i32,
            "knob" => orb_ui::behavior::knob_send(h.app.panel.knob(&id)),
            "fader" => orb_ui::behavior::fader_send(h.app.panel.fader(&id)),
            "toggle" => h.app.panel.toggle_on(&id) as i32,
            _ => h.app.panel.switch(&id) as i32,
        } as u8;
        let log = h.take_log();
        // a fader pressed off its handle first jumps to the pointer: its last value counts
        let expected = dev(d, sub_of(d), &[ctrl, value]);
        assert_eq!(log.last(), Some(&expected), "{id}: wrong message");
        let all = if c.kind == "fader" { 2 } else { 1 };
        assert!(log.len() <= all, "{id}: {log:?}");
        h.calls(2);
        assert_eq!(
            engine_value(&h.snap(), d, ctrl),
            value,
            "{id}: the engine did not take {value}"
        );
        checked.push(format!(
            "{id} -> dev {} sub {} [{ctrl}, {value}]",
            d.id(),
            sub_of(d)
        ));
    }
    println!("{}", checked.join("\n"));
    // every control of those kinds is in the list or in OTHER
    let listed: Vec<String> = param_controls().into_iter().map(|p| p.0).collect();
    for c in layout::controls() {
        if matches!(c.kind.as_str(), "knob" | "fader" | "hswitch" | "vswitch")
            && (c.section.starts_with("tb303")
                // (this fork: the song's COMP is set from a channel's COMP face, `ccomp`)
                || ["tr808", "tr909", "delay", "dist", "pcf"].contains(&c.section.as_str()))
        {
            assert!(
                listed.contains(&c.id) || OTHER.contains(&c.id.as_str()),
                "{} has no entry",
                c.id
            );
        }
    }
}

#[test]
fn the_flam_knob_the_mod_view_and_the_flam_button() {
    let mut h = Harness::new();
    // The 909 flam knob is controller 29 of the 909.
    h.drag("tr909.flam", 10.0);
    let v = orb_ui::behavior::knob_send(h.app.panel.knob("tr909.flam"));
    assert_eq!(h.take_log(), vec![dev(Device::Tr909, 74, &[29, v as u8])]);
    // The Flam button and (this fork) FLIP are UI state: nothing is sent.
    h.click("tr808.flip");
    h.click("tr909.flam_button");
    assert_eq!(h.take_log(), vec![]);
}

#[test]
fn the_mixer_sends_msg_145_and_147() {
    let mut h = Harness::new();
    for c in 0..4u8 {
        let n = c + 1;
        // (control, field k of msg 147): mute 0, level 1, pan 2, delay send 3, dist 4 (this
        // fork: the channel's MUTE button sends the enable)
        h.take_log();
        h.click(&format!("mixer{n}.activity"));
        // (this fork: the lamp itself first, the controller a song's automation has)
        let lamp = orb_engine::frame::MUTE + c;
        assert_eq!(
            h.take_log(),
            vec![
                dev(Device::Mixer, 145, &[lamp, 1]),
                dev(Device::Mixer, 147, &[c, 0, 0])
            ],
            "mute {n}"
        );
        h.click(&format!("mixer{n}.activity"));
        h.take_log();
        // a press off the handle jumps it to the pointer, the drag then moves it: two values
        h.drag(&format!("mixer{n}.level"), 12.0);
        let v = orb_ui::behavior::fader_send(h.app.panel.fader(&format!("mixer{n}.level")));
        let log = h.take_log();
        assert_eq!(log.last(), Some(&dev(Device::Mixer, 147, &[c, 1, v as u8])));
        assert!(
            log.iter().all(
                |m| matches!(m, Msg::Device { dev: 0, sub: 147, data } if data[..2] == [c, 1])
            )
        );
        h.drag(&format!("mixer{n}.pan"), 20.0);
        let v = orb_ui::behavior::knob_send(h.app.panel.knob(&format!("mixer{n}.pan")));
        assert_eq!(
            h.take_log(),
            vec![dev(Device::Mixer, 147, &[c, 2, v as u8])]
        );
        h.drag(&format!("mixer{n}.delay"), 20.0);
        let v = orb_ui::behavior::knob_send(h.app.panel.knob(&format!("mixer{n}.delay")));
        assert_eq!(
            h.take_log(),
            vec![dev(Device::Mixer, 147, &[c, 3, v as u8])]
        );
        // this fork: DIST and PCF are knobs, on above 0; DIST sends the original's key, and
        // each its wet amount (WET + 3c + k), the knob's value (the COMP is the channel's own)
        let wet = |k: u8, id: &str, h: &Harness| {
            let v = orb_ui::behavior::knob_send(h.app.panel.knob(&format!("mixer{n}.{id}")));
            dev(Device::Mixer, 145, &[WET + 3 * c + k, v as u8])
        };
        h.drag(&format!("mixer{n}.dist"), 20.0);
        let w = wet(0, "dist", &h);
        assert_eq!(h.take_log(), vec![dev(Device::Mixer, 147, &[c, 4, 1]), w]);
        // more of it sends only the wet amount
        h.drag(&format!("mixer{n}.dist"), 20.0);
        let w = wet(0, "dist", &h);
        assert_eq!(h.take_log(), vec![w]);
        // the PCF's is an exclusive id: c + 1
        h.drag(&format!("mixer{n}.pcf"), 20.0);
        let w = wet(1, "pcf", &h);
        assert_eq!(h.take_log(), vec![dev(Device::Mixer, 145, &[2, c + 1]), w]);

        h.calls(2);
        let m = h.snap().mixer;
        let ch = m.channels[c as usize];
        assert_eq!((m.pcf_id, ch.dist, ch.enabled), (c + 1, 1, 1));
        assert_eq!(
            (ch.level as i32, ch.pan as i32, ch.send as i32),
            (
                orb_ui::behavior::fader_send(h.app.panel.fader(&format!("mixer{n}.level"))),
                orb_ui::behavior::knob_send(h.app.panel.knob(&format!("mixer{n}.pan"))),
                orb_ui::behavior::knob_send(h.app.panel.knob(&format!("mixer{n}.delay"))),
            )
        );
        // the knobs turned back to 0 turn them off
        h.drag(&format!("mixer{n}.pcf"), -400.0);
        assert_eq!(h.take_log(), vec![dev(Device::Mixer, 145, &[2, 0])]);
        h.drag(&format!("mixer{n}.dist"), -400.0);
        assert_eq!(h.take_log(), vec![dev(Device::Mixer, 147, &[c, 4, 0])]);
    }
    // this fork: the PCF on a second channel sends that channel's MORE (MORE + 2c), and the
    // first one letting go hands it the id
    h.drag("mixer1.pcf", 20.0);
    h.take_log();
    h.drag("mixer3.pcf", 20.0);
    let log = h.take_log();
    assert_eq!(log[0], dev(Device::Mixer, 145, &[MORE + 4, 1]));
    h.drag("mixer1.pcf", -400.0);
    assert_eq!(
        h.take_log(),
        vec![
            dev(Device::Mixer, 145, &[MORE + 4, 0]),
            dev(Device::Mixer, 145, &[2, 3])
        ]
    );
    h.calls(2);
    h.calls(2);
    let m = h.snap().mixer;
    assert_eq!((m.pcf_id, m.more[2][0]), (3, 0));
    h.drag("mixer3.pcf", -400.0);
    h.take_log();
    // the master: the fader is id 0, its Comp switch the compressor id 1
    h.drag("master.fader", 10.0);
    let v = orb_ui::behavior::fader_send(h.app.panel.fader("master.fader"));
    assert_eq!(
        h.take_log().last(),
        Some(&dev(Device::Mixer, 145, &[0, v as u8]))
    );
    // this fork: the LIMIT key (64) and its AMT knob (65), in place of the master's Comp
    h.click("master.limit");
    assert_eq!(h.take_log(), vec![dev(Device::Mixer, 145, &[64, 1])]);
    h.drag("master.limit_amt", 20.0);
    let amt = orb_ui::behavior::knob_send(h.app.panel.knob("master.limit_amt"));
    assert!(amt > 0);
    assert_eq!(
        h.take_log().last(),
        Some(&dev(Device::Mixer, 145, &[65, amt as u8]))
    );
    h.calls(2);
    let m = h.snap().mixer;
    assert_eq!(
        (m.master as i32, m.comp_id, m.limit, m.limit_amt as i32),
        (v, 0, 1, amt)
    );
}

#[test]
fn the_effect_arrows_send_steps_and_the_pcf_wave() {
    let mut h = Harness::new();
    h.click("delay.steps_up");
    h.click("delay.steps_down");
    h.click("delay.steps_down");
    assert_eq!(
        h.take_log(),
        vec![
            dev(Device::Delay, 84, &[1, 4]),
            dev(Device::Delay, 84, &[1, 3]),
            dev(Device::Delay, 84, &[1, 2]),
        ]
    );
    // the panel shows the engine's wave (the new song's default, 24) and steps from there
    let wave = h.snap().live[Device::Pcf as usize].as_slice()[4];
    assert_eq!(h.app.panel.display("pcf.pattern"), Some(wave as i32));
    h.click("pcf.pattern_up");
    h.click("pcf.pattern_up");
    assert_eq!(
        h.take_log(),
        vec![
            dev(Device::Pcf, 114, &[4, wave + 1]),
            dev(Device::Pcf, 114, &[4, wave + 2])
        ]
    );
    h.calls(2);
    let s = h.snap();
    assert_eq!(s.live[Device::Delay as usize].as_slice()[1], 2);
    assert_eq!(s.live[Device::Pcf as usize].as_slice()[4], wave + 2);
    assert_eq!(h.app.panel.display("delay.steps"), Some(2));
    assert_eq!(h.app.panel.display("pcf.pattern"), Some(wave as i32 + 2));
}

#[test]
fn the_transport_sends_msg_35() {
    let mut h = Harness::new();
    h.click_mode(1);
    h.click("transport.loop");
    h.click("transport.tempo_up");
    h.drag("transport.shuffle", 10.0);
    let shuffle = orb_ui::behavior::knob_send(h.app.panel.knob("transport.shuffle")) as u32;
    h.click("transport.loop_start_up");
    h.click("transport.loop_length_up");
    h.click("transport.ff");
    h.click("transport.bar_up");
    h.click("transport.record");
    h.click("transport.record");
    h.click("transport.play");
    h.calls(2);
    assert_eq!(
        h.take_log(),
        vec![
            global(0, 1),
            global(3, 1),
            global(4, 141_000),
            global(20, shuffle),
            // loop start up: {12, start} then {16, end} (the new song's loop is bar 1, one
            // bar long: the length is kept)
            global(12, BAR as u32),
            global(16, 2 * BAR as u32),
            // length up
            global(16, 3 * BAR as u32),
            // fast forward 10 bars, bar up
            global(8, 10 * BAR as u32),
            global(8, 11 * BAR as u32),
            global(2, 1),
            global(2, 0),
            global(1, 1),
        ]
    );
    let s = h.snap();
    assert!(s.playing && s.song_mode && s.loop_on);
    assert_eq!(
        (s.tempo, s.shuffle as u32, s.loop_start, s.loop_end),
        (141_000, shuffle, BAR as u32, 3 * BAR as u32)
    );
    // Stop while playing is {1, 0}; stopped, Stop locates ({8, t}) to the loop start, then to 0
    h.click("transport.stop");
    assert_eq!(h.take_log(), vec![global(1, 0)]);
    h.calls(2);
    assert!(!h.snap().playing);
    h.click("transport.stop");
    h.click("transport.stop");
    h.calls(2);
    let log = h.take_log();
    assert_eq!(log.len(), 2);
    assert!(matches!(log[0], Msg::Global { id: 8, .. }));
    assert_eq!(log[1], global(8, 0));
    assert_eq!(h.snap().tick, 0);
    assert_eq!(h.app.panel.display("transport.bar"), Some(1));
}

#[test]
fn the_pattern_sections_send_the_selection_the_header_and_the_switch() {
    let mut h = Harness::new();
    for (r, d) in [
        Device::Tb303_1,
        Device::Tb303_2,
        Device::Tr808,
        Device::Tr909,
    ]
    .into_iter()
    .enumerate()
    {
        let n = r + 1;
        let (hdr, base) = match r {
            0 | 1 => (42, 40),
            2 => (59, 57),
            _ => (76, 74),
        };
        h.take_log();
        // bank C, button 3: pattern 18; the bank click alone sends nothing
        h.click(&format!("pattern{n}.bankC"));
        assert_eq!(h.take_log(), vec![]);
        h.click(&format!("pattern{n}.pattern3"));
        assert_eq!(h.take_log(), vec![dev(d, base, &[1, 18])]);
        // Shuffle and Steps are the header of the selected pattern
        h.click(&format!("pattern{n}.shuffle"));
        h.click(&format!("pattern{n}.steps_down"));
        assert_eq!(
            h.take_log(),
            vec![dev(d, hdr, &[18, 0, 1]), dev(d, hdr, &[18, 1, 15])]
        );
        // on/off is controller 0
        h.click(&format!("pattern{n}.on"));
        assert_eq!(h.take_log(), vec![dev(d, base, &[0, 0])]);
        h.calls(2);
        let live = h.snap().live[d as usize];
        assert_eq!(&live.as_slice()[..2], &[0, 18]);
        // the engine holds the header
        let pat = h.engine_patterns(r);
        let len = if r < 2 { 98 } else { 194 };
        assert_eq!(&pat[18 * len..18 * len + 2], &[1, 15], "row {n}");
    }
}

#[test]
fn pattern_32_on_every_row_stopped_and_playing_does_not_panic() {
    // task-077: fill_views read 12-byte drum steps on the 303 rows and ran past pattern 31
    let mut h = Harness::new();
    for playing in [false, true] {
        if playing {
            h.click("transport.play");
        }
        for n in 1..=4 {
            // bank D, button 8: pattern 32 (index 31)
            h.click(&format!("pattern{n}.bankD"));
            h.click(&format!("pattern{n}.pattern8"));
            h.calls(2);
        }
        // edit a step of pattern 32 on each row
        h.click("tb303_1.key7");
        h.click("tb303_2.key7");
        let o = layout::TR808_ORIGIN;
        h.click_at(Pos2::new(o.0 + 16.0 + 8.0, o.1 + 91.0 + 8.0));
        let o = layout::TR909_ORIGIN;
        h.click_at(Pos2::new(o.0 + 29.0 + 10.0, o.1 + 86.0 + 8.0));
        h.calls(4);
        // the 808 step toggles (1, then 0); the 909 BD step cycles off, low (1), high (2)
        let want = [[7, 7, 1, 1], [7, 7, 0, 2]][playing as usize];
        for (r, &want) in want.iter().enumerate() {
            let len = if r < 2 { 98 } else { 194 };
            assert_eq!(h.app.panel.rows[r].pattern, 31, "row {r}");
            let pat = h.engine_patterns(r);
            assert_eq!(pat.len(), 32 * len);
            // 303: the note of step 1 at 2; drums: the BD column (1) of step 1 at 2 + 1
            let at = 31 * len + if r < 2 { 2 } else { 3 };
            assert_eq!(pat[at], want, "row {r} playing {playing}");
            assert_eq!(
                h.app.link.as_ref().unwrap().patterns()[r][at],
                want,
                "row {r} link"
            );
        }
    }
    h.click("transport.stop");
    h.calls(2);
}

#[test]
fn a_song_whose_pattern_select_is_past_31_opens_on_pattern_32() {
    // task-077: the select byte of a song file was stored unclamped
    for byte in [32u8, 255] {
        let mut h = Harness::new();
        let mut song =
            orb_ui::session::load_song(&root().join("tests/songs/shipped/Calm.rbs")).unwrap();
        song.tb303[0].params[1] = byte;
        song.tb303[1].params[1] = byte;
        song.tr808.params[1] = byte;
        song.tr909.params[1] = byte;
        let link = h.app.link.as_mut().unwrap();
        link.load(&song, Some(samples()), &mut h.app.panel).unwrap();
        for r in 0..4 {
            assert_eq!(h.app.panel.rows[r].pattern, 31, "row {r} byte {byte}");
        }
        h.calls(2);
        h.click("tb303_1.key7");
        h.click("tb303_2.key7");
        let o = layout::TR808_ORIGIN;
        h.click_at(Pos2::new(o.0 + 16.0 + 8.0, o.1 + 91.0 + 8.0));
        let o = layout::TR909_ORIGIN;
        h.click_at(Pos2::new(o.0 + 29.0 + 10.0, o.1 + 86.0 + 8.0));
        h.click("transport.play");
        h.calls(4);
    }
}

#[test]
fn the_303_step_editor_edits_the_pattern_as_the_original() {
    let mut h = Harness::new();
    // key 7 (G) on the edit step 1 of pattern 0: sub 45 {pattern, step, field 0 note, 7}
    h.click("tb303_1.key7");
    // (`tb303_1.accent` is both the accent knob and the accent button)
    h.click_at(Harness::center_of("trigger", "tb303_1.accent"));
    h.click("tb303_1.slide");
    h.click("tb303_1.up");
    h.click("tb303_1.down");
    h.click("tb303_1.note_pause");
    // a new song's steps are rests: Note/Pause flips "rest" to 0
    assert_eq!(
        h.take_log(),
        [
            [0, 0, 0, 7],
            [0, 0, 2, 1],
            [0, 0, 1, 1],
            [0, 0, 3, 1],
            [0, 0, 4, 1],
            [0, 0, 5, 0],
        ]
        .map(|d| dev(Device::Tb303_1, 45, &d))
    );
    // A step LED (this fork, instead of Step) chooses the edit step (nothing is sent); pitch
    // mode on goes back to step 1 and a key there advances
    h.click("tb303_1.stepled2");
    assert_eq!(h.app.panel.display("tb303_1.edit_step"), Some(2));
    h.click_at(Harness::center("tb303_1.pitch_button"));
    assert_eq!(h.app.panel.display("tb303_1.edit_step"), Some(1));
    h.click("tb303_1.key2");
    h.click("tb303_1.key4");
    assert_eq!(
        h.take_log(),
        // (this fork: step 2 was a rest, its key makes it a note)
        [[0, 0, 0, 2], [0, 1, 0, 4], [0, 1, 5, 0]].map(|d| dev(Device::Tb303_1, 45, &d))
    );
    h.calls(2);
    let pat = h.engine_patterns(0);
    // step 1: the flags set above, and the note 2 the pitch-mode key wrote over the 7
    assert_eq!(&pat[2..8], &[2, 1, 1, 1, 1, 0]);
    assert_eq!(&pat[8..14], &[4, 0, 0, 0, 0, 0], "step 2 key 4");
    // The other 303 is untouched
    assert_eq!(
        h.engine_patterns(1)[2..8],
        h.app.link.as_ref().unwrap().patterns()[1][2..8]
    );
    // Clear sends the whole pattern: sub 44 {pattern, 98 bytes}, steps note 0 and rest on
    h.click("tb303_1.clear");
    let log = h.take_log();
    assert_eq!(log.len(), 1);
    let Msg::Device {
        dev: 1,
        sub: 44,
        data,
    } = &log[0]
    else {
        panic!("{log:?}")
    };
    assert_eq!(data.len(), 1 + 98);
    assert_eq!(data[0], 0);
    for s in 0..16 {
        assert_eq!(&data[1 + 2 + 6 * s..1 + 8 + 6 * s], &[0, 0, 0, 0, 0, 1]);
    }
    h.calls(2);
    let pat = h.engine_patterns(0);
    assert!(pat[..98] == data[1..], "the engine has the cleared pattern");
}

#[test]
fn the_808_step_buttons_edit_the_selected_instrument_live() {
    let mut h = Harness::new();
    let o = layout::TR808_ORIGIN;
    // (this fork) the step keys: 22 px apart, centered at 18, y 89..111
    let strip = |step: usize| Pos2::new(o.0 + 18.0 + 22.0 * step as f32, o.1 + 100.0);
    // BD is selected at start: instrument 1. Drag over steps 1..4 from an empty step lights all.
    h.move_to(strip(0));
    h.down(Modifiers::NONE);
    h.move_to(strip(3));
    h.up();
    assert_eq!(
        h.take_log(),
        (0..4)
            .map(|s| dev(Device::Tr808, 62, &[0, s, 1, 1]))
            .collect::<Vec<_>>()
    );
    // select the snare from the legend row (x 10 + 22 i) and set step 5
    // (this fork) SD's name pill
    h.click_at(Pos2::new(o.0 + 6.0 + 29.5 * 2.5, o.1 + 80.0));
    h.click_at(strip(4));
    assert_eq!(h.take_log(), vec![dev(Device::Tr808, 62, &[0, 4, 2, 1])]);
    // a click on a lit step erases it
    h.click_at(strip(0));
    assert_eq!(h.take_log(), vec![dev(Device::Tr808, 62, &[0, 0, 2, 1])]);
    h.click_at(strip(4));
    assert_eq!(h.take_log(), vec![dev(Device::Tr808, 62, &[0, 4, 2, 0])]);
    h.calls(2);
    let pat = h.engine_patterns(2);
    // step s, instrument i at 2 + 12 s + i
    for s in 0..4 {
        assert_eq!(pat[2 + 12 * s + 1], 1, "BD step {s}");
    }
    assert_eq!(pat[2 + 12 * 4 + 2], 0);
    assert_eq!(pat[2], 0);
}

#[test]
fn the_909_step_buttons_send_the_values_of_the_modifiers_and_clear_the_other_hihat() {
    let mut h = Harness::new();
    let o = layout::TR909_ORIGIN;
    let strip = |step: usize| Pos2::new(o.0 + 29.0 + 21.0 * step as f32 + 10.0, o.1 + 86.0 + 8.0);
    let click_mods = |h: &mut Harness, p: Pos2, m: Modifiers| {
        h.move_to(p);
        h.down(m);
        h.up();
    };
    // BD (selected at start): off -> low -> high -> off
    h.click_at(strip(0));
    h.click_at(strip(0));
    h.click_at(strip(0));
    assert_eq!(
        h.take_log(),
        [1, 2, 0].map(|v| dev(Device::Tr909, 79, &[0, 0, 1, v]))
    );
    // Ctrl: 1, Alt: 2, Ctrl+Alt: flam 3
    click_mods(&mut h, strip(1), Modifiers::CTRL);
    click_mods(&mut h, strip(2), Modifiers::ALT);
    click_mods(&mut h, strip(3), Modifiers::CTRL | Modifiers::ALT);
    assert_eq!(
        h.take_log(),
        [(1, 1), (2, 2), (3, 3)].map(|(s, v)| dev(Device::Tr909, 79, &[0, s, 1, v]))
    );
    // CH (instrument 8) on step 5, then OH (9) on the same step clears the CH: two messages
    h.click_at(Pos2::new(o.0 + 236.0 + 21.0 * 2.0 + 10.0, o.1 + 11.0));
    assert_eq!(h.app.panel.inst909, 8);
    h.click_at(strip(4));
    h.click_at(Pos2::new(o.0 + 236.0 + 21.0 * 3.0 + 10.0, o.1 + 11.0));
    assert_eq!(h.app.panel.inst909, 9);
    h.take_log();
    h.click_at(strip(4));
    assert_eq!(
        h.take_log(),
        vec![
            dev(Device::Tr909, 79, &[0, 4, 9, 1]),
            dev(Device::Tr909, 79, &[0, 4, 8, 0])
        ]
    );
    h.calls(2);
    let pat = h.engine_patterns(3);
    let at = |s: usize, i: usize| pat[2 + 12 * s + i];
    assert_eq!((at(1, 1), at(2, 1), at(3, 1)), (1, 2, 3));
    assert_eq!((at(4, 8), at(4, 9)), (0, 1));
}

#[test]
fn edits_are_heard_on_the_next_pass_of_the_pattern() {
    let mut h = Harness::new();
    // the empty song is silent
    h.click("transport.play");
    let silent = h.calls(40);
    assert!(silent.iter().all(|&s| s == 0), "an empty song is silent");
    // light BD steps 1, 5, 9, 13 of the 808 while it plays
    let o = layout::TR808_ORIGIN;
    for s in [0, 4, 8, 12] {
        h.click_at(Pos2::new(o.0 + 16.0 + 16.0 * s as f32 + 8.0, o.1 + 99.0));
    }
    // up to a pass of the pattern later (16 steps = one bar = 75 calls at 140 BPM)
    let heard = h.calls(80);
    assert!(heard.iter().any(|&s| s != 0), "the BD is heard");
    // the pattern lights follow playback: the running light is on a step
    let mut steps = vec![];
    for _ in 0..40 {
        h.calls(1);
        steps.push(h.app.panel.playing_step808);
    }
    assert!(steps.iter().any(|s| s.is_some()));
    assert!(steps.windows(2).any(|w| w[0] != w[1]), "it moves");
}

#[test]
fn a_new_pattern_starts_at_the_bar_line_but_the_panel_shows_it_at_once() {
    let mut h = Harness::new();
    let o = layout::TR808_ORIGIN;
    // pattern 0: BD on step 1; pattern 1 stays empty
    h.click_at(Pos2::new(o.0 + 16.0 + 8.0, o.1 + 99.0));
    h.click("transport.play");
    h.calls(30);
    assert_eq!(h.snap().patterns[2], Some(0));
    h.click("pattern3.pattern2");
    assert_eq!(h.app.panel.rows[2].pattern, 1);
    // the strip shows pattern 1 (empty) at once
    h.calls(1);
    assert!(!h.app.panel.steps808[1][0]);
    // still the old pattern for part of the bar, the new one after the bar line
    let mut change = None;
    for i in 0..120 {
        h.calls(1);
        let s = h.snap();
        if s.patterns[2] == Some(1) {
            change = Some((i, s.tick));
            break;
        }
    }
    let (i, tick) = change.expect("the pattern changes");
    println!("pattern change after {i} calls at tick {tick}");
    assert!(i > 0, "not at once");
    assert!(tick % BAR < 24, "at the bar line: tick {tick}");
    // and back to pattern 0: the strip shows its BD again
    h.click("pattern3.pattern1");
    h.calls(1);
    assert!(h.app.panel.steps808[1][0]);
}

// ---- songs ---------------------------------------------------------------------------------

/// The max |sample| of an output.
fn peak(o: &[i16]) -> i32 {
    o.iter().map(|&s| (s as i32).abs()).max().unwrap_or(0)
}

#[test]
fn a_shipped_song_plays_in_song_mode_and_the_panel_follows() {
    let mut h = Harness::with_song("tests/songs/shipped/Fast Forward.rbs");
    let s = h.snap();
    assert!(s.song_mode && !s.playing);
    assert!(h.app.panel.transport.song_mode);
    h.click("transport.play");
    let mut out = vec![];
    let mut max_bar = 0;
    let mut patterns_seen = std::collections::HashSet::new();
    let mut steps808 = std::collections::HashSet::new();
    let mut meter = 0;
    for _ in 0..600 {
        out.extend(h.calls(1));
        let s = h.snap();
        if s.frames <= h.app.link.as_ref().unwrap().adopts_after() {
            continue; // the call before the commands show (the panel keeps its own values)
        }
        // the panel shows the engine's position, bar and tempo
        assert_eq!(h.app.panel.transport.position, s.tick);
        assert_eq!(h.app.panel.display("transport.bar"), Some(s.tick / BAR + 1));
        assert_eq!(h.app.panel.transport.tempo, s.tempo as i32);
        assert!(h.app.panel.transport.playing);
        max_bar = max_bar.max(s.tick / BAR);
        for r in 0..4 {
            // the selected pattern of each section follows the song's live pattern
            let live = s.live[r + 1].as_slice()[1];
            assert_eq!(h.app.panel.rows[r].pattern, live, "row {r}");
            patterns_seen.insert((r, live));
        }
        steps808.insert(h.app.panel.playing_step808);
        meter = meter.max(h.app.panel.meters["master.meter_l"]);
    }
    assert!(peak(&out) > 1000, "the song is heard");
    assert!(max_bar >= 6, "bar {max_bar}");
    assert!(patterns_seen.len() > 4, "the pattern buttons moved");
    assert!(steps808.len() > 8, "the 808 running light moves");
    assert!(meter > 0, "the master meter moves");
    assert_eq!(h.snap().faulted_calls, 0);
    // Stop: the song stops; stopped, the position stays; Stop again goes to the loop start
    h.click("transport.stop");
    h.calls(2);
    assert!(!h.snap().playing);
    assert!(!h.app.panel.transport.playing);
}

#[test]
fn a_shipped_song_plays_in_pattern_mode_and_the_switch_follows() {
    let mut h = Harness::with_song("tests/songs/shipped/Calm.rbs");
    // to pattern mode before playing: the selected patterns loop
    h.click_mode(0);
    assert!(!h.app.panel.transport.song_mode);
    h.click("transport.play");
    let out = h.calls(200);
    let s = h.snap();
    assert!(s.playing && !s.song_mode);
    assert!(peak(&out) > 1000, "the patterns are heard");
    assert_eq!(
        h.app.panel.display("transport.bar"),
        None,
        "disabled in pattern mode"
    );
    // a pattern chosen by hand plays after the bar line and stays
    let before = s.patterns[0];
    h.click("pattern1.pattern8");
    h.calls(100);
    assert_eq!(h.snap().patterns[0], Some(7));
    assert_ne!(before, Some(7));
    h.calls(100);
    assert_eq!(h.snap().patterns[0], Some(7));
}

#[test]
fn msg_35_widths_and_record_off_messages() {
    // ids 4, 8, 12, 16 carry a big-endian u32, the others one byte (docs/song_load.md section 2)
    assert_eq!(global(4, 141_000).encode(), [35, 4, 0, 2, 38, 200]);
    assert_eq!(global(8, 768).encode(), [35, 8, 0, 0, 3, 0]);
    assert_eq!(global(12, 768).encode(), [35, 12, 0, 0, 3, 0]);
    assert_eq!(global(16, 1536).encode(), [35, 16, 0, 0, 6, 0]);
    assert_eq!(global(1, 1).encode(), [35, 1, 1]);
    assert_eq!(global(20, 84).encode(), [35, 20, 84]);
    // rewind, fast forward, bar down and Stop turn record off: `{2, 0}` before the move
    let mut h = Harness::new();
    h.click_mode(1);
    for (id, then) in [
        ("transport.rewind", global(8, 0)),
        ("transport.ff", global(8, 10 * BAR as u32)),
        ("transport.bar_down", global(8, 9 * BAR as u32)),
    ] {
        h.click("transport.record");
        h.take_log();
        h.click(id);
        assert_eq!(h.take_log(), vec![global(2, 0), then], "{id}");
    }
    h.click("transport.record");
    h.take_log();
    h.click("transport.stop");
    assert_eq!(h.take_log()[0], global(2, 0));
    // bar up keeps record on
    h.click("transport.record");
    h.take_log();
    h.click("transport.bar_up");
    assert_eq!(h.take_log().len(), 1);
}

#[test]
fn the_panel_ignores_snapshots_older_than_its_commands() {
    let mut h = Harness::new();
    h.calls(3);
    let before = h.snap().frames;
    h.click("delay.on");
    let link = h.app.link.as_ref().unwrap();
    // the call that has started when the commands are pushed does not drain them: its
    // snapshot (before + one call) is not taken, the one after it is
    assert_eq!(link.adopts_after(), before + CALL_FRAMES as u64);
    let on = h.app.panel.toggle_on("delay.on");
    h.calls(1);
    assert_eq!(h.app.panel.toggle_on("delay.on"), on);
    h.calls(2);
    assert_eq!(h.app.panel.toggle_on("delay.on"), on);
    assert_eq!(
        h.snap().live[Device::Delay as usize].as_slice()[0],
        on as u8
    );
}

#[test]
fn load_sends_the_events_the_panel_had_first() {
    let mut h = Harness::new();
    h.move_to(Harness::center("transport.loop"));
    h.down(Modifiers::NONE);
    // an event still in the panel when a song is loaded is sent, not dropped with the panel
    h.app.panel.events.push(orb_ui::model::Event::Set {
        id: "transport.shuffle".into(),
        value: 40,
    });
    h.take_log();
    let song = orb_ui::session::load_song(&root().join("tests/songs/shipped/Calm.rbs")).unwrap();
    let link = h.app.link.as_mut().unwrap();
    link.load(&song, Some(samples()), &mut h.app.panel).unwrap();
    assert_eq!(h.take_log(), vec![global(20, 40)]);
}

#[test]
fn the_mode_switch_changes_mode_while_playing_and_space_plays_and_stops() {
    // Calm has no PCF: the PCF's step after a return to pattern mode while playing differs from
    // the original's (task-069), so a song with a PCF is not used for this switch.
    let mut h = Harness::with_song("tests/songs/shipped/Calm.rbs");
    h.key(egui::Key::Space);
    assert_eq!(h.take_log(), vec![global(1, 1)]);
    let a = h.calls(50);
    assert!(h.snap().playing && h.snap().song_mode);
    assert!(peak(&a) > 0);
    h.click_mode(0);
    h.calls(2);
    // pattern mode turns record off (`sub_42A058`, 0x42A4CC), whatever record was
    assert_eq!(h.take_log(), vec![global(0, 0), global(2, 0)]);
    let s = h.snap();
    assert!(s.playing && !s.song_mode && !h.app.panel.transport.song_mode);
    assert!(peak(&h.calls(50)) > 0, "the patterns play on");
    h.click_mode(1);
    h.calls(50);
    assert!(h.snap().song_mode && h.app.panel.transport.song_mode);
    assert_eq!(h.snap().faulted_calls, 0);
    h.key(egui::Key::Space);
    h.calls(2);
    assert!(!h.snap().playing);
}

/// task-090: a song loaded while another plays stops it and becomes current at once, stopped
/// (the player's own pending-song path is tested in orb-player).
#[test]
fn a_song_loaded_while_another_plays_stops_it() {
    let mut h = Harness::with_song("tests/songs/shipped/Calm.rbs");
    h.click("transport.play");
    h.calls(20);
    let g = h.snap().generation;
    h.load("tests/songs/shipped/Fast Forward.rbs");
    h.calls(3);
    let s = h.snap();
    assert!(!s.pending && !s.playing && s.generation == g + 1);
    assert_eq!(s.tick, 0);
    // the panel shows the new song; Play starts it
    let tempo = h.app.panel.transport.tempo;
    h.click("transport.play");
    h.calls(3);
    let s = h.snap();
    assert!(!s.pending && s.generation == g + 1 && s.playing);
    assert_eq!(h.app.panel.transport.tempo, tempo);
    assert_eq!(s.tempo as i32, tempo);
}

#[test]
fn the_knobs_follow_the_songs_automation() {
    // Fast Forward automates controllers: the panel's knobs move with the song
    let mut h = Harness::with_song("tests/songs/shipped/Fast Forward.rbs");
    h.click("transport.play");
    let mut seen = std::collections::HashSet::new();
    for _ in 0..800 {
        h.calls(1);
        let s = h.snap();
        let live = s.live[Device::Tb303_1 as usize].as_slice()[3];
        assert_eq!(
            orb_ui::behavior::knob_send(h.app.panel.knob("tb303_1.cutoff")),
            live as i32
        );
        seen.insert(live);
    }
    assert!(seen.len() > 3, "the cutoff moved: {seen:?}");
}

#[test]
fn the_wind_bar_and_loop_arrows_send_nothing_in_pattern_mode() {
    // `sub_42A058` tests them inside the song-mode block (0x42A074); tempo and the loop switch
    // are outside it
    let mut h = Harness::new();
    for id in [
        "transport.rewind",
        "transport.ff",
        "transport.bar_up",
        "transport.bar_down",
        "transport.loop_start_up",
        "transport.loop_start_down",
        "transport.loop_length_up",
        "transport.loop_length_down",
    ] {
        h.click(id);
    }
    assert_eq!(h.take_log(), vec![]);
    let t = &h.app.panel.transport;
    assert_eq!((t.position, t.loop_start, t.loop_end), (0, 0, BAR));
    h.click("transport.tempo_up");
    h.click("transport.loop");
    assert_eq!(h.take_log(), vec![global(4, 141_000), global(3, 1)]);
    // song mode: they send their messages
    h.click_mode(1);
    h.click("transport.ff");
    h.click("transport.loop_length_up");
    assert_eq!(
        h.take_log(),
        vec![
            global(0, 1),
            global(8, 10 * BAR as u32),
            global(16, 2 * BAR as u32)
        ]
    );
}

/// The knobs of the song's devices (not this fork's FLIP faces' pans, which the panel keeps).
fn knob_ids() -> Vec<String> {
    layout::controls()
        .into_iter()
        .filter(|c| c.kind == "knob" && !orb_ui::model::FLIP_FACES.contains(&c.section.as_str()))
        // the channels' COMP faces (this fork) are closed in a new song
        .filter(|c| !c.section.starts_with("ccomp"))
        // the mixer's DIST, PCF and COMP knobs (this fork) are the original's keys: off in a
        // new song, and a double click does not set them
        .filter(|c| orb_ui::model::mixer_insert(&c.id).is_none())
        // the second effects' (this fork) are hidden while one slot holds each effect
        .filter(|c| orb_ui::model::fx_instance(&c.section).is_none_or(|(_, i)| i == 0))
        .filter(|c| !c.section.starts_with("mixer") || !c.name().ends_with("_b"))
        // and the effects no slot holds in a new song (the chorus, the flanger, the phaser)
        .filter(|c| !orb_ui::model::Panel::new().out_of_slots(&c.section, c.name()))
        .map(|c| c.id)
        .collect()
}

/// The engine's value of the knob `id`, from the snapshot.
fn engine_knob(h: &mut Harness, id: &str) -> u8 {
    let s = h.snap();
    let (section, name) = id.split_once('.').unwrap();
    if id == "transport.shuffle" {
        s.shuffle
    } else if let Some(orb_ui::link::MixerTarget::Global(g)) = orb_ui::link::mixer_target(id)
        && g >= orb_engine::frame::DELAY_B
    {
        // this fork: the second effects' knobs and the channels' knobs of them
        s.mixer.fork(g).unwrap()
    } else if let Some(n) = section.strip_prefix("mixer") {
        let ch = &s.mixer.channels[n.parse::<usize>().unwrap() - 1];
        if name == "pan" { ch.pan } else { ch.send }
    } else if id == "master.limit_amt" {
        s.mixer.limit_amt
    } else {
        let (d, ctrl) = orb_ui::link::controls()[id];
        engine_value(&s, d, ctrl)
    }
}

#[test]
fn a_double_click_sets_every_knob_to_its_value_in_a_new_song() {
    let mut h = Harness::new();
    let knobs = knob_ids();
    // (this fork: each 303's SUB knob, + 2; the master's limiter's AMT, + 1; the PCF's four
    // sliders are knobs, + 4; the channels' EQ knobs, + 12; the reverb in the fourth slot and
    // the channels' sends into it in place of the COMP, + 4)
    assert_eq!(knobs.len(), 100);
    for id in &knobs {
        // the panel shows the new empty song: its value is the knob's default
        let new_song = h.app.panel.value(id).unwrap();
        let default = h.app.link.as_ref().unwrap().knob_default(id);
        assert_eq!(default, Some(new_song), "{id}");
        let up = h.app.panel.knob(id) < 500;
        h.drag(id, if up { 20.0 } else { -20.0 });
        h.calls(2);
        assert_ne!(engine_knob(&mut h, id), new_song, "{id} was dragged away");
        h.take_log();

        h.double_click_knob(id);
        assert_eq!(h.app.panel.value(id), Some(new_song), "{id}");
        assert_eq!(
            h.take_log().len(),
            1,
            "{id}: one message, as a drag sends it"
        );
        h.calls(2);
        assert_eq!(
            engine_knob(&mut h, id),
            new_song,
            "{id}: the engine did not take {new_song}"
        );
        assert_eq!(h.app.panel.value(id), Some(new_song), "{id} stays");
    }
    // the mixer's pan knobs are centered and its delay sends closed in a new song
    let link = h.app.link.as_ref().unwrap();
    assert_eq!(link.knob_default("mixer1.pan"), Some(64));
    assert_eq!(link.knob_default("mixer4.delay"), Some(0));
}

/// The engine's value of the fader `id`, from the snapshot.
fn engine_fader(h: &mut Harness, id: &str) -> u8 {
    let s = h.snap();
    let (section, _) = id.split_once('.').unwrap();
    if id == "master.fader" {
        s.mixer.master
    } else if let Some(n) = section.strip_prefix("mixer") {
        s.mixer.channels[n.parse::<usize>().unwrap() - 1].level
    } else {
        let (d, ctrl) = orb_ui::link::controls()[id];
        engine_value(&s, d, ctrl)
    }
}

/// (this fork) A double click on a fader's handle sets it to its value in a new song, as on
/// the knobs: the mixer's levels and the master.
#[test]
fn a_double_click_sets_every_fader_to_its_value_in_a_new_song() {
    let mut h = Harness::new();
    let faders: Vec<_> = layout::controls()
        .into_iter()
        .filter(|c| c.kind == "fader")
        .collect();
    // (this fork: the PCF's four are knobs)
    assert_eq!(faders.len(), 5);
    for c in &faders {
        let id = c.id.as_str();
        let new_song = h.app.panel.value(id).unwrap();
        let default = h.app.link.as_ref().unwrap().knob_default(id);
        assert_eq!(default, Some(new_song), "{id}");
        let up = h.app.panel.fader(id) < 500;
        h.drag(id, if up { 15.0 } else { -15.0 });
        h.calls(2);
        assert_ne!(engine_fader(&mut h, id), new_song, "{id} was dragged away");
        h.take_log();

        for _ in 0..25 {
            h.frame(vec![]);
        }
        let top = orb_ui::behavior::fader_handle_top(h.app.panel.fader(id));
        let p = Pos2::new(c.x + c.w / 2.0, c.y + top + 5.5);
        h.click_at(p);
        h.click_at(p);
        assert_eq!(h.app.panel.value(id), Some(new_song), "{id}");
        assert_eq!(h.take_log().len(), 1, "{id}: one message");
        h.calls(2);
        assert_eq!(engine_fader(&mut h, id), new_song, "{id}: the engine");
    }
}

#[test]
fn a_double_click_on_a_knob_at_its_default_sends_nothing() {
    let mut h = Harness::new();
    let before = h.app.panel.value("tb303_1.cutoff");
    h.double_click_knob("tb303_1.cutoff");
    assert_eq!(h.app.panel.value("tb303_1.cutoff"), before);
    assert_eq!(h.take_log(), vec![]);
}

#[test]
fn two_slow_clicks_on_a_knob_are_not_a_double_click() {
    let mut h = Harness::new();
    h.drag("tb303_1.cutoff", 20.0);
    let dragged = h.app.panel.knob("tb303_1.cutoff");
    h.take_log();
    h.click("tb303_1.cutoff");
    // 0.8 s: longer than a double click
    for _ in 0..50 {
        h.frame(vec![]);
    }
    h.click("tb303_1.cutoff");
    assert_eq!(h.app.panel.knob("tb303_1.cutoff"), dragged);
    assert_eq!(h.take_log(), vec![]);
}

#[test]
fn a_double_click_sets_the_new_songs_value_with_another_song_open() {
    let mut h = Harness::with_song("tests/songs/shipped/Calm.rbs");
    let link = h.app.link.as_ref().unwrap();
    // the knobs the song holds at another value than a new song
    let moved: Vec<(String, u8)> = knob_ids()
        .into_iter()
        .map(|id| {
            let d = link.knob_default(&id).unwrap();
            (id, d)
        })
        .filter(|(id, d)| h.app.panel.value(id) != Some(*d))
        .collect();
    assert!(moved.len() > 10, "the song moved knobs: {}", moved.len());
    for (id, default) in &moved {
        h.double_click_knob(id);
        h.calls(2);
        assert_eq!(h.app.panel.value(id), Some(*default), "{id}");
    }
}

#[test]
fn a_double_click_while_recording_is_recorded_as_a_drag_is() {
    let mut h = Harness::new();
    h.click_mode(1);
    h.click("transport.record");
    h.click("transport.play");
    h.calls(20);
    assert!(h.app.panel.transport.recording);
    h.drag("tb303_1.cutoff", 20.0);
    let dragged = h.app.panel.value("tb303_1.cutoff").unwrap();
    h.calls(10);
    h.double_click_knob("tb303_1.cutoff");
    h.calls(10);
    h.click("transport.record");
    h.calls(2);
    assert!(!h.app.panel.transport.recording);

    let link = h.app.link.as_ref().unwrap();
    let default = link.knob_default("tb303_1.cutoff").unwrap();
    // the cutoff (controller 3) of the first 303's track: the drag, then the reset, then the
    // event record off adds at its tick (after two drags too)
    let recorded: Vec<u8> = link.recorded_tracks().expect("the merge's tracks")[1]
        .iter()
        .filter(|e| e.tick > 0 && e.ctrl == 3)
        .map(|e| e.value)
        .collect();
    assert_ne!(dragged, default);
    assert_eq!(recorded.len(), 3, "{recorded:?}");
    assert_eq!(recorded[..2], [dragged, default]);
}

#[test]
fn the_songs_automation_moves_a_knob_on_after_a_double_click() {
    // Fast Forward automates the first 303's cutoff (controller 3)
    let mut h = Harness::with_song("tests/songs/shipped/Fast Forward.rbs");
    let default = h.app.link.as_ref().unwrap().knob_default("tb303_1.cutoff");
    let default = default.unwrap();
    h.click("transport.play");
    let mut calls = 0;
    while engine_knob(&mut h, "tb303_1.cutoff") == default {
        h.calls(1);
        calls += 1;
        assert!(calls < 800, "the automation never left {default}");
    }
    h.take_log();
    h.double_click_knob("tb303_1.cutoff");
    assert_eq!(h.take_log(), vec![dev(Device::Tb303_1, 40, &[3, default])]);
    // the panel keeps following the engine, and the song moves the cutoff again
    let mut seen = std::collections::HashSet::new();
    for _ in 0..800 {
        h.calls(1);
        let live = engine_knob(&mut h, "tb303_1.cutoff");
        assert_eq!(h.app.panel.value("tb303_1.cutoff"), Some(live));
        seen.insert(live);
    }
    assert!(seen.len() > 3, "the cutoff moved: {seen:?}");
}

/// (this fork) A double click on an effects lamp of a FLIP face (egui's, as on the knobs) sets
/// that slot's lamp of every sound of the drum machine as the first click left that lamp: one
/// on turns all off, one off all on. A single click changes only its own lamp, and so does
/// each of two clicks slower than a double click.
#[test]
fn a_double_click_on_an_fx_lamp_sets_every_sound() {
    let mut h = Harness::new();
    // frames of 16 ms: a click takes 3
    let frames = |h: &mut Harness, n: usize| {
        for _ in 0..n {
            h.frame(vec![]);
        }
    };
    let lit = |m: &orb_engine::frame::voices::VoiceMix, i: usize, s: usize| m.lamps[i] & 1 << s;
    for (dev, k) in [("tr808", 0), ("tr909", 1)] {
        h.click(&format!("{dev}.flip"));
        let wait = |h: &mut Harness| frames(h, 40);
        wait(&mut h);
        let fx = |i: usize| format!("{dev}f.fx{i}_1");
        // too slow (0.5 s): two clicks, the sound as it was
        h.click(&fx(2));
        frames(&mut h, 28);
        h.click(&fx(2));
        let m = h.app.panel.voice_mix(k);
        assert!(
            m.lamps[2] == 0b1111 && m.lamps[3] == 0b1111,
            "{dev}: two slow clicks"
        );
        wait(&mut h);
        h.click(&fx(3));
        h.click(&fx(3));
        let m = h.app.panel.voice_mix(k);
        assert!(
            m.lamps[1..12].iter().all(|&l| l == 0b1101),
            "{dev}: all off"
        );
        wait(&mut h);
        h.click(&fx(5));
        let m = h.app.panel.voice_mix(k);
        assert!(
            lit(&m, 5, 1) != 0 && lit(&m, 4, 1) == 0 && lit(&m, 6, 1) == 0,
            "{dev}: one click, one lamp"
        );
        wait(&mut h);
        h.click(&fx(1));
        h.click(&fx(1));
        let m = h.app.panel.voice_mix(k);
        assert!(m.lamps[1..12].iter().all(|&l| l == 0b1111), "{dev}: all on");
    }
}

/// This fork: the second delay's controls and the channels' sends into it are the mixer's
/// controllers (msg 145 `{DELAY_B + p}`, `{SEND_B + c}`).
#[test]
fn the_second_delay_sends_the_mixers_controllers() {
    use orb_engine::frame::{DELAY_B, SEND_B};
    use orb_ui::link::{MixerTarget::Global, mixer_target};
    for (p, name) in ["on", "steps", "triplet", "feedback", "pan"]
        .into_iter()
        .enumerate()
    {
        let id = format!("delay_b.{name}");
        assert_eq!(mixer_target(&id), Some(Global(DELAY_B + p as u8)), "{id}");
    }
    for c in 1..=4u8 {
        assert_eq!(
            mixer_target(&format!("mixer{c}.delay_b")),
            Some(Global(SEND_B + c - 1))
        );
    }
    assert_eq!(mixer_target("delay_b.meter"), None);
}

/// This fork: the second DIST's, PCF's and COMP's controls and the channels' knobs of them are
/// the mixer's controllers (msg 145 `{DIST_B + p}`.., `{WET_B + 3c + k}`), and reach the engine.
#[test]
fn the_second_dist_pcf_and_comp_reach_the_engine() {
    use orb_engine::frame::{COMP_B, DIST_B, FX_PCF, PCF_B, WET_B};
    use orb_ui::link::{MixerTarget::Global, mixer_target};
    for (id, g) in [
        ("dist_b.on", DIST_B),
        ("dist_b.shape", DIST_B + 2),
        ("pcf_b.pattern", PCF_B + 4),
        ("pcf_b.mode", PCF_B + 6),
        ("comp_b.threshold", COMP_B + 2),
        ("mixer1.dist_b", WET_B),
        ("mixer3.pcf_b", WET_B + 7),
        ("mixer4.comp_b", WET_B + 11),
    ] {
        assert_eq!(mixer_target(id), Some(Global(g)), "{id}");
    }
    assert_eq!(mixer_target("pcf_b.meter"), None);
    // (this fork) the DISTs' kinds, their lamps
    assert_eq!(
        mixer_target("dist.kind"),
        Some(Global(orb_engine::frame::DIST_KIND))
    );
    assert_eq!(
        mixer_target("dist_b.kind"),
        Some(Global(orb_engine::frame::DIST_KIND + 1))
    );
    {
        let mut h = Harness::new();
        assert!(h.app.panel.radio_on("dist.kind0"));
        h.app.panel.press("dist.kind5", 0.0);
        assert!(h.app.panel.radio_on("dist.kind5") && !h.app.panel.radio_on("dist.kind0"));
        assert!(!h.app.panel.radio_on("dist_b.kind5"));
        h.frame(vec![]);
        h.calls(2);
        assert_eq!(h.snap().mixer.dist_kind, [5, 0]);
    }
    // a second PCF in the delay's slot, channel 2 hears it, its pattern one up
    let mut h = Harness::new();
    h.app.panel.put_slot(0, FX_PCF);
    h.app.panel.set_knob("mixer2.pcf_b", 1000);
    let before = h.app.panel.display("pcf_b.pattern").unwrap();
    h.app.panel.arrow("pcf_b.pattern_up");
    h.frame(vec![]);
    h.calls(2);
    let s = h.snap();
    assert_eq!(s.mixer.slots[0], FX_PCF | orb_engine::frame::SLOT_B);
    assert_eq!(s.mixer.wet_b[1][1], 127);
    assert_eq!(s.mixer.pcf_b[4] as i32, before + 1);
    h.frame(vec![]);
    assert!(!h.app.panel.out_of_slots("pcf_b", "freq"));
    assert_eq!(h.app.panel.display("pcf_b.pattern"), Some(before + 1));
}

/// (this fork) The chorus, the flanger and the phaser: a slot's menu puts one in, the
/// channel's knob in that slot sends into it, its face's display, switch and knobs reach the
/// engine; a second one has its own.
#[test]
fn the_chorus_flanger_and_phaser_reach_the_engine() {
    use orb_engine::frame::{FX_CHO, FX_PHA, MOD, MOD_SEND};
    use orb_ui::link::{MixerTarget::Global, mixer_target};
    for (id, g) in [
        ("cho.on", MOD),
        ("cho.voices", MOD + 6),
        ("cho_b.type", MOD + 8),
        ("fla.fdbk", MOD + 20),
        ("pha.stages", MOD + 29),
        ("pha_b.fdbk", MOD + 41),
        ("mixer1.cho", MOD_SEND),
        ("mixer2.fla_b", MOD_SEND + 9),
        ("mixer4.pha_b", MOD_SEND + 23),
    ] {
        assert_eq!(mixer_target(id), Some(Global(g)), "{id}");
    }
    let mut h = Harness::new();
    assert!(h.app.panel.out_of_slots("cho", "delay"));
    assert!(h.app.panel.can_put(2, FX_CHO));
    h.app.panel.put_slot(2, FX_CHO);
    assert!(!h.app.panel.out_of_slots("cho", "delay"));
    assert!(h.app.panel.out_of_slots("pcf", "freq"));
    h.app.panel.set_knob("mixer1.cho", 800);
    h.app.panel.arrow("cho.type_up");
    // a phaser in two slots: the second one's STAGES down
    h.app.panel.put_slot(0, FX_PHA);
    h.app.panel.put_slot(1, FX_PHA);
    assert!(!h.app.panel.can_put(3, FX_PHA));
    h.app.panel.arrow("pha_b.stages_down");
    h.frame(vec![]);
    h.calls(2);
    let s = h.snap();
    assert_eq!(s.mixer.slots[..3], [FX_PHA, FX_PHA, FX_CHO]);
    assert!(s.mixer.mod_send[0][0][0] > 0);
    assert_eq!(s.mixer.mods[0][0][1], 2);
    assert_eq!(s.mixer.mods[2][1][1], 4);
    assert_eq!(h.app.panel.display("cho.type"), Some(2));
}

/// (this fork) The reverb: a slot's menu puts it in, the channel's knob in that slot sends
/// into it, its TYPE arrows, MODE switch and knobs reach the engine; a second one has its own.
#[test]
fn the_reverb_reaches_the_engine() {
    use orb_engine::frame::{FX_RVRB, RVRB, RVRB_SEND};
    use orb_ui::link::{MixerTarget::Global, mixer_target};
    for (id, g) in [
        ("rvrb.on", RVRB),
        ("rvrb.type", RVRB + 1),
        ("rvrb.decay", RVRB + 4),
        ("rvrb_b.mode", RVRB + 7),
        ("rvrb_b.size", RVRB + 8),
        ("mixer1.rvrb", RVRB_SEND),
        ("mixer3.rvrb_b", RVRB_SEND + 5),
        ("mixer4.rvrb_b", RVRB_SEND + 7),
    ] {
        assert_eq!(mixer_target(id), Some(Global(g)), "{id}");
    }
    let mut h = Harness::new();
    // a new song's fourth slot holds it (this fork, in place of the COMP): the phaser there
    assert!(!h.app.panel.out_of_slots("rvrb", "size"));
    h.app.panel.put_slot(3, orb_engine::frame::FX_PHA);
    assert!(h.app.panel.out_of_slots("rvrb", "size"));
    assert!(h.app.panel.can_put(1, FX_RVRB));
    h.app.panel.put_slot(1, FX_RVRB);
    assert!(!h.app.panel.out_of_slots("rvrb", "size"));
    h.app.panel.set_knob("mixer2.rvrb", 800);
    h.app.panel.arrow("rvrb.type_up");
    h.app.panel.arrow("rvrb.type_up");
    // a second one, its DECAY all the way down
    h.app.panel.put_slot(2, FX_RVRB);
    assert!(!h.app.panel.can_put(3, FX_RVRB));
    assert!(!h.app.panel.out_of_slots("rvrb_b", "decay"));
    h.app.panel.set_knob("rvrb_b.decay", -1000);
    h.frame(vec![]);
    h.calls(2);
    let s = h.snap();
    assert_eq!(s.mixer.slots[1..3], [FX_RVRB, FX_RVRB]);
    assert!(s.mixer.rvrb_send[1][0] > 0);
    assert_eq!(s.mixer.rvrb[0][1], 2);
    assert_eq!(s.mixer.rvrb[1][4], 0);
    assert_eq!(h.app.panel.display("rvrb.type"), Some(2));
}

/// (this fork) The delays' TAPE and the COMPs' OTT: their lamps reach the engine; with the
/// OTT on the COMP's knobs read BAL and MIX.
#[test]
fn the_tape_and_ott_lamps_reach_the_engine() {
    use orb_engine::frame::{FX_DELAY, OTT, TAPE};
    use orb_ui::link::{MixerTarget::Global, mixer_target};
    for (id, g) in [
        ("delay.tape", TAPE),
        ("delay_b.tape", TAPE + 1),
        ("comp.ott", OTT),
        ("comp_b.ott", OTT + 1),
    ] {
        assert_eq!(mixer_target(id), Some(Global(g)), "{id}");
    }
    let controls = orb_ui::layout::controls();
    let ctl = |id: &str| controls.iter().find(|c| c.id == id).unwrap().clone();
    let mut h = Harness::new();
    assert_eq!(
        h.app.panel.part_name(&ctl("comp.ratio_label"), false, 0.0),
        "complbl_ratio_off"
    );
    h.app.panel.press("delay.tape", 0.0);
    h.app.panel.press("comp.ott", 0.0);
    // a second delay; the second COMP's OTT (an older song's) still reaches the engine
    h.app.panel.put_slot(1, FX_DELAY);
    h.app.panel.press("comp_b.ott", 0.0);
    h.frame(vec![]);
    h.calls(2);
    let s = h.snap();
    assert_eq!(s.mixer.tape, [1, 0]);
    assert_eq!(s.mixer.ott, [1, 1]);
    assert!(h.app.panel.toggle_on("delay.tape") && !h.app.panel.toggle_on("delay_b.tape"));
    for (id, part) in [
        ("comp.ratio_label", "complbl_ratio_on"),
        ("comp.thres_label", "complbl_thres_on"),
        ("comp_b.thres_label", "complbl_thres_on"),
    ] {
        assert_eq!(h.app.panel.part_name(&ctl(id), false, 0.0), part, "{id}");
    }
    // the TAPE off again
    h.app.panel.press("delay.tape", 0.0);
    h.frame(vec![]);
    h.calls(2);
    assert_eq!(h.snap().mixer.tape, [0, 0]);
}

/// (this fork) Each mixer channel's own compressor: its C key opens the COMP face in place of
/// the MIX face, the back key closes it; the COMP and OTT lamps (one lit at a time), RATIO and
/// THRES reach the engine, and the C key is lit green while either is on. On the channel the
/// song's compressor is on (`comp_id`), the face sets that one.
#[test]
fn a_channels_c_key_opens_its_compressor() {
    use orb_engine::frame::CCOMP;
    let controls = orb_ui::layout::controls();
    let ctl = |id: &str| controls.iter().find(|c| c.id == id).unwrap().clone();
    let mut h = Harness::new();
    let p = &h.app.panel;
    assert!(p.hidden(&ctl("ccomp2.ratio")) && !p.hidden(&ctl("mixer2.pan")));
    assert_eq!(p.part_name(&ctl("mixer2.c"), false, 0.0), "mixc_off");
    h.click("mixer2.c");
    assert!(h.take_log().is_empty(), "the face is the panel's");
    let p = &h.app.panel;
    assert!(p.ccomp_open[1] && !p.ccomp_open[0]);
    assert!(!p.hidden(&ctl("ccomp2.ratio")) && p.hidden(&ctl("mixer2.pan")));
    // the header's LEDs and meter stay the channel's
    assert!(!p.hidden(&ctl("mixer2.solo")) && !p.hidden(&ctl("mixer2.meter")));
    h.click("ccomp2.on");
    assert_eq!(h.take_log(), vec![dev(Device::Mixer, 145, &[CCOMP + 4, 1])]);
    h.drag("ccomp2.ratio", 20.0);
    let v = orb_ui::behavior::knob_send(h.app.panel.knob("ccomp2.ratio")) as u8;
    assert_eq!(h.take_log(), vec![dev(Device::Mixer, 145, &[CCOMP + 5, v])]);
    // the C key green with the COMP on; the OTT in its place: the COMP lamp off, the C key
    // as green, the labels BAL and MIX
    let part = |h: &Harness, id: &str| h.app.panel.part_name(&ctl(id), false, 0.0);
    let lamps = |h: &Harness| [part(h, "ccomp2.on"), part(h, "ccomp2.ott")];
    assert_eq!(part(&h, "mixer2.c"), "mixc_on");
    assert_eq!(lamps(&h), ["ccompon_on", "ccompott_off"]);
    assert_eq!(part(&h, "ccomp2.ratio_label"), "ccomplbl_ratio_off");
    h.click("ccomp2.ott");
    assert_eq!(h.take_log(), vec![dev(Device::Mixer, 145, &[CCOMP + 7, 1])]);
    assert_eq!(lamps(&h), ["ccompon_off", "ccompott_on"]);
    h.calls(2);
    h.frame(vec![]);
    let s = h.snap();
    assert_eq!(s.mixer.ccomp[1], [1, v, 64, 1]);
    assert!(s.mixer.ccomp[0][0] == 0);
    assert_eq!(part(&h, "mixer2.c"), "mixc_on");
    assert_eq!(part(&h, "ccomp2.ratio_label"), "ccomplbl_ratio_on");
    assert_eq!(part(&h, "ccomp2.thres_label"), "ccomplbl_thres_on");
    // the COMP lamp: back to the COMP; the lit one: both off, the C key dark
    h.click("ccomp2.on");
    assert_eq!(h.take_log(), vec![dev(Device::Mixer, 145, &[CCOMP + 7, 0])]);
    assert_eq!(lamps(&h), ["ccompon_on", "ccompott_off"]);
    assert_eq!(part(&h, "ccomp2.ratio_label"), "ccomplbl_ratio_off");
    h.click("ccomp2.on");
    assert_eq!(h.take_log(), vec![dev(Device::Mixer, 145, &[CCOMP + 4, 0])]);
    assert_eq!(lamps(&h), ["ccompon_off", "ccompott_off"]);
    assert_eq!(part(&h, "mixer2.c"), "mixc_off");
    // the OTT from off: its flag, then on; off again: off, then its flag
    h.click("ccomp2.ott");
    assert_eq!(
        h.take_log(),
        vec![
            dev(Device::Mixer, 145, &[CCOMP + 7, 1]),
            dev(Device::Mixer, 145, &[CCOMP + 4, 1])
        ]
    );
    assert_eq!(lamps(&h), ["ccompon_off", "ccompott_on"]);
    h.click("ccomp2.ott");
    assert_eq!(
        h.take_log(),
        vec![
            dev(Device::Mixer, 145, &[CCOMP + 4, 0]),
            dev(Device::Mixer, 145, &[CCOMP + 7, 0])
        ]
    );
    assert_eq!(part(&h, "mixer2.c"), "mixc_off");
    h.click("ccomp2.back");
    assert!(!h.app.panel.ccomp_open[1]);
    // the song's compressor on channel 3: its face sets the song's
    h.app.link.as_mut().unwrap().send_value("mixer.comp_id", 4);
    h.calls(2);
    h.frame(vec![]);
    h.take_log();
    h.click("mixer3.c");
    h.click("ccomp3.thres");
    h.take_log();
    h.drag("ccomp3.thres", 20.0);
    let v = orb_ui::behavior::knob_send(h.app.panel.knob("ccomp3.thres")) as u8;
    assert_eq!(h.take_log(), vec![dev(Device::Compressor, 102, &[2, v])]);
    h.click("ccomp3.ott");
    assert_eq!(
        h.take_log(),
        vec![dev(Device::Mixer, 145, &[orb_engine::frame::OTT, 1])]
    );
}

/// (this fork) A Shift click on a mixer channel's SOLO turns every SOLO off, and on a MUTE every
/// MUTE: every channel plays again. A plain click turns only its own on or off.
#[test]
fn a_shift_click_on_solo_or_mute_turns_all_of_them_off() {
    let mut h = Harness::new();
    for kind in ["solo", "activity"] {
        let lit = |h: &Harness| {
            let p = &h.app.panel;
            if kind == "solo" { p.solo } else { p.mute }
        };
        for n in [1, 2, 4] {
            h.click(&format!("mixer{n}.{kind}"));
        }
        h.click(&format!("mixer4.{kind}"));
        assert_eq!(lit(&h), [true, true, false, false], "{kind}: plain clicks");
        h.move_to(Harness::center(&format!("mixer2.{kind}")));
        h.down(Modifiers::SHIFT);
        h.up();
        assert_eq!(lit(&h), [false; 4], "{kind}: a Shift click turns all off");
        assert!(
            (0..4).all(|c| h.app.panel.channel_active(c)),
            "every channel plays"
        );
    }
}

/// (this fork) Each sound of the 808 and the 909 has a MUTE lamp (green while the sound plays)
/// and a SOLO lamp (amber), on both faces: a muted sound is silent; while a sound of the drum
/// machine is soloed only the soloed ones are heard, muted or not; a Shift click turns every
/// SOLO or MUTE of that drum machine off. The other drum machine is untouched.
#[test]
fn a_drum_sounds_solo_and_mute_lamps() {
    let controls = orb_ui::layout::controls();
    let ctl = |id: &str| controls.iter().find(|c| c.id == id).unwrap().clone();
    let mut h = Harness::new();
    let part = |h: &Harness, id: &str| h.app.panel.part_name(&ctl(id), false, 0.0);
    let silent = |h: &Harness, k: usize| h.app.panel.voice_mix(k).silent;
    assert_eq!(part(&h, "tr808.mute1"), "drum808mute_on");
    assert_eq!(part(&h, "tr909.solo2"), "drum909solo_off");
    assert!(h.app.panel.voice_mix(0).neutral() && h.app.panel.voice_mix(1).neutral());
    for k in 0..2 {
        let dev = ["tr808", "tr909"][k];
        // MUTE: that sound silent
        h.click(&format!("{dev}.mute1"));
        h.click(&format!("{dev}.mute3"));
        let fam = format!("drum{}", &dev[2..]);
        assert_eq!(part(&h, &format!("{dev}.mute1")), format!("{fam}mute_off"));
        assert_eq!(part(&h, &format!("{dev}.mute2")), format!("{fam}mute_on"));
        let s = silent(&h, k);
        assert!(s[1] && s[3] && !s[2] && !s[11], "{dev}: {s:?}");
        // SOLO: only the soloed heard, the muted soloed one too
        h.click(&format!("{dev}.solo2"));
        h.click(&format!("{dev}.solo3"));
        assert_eq!(part(&h, &format!("{dev}.solo2")), format!("{fam}solo_on"));
        // the green lamps of the sounds not heard off, the muted soloed one's lit
        assert_eq!(part(&h, &format!("{dev}.mute4")), format!("{fam}mute_off"));
        assert_eq!(part(&h, &format!("{dev}.mute3")), format!("{fam}mute_on"));
        let s = silent(&h, k);
        assert!(!s[2] && !s[3] && s[1] && s[4] && s[11], "{dev}: {s:?}");
        assert!(
            silent(&h, 1 - k).iter().all(|&x| !x),
            "the other drum machine as it was"
        );
        // a Shift click on a SOLO: every SOLO off, the MUTEs as they were
        h.move_to(Harness::center(&format!("{dev}.solo5")));
        h.down(Modifiers::SHIFT);
        h.up();
        assert_eq!(h.app.panel.drum_solo[k], [false; 12]);
        let s = silent(&h, k);
        assert!(s[1] && s[3] && !s[2] && !s[5], "{dev}: {s:?}");
        // on a MUTE: every MUTE off, the mix as the original's
        h.move_to(Harness::center(&format!("{dev}.mute7")));
        h.down(Modifiers::SHIFT);
        h.up();
        assert!(h.app.panel.voice_mix(k).neutral(), "{dev}");
    }
    // the lamps show on the FLIP face too
    h.click("tr808.flip");
    assert!(h.app.panel.flipped(0) && !h.app.panel.hidden(&ctl("tr808.solo4")));
    h.click("tr808.solo4");
    assert!(h.app.panel.drum_solo[0][4]);
}

/// (this fork) A click on a drum sound's name chooses it and plays it; a Shift click only
/// chooses it, so it does not get in the way of the song that plays.
#[test]
fn a_shift_click_on_a_drum_sounds_name_chooses_it_without_playing_it() {
    let mut h = Harness::new();
    // the 808's name pills: 12 columns of 29.5 px from x 96, y 355..365
    let name = |i: usize| Pos2::new(94.0 + 29.5 * i as f32 + 5.0, 360.0);
    h.move_to(name(2));
    h.down(Modifiers::SHIFT);
    h.up();
    h.calls(1);
    assert_eq!(h.app.panel.inst808, 2);
    assert_eq!(h.audio.preview_position(), None);
    h.move_to(name(7));
    h.down(Modifiers::NONE);
    h.up();
    h.calls(1);
    assert_eq!(h.app.panel.inst808, 7);
    assert!(h.audio.preview_position().is_some());
}

/// (this fork) A click on a 303 key out of pitch mode writes its note and plays it, while the
/// song plays too; a Shift click only writes it, as a Shift click on a drum sound's name.
#[test]
fn a_303_key_plays_its_note_and_a_shift_click_does_not() {
    let mut h = Harness::new();
    h.click("transport.play");
    h.calls(2);
    h.move_to(Harness::center("tb303_1.key7"));
    h.down(Modifiers::SHIFT);
    h.up();
    h.calls(1);
    assert_eq!(h.app.panel.synth[0].patterns[0][0].note, 7);
    assert_eq!(h.audio.preview_position(), None);
    h.click("tb303_1.key4");
    h.calls(1);
    assert_eq!(h.app.panel.synth[0].patterns[0][0].note, 4);
    assert_eq!(h.app.panel.synth[0].edit, 0);
    assert!(h.audio.preview_position().is_some());
    h.click("transport.stop");
    h.calls(2);
}

/// (this fork) The 303s' channels' sidechain on their COMP faces: the SC knob and the lamp
/// that picks the BD, the 808's (red, off) or the 909's (orange, on), with its label; they
/// reach the engine. The drum machines' channels have the knob and the other one's label, by
/// the knob, without a lamp.
#[test]
fn a_303_channels_sidechain_knob_and_lamp() {
    use orb_engine::frame::SC;
    let controls = orb_ui::layout::controls();
    let has = |id: &str| controls.iter().any(|c| c.id == id);
    let ctl = |id: &str| controls.iter().find(|c| c.id == id).unwrap().clone();
    assert!(has("ccomp1.sc") && has("ccomp2.sc_src") && has("ccomp2.sc_label"));
    assert!(has("ccomp3.sc") && has("ccomp4.sc_label"));
    assert!(!has("ccomp3.sc_src") && !has("ccomp4.sc_src"));
    // their label higher than the 303s', by the knob
    for c in [3, 4] {
        let (knob, label) = (
            ctl(&format!("ccomp{c}.sc")),
            ctl(&format!("ccomp{c}.sc_label")),
        );
        let mid = |c: &orb_ui::layout::Ctl| c.y + c.h / 2.0;
        assert!((mid(&label) - mid(&knob)).abs() < 3.0);
    }
    let mut h = Harness::new();
    let part = |h: &Harness, id: &str| h.app.panel.part_name(&ctl(id), false, 0.0);
    assert!(h.app.panel.hidden(&ctl("ccomp1.sc")));
    h.click("mixer1.c");
    assert!(!h.app.panel.hidden(&ctl("ccomp1.sc")));
    assert_eq!(part(&h, "ccomp1.sc_src"), "ccompsrc_off");
    assert_eq!(part(&h, "ccomp1.sc_label"), "ccompsclbl_off");
    h.take_log();
    h.click("ccomp1.sc_src");
    assert_eq!(h.take_log(), vec![dev(Device::Mixer, 145, &[SC + 1, 1])]);
    assert_eq!(part(&h, "ccomp1.sc_src"), "ccompsrc_on");
    assert_eq!(part(&h, "ccomp1.sc_label"), "ccompsclbl_on");
    // the C key: lit for the sidechain alone too
    let c_off = part(&h, "mixer1.c");
    assert!(c_off.ends_with("off"), "{c_off}");
    h.drag("ccomp1.sc", 20.0);
    let v = orb_ui::behavior::knob_send(h.app.panel.knob("ccomp1.sc")) as u8;
    assert!(v > 0);
    assert!(h.app.panel.ccomp_mode(0).is_none());
    assert_eq!(part(&h, "mixer1.c"), c_off.replace("off", "on"));
    assert_eq!(h.take_log(), vec![dev(Device::Mixer, 145, &[SC, v])]);
    h.calls(2);
    h.frame(vec![]);
    assert_eq!(h.snap().mixer.sc, [[v, 1], [0, 0], [0, 0], [0, 0]]);
    // the lamp again: back to the 808
    h.click("ccomp1.sc_src");
    assert_eq!(h.take_log(), vec![dev(Device::Mixer, 145, &[SC + 1, 0])]);
    assert_eq!(part(&h, "ccomp1.sc_src"), "ccompsrc_off");
    // the 808's: the 909's BD (its label 909), the 909's: the 808's
    for (c, lit) in [(3, "on"), (4, "off")] {
        h.click(&format!("mixer{c}.c"));
        let label = format!("ccomp{c}.sc_label");
        assert!(!h.app.panel.hidden(&ctl(&label)));
        assert_eq!(part(&h, &label), format!("ccompsclbl_{lit}"));
        h.take_log();
        let knob = format!("ccomp{c}.sc");
        h.drag(&knob, 20.0);
        let v = orb_ui::behavior::knob_send(h.app.panel.knob(&knob)) as u8;
        let ctrl = SC + 2 * (c as u8 - 1);
        assert_eq!(h.take_log(), vec![dev(Device::Mixer, 145, &[ctrl, v])]);
        assert_eq!(part(&h, &format!("mixer{c}.c")), c_off.replace("off", "on"));
    }
}

/// (this fork) A shipped song with the 303s' sidechain up dips the 303s on the BDs: it sounds
/// otherwise than without it, with the 808's BD or the 909's, and with the BDs muted too (a
/// muted BD still dips them). At SC 0 the lamp changes nothing.
#[test]
fn a_303_channels_sidechain_dips_on_the_bd_even_muted() {
    // both drum machines play their BDs from the start
    let render = |sc: bool, src: bool, mute: bool| {
        let mut h = Harness::with_song("tests/songs/shipped/Trakka Rekka.rbs");
        if mute {
            h.click("tr808.mute1");
            h.click("tr909.mute1");
        }
        for c in 1..=2 {
            h.click(&format!("mixer{c}.c"));
            if sc {
                h.drag(&format!("ccomp{c}.sc"), 200.0);
            }
            if src {
                h.click(&format!("ccomp{c}.sc_src"));
            }
        }
        h.click("transport.play");
        let mut out = vec![];
        for _ in 0..400 {
            out.extend(h.calls(1));
        }
        out
    };
    let dry = render(false, false, false);
    assert!(
        dry == render(false, true, false),
        "SC at 0: the lamp changes nothing"
    );
    let on808 = render(true, false, false);
    let on909 = render(true, true, false);
    assert!(dry != on808 && dry != on909 && on808 != on909);
    assert!(render(false, false, true) != render(true, false, true));
}

// ---- Edit > Undo and Redo (this fork, undo.rs) ---------------------------------------------

/// (this fork) Undo brings back the controls and the patterns step by step, a knob's drag one
/// step, a drum step in its pattern while another is selected; Redo takes them again, and a
/// new edit forgets what Redo had.
#[test]
fn undo_and_redo_bring_back_the_controls_and_the_patterns() {
    let mut h = Harness::new();
    let cutoff = h.app.panel.knob("tb303_1.cutoff");
    let note = h.engine_patterns(0)[2];
    h.drag("tb303_1.cutoff", 40.0);
    let dragged = h.app.panel.knob("tb303_1.cutoff");
    assert_ne!(dragged, cutoff);
    assert_eq!(h.app.undo.len(), 1, "a drag is one step");
    h.click("tb303_1.key7");
    // the 808's BD on step 1 of pattern 1, then pattern 2 selected (no step)
    let o = layout::TR808_ORIGIN;
    h.click_at(Pos2::new(o.0 + 16.0 + 8.0, o.1 + 91.0 + 8.0));
    h.click("pattern3.pattern2");
    h.calls(2);
    assert_eq!(h.app.undo.len(), 3);
    assert_eq!(h.engine_patterns(2)[3], 1);
    assert_eq!(h.engine_patterns(0)[2], 7);
    h.take_log();
    h.app.undo();
    h.calls(2);
    // the BD's step of pattern 1 (`{p, step, sound, v}`), pattern 2 still selected
    assert_eq!(h.take_log(), [dev(Device::Tr808, 62, &[0, 0, 1, 0])]);
    assert_eq!(h.engine_patterns(2)[3], 0);
    assert_eq!(h.app.panel.rows[2].pattern, 1);
    h.app.undo();
    h.calls(2);
    assert_eq!(h.engine_patterns(0)[2], note);
    assert_eq!(h.app.panel.synth[0].patterns[0][0].note, note);
    h.app.undo();
    h.calls(2);
    assert_eq!(h.app.panel.knob("tb303_1.cutoff"), cutoff);
    let sent = orb_ui::behavior::knob_send(cutoff) as u8;
    assert_eq!(
        h.take_log().last(),
        Some(&dev(Device::Tb303_1, 40, &[3, sent]))
    );
    assert!(!h.app.undo.can_undo());
    h.app.undo();
    for _ in 0..3 {
        h.app.redo();
    }
    h.calls(2);
    assert_eq!(h.app.panel.knob("tb303_1.cutoff"), dragged);
    assert_eq!(h.engine_patterns(0)[2], 7);
    assert_eq!(h.engine_patterns(2)[3], 1);
    assert!(!h.app.undo.can_redo());
    h.app.undo();
    assert!(h.app.undo.can_redo());
    h.click("mixer2.solo");
    assert!(!h.app.undo.can_redo(), "a new edit forgets the redo steps");
}

/// (this fork) Cmd+Z undoes, Shift+Cmd+Z redoes (Ctrl elsewhere), while the song plays too:
/// it goes on.
#[test]
fn cmd_z_undoes_and_shift_cmd_z_redoes() {
    let mut h = Harness::new();
    h.click("transport.play");
    h.calls(2);
    h.click("mixer2.solo");
    assert!(h.app.panel.solo[1]);
    let key = |h: &mut Harness, mods: Modifiers| {
        for pressed in [true, false] {
            let ev = Event::Key {
                key: egui::Key::Z,
                physical_key: Some(egui::Key::Z),
                pressed,
                repeat: false,
                modifiers: mods,
            };
            h.frame_mods(vec![ev], mods);
        }
    };
    key(&mut h, Modifiers::COMMAND);
    assert!(!h.app.panel.solo[1]);
    assert!(h.app.panel.channel_active(0));
    key(&mut h, Modifiers::COMMAND | Modifiers::SHIFT);
    assert!(h.app.panel.solo[1]);
    assert!(!h.app.panel.channel_active(0));
    h.calls(2);
    assert!(h.snap().playing);
    // the undo itself is no step, and Z alone is not Undo
    assert_eq!(h.app.undo.len(), 1);
    h.click("transport.stop");
    h.calls(2);
}

/// (this fork) The history keeps the last 100 steps; opening a song forgets it.
#[test]
fn the_history_keeps_100_steps_and_a_song_opened_forgets_it() {
    let mut h = Harness::new();
    for _ in 0..orb_ui::undo::LIMIT + 3 {
        h.click("mixer2.solo");
    }
    assert_eq!(h.app.undo.len(), orb_ui::undo::LIMIT);
    h.app.open_now(&root().join("tests/songs/shipped/Calm.rbs"));
    h.calls(2);
    assert!(!h.app.undo.can_undo() && !h.app.undo.can_redo());
}

/// (this fork) In pitch mode Shift changes nothing: the key is heard while the song is
/// stopped, Shift held or not.
#[test]
fn a_shift_click_on_a_key_in_pitch_mode_is_heard() {
    let mut h = Harness::new();
    h.click_at(Harness::center("tb303_1.pitch_button"));
    h.move_to(Harness::center("tb303_1.key7"));
    h.down(Modifiers::SHIFT);
    h.up();
    h.calls(1);
    assert_eq!(h.app.panel.synth[0].patterns[0][0].note, 7);
    assert!(h.audio.preview_position().is_some());
}

/// (this fork) Undo and Redo bring back the tempo and the loop, in the panel and in the
/// engine; play, the position and record are no steps.
#[test]
fn undo_brings_back_the_tempo_and_the_loop() {
    let mut h = Harness::new();
    h.click_mode(1);
    h.calls(2);
    let first = h.snap();
    let steps = h.app.undo.len();
    h.click("transport.tempo_up");
    h.click("transport.loop");
    h.click("transport.loop_start_up");
    h.calls(2);
    let last = h.snap();
    assert_eq!(h.app.undo.len(), steps + 3);
    assert_eq!(last.tempo, first.tempo + 1000);
    assert_ne!(last.loop_on, first.loop_on);
    assert_ne!(last.loop_start, first.loop_start);
    for _ in 0..3 {
        h.app.undo();
    }
    h.calls(3);
    let at = |s: &Snapshot| (s.tempo, s.loop_on, s.loop_start, s.loop_end);
    assert_eq!(at(&h.snap()), at(&first));
    assert_eq!(h.app.panel.transport.tempo, first.tempo as i32);
    for _ in 0..3 {
        h.app.redo();
    }
    h.calls(3);
    assert_eq!(at(&h.snap()), at(&last));
    h.click("transport.play");
    h.calls(2);
    h.click("transport.stop");
    h.calls(2);
    assert_eq!(h.app.undo.len(), steps + 3, "play and stop are no steps");
}

// ---- this fork: the arranger ------------------------------------------------------------

use orb_engine::seq::EMPTY;

impl Harness {
    fn new_song() -> Self {
        let mut h = Self::new();
        h.app.samples = Some(samples());
        h.app.new_now();
        h.calls(2);
        h
    }

    fn cell(&self, row: usize, bar: usize) -> Pos2 {
        let (x, y, w, hh) = self.app.cell_rect(row, bar).unwrap();
        Pos2::new(x + w / 2.0, y + hh / 2.0)
    }

    /// The place of the left or the right end of a cell.
    fn cell_end(&self, row: usize, bar: usize, right: bool) -> Pos2 {
        let (x, y, w, hh) = self.app.cell_rect(row, bar).unwrap();
        Pos2::new(x + if right { w - 1.5 } else { 1.5 }, y + hh / 2.0)
    }

    fn press_cell(&mut self, row: usize, bar: usize, mods: Modifiers) {
        let p = self.cell(row, bar);
        self.move_to(p);
        self.down(mods);
        self.up();
    }

    /// A click on a cell, and its picker open (a double click's time after it).
    fn pick_cell(&mut self, row: usize, bar: usize) {
        self.press_cell(row, bar, Modifiers::NONE);
        self.wait();
    }

    /// Past a double click's time.
    fn wait(&mut self) {
        for _ in 0..30 {
            self.frame(vec![]);
        }
    }

    /// Row `row`'s cell `bar` set to `p` with the picker, which stays open.
    fn put(&mut self, row: usize, bar: usize, p: u8) {
        self.wait();
        self.pick_cell(row, bar);
        let (x, y, w, hh) = self.app.picker_key_rect(p).unwrap();
        self.click_at(Pos2::new(x + w / 2.0, y + hh / 2.0));
    }

    /// The picker's delete key (once the picker of a cell just clicked is open).
    fn delete(&mut self) {
        self.wait();
        let (x, y, w, hh) = self.app.picker_delete_rect().unwrap();
        self.click_at(Pos2::new(x + w / 2.0, y + hh / 2.0));
    }

    fn cells(&self, row: usize, n: usize) -> Vec<u8> {
        self.app.cells(row)[..n].to_vec()
    }

    fn engine_cells(&mut self, row: usize, n: usize) -> Vec<u8> {
        let e = self.audio.current_mut().frame.seq.events(row + 1);
        orb_engine::seq::cells(e)[..n].to_vec()
    }
}

/// (this fork) The mode switch's three places; the first opening of the arranger empties a new
/// song's bars, and pattern mode keeps its own on switches.
#[test]
fn the_arranger_opens_empty_on_a_new_song() {
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    assert_eq!(h.app.panel.mode_position(), 2);
    assert!(h.snap().song_mode);
    for r in 0..4 {
        assert_eq!(h.cells(r, 999), [EMPTY; 999]);
        assert_eq!(h.engine_cells(r, 999), [EMPTY; 999]);
        assert!(!h.app.panel.toggle_on(&format!("pattern{}.on", r + 1)));
    }
    assert!(!h.app.undo.can_undo(), "opening is no step");
    h.click_mode(1);
    h.calls(2);
    assert_eq!(h.app.panel.mode_position(), 1);
    h.click_mode(0);
    h.calls(2);
    assert_eq!(h.app.panel.mode_position(), 0);
    for r in 0..4 {
        assert!(h.app.panel.toggle_on(&format!("pattern{}.on", r + 1)));
    }
    // the app's start's song (no File > New), and a new song saved and opened again (the web
    // app's autosave): empty too
    let mut h = Harness::new();
    h.click_mode(2);
    h.calls(2);
    for r in 0..4 {
        assert_eq!(h.cells(r, 999), [EMPTY; 999], "the start's");
    }
    let dir = std::env::temp_dir().join(format!("orb-arr-empty-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("never arranged.rbsx");
    let mut h = Harness::new_song();
    h.app.save_to(&path);
    assert!(!h.app.doc.modified, "saved");
    let mut h2 = Harness::with_song(path.to_str().unwrap());
    h2.click_mode(2);
    h2.calls(2);
    for r in 0..4 {
        assert_eq!(h2.cells(r, 999), [EMPTY; 999], "a saved one's");
        assert_eq!(h2.engine_cells(r, 999), [EMPTY; 999]);
    }
    std::fs::remove_dir_all(&dir).ok();
    // a song with bars of its own keeps them
    let mut h = Harness::with_song("tests/songs/shipped/Calm.rbs");
    let was: Vec<_> = (0..4).map(|r| h.cells(r, 999)).collect();
    h.click_mode(2);
    h.calls(2);
    for (r, was) in was.iter().enumerate() {
        assert_eq!(&h.cells(r, 999), was);
        assert_eq!(&h.engine_cells(r, 999), was);
    }
}

/// (this fork) The picker sets a cell, a drag repeats it, the picker's delete key empties it; Undo
/// and Redo take each back.
#[test]
fn the_arranger_sets_repeats_and_empties_cells() {
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.put(2, 1, 10);
    h.calls(2);
    assert_eq!(h.cells(2, 3), [EMPTY, 10, EMPTY]);
    assert_eq!(h.engine_cells(2, 3), [EMPTY, 10, EMPTY]);
    assert!(h.app.picker_rect().is_some(), "the picker stays open");
    let (x, y, w, hh) = h.app.picker_rect().unwrap();
    let on = egui::Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, hh));
    assert!(!on.contains(h.cell(3, 1)));
    // a drag repeats, one step
    h.wait();
    let (a, b) = (h.cell_end(2, 1, true), h.cell(2, 5));
    h.move_to(a);
    h.down(Modifiers::NONE);
    h.move_to(h.cell(2, 3));
    h.move_to(b);
    h.up();
    h.calls(2);
    let full = [EMPTY, 10, 10, 10, 10, 10, EMPTY];
    assert_eq!(h.cells(2, 7), full);
    assert_eq!(h.app.undo.len(), 2);
    assert!(h.app.picker_rect().is_some(), "open after a drag");
    h.wait();
    h.pick_cell(2, 3);
    h.delete();
    h.calls(2);
    assert_eq!(h.engine_cells(2, 5), [EMPTY, 10, 10, EMPTY, 10]);
    // and on the next
    h.wait();
    h.pick_cell(2, 4);
    assert!(h.app.arranger_view().pick.is_some());
    h.delete();
    h.calls(2);
    h.wait();
    assert_eq!(h.app.arranger_view().pick, Some((2, 4)));
    assert_eq!(h.engine_cells(2, 6), [EMPTY, 10, 10, EMPTY, EMPTY, 10]);
    // Undo and Redo
    h.app.undo();
    h.app.undo();
    h.calls(2);
    assert_eq!(h.engine_cells(2, 7), full);
    assert_eq!(h.cells(2, 7), full);
    h.app.undo();
    h.app.undo();
    h.calls(2);
    assert_eq!(h.engine_cells(2, 7), [EMPTY; 7]);
    h.app.redo();
    h.app.redo();
    h.calls(2);
    assert_eq!(h.engine_cells(2, 7), full);
    // Escape closes the picker
    h.wait();
    h.press_cell(0, 0, Modifiers::NONE);
    assert!(h.app.picker_rect().is_some());
    h.key(egui::Key::Escape);
    assert!(h.app.picker_rect().is_none());
    // the song kept in a file has the same bars
    let bytes = h.app.song_bytes().unwrap();
    let dir = std::env::temp_dir().join(format!("orb-arranger-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.rbs");
    std::fs::write(&file, bytes).unwrap();
    let song = orb_ui::session::load_song(&file).unwrap();
    let mut h = Harness::new();
    let link = h.app.link.as_mut().unwrap();
    link.load(&song, Some(samples()), &mut h.app.panel).unwrap();
    h.calls(2);
    assert_eq!(h.cells(2, 7), full);
    assert_eq!(h.cells(0, 999), [EMPTY; 999]);
    // and ends where it did
    let end = h.audio.current_mut().frame.seq.end;
    assert!(end < orb_engine::seq::NO_END);
    assert_eq!(end, orb_engine::seq::arrangement_end(&[h.cells(2, 999)]));
    std::fs::remove_dir_all(dir).unwrap();
}

/// (this fork) A click on a cell opens its picker a little after it, so a double click zooms
/// without the picker showing in between; with a picker open, at once.
#[test]
fn a_cells_picker_waits_for_a_double_click() {
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.press_cell(1, 2, Modifiers::NONE);
    h.frame(vec![]);
    assert_eq!(h.app.arranger_view().pick, None, "not yet");
    h.press_cell(1, 2, Modifiers::NONE);
    h.wait();
    assert_eq!(h.app.arranger_view().zoom, Some(1));
    assert_eq!(
        h.app.arranger_view().pick,
        None,
        "a double click opens none"
    );
    h.key(egui::Key::Escape);
    h.wait();
    h.press_cell(1, 2, Modifiers::NONE);
    h.wait();
    assert_eq!(h.app.arranger_view().pick, Some((1, 2)));
    // with a picker open, another cell's opens at once
    h.press_cell(2, 4, Modifiers::NONE);
    h.frame(vec![]);
    assert_eq!(h.app.arranger_view().pick, Some((2, 4)));
    h.wait();
    // a press under the top bar in the meantime: none
    h.click("pattern4.shuffle");
    h.wait();
    h.press_cell(0, 3, Modifiers::NONE);
    h.click("pattern4.shuffle");
    h.wait();
    assert_eq!(h.app.arranger_view().pick, None);
}

/// (this fork) A double click on a cell zooms three bars, with the row's parameters; a click on
/// the row's icon, a Shift click on the steps or Escape shows the patterns again, the cells
/// unchanged.
#[test]
fn a_double_click_in_the_arranger_zooms() {
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.put(1, 2, 5);
    let cells = h.cells(1, 20);
    let mid = |r: (f32, f32, f32, f32)| Pos2::new(r.0 + r.2 / 2.0, r.1 + r.3 / 2.0);
    let chosen = |h: &Harness| h.app.lane_param().map(|p| p.label);
    let labels = |h: &Harness| -> Vec<String> {
        (h.app.lane_params().into_iter().map(|p| p.label)).collect()
    };
    h.wait();
    h.press_cell(1, 2, Modifiers::NONE);
    h.press_cell(1, 2, Modifiers::NONE);
    h.calls(2);
    assert_eq!(
        h.app.arranger_view().zoom,
        Some(1),
        "bar 2 is the middle one"
    );
    assert_eq!(h.app.arranger_view().lane, 1);
    assert_eq!(h.app.panel.focus, 1);
    assert!(h.app.picker_rect().is_none(), "the picker is closed");
    assert_eq!(h.cells(1, 20), cells, "a double click empties nothing");
    assert_eq!(chosen(&h), None);
    // the list: a line is chosen, also after a scroll
    h.click_at(mid(h.app.param_rect(1)));
    assert_eq!(chosen(&h).as_deref(), Some("CUTOFF"));
    let p = mid(h.app.param_rect(4));
    h.move_to(p);
    h.frame(vec![Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, -3000.0),
        modifiers: Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    }]);
    h.wait();
    assert_eq!(h.app.arranger_view().top, 0, "the rows do not scroll");
    h.click_at(mid(h.app.param_rect(7)));
    assert_eq!(chosen(&h).as_ref(), labels(&h).last());
    // the list's scrollbar
    let at = Pos2::new(328.0, 43.0);
    h.move_to(at);
    h.down(Modifiers::NONE);
    h.move_to(Pos2::new(328.0, 3.0));
    h.up();
    h.click_at(mid(h.app.param_rect(0)));
    assert_eq!(chosen(&h).as_deref(), Some("TUNE"));
    // the icons choose the row, each with its own parameter
    h.click_at(mid(h.app.head_rect(2).unwrap()));
    assert_eq!((h.app.arranger_view().lane, h.app.panel.focus), (2, 2));
    assert!(h.app.arranger_view().pick.is_none());
    assert_eq!(chosen(&h), None);
    h.click_at(mid(h.app.head_rect(1).unwrap()));
    assert_eq!(chosen(&h).as_deref(), Some("TUNE"));
    h.calls(2);
    assert_eq!(h.cells(1, 20), cells);
    // a machine chosen elsewhere
    h.app.panel.focus = 3;
    h.frame(vec![]);
    assert_eq!(h.app.arranger_view().lane, 3);
    // a plain click on the steps does nothing, a Shift click goes back
    h.wait();
    let step = mid(h.app.step_rect(1, 5));
    h.click_at(step);
    assert_eq!(h.app.arranger_view().zoom, Some(1));
    assert_eq!(h.cells(1, 20), cells);
    h.move_to(step);
    h.down(Modifiers::SHIFT);
    h.up();
    assert_eq!(h.app.arranger_view().zoom, None);
    // the row's icon: in, out and in again, at the position's bar
    let head = mid(h.app.head_rect(2).unwrap());
    h.click_at(head);
    let view = h.app.arranger_view();
    assert_eq!((view.zoom, view.lane, h.app.panel.focus), (Some(1), 2, 2));
    h.click_at(head);
    assert_eq!(h.app.arranger_view().zoom, None);
    // the last bars, and Escape
    h.app.zoom(0, 998);
    assert_eq!(h.app.arranger_view().zoom, Some(996));
    h.key(egui::Key::Escape);
    assert_eq!(h.app.arranger_view().zoom, None);
    let left = h.app.arranger_view().left;
    assert!((left..left + SHOWN_BARS).contains(&997), "{left}");
    // an effect's lane: the row is its, the machine chosen stays; the first bar is the first
    h.app.zoom(0, 0);
    assert_eq!(h.app.arranger_view().zoom, Some(0));
    h.wait();
    h.app.unzoom();
    let focus = h.app.panel.focus;
    h.app.zoom(5, 0);
    h.frame(vec![]);
    assert_eq!((h.app.arranger_view().lane, h.app.panel.focus), (5, focus));
    assert_eq!(labels(&h), ["AMOUNT", "SHAPE", "KIND", "ON"]);
    h.app.unzoom();
    // a double click on its lane, one click does nothing
    let p = h.cell(1, 4);
    h.move_to(p);
    h.frame(vec![Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, -300.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    }]);
    h.wait();
    for zoom in [None, Some(8)] {
        h.press_cell(8, 9, Modifiers::NONE);
        assert_eq!(h.app.arranger_view().zoom, zoom);
    }
    assert_eq!(h.app.arranger_view().lane, 8);
    let head = mid(h.app.head_rect(8).unwrap());
    h.click_at(head);
    assert_eq!(h.app.arranger_view().zoom, None);
    // a mode is another view
    h.click_mode(0);
    h.click_mode(2);
    assert_eq!(h.app.arranger_view().zoom, None);
    assert_eq!(h.cells(1, 20), cells);
}

/// (this fork) Every parameter the zoomed arranger lists is moved by a song's event.
#[test]
fn a_song_moves_every_parameter_the_arranger_lists() {
    use orb_engine::frame::{FX_CHO, FX_DELAY, FX_DIST, FX_FLA, FX_PCF, FX_PHA, FX_RVRB};
    use orb_engine::frame::{SHUFFLE, TEMPO};
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.put(0, 0, 0);
    h.put(0, 9, 0);
    let slots = [
        [FX_DELAY, FX_DIST, FX_PCF, FX_RVRB],
        [FX_DELAY, FX_DELAY, FX_DIST, FX_DIST],
        [FX_PCF, FX_PCF, FX_RVRB, FX_RVRB],
        [FX_CHO, FX_CHO, FX_FLA, FX_FLA],
        [FX_PHA, FX_PHA, FX_DELAY, FX_DIST],
    ];
    let mut all: Vec<orb_ui::automation::Param> = Vec::new();
    for s in &slots {
        for p in (0..9).flat_map(|row| orb_ui::automation::params(row, s, 0)) {
            if !all.contains(&p) {
                all.push(p);
            }
        }
    }
    let live = |h: &mut Harness, p: &orb_ui::automation::Param| -> u8 {
        let s = h.snap();
        if p.device != Device::Mixer {
            return engine_value(&s, p.device, p.ctrl);
        }
        match p.ctrl {
            TEMPO => return orb_engine::frame::tempo_value(s.tempo),
            SHUFFLE => return s.shuffle,
            _ => {}
        }
        if let Some(v) = orb_engine::frame::is_fork_mixer(p.ctrl)
            .then(|| s.mixer.fork(p.ctrl))
            .flatten()
        {
            return v;
        }
        let ch = &s.mixer.channels[(p.ctrl - 5) as usize / 6];
        match (p.ctrl - 5) % 6 {
            1 => ch.level,
            2 => ch.pan,
            3 => ch.send,
            4 => ch.dist,
            k => panic!("{}: {k}", p.id),
        }
    };
    let mut want = Vec::new();
    for p in &all {
        let was = live(&mut h, p);
        assert!(was <= p.max, "{}: {was} of {}", p.id, p.max);
        let to = if was == p.max { p.max / 2 } else { p.max };
        want.push((p, was, to));
        let seq = &mut h.audio.current_mut().frame.seq;
        assert!(seq.track_mut(p.device as usize).insert(48, p.ctrl, to));
    }
    assert!(want.len() > 260, "{}", want.len());
    h.click("transport.play");
    h.calls(20);
    let at = h.app.panel.transport.position;
    assert!(at > 48, "{at}");
    for (p, was, to) in want {
        assert_ne!(was, to, "{}", p.id);
        assert_eq!(live(&mut h, p), to, "{} {:?}", p.id, (p.device, p.ctrl));
    }
}

/// (this fork) The zoomed arranger's line is what the song moves the chosen parameter to, a
/// recording's changes too.
#[test]
fn the_zoomed_arranger_shows_what_the_song_moves() {
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.put(0, 0, 0);
    h.put(0, 9, 0);
    h.app.zoom(0, 0);
    h.app.choose_param(1);
    assert!(h.app.lane_curve().is_empty());
    h.click("transport.record");
    h.click("transport.play");
    h.calls(20);
    h.drag("tb303_1.cutoff", 20.0);
    let v = h.app.panel.value("tb303_1.cutoff").unwrap();
    h.calls(10);
    h.click("transport.record");
    h.calls(2);
    let curve = h.app.lane_curve();
    assert!(curve.iter().any(|&(t, x)| t > 0 && x == v), "{curve:?}");
    h.app.choose_param(2);
    assert!(h.app.lane_curve().is_empty());
}

/// (this fork) A press held still on the automation's line takes hold of the line: a drag up or
/// down bends it, and nothing is drawn or moved. Held still beside the line, from the hold on a
/// drag draws the rectangle that marks points.
#[test]
fn a_held_press_bends_the_line_or_marks_points() {
    use orb_ui::automation::{Shape, value_at};
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.put(0, 0, 0);
    h.put(0, 9, 0);
    h.click("transport.stop");
    h.calls(2);
    h.app.zoom(0, 0);
    h.frame(vec![]);
    h.app.choose_param(1);
    h.click_at(h.app.point_at(768, 100.0));
    h.wait();
    h.click_at(h.app.point_at(1536, 20.0));
    h.wait();
    let ticks = |h: &Harness| h.app.points().iter().map(|q| q.tick).collect::<Vec<_>>();
    assert_eq!(ticks(&h), [768, 1536]);
    // held on the line to the second point (not on its square, in the middle), then a drag up
    let v = value_at(&h.app.lane_curve(), 960);
    let on = h.app.point_at(960, f32::from(v));
    h.move_to(on);
    h.down(Modifiers::NONE);
    h.wait();
    h.move_to(on + Vec2::new(0.0, -10.0));
    h.up();
    assert_eq!(ticks(&h), [768, 1536], "nothing drawn, nothing moved");
    assert_eq!(h.app.points()[1].shape, Shape::Line(40));
    assert_eq!(h.app.points()[0].shape, Shape::Line(0));
    // held beside it, at the top: a drag marks the points it covers
    h.wait();
    h.move_to(h.app.point_at(700, 127.0));
    h.down(Modifiers::NONE);
    h.wait();
    h.move_to(h.app.point_at(1600, 0.0));
    h.up();
    assert_eq!(ticks(&h), [768, 1536]);
    assert_eq!(h.app.marked_points(), [0, 1]);
}

/// (this fork) A parameter with automation has a green lamp in the zoomed view's list; the
/// others none.
#[test]
fn an_automated_parameter_is_marked_in_the_list() {
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.put(0, 0, 0);
    h.click("transport.stop");
    h.calls(2);
    h.app.zoom(0, 0);
    h.frame(vec![]);
    let pars = h.app.lane_params();
    assert!(pars.iter().all(|p| !h.app.automated(p)));
    h.app.choose_param(1);
    h.click_at(h.app.point_at(768, 100.0));
    h.wait();
    let on: Vec<_> = pars.iter().map(|p| h.app.automated(p)).collect();
    assert!(on[1]);
    assert_eq!(on.iter().filter(|&&a| a).count(), 1);
}

/// (this fork) The zoomed arranger's points: a press puts one, a drag moves it, a double click
/// takes it away, an Option drag bends the line to it; each is one step of the undo, heard at
/// once, and the engine's track is the app's.
#[test]
fn points_are_drawn_in_the_zoomed_arranger() {
    use orb_ui::automation::{Point, Shape, value_at};
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.put(0, 0, 0);
    h.put(0, 9, 0);
    h.click("transport.stop");
    h.calls(2);
    h.app.zoom(0, 0);
    h.frame(vec![]);
    // nothing chosen: nothing is drawn
    h.click_at(h.app.point_at(96, 100.0));
    assert!(h.app.points().is_empty());
    h.app.choose_param(1);
    let start = h.app.panel.value("tb303_1.cutoff").unwrap();
    let steps = h.app.undo.len();
    let points = |h: &Harness| h.app.points().to_vec();
    let same = |h: &mut Harness| {
        h.calls(2);
        let lane = h.app.link.as_ref().unwrap().loaded_tracks()[1].clone();
        assert_eq!(h.audio.current_mut().frame.seq.events(1), lane);
    };
    h.click_at(h.app.point_at(768, 100.0));
    let line = |tick, value| Point {
        tick,
        value,
        shape: Shape::Line(0),
    };
    assert_eq!(points(&h), [line(768, 100)]);
    assert_eq!(h.app.undo.len(), steps + 1);
    same(&mut h);
    let c = h.app.lane_curve();
    assert_eq!(c[0], (0, start));
    assert_eq!(value_at(&c, 768), 100);
    let mid = (u16::from(start) + 100) / 2;
    assert!(u16::from(value_at(&c, 384)).abs_diff(mid) <= 1, "{c:?}");
    // a press and a drag: one step; inside the view and between the points around it
    h.wait();
    h.move_to(h.app.point_at(1536, 20.0));
    h.down(Modifiers::NONE);
    h.move_to(h.app.point_at(1200, 40.0));
    h.move_to(h.app.point_at(1152, 33.0));
    h.up();
    assert_eq!(points(&h), [line(768, 100), line(1152, 33)]);
    assert_eq!(h.app.undo.len(), steps + 2);
    h.wait();
    h.move_to(h.app.point_at(1152, 33.0));
    h.down(Modifiers::NONE);
    h.move_to(h.app.point_at(816, -500.0));
    h.up();
    assert_eq!(points(&h)[1], line(816, 0));
    assert_eq!(h.app.undo.len(), steps + 3);
    same(&mut h);
    // an Option drag bends, an Option double click straightens; a press alone does neither
    h.wait();
    let on = h.app.point_at(384, 60.0);
    h.move_to(on);
    h.down(Modifiers::ALT);
    h.up();
    assert_eq!(points(&h)[0], line(768, 100));
    h.wait();
    h.down(Modifiers::ALT);
    h.move_to(on + Vec2::new(0.0, -10.0));
    h.up();
    assert_eq!(points(&h)[0].shape, Shape::Line(40));
    assert_eq!(h.app.undo.len(), steps + 4);
    assert!(u16::from(value_at(&h.app.lane_curve(), 384)) > mid + 3);
    h.move_to(on);
    h.wait();
    for _ in 0..2 {
        h.down(Modifiers::ALT);
        h.up();
    }
    assert_eq!(points(&h)[0], line(768, 100));
    h.app.undo();
    assert_eq!(points(&h)[0].shape, Shape::Line(40));
    same(&mut h);
    // a double click takes the point away
    h.wait();
    for _ in 0..2 {
        h.click_at(h.app.point_at(816, 0.0));
    }
    assert_eq!(points(&h).len(), 1);
    h.app.undo();
    assert_eq!(points(&h).len(), 2);
    h.app.redo();
    assert_eq!(points(&h).len(), 1);
    // played
    h.click("transport.play");
    let mut seen = std::collections::HashSet::new();
    while h.app.panel.transport.position < 780 {
        h.calls(2);
        seen.insert(engine_knob(&mut h, "tb303_1.cutoff"));
    }
    assert_eq!(engine_knob(&mut h, "tb303_1.cutoff"), 100);
    assert!(seen.len() > 8, "{seen:?}");
    // a change while it plays is heard at once
    h.move_to(h.app.point_at(768, 100.0));
    h.down(Modifiers::NONE);
    h.move_to(h.app.point_at(768, 5.0));
    h.calls(2);
    assert_eq!(engine_knob(&mut h, "tb303_1.cutoff"), 5);
    h.up();
    h.click("transport.stop");
    h.calls(2);
    same(&mut h);
    // the line's start is pattern mode's value, its points stay
    let was = points(&h);
    h.app.panel.set_knob("tb303_1.cutoff", 1000);
    h.click_mode(0);
    h.calls(2);
    h.app.panel.set_knob("tb303_1.cutoff", 1000);
    h.calls(2);
    h.click_mode(2);
    h.calls(2);
    let c = h.app.lane_curve();
    assert_eq!((c[0], c.last()), ((0, 127), Some(&(768, 5))));
    assert_eq!(points(&h), was);
    same(&mut h);
    // undone to the start: no points, the track as it was
    while !points(&h).is_empty() {
        h.app.undo();
    }
    h.calls(2);
    assert!(h.app.lane_curve().is_empty());
    assert!(h.app.link.as_ref().unwrap().lanes().is_empty());
    same(&mut h);
}

/// (this fork) A switch's points have no line between them, the delay's STEPS never 0, a
/// controller this fork adds starts with its value.
#[test]
fn points_of_switches_and_forks() {
    use orb_ui::automation::Shape;
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.put(0, 9, 0);
    h.app.zoom(0, 0);
    let choose = |h: &mut Harness, label: &str| {
        let i = h.app.lane_params().iter().position(|p| p.label == label);
        h.app.choose_param(i.unwrap());
        h.wait();
    };
    choose(&mut h, "WAVE");
    h.click_at(h.app.point_at(768, 1.0));
    assert_eq!(h.app.points()[0].shape, Shape::Hold);
    let was = h.app.lane_curve()[0].1;
    h.wait();
    h.click_at(h.app.point_at(1536, f32::from(1 - was)));
    h.click_at(h.app.point_at(768, f32::from(1 - was)));
    h.calls(2);
    let c = h.app.lane_curve();
    assert!(c.len() <= 3 && c.iter().all(|e| e.1 <= 1), "{c:?}");
    choose(&mut h, "SUB");
    let sub = h.app.panel.value("tb303_1.sub").unwrap();
    h.click_at(h.app.point_at(96, 127.0));
    assert_eq!(h.app.lane_curve()[0], (0, sub));
    assert_eq!(h.app.lane_curve().last(), Some(&(96, 127)));
    h.app.zoom(4, 0);
    choose(&mut h, "STEPS");
    h.click_at(h.app.point_at(96, 1.0) + Vec2::new(0.0, 2.0));
    assert_eq!(h.app.points()[0].value, 1);
    h.calls(2);
    let lanes = h.app.link.as_ref().unwrap().lanes().len();
    assert_eq!(lanes, 3);
    for t in 0..9 {
        let app = h.app.link.as_ref().unwrap().loaded_tracks()[t].clone();
        assert_eq!(h.audio.current_mut().frame.seq.events(t), app, "{t}");
    }
}

/// (this fork) A recording over the points takes the ones it crosses, in the undo's states too;
/// an .rbsx keeps the points and the track, an .rbs the track.
#[test]
fn a_recording_over_points_and_a_save() {
    use orb_ui::automation::{Shape, changed};
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.put(0, 0, 0);
    h.put(0, 9, 0);
    h.click("transport.stop");
    h.calls(2);
    h.app.zoom(0, 0);
    h.app.choose_param(1);
    h.wait();
    for (t, v) in [(48, 10.0), (192, 120.0), (2112, 20.0)] {
        h.click_at(h.app.point_at(t, v));
        h.wait();
    }
    h.calls(2);
    let was = h.app.lane_curve();
    h.click("transport.record");
    h.click("transport.play");
    while h.app.panel.transport.position < 120 {
        h.calls(1);
    }
    h.drag("tb303_1.cutoff", 20.0);
    while h.app.panel.transport.position < 400 {
        h.calls(1);
    }
    h.click("transport.record");
    h.click("transport.stop");
    h.calls(3);
    let now = h.app.lane_curve();
    assert!(changed(&was, &now).is_some(), "recorded");
    let p = h.app.points().to_vec();
    assert_eq!(p.len(), 2, "{p:?}");
    assert_eq!((p[0].tick, p[0].shape), (48, Shape::Line(0)));
    assert_eq!((p[1].tick, p[1].shape), (2112, Shape::Under));
    let lane = h.app.lane().unwrap().render();
    assert_eq!(changed(&lane, &now), None, "{lane:?} {now:?}");
    // an undo of a point leaves the recording
    // (the knob's drag is a step of its own)
    h.app.undo();
    h.app.undo();
    assert_eq!(h.app.points().len(), 1);
    h.app.redo();
    h.app.redo();
    h.calls(2);
    assert_eq!(h.app.points(), p);
    assert_eq!(changed(&h.app.lane_curve(), &now), None);
    // a bend draws a line over what was recorded
    h.move_to(h.app.point_at(1200, 60.0));
    h.down(Modifiers::ALT);
    h.move_to(h.app.point_at(1200, 60.0) + Vec2::new(0.0, 5.0));
    h.up();
    assert_eq!(h.app.points()[1].shape, Shape::Line(-20));
    h.app.undo();
    h.calls(2);
    assert_eq!(changed(&h.app.lane_curve(), &now), None);

    let dir = tempfile::tempdir().unwrap();
    for ext in ["rbsx", "rbs"] {
        let file = dir.path().join(format!("a.{ext}"));
        h.app.save_to(&file);
        assert!(h.app.errors.is_empty(), "{:?}", h.app.errors);
        let lanes = h.app.link.as_ref().unwrap().lanes().clone();
        let mut o = Harness::new();
        o.app.samples = Some(samples());
        o.app.open_song(&file);
        o.calls(3);
        assert!(o.app.errors.is_empty(), "{:?}", o.app.errors);
        o.click_mode(2);
        o.calls(2);
        o.app.zoom(0, 0);
        o.app.choose_param(1);
        assert_eq!(changed(&o.app.lane_curve(), &now), None, "{ext}");
        let got = o.app.link.as_ref().unwrap().lanes().clone();
        if ext == "rbsx" {
            assert_eq!(got, lanes);
            assert!(!o.app.doc.modified);
            // the next song has none of them
            o.app.new_now();
            assert!(o.app.link.as_ref().unwrap().lanes().is_empty());
        } else {
            assert!(got.is_empty());
        }
    }
}

/// (this fork) An LFO moves its knob around the points the song has for it, is not recorded
/// over them, and leaves the value to the song when it stops or the points go.
#[test]
fn an_lfo_moves_around_the_points() {
    use orb_ui::automation::changed;
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.put(0, 0, 0);
    h.put(0, 9, 0);
    h.click("transport.stop");
    h.calls(2);
    h.app.zoom(0, 0);
    h.app.choose_param(1);
    h.wait();
    for (t, v) in [(0, 20.0), (768, 100.0)] {
        h.click_at(h.app.point_at(t, v));
        h.wait();
    }
    h.calls(2);
    let curve = h.app.lane_curve();
    let points = h.app.points().to_vec();
    let [_, _, amount, _] = orb_ui::lfo::ids(0, 0);
    h.app
        .panel
        .set_knob(&amount, orb_ui::behavior::knob_from_engine(15));
    // it records, but the LFO is not recorded over the points
    h.click("transport.record");
    h.click("transport.play");
    let (mut off, mut far) = (0, 0);
    while h.app.panel.transport.position < 1500 {
        h.calls(1);
        let at = h.app.panel.transport.position;
        let line = i32::from(orb_ui::automation::value_at(&curve, at));
        let d = (i32::from(engine_knob(&mut h, "tb303_1.cutoff")) - line).abs();
        off += i32::from(d > 4);
        far = far.max(d);
    }
    assert!(off > 20, "it moves: {off}");
    assert!(far <= 22, "around the line: {far}");
    // the knob shows the line's value
    assert_eq!(h.app.panel.value("tb303_1.cutoff"), Some(100));
    h.click("transport.record");
    h.calls(2);
    assert_eq!(h.app.points(), points);
    assert_eq!(changed(&curve, &h.app.lane_curve()), None);
    // the LFO off: the line's value
    h.app
        .panel
        .set_knob(&amount, orb_ui::behavior::knob_from_engine(0));
    h.calls(3);
    h.calls(2);
    assert_eq!(engine_knob(&mut h, "tb303_1.cutoff"), 100);
    h.click("transport.stop");
    h.calls(2);
    h.click("transport.play");
    h.calls(4);
    let at = h.app.panel.transport.position;
    let line = orb_ui::automation::value_at(&curve, at);
    assert!(engine_knob(&mut h, "tb303_1.cutoff").abs_diff(line) <= 3);
}

/// (this fork) An arrow shows near the ends of a pattern, of a run its first's left and its last's
/// right one, and only a drag from there repeats it, that way. The middle takes clicks.
#[test]
fn a_pattern_is_repeated_from_its_ends() {
    use orb_ui::arranger::End;
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    for (bar, p) in [(4, 3), (5, 3), (6, 3), (9, 8)] {
        h.put(1, bar, p);
    }
    h.key(egui::Key::Escape);
    let arrow = |h: &mut Harness, p: Pos2| {
        h.move_to(p);
        h.frame(vec![]);
        h.app.arranger_view().arrow
    };
    for bar in 3..=10 {
        for x in 0..32 {
            let (cx, cy, w, hh) = h.app.cell_rect(1, bar).unwrap();
            let dx = x as f32 * w / 32.0;
            let left = dx < 4.0 && [4, 9].contains(&bar);
            let right = dx >= 12.0 && [6, 9].contains(&bar);
            // (a loop's bracket is before them)
            let p = Pos2::new(cx + dx, cy + hh / 2.0);
            let near = |x: Option<f32>| x.is_some_and(|x| (x - p.x).abs() <= 2.0);
            let want = match (left, right) {
                _ if near(h.app.bracket_x(false)) || near(h.app.bracket_x(true)) => None,
                (true, _) => Some((1, bar, End::Left)),
                (_, true) => Some((1, bar, End::Right)),
                _ => None,
            };
            assert_eq!(arrow(&mut h, p), want, "bar {bar}, {dx}");
        }
    }
    // not with Shift or Cmd, which do something else, nor in the zoomed view
    let p = h.cell_end(1, 9, true);
    for mods in [Modifiers::SHIFT, Modifiers::COMMAND] {
        h.move_to(p);
        h.frame_mods(vec![], mods);
        assert_eq!(h.app.arranger_view().arrow, None);
    }
    h.app.zoom(1, 9);
    assert_eq!(arrow(&mut h, p), None);
    h.app.unzoom();
    assert!(arrow(&mut h, p).is_some());
    let away = h.cell(1, 2);
    assert_eq!(arrow(&mut h, away), None);
    h.calls(2);
    let before = h.cells(1, 12);
    let drag = |h: &mut Harness, from: Pos2, to: &[usize]| {
        h.wait();
        let steps = h.app.undo.len();
        h.move_to(from);
        h.down(Modifiers::NONE);
        for &b in to {
            let p = h.cell(1, b);
            h.move_to(p);
        }
        let arrow = h.app.arranger_view().arrow;
        assert_eq!(h.engine_cells(1, 12), before, "only at the release");
        h.up();
        h.calls(2);
        let now = h.cells(1, 12);
        assert_eq!(h.engine_cells(1, 12), now);
        if now != before {
            assert_eq!(h.app.undo.len(), steps + 1, "one step");
            h.app.undo();
            h.calls(2);
            assert_eq!(h.cells(1, 12), before);
        }
        h.key(egui::Key::Escape);
        (now, arrow)
    };
    let with = |bars: std::ops::RangeInclusive<usize>, p: u8| {
        let mut c = before.clone();
        c[bars].fill(p);
        c
    };
    let (l, r) = (h.cell_end(1, 9, false), h.cell_end(1, 9, true));
    let (first, last) = (h.cell_end(1, 4, false), h.cell_end(1, 6, true));
    // to the right, to the left, over others; back before the release
    let got = drag(&mut h, r, &[10, 11]);
    assert_eq!(got, (with(9..=11, 8), Some((1, 11, End::Right))));
    let got = drag(&mut h, l, &[8, 6, 5]);
    assert_eq!(got, (with(5..=9, 8), Some((1, 5, End::Left))));
    assert_eq!(drag(&mut h, last, &[7, 8, 10]).0, with(6..=10, 3));
    assert_eq!(drag(&mut h, first, &[3, 0]).0, with(0..=4, 3));
    assert_eq!(drag(&mut h, r, &[11, 10]).0, with(9..=10, 8));
    assert_eq!(drag(&mut h, r, &[11, 9]).0, before);
    // the other way it does nothing
    assert_eq!(drag(&mut h, r, &[7, 5]).0, before);
    assert_eq!(drag(&mut h, l, &[10, 11]).0, before);
    // from the middle, and from inside the run, neither
    for p in [
        h.cell(1, 9),
        h.cell(1, 5),
        h.cell_end(1, 5, true),
        h.cell_end(1, 4, true),
    ] {
        assert_eq!(drag(&mut h, p, &[10, 11]), (before.clone(), None));
    }
    // a click on an end is a click on the cell, a double one zooms
    h.wait();
    h.click_at(r);
    h.wait();
    assert_eq!(h.app.arranger_view().pick, Some((1, 9)));
    assert_eq!(h.cells(1, 12), before);
    h.wait();
    for _ in 0..2 {
        h.click_at(r);
    }
    assert!(h.app.arranger_view().zoom.is_some());
}

/// (this fork) A row's lamp: a parameter of its list has points or recorded changes; patterns are
/// none. Undo, the double click that clears them and a saved song have it so.
#[test]
fn a_lamp_shows_the_rows_the_song_moves() {
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    const NONE: [usize; 0] = [];
    let rows = |h: &Harness| (0..9).filter(|&r| h.app.row_moves(r)).collect::<Vec<_>>();
    assert_eq!(rows(&h), NONE);
    for row in 0..4 {
        h.put(row, 0, 0);
        h.put(row, 3, 9);
    }
    h.key(egui::Key::Escape);
    h.click("transport.stop");
    h.calls(2);
    assert_eq!(rows(&h), NONE, "patterns are none");
    // a point of every row's parameters, one by one, also one at the song's start
    for row in 0..9 {
        for i in 0..h.app.row_params(row).len() {
            for tick in [768, 0].into_iter().take(if i == 0 { 2 } else { 1 }) {
                h.app.zoom(row, 0);
                h.app.choose_param(i);
                let value = h.app.lane_param().unwrap().max;
                let point = orb_ui::automation::Point {
                    tick,
                    value,
                    shape: orb_ui::automation::Shape::Line(0),
                };
                h.frame(vec![]);
                h.app.set_points(&[point]);
                h.calls(1);
                if h.app.points().is_empty() {
                    continue;
                }
                assert_eq!(rows(&h), [row], "row {row}, {i}");
                h.app.clear_param();
                h.calls(1);
                assert_eq!(rows(&h), NONE, "row {row}, {i}");
            }
        }
    }
    h.app.unzoom();
    h.calls(2);
    // recorded
    h.click("transport.record");
    h.click("transport.play");
    h.calls(20);
    h.drag("tb303_2.cutoff", 20.0);
    h.calls(20);
    h.click("transport.stop");
    h.calls(3);
    assert_eq!(rows(&h), [1]);
    // taken away in the list, and back with Undo
    h.app.zoom(1, 0);
    h.app.choose_param(1);
    h.frame(vec![]);
    h.app.clear_param();
    h.calls(3);
    assert_eq!(rows(&h), NONE);
    h.app.unzoom();
    h.frame(vec![]);
    h.app.undo();
    h.calls(3);
    assert_eq!(rows(&h), [1]);
    h.app.redo();
    h.calls(3);
    assert_eq!(rows(&h), NONE);
    h.app.undo();
    h.calls(3);
    // the song kept in a file has it
    let bytes = h.app.song_bytes().unwrap();
    let dir = std::env::temp_dir().join(format!("orb-lamp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.rbs");
    std::fs::write(&file, bytes).unwrap();
    let song = orb_ui::session::load_song(&file).unwrap();
    let mut h = Harness::new();
    let link = h.app.link.as_mut().unwrap();
    link.load(&song, Some(samples()), &mut h.app.panel).unwrap();
    h.calls(2);
    assert_eq!(rows(&h), [1]);
    std::fs::remove_dir_all(dir).unwrap();
}

/// (this fork) The picker stays open until its CLOSE or a click under the top bar: after a drag
/// (then it is the dragged cell's, which a key sets), a Shift drag, the wheel and a press in the
/// top bar. A click under the top bar closes it and does what it does there. A drag
/// with no picker opens none, nor does a double click on a cell.
#[test]
fn the_picker_stays_open_until_close() {
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.put(1, 2, 5);
    let drag = |h: &mut Harness, row: usize, from: usize, to: usize, mods: Modifiers| {
        h.wait();
        let (a, b) = (h.cell_end(row, from, true), h.cell(row, to));
        h.move_to(a);
        h.down(mods);
        h.move_to(b);
        h.up();
        h.calls(2);
        h.wait();
    };
    let pick = |h: &Harness| h.app.arranger_view().pick;
    drag(&mut h, 1, 2, 6, Modifiers::NONE);
    assert_eq!(h.cells(1, 8), [EMPTY, EMPTY, 5, 5, 5, 5, 5, EMPTY]);
    assert_eq!(pick(&h), Some((1, 2)));
    // a drag from another cell: the picker is that one's
    drag(&mut h, 1, 6, 9, Modifiers::NONE);
    assert_eq!(pick(&h), Some((1, 6)));
    let (x, y, w, hh) = h.app.picker_key_rect(9).unwrap();
    h.click_at(Pos2::new(x + w / 2.0, y + hh / 2.0));
    assert_eq!(h.cells(1, 8), [EMPTY, EMPTY, 5, 5, 5, 5, 9, 5]);
    drag(&mut h, 1, 8, 9, Modifiers::SHIFT);
    assert_eq!(h.cells(1, 10)[7..], [5, EMPTY, EMPTY]);
    assert!(pick(&h).is_some());
    // in the top bar it stays
    for _ in 0..2 {
        h.click("transport.loop");
        h.calls(2);
        h.wait();
    }
    assert!(pick(&h).is_some());
    // under it a click closes it, and the panel takes the click
    let was = h.app.panel.toggle_on("pattern4.shuffle");
    h.click("pattern4.shuffle");
    h.calls(2);
    h.wait();
    assert_ne!(h.app.panel.toggle_on("pattern4.shuffle"), was);
    assert_eq!(pick(&h), None);
    h.press_cell(1, 6, Modifiers::NONE);
    h.calls(2);
    h.wait();
    assert!(pick(&h).is_some());
    let p = h.cell(1, 4);
    h.move_to(p);
    h.frame(vec![Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, -300.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    }]);
    h.wait();
    assert!(h.app.arranger_view().top > 0 && h.app.picker_rect().is_some());
    let (x, y, w, hh) = h.app.picker_close_rect().unwrap();
    h.click_at(Pos2::new(x + w / 2.0, y + hh / 2.0));
    assert_eq!(pick(&h), None);
    h.move_to(p);
    h.frame(vec![Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, 300.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    }]);
    h.wait();
    drag(&mut h, 1, 5, 11, Modifiers::NONE);
    assert_eq!(h.cells(1, 12)[2..], [5; 10]);
    assert_eq!(pick(&h), None);
    h.press_cell(1, 3, Modifiers::NONE);
    h.press_cell(1, 3, Modifiers::NONE);
    assert_eq!((h.cells(1, 4)[3], pick(&h)), (5, None));
    assert_eq!(h.app.arranger_view().zoom, Some(2), "a double click zooms");
}

/// (this fork) A click on a row's cell chooses the machine and opens its picker; an open picker
/// goes to the machine chosen next at a cell of it, a click on the panel under the top bar closes
/// it and alone opens none. A click on an icon zooms its row, at the open picker's bar or the
/// position's.
#[test]
fn a_click_in_the_arranger_chooses_the_machine_and_its_picker() {
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    let icon = |h: &mut Harness, row: usize| {
        h.wait();
        let (x, y, w, hh) = h.app.head_rect(row).unwrap();
        h.click_at(Pos2::new(x + w / 2.0, y + hh / 2.0));
        h.frame(vec![]);
    };
    let at = |h: &Harness| (h.app.panel.focus, h.app.arranger_view().pick);
    let zoom = |h: &Harness| (h.app.arranger_view().zoom, h.app.arranger_view().lane);
    // the panel alone opens none
    h.click("pattern4.shuffle");
    h.frame(vec![]);
    assert_eq!(at(&h), (3, None));
    h.pick_cell(3, 4);
    assert_eq!(at(&h), (3, Some((3, 4))));
    // chosen on the panel: it closes
    h.click("pattern1.shuffle");
    h.frame(vec![]);
    assert_eq!(at(&h), (0, None));
    // at its cell: the same bar there, whose cell a key sets
    h.wait();
    h.pick_cell(0, 4);
    assert_eq!(at(&h), (0, Some((0, 4))));
    let (x, y, w, hh) = h.app.picker_key_rect(7).unwrap();
    h.click_at(Pos2::new(x + w / 2.0, y + hh / 2.0));
    h.calls(2);
    assert_eq!(h.engine_cells(0, 6)[3..], [EMPTY, 7, EMPTY]);
    assert_eq!(h.cells(3, 6), [EMPTY; 6]);
    // an icon: the open picker's bar (the one after it) is the middle one
    assert_eq!(at(&h).1, Some((0, 5)));
    icon(&mut h, 2);
    assert_eq!((at(&h), zoom(&h)), ((2, None), (Some(4), 2)));
    icon(&mut h, 1);
    assert_eq!((at(&h), zoom(&h)), ((1, None), (Some(4), 1)));
    icon(&mut h, 1);
    assert_eq!((at(&h), zoom(&h).0), ((1, None), None));
    // at the position, if it shows
    h.audio.current_mut().locate(9 * 768);
    h.calls(4);
    icon(&mut h, 2);
    assert_eq!((at(&h), zoom(&h)), ((2, None), (Some(8), 2)));
    icon(&mut h, 2);
    // an effect's icon
    let p = h.cell(1, 4);
    h.move_to(p);
    h.frame(vec![Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, -300.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    }]);
    icon(&mut h, 6);
    assert_eq!((at(&h), zoom(&h)), ((2, None), (Some(8), 6)));
}

/// (this fork) Cmd and Shift clicks choose more cells of a row, and the picker's keys are for all
/// of them, one step of Undo.
#[test]
fn the_loops_brackets_move() {
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.frame(vec![]);
    let at = |h: &Harness| {
        let t = &h.app.panel.transport;
        (t.loop_start / BAR, t.loop_end / BAR)
    };
    let drag = |h: &mut Harness, end: bool, bars: f32| {
        let x = h.app.bracket_x(end).unwrap();
        let p = Pos2::new(x + 0.5, 20.0);
        h.move_to(p);
        h.down(Modifiers::NONE);
        h.move_to(p + Vec2::new(9.0 * bars, 1.0));
        h.move_to(p + Vec2::new(17.0 * bars, 1.0));
        h.up();
        h.calls(2);
        // past the time in which the next drag is the same step of Undo
        for _ in 0..3 {
            h.wait();
        }
    };
    assert_eq!(at(&h), (0, 1));
    let steps = h.app.undo.len();
    drag(&mut h, true, 7.0);
    assert_eq!(at(&h), (0, 8));
    assert_eq!(h.app.undo.len(), steps + 1, "one step of Undo");
    drag(&mut h, false, 5.0);
    assert_eq!(at(&h), (5, 8));
    // at least a bar, whichever is moved, and the other one stays
    drag(&mut h, false, 9.0);
    assert_eq!(at(&h), (7, 8));
    drag(&mut h, true, -6.0);
    assert_eq!(at(&h), (7, 8));
    h.app.undo();
    h.app.undo();
    h.calls(2);
    assert_eq!(at(&h), (0, 8));
    assert!(!h.app.panel.transport.looping, "only moved");
    // LOOP is beside the arranger's grid
    h.click("transport.loop");
    assert!(h.app.panel.transport.looping);
    // a click on a bracket is one on the cell there, with Shift too
    h.wait();
    let x = h.app.bracket_x(true).unwrap();
    let mut press = |mods, dx: f32| {
        h.move_to(Pos2::new(x + dx, h.cell(1, 0).y));
        h.down(mods);
        h.up();
        h.wait();
        h.app.chosen_cells()
    };
    assert_eq!(press(Modifiers::NONE, -1.0), Some((1, vec![7])));
    assert_eq!(press(Modifiers::SHIFT, 1.0), Some((1, vec![7, 8])));
    assert_eq!(at(&h), (0, 8));
    // zoomed they only show, out of view they do not
    h.app.zoom(1, 0);
    assert!(h.app.bracket_x(false).is_some() && h.app.bracket_x(true).is_none());
    h.app.zoom(1, 7);
    assert!(h.app.bracket_x(true).is_some() && h.app.bracket_x(false).is_none());
}

#[test]
fn a_click_on_a_name_chooses_the_machine() {
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    let click = |h: &mut Harness, row: usize| {
        let (x, y, w, hh) = h.app.head_rect(row).unwrap();
        h.click_at(Pos2::new(x + w + 16.0, y + hh / 2.0));
        h.frame(vec![]);
        h.app.panel.focus
    };
    for row in [2, 0, 3, 1] {
        assert_eq!(click(&mut h, row), row);
        assert_eq!(h.app.arranger_view().zoom, None);
        assert_eq!(h.app.chosen_cells(), None);
    }
    // an effect's chooses nothing
    h.app.zoom(6, 0);
    h.app.unzoom();
    if h.app.head_rect(6).is_some() {
        assert_eq!(click(&mut h, 6), 1);
    }
}

#[test]
fn the_picker_is_for_all_the_chosen_cells() {
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    let chosen = |h: &Harness| h.app.chosen_cells();
    let key = |h: &mut Harness, p: u8| {
        h.frame(vec![]);
        let (x, y, w, hh) = h.app.picker_key_rect(p).unwrap();
        h.click_at(Pos2::new(x + w / 2.0, y + hh / 2.0));
        h.calls(2);
        h.wait();
    };
    let (none, shift, cmd) = (Modifiers::NONE, Modifiers::SHIFT, Modifiers::COMMAND);
    h.press_cell(1, 2, none);
    h.press_cell(1, 4, cmd);
    h.press_cell(1, 5, cmd);
    h.press_cell(1, 8, cmd);
    h.press_cell(1, 5, cmd);
    h.press_cell(1, 9, cmd);
    assert_eq!(chosen(&h), Some((1, vec![2, 4, 8, 9])));
    assert_eq!(
        h.app.panel.transport.start,
        Some(2 * 768),
        "the plain click's"
    );
    let steps = h.app.undo.len();
    key(&mut h, 6);
    let e = EMPTY;
    assert_eq!(h.engine_cells(1, 11), [e, e, 6, e, 6, e, e, e, 6, 6, e]);
    assert_eq!(h.app.undo.len(), steps + 1);
    assert_eq!(chosen(&h), Some((1, vec![10])), "the one after the last");
    for (bar, mods) in [(2, none), (4, cmd), (8, cmd), (9, cmd)] {
        h.press_cell(1, bar, mods);
        h.wait();
    }
    // the first one is no more: the next one is
    h.press_cell(1, 2, cmd);
    assert_eq!(h.app.arranger_view().pick, Some((1, 4)));
    h.delete();
    h.calls(2);
    h.wait();
    assert_eq!(h.engine_cells(1, 11), [e, e, 6, e, e, e, e, e, e, e, e]);
    h.app.undo();
    h.calls(2);
    assert_eq!(h.engine_cells(1, 11), [e, e, 6, e, 6, e, e, e, 6, 6, e]);
    // Shift: from the first chosen one, up and down, the last click counts
    h.wait();
    h.press_cell(2, 7, none);
    h.press_cell(2, 12, shift);
    assert_eq!(chosen(&h), Some((2, (7..=12).collect())));
    h.press_cell(2, 5, shift);
    assert_eq!(chosen(&h), Some((2, vec![5, 6, 7])));
    key(&mut h, 31);
    assert_eq!(h.engine_cells(2, 9)[4..], [e, 31, 31, 31, e]);
    // down and up in one frame, as a tap can be
    h.wait();
    h.press_cell(2, 5, none);
    h.press_cell(2, 7, shift);
    h.wait();
    let (x, y, w, hh) = h.app.picker_key_rect(9).unwrap();
    let pos = Pos2::new(x + w / 2.0, y + hh / 2.0);
    let tap = [true, false].map(|pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: none,
    });
    h.move_to(pos);
    h.frame(tap.into());
    h.calls(2);
    assert_eq!(h.engine_cells(2, 9)[4..], [e, 9, 9, 9, e]);
    // another row's cell starts anew, with any of them; a plain click is one cell
    h.press_cell(0, 3, shift);
    assert_eq!(chosen(&h), Some((0, vec![3])));
    h.press_cell(3, 3, cmd);
    assert_eq!(chosen(&h), Some((3, vec![3])));
    h.press_cell(3, 6, shift);
    h.pick_cell(3, 5);
    assert_eq!(chosen(&h), Some((3, vec![5])));
    h.press_cell(3, 6, cmd);
    assert_eq!(chosen(&h), Some((3, vec![5, 6])));
    // a click on the panel closes the picker, they are let go
    h.click("pattern2.shuffle");
    h.frame(vec![]);
    assert_eq!(chosen(&h), None, "closed by the panel");
    // a Ctrl click of a Mac's mouse is its second button's
    h.wait();
    h.press_cell(1, 5, none);
    let p = h.cell(1, 7);
    h.move_to(p);
    for pressed in [true, false] {
        let e = Event::PointerButton {
            pos: p,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::CTRL,
        };
        h.frame_mods(vec![e], Modifiers::CTRL);
    }
    assert_eq!(chosen(&h), Some((1, vec![5, 7])));
    // CLOSE lets them go
    let (x, y, w, hh) = h.app.picker_close_rect().unwrap();
    h.click_at(Pos2::new(x + w / 2.0, y + hh / 2.0));
    assert_eq!(chosen(&h), None);
    h.press_cell(1, 7, cmd);
    assert_eq!(chosen(&h), Some((1, vec![7])));
}

/// (this fork) A drag on the tempo's display moves it, a step of Undo; a click does not.
#[test]
fn a_drag_moves_the_tempo() {
    let mut h = Harness::new_song();
    h.calls(2);
    let tempo = |h: &mut Harness| (h.app.panel.transport.tempo, h.snap().tempo);
    let was = tempo(&mut h);
    h.click("transport.tempo");
    h.calls(2);
    assert_eq!(tempo(&mut h), was);
    let p = Harness::center("transport.tempo");
    h.move_to(p);
    h.down(Modifiers::NONE);
    for dy in [-10.0, -30.0, -20.0] {
        h.move_to(p + Vec2::new(0.0, dy));
        h.calls(2);
    }
    h.up();
    h.calls(2);
    assert_eq!(tempo(&mut h), (was.0 + 10_000, was.1 + 10_000));
    assert_eq!(h.app.undo.len(), 1);
    h.drag("transport.tempo", -20.0);
    h.calls(2);
    assert_eq!(tempo(&mut h), was);
    h.app.undo();
    h.app.undo();
    h.calls(2);
    assert_eq!(tempo(&mut h), was);
    h.drag("transport.tempo", -600.0);
    h.calls(2);
    assert_eq!(tempo(&mut h).0, 20_000);
}

impl Harness {
    /// A drag with the right button, its moves a few frames.
    fn right_drag(&mut self, from: Pos2, to: Pos2) {
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.move_to(from);
        self.frame(vec![button(from, true)]);
        for k in [0.1, 0.6, 1.0] {
            self.move_to(from + (to - from) * k);
        }
        self.frame(vec![button(to, false)]);
        self.frame(vec![]);
    }

    /// A drag with the left one, the frames of `held` before its moves.
    fn left_drag(&mut self, from: Pos2, to: Pos2, held: usize) {
        self.move_to(from);
        self.down(Modifiers::NONE);
        for _ in 0..held {
            self.frame(vec![]);
        }
        for k in [0.5, 1.0] {
            self.move_to(from + (to - from) * k);
        }
        self.up();
        self.frame(vec![]);
    }
}

/// (this fork) A new point of the automation is put where the press ends; a press held without a
/// move marks the points in a rectangle, the right button does without the wait; they are moved
/// together, and taken away together.
#[test]
fn points_are_put_on_the_release_and_marked() {
    use orb_ui::automation::{LAST_POINT, Shape};
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.app.zoom(0, 0);
    h.app.choose_param(1);
    let at = |h: &Harness, t: i32, v: i32| h.app.point_at(t, v as f32);
    let of = |h: &Harness| -> Vec<(i32, i32)> {
        let p = h.app.points().iter();
        p.map(|p| (p.tick, i32::from(p.value))).collect()
    };
    let marks = |h: &Harness| h.app.marked_points().to_vec();
    const NONE: [usize; 0] = [];
    // nothing until the release, then where it is; held still it is not drawn, moved it is
    let (a, b) = (at(&h, 384, 40), at(&h, 576, 90));
    h.move_to(a);
    h.down(Modifiers::NONE);
    h.frame(vec![]);
    assert!(!h.app.shows_new_point());
    h.move_to(b);
    h.calls(2);
    assert!(h.app.shows_new_point());
    assert_eq!((of(&h), h.app.undo.len()), (vec![], 0));
    for _ in 0..40 {
        h.frame(vec![]);
    }
    h.up();
    h.calls(2);
    let first = of(&h);
    assert_eq!((first[0].0, first.len(), h.app.undo.len()), (576, 1, 1));
    assert!((first[0].1 - 90).abs() <= 1);
    // a slow click puts one too; a double click takes it away
    let c = at(&h, 960, 20);
    h.left_drag(c, c, 40);
    assert_eq!((of(&h).len(), marks(&h)), (2, NONE.to_vec()));
    h.wait();
    h.click_at(c);
    h.click_at(c);
    assert_eq!(of(&h).len(), 1);
    for (t, v) in [(960, 60), (1152, 100), (1536, 30)] {
        h.wait();
        h.click_at(at(&h, t, v));
    }
    let was = of(&h);
    assert_eq!(
        was.iter().map(|p| p.0).collect::<Vec<_>>(),
        [576, 960, 1152, 1536]
    );
    // bent, which a move keeps
    let mut bent = h.app.points().to_vec();
    bent[2].shape = Shape::Line(40);
    h.app.set_points(&bent);
    h.calls(2);
    let steps = h.app.undo.len();
    // a press held marks what its rectangle has, the right button the same
    let (p, q) = (at(&h, 900, 120), at(&h, 1200, 40));
    h.wait();
    h.move_to(p);
    h.down(Modifiers::NONE);
    for _ in 0..40 {
        h.frame(vec![]);
        assert!(!h.app.shows_new_point(), "no point drawn and taken away");
    }
    for k in [0.5, 1.0] {
        h.move_to(p + (q - p) * k);
        assert!(!h.app.shows_new_point());
    }
    h.up();
    h.frame(vec![]);
    assert_eq!((marks(&h), of(&h)), (vec![1, 2], was.clone()));
    h.key(egui::Key::Escape);
    assert_eq!(
        (marks(&h), h.app.arranger_view().zoom),
        (NONE.to_vec(), Some(0))
    );
    h.right_drag(q, p);
    assert_eq!(marks(&h), [1, 2]);
    assert_eq!(h.app.undo.len(), steps);
    // a press beside them only unmarks
    h.click_at(at(&h, 240, 100));
    assert_eq!((marks(&h), of(&h)), (NONE.to_vec(), was.clone()));
    // moved, up and to the right, over the next one, which goes only where one rests
    h.right_drag(q, p);
    let grip = at(&h, 960, was[1].1);
    h.left_drag(grip, at(&h, 960 + 96, was[1].1 + 12), 0);
    let now = of(&h);
    assert_eq!(
        now.iter().map(|p| p.0).collect::<Vec<_>>(),
        [576, 1056, 1248, 1536]
    );
    assert_eq!((now[1].1 - was[1].1, now[2].1 - was[2].1), (12, 12));
    assert_eq!(h.app.points()[2].shape, Shape::Line(40));
    assert_eq!((marks(&h), h.app.undo.len()), (vec![1, 2], steps + 1));
    let grip = at(&h, 1056, now[1].1);
    h.left_drag(grip, at(&h, 1056 + 480, 127), 0);
    let over = of(&h);
    assert_eq!(
        over.iter().map(|p| p.0).collect::<Vec<_>>(),
        [576, 1536, 1728]
    );
    assert_eq!(
        (over[1].1, over[2].1 - over[1].1),
        (127 - (now[2].1 - now[1].1), 40)
    );
    assert_eq!(marks(&h), [1, 2]);
    h.calls(2);
    h.app.undo();
    h.frame(vec![]);
    assert_eq!((of(&h), marks(&h)), (now.clone(), NONE.to_vec()));
    h.app.undo();
    h.frame(vec![]);
    assert_eq!(of(&h), was);
    // as far as they go at the start and at the bottom
    h.right_drag(at(&h, 500, 127), at(&h, 1700, 0));
    assert_eq!(marks(&h), [0, 1, 2, 3]);
    let grip = at(&h, 1536, was[3].1);
    h.left_drag(grip, at(&h, 48, 0), 0);
    let low = of(&h);
    assert_eq!(
        low.iter().map(|p| p.0).collect::<Vec<_>>(),
        [0, 384, 576, 960]
    );
    assert_eq!(low[3].1, 0);
    assert!(low.iter().all(|p| p.0 <= LAST_POINT));
    // taken away
    let n = h.app.undo.len();
    h.key(egui::Key::Backspace);
    h.calls(2);
    assert_eq!(
        (of(&h), marks(&h), h.app.undo.len()),
        (vec![], NONE.to_vec(), n + 1)
    );
    h.app.undo();
    h.calls(2);
    assert_eq!(of(&h), low);
    // another parameter's are not marked
    h.right_drag(at(&h, 300, 127), at(&h, 1700, 0));
    assert_eq!(marks(&h), [1, 2, 3]);
    h.app.choose_param(2);
    h.frame(vec![]);
    assert_eq!(marks(&h), NONE);
}

/// (this fork) A drag of the right button marks a synth's notes in PATTERN EDIT; a drag of one
/// moves them all, by steps and notes, over the others (with their ACCENT); Backspace takes them
/// away; Escape only unmarks them.
#[test]
fn notes_are_marked_moved_and_taken_away() {
    use orb_ui::model::Step303;
    let mut h = Harness::new_song();
    h.calls(2);
    let note = |n: u8, accent: bool| Step303 {
        note: n,
        accent,
        rest: false,
        ..Step303::default()
    };
    let mut steps = [Step303::default(); 16];
    for (s, n, a) in [(0, 0, false), (1, 2, true), (2, 4, false), (5, 7, false)] {
        steps[s] = note(n, a);
    }
    h.app.panel.set_pattern_303_at(0, 0, steps);
    h.calls(2);
    h.app.open_notes(0, None, 0);
    h.wait();
    let at = |h: &Harness, s: usize, p: u8| {
        let (x, y, w, hh) = h.app.note_rect(s, p).unwrap();
        Pos2::new(x + w / 2.0, y + hh / 2.0)
    };
    let now = |h: &Harness| h.app.panel.synth[0].patterns[0];
    let marks = |h: &Harness| h.app.note_marks();
    // steps 1 and 2 (notes 14 and 16)
    let (a, b) = (at(&h, 1, 14), at(&h, 2, 16));
    h.right_drag(a + Vec2::new(-8.0, 4.0), b + Vec2::new(8.0, -4.0));
    assert_eq!(marks(&h), [(1, 14), (2, 16)]);
    assert_eq!(now(&h), steps, "nothing changes");
    let n = h.app.undo.len();
    // three steps on and a note up, over step 5's
    h.wait();
    h.left_drag(a, at(&h, 4, 15), 0);
    h.calls(2);
    let moved = now(&h);
    assert!(moved[1].rest && moved[2].rest);
    assert_eq!(
        (orb_ui::notes::pitch(&moved[4]), moved[4].accent),
        (15, true)
    );
    assert_eq!(
        (orb_ui::notes::pitch(&moved[5]), moved[5].accent),
        (17, false)
    );
    assert_eq!(moved[0], steps[0]);
    assert_eq!(
        (marks(&h), h.app.undo.len()),
        (vec![(4, 15), (5, 17)], n + 1)
    );
    // Escape unmarks, the window stays
    h.key(egui::Key::Escape);
    assert_eq!((marks(&h), h.app.notes().is_some()), (vec![], true));
    h.app.undo();
    h.calls(2);
    assert_eq!(now(&h), steps);
    // taken away
    h.right_drag(a + Vec2::new(-8.0, 4.0), b + Vec2::new(8.0, -4.0));
    h.key(egui::Key::Backspace);
    h.calls(2);
    let gone = now(&h);
    assert!(gone[1].rest && gone[2].rest && !gone[0].rest && !gone[5].rest);
    // a right click alone marks nothing
    h.secondary_at(at(&h, 0, 12));
    h.frame(vec![]);
    assert_eq!((marks(&h), now(&h)), (vec![], gone));
}

/// (this fork) A drum machine's hits are marked the same, and moved to other steps and sounds.
#[test]
fn hits_are_marked_and_moved() {
    let mut h = Harness::new_song();
    h.calls(2);
    for (inst, step, v) in [(1, 0, 1), (1, 1, 2), (2, 3, 1)] {
        h.app.put_drum_step(3, 0, inst, step, v);
    }
    h.calls(2);
    h.app.open_notes(3, None, 0);
    h.wait();
    let at = |h: &Harness, inst: usize, s: usize| {
        let (x, y, w, hh) = h.app.drum_rect(inst, s).unwrap();
        Pos2::new(x + w / 2.0, y + hh / 2.0)
    };
    let hits = |h: &Harness, inst: usize| -> Vec<u8> {
        (0..6).map(|s| h.app.drum_step(3, 0, inst, s)).collect()
    };
    h.right_drag(
        at(&h, 1, 0) - Vec2::new(6.0, 4.0),
        at(&h, 1, 1) + Vec2::new(6.0, 4.0),
    );
    assert_eq!(h.app.note_marks(), [(0, 1), (1, 1)]);
    h.wait();
    // a sound down and two steps on, over SD's
    h.left_drag(at(&h, 1, 1), at(&h, 2, 3), 0);
    h.calls(2);
    assert_eq!(hits(&h, 1), [0; 6]);
    assert_eq!(hits(&h, 2), [0, 0, 1, 2, 0, 0]);
    assert_eq!(h.app.note_marks(), [(2, 2), (3, 2)]);
    // as far as the last sound
    h.left_drag(at(&h, 2, 3), at(&h, 11, 3) + Vec2::new(0.0, 80.0), 0);
    h.calls(2);
    assert_eq!(hits(&h, 11), [0, 0, 1, 2, 0, 0]);
    h.app.undo();
    h.calls(2);
    assert_eq!(hits(&h, 2), [0, 0, 1, 2, 0, 0]);
}

/// (this fork) A drag of the right button marks patterns of the arranger; a drag of one moves them
/// all in their rows, over the others; Delete empties them; a right click alone opens the menu.
#[test]
fn cells_are_marked_and_moved() {
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.app.arrange(1, 2, &[5, 5, 6]);
    h.app.arrange(2, 3, &[9]);
    h.calls(2);
    h.wait();
    let e = EMPTY;
    let (a, b) = (h.cell(1, 2), h.cell(2, 3));
    h.right_drag(a - Vec2::new(4.0, 2.0), b);
    assert_eq!(h.app.marked_cells(), [(1, 2), (1, 3), (2, 3)]);
    assert!(h.app.cell_menu().is_none());
    let n = h.app.undo.len();
    h.wait();
    h.left_drag(h.cell(1, 3), h.cell(1, 4), 0);
    h.calls(2);
    assert_eq!(h.cells(1, 6), [e, e, e, 5, 5, e]);
    assert_eq!(h.cells(2, 6), [e, e, e, e, 9, e]);
    assert_eq!(h.app.undo.len(), n + 1);
    assert_eq!(h.app.marked_cells(), [(1, 3), (1, 4), (2, 4)]);
    h.app.undo();
    h.calls(2);
    assert_eq!(h.cells(1, 6), [e, e, 5, 5, 6, e]);
    assert_eq!(h.app.marked_cells(), []);
    // the start is as far as they go
    h.right_drag(a - Vec2::new(4.0, 2.0), b);
    h.wait();
    h.left_drag(h.cell(1, 3), h.cell(1, 0), 0);
    h.calls(2);
    assert_eq!(h.cells(1, 6), [5, 5, e, e, 6, e]);
    h.key(egui::Key::Delete);
    h.calls(2);
    assert_eq!(h.cells(1, 6), [e, e, e, e, 6, e]);
    assert_eq!(h.cells(2, 3), [e; 3]);
    // a right click alone: the menu, at the release
    h.secondary_at(h.cell(1, 4));
    h.frame(vec![]);
    assert!(h.app.cell_menu().is_some());
    h.key(egui::Key::Escape);
    // the picker's Empty empties the marked ones, one step of Undo
    h.app.arrange(1, 2, &[5, 5]);
    h.app.arrange(2, 3, &[9]);
    h.calls(2);
    h.wait();
    h.click_at(h.cell(1, 8));
    h.wait();
    assert!(h.app.picker_rect().is_some());
    h.wait();
    h.right_drag(a - Vec2::new(4.0, 2.0), b);
    assert_eq!(h.app.marked_cells(), [(1, 2), (1, 3), (2, 3)]);
    let n = h.app.undo.len();
    h.delete();
    h.calls(2);
    assert_eq!(h.cells(1, 6), [e, e, e, e, 6, e]);
    assert_eq!(h.cells(2, 4), [e; 4]);
    assert_eq!((h.app.marked_cells(), h.app.undo.len()), (&[][..], n + 1));
    h.app.undo();
    h.calls(2);
    assert_eq!(h.cells(1, 6), [e, e, 5, 5, 6, e]);
    assert_eq!(h.cells(2, 4), [e, e, e, 9]);
}

/// (this fork) A key of the picker chooses the next bar's cell, the picker stays under the
/// pointer, the bars go on with it.
#[test]
fn the_picker_goes_on_to_the_next_bar() {
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.pick_cell(1, 13);
    let at = h.app.picker_rect();
    let click = |h: &mut Harness, p: u8| {
        let (x, y, w, hh) = h.app.picker_key_rect(p).unwrap();
        h.click_at(Pos2::new(x + w / 2.0, y + hh / 2.0));
        h.calls(2);
    };
    let start = h.app.panel.transport.start;
    for (i, p) in [4, 5, 5, 6].into_iter().enumerate() {
        click(&mut h, p);
        assert_eq!(h.app.chosen_cells(), Some((1, vec![14 + i])));
        assert_eq!(h.app.picker_rect(), at, "it stays");
        assert_eq!(h.app.undo.len(), i + 1);
        h.wait();
    }
    let e = EMPTY;
    assert_eq!(h.engine_cells(1, 18)[12..], [e, 4, 5, 5, 6, e]);
    assert_eq!(
        h.app.arranger_view().left,
        2,
        "bar 18 is the last one shown"
    );
    assert_eq!(h.app.panel.transport.start, start);
    // the delete key stays
    h.delete();
    h.calls(2);
    assert_eq!(h.app.chosen_cells(), Some((1, vec![17])));
    // a clicked cell has it under it again
    h.pick_cell(1, 3);
    assert_ne!(h.app.picker_rect(), at);
}

/// (this fork) A drag on any display moves it, one step of Undo; the song's show nothing in the
/// pattern mode and take none.
#[test]
fn a_drag_moves_every_display() {
    let mut h = Harness::new_song();
    h.calls(2);
    let drag = |h: &mut Harness, id: &str, dy: f32| {
        h.wait();
        let p = Harness::center(id);
        h.move_to(p);
        h.down(Modifiers::NONE);
        for k in [0.5, 1.5, 1.0] {
            h.move_to(p + Vec2::new(0.0, k * dy));
            h.calls(1);
        }
        h.up();
        h.calls(2);
    };
    let of = |h: &Harness, id: &str| h.app.panel.display(id);
    for id in ["bar", "loop_start", "loop_length"] {
        let id = format!("transport.{id}");
        drag(&mut h, &id, -12.0);
        assert_eq!(of(&h, &id), None);
    }
    assert_eq!(h.app.undo.len(), 0);
    let (was, p) = (of(&h, "pattern1.steps").unwrap(), "pattern1.steps");
    assert_eq!(was, 16);
    drag(&mut h, p, 20.0);
    assert_eq!((of(&h, p), h.app.undo.len()), (Some(11), 1));
    drag(&mut h, p, -8.0);
    assert_eq!((of(&h, p), h.app.undo.len()), (Some(13), 2));
    h.app.undo();
    h.calls(2);
    assert_eq!(of(&h, p), Some(11));
    drag(&mut h, p, 400.0);
    assert_eq!(of(&h, p), Some(1));
    for (row, id) in ["pattern2", "pattern3", "pattern4"].iter().enumerate() {
        let id = format!("{id}.steps");
        drag(&mut h, &id, 16.0);
        assert_eq!(of(&h, &id), Some(12), "row {}", row + 1);
    }
    // a quick one, whose moves come with the release
    h.wait();
    let at = Harness::center("pattern2.steps");
    h.move_to(at);
    h.down(Modifiers::NONE);
    let pos = at - Vec2::new(0.0, 8.0);
    h.frame(vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        },
    ]);
    h.calls(2);
    assert_eq!(of(&h, "pattern2.steps"), Some(14));
    // the effects', each in the last slot
    for (fx, id, per, one) in [
        ("delay", "delay.steps", 4.0, 1),
        ("pcf", "pcf.pattern", 4.0, 1),
        ("cho", "cho.type", 6.0, 1),
        ("fla", "fla.type", 6.0, 1),
        ("pha", "pha.stages", 6.0, 2),
        ("rvrb", "rvrb.type", 6.0, 1),
    ] {
        let k = orb_ui::model::FX_KINDS.iter().position(|&f| f == fx);
        let k = k.unwrap() as u8;
        match h.app.panel.slot_of(k, 0) {
            Some(3) => {}
            Some(s) => h.app.panel.swap_slots(s, 3),
            None => h.app.panel.put_slot(3, k),
        }
        h.calls(2);
        h.wait();
        let was = of(&h, id).unwrap();
        let n = h.app.undo.len();
        // up, where it can
        let c = layout::controls().into_iter().find(|c| c.id == id).unwrap();
        let y = c.y + h.app.panel.slot_dy(&c.section, c.name());
        let p = Pos2::new(c.x + c.w / 2.0, y + c.h / 2.0);
        h.move_to(p);
        h.down(Modifiers::NONE);
        h.move_to(p - Vec2::new(0.0, per));
        h.calls(1);
        let up = of(&h, id) != Some(was);
        let way = if up { 1 } else { -1 };
        h.move_to(p - Vec2::new(0.0, 2.0 * per * way as f32));
        h.up();
        h.calls(2);
        assert_eq!(of(&h, id), Some(was + way * 2 * one), "{id}");
        assert_eq!(h.app.undo.len(), n + 1, "{id}");
        h.app.undo();
        h.calls(2);
        assert_eq!(of(&h, id), Some(was), "{id}");
    }
    // the song's
    h.click_mode(1);
    h.calls(2);
    drag(&mut h, "transport.loop_start", -12.0);
    assert_eq!(of(&h, "transport.loop_start"), Some(4));
    assert_eq!(h.snap().loop_start, 3 * 768);
    let was = of(&h, "transport.loop_length").unwrap();
    drag(&mut h, "transport.loop_length", -8.0);
    assert_eq!(of(&h, "transport.loop_length"), Some(was + 2));
    drag(&mut h, "transport.bar", -40.0);
    assert_eq!(of(&h, "transport.bar"), Some(11));
    drag(&mut h, "transport.bar", 400.0);
    assert_eq!(of(&h, "transport.bar"), Some(1));
}

/// (this fork) Near the middle of a line between two points its square bends it, a double click
/// on it straightens it.
#[test]
fn a_square_bends_the_automations_line() {
    use orb_ui::automation::Shape;
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.put(0, 0, 0);
    h.app.zoom(0, 0);
    h.app.choose_param(1);
    let cut = h.app.panel.value("tb303_1.cutoff").unwrap();
    for (t, v) in [(384, f32::from(cut)), (1536, 120.0), (1920, 20.0)] {
        h.wait();
        h.click_at(h.app.point_at(t, v));
    }
    // none of the level line to the first point
    let squares = h.app.squares();
    let of: Vec<(usize, i32)> = squares.iter().map(|q| (q.0, q.1)).collect();
    assert_eq!(of, [(1, 960), (2, 1728)]);
    let n = h.app.points().len();
    let drag = |h: &mut Harness, from: Pos2, to: Pos2| {
        h.wait();
        h.move_to(from);
        h.down(Modifiers::NONE);
        h.move_to(to);
        h.up();
        h.calls(2);
    };
    // the line goes through the pointer's height, rising and falling
    for (k, (i, t, at)) in squares.into_iter().enumerate() {
        for v in [90.0, 50.0] {
            let from = h.app.squares()[k].2;
            let steps = h.app.undo.len();
            let to = Pos2::new(at.x, h.app.point_at(t, v).y);
            drag(&mut h, from, to);
            assert_eq!((h.app.points().len(), h.app.undo.len()), (n, steps + 1));
            let now = h.app.lane().unwrap().at(f64::from(t)) as f32;
            assert!((now - v).abs() < 3.0, "{i} {t}: {now} {v}");
        }
        assert!(matches!(h.app.points()[i].shape, Shape::Line(b) if b != 0));
    }
    // a click alone changes nothing, a double click straightens
    let was = h.app.points().to_vec();
    h.wait();
    let at = h.app.squares()[0].2;
    h.click_at(at);
    assert_eq!(h.app.points(), was);
    h.click_at(at);
    assert_eq!(h.app.points()[1].shape, Shape::Line(0));
    // beside the squares a press puts a point
    h.wait();
    let at = h.app.squares()[0].2 + Vec2::new(0.0, 9.0);
    h.click_at(at);
    assert_eq!(h.app.points().len(), n + 1);
    // a line that goes out of the view has its square in the middle of what shows
    h.app.zoom(0, 1);
    h.app.set_points(&was[..2]);
    h.app.zoom(0, 2);
    assert_eq!(h.app.squares()[0].1, (768 + 1536) / 2);
    // a switch has none
    let wave = h.app.lane_params().iter().position(|p| p.label == "WAVE");
    h.app.choose_param(wave.unwrap());
    h.wait();
    h.click_at(h.app.point_at(1152, 1.0));
    assert_eq!(h.app.points().len(), 1);
    assert!(h.app.squares().is_empty());
}

/// (this fork) Every kind of parameter the original has no controller for is drawn, played, kept
/// in an `.rbsx` and taken away as the others.
#[test]
fn what_the_original_cannot_move_is_drawn_and_kept() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new_song();
    h.app.set_mode(2);
    h.calls(2);
    h.put(0, 0, 0);
    h.put(0, 9, 0);
    h.click("transport.stop");
    h.click("transport.stop");
    h.calls(2);
    h.app.zoom(0, 0);
    let wanted = [
        (0, "mixer1.eq_mid", 100),
        (0, "mixer1.activity", 1),
        (1, "mixer2.solo", 1),
        (1, "tb303_2.cutoff_amt", 77),
        (2, "ccomp3.ratio", 99),
        (5, "dist.kind", 6),
        (8, "master.fader", 30),
        (8, "transport.tempo", 200),
        (8, "transport.shuffle", 80),
    ];
    let start = |h: &Harness| wanted.map(|(_, id, _)| h.app.panel.value(id).unwrap());
    let was = start(&h);
    for (row, id, v) in wanted {
        h.app.zoom(row, 0);
        let i = h.app.lane_params().iter().position(|p| p.id == id);
        h.app.choose_param(i.unwrap_or_else(|| panic!("{id}")));
        let shape = orb_ui::automation::Shape::Hold;
        let point = orb_ui::automation::Point {
            tick: 768,
            value: v,
            shape,
        };
        h.app.set_points(&[point]);
        assert_eq!(h.app.points().len(), 1, "{id}");
    }
    h.calls(4);
    let check = |h: &mut Harness, what: &str| {
        for (bar, want) in [(0, was), (2, wanted.map(|w| w.2)), (0, was)] {
            h.audio.current_mut().locate(bar * 768);
            h.calls(4);
            assert_eq!(start(h), want, "{what} {bar}");
        }
    };
    check(&mut h, "drawn");
    let out = dir.path().join("all.rbsx");
    h.app.command(orb_ui::menu::Cmd::SaveAs);
    h.app.chosen(orb_ui::browser::Mode::SaveSong, out.clone());
    assert!(h.app.errors.is_empty(), "{:?}", h.app.errors);
    let mut h2 = Harness::new();
    h2.app.open_song(&out);
    h2.calls(4);
    let points = h.app.link.as_ref().unwrap().points();
    assert_eq!(h2.app.link.as_ref().unwrap().points(), points);
    assert_eq!(h2.app.gen_state(), h.app.gen_state());
    h2.app.set_mode(0);
    h2.calls(4);
    assert_eq!(start(&h2), was);
    h2.app.set_mode(1);
    h2.calls(4);
    check(&mut h2, "loaded");
    // an export hears them
    let length = |h: &mut Harness, file: &str| {
        let out = dir.path().join(file);
        h.app.export_to(&out);
        for _ in 0..4000 {
            h.frame(vec![]);
            if !h.app.exporting() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(h.app.errors.is_empty(), "{:?}", h.app.errors);
        std::fs::metadata(&out).unwrap().len()
    };
    for _ in 0..9 {
        h.app.panel.arrow("transport.loop_length_up");
    }
    h.calls(4);
    let fast = length(&mut h, "fast.wav");
    h.app.zoom(8, 0);
    let i = h.app.lane_params().iter().position(|p| p.label == "TEMPO");
    h.app.choose_param(i.unwrap());
    h.app.clear_param();
    h.calls(2);
    let slow = length(&mut h, "slow.wav");
    assert!(
        fast < slow,
        "nine bars at 200 BPM are shorter: {fast} {slow}"
    );
    h.app.undo();
    h.calls(2);
    // pattern mode has the song's start, also from where the song has moved them
    h.audio.current_mut().locate(2 * 768);
    h.calls(4);
    h.app.set_mode(0);
    h.calls(4);
    assert_eq!(start(&h), was);
}

/// (this fork) Undo of something else leaves the bars, also while the song plays through an
/// empty bar, and the on switches follow the song.
#[test]
fn an_undo_in_the_arranger_leaves_the_songs_bars() {
    let mut h = Harness::new_song();
    h.drag("tb303_1.cutoff", -20.0);
    h.calls(2);
    h.click_mode(2);
    h.calls(2);
    h.put(0, 1, 4);
    h.calls(2);
    h.drag("tb303_1.cutoff", -20.0);
    h.calls(2);
    h.app.undo();
    h.calls(2);
    assert_eq!(h.engine_cells(0, 3), [EMPTY, 4, EMPTY]);
    h.app.undo();
    h.app.undo();
    h.calls(2);
    assert!(!h.app.undo.can_undo());
    assert_eq!(h.engine_cells(0, 3), [EMPTY; 3]);
    assert!(!h.app.panel.toggle_on("pattern1.on"));
}

/// (this fork) Quick clicks that come in one frame, as a trackpad's taps do: a click on a cell
/// opens its picker, a double one zooms it, a click on the icon leaves; a whole row is emptied
/// by the picker's delete key, whatever is muted or soloed, and Undo has it back. The pattern
/// sections' on lights take no clicks in the arranger; in the song mode they switch.
#[test]
fn quick_clicks_in_the_arranger() {
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    for (row, bar) in [(2, 0), (2, 5), (1, 3)] {
        h.put(row, bar, 4);
    }
    h.app.arrange(2, 15, &[4]);
    h.calls(2);
    for c in 1..=2 {
        h.app.panel.press(&format!("mixer{c}.solo"), 0.0);
    }
    h.calls(2);
    h.wait();
    let (was, other) = (h.cells(2, 999), h.cells(1, 999));
    let channels = (h.app.panel.mute, h.app.panel.solo);
    let button = |pos: Pos2, pressed: bool| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let p = h.cell(0, 3);
    h.move_to(p);
    h.frame(vec![button(p, true), button(p, false)]);
    h.wait();
    assert_eq!(h.app.arranger_view().pick, Some((0, 3)));
    h.wait();
    h.frame([true, false, true, false].map(|d| button(p, d)).to_vec());
    assert_eq!(h.app.arranger_view().zoom, Some(2));
    let (x, y, w, hh) = h.app.head_rect(0).unwrap();
    let icon = Pos2::new(x + w / 2.0, y + hh / 2.0);
    h.move_to(icon);
    h.frame(vec![button(icon, true), button(icon, false)]);
    assert_eq!(h.app.arranger_view().zoom, None);
    // the row
    h.wait();
    h.press_cell(2, 0, Modifiers::NONE);
    h.press_cell(2, 15, Modifiers::SHIFT);
    h.delete();
    h.calls(2);
    assert_eq!(h.engine_cells(2, 999), [EMPTY; 999]);
    assert_eq!(h.cells(1, 999), other);
    assert_eq!((h.app.panel.mute, h.app.panel.solo), channels);
    h.app.undo();
    h.calls(2);
    assert_eq!(h.engine_cells(2, 999), was);
    // the on lights (the song's start, not the clicked cell's empty bar)
    h.click("transport.stop");
    h.click("transport.stop");
    h.calls(2);
    let c = (layout::controls().into_iter()).find(|c| c.id == "pattern3.on");
    let part = |h: &Harness| h.app.panel.part_name(c.as_ref().unwrap(), false, 0.0);
    assert!(h.app.panel.toggle_on("pattern3.on"));
    assert!(part(&h).ends_with("on"));
    h.click("pattern3.on");
    h.calls(2);
    assert!(h.app.panel.toggle_on("pattern3.on"));
    h.click_mode(1);
    h.calls(2);
    assert!(part(&h).ends_with("on"));
    h.click("pattern3.on");
    h.calls(2);
    assert!(part(&h).ends_with("off"));
}

/// (this fork) In the arranger a pattern section's on light is lit while its row's bar has a
/// pattern: playing, stopped, and after the row is emptied.
#[test]
fn the_on_lights_follow_the_bars_in_the_arranger() {
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    let cells = [[1, 0, 1], [0, 1, 0], [1, 1, 0], [0, 0, 1]];
    for (row, bars) in cells.iter().enumerate() {
        for (bar, _) in bars.iter().enumerate().filter(|(_, b)| **b == 1) {
            h.app.arrange(row, bar, &[row as u8]);
        }
    }
    h.calls(2);
    let lit = |h: &Harness| {
        [0, 1, 2, 3].map(|r| {
            let id = format!("pattern{}.on", r + 1);
            let c = (layout::controls().into_iter()).find(|c| c.id == id);
            let part = h.app.panel.part_name(c.as_ref().unwrap(), false, 0.0);
            u8::from(part.ends_with("_on"))
        })
    };
    let want = |bar: usize| [0, 1, 2, 3].map(|r: usize| cells[r][bar]);
    for play in [false, true] {
        for bar in 0..3 {
            let e = h.audio.current_mut();
            e.locate(bar as u32 * 768);
            if play {
                e.play();
            }
            h.calls(4);
            assert_eq!(lit(&h), want(bar), "bar {bar}, playing {play}");
            // over the bar's line into the next bar
            if play && bar < 2 {
                let e = h.audio.current_mut();
                e.locate((bar as u32 + 1) * 768 - 48);
                h.calls(1);
                h.calls(40);
                assert_eq!(h.app.panel.transport.position / 768, bar as i32 + 1);
                assert_eq!(lit(&h), want(bar + 1), "into bar {}", bar + 1);
            }
            h.audio.current_mut().stop();
        }
    }
    h.audio.current_mut().locate(0);
    h.calls(2);
    assert_eq!(lit(&h), [1, 0, 1, 0]);
    h.wait();
    h.press_cell(2, 0, Modifiers::NONE);
    h.delete();
    h.calls(2);
    assert_eq!(lit(&h), [1, 0, 0, 0]);
    h.app.undo();
    h.calls(2);
    assert_eq!(lit(&h), [1, 0, 1, 0]);
}

/// (this fork) The song ends with the last pattern of any row: it stops and is at the start
/// again, also after the end moved while it plays. A loop that is on and recording go on.
#[test]
fn the_song_ends_with_its_last_pattern() {
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.put(0, 0, 0);
    h.put(2, 1, 0);
    h.calls(2);
    let end = |h: &mut Harness| h.audio.current_mut().frame.seq.end;
    assert_eq!(end(&mut h), 2 * 768);
    // to the second bar's last beat, then on to the end
    let play = |h: &mut Harness, from: u32, calls: usize| {
        let e = h.audio.current_mut();
        e.stop();
        e.locate(from);
        e.play();
        h.calls(calls);
        let seq = &h.audio.current_mut().frame.seq;
        (seq.globals.play != 0, seq.tick_pos())
    };
    let (on, at) = play(&mut h, 2 * 768 - 192, 4);
    assert!(on && at < 2 * 768, "{at}");
    h.calls(60);
    let seq = &h.audio.current_mut().frame.seq;
    assert_eq!((seq.globals.play, seq.tick_pos()), (0, 0));
    assert!(!h.app.panel.transport.playing);
    // the 808's row emptied: it ends a bar sooner; undone, where it did
    h.wait();
    h.app.arrange(2, 0, &[EMPTY; 999]);
    h.calls(2);
    assert_eq!(end(&mut h), 768);
    assert_eq!(play(&mut h, 768 + 10, 20), (false, 0));
    h.app.undo();
    h.calls(2);
    // recording and a loop past the end go on
    h.app.arrange(2, 0, &[EMPTY; 999]);
    h.calls(2);
    h.audio.current_mut().set_record(1);
    assert!(play(&mut h, 768 - 96, 30).0);
    h.audio.current_mut().set_record(0);
    let e = h.audio.current_mut();
    e.set_loop_start(0);
    e.set_loop_end(4 * 768);
    e.set_loop_on(1);
    assert!(play(&mut h, 768 - 96, 30).0);
    h.audio.current_mut().set_loop_on(0);
    // no pattern at all: no end
    h.app.arrange(0, 0, &[EMPTY; 999]);
    h.calls(2);
    assert_eq!(end(&mut h), orb_engine::seq::NO_END);
    assert!(play(&mut h, 0, 20).0);
}

/// (this fork) The grid scrolls: the rows to the master, the bars with the position.
#[test]
fn the_arranger_scrolls() {
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    assert!(h.app.cell_rect(4, 0).is_none());
    let p = h.cell(1, 4);
    h.move_to(p);
    h.frame(vec![Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, -300.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    }]);
    h.wait();
    assert_eq!(h.app.arranger_view().top, 5, "the master is the last row");
    assert!(h.app.cell_rect(8, 0).is_some());
    for _ in 0..3 {
        h.click("transport.ff");
        h.calls(2);
    }
    assert_eq!(h.app.arranger_view().left, 20);
    h.click("transport.stop");
    h.click("transport.stop");
    h.calls(2);
    assert!(h.app.arranger_view().left <= h.app.panel.transport.position as usize / 768);
}

/// (this fork) The keys of the patterns with something in them are white, the others gray.
#[test]
fn an_empty_patterns_key_is_gray() {
    let mut h = Harness::new_song();
    let ctl = |id: &str| layout::controls().into_iter().find(|c| c.id == id).unwrap();
    let part = |h: &Harness, id: &str| h.app.panel.part_name(&ctl(id), false, 0.0);
    assert_eq!(part(&h, "pattern3.pattern1"), "pat_btn_1_on");
    assert_eq!(part(&h, "pattern3.pattern2"), "pat_btn_2_empty");
    h.app.panel.set_step808(0, true);
    h.calls(2);
    h.click("pattern3.pattern2");
    h.calls(2);
    assert_eq!(part(&h, "pattern3.pattern1"), "pat_btn_1_off");
    for r in 1..=4 {
        for b in 3..=8 {
            let id = format!("pattern{r}.pattern{b}");
            assert_eq!(part(&h, &id), format!("pat_btn_{b}_empty"));
        }
    }
}

/// (this fork) The song plays from the bar of the cell clicked: Stop goes back to it, the next
/// Stop to the song's start, and the song's end too. A click while it plays does not move it.
#[test]
fn the_song_plays_from_the_cell_clicked() {
    const BAR: i32 = 768;
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    for bar in 0..6 {
        h.put(0, bar, bar as u8);
        h.calls(2);
    }
    let at = |h: &mut Harness| {
        h.calls(2);
        let t = h.snap().tick;
        assert_eq!(h.app.panel.transport.position, t);
        t
    };
    h.wait();
    h.press_cell(0, 3, Modifiers::NONE);
    assert_eq!(at(&mut h), 3 * BAR);
    assert_eq!(h.app.panel.rows[0].pattern, 3, "the bar's pattern shows");
    let modified = h.app.undo.len();
    h.click("transport.play");
    h.calls(20);
    let t = at(&mut h);
    assert!(t > 3 * BAR && t < 4 * BAR, "{t}");
    h.click("transport.stop");
    assert_eq!(at(&mut h), 3 * BAR);
    assert!(!h.snap().playing);
    // a click while it plays moves where it starts, not the song
    h.click("transport.play");
    h.calls(20);
    h.press_cell(0, 1, Modifiers::NONE);
    let t = at(&mut h);
    assert!(t > 3 * BAR && t < 4 * BAR, "{t}");
    h.click("transport.stop");
    assert_eq!(at(&mut h), BAR);
    assert_eq!(h.app.undo.len(), modified, "no step of Undo");
    // Stop again: the song's start, where it stops from then on as ever
    h.click("transport.stop");
    assert_eq!(at(&mut h), 0);
    h.click("transport.play");
    h.calls(20);
    h.click("transport.stop");
    assert_eq!(at(&mut h), 0);
    // Shift and a drag do not move it; a double click empties the cell and moves it once
    h.press_cell(0, 2, Modifiers::SHIFT);
    h.calls(2);
    h.press_cell(0, 2, Modifiers::SHIFT);
    let (a, b) = (h.cell_end(0, 3, true), h.cell(0, 4));
    h.click_mode(1);
    h.click_mode(2);
    h.move_to(a);
    h.down(Modifiers::NONE);
    h.move_to(b);
    h.up();
    assert_eq!(at(&mut h), 0);
    // any other move forgets it
    h.wait();
    h.press_cell(0, 2, Modifiers::NONE);
    h.click("transport.ff");
    assert_eq!(at(&mut h), 12 * BAR);
    h.click("transport.rewind");
    assert_eq!(at(&mut h), 2 * BAR);
    h.click("transport.play");
    h.calls(160);
    let t = at(&mut h);
    h.click("transport.stop");
    assert_eq!(at(&mut h), t - t % BAR);
    // record stays on over the click
    h.wait();
    h.click("transport.record");
    h.press_cell(0, 1, Modifiers::NONE);
    assert_eq!(at(&mut h), BAR);
    assert!(h.app.panel.transport.recording);
    assert_eq!(h.app.panel.rows[0].pattern, 1);
    h.click("transport.record");
    // a knob the song does not move stays as it was set
    h.drag("tb303_1.cutoff", -20.0);
    h.calls(2);
    let knob = engine_knob(&mut h, "tb303_1.cutoff");
    assert_ne!(knob, 20, "not the song's");
    h.wait();
    h.press_cell(0, 2, Modifiers::NONE);
    h.calls(2);
    assert_eq!(engine_knob(&mut h, "tb303_1.cutoff"), knob);
    // the song's end goes to its start
    h.wait();
    h.press_cell(0, 5, Modifiers::NONE);
    h.click("transport.play");
    h.calls(20);
    assert!(h.snap().playing);
    for _ in 0..200 {
        h.calls(4);
        if !h.snap().playing {
            break;
        }
    }
    assert_eq!(at(&mut h), 0);
    assert_eq!(h.app.panel.transport.start, None);
}

/// (this fork) A parameter's automation starts with what pattern mode had, also when an LFO
/// moves it and after the song was elsewhere; a switch to pattern mode and back changes nothing.
#[test]
fn an_automation_starts_with_pattern_modes_value() {
    use orb_ui::automation::value_at;
    let mut h = Harness::new_song();
    h.audio.current_mut().frame.shared_modes = true;
    h.drag("tb303_1.cutoff", 20.0);
    h.drag("tb303_1.reso", 9.0);
    h.drag("tb303_1.decay", -7.0);
    let [_, _, amount, _] = orb_ui::lfo::ids(0, 1);
    let turned = orb_ui::behavior::knob_from_engine(90);
    h.app.panel.set_knob(&amount, turned);
    let val = |h: &Harness, id: &str| h.app.panel.value(id).unwrap();
    let (cutoff, reso) = (val(&h, "tb303_1.cutoff"), val(&h, "tb303_1.reso"));
    let decay = val(&h, "tb303_1.decay");
    // the LFO is away from the knob
    let mut n = 0;
    while engine_knob(&mut h, "tb303_1.reso").abs_diff(reso) < 20 {
        h.calls(2);
        n += 1;
        assert!(n < 2000);
    }
    h.click_mode(2);
    h.calls(3);
    h.put(0, 0, 0);
    h.put(0, 9, 0);
    h.click("transport.stop");
    let start = |h: &Harness| value_at(&h.app.lane_curve(), 0);
    let draw = |h: &mut Harness, i: usize, t: i32, v: f32| {
        h.app.zoom(0, 0);
        h.app.choose_param(i);
        h.wait();
        h.click_at(h.app.point_at(t, v));
        h.calls(2);
    };
    draw(&mut h, 1, 768, 127.0);
    assert_eq!(start(&h), cutoff);
    draw(&mut h, 2, 768, 127.0);
    assert_eq!(start(&h), reso, "the knob's, not the LFO's");
    draw(&mut h, 4, 0, 3.0);
    draw(&mut h, 4, 768, 127.0);
    assert_eq!(start(&h), 3, "the point there");
    // and back from where the song is elsewhere
    h.click("transport.ff");
    h.calls(2);
    assert_eq!(val(&h, "tb303_1.cutoff"), 127);
    h.click_mode(0);
    h.calls(3);
    assert_eq!(val(&h, "tb303_1.cutoff"), cutoff);
    assert_eq!(engine_knob(&mut h, "tb303_1.cutoff"), cutoff);
    assert_eq!(val(&h, "tb303_1.reso"), reso);
    assert_eq!(val(&h, "tb303_1.decay"), decay, "not the point's");
    h.click_mode(2);
    h.calls(3);
    h.app.zoom(0, 0);
    h.app.choose_param(1);
    assert_eq!(start(&h), cutoff);
    assert_eq!(h.app.points().len(), 1);
    // a knob turned in pattern mode is the new start, of drawn and of recorded ones
    h.click_mode(0);
    h.calls(3);
    h.drag("tb303_1.cutoff", -11.0);
    let cutoff = val(&h, "tb303_1.cutoff");
    h.click_mode(2);
    h.calls(3);
    h.app.zoom(0, 0);
    h.app.choose_param(1);
    assert_eq!(start(&h), cutoff);
    assert_eq!(value_at(&h.app.lane_curve(), 768), 127);
    let track = h.app.link.as_ref().unwrap().loaded_tracks()[1].clone();
    assert_eq!(h.audio.current_mut().frame.seq.events(1), track);
}

/// (this fork) A double click on a parameter in the zoomed arranger's list takes its whole
/// automation away, drawn and recorded; Undo and Redo, again and again. Other parameters keep
/// theirs.
#[test]
fn a_double_click_in_the_list_takes_the_automation_away() {
    use orb_ui::automation::value_at;
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.put(0, 0, 0);
    h.put(0, 9, 0);
    h.click("transport.stop");
    h.calls(2);
    h.app.zoom(0, 0);
    let mid = |r: (f32, f32, f32, f32)| Pos2::new(r.0 + r.2 / 2.0, r.1 + r.3 / 2.0);
    let double = |h: &mut Harness, n: usize| {
        h.wait();
        for _ in 0..2 {
            h.click_at(mid(h.app.param_rect(n)));
        }
        h.calls(2);
    };
    let same = |h: &mut Harness| {
        h.calls(2);
        let track = h.app.link.as_ref().unwrap().loaded_tracks()[1].clone();
        assert_eq!(h.audio.current_mut().frame.seq.events(1), track);
        let wrong = track.iter().filter(|e| e.ctrl == 4 && e.tick > 0).count();
        (h.app.points().len(), h.app.lane_curve().len(), wrong)
    };
    // nothing there: no step
    let steps = h.app.undo.len();
    double(&mut h, 1);
    assert_eq!(h.app.undo.len(), steps);
    // recorded
    h.click("transport.record");
    h.click("transport.play");
    h.calls(20);
    h.drag("tb303_1.cutoff", 20.0);
    h.calls(20);
    h.click("transport.stop");
    h.calls(3);
    h.click("transport.stop");
    h.calls(3);
    let recorded = h.app.lane_curve();
    assert!(recorded.len() > 1);
    // and drawn, RESO too
    h.app.choose_param(2);
    h.wait();
    h.click_at(h.app.point_at(768, 100.0));
    h.wait();
    h.click_at(mid(h.app.param_rect(1)));
    for (t, v) in [(1152, 90.0), (1536, 5.0)] {
        h.wait();
        h.click_at(h.app.point_at(t, v));
    }
    let drawn = h.app.lane_curve();
    let start = value_at(&drawn, 0);
    let was = same(&mut h);
    assert!(was.0 == 2 && was.2 > 0, "{was:?}");
    let steps = h.app.undo.len();
    // two lines, one click each, or two slow ones take nothing away
    h.wait();
    h.click_at(mid(h.app.param_rect(2)));
    h.click_at(mid(h.app.param_rect(1)));
    h.wait();
    h.click_at(mid(h.app.param_rect(1)));
    assert_eq!((same(&mut h), h.app.undo.len()), (was, steps));
    double(&mut h, 1);
    assert_eq!(same(&mut h), (0, 0, was.2));
    assert_eq!(h.app.undo.len(), steps + 1);
    assert_eq!(engine_knob(&mut h, "tb303_1.cutoff"), start);
    for _ in 0..2 {
        h.app.undo();
        assert_eq!(same(&mut h), was);
        assert_eq!(h.app.lane_curve(), drawn);
        h.app.redo();
        assert_eq!(same(&mut h), (0, 0, was.2));
    }
    h.app.undo();
    // what is under the points is back as well
    for _ in 0..2 {
        h.app.undo();
    }
    assert_eq!((h.app.points().len(), h.app.lane_curve()), (0, recorded));
    // the recorded alone, and its Undo
    let was = same(&mut h);
    double(&mut h, 1);
    assert_eq!(same(&mut h).1, 0);
    h.app.undo();
    assert_eq!(same(&mut h), was);
}

/// (this fork) While the arranger is zoomed a press on a control chooses its parameter and its
/// row, and the list shows it; not on a control a song cannot move, and not unzoomed.
#[test]
fn a_press_on_a_control_chooses_its_parameter() {
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.click("tb303_1.reso");
    h.app.zoom(1, 0);
    h.frame(vec![]);
    assert_eq!(h.app.lane_param(), None, "not unzoomed");
    let slots = h.app.panel.slots;
    let mut n = 0;
    for row in 0..9 {
        for (i, p) in orb_ui::automation::params(row, &slots, 0)
            .into_iter()
            .enumerate()
        {
            let id = p.id.strip_suffix("_wet").unwrap_or(&p.id).to_string();
            let two = format!("{id}_up");
            let id = if id.ends_with(".kind") {
                format!("{id}3")
            } else if layout::controls().iter().any(|c| c.id == two) {
                two
            } else {
                id
            };
            // a channel's COMP face is opened by its C key
            h.app.panel.ccomp_open = [id.starts_with("ccomp"); 4];
            h.wait();
            h.click(&id);
            h.frame(vec![]);
            assert_eq!(h.app.lane_param().map(|q| q.id), Some(p.id.clone()), "{id}");
            assert_eq!(h.app.arranger_view().lane, row, "{id}");
            // its line is one of those the list shows
            let at = i - h.app.list_first();
            assert!(at < 8, "{id}");
            h.click_at({
                let (x, y, w, hh) = h.app.param_rect(at);
                Pos2::new(x + w / 2.0, y + hh / 2.0)
            });
            assert_eq!(h.app.lane_param().map(|q| q.id), Some(p.id), "{id}");
            n += 1;
        }
    }
    assert!(n > 170, "{n}");
    h.app.panel.ccomp_open = [false; 4];
    // a song cannot move these
    h.wait();
    h.click("tb303_1.cutoff");
    for id in ["mixer1.c", "tb303_1.key_1", "transport.loop"] {
        if layout::controls().iter().any(|c| c.id == id) {
            h.wait();
            h.click(id);
            h.frame(vec![]);
            let now = h.app.lane_param().map(|q| q.id);
            assert_eq!(now.as_deref(), Some("tb303_1.cutoff"), "{id}");
        }
    }
    // the accent of a step is no knob; a tap over in one frame is a press
    let c = layout::controls();
    let flag = (c.iter()).find(|c| c.id == "tb303_1.accent" && c.kind == "trigger");
    let f = flag.unwrap();
    h.wait();
    h.click_at(Pos2::new(f.x + f.w / 2.0, f.y + f.h / 2.0));
    assert_eq!(h.app.lane_param().unwrap().id, "tb303_1.cutoff");
    let p = Harness::center("tb303_1.decay");
    h.move_to(p);
    let button = |pressed| Event::PointerButton {
        pos: p,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.frame(vec![button(true), button(false)]);
    assert_eq!(h.app.lane_param().unwrap().id, "tb303_1.decay");
    // nothing is erased: two controls, or one twice
    h.wait();
    for _ in 0..2 {
        h.click("tb303_1.decay");
    }
    assert!(h.app.arranger_view().zoom.is_some());
}

// ---- this fork: the arranger's right click menu and the notes' window ----------------------

use orb_ui::cell_menu::Item;
use orb_ui::generate::Field;
use orb_ui::notes::{ZOOMS, pitch};

impl Harness {
    fn right_click(&mut self, row: usize, bar: usize) {
        let pos = self.cell(row, bar);
        self.move_to(pos);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.frame(vec![]);
    }

    fn mid((x, y, w, h): (f32, f32, f32, f32)) -> Pos2 {
        Pos2::new(x + w / 2.0, y + h / 2.0)
    }

    /// A right click at a place.
    fn secondary_at(&mut self, pos: Pos2) {
        self.move_to(pos);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
    }

    /// A right click on a control.
    fn right_press(&mut self, id: &str) {
        self.secondary_at(Self::center(id));
        self.frame(vec![]);
    }

    fn item(&mut self, i: Item) {
        let r = self.app.cell_menu_rect(i).unwrap();
        self.click_at(Self::mid(r));
        self.frame(vec![]);
        self.frame(vec![]);
    }

    /// A press at the first place, a drag to the others.
    fn sweep(&mut self, places: &[Pos2]) {
        self.move_to(places[0]);
        self.down(Modifiers::NONE);
        for &p in &places[1..] {
            self.move_to(p);
        }
        self.up();
    }

    fn note(&self, step: usize, p: u8) -> Pos2 {
        Self::mid(self.app.note_rect(step, p).unwrap())
    }

    fn wheel(&mut self, y: f32) {
        self.frame(vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: Vec2::new(0.0, y),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        }]);
    }

    /// The notes of 303 `k`'s pattern `p` as the engine has them.
    fn engine_notes(&mut self, k: usize, p: u8) -> Vec<Option<u8>> {
        let bytes = self.app.link.as_ref().unwrap().patterns()[k].clone();
        let at = 98 * p as usize + 2;
        (0..16)
            .map(|s| {
                let b = &bytes[at + 6 * s..at + 6 * s + 6];
                (b[5] == 0).then(|| 12 + b[0] + 12 * b[3] - 12 * b[4])
            })
            .collect()
    }

    /// A new song in the arranger with pattern A3 at the first synth's bar 2, its notes' window
    /// open.
    fn with_notes() -> Self {
        let mut h = Self::new_song();
        h.click_mode(2);
        h.calls(2);
        h.put(0, 1, 2);
        h.calls(2);
        h.right_click(0, 1);
        h.item(Item::PatternEdit);
        h.calls(2);
        assert_eq!(h.app.notes().map(|n| (n.row, n.pattern)), Some((0, 2)));
        h
    }
}

/// (this fork) A right click on a cell: CUT, COPY and PASTE of it or of the chosen cells, only
/// into the machine they are from; Undo takes each back.
#[test]
fn the_arrangers_menu_cuts_copies_and_pastes_cells() {
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.put(0, 1, 4);
    h.put(0, 3, 6);
    h.right_click(0, 3);
    let m = h.app.cell_menu().unwrap();
    assert_eq!((m.row, &m.bars[..]), (0, &[3][..]));
    assert!(!h.app.cell_menu_usable(Item::Paste), "nothing copied");
    h.item(Item::Paste);
    assert!(h.app.cell_menu().is_some(), "an item that does nothing");
    // Escape closes the menu and not the picker
    h.key(egui::Key::Escape);
    assert!(h.app.cell_menu().is_none());
    assert!(h.app.arranger_view().pick.is_some());
    // two chosen cells, the one between them left out
    h.wait();
    h.press_cell(0, 1, Modifiers::NONE);
    h.press_cell(0, 3, Modifiers::COMMAND);
    h.right_click(0, 1);
    assert_eq!(h.app.cell_menu().unwrap().bars, [1, 3]);
    h.item(Item::Copy);
    assert!(h.app.cell_menu().is_none());
    h.key(egui::Key::Escape);
    h.put(0, 7, 9);
    h.key(egui::Key::Escape);
    let steps = h.app.undo.len();
    h.right_click(0, 6);
    h.item(Item::Paste);
    h.calls(2);
    let cells = [EMPTY, 4, EMPTY, 6, EMPTY, EMPTY, 4, 9, 6];
    assert_eq!(h.cells(0, 9), cells);
    assert_eq!(h.engine_cells(0, 9), cells);
    assert_eq!(h.app.undo.len(), steps + 1);
    // another machine's cell takes none
    h.right_click(1, 2);
    assert!(!h.app.cell_menu_usable(Item::Paste));
    assert!(!h.app.cell_menu_usable(Item::Copy), "an empty cell");
    h.click_at(Pos2::new(300.0, 300.0));
    assert!(h.app.cell_menu().is_none(), "a press beside it closes it");
    h.right_click(0, 3);
    h.item(Item::Cut);
    h.calls(2);
    assert_eq!(h.engine_cells(0, 4), [EMPTY, 4, EMPTY, EMPTY]);
    h.app.undo();
    h.calls(2);
    assert_eq!(h.engine_cells(0, 4), [EMPTY, 4, EMPTY, 6]);
    // DELETE empties the chosen cells, what was copied stays copied
    h.right_click(0, 2);
    assert!(!h.app.cell_menu_usable(Item::Delete), "an empty cell");
    h.key(egui::Key::Escape);
    h.right_click(0, 1);
    h.item(Item::Copy);
    h.key(egui::Key::Escape);
    h.wait();
    h.press_cell(0, 1, Modifiers::NONE);
    h.press_cell(0, 3, Modifiers::COMMAND);
    h.right_click(0, 3);
    let steps = h.app.undo.len();
    h.item(Item::Delete);
    assert!(h.app.cell_menu().is_none());
    h.calls(2);
    let left = [EMPTY, EMPTY, EMPTY, EMPTY, EMPTY, EMPTY, 4, 9, 6];
    assert_eq!(h.engine_cells(0, 9), left);
    assert_eq!(h.app.undo.len(), steps + 1);
    h.app.undo();
    h.calls(2);
    assert_eq!(
        h.engine_cells(0, 9),
        [EMPTY, 4, EMPTY, 6, EMPTY, EMPTY, 4, 9, 6]
    );
    h.right_click(0, 2);
    h.item(Item::Paste);
    h.calls(2);
    assert_eq!(h.engine_cells(0, 4), [EMPTY, 4, 4, 6]);
}

/// (this fork) DELETE of a pattern, from its button's menu and from the Edit menu: its steps and
/// what they have of their own, in the engine too; its length and its SHUFFLE stay, as do the other
/// patterns and what was copied. Undo takes it back.
#[test]
fn delete_clears_a_pattern_and_keeps_what_was_copied() {
    for row in 0..4 {
        for selected in [true, false] {
            for edit in [false, true] {
                if edit && !selected {
                    continue;
                }
                let mut h = Harness::new_song();
                h.click_mode(0);
                h.calls(2);
                let sel = h.app.panel.rows[row].pattern;
                let p = if selected { sel } else { sel + 2 };
                let all = |h: &Harness| h.app.link.as_ref().unwrap().patterns()[row].clone();
                // two patterns with something in them, one with 12 steps and SHUFFLE
                for q in [p, sel + 4] {
                    if row < 2 {
                        let mut steps = [orb_ui::model::Step303::default(); 16];
                        for (i, s) in steps.iter_mut().enumerate() {
                            (s.note, s.accent, s.rest) = (i as u8 % 12, i % 3 == 0, i % 4 == 1);
                        }
                        h.app.panel.set_pattern_303_at(row, q, steps);
                    } else {
                        for s in [0, 5, 15] {
                            h.app.put_drum_step(row, q, 2, s, 1);
                            h.app.panel.put_step_own(row, q, s, 2, 5);
                        }
                    }
                }
                h.app.panel.set_pattern_len(row, p, 12);
                h.calls(2);
                let before = all(&h);
                let own = h.app.panel.pattern_own(row, p);
                // something copied
                h.app.pattern_copy_at(row, sel + 4, false);
                h.frame(vec![]);
                let steps = h.app.undo.len();
                if edit {
                    h.app.panel.focus = row;
                    let delete = orb_ui::pattern_clip::ClipCmd::Delete;
                    h.app.command(orb_ui::menu::Cmd::Pattern(delete));
                } else {
                    h.right_press(&format!("pattern{}.pattern{}", row + 1, p % 8 + 1));
                    assert!(h.app.cell_menu_usable(Item::Delete));
                    h.item(Item::Delete);
                    assert!(h.app.cell_menu().is_none());
                }
                h.calls(2);
                let size = before.len() / 32;
                let of = |b: &[u8], q: u8| b[size * q as usize..][..size].to_vec();
                let now = all(&h);
                assert_eq!(of(&now, p)[..2], of(&before, p)[..2], "STEPS and SHUFFLE");
                assert!(of(&now, p)[..2].contains(&12));
                assert_ne!(of(&now, p), of(&before, p));
                let blank = of(&before, sel + 6);
                assert_eq!(of(&now, p)[2..], blank[2..], "row {row}");
                assert!(h.app.panel.pattern_own(row, p).iter().all(|&o| o == 0));
                for q in (0..32).filter(|&q| q != p) {
                    assert_eq!(of(&now, q), of(&before, q), "pattern {q}");
                }
                assert_eq!(h.app.panel.rows[row].pattern, sel);
                if !edit {
                    assert_eq!(h.app.undo.len(), steps + 1);
                    h.app.undo();
                    h.calls(2);
                    assert_eq!(all(&h), before);
                    assert_eq!(h.app.panel.pattern_own(row, p), own);
                }
                h.app.pattern_paste_at(row, sel + 6, None);
                h.calls(2);
                let now = all(&h);
                assert_eq!(of(&now, sel + 6), of(&now, sel + 4), "what was copied");
            }
        }
    }
}

/// (this fork) A right click on a pattern's button in PATTERN EDIT: CUT, COPY, PASTE and DELETE of
/// that pattern, edited or not. The window stays as it is, also when an item is beside it.
#[test]
fn the_notes_window_has_the_patterns_menu() {
    for row in 0..4 {
        for mode in [0, 2] {
            let mut h = Harness::new_song();
            h.click_mode(mode);
            h.calls(2);
            let all = |h: &Harness| h.app.link.as_ref().unwrap().patterns()[row].clone();
            let size = all(&h).len() / 32;
            let of = |h: &Harness, q: u8| all(h)[size * q as usize..][..size].to_vec();
            let sel = h.app.panel.rows[row].pattern;
            for q in [sel, sel + 7] {
                if row < 2 {
                    let mut steps = [orb_ui::model::Step303::default(); 16];
                    for (i, s) in steps.iter_mut().enumerate() {
                        (s.note, s.accent, s.rest) = ((i as u8 + q) % 12, i % 3 == 0, i % 4 == 1);
                    }
                    h.app.panel.set_pattern_303_at(row, q, steps);
                } else {
                    for s in [0, 5, 15 - q as usize % 8] {
                        h.app.put_drum_step(row, q, 2, s, 1);
                        h.app.panel.put_step_own(row, q, s, 2, 5);
                    }
                }
            }
            h.app.open_notes(row, None, sel);
            h.calls(3);
            let blank = of(&h, sel + 4);
            let (first, last) = (of(&h, sel), of(&h, sel + 7));
            assert_ne!(first, blank);
            assert_ne!(last, blank);
            let button = |h: &Harness, q: u8| {
                Harness::mid(h.app.notes_pattern_rect(q as usize % 8).unwrap())
            };
            let menu = |h: &mut Harness, q: u8| {
                let at = button(h, q);
                h.secondary_at(at);
                h.frame(vec![]);
                let m = h.app.cell_menu().unwrap();
                assert_eq!((m.row, m.pattern.unwrap().0), (row, q));
                assert_eq!(
                    m.items(),
                    [Item::Cut, Item::Copy, Item::Paste, Item::Delete]
                );
                assert!(h.app.cell_menu_rect(Item::PatternEdit).is_none());
            };
            let open = |h: &Harness| {
                assert!(h.app.cell_menu().is_none());
                let n = h.app.notes().unwrap();
                assert_eq!((n.row, n.pattern), (row, sel), "the window stays");
                assert_eq!(h.app.panel.rows[row].pattern, sel);
            };
            // COPY of the edited one, PASTE into an empty one
            menu(&mut h, sel);
            assert!(!h.app.cell_menu_usable(Item::Paste));
            h.item(Item::Copy);
            h.calls(2);
            open(&h);
            menu(&mut h, sel + 4);
            assert!(h.app.cell_menu_usable(Item::Paste));
            h.item(Item::Paste);
            h.calls(2);
            open(&h);
            assert_eq!(of(&h, sel + 4), first);
            assert_eq!(of(&h, sel), first);
            h.app.undo();
            h.calls(2);
            assert_eq!(of(&h, sel + 4), blank);
            // CUT of the last, whose menu's items go past the window's edge; PASTE into the edited
            menu(&mut h, sel + 7);
            let (x, y, w, hh) = h.app.cell_menu_rect(Item::Cut).unwrap();
            let edge = h.app.notes().unwrap().at.x + orb_ui::notes::W + 3.0;
            assert!(x + w > edge, "past the window");
            h.click_at(Pos2::new(x + w - 2.0, y + hh / 2.0));
            h.calls(2);
            open(&h);
            assert_eq!(of(&h, sel + 7), blank);
            menu(&mut h, sel);
            h.item(Item::Paste);
            h.calls(2);
            open(&h);
            assert_eq!(of(&h, sel), last);
            // DELETE of the edited one and of another
            menu(&mut h, sel);
            h.item(Item::Delete);
            h.calls(2);
            open(&h);
            assert_eq!(of(&h, sel)[2..], blank[2..]);
            h.app.undo();
            h.calls(2);
            assert_eq!(of(&h, sel), last);
            h.app.undo();
            h.app.undo();
            h.calls(2);
            assert_eq!((of(&h, sel), of(&h, sel + 7)), (first, last.clone()));
            menu(&mut h, sel + 7);
            h.item(Item::Delete);
            h.calls(2);
            open(&h);
            assert_eq!(of(&h, sel + 7)[2..], blank[2..]);
            h.app.undo();
            h.calls(2);
            assert_eq!(of(&h, sel + 7), last);
            // of a bank's that only is shown
            let at = Harness::mid(h.app.notes_bank_rect(2).unwrap());
            h.click_at(at);
            h.calls(2);
            menu(&mut h, 8 * 2 + 3);
            // another button's takes its place, Escape closes only it, a press on the window
            // only it too
            menu(&mut h, 8 * 2 + 5);
            h.key(egui::Key::Escape);
            open(&h);
            let before = all(&h);
            let n = h.app.notes().unwrap().at;
            for at in [
                n + Vec2::new(150.0, 100.0),
                button(&h, 1),
                Harness::mid(h.app.notes_bank_rect(0).unwrap()),
                Harness::mid(h.app.notes_close_rect().unwrap()),
            ] {
                menu(&mut h, 8 * 2 + 4);
                h.click_at(at);
                h.calls(2);
                open(&h);
                assert_eq!(all(&h), before);
            }
            // beside the window the menu closes, the window stays
            menu(&mut h, 8 * 2);
            h.click_at(Pos2::new(n.x + 100.0, n.y - 4.0));
            h.calls(2);
            assert!(h.app.cell_menu().is_none() && h.app.notes().is_some());
        }
    }
}

/// (this fork) PATTERN EDIT's buttons and the machine's are one choice in the pattern mode, and a
/// press of the machine's does not close the window.
#[test]
fn the_notes_window_and_the_machine_choose_the_same_pattern() {
    for row in 0..4 {
        let mut h = Harness::new_song();
        h.click_mode(0);
        h.calls(2);
        let first = h.app.panel.rows[row].pattern;
        h.right_press(&format!("pattern{}.pattern{}", row + 1, first % 8 + 1));
        h.item(Item::PatternEdit);
        h.calls(2);
        let state = |h: &Harness| {
            let r = &h.app.panel.rows[row];
            (
                h.app.notes().unwrap().pattern,
                r.pattern,
                h.app.notes_bank().unwrap(),
                r.bank,
            )
        };
        assert_eq!(state(&h), (first, first, first / 8, first / 8));
        // a bank of the window's: shown on both, nothing is chosen yet
        let bank = |h: &Harness, i: usize| Harness::mid(h.app.notes_bank_rect(i).unwrap());
        let number = |h: &Harness, i: usize| Harness::mid(h.app.notes_pattern_rect(i).unwrap());
        let at = bank(&h, 2);
        h.click_at(at);
        h.calls(2);
        assert_eq!(state(&h), (first, first, 2, 2));
        let at = number(&h, 4);
        h.click_at(at);
        h.calls(2);
        assert_eq!(state(&h), (20, 20, 2, 2));
        assert_eq!(h.app.panel.focus, row);
        // what is written goes there
        let place = if row < 2 {
            h.note(3, 17)
        } else {
            Harness::mid(h.app.drum_rect(2, 3).unwrap())
        };
        let all = |h: &Harness| h.app.link.as_ref().unwrap().patterns()[row].clone();
        let before = all(&h);
        h.click_at(place);
        h.calls(2);
        let now = all(&h);
        let size = now.len() / 32;
        let changed: Vec<_> = (0..32)
            .filter(|q| now[size * q..][..size] != before[size * q..][..size])
            .collect();
        assert_eq!(changed, [20], "row {row}");
        // the machine's own, with the mouse: the window stays and follows
        h.click(&format!("pattern{}.bankB", row + 1));
        h.calls(2);
        assert_eq!(state(&h), (20, 20, 1, 1));
        h.click(&format!("pattern{}.pattern1", row + 1));
        h.calls(2);
        assert_eq!(state(&h), (8, 8, 1, 1));
        h.move_to(Harness::center(&format!("pattern{}.pattern7", row + 1)));
        h.tap();
        h.calls(2);
        assert_eq!(state(&h), (14, 14, 1, 1));
        // and as the keys press them
        h.app
            .panel
            .press(&format!("pattern{}.pattern2", row + 1), 0.0);
        h.calls(2);
        assert_eq!(state(&h), (9, 9, 1, 1));
        // the same while it plays
        h.app.panel.press("transport.play", 0.0);
        h.calls(20);
        assert!(h.app.panel.transport.playing && h.app.notes().is_some());
        let at = number(&h, 7);
        h.click_at(at);
        h.calls(20);
        assert_eq!(state(&h), (15, 15, 1, 1));
        // another machine's closes it
        let other = (row + 1) % 4;
        h.app.close_notes();
        h.app.open_notes(row, None, 15);
        h.calls(2);
        h.app
            .panel
            .press(&format!("pattern{}.pattern3", other + 1), 0.0);
        h.calls(2);
        assert_eq!(state(&h), (15, 15, 1, 1), "another machine's pattern");
    }
}

/// (this fork) While the song says what plays, PATTERN EDIT's buttons choose only what is edited:
/// nothing is sent, the machine's choice stays. The window stays at its pattern when the song goes
/// on to another, and goes to one that is pressed on the machine.
#[test]
fn the_notes_window_leaves_the_song_its_patterns() {
    for mode in [1, 2] {
        for row in 0..4 {
            let mut h = Harness::new_song();
            h.click_mode(2);
            h.calls(2);
            for (bar, p) in [(0, 1), (1, 10), (2, 1), (3, 10)] {
                h.put(row, bar, p);
            }
            h.key(egui::Key::Escape);
            h.click_mode(mode);
            // back to the first bar
            h.app.panel.press("transport.stop", 0.0);
            h.calls(4);
            h.app.open_notes(row, None, 1);
            h.calls(2);
            let sel = h.app.panel.rows[row].pattern;
            let panel_bank = h.app.panel.rows[row].bank;
            h.take_log();
            let tracks = h.app.link.as_ref().unwrap().loaded_tracks().to_vec();
            let at = Harness::mid(h.app.notes_bank_rect(3).unwrap());
            h.click_at(at);
            let at = Harness::mid(h.app.notes_pattern_rect(5).unwrap());
            h.click_at(at);
            h.calls(2);
            let edited = |h: &Harness| h.app.notes().map(|n| n.pattern);
            assert_eq!(edited(&h), Some(29), "mode {mode}, row {row}");
            assert_eq!(h.app.notes_bank(), Some(3));
            let r = &h.app.panel.rows[row];
            assert_eq!((r.pattern, r.bank), (sel, panel_bank));
            assert_eq!(h.take_log(), [], "nothing is sent");
            // the song goes through its bars, the window stays, also with REC
            for id in ["transport.record", "transport.play"] {
                h.app.panel.press(id, 0.0);
            }
            let mut seen = std::collections::BTreeSet::new();
            for _ in 0..400 {
                h.calls(1);
                seen.insert(h.app.panel.rows[row].pattern);
                assert_eq!(edited(&h), Some(29));
                assert_eq!(h.app.notes_bank(), Some(3));
                if seen.len() > 1 {
                    break;
                }
            }
            assert!(seen.contains(&1) && seen.contains(&10), "{seen:?}");
            // a press in the window while it records
            let at = Harness::mid(h.app.notes_pattern_rect(0).unwrap());
            h.click_at(at);
            h.calls(4);
            assert_eq!(edited(&h), Some(24));
            for id in ["transport.stop", "transport.stop"] {
                h.app.panel.press(id, 0.0);
                h.calls(4);
            }
            let cells = h.engine_cells(row, 4);
            assert_eq!(cells, [1, 10, 1, 10], "mode {mode}, row {row}");
            let now = h.app.link.as_ref().unwrap().loaded_tracks().to_vec();
            assert!(now == tracks, "the song stays as it is");
            // a bank and a pattern pressed on the machine
            h.app.panel.press(&format!("pattern{}.bankC", row + 1), 0.0);
            h.frame(vec![]);
            assert_eq!((edited(&h), h.app.notes_bank()), (Some(24), Some(2)));
            h.app
                .panel
                .press(&format!("pattern{}.pattern4", row + 1), 0.0);
            h.frame(vec![]);
            assert_eq!((edited(&h), h.app.notes_bank()), (Some(19), Some(2)));
        }
    }
}

/// (this fork) The notes' window writes the pattern the cell plays: a press writes a note, a
/// click takes it away, drags draw and move; the panel's 303 shows the same steps, each drag is
/// one step of Undo.
#[test]
fn the_notes_window_writes_the_pattern() {
    let mut h = Harness::with_notes();
    assert_eq!(h.app.panel.rows[0].pattern, 2, "the synth shows it too");
    let steps = h.app.undo.len();
    let p = h.note(3, 17);
    h.click_at(p);
    h.calls(2);
    assert_eq!(h.engine_notes(0, 2)[3], Some(17));
    assert_eq!(h.app.panel.synth[0].edit, 3, "the synth's edit step");
    // a press above it in the same step moves its note
    let p = h.note(3, 20);
    h.click_at(p);
    assert_eq!(h.engine_notes(0, 2)[3], Some(20));
    // a drag draws
    let line: Vec<_> = (4..8).map(|s| h.note(s, 24 - s as u8)).collect();
    h.sweep(&line);
    h.calls(2);
    let notes = h.engine_notes(0, 2);
    assert_eq!(notes[4..8], [Some(20), Some(19), Some(18), Some(17)]);
    assert_eq!(h.app.undo.len(), steps + 3, "a drag is one step");
    // a note moves to another step and back over one
    let (a, b, c) = (h.note(3, 20), h.note(5, 14), h.note(9, 12));
    h.sweep(&[a, b, c]);
    let notes = h.engine_notes(0, 2);
    assert_eq!((notes[3], notes[5], notes[9]), (None, Some(19), Some(12)));
    assert_eq!(h.app.undo.len(), steps + 4);
    // a click takes a note away
    let p = h.note(9, 12);
    h.click_at(p);
    assert_eq!(h.engine_notes(0, 2)[9], None);
    h.app.undo();
    h.calls(2);
    assert_eq!(h.engine_notes(0, 2)[9], Some(12));
    for _ in 0..4 {
        h.app.undo();
    }
    h.calls(2);
    assert_eq!(h.engine_notes(0, 2), [None; 16]);
    // presses on the window are not the panel's under it
    let p = h.note(0, 13);
    h.app.panel.focus = 3;
    h.click_at(p);
    assert_eq!(h.app.panel.focus, 3);
    h.key(egui::Key::Escape);
    assert!(h.app.notes().is_some());
}

/// (this fork) The web app hears a finger's press in the notes' window as the finger comes down
/// (`App::notes_hear_at`; the press itself waits to be a tap, a drag or a long press): a key's
/// note, a note put on an empty place, a drum's name and a hit put. The press given after it is
/// not heard again; a press on a note (it takes hold of it) and a hit taken away are not heard.
#[test]
fn the_notes_window_is_heard_as_the_finger_comes_down() {
    let drain = orb_ui::audition::DRUM_FRAMES.div_ceil(CALL_FRAMES) + 2;
    // lets one call render and tells whether a sound started; then drains it
    let heard = |h: &mut Harness| {
        h.calls(1);
        let on = h.audio.preview_position().is_some();
        h.calls(drain);
        on
    };
    let mut h = Harness::with_notes();
    h.calls(2);
    // a press on an empty place is heard (the desktop's way)
    let p = h.note(2, 15);
    h.click_at(p);
    assert!(heard(&mut h));
    // a key: heard at once, its press then not again
    let key = Harness::mid(h.app.note_key_rect(17).unwrap());
    assert!(h.app.notes_hear_at(key));
    assert!(heard(&mut h));
    h.click_at(key);
    assert!(!heard(&mut h));
    // an empty place: heard at once, the press writes the note unheard
    let p = h.note(3, 17);
    assert!(h.app.notes_hear_at(p));
    assert!(heard(&mut h));
    h.click_at(p);
    assert!(!heard(&mut h));
    h.calls(2);
    assert_eq!(h.engine_notes(0, 2)[3], Some(17));
    // a press on the note takes hold of it: nothing is heard
    assert!(!h.app.notes_hear_at(p));
    assert!(!heard(&mut h));
    assert!(!h.app.heard_early);

    // the 808's window
    let mut h = Harness::new_song();
    h.calls(2);
    h.click_mode(0);
    h.calls(2);
    let r = Harness::center("pattern3.pattern5");
    h.move_to(r);
    for pressed in [true, false] {
        h.frame(vec![Event::PointerButton {
            pos: r,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }
    h.frame(vec![]);
    h.item(Item::PatternEdit);
    h.calls(2);
    let name = Harness::mid(h.app.drum_name_rect(1).unwrap());
    assert!(h.app.notes_hear_at(name));
    assert!(heard(&mut h));
    h.click_at(name);
    assert!(!heard(&mut h));
    let at = Harness::mid(h.app.drum_rect(1, 3).unwrap());
    assert!(h.app.notes_hear_at(at));
    assert!(heard(&mut h));
    h.click_at(at);
    assert!(!heard(&mut h));
    // the hit is there now: a press takes it away, unheard
    assert!(!h.app.notes_hear_at(at));
    assert!(!h.app.heard_early);
}

/// (this fork) The window's DOWN, UP, ACCENT and SLIDE are the synth's; a drag gives them all the
/// first one's value. The end line is the pattern's STEPS, also of a pattern not selected.
#[test]
fn the_notes_windows_parameters_and_end_are_the_synths() {
    let mut h = Harness::with_notes();
    let at = |h: &Harness, s, i| Harness::mid(h.app.note_param_rect(s, i).unwrap());
    let drag: Vec<_> = (2..5).map(|s| at(&h, s, 2)).collect();
    h.sweep(&drag);
    h.calls(2);
    let accents: Vec<_> = (h.app.panel.pattern_303(0).iter())
        .map(|s| s.accent)
        .collect();
    assert_eq!(accents[..6], [false, false, true, true, true, false]);
    let p = h.note(2, 20);
    h.click_at(p);
    let up = at(&h, 2, 1);
    h.click_at(up);
    assert_eq!(h.engine_notes(0, 2)[2], Some(32));
    assert!(h.app.panel.pattern_303(0)[2].up);
    // the synth's own button changes the window's
    h.app.panel.press("tb303_1.up", 0.0);
    h.calls(2);
    assert_eq!(pitch(&h.app.panel.pattern_303(0)[2]), 20);
    // the end
    let steps = h.app.undo.len();
    let (from, to) = (
        Harness::mid(h.app.notes_end_rect().unwrap()),
        at(&h, 11, 0) + Vec2::new(14.0, 0.0),
    );
    h.sweep(&[from, Pos2::new(400.0, to.y), to]);
    h.calls(2);
    assert_eq!(h.app.panel.rows[0].len[2], 12);
    assert_eq!(h.app.panel.display("pattern1.steps"), Some(12));
    assert_eq!(h.app.link.as_ref().unwrap().patterns()[0][98 * 2 + 1], 12);
    assert_eq!(h.app.undo.len(), steps + 1);
    let p = h.note(13, 20);
    h.click_at(p);
    assert_eq!(h.engine_notes(0, 2)[13], None, "after the end no note");
    h.app.undo();
    h.calls(2);
    assert_eq!(h.app.panel.rows[0].len[2], 16);
}

/// (this fork) ZOOM's three ranges, the wheel's octaves after three notches, and SCALE: the
/// GENERATE menu's scale and key, only whose notes have rows.
#[test]
fn the_notes_window_zooms_scrolls_and_keeps_to_the_scale() {
    let mut h = Harness::with_notes();
    let range = |h: &Harness| {
        let r = h.app.notes_rows();
        (r[r.len() - 1], r[0])
    };
    assert_eq!(range(&h), (12, 24));
    let p = h.note(0, 18);
    h.move_to(p);
    let wheel = |h: &mut Harness, n: i32| {
        for _ in 0..n.abs() {
            h.wheel(n.signum() as f32);
        }
    };
    // a notch moves it a key, a fast one (4 lines) too
    for (d, want) in [(1.0, 13), (1.0, 14), (4.0, 15), (-1.0, 14), (-7.0, 13)] {
        h.wheel(d);
        assert_eq!(range(&h), (want, want + 12));
    }
    wheel(&mut h, 30);
    assert_eq!(range(&h), (24, 36), "to the highest, not past it");
    wheel(&mut h, -24);
    assert_eq!(range(&h), (0, 12));
    wheel(&mut h, -1);
    assert_eq!(range(&h), (0, 12), "to the lowest, not past it");
    // a trackpad: a key in 16 points, however they come
    let points = |h: &mut Harness, y: f32| {
        h.frame(vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, y),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        }]);
    };
    for (y, want) in [
        (8.0, 0),
        (8.0, 1),
        (40.0, 3),
        (8.0, 4),
        (-8.0, 4),
        (-72.0, 0),
    ] {
        points(&mut h, y);
        assert_eq!(range(&h).0, want, "{y}");
    }
    wheel(&mut h, 12);
    // ZOOM's arrows: up to 3X, down to 1X, none past the ends
    for (up, want) in [
        (true, (6, 30)),
        (true, (0, 36)),
        (true, (0, 36)),
        (false, (6, 30)),
        (false, (12, 24)),
        (false, (12, 24)),
    ] {
        let p = Harness::mid(h.app.notes_zoom_arrow_rect(up).unwrap());
        h.wait();
        h.click_at(p);
        assert_eq!(range(&h), want, "{up}");
    }
    // between them nothing
    let p = Harness::mid(h.app.notes_zoom_rect().unwrap());
    h.click_at(p);
    assert_eq!(range(&h), (12, 24));
    // 2X: 1X's octave, whichever it is, and half of one above and below it, where there are notes;
    // the rows share the whole height
    let zoom = |h: &mut Harness, name: &str| {
        while ZOOMS[h.app.notes_look.zoom] != name {
            h.app.press_notes_zoom();
        }
        h.frame(vec![]);
    };
    wheel(&mut h, -12);
    for octave in [0, 12, 24] {
        let (grid_top, grid_h) = {
            zoom(&mut h, "1X");
            assert_eq!(range(&h), (octave, octave + 12));
            let y = |p| h.app.note_rect(0, p).unwrap();
            let (top, low) = (y(octave + 12), y(octave));
            (top.1, low.1 + low.3 - top.1)
        };
        zoom(&mut h, "2X");
        let (lo, hi) = (octave as i32 - 6, octave as i32 + 18);
        assert_eq!(range(&h), (lo.max(0) as u8, hi.min(36) as u8));
        let (lo, hi) = (lo.max(0), hi.min(36));
        let rows = (hi - lo + 1) as f32;
        for p in lo..=hi {
            let (_, y, _, hh) = h.app.note_rect(0, p as u8).unwrap();
            assert!((hh - grid_h / rows).abs() < 0.01);
            assert!((y - grid_top - hh * (hi - p) as f32).abs() < 0.01, "{p}");
        }
        // a press on any row writes its note
        let n = h.app.notes().unwrap();
        let (row, pattern) = (n.row, n.pattern as usize);
        for p in lo..=hi {
            let at = h.note(5, p as u8);
            h.click_at(at);
            let step = h.app.panel.synth[row].patterns[pattern][5];
            assert!(!step.rest && pitch(&step) == p as u8, "{p}");
        }
        // the wheel moves its rows a key, as many as there are, to the keyboard's ends
        let (a, b) = (lo as u8, hi as u8);
        if b < 36 {
            wheel(&mut h, 1);
            assert_eq!(range(&h), (a + 1, b + 1));
            wheel(&mut h, -1);
        }
        assert_eq!(range(&h), (a, b));
        wheel(&mut h, 40);
        assert_eq!(range(&h), (36 - (b - a), 36));
        wheel(&mut h, -40);
        assert_eq!(range(&h), (0, b - a));
        // 3X has all of them; 1X is an octave again
        zoom(&mut h, "3X");
        wheel(&mut h, 1);
        assert_eq!(range(&h), (0, 36));
        zoom(&mut h, "1X");
        wheel(&mut h, -40);
        wheel(&mut h, octave as i32 + 12);
        assert_eq!(range(&h), ((octave + 12).min(24), (octave + 24).min(36)));
    }
    wheel(&mut h, -12);
    assert_eq!(range(&h), (12, 24));
    // (the wheel's rest would scroll the list)
    h.wait();
    // All notes without a scale does nothing; SCALE's list is the GENERATE menu's
    let scale = Harness::mid(h.app.notes_scale_rect().unwrap());
    h.click_at(scale);
    assert_eq!(h.app.generate_list(), None);
    assert_eq!(h.app.notes_rows().len(), 13);
    h.click_at(Harness::mid(h.app.notes_field_rect(Field::Scale).unwrap()));
    assert_eq!(h.app.generate_list(), Some((0, Field::Scale)));
    h.frame(vec![]);
    let (x, y, _, _) = h.app.notes_list_rect().unwrap();
    h.click_at(Pos2::new(x + 20.0, y + 14.0 * 1.5));
    let key = Harness::mid(h.app.notes_field_rect(Field::Key).unwrap());
    h.click_at(key);
    h.frame(vec![]);
    let (x, y, _, _) = h.app.notes_list_rect().unwrap();
    h.click_at(Pos2::new(x + 10.0, y + 7.0));
    let c = h.app.scale_keys().get(0);
    assert_eq!((c.scale, c.key), (Some(1), Some(0)), "IONIAN, C");
    assert_eq!(h.app.notes_rows().len(), 13);
    h.click_at(scale);
    assert_eq!(h.app.notes_rows(), [24, 23, 21, 19, 17, 16, 14, 12]);
    // a window opened again shows the notes as the last one was left
    let pattern = h.app.notes().unwrap().pattern;
    h.app.open_notes(0, None, pattern);
    assert_eq!(h.app.notes_rows().len(), 8);
    h.app.close_notes();
    h.app.open_notes(0, None, pattern);
    h.frame(vec![]);
    assert_eq!(h.app.notes_rows(), [24, 23, 21, 19, 17, 16, 14, 12]);
    h.click_at(scale);
    assert_eq!(h.app.notes_rows().len(), 13);
    wheel(&mut h, -40);
    wheel(&mut h, 12);
    assert_eq!(range(&h), (12, 24));
    h.wait();
    h.click_at(scale);
    assert_eq!(h.app.notes_rows(), [24, 23, 21, 19, 17, 16, 14, 12]);
    zoom(&mut h, "2X");
    assert_eq!(
        h.app.notes_rows(),
        [29, 28, 26, 24, 23, 21, 19, 17, 16, 14, 12, 11, 9, 7]
    );
    // a key of the scale at a time, as many rows
    wheel(&mut h, 1);
    assert_eq!(
        h.app.notes_rows(),
        [31, 29, 28, 26, 24, 23, 21, 19, 17, 16, 14, 12, 11, 9]
    );
    wheel(&mut h, 40);
    assert_eq!(
        h.app.notes_rows(),
        [36, 35, 33, 31, 29, 28, 26, 24, 23, 21, 19, 17, 16, 14]
    );
    wheel(&mut h, -40);
    assert_eq!(
        h.app.notes_rows(),
        [23, 21, 19, 17, 16, 14, 12, 11, 9, 7, 5, 4, 2, 0]
    );
    zoom(&mut h, "1X");
    wheel(&mut h, -40);
    assert_eq!(h.app.notes_rows(), [12, 11, 9, 7, 5, 4, 2, 0]);
    for n in 1..=14 {
        wheel(&mut h, 1);
        assert_eq!(h.app.notes_rows().len(), 8, "{n}");
    }
    assert_eq!(range(&h), (24, 36));
    wheel(&mut h, -8);
    assert_eq!(h.app.notes_rows(), [23, 21, 19, 17, 16, 14, 12, 11]);
    // without the scale the octave from its lowest key
    h.click_at(scale);
    assert_eq!(range(&h), (11, 23));
    assert_eq!(h.app.notes_rows().len(), 13);
    // the top moves the window, CLOSE closes it
    let n = h.app.notes().unwrap().at;
    let top = n + Vec2::new(215.0, 12.0);
    h.sweep(&[
        top,
        top + Vec2::new(0.0, -20.0),
        top + Vec2::new(-10.0, -60.0),
    ]);
    let to = h.app.notes().unwrap().at;
    assert!((to - n - Vec2::new(-10.0, -60.0)).length() < 0.01, "{to:?}");
    let p = Harness::mid(h.app.notes_close_rect().unwrap());
    h.click_at(p);
    assert!(h.app.notes().is_none());
}

/// (this fork) A click that is over in one frame (a trackpad's tap) does what a longer one does:
/// one step of an arrow, one press of an LFO's button, the focus of its row. An arrow held
/// repeats as ever.
#[test]
fn a_quick_click_is_a_click() {
    let click = |h: &mut Harness, p: Pos2, tap: bool| {
        h.move_to(p);
        if tap {
            h.tap();
        } else {
            h.down(Modifiers::NONE);
            h.up();
        }
        h.frame(vec![]);
    };
    for tap in [false, true] {
        let mut h = Harness::new_song();
        h.click_mode(1);
        // the arrows that show a number, of every section
        let arrows = [
            ("transport.tempo", 1),
            ("transport.loop_start", 1),
            ("transport.loop_length", 1),
            ("pattern2.steps", -1),
            ("delay.steps", 1),
        ];
        for (id, d) in arrows {
            let name = |d: i32| format!("{id}_{}", if d > 0 { "up" } else { "down" });
            let before = h.app.panel.display(id).unwrap();
            for n in 1..=3 {
                click(&mut h, Harness::center(&name(d)), tap);
                let now = h.app.panel.display(id).unwrap();
                assert_eq!(now, before + n * d, "{id}, tap {tap}");
            }
            click(&mut h, Harness::center(&name(-d)), tap);
            let now = h.app.panel.display(id).unwrap();
            assert_eq!(now, before + 2 * d, "{id} back, tap {tap}");
        }
        // SYN and WF, each with its half
        for k in 0..2 {
            for (p, name) in ["cutoff", "reso", "envmod", "decay", "accent"]
                .iter()
                .enumerate()
            {
                let c = Harness::center(&format!("tb303_{}.{name}_lfo_mode", k + 1));
                for half in [-6.0, 6.0] {
                    let before = h.app.lfo_mode(k, p);
                    click(&mut h, c + Vec2::new(half, 0.0), tap);
                    let now = h.app.lfo_mode(k, p);
                    let (syn, wf) = (now.sync != before.sync, now.shape != before.shape);
                    assert_eq!((syn, wf), (half < 0.0, half > 0.0), "{name}, tap {tap}");
                }
            }
        }
        assert_eq!(h.app.panel.focus, 1);
        // a drum's name chooses it, a step key puts and takes a hit, two taps running too
        let o = layout::TR808_ORIGIN;
        click(&mut h, Pos2::new(o.0 + 6.0 + 29.5 * 2.5, o.1 + 80.0), tap);
        assert_eq!(h.app.panel.inst808, 2, "tap {tap}");
        let o9 = layout::TR909_ORIGIN;
        let key808 = |s: usize| Pos2::new(o.0 + 18.0 + 22.0 * s as f32, o.1 + 100.0);
        let key909 = |s: usize| Pos2::new(o9.0 + 36.5 + 21.0 * s as f32, o9.1 + 100.0);
        for s in [0, 4, 5, 15] {
            for on in [true, false, true] {
                click(&mut h, key808(s), tap);
                assert_eq!(h.app.panel.steps808[2][s], on, "step {s}, tap {tap}");
            }
            let i = h.app.panel.inst909;
            let before = h.app.panel.steps909[i][s];
            click(&mut h, key909(s), tap);
            assert_ne!(h.app.panel.steps909[i][s], before, "step {s}, tap {tap}");
        }
        assert_eq!(h.app.panel.steps808[2].iter().filter(|s| **s).count(), 4);
        // each is a step of Undo
        let was = h.app.undo.len();
        click(&mut h, key808(8), tap);
        assert_eq!(
            (h.app.panel.steps808[2][8], h.app.undo.len()),
            (true, was + 1)
        );
        h.app.undo();
        h.calls(1);
        assert!(!h.app.panel.steps808[2][8], "tap {tap}");
        // a fader jumps to the click
        let fader = h.app.panel.fader("mixer1.level");
        let c = Harness::center("mixer1.level");
        click(&mut h, c + Vec2::new(0.0, 25.0), tap);
        assert_ne!(h.app.panel.fader("mixer1.level"), fader, "tap {tap}");
        // the focus goes to the row
        click(&mut h, Harness::center("pattern4.steps_down"), tap);
        assert_eq!(h.app.panel.focus, 3, "tap {tap}");
    }
    // held: one step at once, the next after 400 ms, then one in 100 ms
    let mut h = Harness::new_song();
    let tempo = |h: &Harness| h.app.panel.display("transport.tempo").unwrap();
    let before = tempo(&h);
    h.move_to(Harness::center("transport.tempo_up"));
    h.down(Modifiers::NONE);
    h.time += 0.3;
    h.frame(vec![]);
    assert_eq!(tempo(&h), before + 1);
    h.time += 0.3;
    h.frame(vec![]);
    let held = tempo(&h);
    assert_eq!(held, before + 3);
    h.up();
    h.frame(vec![]);
    assert_eq!(tempo(&h), held, "the release adds none");
}

/// (this fork) The scale and the key are one choice, the RNDM menu's and the notes' window's: each
/// shows what the other chose, also with clicks that are over in one frame (a trackpad's taps).
#[test]
fn the_scale_is_the_same_in_the_rndm_menu_and_the_notes_window() {
    for (mode, tap) in [(0, false), (1, true), (2, true)] {
        let mut h = Harness::new_song();
        h.click_mode(mode);
        h.calls(2);
        let click = |h: &mut Harness, p: Pos2| {
            h.move_to(p);
            if tap {
                h.tap();
            } else {
                h.down(Modifiers::NONE);
                h.up();
            }
            h.frame(vec![]);
        };
        let chosen = |h: &Harness, k: usize| {
            let c = h.app.scale_keys().get(k);
            (c.scale, c.key)
        };
        let rndm = |k: usize| Harness::center(&format!("tb303_{}.generate", k + 1));
        for k in 0..2 {
            // the second synth's waits for the first's, in both
            assert_eq!(chosen(&h, k), (None, None));
            // chosen in the RNDM menu
            click(&mut h, rndm(k));
            assert_eq!(h.app.generate_open(), Some(k), "mode {mode}");
            for (field, row) in [(Field::Scale, 2), (Field::Key, 0)] {
                let f = Harness::mid(h.app.field_rect(k, field).unwrap());
                click(&mut h, f);
                assert_eq!(h.app.generate_list(), Some((k, field)));
                let (x, y, _, _) = h.app.list_rect(k, field).unwrap();
                click(&mut h, Pos2::new(x + 10.0, y + 14.0 * (row as f32 + 0.5)));
                assert_eq!(h.app.generate_list(), None);
            }
            let first = chosen(&h, k);
            assert!(first.0.is_some() && first.1.is_some(), "{first:?}");
            // the notes' window has it: its keys are lit, all rows there until SCALE ON
            h.app.open_notes(k, None, 0);
            h.frame(vec![]);
            h.frame(vec![]);
            assert_eq!((h.app.generate_open(), chosen(&h, k)), (None, first));
            assert_eq!(h.app.notes_rows().len(), 13);
            let on = Harness::mid(h.app.notes_scale_rect().unwrap());
            click(&mut h, on);
            let mask = h.app.scale_keys().get(k).mask().unwrap();
            let rows = h.app.notes_rows();
            assert!(rows.iter().all(|&q| mask & (1 << (q % 12)) != 0));
            assert!(rows.len() < 13);
            // another scale and key chosen there, in the lists' places as they are
            for field in [Field::Scale, Field::Key] {
                let f = Harness::mid(h.app.notes_field_rect(field).unwrap());
                click(&mut h, f);
                assert_eq!(h.app.generate_list(), Some((k, field)));
                let (x, y, _, hh) = h.app.notes_list_rect().unwrap();
                click(&mut h, Pos2::new(x + 10.0, y + hh - 7.0));
                assert_eq!(h.app.generate_list(), None);
            }
            let second = chosen(&h, k);
            assert!(second.0.is_some() && second.1.is_some(), "{second:?}");
            assert_ne!(second, first);
            click(&mut h, on);
            assert_eq!(h.app.notes_rows().len(), 13);
            // the RNDM menu has it
            let close = Harness::mid(h.app.notes_close_rect().unwrap());
            click(&mut h, close);
            assert!(h.app.notes().is_none());
            click(&mut h, rndm(k));
            assert_eq!((h.app.generate_open(), chosen(&h, k)), (Some(k), second));
            assert!(h.app.row_done(k, 0));
            click(&mut h, rndm(k));
            assert_eq!(h.app.generate_open(), None);
        }
    }
}

/// (this fork) A pattern button's menu copies, cuts and pastes drum patterns that are not
/// selected, as the engine has them; Undo takes it back. In the song mode PATTERN EDIT opens the
/// pattern and selects nothing.
#[test]
fn a_pattern_buttons_menu_takes_patterns_not_selected() {
    let mut h = Harness::new_song();
    h.calls(2);
    for (r, put) in [(2, 1u8), (3, 3)] {
        for p in 0..2u8 {
            let at = |h: &Harness, p: u8| {
                let b = &h.app.link.as_ref().unwrap().patterns()[r];
                b[194 * p as usize..][..194].to_vec()
            };
            let from = 10 + p;
            h.app.panel.events.push(orb_ui::model::Event::PatternByte {
                row: r,
                pattern: from,
                at: 2 + 12 * 4 + 5,
                value: put,
            });
            h.calls(2);
            let was = at(&h, from);
            assert_eq!(was[2 + 12 * 4 + 5], put);
            h.app.pattern_copy_at(r, from, true);
            h.calls(2);
            assert!(at(&h, from)[2..].iter().all(|&b| b == 0));
            h.app.pattern_paste_at(r, from + 8, None);
            h.calls(2);
            assert_eq!(at(&h, from + 8), was);
        }
    }
    h.click_mode(1);
    h.calls(2);
    let sel = h.app.panel.rows[0].pattern;
    let id = format!("pattern1.pattern{}", sel % 8 + 2);
    let pos = Harness::center(&id);
    h.move_to(pos);
    for pressed in [true, false] {
        h.frame(vec![Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }
    h.frame(vec![]);
    let steps = h.app.undo.len();
    h.item(Item::PatternEdit);
    h.calls(2);
    let n = h.app.notes().map(|n| n.pattern).unwrap();
    assert_eq!(n, sel + 1);
    assert_eq!(h.app.panel.rows[0].pattern, sel);
    let p = h.note(2, 15);
    h.click_at(p);
    h.calls(2);
    assert_eq!(h.engine_notes(0, n)[2], Some(15));
    assert_eq!(h.app.undo.len(), steps + 1);
    h.app.undo();
    h.calls(2);
    assert_eq!(h.engine_notes(0, n)[2], None);
}

/// (this fork) PATTERN EDIT of the drum machines: hits, accents, flams and the length go into the
/// pattern the window is of, as the engine has it; one drag is one step of Undo.
#[test]
fn the_drum_machines_notes_window_writes_the_pattern() {
    for row in [2, 3] {
        let mut h = Harness::new_song();
        h.calls(2);
        h.click_mode(0);
        h.calls(2);
        let byte = |h: &Harness, inst: usize, step: usize| {
            let b = &h.app.link.as_ref().unwrap().patterns()[row];
            b[194 * 4 + 2 + 12 * step + inst]
        };
        let r = Harness::center(&format!("pattern{}.pattern5", row + 1));
        h.move_to(r);
        for pressed in [true, false] {
            h.frame(vec![Event::PointerButton {
                pos: r,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        h.frame(vec![]);
        h.item(Item::PatternEdit);
        h.calls(2);
        assert_eq!(h.app.notes().map(|n| (n.row, n.pattern)), Some((row, 4)));
        let hit = |h: &Harness, inst: usize, step: usize| {
            Harness::mid(h.app.drum_rect(inst, step).unwrap())
        };
        // a click: a hit, and its sound is the chosen one
        let at = hit(&h, 7, 3);
        h.click_at(at);
        h.calls(2);
        assert_eq!(byte(&h, 7, 3), 1);
        let chosen = |h: &Harness| [h.app.panel.inst808, h.app.panel.inst909][row - 2];
        assert_eq!(chosen(&h), 7);
        // the panel's own step buttons show it
        if row == 2 {
            assert!(h.app.panel.steps808[7][3]);
        } else {
            assert_eq!(h.app.panel.steps909[7][3], 1);
        }
        // again: none on the 808, a strong one and then none on the 909
        h.wait();
        h.click_at(at);
        h.calls(2);
        if row == 3 {
            assert_eq!(byte(&h, 7, 3), 2);
            h.wait();
            h.click_at(at);
            h.calls(2);
        }
        assert_eq!(byte(&h, 7, 3), 0);
        // a drag: the same on all, one step of Undo
        let steps = h.app.undo.len();
        let places: Vec<Pos2> = (4..8).map(|s| hit(&h, 2, s)).collect();
        h.sweep(&places);
        h.calls(2);
        assert_eq!((4..8).map(|s| byte(&h, 2, s)).collect::<Vec<_>>(), [1; 4]);
        assert_eq!(h.app.undo.len(), steps + 1);
        h.app.undo();
        h.calls(2);
        assert_eq!((4..8).map(|s| byte(&h, 2, s)).collect::<Vec<_>>(), [0; 4]);
        // ACCENT
        let accent = Harness::mid(h.app.drum_param_rect(2, 0).unwrap());
        h.click_at(accent);
        h.calls(2);
        assert_eq!(byte(&h, 0, 2), row as u8 - 1);
        h.wait();
        h.click_at(accent);
        h.calls(2);
        assert_eq!(byte(&h, 0, 2), 0);
        // a name chooses its sound
        let name = Harness::mid(h.app.drum_name_rect(4).unwrap());
        h.click_at(name);
        assert_eq!(chosen(&h), 4);
        if row == 3 {
            // FLAM of the chosen sound; the hi-hats take each other away
            let flam = Harness::mid(h.app.drum_param_rect(6, 1).unwrap());
            h.click_at(flam);
            h.calls(2);
            assert_eq!(byte(&h, 4, 6), 3);
            h.wait();
            h.click_at(flam);
            h.calls(2);
            assert_eq!(byte(&h, 4, 6), 1);
            for (inst, other) in [(8, 9), (9, 8)] {
                let at = hit(&h, inst, 0);
                h.click_at(at);
                h.calls(2);
                assert_eq!((byte(&h, inst, 0), byte(&h, other, 0)), (1, 0));
            }
        }
        // the end line: eight steps; the ones after it take no press
        let end = Harness::mid(h.app.notes_end_rect().unwrap());
        let to = hit(&h, 5, 8);
        let to = Pos2::new(to.x - 13.0, end.y);
        h.sweep(&[end, to]);
        h.calls(2);
        assert_eq!(h.app.panel.rows[row].len[4], 8);
        let at = hit(&h, 5, 10);
        h.click_at(at);
        h.calls(2);
        assert_eq!(byte(&h, 5, 10), 0);
        // Escape does not close it
        h.key(egui::Key::Escape);
        assert!(h.app.notes().is_some());
    }
}

/// (this fork) PATTERN EDIT of the drum machines: a step's own effects. The rows are the slots'
/// effects, for the chosen sound; a click gives the step its own, a drag all of them the same, a
/// right click takes it away; it goes with the hit. It is heard as the FLIP face's lamp.
#[test]
fn a_step_of_a_drum_machine_has_its_own_effects() {
    use orb_engine::step_own::lamp;
    for row in [2, 3] {
        let window = || {
            let mut h = Harness::new_song();
            h.calls(2);
            h.click_mode(0);
            h.calls(2);
            let sel = h.app.panel.rows[row].pattern;
            h.app.open_notes(row, None, sel);
            h.frame(vec![]);
            let at = Harness::mid(h.app.drum_rect(2, 0).unwrap());
            h.click_at(at);
            h.wait();
            (h, sel)
        };
        let first = orb_ui::drum_notes::PARAMS[row - 2].len();
        let place = |h: &Harness, step: usize, slot: usize| {
            Harness::mid(h.app.drum_param_rect(step, first + slot).unwrap())
        };
        let (mut h, sel) = window();
        assert_eq!(h.app.panel.slot_name(0), "DELAY");
        assert_eq!(h.app.panel.slot_name(1), "DIST");
        let own = |h: &Harness, step: usize, slot: usize| {
            lamp(h.app.panel.step_own(row, sel, step, 2), slot)
        };
        // the panel's lamps are on: a click is the step's own off, then as the lamp
        let dev_of = [Device::Tr808, Device::Tr909][row - 2];
        let at = place(&h, 0, 1);
        let steps = h.app.undo.len();
        h.take_log();
        h.click_at(at);
        assert_eq!((own(&h, 0, 1), own(&h, 0, 0)), (Some(false), None));
        let log = h.take_log();
        assert!(log.contains(&dev(dev_of, 250, &[sel, 0, 2, 16, 0])));
        assert_eq!(h.app.undo.len(), steps + 1);
        h.wait();
        h.click_at(at);
        assert_eq!(own(&h, 0, 1), None);
        // a right click is as the lamp too
        h.wait();
        h.click_at(at);
        h.secondary_at(at);
        assert_eq!(own(&h, 0, 1), None);
        h.app.undo();
        h.calls(2);
        assert_eq!(own(&h, 0, 1), Some(false));
        // a press on the FLIP face's lamp is for every step, of that sound and that slot
        let lit = |h: &Harness, slot: usize| -> Vec<bool> {
            (0..16)
                .map(|s| h.app.drum_lamp((row, sel), 2, s, slot))
                .collect()
        };
        h.wait();
        let other = place(&h, 3, 0);
        h.click_at(other);
        let fx = format!("{}.fx2_1", ["tr808f", "tr909f"][row - 2]);
        let steps = h.app.undo.len();
        for on in [false, true] {
            // a step that goes the lamp's way and one that does not
            h.app.panel.press(&fx, 0.0);
            assert_eq!(lit(&h, 1), [on; 16]);
            assert_eq!(own(&h, 3, 0), Some(false));
            let at = place(&h, 5, 1);
            h.wait();
            h.click_at(at);
            assert_eq!(lit(&h, 1).iter().filter(|&&l| l == on).count(), 15);
        }
        h.app.panel.press(&fx, 0.0);
        h.app.panel.press(&fx, 0.0);
        assert_eq!(lit(&h, 1), [true; 16]);
        assert!(h.app.undo.len() > steps);
        // a double click: every step as the first click left that one
        for on in [false, true] {
            let at = place(&h, 7, 0);
            h.wait();
            let steps = h.app.undo.len();
            h.click_at(at);
            h.click_at(at);
            let want = on == (lit(&h, 0)[7]);
            assert!(want, "{on}");
            assert_eq!(lit(&h, 0), [on; 16]);
            assert_eq!(lit(&h, 1), [true; 16]);
            h.calls(2);
            assert!(h.app.undo.len() - steps <= 2);
        }
        // a drag: every step the first one's; only the chosen sound's, only that slot's
        let row_of: Vec<Pos2> = (4..8).map(|s| place(&h, s, 3)).collect();
        h.wait();
        h.sweep(&row_of);
        for s in 4..8 {
            assert_eq!(own(&h, s, 3), Some(false));
            assert_eq!(h.app.panel.step_own(row, sel, s, 2).count_ones(), 1);
            assert_eq!(h.app.panel.step_own(row, sel, s, 1), 0);
        }
        // however fast
        let ends = [place(&h, 8, 0), place(&h, 15, 0)];
        h.wait();
        h.sweep(&ends);
        for s in 8..16 {
            assert_eq!(own(&h, s, 0), Some(false), "{s}");
        }
        // a step keeps its effects without its hit, in the window and by the panel's step button
        assert_eq!(own(&h, 0, 1), None);
        let at = place(&h, 0, 1);
        h.wait();
        h.click_at(at);
        let hit = Harness::mid(h.app.drum_rect(2, 0).unwrap());
        let off = if row == 2 { 1 } else { 2 };
        for _ in 0..off {
            h.wait();
            h.click_at(hit);
        }
        h.calls(2);
        assert_eq!(own(&h, 0, 1), Some(false));
        for on in [true, false] {
            if row == 2 {
                h.app.panel.set_step808(5, on);
            } else {
                h.app.panel.set_step909(5, u8::from(on));
            }
            h.frame(vec![]);
            assert_eq!(own(&h, 5, 3), Some(false));
        }
        // the sound as the FLIP face's lamp has it
        let heard = |h: &mut Harness| {
            h.calls(140);
            h.click("transport.play");
            h.calls(20)
        };
        let sound = |own: bool, lamp_off: bool| {
            let (mut h, sel) = window();
            let send = format!("mixer{}.dist", row + 1);
            for (id, v) in [("dist.amount", 127), ("dist.shape", 127), (&*send, 127)] {
                h.app.panel.set_knob(id, v);
            }
            if own {
                let at = place(&h, 0, 1);
                h.click_at(at);
            }
            if lamp_off {
                let id = format!("{}.fx2_1", ["tr808f", "tr909f"][row - 2]);
                h.app.panel.press(&id, 0.0);
            }
            // as each has it: the panel's lamp or the step's own, off
            assert_eq!(h.app.drum_lamp((row, sel), 2, 0, 1), !own && !lamp_off);
            heard(&mut h)
        };
        let (wet, by_panel) = (sound(false, false), sound(false, true));
        assert!(wet != by_panel);
        assert!(sound(true, false) == by_panel);
    }
}

/// (this fork) PATTERN EDIT of a drum machine: a pan knob for each step of the chosen sound. One
/// that follows the panel shows the FLIP face's pan; a drag gives the step its own, a double click
/// the middle, a right click takes it away; it is heard.
#[test]
fn a_step_of_a_drum_machine_has_its_own_pan() {
    use orb_engine::step_own::pan;
    for row in [2, 3] {
        let window = || {
            let mut h = Harness::new_song();
            h.calls(2);
            h.click_mode(0);
            h.calls(2);
            let sel = h.app.panel.rows[row].pattern;
            h.app.open_notes(row, None, sel);
            h.frame(vec![]);
            let at = Harness::mid(h.app.drum_rect(2, 0).unwrap());
            h.click_at(at);
            h.wait();
            (h, sel)
        };
        let (mut h, sel) = window();
        let own = |h: &Harness, step: usize| pan(h.app.panel.step_own(row, sel, step, 2));
        let knob = |h: &Harness, step: usize| Harness::mid(h.app.drum_pan_rect(step).unwrap());
        // following the panel: as the FLIP face's pan, and with it
        let id = format!("{}.pan2", ["tr808f", "tr909f"][row - 2]);
        for v in [10, 100] {
            h.app.panel.set_knob(&id, v);
            let want = h.app.panel.voice_mix(row - 2).pan[2];
            assert_eq!(h.app.drum_pan((row, sel), 2, 3), (want, false));
        }
        let panel = h.app.panel.voice_mix(row - 2).pan[2];
        // a click alone gives nothing
        let at = knob(&h, 3);
        h.click_at(at);
        assert_eq!(own(&h, 3), None);
        // a drag up turns it right, down left; that step's alone, one undo step
        let steps = h.app.undo.len();
        h.wait();
        h.sweep(&[at, at - Vec2::new(0.0, 4.0), at - Vec2::new(0.0, 8.0)]);
        let right = own(&h, 3).unwrap();
        assert!(right > panel, "{right} {panel}");
        assert_eq!(h.app.drum_pan((row, sel), 2, 3), (right, true));
        assert_eq!(own(&h, 2), None);
        assert_eq!(h.app.panel.step_own(row, sel, 3, 1), 0);
        assert_eq!(h.app.undo.len(), steps + 1);
        h.wait();
        h.sweep(&[at, at + Vec2::new(0.0, 200.0)]);
        assert_eq!(own(&h, 3), Some(0));
        // a right click follows the panel again
        h.wait();
        h.secondary_at(at);
        assert_eq!(own(&h, 3), None);
        assert!(!h.app.drum_pan((row, sel), 2, 3).1);
        h.app.undo();
        h.calls(2);
        assert_eq!(own(&h, 3), Some(0));
        // a double click: the middle, its own; the one after it is a click again
        let steps = h.app.undo.len();
        h.wait();
        h.click_at(at);
        h.click_at(at);
        assert_eq!(own(&h, 3), Some(64));
        assert_eq!(h.app.drum_pan((row, sel), 2, 3), (64, true));
        assert_eq!(h.app.undo.len(), steps + 1);
        h.wait();
        h.sweep(&[at, at + Vec2::new(0.0, 200.0)]);
        h.click_at(at);
        assert_eq!(own(&h, 3), Some(0));
        // heard: the first hit hard left or right is not as the panel's
        let sound = |to: Option<f32>| {
            let (mut h, _) = window();
            if let Some(dy) = to {
                let at = Harness::mid(h.app.drum_pan_rect(0).unwrap());
                h.sweep(&[at, at + Vec2::new(0.0, dy)]);
            }
            h.calls(140);
            h.click("transport.play");
            h.calls(20)
        };
        let by_panel = sound(None);
        let (left, right) = (sound(Some(200.0)), sound(Some(-200.0)));
        assert!(left != by_panel && right != by_panel && left != right);
    }
}

/// (this fork) While the pattern plays, a FLIP face's pan knob shows the pan of the sound's hit
/// heard last, its own (PATTERN EDIT's); still, or a hit without one, the knob's own.
#[test]
fn the_flip_pan_knobs_follow_the_steps_pans() {
    for row in [2, 3] {
        let mut h = Harness::new_song();
        h.calls(2);
        h.click_mode(0);
        h.calls(2);
        let sel = h.app.panel.rows[row].pattern;
        h.app.open_notes(row, None, sel);
        h.frame(vec![]);
        h.click_at(Harness::mid(h.app.drum_rect(2, 0).unwrap()));
        h.wait();
        let at = Harness::mid(h.app.drum_pan_rect(0).unwrap());
        h.sweep(&[at, at + Vec2::new(0.0, 200.0)]);
        assert_eq!(h.app.drum_pan((row, sel), 2, 0), (0, true));
        assert_eq!(h.app.flip_pan_heard(row, 2), None, "still");
        h.click("transport.play");
        let mut seen = false;
        for _ in 0..60 {
            h.calls(2);
            seen |= h.app.flip_pan_heard(row, 2) == Some(0);
        }
        assert!(seen);
        // a sound with no pans of its own: the knob's
        assert_eq!(h.app.flip_pan_heard(row, 1), None);
    }
}

/// (this fork, `SVG FILES/ARRANGER/1`) The rhythm edit's R buttons: the chosen sound's pans
/// (hard left or right about half the time) or an effect's lamps at random, one undo step each,
/// lit only while held; more than two effects at a step are seldom.
#[test]
fn the_drum_r_buttons_roll_a_row() {
    use orb_engine::step_own::{lamp, pan};
    for row in [2, 3] {
        let mut h = Harness::new_song();
        h.calls(2);
        h.click_mode(0);
        h.calls(2);
        let sel = h.app.panel.rows[row].pattern;
        h.app.open_notes(row, None, sel);
        h.frame(vec![]);
        h.click_at(Harness::mid(h.app.drum_rect(2, 0).unwrap()));
        h.wait();
        let len = h.app.panel.rows[row].len[sel as usize % 32].clamp(1, 16) as usize;
        let own = |h: &Harness, s: usize| h.app.panel.step_own(row, sel, s, 2);
        let dice = |h: &Harness, which: usize| Harness::mid(h.app.drum_dice_rect(which).unwrap());
        // the pans: some the step's own, none far out; held, lit; one undo step
        assert!((0..len).all(|s| pan(own(&h, s)).is_none()));
        let steps = h.app.undo.len();
        h.move_to(dice(&h, 0));
        assert!(!h.app.drum_dice_lit(0));
        h.down(Modifiers::NONE);
        assert!(h.app.drum_dice_lit(0) && !h.app.drum_dice_lit(1));
        h.up();
        assert!(!h.app.drum_dice_lit(0));
        assert_eq!(h.app.undo.len(), steps + 1);
        let pans: Vec<_> = (0..len).filter_map(|s| pan(own(&h, s))).collect();
        assert!(!pans.is_empty());
        // the other sounds keep theirs
        assert!((0..16).all(|s| h.app.panel.step_own(row, sel, s, 3) == 0));
        h.app.undo();
        h.calls(2);
        assert!((0..len).all(|s| pan(own(&h, s)).is_none()));
        // hard left or right about half the time
        let (mut hard, mut all) = (0, 0);
        for _ in 0..40 {
            h.click_at(dice(&h, 0));
            for s in 0..len {
                hard += usize::from(matches!(pan(own(&h, s)), Some(0 | 127)));
                all += 1;
            }
        }
        let share = hard as f64 / all as f64;
        assert!((0.35..0.55).contains(&share), "{share}");
        // the effects, rolled again and again
        let (mut lit, mut crowded, mut all) = (0, 0, 0);
        for _ in 0..40 {
            for which in 1..=4 {
                h.click_at(dice(&h, which));
            }
            for s in 0..len {
                let on = (0..4)
                    .filter(|&slot| h.app.drum_lamp((row, sel), 2, s, slot))
                    .count();
                lit += on;
                crowded += usize::from(on > 2);
                all += 1;
            }
        }
        let share = lit as f64 / (4 * all) as f64;
        assert!((0.1..0.4).contains(&share), "{share}");
        assert!((crowded as f64) < 0.12 * all as f64, "{crowded} of {all}");
        // what R gives is the step's own (unless as the panel's)
        let s = (0..len)
            .find(|&s| h.app.drum_lamp((row, sel), 2, s, 0))
            .unwrap();
        assert!(lamp(own(&h, s), 0).is_some() || h.app.panel.fx_lamp(row - 2, 2, 0));
    }
}

/// (this fork) The FLIP faces' effects lamps show what the pattern's steps have: lit, pale, not
/// lit; a press on one sets every step; while the pattern plays, as the last hit heard.
#[test]
fn the_flip_lamps_show_what_the_steps_have() {
    for row in [2, 3] {
        let mut h = Harness::new_song();
        h.calls(2);
        h.click_mode(0);
        h.calls(2);
        let sel = h.app.panel.rows[row].pattern;
        let dev = ["tr808", "tr909"][row - 2];
        h.click(&format!("{dev}.flip"));
        h.wait();
        let first = orb_ui::drum_notes::PARAMS[row - 2].len();
        let open = |h: &mut Harness, p: u8| {
            h.app.open_notes(row, None, p);
            h.frame(vec![]);
        };
        let param = |h: &mut Harness, step: usize, twice: bool| {
            h.wait();
            let at = Harness::mid(h.app.drum_param_rect(step, first + 1).unwrap());
            h.click_at(at);
            if twice {
                h.click_at(at);
            }
        };
        open(&mut h, sel);
        // SD on the steps 0 and 8
        for s in [0, 8] {
            let at = Harness::mid(h.app.drum_rect(2, s).unwrap());
            h.wait();
            h.click_at(at);
        }
        let lit = |h: &Harness| h.app.fx_lit(row, 2, 1);
        assert_eq!(lit(&h), Some(true));
        // steps without a hit say nothing
        param(&mut h, 3, false);
        assert_eq!(lit(&h), Some(true));
        param(&mut h, 8, false);
        assert_eq!(lit(&h), None);
        param(&mut h, 0, false);
        assert_eq!(lit(&h), Some(false));
        // the other sounds, the other slots
        assert_eq!(h.app.fx_lit(row, 2, 0), Some(true));
        assert_eq!(h.app.fx_lit(row, 3, 1), Some(true));
        // a double click in the window: all
        param(&mut h, 5, true);
        assert_eq!(lit(&h), Some(false));
        param(&mut h, 5, true);
        assert_eq!(lit(&h), Some(true));
        param(&mut h, 5, true);
        assert_eq!(lit(&h), Some(false));
        // another pattern's window: that one's steps
        h.app.panel.choose_pattern(row, sel + 1);
        open(&mut h, sel + 1);
        assert_eq!(lit(&h), Some(true));
        h.app.close_notes();
        h.app.panel.choose_pattern(row, sel);
        h.calls(2);
        assert_eq!(lit(&h), Some(false));
        // a press on the lamp, which is not lit, lights it for every step
        let fx = format!("{dev}f.fx2_1");
        let all = |h: &Harness| -> Vec<bool> {
            (0..16)
                .map(|s| h.app.drum_lamp((row, sel), 2, s, 1))
                .collect()
        };
        h.wait();
        h.click(&fx);
        assert_eq!((lit(&h), all(&h)), (Some(true), vec![true; 16]));
        h.calls(2);
        h.app.undo();
        h.calls(2);
        assert_eq!((lit(&h), all(&h)), (Some(false), vec![false; 16]));
        h.app.redo();
        h.calls(2);
        h.wait();
        h.click(&fx);
        assert_eq!((lit(&h), all(&h)), (Some(false), vec![false; 16]));
        // a pale one too
        open(&mut h, sel);
        param(&mut h, 8, false);
        h.app.close_notes();
        assert_eq!(lit(&h), None);
        // while it plays: the last hit's
        let now = |h: &mut Harness, s: Option<usize>| {
            h.app.panel.transport.playing = s.is_some();
            h.app.panel.playing_step808 = s;
            h.app.panel.playing_step909 = s;
        };
        for (s, on) in [(0, false), (7, false), (8, true), (15, true)] {
            now(&mut h, Some(s));
            assert_eq!(lit(&h), Some(on), "{s}");
        }
        now(&mut h, None);
        assert_eq!(lit(&h), None);
        h.wait();
        h.click(&fx);
        assert_eq!((lit(&h), all(&h)), (Some(true), vec![true; 16]));
        // a double click: every sound
        h.wait();
        h.click(&fx);
        h.click(&fx);
        for inst in 1..12 {
            assert_eq!(h.app.fx_lit(row, inst, 1), Some(false), "{inst}");
        }
    }
}

/// (this fork) What a step has of its own with COPY, CUT and PASTE, as text too, and with Undo and
/// Redo, on the pattern that is selected and on one that is not.
#[test]
fn a_steps_own_goes_with_its_pattern() {
    use orb_ui::pattern_clip::PatternClip;
    for row in [2, 3] {
        let mut h = Harness::new_song();
        h.calls(2);
        h.click_mode(0);
        h.calls(2);
        let sel = h.app.panel.rows[row].pattern;
        h.app.open_notes(row, None, sel);
        h.frame(vec![]);
        // hits of LT, two with effects of their own
        let hits: Vec<Pos2> = (0..8)
            .map(|s| Harness::mid(h.app.drum_rect(3, s).unwrap()))
            .collect();
        h.sweep(&hits);
        let first = orb_ui::drum_notes::PARAMS[row - 2].len();
        for (step, slot) in [(1, 0), (6, 3)] {
            h.wait();
            let at = Harness::mid(h.app.drum_param_rect(step, first + slot).unwrap());
            h.click_at(at);
        }
        h.calls(2);
        let own = h.app.panel.pattern_own(row, sel);
        assert_eq!(own.len(), 192);
        assert!(own[12 + 3] & !3 != 0 && own[6 * 12 + 3] & !3 != 0);
        let engine = |h: &mut Harness, p: u8| {
            // what the last frame sent
            h.calls(1);
            let all = h.audio.current_mut().frame.devices.channels[row].step_own_mut();
            let own = all.unwrap()[192 * p as usize..][..192].to_vec();
            if own.iter().all(|&v| v == 0) {
                Vec::new()
            } else {
                own
            }
        };
        assert_eq!(engine(&mut h, sel), own);
        // (the window covers some of the machine's pattern buttons)
        h.app.close_notes();
        // a copy into a pattern that is not selected, the hits and all
        let bytes = |h: &Harness, p: u8| {
            let b = &h.app.link.as_ref().unwrap().patterns()[row];
            b[194 * p as usize..][..194].to_vec()
        };
        let (was, other) = (bytes(&h, sel), sel + 1);
        // through the menu of the pattern's button
        let menu = |h: &mut Harness, p: u8, item: Item| {
            h.wait();
            h.right_press(&format!("pattern{}.pattern{}", row + 1, p % 8 + 1));
            h.item(item);
            h.calls(2);
        };
        menu(&mut h, sel, Item::Copy);
        let text = h.app.copied_pattern().unwrap().to_text();
        menu(&mut h, other, Item::Paste);
        h.calls(2);
        assert_eq!(bytes(&h, other), was);
        assert_eq!(engine(&mut h, other), own);
        // from there, CUT, into a third one; Undo and Redo of each
        h.wait();
        menu(&mut h, other, Item::Cut);
        h.calls(2);
        assert!(engine(&mut h, other).is_empty());
        h.app.undo();
        h.calls(2);
        assert_eq!(
            (engine(&mut h, other), bytes(&h, other)),
            (own.clone(), was.clone())
        );
        h.app.redo();
        h.calls(2);
        assert!(engine(&mut h, other).is_empty());
        assert!(bytes(&h, other)[2..].iter().all(|&b| b == 0));
        h.wait();
        menu(&mut h, sel + 2, Item::Paste);
        h.calls(2);
        assert_eq!(
            (engine(&mut h, sel + 2), bytes(&h, sel + 2)),
            (own.clone(), was.clone())
        );
        // as text, and what it was pasted over goes
        h.app.panel.put_step_own(row, 30, 15, 11, 4);
        h.calls(2);
        let clip = PatternClip::from_text(&text).unwrap();
        assert_eq!(clip.own, own);
        h.app.pattern_paste_at(row, 30, Some(clip));
        h.calls(2);
        assert_eq!(
            (engine(&mut h, 30), bytes(&h, 30)),
            (own.clone(), was.clone())
        );
        // CUT of the selected one; Undo
        h.wait();
        menu(&mut h, sel, Item::Cut);
        h.calls(2);
        assert!(engine(&mut h, sel).is_empty());
        h.app.undo();
        h.calls(2);
        assert_eq!(
            (engine(&mut h, sel), bytes(&h, sel)),
            (own.clone(), was.clone())
        );
        // the hit away and back: the step's effects stay, what an 808's hit sounds as goes
        h.app.open_notes(row, None, sel);
        h.frame(vec![]);
        let at = hits[6];
        for _ in 0..[1, 2][row - 2] {
            h.wait();
            h.click_at(at);
        }
        h.calls(2);
        let lamps = orb_engine::step_own::lamps_of(own[6 * 12 + 3]);
        assert_eq!(h.app.panel.step_own(row, sel, 6, 3), lamps);
        h.app.undo();
        h.calls(2);
        assert_eq!(engine(&mut h, sel), own);
    }
}

/// (this fork) PATTERN EDIT: only CLOSE closes the window; a click beside it does what it does
/// there, Escape does nothing to it.
#[test]
fn only_close_closes_the_notes_window() {
    for row in 0..4 {
        let mut h = Harness::new_song();
        h.calls(2);
        h.click_mode(0);
        h.calls(2);
        h.right_press(&format!("pattern{}.pattern2", row + 1));
        h.item(Item::PatternEdit);
        h.calls(2);
        assert_eq!(h.app.notes().map(|n| (n.row, n.pattern)), Some((row, 1)));
        let end = Harness::mid(h.app.notes_end_rect().unwrap());
        // inside
        let top = Pos2::new(end.x - 300.0, h.app.notes().unwrap().at.y + 10.0);
        h.click_at(top);
        h.wait();
        assert!(h.app.notes().is_some());
        // a drag out of it
        h.sweep(&[end, Pos2::new(end.x - 300.0, 5.0)]);
        h.calls(2);
        assert!(h.app.notes().is_some());
        // a right click on another pattern's button: its menu
        h.right_press(&format!("pattern{}.pattern5", row + 1));
        assert!(h.app.notes().is_some());
        h.item(Item::PatternEdit);
        h.calls(2);
        assert_eq!(h.app.notes().map(|n| (n.row, n.pattern)), Some((row, 4)));
        // PLAY, and Escape
        assert!(!h.app.panel.transport.playing);
        h.click("transport.play");
        assert!(h.app.notes().is_some());
        assert!(h.app.panel.transport.playing);
        h.key(egui::Key::Escape);
        assert!(h.app.notes().is_some());
        // CLOSE
        h.click_at(Harness::mid(h.app.notes_close_rect().unwrap()));
        h.frame(vec![]);
        assert!(h.app.notes().is_none());
    }
}

/// (this fork) PATTERN EDIT of a drum pattern that is not the selected one, from the arranger and
/// in the song mode: only that pattern changes.
#[test]
fn the_drum_machines_notes_window_writes_a_pattern_not_selected() {
    for row in [2, 3] {
        let mut h = Harness::new_song();
        h.calls(2);
        h.click_mode(1);
        h.calls(2);
        let sel = h.app.panel.rows[row].pattern;
        let other = (sel + 3) % 8;
        let all = |h: &Harness| h.app.link.as_ref().unwrap().patterns()[row].clone();
        let pos = Harness::center(&format!("pattern{}.pattern{}", row + 1, other + 1));
        h.move_to(pos);
        for pressed in [true, false] {
            h.frame(vec![Event::PointerButton {
                pos,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        h.frame(vec![]);
        h.item(Item::PatternEdit);
        h.calls(2);
        assert_eq!(h.app.panel.rows[row].pattern, sel);
        let before = all(&h);
        let at = Harness::mid(h.app.drum_rect(1, 0).unwrap());
        h.click_at(at);
        h.calls(2);
        let mut want = before;
        want[194 * other as usize + 3] = 1;
        assert_eq!(all(&h), want);
        // from a cell of the arranger
        h.key(egui::Key::Escape);
        h.click_mode(2);
        h.calls(2);
        h.put(row, 1, 2);
        h.calls(2);
        h.right_click(row, 1);
        h.item(Item::PatternEdit);
        assert_eq!(h.app.notes().map(|n| (n.row, n.pattern)), Some((row, 2)));
    }
}

/// (this fork) PATTERN EDIT of the 808: a hit has the sound of the name chosen at the left, LT or
/// LC. It is heard as the one the panel's switch gives; a right click lets it follow the switch,
/// Undo, CUT and PASTE keep it with the pattern.
#[test]
fn a_step_of_the_808_has_its_own_alternate_sound() {
    fn put_switch(h: &mut Harness, to: u8) {
        for id in [3, 7].map(|i| format!("tr808.slot{i}_switch")) {
            for v in [0, 1] {
                if h.app.panel.switch_position(&id) != to {
                    h.app.panel.set_switch(&id, v);
                }
            }
            assert_eq!(h.app.panel.switch_position(&id), to);
        }
    }
    fn secondary(h: &mut Harness, pos: Pos2) {
        h.move_to(pos);
        for pressed in [true, false] {
            h.frame(vec![Event::PointerButton {
                pos,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
    }
    let hit =
        |h: &Harness, inst: usize, step: usize| Harness::mid(h.app.drum_rect(inst, step).unwrap());
    let half = |h: &Harness, inst: usize, alternate: bool| {
        Harness::mid(h.app.drum_half_rect(inst, alternate).unwrap())
    };
    let window = || {
        let mut h = Harness::new_song();
        h.calls(2);
        h.click_mode(0);
        h.calls(2);
        let sel = h.app.panel.rows[2].pattern;
        // LT, not LC (a new song's)
        put_switch(&mut h, 1);
        h.app.open_notes(2, None, sel);
        h.frame(vec![]);
        (h, sel)
    };
    let heard = |h: &mut Harness| {
        h.calls(140);
        h.click("transport.play");
        h.calls(20)
    };
    // the panel's LT, its LC, a step's own LT and LC on the other one
    let by_panel: Vec<_> = [1, 0]
        .into_iter()
        .map(|to| {
            let (mut h, _) = window();
            h.app.panel.select_instrument(true, 3);
            h.app.panel.set_step808(0, true);
            put_switch(&mut h, to);
            heard(&mut h)
        })
        .collect();
    assert!(by_panel[0] != by_panel[1], "LC is not LT");
    for (alternate, switch) in [(false, 0), (true, 1)] {
        let (mut h, sel) = window();
        let at = half(&h, 3, alternate);
        h.click_at(at);
        assert_eq!(h.app.drum_pen(3), alternate);
        let at = hit(&h, 3, 0);
        h.click_at(at);
        let own = 1 + u16::from(alternate);
        assert_eq!(h.app.panel.step_own(2, sel, 0, 3), own);
        put_switch(&mut h, switch);
        assert!(heard(&mut h) == by_panel[usize::from(alternate)]);
    }
    let (mut h, sel) = window();
    let own = |h: &Harness| h.app.panel.step_own(2, sel, 0, 3);
    let on = |h: &Harness| h.app.panel.steps808[3][0];
    // until a name is chosen it is the one of the panel's switch
    for (to, alternate) in [(0, true), (1, false)] {
        put_switch(&mut h, to);
        assert_eq!(h.app.drum_pen(3), alternate);
    }
    let at = half(&h, 3, true);
    h.click_at(at);
    h.wait();
    assert_eq!(h.app.panel.inst808, 3);
    // the panel's switch stays, the other sounds' names too
    assert_eq!(h.app.panel.switch_position("tr808.slot3_switch"), 1);
    assert!(!h.app.drum_pen(7));
    let at = hit(&h, 3, 0);
    let steps = h.app.undo.len();
    h.take_log();
    h.click_at(at);
    assert_eq!((on(&h), own(&h)), (true, 2));
    assert_eq!(h.app.undo.len(), steps + 1);
    let log = h.take_log();
    assert!(log.contains(&dev(Device::Tr808, 250, &[sel, 0, 3, 2, 0])));
    // a press with the other name: that sound takes its place; again: no hit
    let name = half(&h, 3, false);
    h.click_at(name);
    for want in [(true, 1), (false, 0)] {
        h.wait();
        h.click_at(at);
        h.calls(2);
        assert_eq!((on(&h), own(&h)), want);
    }
    // Undo, then a right click: as the panel's switch
    h.app.undo();
    h.calls(2);
    assert_eq!((on(&h), own(&h)), (true, 1));
    h.app.undo();
    h.calls(2);
    assert_eq!((on(&h), own(&h)), (true, 2));
    secondary(&mut h, at);
    assert_eq!((on(&h), own(&h)), (true, 0));
    h.app.undo();
    h.calls(2);
    assert_eq!((on(&h), own(&h)), (true, 2));
    // a drag writes the chosen name's on all
    let name = half(&h, 7, true);
    h.click_at(name);
    h.wait();
    let row: Vec<Pos2> = (4..7).map(|s| hit(&h, 7, s)).collect();
    h.sweep(&row);
    let ma =
        |h: &Harness| -> Vec<u16> { (4..7).map(|s| h.app.panel.step_own(2, sel, s, 7)).collect() };
    assert_eq!(ma(&h), [2; 3]);
    // a sound with no other one has nothing of its own
    let bd = hit(&h, 1, 0);
    h.click_at(bd);
    assert_eq!(h.app.panel.step_own(2, sel, 0, 1), 0);
    // the panel's step button takes a hit and its sound away; a new one follows the switch
    h.app.panel.select_instrument(true, 7);
    for on in [false, true] {
        h.app.panel.set_step808(4, on);
        h.frame(vec![]);
        assert_eq!(ma(&h), [0, 2, 2]);
    }
    // with the pattern: CUT, PASTE into the same and into another one
    for into in [sel, sel + 1] {
        h.app.pattern_copy_at(2, sel, true);
        h.calls(2);
        assert_eq!(own(&h), 0);
        h.app.pattern_paste_at(2, into, None);
        h.calls(2);
        assert_eq!(h.app.panel.step_own(2, into, 0, 3), 2);
        assert_eq!(h.app.panel.step_own(2, into, 5, 7), 2);
    }
    // a new song has nothing of it
    h.app.new_now();
    h.calls(2);
    assert!(h.app.panel.pattern_own(2, sel + 1).is_empty());
}

/// (this fork) SELECT MULTIPLE closes the cells' menu; a press on another cell of the row chooses
/// the cells from the one to the other and opens their menu, where only CUT, COPY, PASTE and
/// DELETE do something. A press on another row's cell, or Escape, stops it.
#[test]
fn select_multiple_chooses_a_rows_cells() {
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.frame(vec![]);
    h.app.arrange(0, 2, &[3, 4, 5, 6]);
    h.frame(vec![]);
    let select = |h: &mut Harness, bar: usize| {
        h.right_click(0, bar);
        assert!(h.app.cell_menu_usable(Item::SelectMultiple));
        h.item(Item::SelectMultiple);
        assert!(h.app.cell_menu().is_none());
    };
    select(&mut h, 5);
    let p = h.cell(0, 2);
    h.click_at(p);
    h.frame(vec![]);
    let m = h.app.cell_menu().unwrap();
    assert_eq!((m.row, m.bars.clone()), (0, vec![2, 3, 4, 5]));
    for i in Item::ALL {
        let on = matches!(i, Item::Cut | Item::Copy | Item::Delete);
        assert_eq!(
            h.app.cell_menu_usable(i),
            on,
            "{i:?} (nothing copied: no Paste)"
        );
    }
    h.item(Item::Delete);
    assert!(h.app.cell_menu().is_none());
    h.calls(2);
    assert!(h.app.cells(0)[2..6].iter().all(|&c| c == EMPTY));
    // another row's cell stops it, and Escape
    h.app.arrange(0, 2, &[3, 4]);
    h.frame(vec![]);
    select(&mut h, 2);
    let p = h.cell(1, 4);
    h.click_at(p);
    h.frame(vec![]);
    assert!(h.app.cell_menu().is_none());
    let p = h.cell(0, 3);
    h.click_at(p);
    h.frame(vec![]);
    assert!(h.app.cell_menu().is_none(), "stopped");
    h.key(egui::Key::Escape);
    select(&mut h, 2);
    h.key(egui::Key::Escape);
    let p = h.cell(0, 3);
    h.click_at(p);
    h.frame(vec![]);
    assert!(h.app.cell_menu().is_none(), "stopped by Escape");
}

/// (this fork) The cells' menu sets the loop's start at a bar's beginning and its end at its end;
/// the other side goes too when it would be crossed. An effect's cell has a menu of only these
/// two. Each is one step of Undo.
#[test]
fn the_arrangers_menu_sets_the_loop() {
    let mut h = Harness::new_song();
    h.click_mode(2);
    h.calls(2);
    h.frame(vec![]);
    let at = |h: &Harness| {
        let t = &h.app.panel.transport;
        (t.loop_start / BAR, t.loop_end / BAR)
    };
    let set = |h: &mut Harness, row: usize, bar: usize, item: Item| {
        h.right_click(row, bar);
        let m = h.app.cell_menu().unwrap();
        assert_eq!((m.row, m.bar), (row, bar));
        assert!(h.app.cell_menu_usable(item), "always, an empty cell too");
        h.item(item);
        assert!(h.app.cell_menu().is_none());
        h.calls(2);
    };
    let was = at(&h);
    // an empty cell: its menu has all the items
    h.right_click(0, 5);
    assert_eq!(h.app.cell_menu().unwrap().items(), Item::ALL);
    h.key(egui::Key::Escape);
    set(&mut h, 0, 5, Item::LoopEnd);
    assert_eq!(at(&h), (was.0, 6));
    set(&mut h, 1, 2, Item::LoopStart);
    assert_eq!(at(&h), (2, 6));
    // past the end: the end goes to that bar's end
    set(&mut h, 2, 9, Item::LoopStart);
    assert_eq!(at(&h), (9, 10));
    // before the start: the start goes to that bar
    set(&mut h, 3, 4, Item::LoopEnd);
    assert_eq!(at(&h), (4, 5));
    set(&mut h, 3, 4, Item::LoopStart);
    assert_eq!(at(&h), (4, 5), "a bar is left");
    h.app.undo();
    h.calls(2);
    assert_eq!(at(&h), (9, 10), "both sides one step");
    h.app.undo();
    h.calls(2);
    assert_eq!(at(&h), (2, 6));
    // the master's row: only the loop's items
    let master = 8;
    let grid = h.cell(1, 1);
    for _ in 0..10 {
        if h.app.cell_rect(master, 0).is_some() {
            break;
        }
        h.move_to(grid);
        h.wheel(-1.0);
    }
    h.right_click(master, 7);
    let m = h.app.cell_menu().unwrap();
    assert_eq!(m.items(), [Item::LoopStart, Item::LoopEnd]);
    h.item(Item::LoopEnd);
    h.calls(2);
    assert_eq!(at(&h), (2, 8));
}

/// (this fork) The pitch shifter: a slot's menu puts it in (one slot only), the channel's knob
/// in that slot sends into it, its knobs reach the engine and its displays show the TUNEs.
#[test]
fn the_pitch_shifter_reaches_the_engine() {
    use orb_engine::frame::{FX_SHIFT, SHIFT, SHIFT_SEND};
    use orb_ui::link::{MixerTarget::Global, mixer_target};
    for (id, g) in [
        ("shift.on", SHIFT),
        ("shift.tune1", SHIFT + 1),
        ("shift.spread", SHIFT + 5),
        ("mixer1.shift", SHIFT_SEND),
        ("mixer4.shift", SHIFT_SEND + 3),
    ] {
        assert_eq!(mixer_target(id), Some(Global(g)), "{id}");
    }
    let mut h = Harness::new();
    assert!(h.app.panel.out_of_slots("shift", "tune1"));
    assert!(h.app.panel.can_put(2, FX_SHIFT));
    h.app.panel.put_slot(2, FX_SHIFT);
    assert!(!h.app.panel.out_of_slots("shift", "tune1"));
    assert!(!h.app.panel.can_put(1, FX_SHIFT));
    h.frame(vec![]);
    h.calls(2);
    // the engine's first values on the panel
    assert_eq!(h.app.panel.display("shift.disp1"), Some(66));
    h.app.panel.set_knob("mixer3.shift", 800);
    h.app.panel.set_knob("shift.tune2", 1000);
    h.frame(vec![]);
    h.calls(2);
    let s = h.snap();
    assert_eq!(s.mixer.slots[2], FX_SHIFT);
    assert!(s.mixer.shift_send[2] > 0);
    assert_eq!(s.mixer.shift[orb_engine::shift::TUNE2], 127);
    assert_eq!(h.app.panel.display("shift.disp2"), Some(127));
}

/// (this fork) PATTERN EDIT of a bass synth: the effects lamps of its steps. Every lamp is lit; a
/// click puts one out (the step does not go to that slot's effect), a double click the whole
/// row, a right click lights it again; R puts them at random. They reach the engine's 303 and
/// go with the pattern's copy.
#[test]
fn a_303s_step_has_effects_lamps() {
    for row in [0, 1] {
        let mut h = Harness::new_song();
        h.calls(2);
        h.click_mode(0);
        h.calls(2);
        let sel = h.app.panel.rows[row].pattern;
        h.app.open_notes(row, None, sel);
        h.frame(vec![]);
        let place = |h: &Harness, step: usize, slot: usize| {
            Harness::mid(h.app.bass_lamp_rect(step, slot).unwrap())
        };
        let lit = |h: &Harness, slot: usize| -> Vec<bool> {
            (0..16)
                .map(|s| h.app.bass_lamp(row, sel, s, slot))
                .collect()
        };
        for slot in 0..4 {
            assert_eq!(lit(&h, slot), [true; 16]);
        }
        let dev_of = [Device::Tb303_1, Device::Tb303_2][row];
        let at = place(&h, 2, 1);
        let steps = h.app.undo.len();
        h.take_log();
        h.click_at(at);
        assert!(!h.app.bass_lamp(row, sel, 2, 1));
        assert_eq!(h.app.panel.step_fx(row, sel, 2), 0b10);
        assert!(h.take_log().contains(&dev(dev_of, 250, &[sel, 2, 0b10])));
        assert_eq!(h.app.undo.len(), steps + 1);
        // the engine's 303 has it
        let engine = |h: &mut Harness, step: usize| {
            h.calls(1);
            let ch = &mut h.audio.current_mut().frame.devices.channels[row];
            ch.step_fx_mut().unwrap()[16 * sel as usize + step]
        };
        assert_eq!(engine(&mut h, 2), 0b10);
        // a right click: lit again
        h.wait();
        h.secondary_at(at);
        assert_eq!(h.app.panel.step_fx(row, sel, 2), 0);
        h.app.undo();
        h.calls(2);
        assert_eq!(h.app.panel.step_fx(row, sel, 2), 0b10);
        // a double click: every step as the first click left that one
        for on in [false, true] {
            let at = place(&h, 7, 3);
            h.wait();
            h.click_at(at);
            h.click_at(at);
            assert_eq!(lit(&h, 3), [on; 16], "{on}");
        }
        // a drag: every step on the way the first one's, only that slot's
        let ends = [place(&h, 8, 0), place(&h, 15, 0)];
        h.wait();
        h.sweep(&ends);
        assert_eq!(lit(&h, 0)[8..], [false; 8]);
        assert_eq!(lit(&h, 0)[..8], [true; 8]);
        assert_eq!(lit(&h, 3), [true; 16]);
        assert_eq!(engine(&mut h, 15), 0b1);
        // R: the row at random, some lit and some not (not all lit, as before, in 20 tries)
        let r = Harness::mid(h.app.bass_dice_rect(2).unwrap());
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..20 {
            h.wait();
            h.click_at(r);
            seen.insert(lit(&h, 2));
        }
        assert!(seen.len() > 2);
        assert!(lit(&h, 0)[8..] == [false; 8]);
        // the pattern's copy has them, and a paste into another pattern
        let lamps: Vec<u8> = (0..16).map(|s| h.app.panel.step_fx(row, sel, s)).collect();
        h.app.close_notes();
        let clip = h.app.panel.copy_pattern(row);
        let text = clip.to_text();
        assert!(text.contains("\nfx 8 "));
        let back = orb_ui::pattern_clip::PatternClip::from_text(&text).unwrap();
        assert_eq!(back, clip);
        h.app.panel.clear_pattern(row);
        assert!((0..16).all(|s| h.app.panel.step_fx(row, sel, s) == 0));
        assert!(h.app.panel.paste_pattern(row, &back));
        let again: Vec<u8> = (0..16).map(|s| h.app.panel.step_fx(row, sel, s)).collect();
        assert_eq!(again, lamps);
    }
}

/// (this fork) GLTCH: a click on an empty place makes a step, a drag makes it
/// longer (over the row's end too), SIZE sets its size and its label shows it, a double click
/// takes it away, the bars' keys show the other bars; each is a step of Undo, and the engine has
/// it.
#[test]
fn the_glitchs_steps_by_mouse() {
    use orb_engine::frame::FX_GLITCH;
    use orb_engine::glitch::{Cell, Glitch};
    let mut h = Harness::new();
    assert!(h.app.panel.out_of_slots("glitch", "steps"));
    // in the PCF's slot, where the layout has it
    h.app.panel.put_slot(2, FX_GLITCH);
    assert!(h.app.panel.can_put(1, FX_GLITCH), "a second one");
    h.frame(vec![]);
    let screen = layout::controls()
        .into_iter()
        .find(|c| c.id == "glitch.steps")
        .unwrap();
    let dy = h.app.panel.slot_dy("glitch", "steps");
    let place = |i: usize| {
        let (x, y) = ((i % 8) as f32 * 9.0, (i / 8) as f32 * 9.0);
        Pos2::new(screen.x + 5.5 + x, screen.y + dy + 5.5 + y)
    };
    let at = |id: &str| Harness::center(id) + Vec2::new(0.0, dy);
    let cell = |h: &Harness, i: usize| h.app.panel.glitch_steps[0].cells[i];
    let rep = |len: u8, size: u8| Cell {
        len,
        size,
        ..Cell::default()
    };
    let engine = |h: &mut Harness| -> Glitch {
        h.frame(vec![]);
        h.calls(2);
        let g = h.app.panel.glitch(0);
        let e = h.audio.current_mut().frame.glitch[0];
        assert_eq!(e, g);
        e
    };
    let label = |h: &Harness| h.app.glitch_label_size(0);
    let steps = h.app.undo.len();
    assert_eq!(label(&h), None);

    // a click makes a 1/32 step, chosen; its size shows
    h.wait();
    h.click_at(place(6));
    assert_eq!(cell(&h, 6), rep(1, 3));
    assert_eq!(h.app.panel.glitch_steps[0].chosen, Some(6));
    assert_eq!(label(&h), Some(3));
    assert_eq!(h.app.undo.len(), steps + 1);
    // a drag to the next row: five long; back by one
    h.wait();
    h.sweep(&[place(6), place(7), place(10), place(9)]);
    assert_eq!(cell(&h, 6), rep(4, 3));
    assert_eq!(h.app.undo.len(), steps + 2);
    assert!(engine(&mut h).cells[6].len == 4);
    // SIZE up: one step of Undo, the chosen one's size; a 1/2 is eight long at least
    let size = at("glitch.size");
    h.wait();
    h.sweep(&[
        size,
        size - Vec2::new(0.0, 20.0),
        size - Vec2::new(0.0, 43.0),
    ]);
    assert_eq!(cell(&h, 6), rep(8, 11));
    assert_eq!(h.app.undo.len(), steps + 3);
    h.wait();
    h.sweep(&[size, size + Vec2::new(0.0, 20.0)]);
    let c = cell(&h, 6);
    assert!(
        c.len == 4 && c.size < 8,
        "{c:?}: as long as the drag left it"
    );
    h.app.undo();
    h.frame(vec![]);
    assert_eq!(cell(&h, 6), rep(8, 11));
    h.app.undo();
    h.frame(vec![]);
    assert_eq!(cell(&h, 6), rep(4, 3));
    assert_eq!(engine(&mut h).cells[6].size, 3);

    // a tap on it lets it go, and again chooses it; a press elsewhere lets it go too
    h.wait();
    h.move_to(place(9));
    h.tap();
    h.frame(vec![]);
    assert_eq!(h.app.panel.glitch_steps[0].chosen, None);
    assert_eq!(label(&h), Some(3), "the one under the pointer");
    h.wait();
    h.tap();
    h.frame(vec![]);
    assert_eq!(h.app.panel.glitch_steps[0].chosen, Some(6));
    h.click("mixer1.eq_hi");
    assert_eq!(h.app.panel.glitch_steps[0].chosen, None);
    assert_eq!(label(&h), None);

    // a double click on an empty place makes a step and keeps it, on a step takes it away
    h.wait();
    h.click_at(place(0));
    h.click_at(place(0));
    assert_eq!(cell(&h, 0).len, 1);
    h.wait();
    let before = h.app.undo.len();
    h.click_at(place(7));
    h.click_at(place(7));
    assert_eq!(cell(&h, 6).len, 0);
    assert_eq!(h.app.undo.len(), before + 1);
    h.app.undo();
    h.frame(vec![]);
    assert_eq!(cell(&h, 6).len, 4);

    // the second bar's steps start at 16; a drag goes on over the bar's end
    h.wait();
    h.click_at(place(15));
    h.wait();
    h.sweep(&[place(15), place(15) + Vec2::new(18.0, 0.0)]);
    assert_eq!(cell(&h, 15).len, 3);
    h.click_at(at("glitch.bar2"));
    assert_eq!(h.app.panel.glitch_steps[0].page, 1);
    h.wait();
    h.click_at(place(1));
    assert_eq!(
        h.app.panel.glitch_steps[0].chosen,
        Some(15),
        "its end is here"
    );
    h.wait();
    h.click_at(place(4));
    assert_eq!(cell(&h, 20).len, 1);
    // the switch (the chosen step a Stutter's, a step of Undo), GATE and a channel's knob
    let before = h.app.undo.len();
    h.click_at(at("glitch.mode"));
    assert_eq!(h.app.undo.len(), before + 1);
    assert!(cell(&h, 20).stutter && !cell(&h, 15).stutter);
    // GATE and CHANCE: the chosen step's, the others keep theirs; choosing a step shows its
    h.app.panel.set_knob("glitch.gate", 1000);
    h.app.panel.set_knob("mixer2.glitch", 1000);
    let g = engine(&mut h);
    assert!(g.on && g.cells[20].stutter && g.steps() == 32);
    assert_eq!(
        (g.cells[20].gate, g.cells[20].chance, g.cells[15].gate),
        (127, 127, 64)
    );
    assert_eq!(g.send, [0, 127, 0, 0]);
    h.app.panel.choose_glitch(0, 15);
    h.app.panel.set_knob("glitch.chance", 0);
    assert_eq!(h.app.panel.value("glitch.gate"), Some(64));
    h.app.panel.choose_glitch(0, 20);
    assert_eq!(h.app.panel.value("glitch.gate"), Some(127));
    assert_eq!(h.app.panel.value("glitch.chance"), Some(127));
    assert_eq!(engine(&mut h).cells[15].chance, 0);
    h.click_at(at("glitch.on"));
    assert!(!engine(&mut h).on);
    // a step in the fourth bar: it goes round four
    h.click_at(at("glitch.bar4"));
    assert_eq!(h.app.panel.glitch_steps[0].page, 3);
    h.wait();
    h.click_at(place(2));
    assert_eq!(cell(&h, 50).len, 1);
    assert_eq!(engine(&mut h).steps(), 64);
    // its key again: the bar that plays (stopped, the first)
    h.click_at(at("glitch.bar4"));
    h.frame(vec![]);
    assert_eq!(h.app.panel.glitch_steps[0].page, 0);
    assert!(!h.app.panel.glitch_steps[0].edit);
    assert!(h.app.doc.modified);
}

/// (this fork) Two GLTCHes: each slot's its own steps and settings, the channels a knob of
/// each; the arranger moves their switches and the channels' knobs of them (GATE and CHANCE are
/// each step's), which the engine and the panel follow in song mode.
#[test]
fn two_glitches_and_their_automation() {
    use orb_engine::frame::FX_GLITCH;
    use orb_engine::glitch::{Cell, ON, SEND, ctrl};
    use orb_ui::automation::{Point, Shape};
    let mut h = Harness::new_song();
    h.app.panel.put_slot(2, FX_GLITCH);
    h.app.panel.put_slot(3, FX_GLITCH);
    h.frame(vec![]);
    h.calls(2);
    assert_eq!(h.app.panel.slots[2..], [FX_GLITCH, FX_GLITCH]);
    // the second one's steps are its own
    let mut g = h.app.panel.glitch(1);
    g.cells[2] = Cell {
        len: 3,
        size: 4,
        ..Cell::default()
    };
    h.app.panel.put_glitch(1, &g);
    h.frame(vec![]);
    h.calls(2);
    let e = h.audio.current_mut().frame.glitch;
    assert_eq!((e[0].cells[2].len, e[1].cells[2].len), (0, 3));
    assert!(!h.app.panel.out_of_slots("glitch_b", "steps"));
    // the slots' rows and a channel's
    let labels = |h: &Harness, row: usize| -> Vec<(String, u8)> {
        let p = h.app.row_params(row).into_iter();
        p.map(|p| (p.label, p.ctrl)).collect()
    };
    for (row, i) in [(6, 0), (7, 1)] {
        let l = labels(&h, row);
        assert!(l.contains(&("ON".into(), ctrl(i, ON))), "row {row}: {l:?}");
        assert!(
            !l.iter()
                .any(|(n, _)| ["GATE", "CHANCE", "32"].contains(&n.as_str())),
            "{l:?}"
        );
    }
    let ids: Vec<String> = (0..9)
        .flat_map(|r| h.app.row_params(r))
        .map(|p| p.id)
        .collect();
    for id in ["mixer2.glitch", "mixer2.glitch_b"] {
        assert!(ids.contains(&id.to_string()), "{id}");
    }
    // a point of channel 3's knob of the second one, and of channel 1's knob of the first
    h.click_mode(2);
    h.calls(2);
    for (row, id, value) in [(7, "mixer3.glitch_b", 9), (6, "mixer1.glitch", 100)] {
        h.app.zoom(row, 0);
        let i = h.app.lane_params().iter().position(|p| p.id == id);
        let i = i.unwrap_or_else(|| {
            let i = (0..4).find(|&r| h.app.row_params(r).iter().any(|p| p.id == id));
            h.app.zoom(i.unwrap(), 0);
            h.app.lane_params().iter().position(|p| p.id == id).unwrap()
        });
        h.app.choose_param(i);
        h.frame(vec![]);
        let point = Point {
            tick: 0,
            value,
            shape: Shape::Line(0),
        };
        h.app.set_points(&[point]);
        h.calls(2);
    }
    h.app.unzoom();
    h.click("transport.play");
    h.calls(10);
    let d = &h.audio.current_mut().frame.devices.delay;
    assert_eq!(d.fork_param(ctrl(1, SEND + 2)), Some(9));
    assert_eq!(d.fork_param(ctrl(0, SEND)), Some(100));
    h.calls(2);
    assert_eq!(h.app.panel.value("mixer3.glitch_b"), Some(9));
    assert_eq!(h.app.panel.value("mixer1.glitch"), Some(100));
    let g = h.audio.current_mut().frame.glitch;
    assert_eq!((g[1].send[2], g[0].send[0]), (9, 100));
}

/// (this fork) GLTCH's locator: while the song plays the panel has the sixteenth its steps are
/// at, in the bars up to the last one with a step; stopped, none.
#[test]
fn the_glitchs_locator_follows_the_song() {
    use orb_engine::frame::FX_GLITCH;
    let mut h = Harness::new();
    h.app.panel.put_slot(2, FX_GLITCH);
    assert!(h.app.panel.add_glitch(0, 0) && h.app.panel.add_glitch(0, 40));
    h.frame(vec![]);
    h.click_mode(0);
    h.click("transport.play");
    let mut seen = std::collections::BTreeSet::new();
    let mut pages = std::collections::BTreeSet::new();
    for _ in 0..400 {
        h.calls(4);
        h.frame(vec![]);
        assert!(h.snap().playing);
        if let Some(at) = h.app.panel.glitch_steps[0].at {
            seen.insert(at);
            pages.insert(h.app.panel.glitch_steps[0].page);
            assert_eq!(h.app.panel.glitch_steps[0].page, at / 16);
        }
    }
    assert!(seen.len() > 8 && seen.iter().all(|&s| s < 48), "{seen:?}");
    // the bars that play shown, one by one; the third's key: it stays
    assert_eq!(pages.len(), 3, "{pages:?}");
    h.click("glitch.bar3");
    for _ in 0..100 {
        h.calls(4);
        h.frame(vec![]);
        assert_eq!(h.app.panel.glitch_steps[0].page, 2);
    }
    let key = layout::controls()
        .into_iter()
        .find(|c| c.id == "glitch.bar3")
        .unwrap();
    assert_eq!(h.app.panel.part_name(&key, false, 0.0), "glitchbar3_edit");
    h.click("transport.stop");
    h.calls(4);
    h.frame(vec![]);
    assert_eq!(h.app.panel.glitch_steps[0].at, None);
}

// ---- this fork: the inserts' automation and two of one effect ------------------------------

impl Harness {
    /// What the panel did reaches the engine, and what that did the panel.
    fn settle(&mut self) {
        self.frame(vec![]);
        self.calls(2);
        self.calls(1);
    }
}

/// How much of channel `c`'s DIST (`k` 0) or PCF (1) the engine lets be heard: 0 while its key
/// is off.
fn heard(h: &mut Harness, c: usize, k: usize) -> u8 {
    let m = h.audio.current_mut().frame.devices.mixer.live;
    let on = match k {
        0 => m.channels[c].dist != 0,
        _ => usize::from(m.pcf_id) == c + 1 || m.more[c][0] != 0,
    };
    if on { m.wet[c][k] } else { 0 }
}

/// What the engine lets be heard of each channel's insert, and the panel's knobs of it.
fn inserts(h: &mut Harness, name: &str) -> [(i32, i32); 4] {
    std::array::from_fn(|c| {
        let knob = h.app.panel.knob(&format!("mixer{}.{name}", c + 1));
        let k = usize::from(name == "pcf");
        (heard(h, c, k).into(), behavior::knob_send(knob))
    })
}

/// (this fork) Points drawn for a channel's DIST or PCF are heard on every channel, also where
/// the knob is at 0 (its key off) when they are drawn; the knob follows them. Undo takes them
/// back to silence, pattern mode's knob is their start, and an `.rbsx` has them.
#[test]
fn an_inserts_points_are_heard_with_its_knob_at_0() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["dist", "pcf"] {
        let mut h = Harness::new_song();
        let knobs = |h: &mut Harness, v: i32| {
            for c in 1..=4 {
                let id = format!("mixer{c}.{name}");
                h.app.panel.set_knob(&id, behavior::knob_from_engine(v));
            }
            h.settle();
        };
        knobs(&mut h, 0);
        h.click_mode(2);
        h.calls(2);
        h.put(0, 0, 0);
        h.put(0, 9, 0);
        h.click("transport.stop");
        h.settle();
        for c in 0..4 {
            h.app.zoom(c, 0);
            let i = (h.app.lane_params().iter())
                .position(|p| p.id == format!("mixer{}.{name}_wet", c + 1))
                .unwrap();
            h.app.choose_param(i);
            h.wait();
            h.click_at(h.app.point_at(768, 100.0));
            h.calls(2);
            assert_eq!(h.app.points().len(), 1, "{name} {c}");
        }
        let start = |h: &mut Harness| {
            h.click("transport.stop");
            h.settle();
            inserts(h, name)
        };
        let end = |h: &mut Harness| {
            h.click("transport.ff");
            h.settle();
            inserts(h, name)
        };
        assert_eq!(start(&mut h), [(0, 0); 4], "{name}");
        assert_eq!(end(&mut h), [(100, 100); 4], "{name}");
        // undone, and again
        for _ in 0..4 {
            h.app.undo();
        }
        h.settle();
        assert!(h.app.link.as_ref().unwrap().lanes().is_empty());
        assert_eq!(inserts(&mut h, name), [(0, 0); 4], "{name} undone");
        for _ in 0..4 {
            h.app.redo();
        }
        h.settle();
        assert_eq!(inserts(&mut h, name), [(100, 100); 4], "{name} redone");
        // pattern mode has its own knobs, and these are the points' start
        h.click_mode(0);
        h.settle();
        assert_eq!(inserts(&mut h, name), [(0, 0); 4], "{name} pattern mode");
        knobs(&mut h, 40);
        assert_eq!(inserts(&mut h, name), [(40, 40); 4], "{name}");
        h.click_mode(2);
        h.settle();
        assert_eq!(start(&mut h), [(40, 40); 4], "{name}");
        assert_eq!(end(&mut h), [(100, 100); 4], "{name}");
        // as saved
        let file = dir.path().join(format!("{name}.rbsx"));
        h.app.save_to(&file);
        let mut o = Harness::new();
        o.app.samples = Some(samples());
        o.app.open_song(&file);
        o.settle();
        o.click_mode(2);
        o.settle();
        assert_eq!(start(&mut o), [(40, 40); 4], "{name} saved");
        assert_eq!(end(&mut o), [(100, 100); 4], "{name} saved");
        let lanes = |h: &Harness| h.app.link.as_ref().unwrap().lanes().clone();
        assert_eq!(lanes(&o), lanes(&h), "{name}");
        // the whole automation away: it stays at its start
        o.app.zoom(3, 0);
        let i = (o.app.lane_params().iter())
            .position(|p| p.id == format!("mixer4.{name}_wet"))
            .unwrap();
        o.app.choose_param(i);
        o.app.clear_param();
        o.settle();
        assert_eq!(inserts(&mut o, name)[3], (40, 40), "{name} cleared");
    }
}

/// (this fork) A song of an older version has a DIST's points with the DIST's key off all along:
/// they are heard. A knob turned to 0 while recording over points: silence there, and the
/// points after it are heard again.
#[test]
fn an_inserts_older_points_and_a_recording_over_them() {
    use orb_ui::automation::{Lane, Point, Shape};
    let mut h = Harness::new_song();
    let key = (Device::Mixer.id(), WET);
    let point = |tick, value| Point {
        tick,
        value,
        shape: Shape::Line(0),
    };
    let lane = Lane {
        points: vec![point(768, 100), point(3072, 60)],
        under: vec![(0, 0)],
    };
    let link = h.app.link.as_mut().unwrap();
    link.load_lanes(&[(key, lane)]);
    h.settle();
    h.click_mode(2);
    h.settle();
    h.put(0, 0, 0);
    h.put(0, 9, 0);
    h.click("transport.stop");
    h.settle();
    assert_eq!(inserts(&mut h, "dist")[0], (0, 0));
    h.click("transport.record");
    h.click("transport.play");
    while h.app.panel.transport.position < 780 {
        h.calls(1);
    }
    let (heard, knob) = inserts(&mut h, "dist")[0];
    assert!(
        (95..=100).contains(&heard) && heard == knob,
        "{heard} {knob}"
    );
    h.app.panel.set_knob("mixer1.dist", 0);
    h.settle();
    let from = h.app.panel.transport.position;
    while h.app.panel.transport.position < 1500 {
        h.calls(1);
        assert_eq!(inserts(&mut h, "dist")[0], (0, 0));
    }
    h.click("transport.record");
    h.click("transport.stop");
    h.settle();
    let values = h.app.link.as_ref().unwrap().values(key, 0);
    let at = |t: i32| orb_ui::automation::value_at(&values, t);
    assert_eq!((at(from), at(1490), at(3072)), (0, 0, 60), "{values:?}");
    assert!(at(768) == 100 && at(2000) > 60, "{values:?}");
    let lanes = h.app.link.as_ref().unwrap().lanes().clone();
    assert_eq!(lanes[&key].render(), values);
    while h.app.panel.transport.position < 3072 {
        h.click("transport.ff");
        h.calls(2);
    }
    assert_eq!(inserts(&mut h, "dist")[0], (60, 60));
}

/// (this fork) A second one of an effect, put in a slot above the first: the first keeps its
/// settings, the channels' knobs and its place; taken away again the first is as it was; and so
/// when the first is taken away. As saved, too.
#[test]
fn a_second_effect_leaves_the_first_as_it_is() {
    use orb_engine::frame::{FX_DIST, FX_PCF, FX_RVRB, fx_in, slot_of};
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new_song();
    assert_eq!(h.app.panel.slot_of(FX_RVRB, 0), Some(3));
    let knob = |h: &Harness, id: &str| behavior::knob_send(h.app.panel.knob(id));
    h.app.panel.set_knob("mixer2.rvrb", 400);
    let send = knob(&h, "mixer2.rvrb");
    let engine = |h: &mut Harness| h.audio.current_mut().frame.devices.mixer.live;
    h.settle();
    let hall = engine(&mut h).rvrb[0];
    // the second, on slot 1, a plate
    h.app.panel.put_slot(0, FX_RVRB);
    h.settle();
    let m = engine(&mut h);
    assert_eq!(slot_of(&m.slots, FX_RVRB, 0), Some(3));
    assert_eq!(slot_of(&m.slots, FX_RVRB, 1), Some(0));
    assert_eq!(i32::from(m.rvrb_send[1][0]), send);
    assert_eq!(m.rvrb_send[1][1], 0);
    assert_eq!(h.app.panel.slot_dy("mixer2", "rvrb"), 66.0);
    assert_eq!(h.app.panel.slot_dy("mixer2", "rvrb_b"), 0.0);
    assert_eq!(h.app.panel.slot_name(3), "RVRB");
    assert_eq!(h.app.panel.slot_name(0), "RVRB 2");
    let id = orb_engine::frame::RVRB + 5;
    let kind = orb_ui::link::fork_mixer_ids();
    let (id, _) = kind.iter().find(|x| x.1 == id + 1).unwrap();
    h.app.panel.adopt(id, 2);
    h.app.link.as_mut().unwrap().send_value(id, 2);
    h.settle();
    let plate = engine(&mut h).rvrb[1];
    assert_ne!(plate, hall);
    // saved and opened: as it is; an older version reads the effects alone
    let file = dir.path().join("a.rbsx");
    h.app.save_to(&file);
    let bytes = String::from_utf8_lossy(&std::fs::read(&file).unwrap()).into_owned();
    assert!(bytes.contains("mixer.slot1=0\n") && bytes.contains("mixer.slot1.held=64\n"));
    let mut o = Harness::new();
    o.app.samples = Some(samples());
    o.app.open_song(&file);
    o.settle();
    assert_eq!(engine(&mut o).slots, engine(&mut h).slots);
    assert_eq!(o.app.panel.slot_codes(), h.app.panel.slot_codes());
    assert_eq!(engine(&mut o).rvrb, [hall, plate]);
    // the plate away: the hall is there
    o.app.panel.put_slot(0, FX_DIST);
    o.settle();
    let m = engine(&mut o);
    assert_eq!(slot_of(&m.slots, FX_RVRB, 0), Some(3));
    assert_eq!((m.rvrb[0], i32::from(m.rvrb_send[1][0])), (hall, send));
    // the hall away: the plate stays the plate
    h.app.panel.put_slot(3, FX_PCF);
    h.settle();
    let m = engine(&mut h);
    assert_eq!(slot_of(&m.slots, FX_RVRB, 0), None);
    assert_eq!(slot_of(&m.slots, FX_RVRB, 1), Some(0));
    assert_eq!(h.app.panel.slot_name(0), "RVRB");
    assert!(h.app.panel.out_of_slots("rvrb", "") && !h.app.panel.out_of_slots("rvrb_b", ""));
    // and moves with its settings; Undo's way back
    h.app.panel.swap_slots(0, 2);
    h.settle();
    assert_eq!(h.app.panel.slot_of(FX_RVRB, 1), Some(2));
    // the lower one of two without marks (an older song's) keeps its own when the upper goes
    let mut p = Panel::new();
    p.put_slot(0, FX_DIST);
    let upper = p.slot_of(FX_DIST, 1).unwrap();
    assert_eq!((upper, fx_in(p.slot_codes()[0])), (0, FX_DIST));
    p.adopt("mixer.slot1", FX_DIST.into());
    p.adopt("mixer.slot2", FX_DIST.into());
    assert_eq!(p.slot_of(FX_DIST, 1), Some(1));
    p.put_slot(0, FX_RVRB);
    assert_eq!(
        (p.slot_of(FX_DIST, 0), p.slot_of(FX_DIST, 1)),
        (None, Some(1))
    );
}
