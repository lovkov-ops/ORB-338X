//! The `.rbsx` song (`rbsx.rs`), headless with a real player: an `.rbsx` keeps the GENERATE
//! menu's settings with the song and gives them back when opened, an `.rbs` saved by the app
//! stays a plain RBS song, and Save asks before an `.rbs` with GENERATE settings loses them.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use eframe::egui::{self, Event, Modifiers, Pos2, RawInput, Rect, Vec2};
use orb_engine::samples::SampleSet;
use orb_engine::tables::Tables;
use orb_player::{Audio, CALL_FRAMES};
use orb_ui::app::App;
use orb_ui::browser::Mode;
use orb_ui::generate::{Field, Op};
use orb_ui::layout::{PANEL_H, PANEL_W};
use orb_ui::link::Link;
use orb_ui::menu::Cmd;
use orb_ui::model::Panel;
use orb_ui::rbsx::{self, FormatAnswer, GenState};
use orb_ui::scale::SCALES;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn tables() -> Arc<Tables> {
    static T: OnceLock<Arc<Tables>> = OnceLock::new();
    T.get_or_init(|| Arc::new(Tables::new())).clone()
}

fn samples() -> Arc<SampleSet> {
    rbm::standard::builtin_samples()
}

struct Harness {
    ctx: egui::Context,
    app: App,
    audio: Audio,
    time: f64,
}

impl Harness {
    fn new() -> Self {
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);
        let (link, audio) = Link::new(tables(), Some(samples()));
        let mut app = App::with_link(Panel::new(), link, None);
        app.samples = Some(samples());
        let mut h = Self {
            ctx,
            app,
            audio,
            time: 0.0,
        };
        h.calls(1);
        h
    }

    fn frame(&mut self) {
        self.time += 0.016;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(PANEL_W, PANEL_H))),
            time: Some(self.time),
            events: vec![Event::ModifiersChanged(Modifiers::NONE)],
            ..Default::default()
        };
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(input, |ui| app.show(ui));
        out.textures_delta.clear();
    }

    fn calls(&mut self, n: usize) {
        let mut out = vec![0i16; 2 * CALL_FRAMES * n];
        for c in out.chunks_mut(2 * CALL_FRAMES) {
            self.audio.render_i16(c);
        }
        self.frame();
    }

    fn open(&mut self, path: &Path) {
        self.app.open_song(path);
        assert!(self.app.errors.is_empty(), "{:?}", self.app.errors);
        self.calls(2);
    }

    /// BAZE 1 on C IONIAN, a RANDOM run of NOTE and ACCENT, MOVE's +1 chosen: settings to keep.
    fn set_up_generate(&mut self) {
        let ionian = SCALES.iter().position(|(n, _)| *n == "IONIAN").unwrap();
        self.app.press_field(0, Field::Scale);
        self.app.choose_item(ionian);
        self.app.press_field(0, Field::Key);
        self.app.choose_item(0);
        self.app.set_random_seed(3);
        self.app.press_op(0, Op::Random);
        self.app.press_op_param(0, Op::Random, orb_ui::random::NOTE);
        self.app
            .press_op_param(0, Op::Random, orb_ui::random::ACCENT);
        self.app.press_op(0, Op::Random);
        self.app.press_op(0, Op::Move);
        self.app.press_op_param(0, Op::Move, 3);
        self.calls(2);
    }
}

fn song() -> PathBuf {
    root().join("tests/songs/diag/songs/303_saw_lowcut.rbs")
}

#[test]
fn an_rbsx_keeps_the_generate_settings_and_its_song() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    h.open(&song());
    assert!(
        h.app.gen_state().is_empty(),
        "an .rbs opens with an empty menu"
    );
    h.set_up_generate();
    let kept = h.app.gen_state();
    assert!(!kept.is_empty());
    let pattern = h.app.panel.pattern_303(0);

    // Save As with a name and no extension: an .rbsx
    h.app.command(Cmd::SaveAs);
    assert!(h.app.browsing());
    let out = dir.path().join("mine.rbsx");
    h.app.chosen(Mode::SaveSong, out.clone());
    assert!(h.app.errors.is_empty(), "{:?}", h.app.errors);
    assert!(!h.app.doc.modified);

    // the file is an RBS song with the OGEN chunk at its end
    let bytes = std::fs::read(&out).unwrap();
    let mut parsed = rbs::Song::parse(&bytes).unwrap();
    assert_eq!(rbsx::split(&mut parsed), Some(kept.clone()));

    // a new app opens it: the song and the menu come back
    let mut h2 = Harness::new();
    h2.open(&out);
    assert_eq!(h2.app.gen_state(), kept);
    assert_eq!(h2.app.panel.pattern_303(0), pattern);
    assert!(h2.app.row_done(0, 0) && h2.app.row_done(0, 1));
    // File > New empties the menu again
    h2.app.new_now();
    h2.calls(1);
    assert_eq!(h2.app.gen_state(), rbsx::GenState::new_song());
}

#[test]
fn an_rbs_saved_by_the_app_stays_a_plain_rbs_and_save_asks_first() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("old.rbs");
    std::fs::copy(song(), &src).unwrap();
    let mut h = Harness::new();
    h.open(&src);
    // no GENERATE settings: Save writes the .rbs without asking
    h.app.panel.set_knob("tb303_1.cutoff", 700);
    h.frame();
    h.app.command(Cmd::Save);
    assert!(!h.app.format_prompting());
    let plain = std::fs::read(&src).unwrap();
    let mut parsed = rbs::Song::parse(&plain).unwrap();
    assert_eq!(rbsx::split(&mut parsed), None);

    // with GENERATE settings, Save asks; Cancel saves nothing
    h.set_up_generate();
    assert!(h.app.doc.modified, "the menu's changes count as changes");
    h.app.command(Cmd::Save);
    assert!(h.app.format_prompting());
    h.app.format_answer(FormatAnswer::Cancel);
    assert!(!h.app.format_prompting());
    assert_eq!(std::fs::read(&src).unwrap(), plain);
    assert!(h.app.doc.modified);

    // ".rbs": the file is saved without the settings, a plain RBS song
    h.app.command(Cmd::Save);
    h.app.format_answer(FormatAnswer::Rbs);
    assert!(!h.app.doc.modified);
    let mut parsed = rbs::Song::parse(&std::fs::read(&src).unwrap()).unwrap();
    assert_eq!(rbsx::split(&mut parsed), None);
    assert!(parsed.unknown.is_empty());

    // ".rbsx": Save As opens on the same folder with the name as .rbsx
    h.app.panel.set_knob("tb303_1.cutoff", 800);
    h.frame();
    h.app.command(Cmd::Save);
    h.app.format_answer(FormatAnswer::Rbsx);
    assert!(h.app.browsing());
    let rbsx_path = dir.path().join("old.rbsx");
    h.app.chosen(Mode::SaveSong, rbsx_path.clone());
    assert_eq!(h.app.doc.path.as_deref(), Some(rbsx_path.as_path()));
    let mut parsed = rbs::Song::parse(&std::fs::read(&rbsx_path).unwrap()).unwrap();
    assert_eq!(rbsx::split(&mut parsed), Some(h.app.gen_state()));
    // the song is now an .rbsx: Save writes it without asking
    h.app.panel.set_knob("tb303_1.cutoff", 600);
    h.frame();
    h.app.command(Cmd::Save);
    assert!(!h.app.format_prompting());
    assert!(!h.app.doc.modified);
}

#[test]
fn every_shipped_rbs_song_still_opens_with_an_empty_menu() {
    let mut h = Harness::new();
    let dir = root().join("tests/songs/shipped");
    let mut n = 0;
    for e in std::fs::read_dir(&dir).unwrap().flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) == Some("rbs") {
            // (a song on a mod we do not have plays the built-in kit and says so: not our test)
            h.app.open_song(&p);
            h.app
                .errors
                .retain(|e| !e.contains("was not found in the Mods folder"));
            assert!(
                h.app.errors.is_empty(),
                "{}: {:?}",
                p.display(),
                h.app.errors
            );
            h.calls(2);
            assert_eq!(h.app.doc.path.as_deref(), Some(p.as_path()));
            assert_eq!(h.app.gen_state(), GenState::default(), "{}", p.display());
            n += 1;
        }
    }
    assert!(n > 0);
}

/// (this fork) An .rbsx keeps what the drum machines' steps have of their own, and the engine
/// gets it when the song is opened; a step without it has nothing in the file.
#[test]
fn an_rbsx_keeps_what_the_steps_have_of_their_own() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    h.open(&song());
    assert!(h.app.gen_state().step_own.iter().all(|o| o.is_empty()));
    h.app.panel.put_step_own(2, 31, 15, 7, 2);
    h.app.panel.put_step_own(2, 0, 0, 3, 1);
    // its effects too: the first slot's off, the last one's on
    h.app.panel.put_step_own(3, 4, 2, 11, 1 << 2 | 2 << 8);
    h.calls(2);
    assert!(h.app.doc.modified);
    let kept = h.app.gen_state();
    let out = dir.path().join("own.rbsx");
    h.app.command(Cmd::SaveAs);
    h.app.chosen(Mode::SaveSong, out.clone());
    assert!(h.app.errors.is_empty(), "{:?}", h.app.errors);

    let mut h2 = Harness::new();
    h2.open(&out);
    assert_eq!(h2.app.gen_state(), kept);
    assert_eq!(h2.app.panel.step_own(2, 31, 15, 7), 2);
    assert_eq!(h2.app.panel.step_own(2, 0, 0, 3), 1);
    assert_eq!(h2.app.panel.step_own(2, 0, 1, 3), 0);
    assert_eq!(h2.app.panel.step_own(3, 4, 2, 11), 1 << 2 | 2 << 8);
    assert!(!h2.app.doc.modified, "opening is no edit");
}

/// (this fork) An .rbsx keeps the effects lamps of the 303s' steps, and the engine gets them when
/// the song is opened; an .rbs opened after it has them all lit.
#[test]
fn an_rbsx_keeps_the_303s_step_lamps() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    h.open(&song());
    assert!(h.app.gen_state().step_fx.iter().all(|f| f.is_empty()));
    h.app.panel.put_step_fx(0, 31, 15, 0b1001);
    h.app.panel.put_step_fx(1, 0, 3, 0b0100);
    h.calls(2);
    assert!(h.app.doc.modified);
    let kept = h.app.gen_state();
    let out = dir.path().join("fx.rbsx");
    h.app.command(Cmd::SaveAs);
    h.app.chosen(Mode::SaveSong, out.clone());
    assert!(h.app.errors.is_empty(), "{:?}", h.app.errors);

    let mut h2 = Harness::new();
    h2.open(&out);
    assert_eq!(h2.app.gen_state(), kept);
    assert_eq!(h2.app.panel.step_fx(0, 31, 15), 0b1001);
    assert_eq!(h2.app.panel.step_fx(1, 0, 3), 0b0100);
    assert_eq!(h2.app.panel.step_fx(1, 0, 4), 0);
    assert!(!h2.app.doc.modified, "opening is no edit");
    h2.calls(2);
    let fx = |h: &mut Harness, k: usize, at: usize| {
        let ch = &mut h.audio.current_mut().frame.devices.channels[k];
        ch.step_fx_mut().unwrap()[at]
    };
    assert_eq!((fx(&mut h2, 0, 511), fx(&mut h2, 1, 3)), (0b1001, 0b0100));
    h2.open(&song());
    assert!(h2.app.gen_state().step_fx.iter().all(|f| f.is_empty()));
    assert_eq!(h2.app.panel.step_fx(0, 31, 15), 0);
    h2.calls(2);
    assert_eq!(fx(&mut h2, 0, 511), 0);
}

/// What drum machine `k`'s steps have of their own in the engine.
fn engine_own(h: &mut Harness, k: usize) -> Vec<u16> {
    h.audio.current_mut().frame.devices.channels[k + 2]
        .step_own_mut()
        .unwrap()
        .to_vec()
}

/// (this fork) Every step of every pattern with something of its own, through an .rbsx: the
/// panel, the engine and what is heard are as they were; an .rbs opened after it has nothing.
#[test]
fn a_song_full_of_steps_of_their_own_comes_back_as_it_was() {
    let heard = |h: &mut Harness| {
        h.calls(8);
        h.app.panel.press("transport.play", 0.0);
        h.frame();
        let mut out = vec![0i16; 2 * CALL_FRAMES * 40];
        for c in out.chunks_mut(2 * CALL_FRAMES) {
            h.audio.render_i16(c);
        }
        h.app.panel.press("transport.stop", 0.0);
        h.calls(2);
        out
    };
    let dir = tempfile::tempdir().unwrap();
    let src = root().join("tests/songs/shipped/Calm.rbs");
    let mut h = Harness::new();
    h.open(&src);
    let plain = heard(&mut h);
    assert!(plain.iter().any(|&s| s != 0));
    // every value a step can have, over and over
    for k in 0..2 {
        for i in 0..orb_engine::step_own::LEN {
            let sound = [0, 1, 2][i % 3];
            let lamps = (0..4).fold(0, |v, s| {
                let on = [None, Some(false), Some(true)][i / 3usize.pow(s as u32 + 1) % 3];
                orb_engine::step_own::with_lamp(v, s, on)
            });
            if i % 12 != 0 {
                let (p, step) = ((i / 192) as u8, i / 12 % 16);
                (h.app.panel).put_step_own(k + 2, p, step, i % 12, sound | lamps);
            }
        }
    }
    // more than the queue to the engine holds
    for _ in 0..60 {
        h.calls(1);
    }
    let panel = h.app.panel.step_own.clone();
    for (k, own) in panel.iter().enumerate() {
        assert!(engine_own(&mut h, k) == own[..], "{k}");
    }
    let out = dir.path().join("full.rbsx");
    h.app.command(Cmd::SaveAs);
    h.app.chosen(Mode::SaveSong, out.clone());
    assert!(h.app.errors.is_empty(), "{:?}", h.app.errors);

    let mut again = Vec::new();
    for _ in 0..2 {
        let mut h2 = Harness::new();
        h2.open(&out);
        for _ in 0..60 {
            h2.calls(1);
        }
        assert!(h2.app.panel.step_own == panel);
        for (k, own) in panel.iter().enumerate() {
            assert!(engine_own(&mut h2, k) == own[..], "{k}");
        }
        assert!(!h2.app.doc.modified, "opening is no edit");
        again.push(heard(&mut h2));
        // a plain song after it
        h2.open(&src);
        h2.calls(8);
        for k in 0..2 {
            assert!(engine_own(&mut h2, k).iter().all(|&v| v == 0), "{k}");
            assert!(h2.app.panel.step_own[k].iter().all(|&v| v == 0), "{k}");
        }
    }
    assert!(again[0] == again[1]);
    assert!(again[0] != plain, "the steps' own are not heard");
    // saved as an .rbs, the song is the plain one
    let rbs = dir.path().join("plain.rbs");
    h.app.command(Cmd::SaveAs);
    h.app.chosen(Mode::SaveSong, rbs.clone());
    if h.app.prompting() {
        h.app.format_answer(FormatAnswer::Rbs);
    }
    let mut h3 = Harness::new();
    h3.open(&rbs);
    assert!(heard(&mut h3) == plain);
}

/// (this fork) An .rbsx keeps the drum machines' FLIP faces: which shows, the sounds' pans and
/// effects lamps and a machine's own kit; they come back with the song, and the engine
/// takes the mix.
#[test]
fn an_rbsx_keeps_the_flip_faces_and_a_machines_kit() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    h.open(&song());
    h.app.panel.press("tr909.flip", 0.0);
    h.app.panel.press("tr909f.fx2_3", 0.0);
    h.app.panel.set_knob("tr808f.pan3", 0);
    h.app.use_kit_of(
        0,
        Some(orb_cli::mods::Kit::Mod(root().join("assets/Standard.rbm"))),
    );
    assert!(h.app.errors.is_empty(), "{:?}", h.app.errors);
    h.calls(2);
    assert!(h.app.doc.modified);
    let kept = h.app.gen_state();
    let lamps = kept.voice_mix[1].lamps;
    assert!(kept.flip[1] && lamps[2] == 0b0111 && lamps[3] == 0b1111);
    assert!(kept.voice_mix[0].pan[3] == 0);
    assert!(kept.kits[0].is_some());
    let out = dir.path().join("flip.rbsx");
    h.app.command(Cmd::SaveAs);
    h.app.chosen(Mode::SaveSong, out.clone());
    assert!(h.app.errors.is_empty(), "{:?}", h.app.errors);

    let mut h2 = Harness::new();
    h2.open(&out);
    assert_eq!(h2.app.gen_state(), kept);
    assert!(h2.app.panel.flipped(1) && !h2.app.panel.flipped(0));
    assert!(h2.app.kit_of(0).is_some() && h2.app.kit_of(1).is_none());
    assert!(!h2.app.doc.modified, "opening is no edit");
}

/// (this fork) An .rbsx keeps each 303's sub-oscillator: its level and its song-mode track
/// events, which the song's own tracks (the .rbs part) never carry; they come back with the
/// song, into the knob and the engine. A plain .rbs opens with the sub off.
#[test]
fn an_rbsx_keeps_the_303s_sub_and_its_moves() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    h.open(&song());
    h.app.panel.set_knob("tb303_2.sub", 1000);
    h.calls(2);
    let moves = [(0, 40), (768, 100), (1536, 20)];
    h.app.link.as_mut().unwrap().send_sub(1, 127, &moves);
    h.calls(2);
    let kept = h.app.gen_state();
    assert_eq!(kept.sub, [0, 127]);
    assert_eq!(kept.sub_track, [vec![], moves.to_vec()]);
    let out = dir.path().join("sub.rbsx");
    h.app.command(Cmd::SaveAs);
    h.app.chosen(Mode::SaveSong, out.clone());
    assert!(h.app.errors.is_empty(), "{:?}", h.app.errors);
    // the song's own tracks have no event of the sub's controller
    let file = rbs::Song::parse(&std::fs::read(&out).unwrap()).unwrap();
    assert!(
        file.tracks
            .iter()
            .flat_map(|t| &t.events)
            .all(|e| e.ctrl != orb_engine::tb303::SUB)
    );

    let mut h2 = Harness::new();
    h2.open(&out);
    h2.calls(2);
    assert_eq!(h2.app.gen_state(), kept);
    assert_eq!(h2.app.panel.value("tb303_2.sub"), Some(127));
    let snap = *h2.app.link.as_mut().unwrap().player().snapshot();
    assert_eq!(snap.sub, [0, 127]);
    assert!(!h2.app.doc.modified, "opening is no edit");

    // a plain .rbs: the sub off
    let mut h3 = Harness::new();
    h3.open(&song());
    h3.calls(2);
    assert_eq!(h3.app.gen_state().sub, [0, 0]);
    let snap = *h3.app.link.as_mut().unwrap().player().snapshot();
    assert_eq!(snap.sub, [0, 0]);
}

#[test]
fn an_rbsx_keeps_the_master_limiter_and_its_moves() {
    use orb_engine::frame::{LIMIT, LIMIT_AMT};
    use orb_engine::song::Device;
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    h.open(&song());
    h.app.panel.press("master.limit", 0.0);
    h.app.panel.set_knob("master.limit_amt", 1000);
    // the frame sends them, the next calls play them
    h.calls(2);
    h.calls(2);
    let snap = *h.app.link.as_mut().unwrap().player().snapshot();
    assert_eq!((snap.mixer.limit, snap.mixer.limit_amt), (1, 127));
    let moves = [(0, 127), (768, 30)];
    h.app
        .link
        .as_mut()
        .unwrap()
        .send_fork_track(Device::Mixer, LIMIT_AMT, 127, &moves);
    h.calls(2);
    let kept = h.app.gen_state();
    assert_eq!(kept.limit, [1, 127]);
    assert_eq!(kept.limit_track, [vec![], moves.to_vec()]);
    let out = dir.path().join("limit.rbsx");
    h.app.command(Cmd::SaveAs);
    h.app.chosen(Mode::SaveSong, out.clone());
    assert!(h.app.errors.is_empty(), "{:?}", h.app.errors);
    // the song's own tracks have no event of the limiter's controllers
    let file = rbs::Song::parse(&std::fs::read(&out).unwrap()).unwrap();
    assert!(
        file.tracks
            .iter()
            .flat_map(|t| &t.events)
            .all(|e| e.ctrl != LIMIT && e.ctrl != LIMIT_AMT)
    );

    let mut h2 = Harness::new();
    h2.open(&out);
    h2.calls(2);
    assert_eq!(h2.app.gen_state(), kept);
    assert!(h2.app.panel.toggle_on("master.limit"));
    assert_eq!(h2.app.panel.value("master.limit_amt"), Some(127));
    let snap = *h2.app.link.as_mut().unwrap().player().snapshot();
    assert_eq!((snap.mixer.limit, snap.mixer.limit_amt), (1, 127));
    assert!(!h2.app.doc.modified, "opening is no edit");

    // a plain .rbs: the limiter off
    let mut h3 = Harness::new();
    h3.open(&song());
    h3.calls(2);
    assert_eq!(h3.app.gen_state().limit, [0, 0]);
    assert!(!h3.app.panel.toggle_on("master.limit"));
}

/// This fork: an `.rbsx` keeps the effects slots: which effect each slot holds, the second
/// effects' settings and the channels' knobs of them, and their song-mode moves.
#[test]
fn an_rbsx_keeps_the_effects_slots() {
    use orb_engine::frame::{FX_PCF, SLOT_B, WET_B};
    use orb_engine::song::Device;
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    h.open(&song());
    // a second PCF in the delay's slot, channel 2 hears it, its pattern one up
    h.app.panel.put_slot(0, FX_PCF);
    h.app.panel.set_knob("mixer2.pcf_b", 1000);
    h.app.panel.arrow("pcf_b.pattern_up");
    // and channel 1's EQ: the lows up, the highs down
    h.app.panel.set_knob("mixer1.eq_lo", 1000);
    h.app.panel.set_knob("mixer1.eq_hi", 0);
    // the DIST's kind RECT, the second DIST's AMP
    h.app.panel.press("dist.kind3", 0.0);
    h.app.panel.press("dist_b.kind7", 0.0);
    // a flanger in the COMP's slot, channel 3 sends into it, its TYPE jet
    h.app.panel.put_slot(3, orb_engine::frame::FX_FLA);
    h.app.panel.set_knob("mixer3.fla", 700);
    h.app.panel.arrow("fla.type_up");
    h.calls(2);
    h.calls(2);
    let moves = [(0, 127), (384, 40)];
    h.app
        .link
        .as_mut()
        .unwrap()
        .send_fork_track(Device::Mixer, WET_B + 4, 127, &moves);
    h.calls(2);
    let snap = *h.app.link.as_mut().unwrap().player().snapshot();
    assert_eq!(snap.mixer.slots[0], FX_PCF | SLOT_B, "the second one");
    assert_eq!(snap.mixer.wet_b[1][1], 127);
    assert_eq!(snap.mixer.eq[0], [127, 64, 0]);
    assert_eq!(snap.mixer.dist_kind, [3, 7]);
    assert_eq!(snap.mixer.mods[1][0][1], 2);
    assert!(snap.mixer.mod_send[2][1][0] > 0);
    let kept = h.app.gen_state();
    assert!(
        kept.mixer_fx
            .iter()
            .any(|(g, v, t)| *g == WET_B + 4 && *v == 127 && t == &moves.to_vec())
    );
    let out = dir.path().join("slots.rbsx");
    h.app.command(Cmd::SaveAs);
    h.app.chosen(Mode::SaveSong, out.clone());
    assert!(h.app.errors.is_empty(), "{:?}", h.app.errors);
    // the song's own tracks have none of their events
    let file = rbs::Song::parse(&std::fs::read(&out).unwrap()).unwrap();
    assert!(
        file.tracks[Device::Mixer as usize]
            .events
            .iter()
            .all(|e| !orb_engine::frame::is_fork_mixer(e.ctrl))
    );

    let mut h2 = Harness::new();
    h2.open(&out);
    h2.calls(2);
    h2.calls(2);
    assert_eq!(h2.app.gen_state(), kept);
    let snap2 = *h2.app.link.as_mut().unwrap().player().snapshot();
    assert_eq!(snap2.mixer.slots, snap.mixer.slots);
    assert_eq!(snap2.mixer.wet_b, snap.mixer.wet_b);
    assert_eq!(snap2.mixer.pcf_b, snap.mixer.pcf_b);
    assert_eq!(snap2.mixer.eq, snap.mixer.eq);
    assert_eq!(snap2.mixer.dist_kind, [3, 7]);
    assert_eq!(snap2.mixer.mods, snap.mixer.mods);
    assert_eq!(snap2.mixer.mod_send, snap.mixer.mod_send);
    assert_eq!(h2.app.panel.display("fla.type"), Some(2));
    assert!(h2.app.panel.radio_on("dist.kind3") && !h2.app.panel.radio_on("dist.kind0"));
    assert!(h2.app.panel.radio_on("dist_b.kind7"));
    assert_eq!(h2.app.panel.value("mixer1.eq_lo"), Some(127));
    assert_eq!(h2.app.panel.slot_codes(), snap.mixer.slots);
    assert!(!h2.app.panel.out_of_slots("pcf_b", "freq"));
    assert!(!h2.app.doc.modified, "opening is no edit");

    // a plain .rbs: the original's slots
    let mut h3 = Harness::new();
    h3.open(&song());
    h3.calls(2);
    assert!(h3.app.gen_state().mixer_fx.is_empty());
    assert!(h3.app.panel.radio_on("dist.kind0"));
    assert_eq!(h3.app.panel.slots, orb_engine::frame::DEFAULT_SLOTS);
}

/// This fork: an `.rbsx` keeps the pitch shifter (SHIFT): its slot, its settings and the
/// channels' knobs of it.
#[test]
fn an_rbsx_keeps_the_pitch_shifter() {
    use orb_engine::frame::FX_SHIFT;
    let dir = tempfile::tempdir().unwrap();
    // a new song (pattern mode: a save keeps the live mixer)
    let mut h = Harness::new();
    h.app.panel.put_slot(2, FX_SHIFT);
    // every value another than at first
    for (id, v) in [
        ("shift.tune1", 1000),
        ("shift.vol1", 300),
        ("shift.tune2", 100),
        ("shift.vol2", 500),
        ("shift.spread", 200),
        ("mixer1.shift", 800),
        ("mixer4.shift", 400),
    ] {
        h.app.panel.set_knob(id, v);
    }
    h.calls(2);
    h.calls(2);
    let of = |h: &mut Harness| {
        let m = h.app.link.as_mut().unwrap().player().snapshot().mixer;
        (m.slots, m.shift, m.shift_send)
    };
    let was = of(&mut h);
    assert_eq!(was.0[2], FX_SHIFT);
    let first = orb_engine::shift::DEFAULTS;
    assert!((1..first.len()).all(|p| was.1[p] != first[p]), "{was:?}");
    assert!(was.2[0] > 0 && was.2[3] > 0 && was.2[1] == 0);
    let kept = h.app.gen_state();
    let out = dir.path().join("shift.rbsx");
    h.app.command(Cmd::SaveAs);
    h.app.chosen(Mode::SaveSong, out.clone());
    assert!(h.app.errors.is_empty(), "{:?}", h.app.errors);

    let mut h2 = Harness::new();
    h2.open(&out);
    h2.calls(2);
    h2.calls(2);
    assert_eq!(h2.app.gen_state(), kept);
    assert_eq!(of(&mut h2), was);
    assert_eq!(h2.app.panel.slots, was.0);
    assert!(!h2.app.doc.modified, "opening is no edit");
}

/// This fork: an `.rbsx` keeps the reverb: its slot, its settings and the channels' knobs of
/// it.
#[test]
fn an_rbsx_keeps_the_reverb() {
    use orb_engine::frame::{FX_RVRB, SLOT_B};
    let dir = tempfile::tempdir().unwrap();
    // a new song (pattern mode: a save keeps the live mixer)
    let mut h = Harness::new();
    // a reverb in the DIST's slot, channel 4 sends into it, its TYPE plate, MODE mono
    h.app.panel.put_slot(1, FX_RVRB);
    h.app.panel.set_knob("mixer4.rvrb", 900);
    h.app.panel.arrow("rvrb.type_up");
    h.app.panel.arrow("rvrb.type_up");
    h.app.panel.set_knob("rvrb.size", 1000);
    h.calls(2);
    h.calls(2);
    let snap = *h.app.link.as_mut().unwrap().player().snapshot();
    assert_eq!(snap.mixer.slots[1], FX_RVRB | SLOT_B, "the second one");
    assert_eq!(snap.mixer.rvrb[0][1], 2);
    assert_eq!(snap.mixer.rvrb[0][3], 127);
    assert!(snap.mixer.rvrb_send[3][0] > 0);
    let out = dir.path().join("reverb.rbsx");
    h.app.command(Cmd::SaveAs);
    h.app.chosen(Mode::SaveSong, out.clone());
    assert!(h.app.errors.is_empty(), "{:?}", h.app.errors);

    let mut h2 = Harness::new();
    h2.open(&out);
    h2.calls(2);
    h2.calls(2);
    let snap2 = *h2.app.link.as_mut().unwrap().player().snapshot();
    assert_eq!(snap2.mixer.slots, snap.mixer.slots);
    assert_eq!(snap2.mixer.rvrb, snap.mixer.rvrb);
    assert_eq!(snap2.mixer.rvrb_send, snap.mixer.rvrb_send);
    assert_eq!(h2.app.panel.display("rvrb.type"), Some(2));
    assert!(!h2.app.panel.out_of_slots("rvrb", "size"));
}

/// This fork: an `.rbsx` keeps the delay's TAPE and the COMP's OTT.
#[test]
fn an_rbsx_keeps_the_tape_and_the_ott() {
    let dir = tempfile::tempdir().unwrap();
    // a new song (pattern mode: a save keeps the live mixer)
    let mut h = Harness::new();
    h.app.panel.press("delay.tape", 0.0);
    h.app.panel.press("comp.ott", 0.0);
    h.calls(2);
    h.calls(2);
    let snap = *h.app.link.as_mut().unwrap().player().snapshot();
    assert_eq!((snap.mixer.tape, snap.mixer.ott), ([1, 0], [1, 0]));
    let out = dir.path().join("tape.rbsx");
    h.app.command(Cmd::SaveAs);
    h.app.chosen(Mode::SaveSong, out.clone());
    assert!(h.app.errors.is_empty(), "{:?}", h.app.errors);

    let mut h2 = Harness::new();
    h2.open(&out);
    h2.calls(2);
    h2.calls(2);
    let snap2 = *h2.app.link.as_mut().unwrap().player().snapshot();
    assert_eq!((snap2.mixer.tape, snap2.mixer.ott), ([1, 0], [1, 0]));
    assert!(h2.app.panel.toggle_on("delay.tape") && h2.app.panel.toggle_on("comp.ott"));
}

/// (this fork) An `.rbsx` keeps the channels' sidechain (the SC knob of every COMP face and the
/// 808 / 909 lamp of the 303s').
#[test]
fn an_rbsx_keeps_the_303s_sidechain() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    h.app.panel.press("ccomp2.sc_src", 0.0);
    h.app.link.as_mut().unwrap().send_value("ccomp2.sc", 90);
    h.app.link.as_mut().unwrap().send_value("ccomp4.sc", 40);
    h.calls(2);
    h.calls(2);
    let snap = *h.app.link.as_mut().unwrap().player().snapshot();
    assert_eq!(snap.mixer.sc, [[0, 0], [90, 1], [0, 0], [40, 0]]);
    let out = dir.path().join("sc.rbsx");
    h.app.command(Cmd::SaveAs);
    h.app.chosen(Mode::SaveSong, out.clone());
    assert!(h.app.errors.is_empty(), "{:?}", h.app.errors);

    let mut h2 = Harness::new();
    h2.open(&out);
    h2.calls(2);
    h2.calls(2);
    let snap2 = *h2.app.link.as_mut().unwrap().player().snapshot();
    assert_eq!(snap2.mixer.sc, [[0, 0], [90, 1], [0, 0], [40, 0]]);
    assert!(h2.app.panel.toggle_on("ccomp2.sc_src"));
    assert!(!h2.app.panel.toggle_on("ccomp1.sc_src"));
}

/// This fork: an `.rbsx` keeps GLTCH: its slot, its settings, its steps and the channels' knobs
/// of it; a song without it opens with a new one.
#[test]
fn an_rbsx_keeps_the_glitch() {
    use orb_engine::frame::FX_GLITCH;
    use orb_engine::glitch::{Cell, Glitch, SEND, ctrl};
    use orb_engine::song::Device;
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new();
    let plain = dir.path().join("plain.rbsx");
    h.app.command(Cmd::SaveAs);
    h.app.chosen(Mode::SaveSong, plain.clone());
    h.app.panel.put_slot(2, FX_GLITCH);
    h.app.panel.put_slot(3, FX_GLITCH);
    let mut g = Glitch {
        on: false,
        send: [127, 0, 3, 64],
        ..Default::default()
    };
    g.cells[4] = Cell {
        len: 2,
        size: 5,
        stutter: true,
        gate: 90,
        ..Cell::default()
    };
    g.cells[20] = Cell {
        len: 12,
        size: 12,
        chance: 40,
        ..Cell::default()
    };
    g.cells[60] = Cell {
        len: 4,
        size: 3,
        ..Cell::default()
    };
    let mut g2 = Glitch {
        send: [0, 0, 127, 0],
        ..Default::default()
    };
    g2.cells[0] = Cell {
        len: 1,
        size: 1,
        stutter: true,
        gate: 30,
        ..Cell::default()
    };
    // as a song gives them, and channel 3's knob of the second one moves in song mode
    let gate = ctrl(1, SEND + 2);
    let track = [(0, 30), (768, 100)];
    for (i, g) in [g, g2].into_iter().enumerate() {
        h.app.panel.put_glitch(i, &g);
        h.app.link.as_mut().unwrap().send_glitch(i, g);
    }
    h.app
        .link
        .as_mut()
        .unwrap()
        .send_fork_track(Device::Delay, gate, 127, &track);
    h.calls(2);
    h.calls(2);
    let kept = h.app.gen_state();
    assert_eq!(kept.glitch, [g, g2]);
    assert_eq!(kept.glitch_track, [(gate, track.to_vec())]);
    let out = dir.path().join("glitch.rbsx");
    h.app.command(Cmd::SaveAs);
    h.app.chosen(Mode::SaveSong, out.clone());
    assert!(h.app.errors.is_empty(), "{:?}", h.app.errors);

    let mut h2 = Harness::new();
    let none = [Glitch::default(); 2];
    for (path, want) in [(&out, [g, g2]), (&plain, none), (&out, [g, g2])] {
        h2.open(path);
        h2.calls(2);
        h2.calls(2);
        assert_eq!(h2.app.gen_state().glitch, want);
        assert_eq!(h2.audio.current_mut().frame.glitch, want);
        assert!(!h2.app.doc.modified, "opening is no edit");
    }
    assert_eq!(h2.app.gen_state(), kept);
    // a plain .rbs has none of it
    let rbs = dir.path().join("glitch.rbs");
    h2.app.command(Cmd::SaveAs);
    h2.app.chosen(Mode::SaveSong, rbs.clone());
    let song = rbs::Song::parse(&std::fs::read(&rbs).unwrap()).unwrap();
    assert!(
        song.tracks[Device::Delay as usize]
            .events
            .iter()
            .all(|e| e.ctrl < 64)
    );
}
