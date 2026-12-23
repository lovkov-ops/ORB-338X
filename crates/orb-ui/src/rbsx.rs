//! The `.rbsx` song: an RBS 4.2 song (`.rbs`) with one more chunk, `OGEN`, that keeps the
//! GENERATE menu's settings (`generate.rs`): each bass synth's scale and key note, the buttons
//! chosen in RANDOM, ALTER and MOVE, and which of those rows are green.
//!
//! The chunk sits directly under `RB40`, after the song's own chunks, where the `rbs` crate
//! keeps any chunk it does not know; so everything that reads songs (the engine, `orb`, File >
//! Info, the export) reads an `.rbsx` as the song it holds. The chunk is taken out of the song
//! when it is read, whatever the file's name, and written only into an `.rbsx`: an `.rbs` that
//! the app saves stays a plain RBS 4.2 song for ReBirth and other programs.
//!
//! The chunk's body is text, one `name=value` per line under a first line naming the format
//! and its version, so a later version can add settings and still read this one's. Names it
//! does not know are skipped; a scale or key note that no longer fits is left out.

use std::path::Path;

use eframe::egui::{Color32, Context, Frame, Id, Key, Modal, Modifiers};

use crate::app::App;
use crate::automation::{BEND, Key as LaneKey, LAST_POINT, Lane, Point, Shape, can_have};
use crate::browser::{Browser, Mode};
use crate::dialog_style as style;
use crate::generate::Op;
use crate::lfo;
use crate::random::{MOVES, PARAMS};
use crate::scale::{KEYS, SCALES, ScaleKeys};
use orb_engine::frame::voices::{self, VoiceMix};
use orb_engine::glitch::{
    COUNT as GLITCHES, Cell, FIRST_CHANCE, FIRST_GATE, FIRST_RANGE, Glitch, SIZES,
};
use orb_engine::seq::top_value;
use orb_engine::song::Device;
use orb_engine::{step_fx, step_own};

/// The drum machines' names in the chunk (this fork's FLIP faces).
const DRUMS: [&str; 2] = ["tr808", "tr909"];

/// The chunk's tag.
pub const TAG: [u8; 4] = *b"OGEN";
/// The first line of the chunk's body: the format and its version.
/// Version 2 (this fork): the compressor is each channel's own, no slot's
/// ([`move_comp_to_channels`]).
const HEADER: &str = "ORB-338X GENERATE 2";
/// The file extension of a song with the GENERATE settings.
pub const EXTENSION: &str = "rbsx";

/// What the GENERATE menu keeps of both synths (`App::gen_state`), and the LFOs' settings of
/// their five large knobs (lfo.rs).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GenState {
    pub scale_keys: ScaleKeys,
    /// Indexed by row (`Op`), synth, button.
    pub sel: [[[bool; 5]; 2]; 3],
    /// Indexed by row (`Op`), synth: the row's action is green.
    pub done: [[bool; 2]; 3],
    /// Whether GENERATE has run on each synth (ALTER and SHIFT wait for it).
    pub generated: [bool; 2],
    /// The 303s play the "Screaming" sound (this fork; the RBS part then says ReBirth 2.0).
    pub analog: bool,
    /// And that sound is the "Cutting" (an older version plays the Screaming).
    pub ladder: bool,
    /// The mixer channels' SOLO and MUTE buttons (this fork; the RBS part keeps only whether a
    /// channel plays).
    pub mix_solo: [bool; 4],
    pub mix_mute: [bool; 4],
    /// Each synth's LFOs, by knob (`lfo::PARAMS`).
    pub lfo: [[LfoState; 5]; 2],
    /// The 808's and the 909's FLIP faces (this fork): whether each shows, its sounds' pans
    /// and effects switches, and the drum machine's own kit (the INFO name of a mod, or
    /// "Standard"; `None`: the song's kit).
    pub flip: [bool; 2],
    pub voice_mix: [VoiceMix; 2],
    pub kits: [Option<String>; 2],
    /// The GLTCHes' settings (the pattern-mode values) and steps (this fork).
    pub glitch: [Glitch; GLITCHES],
    /// The song-mode events of their settings, the delay's controllers
    /// (`orb_engine::glitch::ctrl`), `(tick, value)`: a controller's when it has any, in
    /// controller order.
    pub glitch_track: Vec<(u8, Vec<(i32, u8)>)>,
    /// The 808's and the 909's sounds' SOLO and MUTE lamps (this fork), by instrument index
    /// (1 BD .. 11).
    pub drum_solo: [[bool; 12]; 2],
    pub drum_mute: [[bool; 12]; 2],
    /// What the 808's and the 909's steps have of their own (`orb_engine::step_own`), every
    /// pattern's; empty for nothing.
    pub step_own: [Vec<u16>; 2],
    /// The effects lamps of the 303s' steps (`orb_engine::step_fx`), every pattern's; empty for
    /// none off.
    pub step_fx: [Vec<u8>; 2],
    /// Each synth's sub-oscillator (this fork): its level (0..=127, the pattern-mode value)
    /// and the song-mode track's events, `(tick, level)` in tick order. No `.rbs` controller
    /// is theirs, so only an `.rbsx` keeps them.
    pub sub: [u8; 2],
    pub sub_track: [Vec<(i32, u8)>; 2],
    /// The master's limiter (this fork): its LIMIT key (0 off, 1 on) and AMT knob (0..=127),
    /// the pattern-mode values, and their song-mode tracks' events, as `sub` and `sub_track`.
    pub limit: [u8; 2],
    pub limit_track: [Vec<(i32, u8)>; 2],
    /// The effects slots (this fork): each mixer controller of theirs that is not at a new
    /// song's value or has song-mode events (`crate::link::fork_mixer_ids`): the controller,
    /// its pattern-mode value and its track's events, in controller order. And the other
    /// controllers of this fork's that have events (`crate::link::song_mixer_ids`).
    pub mixer_fx: Vec<FxSetting>,
    /// The arranger's automation (this fork, automation.rs): the parameters' points and the
    /// events under them (the song's tracks have what these make).
    pub lanes: Vec<(LaneKey, Lane)>,
    /// An older file (version 1), whose effects slots held the compressor: `mixer_fx` is
    /// still to be moved to the channels' compressors ([`move_comp_to_channels`]).
    pub comp_in_slots: bool,
}

/// One mixer controller of the effects slots an `.rbsx` keeps ([`GenState::mixer_fx`]): the
/// controller, its value and its song-mode track's events `(tick, value)`.
pub type FxSetting = (u8, u8, Vec<(i32, u8)>);

/// The names of the master's limiter's two values in an `.rbsx` (this fork): LIMIT, AMT.
const LIMIT_KEYS: [&str; 2] = ["master.limit", "master.limit_amt"];

/// A song-mode track's events as an `.rbsx` writes them: `tick:value,...`.
fn track_text(track: &[(i32, u8)]) -> String {
    let list: Vec<String> = track.iter().map(|(t, v)| format!("{t}:{v}")).collect();
    list.join(",")
}

/// A track's events from their text, leniently: an event that does not parse, or a tick below
/// 0 or between positions (24 ticks), is left out; values above `top` are `top`; tick order.
fn track_of(text: &str, top: u8) -> Vec<(i32, u8)> {
    let mut track: Vec<(i32, u8)> = text
        .split(',')
        .filter_map(|e| {
            let (t, l) = e.trim().split_once(':')?;
            let t: i32 = t.trim().parse().ok()?;
            let l: u32 = l.trim().parse().ok()?;
            // the engine's ticks: positions of 24 ticks, not below 0
            (t >= 0 && t % 24 == 0).then_some((t, l.min(top.into()) as u8))
        })
        .collect();
    track.sort_by_key(|&(t, _)| t);
    track
}

/// The automation's lines in an `.rbsx`: `auto.<device>.<controller>`.
const LANE: &str = "auto.";

/// A lane's points as an `.rbsx` writes them, `tick:value:shape,...`: a line's bend, `h` a
/// value that stays, `u` what is under the points.
fn points_text(points: &[Point]) -> String {
    let one = |p: &Point| {
        let shape = match p.shape {
            Shape::Line(b) => b.to_string(),
            Shape::Hold => "h".into(),
            Shape::Under => "u".into(),
        };
        format!("{}:{}:{shape}", p.tick, p.value)
    };
    points.iter().map(one).collect::<Vec<_>>().join(",")
}

/// A lane's points from their text, leniently, as [`track_of`].
fn points_of(text: &str, top: u8) -> Vec<Point> {
    let one = |e: &str| {
        let mut f = e.trim().split(':');
        let tick: i32 = f.next()?.trim().parse().ok()?;
        let value: u32 = f.next()?.trim().parse().ok()?;
        let shape = match f.next()?.trim() {
            "h" => Shape::Hold,
            "u" => Shape::Under,
            b => Shape::Line(b.parse::<i8>().ok()?.clamp(-BEND, BEND)),
        };
        let fits = (0..=LAST_POINT).contains(&tick) && tick % 24 == 0;
        fits.then_some(Point {
            tick,
            value: value.min(top.into()) as u8,
            shape,
        })
    };
    let mut points: Vec<Point> = text.split(',').filter_map(one).collect();
    points.sort_by_key(|p| p.tick);
    // two at a place at most (a jump)
    let mut i = 2;
    while i < points.len() {
        if points[i].tick == points[i - 2].tick {
            points.remove(i);
        } else {
            i += 1;
        }
    }
    points
}

/// An LFO's settings: its RATE and AMOUNT knobs' values (0..=127) and its buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LfoState {
    pub rate: u8,
    pub amount: u8,
    pub mode: lfo::Mode,
}

impl Default for LfoState {
    fn default() -> Self {
        Self {
            rate: lfo::RATE_DEFAULT,
            amount: lfo::AMOUNT_DEFAULT,
            mode: lfo::Mode::default(),
        }
    }
}

impl GenState {
    /// A new song's: the 303s play the "Cutting" sound.
    pub fn new_song() -> Self {
        Self {
            analog: true,
            ladder: true,
            ..Self::default()
        }
    }

    /// Whether nothing is set: a song like that needs no chunk.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Whether `path` names an `.rbsx` song (any case).
pub fn is_rbsx(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
}

fn op_name(op: Op) -> &'static str {
    match op {
        Op::Random => "random",
        Op::Alter => "alter",
        Op::Move => "move",
    }
}

/// The chunk's body for `state`.
pub fn encode(state: &GenState) -> Vec<u8> {
    let mut lines = vec![HEADER.to_string()];
    lines.push(format!("song.analog={}", state.analog as u8));
    lines.push(format!("song.ladder={}", state.ladder as u8));
    for synth in 0..2 {
        let c = state.scale_keys.get(synth);
        let n = synth + 1;
        lines.push(format!(
            "baze{n}.scale={}",
            c.scale.map_or("", |s| SCALES[s].0)
        ));
        lines.push(format!("baze{n}.key={}", c.key.map_or("", |k| KEYS[k])));
        for op in Op::ALL {
            let names = if op == Op::Move { MOVES } else { PARAMS };
            let on: Vec<&str> = (0..5)
                .filter(|&i| state.sel[op as usize][synth][i])
                .map(|i| names[i])
                .collect();
            lines.push(format!("baze{n}.{}={}", op_name(op), on.join(",")));
            let done = state.done[op as usize][synth] as u8;
            lines.push(format!("baze{n}.{}.done={done}", op_name(op)));
        }
        lines.push(format!(
            "baze{n}.generated={}",
            state.generated[synth] as u8
        ));
        for (param, name) in lfo::PARAMS.iter().enumerate() {
            let l = state.lfo[synth][param];
            lines.push(format!("baze{n}.{name}.lfo={}", l.rate));
            lines.push(format!("baze{n}.{name}.amount={}", l.amount));
            lines.push(format!("baze{n}.{name}.sync={}", l.mode.sync as u8));
            let shape = match l.mode.shape {
                lfo::Shape::Sine => "sine",
                lfo::Shape::SampleHold => "sh",
            };
            lines.push(format!("baze{n}.{name}.shape={shape}"));
        }
        lines.push(format!("baze{n}.sub={}", state.sub[synth]));
        lines.push(format!(
            "baze{n}.sub.track={}",
            track_text(&state.sub_track[synth])
        ));
        // the steps' effects lamps, a line a pattern: `step:lamps,...` (a bit a slot off)
        for (p, fx) in state.step_fx[synth].chunks(16).enumerate() {
            let set = fx.iter().enumerate().filter(|(_, v)| **v != 0);
            let list: Vec<String> = set.map(|(s, v)| format!("{s}:{v}")).collect();
            if !list.is_empty() {
                lines.push(format!("baze{n}.fx{p}={}", list.join(",")));
            }
        }
    }
    // the master's limiter
    for (i, key) in LIMIT_KEYS.into_iter().enumerate() {
        lines.push(format!("{key}={}", state.limit[i]));
        lines.push(format!("{key}.track={}", track_text(&state.limit_track[i])));
    }
    // the effects slots, by their panel ids
    use orb_engine::frame::{SLOT, fx_in};
    let mut names = crate::link::fork_mixer_ids();
    names.extend(crate::link::song_mixer_ids());
    for (g, v, track) in &state.mixer_fx {
        if let Some((id, _)) = names.iter().find(|x| x.1 == *g) {
            // a slot's effect alone, for the versions that do not know which one of two it is,
            // and then with it
            let is_slot = (SLOT..SLOT + 4).contains(g);
            let marked = |v: &u8| is_slot && *v != fx_in(*v);
            if marked(v) || track.iter().any(|e| marked(&e.1)) {
                lines.push(format!("{id}.held={v}"));
                lines.push(format!("{id}.held.track={}", track_text(track)));
                let plain: Vec<(i32, u8)> = track.iter().map(|e| (e.0, fx_in(e.1))).collect();
                lines.push(format!("{id}={}", fx_in(*v)));
                lines.push(format!("{id}.track={}", track_text(&plain)));
                continue;
            }
            lines.push(format!("{id}={v}"));
            lines.push(format!("{id}.track={}", track_text(track)));
        }
    }
    for c in 0..4 {
        let n = c + 1;
        lines.push(format!("mixer{n}.solo={}", state.mix_solo[c] as u8));
        lines.push(format!("mixer{n}.mute={}", state.mix_mute[c] as u8));
    }
    // the drum machines' FLIP faces: 11 pans (0..127) and 11 sounds' effects lamps (bit s the
    // lamp of slot s, 0..15), BD first
    for (k, dev) in DRUMS.into_iter().enumerate() {
        let m = &state.voice_mix[k];
        let pans: Vec<String> = m.pan[1..12].iter().map(|p| p.to_string()).collect();
        let lamps: Vec<String> = m.lamps[1..12].iter().map(|l| l.to_string()).collect();
        lines.push(format!("{dev}.flip={}", state.flip[k] as u8));
        lines.push(format!("{dev}.pan={}", pans.join(",")));
        lines.push(format!("{dev}.lamps={}", lamps.join(",")));
        // each sound's SOLO and MUTE lamp, 0 or 1, BD first
        let bits = |b: &[bool; 12]| {
            let v: Vec<&str> = b[1..12]
                .iter()
                .map(|&b| if b { "1" } else { "0" })
                .collect();
            v.join(",")
        };
        lines.push(format!("{dev}.solo={}", bits(&state.drum_solo[k])));
        lines.push(format!("{dev}.mute={}", bits(&state.drum_mute[k])));
        lines.push(format!(
            "{dev}.kit={}",
            state.kits[k].as_deref().unwrap_or("")
        ));
        // what the steps have of their own, a line a pattern: `step:sound:value,...`
        for (p, own) in state.step_own[k].chunks(192).enumerate() {
            let set = own.iter().enumerate().filter(|(_, v)| **v != 0);
            let list: Vec<String> = set
                .map(|(i, v)| format!("{}:{}:{v}", i / 12, i % 12))
                .collect();
            if !list.is_empty() {
                lines.push(format!("{dev}.own{p}={}", list.join(",")));
            }
        }
    }
    for (i, g) in state.glitch.iter().enumerate() {
        if *g != Glitch::default() {
            lines.extend(glitch_lines(i, g));
        }
    }
    for (ctrl, track) in &state.glitch_track {
        if let Some(id) = glitch_ctrl_id(*ctrl) {
            lines.push(format!("{id}.track={}", track_text(track)));
        }
    }
    for ((d, ctrl), lane) in &state.lanes {
        let key = format!("{LANE}{d}.{ctrl}");
        lines.push(format!("{key}={}", points_text(&lane.points)));
        lines.push(format!("{key}.under={}", track_text(&lane.under)));
    }
    let mut body = lines.join("\n").into_bytes();
    body.push(b'\n');
    // IFF chunks are an even number of bytes
    if body.len() % 2 == 1 {
        body.push(b'\n');
    }
    body
}

/// The panel's id of a GLTCH controller of the delay's (`glitch.on`, `mixer2.glitch_b`); none
/// for 1 to 3, CHANCE, 32 and GATE before the steps had their own and the bars went by the steps
/// (a song's events of them go).
fn glitch_ctrl_id(ctrl: u8) -> Option<String> {
    use crate::glitch_ui::{id, send_id};
    use orb_engine::glitch::{ON, SEND};
    let (i, p) = orb_engine::glitch::of_ctrl(ctrl)?;
    Some(match p {
        ON => id(i, "on"),
        _ if p >= SEND => send_id(i, (p - SEND) as usize),
        _ => return None,
    })
}

/// GLTCH `i`'s lines: its switches and knobs, then its steps, `sixteenth:length:size,...`, a
/// Stutter's with `:S` after its size, then its CHANCE (`:C90`), GATE (`:G40`) and RANGE (`:R5`)
/// when they are not a new step's.
fn glitch_lines(i: usize, g: &Glitch) -> Vec<String> {
    use crate::glitch_ui::{id, send_id};
    let cells = g.cells.iter().enumerate().filter(|(_, c)| c.len > 0);
    let cells: Vec<String> = cells
        .map(|(at, c)| {
            let size = SIZES.get(c.size as usize).map_or("", |s| s.0);
            let mut e = format!("{at}:{}:{size}", c.len);
            if c.stutter {
                e.push_str(":S");
            }
            if c.chance != FIRST_CHANCE {
                e.push_str(&format!(":C{}", c.chance));
            }
            if c.gate != FIRST_GATE {
                e.push_str(&format!(":G{}", c.gate));
            }
            if c.range != FIRST_RANGE {
                e.push_str(&format!(":R{}", c.range));
            }
            e
        })
        .collect();
    let mut lines = vec![format!("{}={}", id(i, "on"), g.on as u8)];
    lines.extend((0..4).map(|c| format!("{}={}", send_id(i, c), g.send[c])));
    lines.push(format!("{}={}", id(i, "steps"), cells.join(",")));
    lines
}

/// What [`glitch_lines`] wrote of GLTCH `i`; a setting not there is a new song's.
fn glitch_of<'a>(i: usize, get: impl Fn(&str) -> Option<&'a str>) -> Glitch {
    use crate::glitch_ui::{id, send_id};
    let mut g = Glitch::default();
    let flag = |key: &str, new: bool| get(key).map_or(new, |v| v == "1");
    let knob = |key: &str, new: u8| get(key).and_then(|v| v.parse().ok()).unwrap_or(new);
    g.on = flag(&id(i, "on"), g.on);
    // (a song of the first GLTCH: one switch for all its steps; of the second: one CHANCE and
    // one GATE for all)
    let all = flag(&id(i, "stutter"), false);
    let chance = knob(&id(i, "chance"), FIRST_CHANCE);
    let gate = knob(&id(i, "gate"), FIRST_GATE);
    // (of the second, 32 off: the second bar's steps were not heard)
    let one_bar = get(&id(i, "long")) == Some("0");
    for c in 0..4 {
        g.send[c] = knob(&send_id(i, c), g.send[c]);
    }
    for e in get(&id(i, "steps")).unwrap_or("").split(',') {
        let f: Vec<&str> = e.split(':').map(str::trim).collect();
        let [at, len, size, ref rest @ ..] = f[..] else {
            continue;
        };
        let mut c = Cell {
            stutter: all,
            chance,
            gate,
            ..Cell::default()
        };
        let mut own_chance = false;
        for r in rest {
            let n = |v: &str| v.parse().ok();
            match r.split_at_checked(1) {
                Some(("S", "")) => c.stutter = true,
                Some(("C", v)) => {
                    c.chance = n(v).unwrap_or(c.chance);
                    own_chance = true;
                }
                Some(("G", v)) => c.gate = n(v).unwrap_or(c.gate),
                Some(("R", v)) => c.range = n(v).unwrap_or(c.range),
                _ => {}
            }
        }
        // (a Stutter's step had no CHANCE before this fork gave it one: one CHANCE for all the
        // steps was a Repeater's)
        if c.stutter && !own_chance {
            c.chance = FIRST_CHANCE;
        }
        if let Some(cell) = at.parse().ok().and_then(|at: usize| g.cells.get_mut(at))
            && let Ok(len) = len.parse()
            && let Some(size) = SIZES.iter().position(|s| s.0 == size)
        {
            *cell = Cell {
                len,
                size: size as u8,
                ..c
            };
        }
    }
    if one_bar {
        g.cells[orb_engine::glitch::PAGE..].fill(Cell::default());
    }
    g.valid()
}

/// The settings of a chunk's body; None when it is not this format.
pub fn decode(body: &[u8]) -> Option<GenState> {
    let text = std::str::from_utf8(body).ok()?;
    let mut lines = text.lines();
    let header = lines.next()?.trim();
    let version: u32 = header.strip_prefix("ORB-338X GENERATE ")?.parse().ok()?;
    if version < 1 {
        return None;
    }
    let values: Vec<(&str, &str)> = lines
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim(), v.trim()))
        .collect();
    let get = |name: &str| values.iter().find(|(k, _)| *k == name).map(|(_, v)| *v);
    let mut state = GenState {
        comp_in_slots: version < 2,
        analog: get("song.analog") == Some("1"),
        // a song of an earlier version with one of the two sounds this one replaced plays it;
        // one with the Screaming's variant plays the Screaming
        ladder: ["song.ladder", "song.analog_circuit"]
            .map(get)
            .contains(&Some("1")),
        ..Default::default()
    };
    // BAZE 1 first: BAZE 2 is checked against it
    for synth in 0..2 {
        let n = synth + 1;
        let scale = get(&format!("baze{n}.scale"))
            .and_then(|v| SCALES.iter().position(|(name, _)| *name == v));
        let key = get(&format!("baze{n}.key")).and_then(|v| KEYS.iter().position(|k| *k == v));
        if let Some(s) = scale {
            state.scale_keys.set_scale(synth, s);
            if let Some(k) = key {
                state.scale_keys.set_key(synth, k);
            }
        }
        for op in Op::ALL {
            let names = if op == Op::Move { MOVES } else { PARAMS };
            if let Some(v) = get(&format!("baze{n}.{}", op_name(op))) {
                for item in v.split(',').map(str::trim) {
                    if let Some(i) = names.iter().position(|x| *x == item) {
                        state.sel[op as usize][synth][i] = true;
                        // MOVE has one button on at most: the first one named
                        if op == Op::Move {
                            break;
                        }
                    }
                }
            }
            state.done[op as usize][synth] =
                get(&format!("baze{n}.{}.done", op_name(op))) == Some("1");
        }
        // an older file without it: GENERATE ran if its row was done
        state.generated[synth] = get(&format!("baze{n}.generated")) == Some("1")
            || state.done[Op::Random as usize][synth];
        for (param, name) in lfo::PARAMS.iter().enumerate() {
            let l = &mut state.lfo[synth][param];
            let key = |field: &str| format!("baze{n}.{name}.{field}");
            let num = |field: &str, d: u8| {
                get(&key(field))
                    .and_then(|v| v.parse::<u8>().ok())
                    .map_or(d, |v| v.min(127))
            };
            l.rate = num("lfo", lfo::RATE_DEFAULT);
            l.amount = num("amount", lfo::AMOUNT_DEFAULT);
            l.mode.sync = get(&key("sync")) == Some("1");
            l.mode.shape = match get(&key("shape")) {
                Some("sh") => lfo::Shape::SampleHold,
                _ => lfo::Shape::Sine,
            };
        }
        state.sub[synth] = get(&format!("baze{n}.sub"))
            .and_then(|v| v.parse::<u32>().ok())
            .map_or(0, |v| v.min(127) as u8);
        if let Some(v) = get(&format!("baze{n}.sub.track")) {
            state.sub_track[synth] = track_of(v, 127);
        }
        for p in 0..32 {
            let text = get(&format!("baze{n}.fx{p}")).unwrap_or("");
            for e in text.split(',') {
                let f: Vec<usize> = e.split(':').filter_map(|v| v.trim().parse().ok()).collect();
                if let [step, v] = f[..]
                    && let Some(at) = step_fx::at(p, step)
                    && let Ok(v) = u8::try_from(v)
                    && step_fx::valid(v) != 0
                {
                    state.step_fx[synth].resize(step_fx::LEN, 0);
                    state.step_fx[synth][at] = step_fx::valid(v);
                }
            }
        }
    }
    // the master's limiter (an older file without it: off)
    for (i, key) in LIMIT_KEYS.into_iter().enumerate() {
        let max = if i == 0 { 1 } else { 127 };
        state.limit[i] = get(key)
            .and_then(|v| v.parse::<u32>().ok())
            .map_or(0, |v| v.min(max) as u8);
        if let Some(v) = get(&format!("{key}.track")) {
            state.limit_track[i] = track_of(v, 127)
                .into_iter()
                .map(|(t, v)| (t, v.min(max as u8)))
                .collect();
        }
    }
    // the effects slots (an older file without them: a new song's)
    for (id, g) in crate::link::fork_mixer_ids() {
        let held = format!("{id}.held");
        let id = if get(&held).is_some() { held } else { id };
        let Some(v) = get(&id).and_then(|v| v.parse::<u32>().ok()) else {
            continue;
        };
        let track = get(&format!("{id}.track"))
            .map(|t| track_of(t, 127))
            .unwrap_or_default();
        state.mixer_fx.push((g, v.min(127) as u8, track));
    }
    // and what else the song moves
    for (id, g) in crate::link::song_mixer_ids() {
        let Some(v) = get(&id).and_then(|v| v.parse::<u32>().ok()) else {
            continue;
        };
        let top = top_value(Device::Mixer, g);
        let track = get(&format!("{id}.track"))
            .map(|t| track_of(t, top))
            .unwrap_or_default();
        if !track.is_empty() {
            let v = v.min(top.into()) as u8;
            state.mixer_fx.push((g, v, track));
        }
    }
    state.mixer_fx.sort_by_key(|x| x.0);
    for c in 0..4 {
        let n = c + 1;
        state.mix_solo[c] = get(&format!("mixer{n}.solo")) == Some("1");
        state.mix_mute[c] = get(&format!("mixer{n}.mute")) == Some("1");
    }
    for (k, dev) in DRUMS.into_iter().enumerate() {
        state.flip[k] = get(&format!("{dev}.flip")) == Some("1");
        let m = &mut state.voice_mix[k];
        if let Some(v) = get(&format!("{dev}.pan")) {
            for (i, p) in v.split(',').take(11).enumerate() {
                if let Ok(p) = p.trim().parse::<u8>() {
                    m.pan[i + 1] = p.min(127);
                }
            }
        }
        if let Some(v) = get(&format!("{dev}.lamps")) {
            for (i, l) in v.split(',').take(11).enumerate() {
                if let Ok(l) = l.trim().parse::<u8>() {
                    m.lamps[i + 1] = l & voices::ALL;
                }
            }
        } else if let Some(v) = get(&format!("{dev}.fx")) {
            // the older files: one FX key a sound, on as every lamp on
            for (i, f) in v.split(',').take(11).enumerate() {
                m.lamps[i + 1] = if f.trim() == "0" { 0 } else { voices::ALL };
            }
        }
        for (key, lit) in [
            ("solo", &mut state.drum_solo[k]),
            ("mute", &mut state.drum_mute[k]),
        ] {
            if let Some(v) = get(&format!("{dev}.{key}")) {
                for (i, b) in v.split(',').take(11).enumerate() {
                    lit[i + 1] = b.trim() == "1";
                }
            }
        }
        state.kits[k] = get(&format!("{dev}.kit"))
            .filter(|v| !v.is_empty())
            .map(String::from);
    }
    state.glitch = std::array::from_fn(|i| glitch_of(i, get));
    for i in 0..GLITCHES {
        for p in 0..orb_engine::glitch::PARAMS {
            let ctrl = orb_engine::glitch::ctrl(i, p);
            let track = glitch_ctrl_id(ctrl)
                .and_then(|id| get(&format!("{id}.track")))
                .map(|t| track_of(t, orb_engine::glitch::value_of(p, 127)))
                .unwrap_or_default();
            if !track.is_empty() {
                state.glitch_track.push((ctrl, track));
            }
        }
    }
    for (k, dev) in DRUMS.into_iter().enumerate() {
        for p in 0..32 {
            let text = get(&format!("{dev}.own{p}")).unwrap_or("");
            for e in text.split(',') {
                let f: Vec<usize> = e.split(':').filter_map(|v| v.trim().parse().ok()).collect();
                if let [step, inst, v] = f[..]
                    && inst > 0
                    && let Some(at) = step_own::at(p, step, inst)
                    && let Ok(v) = u16::try_from(v)
                    && step_own::valid(v) != 0
                {
                    state.step_own[k].resize(step_own::LEN, 0);
                    state.step_own[k][at] = step_own::valid(v);
                }
            }
        }
    }
    for (name, text) in &values {
        let Some((d, ctrl)) = name
            .strip_prefix(LANE)
            .and_then(|k| k.split_once('.'))
            .and_then(|(d, c)| Some((d.parse().ok()?, c.parse().ok()?)))
        else {
            continue;
        };
        let Some(dev) = crate::automation::device(d) else {
            continue;
        };
        let top = top_value(dev, ctrl);
        let points = points_of(text, top);
        let mut under = get(&format!("{name}.under"))
            .map(|t| track_of(t, top))
            .unwrap_or_default();
        // every lane has its value at the song's start
        if under.first().is_none_or(|e| e.0 > 0) {
            under.insert(0, (0, 0));
        }
        if can_have((d, ctrl)) && !points.is_empty() {
            state.lanes.push(((d, ctrl), Lane { points, under }));
        }
    }
    Some(state)
}

/// An older file's effects slots (version 1, where the compressor was one of the slots' effects)
/// as this version's: the channels that heard the compressor get their own with its settings,
/// `comp` the song's compressor's ON, AMOUNT and THRES (its RATIO and THRES), and the slot
/// that held it holds the reverb. The song's channel (`comp_id` 2..5 channel 1..4) keeps the
/// song's compressor; channels that heard only the second compressor get its settings. The
/// channels' COMP knobs (the wet amounts), the compressor on more channels and the second
/// compressor go. True when no slot held the compressor: the song's compressor on a channel
/// was not heard, and is to be off.
pub fn move_comp_to_channels(fx: &mut Vec<FxSetting>, comp_id: u8, comp: [u8; 3]) -> bool {
    use orb_engine::frame::{
        CCOMP, COMP_B, DEFAULT_SLOTS, FX_COMP, FX_DELAY, FX_DIST, FX_PCF, FX_RVRB, MORE,
        MixerParams, OTT, SLOT, WET, WET_B,
    };
    let new = MixerParams::default();
    let get = |fx: &[FxSetting], g: u8| {
        fx.iter()
            .find(|x| x.0 == g)
            .map_or_else(|| new.fork(g).unwrap_or(0), |x| x.1)
    };
    // the older files' slots: DELAY, DIST, PCF, COMP
    let old = [FX_DELAY, FX_DIST, FX_PCF, FX_COMP];
    let slots: [u8; 4] = std::array::from_fn(|s| {
        fx.iter()
            .find(|x| x.0 == SLOT + s as u8)
            .map_or(old[s], |x| x.1)
    });
    let comps = slots.iter().filter(|&&f| f == FX_COMP).count();
    let ott = [get(fx, OTT), get(fx, OTT + 1)];
    let comp_b = [get(fx, COMP_B), get(fx, COMP_B + 1), get(fx, COMP_B + 2)];
    let more: [bool; 4] = std::array::from_fn(|c| get(fx, MORE + 2 * c as u8 + 1) != 0);
    let wet_b: [u8; 4] = std::array::from_fn(|c| get(fx, WET_B + 3 * c as u8 + 2));
    let song = |c: usize| comp_id == c as u8 + 2;
    let mut own = [None; 4];
    for c in 0..4 {
        if song(c) {
            continue;
        }
        if comps >= 1 && more[c] && comp[0] != 0 {
            own[c] = Some([1, comp[1], comp[2], ott[0]]);
        } else if comps >= 2 && wet_b[c] > 0 && comp_b[0] != 0 {
            own[c] = Some([1, comp_b[1], comp_b[2], ott[1]]);
        }
    }
    // the older compressor's controllers go; the slots' compressor is the reverb
    let gone = |g: u8| {
        (0..4u8).any(|c| g == WET + 3 * c + 2 || g == MORE + 2 * c + 1 || g == WET_B + 3 * c + 2)
            || (COMP_B..COMP_B + 3).contains(&g)
            || g == OTT + 1
            || (CCOMP..CCOMP + 16).contains(&g)
    };
    fx.retain(|x| !gone(x.0));
    for s in 0..4u8 {
        let at = fx.iter().position(|x| x.0 == SLOT + s);
        let mut v = at.map_or(old[s as usize], |i| fx[i].1);
        if v == FX_COMP {
            v = FX_RVRB;
        }
        let mut track = at.map(|i| fx.remove(i).2).unwrap_or_default();
        for e in &mut track {
            if e.1 == FX_COMP {
                e.1 = FX_RVRB;
            }
        }
        if v != DEFAULT_SLOTS[s as usize] || !track.is_empty() {
            fx.push((SLOT + s, v, track));
        }
    }
    for (c, p) in own.iter().enumerate() {
        for (i, &v) in p.iter().flatten().enumerate() {
            let g = CCOMP + 4 * c as u8 + i as u8;
            if Some(v) != new.fork(g) {
                fx.push((g, v, Vec::new()));
            }
        }
    }
    fx.sort_by_key(|x| x.0);
    comps == 0 && (2..=5).contains(&comp_id)
}

/// Takes the `OGEN` chunk out of `song` and reads it: the settings it kept, if it had one.
pub fn split(song: &mut rbs::Song) -> Option<GenState> {
    let at = song.unknown.iter().position(|u| u.tag == TAG)?;
    let chunk = song.unknown.remove(at);
    song.unknown.retain(|u| u.tag != TAG);
    decode(&chunk.body)
}

/// `song` with `state` in its `OGEN` chunk, after its own chunks; an empty state adds none.
pub fn attach(song: &rbs::Song, state: &GenState) -> rbs::Song {
    let mut out = song.clone();
    out.unknown.retain(|u| u.tag != TAG);
    if !state.is_empty() {
        out.unknown.push(rbs::Unknown {
            // after everything (the writer clamps it to the end)
            index: usize::MAX,
            tag: TAG,
            body: encode(state),
        });
    }
    out
}

/// The answers of Save's question for an `.rbs` song with GENERATE settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatAnswer {
    /// Save As an `.rbsx` (the name and folder of the song, `.rbsx`), keeping the settings.
    Rbsx,
    /// Save the `.rbs` as it is, without the settings.
    Rbs,
    Cancel,
}

impl App {
    /// Whether Save's question about the `.rbsx` is open.
    pub fn format_prompting(&self) -> bool {
        self.format_prompt
    }

    /// Answers Save's question: an `.rbsx` opens Save As on the song's name with `.rbsx` (its
    /// overwrite check included), an `.rbs` saves the file as it is.
    pub fn format_answer(&mut self, answer: FormatAnswer) {
        if !std::mem::take(&mut self.format_prompt) {
            return;
        }
        let Some(path) = self.doc.path.clone() else {
            return;
        };
        match answer {
            FormatAnswer::Rbsx => {
                let name = path.with_extension(EXTENSION);
                let name = name.file_name().map(|n| n.to_string_lossy().into_owned());
                let mut b = Browser::new(Mode::SaveSong, &self.settings);
                if let Some(dir) = path.parent() {
                    b = b.with_dir(dir);
                }
                self.browser = Some(b.with_name(&name.unwrap_or_default()));
            }
            FormatAnswer::Rbs => self.save_to(&path),
            // a Save the unsaved-changes prompt started ends here
            FormatAnswer::Cancel => self.after_save = None,
        }
    }

    /// Draws Save's question and takes its keys: Enter or X saves an `.rbsx`, R the `.rbs`,
    /// Escape cancels.
    pub fn format_prompt_ui(&mut self, ctx: &Context) {
        if !self.format_prompt {
            return;
        }
        let key = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        let mut answer = None;
        if key(Key::Enter) || key(Key::X) {
            answer = Some(FormatAnswer::Rbsx);
        } else if key(Key::R) {
            answer = Some(FormatAnswer::Rbs);
        } else if key(Key::Escape) {
            answer = Some(FormatAnswer::Cancel);
        }
        // the user's save-dialog.html (dialog_style.rs)
        Modal::new(Id::unique("orb_rbsx_format"))
            .frame(Frame::NONE)
            .backdrop_color(Color32::from_black_alpha(170))
            .show(ctx, |ui| {
                style::card(ui, 400.0, |ui| {
                    style::title(ui, &format!("Save {} as .rbsx?", self.doc.name()));
                    style::body(
                        ui,
                        "The song has settings of this app (GENERATE, the effects, the \
                         automation's points). An .rbsx keeps them with the song; an .rbs \
                         stays a plain ReBirth song without them.",
                    );
                    style::actions(ui, |ui| {
                        // as the unsaved-changes dialog: from the right Cancel, then the
                        // answers
                        if style::button(ui, "Cancel", false).clicked() {
                            answer = Some(FormatAnswer::Cancel);
                        }
                        if style::button(ui, "Save as .rbs", false).clicked() {
                            answer = Some(FormatAnswer::Rbs);
                        }
                        if style::button(ui, "Save as .rbsx", true).clicked() {
                            answer = Some(FormatAnswer::Rbsx);
                        }
                    });
                });
            });
        if let Some(a) = answer {
            self.format_answer(a);
        }
    }

    /// The GENERATE menu's settings of both synths, as an `.rbsx` keeps them.
    pub fn gen_state(&self) -> GenState {
        // a knob the song moves: in song mode its value at the song's start
        let song = (self.link.as_ref()).filter(|l| l.song_mode_blocks().is_some());
        let lfo = std::array::from_fn(|k| {
            std::array::from_fn(|p| {
                let [_, rate, amount, _] = lfo::ids(k, p);
                let of = |w: usize, id: &str, new: u8| {
                    let g = orb_engine::frame::LFO + (10 * k + 2 * p + w) as u8;
                    let track = song.map(|l| crate::document::fork_events(l.loaded_tracks(), g));
                    let start = track.and_then(|t| t.first().copied()).filter(|e| e.0 <= 0);
                    start.map_or_else(|| self.panel.value(id).unwrap_or(new), |e| e.1)
                };
                LfoState {
                    rate: of(0, &rate, lfo::RATE_DEFAULT),
                    amount: of(1, &amount, lfo::AMOUNT_DEFAULT),
                    mode: self.lfo_mode[k][p],
                }
            })
        });
        GenState {
            scale_keys: self.scale_keys,
            sel: self.op_sel,
            done: self.op_done,
            generated: self.generated,
            analog: self.panel.analog,
            ladder: self.panel.ladder,
            mix_solo: self.panel.solo,
            mix_mute: self.panel.mute,
            lfo,
            flip: [self.panel.flipped(0), self.panel.flipped(1)],
            voice_mix: [self.panel.voice_mix(0), self.panel.voice_mix(1)],
            // the settings as a save keeps the delay's: in song mode the pattern-mode copy, else
            // the panel's
            glitch: std::array::from_fn(|i| {
                let mut g = self.panel.glitch(i);
                let saved = self.link.as_ref().and_then(|l| l.song_mode_blocks());
                if let Some(b) = saved {
                    g.set_settings(&b.glitch[i]);
                }
                g
            }),
            glitch_track: self
                .link
                .as_ref()
                .map(|l| crate::document::glitch_events(l.loaded_tracks()))
                .unwrap_or_default(),
            drum_solo: self.panel.drum_solo,
            drum_mute: self.panel.drum_mute,
            step_own: std::array::from_fn(|k| {
                let own = &self.panel.step_own[k];
                let any = own.iter().any(|&v| v != 0);
                if any { own.to_vec() } else { Vec::new() }
            }),
            step_fx: std::array::from_fn(|k| {
                let fx = &self.panel.step_fx[k];
                let any = fx.iter().any(|&v| v != 0);
                if any { fx.to_vec() } else { Vec::new() }
            }),
            // the sub's level as a save keeps the 303's knobs: in song mode the pattern-mode
            // copy, else the panel's
            sub: std::array::from_fn(|k| {
                let saved = self.link.as_ref().and_then(|l| l.song_mode_blocks());
                saved.map_or_else(
                    || {
                        self.panel
                            .value(&format!("tb303_{}.sub", k + 1))
                            .unwrap_or(0)
                    },
                    |b| b.sub[k],
                )
            }),
            sub_track: std::array::from_fn(|k| {
                self.link
                    .as_ref()
                    .map(|l| crate::document::sub_events(l.loaded_tracks(), k))
                    .unwrap_or_default()
            }),
            // the master's limiter as a save keeps the mixer: in song mode the pattern-mode
            // copy, else the panel's
            limit: std::array::from_fn(|i| {
                let saved = self.link.as_ref().and_then(|l| l.song_mode_blocks());
                saved.map_or_else(
                    || self.panel.value(LIMIT_KEYS[i]).unwrap_or(0),
                    |b| [b.mixer.limit, b.mixer.limit_amt][i],
                )
            }),
            limit_track: std::array::from_fn(|i| {
                self.link
                    .as_ref()
                    .map(|l| crate::document::limit_events(l.loaded_tracks(), i))
                    .unwrap_or_default()
            }),
            mixer_fx: self.mixer_fx_state(),
            lanes: self
                .link
                .as_ref()
                .map(|l| l.lanes().iter().map(|(k, l)| (*k, l.clone())).collect())
                .unwrap_or_default(),
            comp_in_slots: false,
            kits: std::array::from_fn(|k| {
                self.kit_of(k).map(|kit| match kit {
                    orb_cli::mods::Kit::Standard => orb_cli::mods::STANDARD.to_string(),
                    orb_cli::mods::Kit::Mod(p) => crate::session::mod_info(p)
                        .map(|i| i.name)
                        .unwrap_or_default(),
                })
            }),
        }
    }

    /// The effects slots' mixer controllers an `.rbsx` keeps ([`GenState::mixer_fx`]), as a
    /// save keeps the mixer: in song mode the pattern-mode copy, else the live values.
    fn mixer_fx_state(&self) -> Vec<FxSetting> {
        let Some(link) = &self.link else {
            return Vec::new();
        };
        let m = link.song_mode_blocks().map_or(*link.mixer(), |b| b.mixer);
        let new_song = orb_engine::frame::MixerParams::default();
        let fx = crate::link::fork_mixer_ids()
            .into_iter()
            .filter_map(|(_, g)| {
                let v = m.fork(g)?;
                let track = crate::document::fork_events(link.loaded_tracks(), g);
                (Some(v) != new_song.fork(g) || !track.is_empty()).then_some((g, v, track))
            });
        let song = crate::link::song_mixer_ids()
            .into_iter()
            .filter_map(|(_, g)| {
                let track = crate::document::fork_events(link.loaded_tracks(), g);
                (!track.is_empty()).then_some((g, m.fork(g).unwrap_or(0), track))
            });
        let mut all: Vec<FxSetting> = song.chain(fx).collect();
        all.sort_by_key(|x| x.0);
        all
    }

    /// Sets the GENERATE menu as a song kept it (an empty state for a song without one); the
    /// menu's open list and a row being chosen are let go.
    pub fn set_gen_state(&mut self, state: GenState) {
        self.scale_keys = state.scale_keys;
        self.op_sel = state.sel;
        self.op_done = state.done;
        self.generated = state.generated;
        // this fork: the "Screaming" sound as the song kept it (an .rbs: its own sound); not
        // an edit, so it goes to the player without the panel's events
        self.panel.analog = state.analog;
        self.panel.ladder = state.ladder;
        if let Some(link) = &mut self.link {
            link.send_analog(state.analog, state.ladder);
        }
        // SOLO and MUTE as the song kept them; a song without them (an .rbs, an older .rbsx):
        // MUTE on where the channel does not play
        if state
            .mix_solo
            .iter()
            .chain(state.mix_mute.iter())
            .any(|&b| b)
        {
            self.panel.solo = state.mix_solo;
            self.panel.mute = state.mix_mute;
        } else {
            self.panel.solo = [false; 4];
            self.panel.mute =
                std::array::from_fn(|c| !self.panel.toggle_on(&format!("mixer{}.mute", c + 1)));
        }
        self.panel.lamps_loaded();
        self.panel.apply_channels();
        self.generate_list = None;
        // another song: the UNDO steps were the other song's
        self.gen_undo = Default::default();
        self.gen_redo = Default::default();
        // the LFOs stop; their knobs and buttons as the song kept them
        self.lfo_reset_knobs();
        let to = |v: u8| crate::behavior::knob_from_engine(v as i32);
        for (k, knobs) in state.lfo.iter().enumerate() {
            for (p, l) in knobs.iter().enumerate() {
                let [_, rate, amount, _] = lfo::ids(k, p);
                self.panel.put_knob(&rate, to(l.rate));
                self.panel.put_knob(&amount, to(l.amount));
                self.lfo_mode[k][p] = l.mode;
            }
        }
        // the 303s' steps' effects lamps (this fork); the song just loaded has none off
        for k in 0..2 {
            self.panel.step_fx[k] = step_fx::none();
            for (at, &v) in state.step_fx[k].iter().enumerate().take(step_fx::LEN) {
                self.panel.step_fx[k][at] = v;
                if let Some(link) = &mut self.link {
                    link.send_step_fx(k, at, v);
                }
            }
        }
        // the 303s' sub-oscillators (this fork): their knobs, and the level and track events
        // into the song
        for k in 0..2 {
            self.panel
                .put_knob(&format!("tb303_{}.sub", k + 1), to(state.sub[k]));
            if let Some(link) = &mut self.link {
                link.send_sub(k, state.sub[k], &state.sub_track[k]);
            }
        }
        // the master's limiter (this fork): its key and knob, and the values and track events
        // into the song
        self.panel.put_toggle(LIMIT_KEYS[0], state.limit[0] != 0);
        self.panel.put_knob(LIMIT_KEYS[1], to(state.limit[1]));
        if let Some(link) = &mut self.link {
            for (i, ctrl) in crate::document::LIMIT_CTRLS.into_iter().enumerate() {
                let (v, track) = (state.limit[i], &state.limit_track[i]);
                link.send_fork_track(Device::Mixer, ctrl, v, track);
            }
            // the LFOs' knobs (this fork)
            let new_song = orb_engine::frame::MixerParams::default();
            for (k, knobs) in state.lfo.iter().enumerate() {
                for (p, l) in knobs.iter().enumerate() {
                    for (w, v) in [l.rate, l.amount].into_iter().enumerate() {
                        let g = orb_engine::frame::LFO + (10 * k + 2 * p + w) as u8;
                        if new_song.fork(g) != Some(v) {
                            link.send_fork_track(Device::Mixer, g, v, &[]);
                        }
                    }
                }
            }
            // the effects slots (this fork): the panel follows the engine
            for (ctrl, v, track) in &state.mixer_fx {
                use orb_engine::frame::{LFO, MASTER, MUTE, SOLO};
                let g = *ctrl;
                // what a song keeps elsewhere has its value from there
                let v = match g {
                    _ if (LFO..MUTE).contains(&g) => {
                        let x = (g - LFO) as usize;
                        let l = &state.lfo[x / 10][x % 10 / 2];
                        [l.rate, l.amount][x % 2]
                    }
                    _ if (MUTE..SOLO).contains(&g) => {
                        u8::from(self.panel.mute[(g - MUTE) as usize])
                    }
                    _ if (SOLO..MASTER).contains(&g) => {
                        u8::from(self.panel.solo[(g - SOLO) as usize])
                    }
                    MASTER => self.panel.value("master.fader").unwrap_or(*v),
                    _ => *v,
                };
                link.send_fork_track(Device::Mixer, g, v, track);
            }
            // the GLTCHes (this fork): their settings and steps, and their settings' events
            for (i, &g) in state.glitch.iter().enumerate() {
                link.send_glitch(i, g);
            }
            for (ctrl, track) in &state.glitch_track {
                let (i, p) = orb_engine::glitch::of_ctrl(*ctrl).unwrap_or_default();
                let v = state.glitch[i].settings()[p as usize];
                link.send_fork_track(Device::Delay, *ctrl, v, track);
            }
            // the automation, over these tracks
            link.load_lanes(&state.lanes);
        }
        for (i, g) in state.glitch.iter().enumerate() {
            self.panel.put_glitch(i, g);
        }
        // the drum machines' FLIP faces (this fork) and their own kits
        self.voice_mix_seen = state.voice_mix;
        for (k, sec) in crate::model::FLIP_FACES.into_iter().enumerate() {
            let dev = ["tr808", "tr909"][k];
            self.panel.put_toggle(&format!("{dev}.flip"), state.flip[k]);
            let m = &state.voice_mix[k];
            for i in 1..12 {
                // a knob already at the value keeps its position (the middle is 500, not 504)
                let id = format!("{sec}.pan{i}");
                if crate::behavior::knob_send(self.panel.knob(&id)) != m.pan[i] as i32 {
                    self.panel.put_knob(&id, to(m.pan[i]));
                }
                for s in 0..4 {
                    let on = m.lamps[i] & (1 << s) != 0;
                    self.panel.put_toggle(&format!("{sec}.fx{i}_{s}"), on);
                }
            }
            // each sound's SOLO and MUTE (none in a song without them), heard as the panel
            // makes the mix
            self.panel.drum_solo[k] = state.drum_solo[k];
            self.panel.drum_mute[k] = state.drum_mute[k];
            // what its steps have of their own; the song just loaded has nothing
            self.panel.step_own[k] = step_own::none();
            for (at, &v) in state.step_own[k].iter().enumerate().take(step_own::LEN) {
                self.panel.step_own[k][at] = v;
                if let Some(link) = &mut self.link {
                    link.send_step_own(k, at, v);
                }
            }
            self.voice_mix_seen[k].silent = self.panel.voice_mix(k).silent;
            if let Some(name) = &state.kits[k] {
                let kit = self.kit_for(name);
                self.put_kit_of(k, Some(kit));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_points_at_a_place_are_kept_in_order() {
        let text = "48:90:0,48:10:-5,96:1:h";
        let l = points_of(text, 127);
        assert_eq!(points_text(&l), text);
        assert_eq!((l[0].value, l[1].value), (90, 10));
        // a third one is left out
        assert_eq!(
            points_text(&points_of(&format!("{text},48:5:0"), 127)),
            text
        );
    }

    fn s(name: &str) -> usize {
        SCALES.iter().position(|(n, _)| *n == name).unwrap()
    }

    fn k(name: &str) -> usize {
        KEYS.iter().position(|n| *n == name).unwrap()
    }

    fn sample() -> GenState {
        let mut st = GenState::default();
        st.scale_keys.set_scale(0, s("IONIAN"));
        st.scale_keys.set_key(0, k("C"));
        st.scale_keys.set_scale(1, s("DORIAN"));
        st.scale_keys.set_key(1, k("D"));
        st.sel[Op::Random as usize][0] = [false, false, true, true, true];
        st.sel[Op::Alter as usize][1] = [true, false, false, false, true];
        st.sel[Op::Move as usize][0] = [false, false, false, true, false];
        st.done[Op::Random as usize][0] = true;
        st.generated[0] = true;
        st.analog = true;
        st.ladder = true;
        st.mix_solo[1] = true;
        st.mix_mute[3] = true;
        st.drum_solo[0][2] = true;
        st.drum_mute[1][11] = true;
        st.done[Op::Move as usize][0] = true;
        st.lfo[1][0] = LfoState {
            rate: 90,
            amount: 40,
            mode: lfo::Mode {
                sync: true,
                shape: lfo::Shape::SampleHold,
            },
        };
        st.flip[1] = true;
        st.voice_mix[0].pan[3] = 10;
        st.voice_mix[1].lamps[11] = 0;
        st.voice_mix[0].lamps[2] = 0b0101;
        st.voice_mix[1].pan[1] = 127;
        st.kits[1] = Some("PBE2".into());
        st.glitch[0].send = [0, 127, 5, 0];
        st.glitch[0].cells[0] = Cell {
            len: 4,
            size: 7,
            stutter: true,
            gate: 100,
            ..Cell::default()
        };
        st.glitch[0].cells[14] = Cell {
            len: 6,
            size: 12,
            chance: 90,
            range: 5,
            ..Cell::default()
        };
        st.glitch[0].cells[50] = Cell {
            len: 2,
            ..Cell::default()
        };
        st.glitch[1].on = false;
        st.glitch[1].cells[3] = Cell {
            len: 2,
            size: 0,
            ..Cell::default()
        };
        st.glitch_track = vec![
            (orb_engine::glitch::ctrl(0, 4), vec![(0, 100), (384, 7)]),
            (orb_engine::glitch::ctrl(1, 0), vec![(0, 0), (768, 1)]),
            (orb_engine::glitch::ctrl(1, 6), vec![(96, 127)]),
        ];
        st.sub = [0, 90];
        st.sub_track[1] = vec![(0, 40), (984, 110), (1008, 40)];
        st.limit = [1, 70];
        st.limit_track[1] = vec![(0, 70), (768, 127)];
        st.mixer_fx = vec![
            (orb_engine::frame::SLOT, 3, vec![]),
            (orb_engine::frame::WET_B + 4, 100, vec![(0, 100), (384, 20)]),
            (orb_engine::frame::PCF_B + 4, 30, vec![]),
        ];
        st
    }

    /// The older files' FX keys (one a sound): on as every lamp on, off as none.
    #[test]
    fn an_older_files_fx_keys_light_every_lamp_or_none() {
        let st = sample();
        let text = String::from_utf8(encode(&st)).unwrap();
        let lamps = |dev: &str| {
            let line = text
                .lines()
                .find(|l| l.starts_with(&format!("{dev}.lamps=")));
            line.unwrap().to_string()
        };
        let old = text
            .replace(&lamps("tr808"), "tr808.fx=1,0,1,1,1,1,1,1,1,1,1")
            .replace(&lamps("tr909"), "");
        let got = decode(old.as_bytes()).unwrap();
        let m = &got.voice_mix[0];
        assert!(m.lamps[1] == voices::ALL && m.lamps[2] == 0 && m.lamps[11] == voices::ALL);
        assert_eq!(got.voice_mix[1].lamps, [voices::ALL; 12], "no key: all on");
    }

    #[test]
    fn the_settings_come_back_as_they_were_written() {
        let st = sample();
        let body = encode(&st);
        assert_eq!(body.len() % 2, 0, "an even chunk");
        assert_eq!(decode(&body), Some(st));
        let text = String::from_utf8(body).unwrap();
        assert!(text.starts_with("ORB-338X GENERATE 2\n"));
        assert!(text.contains("baze1.scale=IONIAN\n"));
        assert!(text.contains("baze1.random=ACCENT,SLIDE,NOTE\n"));
        assert!(text.contains("baze1.move=+1\n"));
        assert!(text.contains("baze2.cutoff.lfo=90\nbaze2.cutoff.amount=40\n"));
        assert!(text.contains("baze2.cutoff.sync=1\nbaze2.cutoff.shape=sh\n"));
        assert!(text.contains("baze1.cutoff.amount=0\n"));
        // (this fork) the effects slots, by their panel ids
        assert!(text.contains("mixer.slot1=3\nmixer.slot1.track=\n"));
        assert!(text.contains("mixer2.pcf_b=100\nmixer2.pcf_b.track=0:100,384:20\n"));
        assert!(text.contains("pcf_b.pattern=30\n"));
        assert!(text.contains("baze2.decay.lfo=64\nbaze2.decay.amount=0\n"));
        assert_eq!(
            decode(&encode(&GenState::default())),
            Some(GenState::default())
        );
        // (this fork) an older file has no `generated`: a done GENERATE row means it ran
        assert!(text.contains("baze1.generated=1\n"));
        assert!(text.contains("mixer2.solo=1\nmixer2.mute=0\n"));
        // (this fork) the FLIP faces
        assert!(text.contains("tr808.flip=0\ntr808.pan=64,64,10,64,"));
        assert!(text.contains("tr909.flip=1\ntr909.pan=127,64,"));
        assert!(text.contains("tr808.lamps=15,5,15,15,15,15,15,15,15,15,15\n"));
        assert!(text.contains("tr909.lamps=15,15,15,15,15,15,15,15,15,15,0\ntr909.solo="));
        assert!(text.contains("tr909.mute=0,0,0,0,0,0,0,0,0,0,1\ntr909.kit=PBE2\n"));
        // (this fork) each drum sound's SOLO and MUTE
        assert!(text.contains("tr808.solo=0,1,0,0,0,0,0,0,0,0,0\ntr808.mute=0,0,0,"));
        assert!(text.contains("mixer4.solo=0\nmixer4.mute=1\n"));
        // (this fork) GLTCH; nothing of it in a song without it
        assert!(text.contains("glitch.on=1\nmixer1.glitch=0\nmixer2.glitch=127\n"));
        // each step's CHANCE, GATE and RANGE when not a new step's; the fourth bar's
        assert!(text.contains("glitch.steps=0:4:1/8:S:G100,14:6:RND:C90:R5,50:2:1/128\n"));
        // a Stutter's step of a size it cannot have: the nearest it can
        let long = text.replace("0:4:1/8:S", "0:4:1/4:S");
        assert_eq!(decode(long.as_bytes()).unwrap().glitch[0].cells[0].size, 7);
        // a song of the first GLTCH: one switch for all its steps; of the second, one CHANCE
        // and one GATE for all (their events go)
        let old = text
            .replace(
                "glitch.on=1\n",
                "glitch.on=1\nglitch.stutter=1\nglitch.chance=50\nglitch.gate=30\nglitch.long=1\n",
            )
            .replace("0:4:1/8:S:G100,14:6:RND:C90:R5,", "0:4:1/8,14:6:RND,")
            .replace("mixer1.glitch.track", "glitch.gate.track");
        let decoded = decode(old.as_bytes()).unwrap();
        let (a, b) = (decoded.glitch[0].cells[0], decoded.glitch[0].cells[14]);
        // (a Stutter's step then played always: CHANCE was a Repeater's)
        assert!(
            a.stutter && b.stutter && (a.chance, a.gate, b.chance, b.gate) == (127, 30, 127, 30)
        );
        // a Stutter's step's own CHANCE stays
        let own = text.replace("0:4:1/8:S:G100", "0:4:1/8:S:C20:G100");
        assert_eq!(
            decode(own.as_bytes()).unwrap().glitch[0].cells[0].chance,
            20
        );
        assert_eq!(decoded.glitch_track.len(), 2);
        assert_eq!(decoded.glitch[0].cells[50].len, 2);
        // with its 32 off the second bar's steps were not heard: none
        let short = old.replace("glitch.long=1", "glitch.long=0");
        let g = decode(short.as_bytes()).unwrap().glitch[0];
        assert_eq!((g.cells[0].len, g.cells[50].len), (4, 0));
        // (this fork) the second one, and the settings' events
        assert!(text.contains("glitch_b.on=0\nmixer1.glitch_b=0\n"));
        assert!(text.contains("mixer3.glitch_b=0\n"));
        assert!(text.contains("glitch_b.steps=3:2:1/128\n"));
        assert!(text.contains("mixer1.glitch.track=0:100,384:7\n"));
        assert!(text.contains("glitch_b.on.track=0:0,768:1\nmixer3.glitch_b.track=96:127\n"));
        // a switch's events are 0 or 1
        let on = text.replace("glitch_b.on.track=0:0,768:1", "glitch_b.on.track=0:0,768:9");
        let back = decode(on.as_bytes()).unwrap().glitch_track;
        assert_eq!(back[1].1, [(0, 0), (768, 1)]);
        let new = String::from_utf8(encode(&GenState::default())).unwrap();
        assert!(!new.contains("glitch"));
        // (this fork) the sub-oscillators
        assert!(text.contains("baze1.sub=0\nbaze1.sub.track=\n"));
        assert!(text.contains("baze2.sub=90\nbaze2.sub.track=0:40,984:110,1008:40\n"));
        // (this fork) the master's limiter
        assert!(text.contains("master.limit=1\nmaster.limit.track=\n"));
        assert!(text.contains("master.limit_amt=70\nmaster.limit_amt.track=0:70,768:127\n"));
        // the key is 0 or 1
        let on = text.replace("master.limit=1\n", "master.limit=5\n");
        assert_eq!(decode(on.as_bytes()).map(|s| s.limit), Some([1, 70]));
        let old = text.replace("baze1.generated=1\n", "");
        assert_eq!(
            decode(old.as_bytes()).map(|s| s.generated),
            Some([true, false])
        );
    }

    /// (this fork) An older file's compressor of the slots goes to the channels that heard it.
    #[test]
    fn an_older_files_compressor_goes_to_the_channels() {
        use orb_engine::frame::{
            CCOMP, COMP_B, FX_COMP, FX_PHA, FX_RVRB, MORE, OTT, SLOT, WET, WET_B,
        };
        let v1 = b"ORB-338X GENERATE 1\n";
        assert!(decode(v1).unwrap().comp_in_slots);
        assert!(!decode(&encode(&GenState::default())).unwrap().comp_in_slots);
        let song_comp = [1, 90, 30];
        // the default slots: the song's channel 2 keeps it; channel 3 had it as more, its OTT
        // on; the COMP knob of channel 2 goes
        let mut fx = vec![
            (WET + 3 + 2, 40, vec![]),
            (MORE + 2 * 2 + 1, 1, vec![]),
            (OTT, 1, vec![]),
        ];
        assert!(!move_comp_to_channels(&mut fx, 3, song_comp));
        let c3 = CCOMP + 8;
        let want = vec![
            (OTT, 1, vec![]),
            (c3, 1, vec![]),
            (c3 + 1, 90, vec![]),
            (c3 + 2, 30, vec![]),
            (c3 + 3, 1, vec![]),
        ];
        assert_eq!(fx, want);
        // a second COMP: channel 1 heard it, with its own settings; both slots the reverb
        let mut fx = vec![
            (SLOT + 1, FX_COMP, vec![(0, FX_COMP), (96, FX_PHA)]),
            (WET_B + 2, 127, vec![]),
            (COMP_B + 1, 20, vec![]),
            (COMP_B + 2, 100, vec![]),
        ];
        assert!(!move_comp_to_channels(&mut fx, 0, song_comp));
        let want = vec![
            (SLOT + 1, FX_RVRB, vec![(0, FX_RVRB), (96, FX_PHA)]),
            (CCOMP, 1, vec![]),
            (CCOMP + 1, 20, vec![]),
            (CCOMP + 2, 100, vec![]),
        ];
        assert_eq!(fx, want);
        // no slot held it: the song's compressor on channel 1 was not heard
        let mut fx = vec![(SLOT + 3, FX_PHA, vec![]), (MORE + 1, 1, vec![])];
        assert!(move_comp_to_channels(&mut fx, 2, song_comp));
        assert_eq!(fx, vec![(SLOT + 3, FX_PHA, vec![])]);
        // on the master: as it was
        let mut fx = vec![(SLOT + 3, FX_PHA, vec![])];
        assert!(!move_comp_to_channels(&mut fx, 1, song_comp));
    }

    #[test]
    fn a_sub_track_is_read_leniently() {
        // out of order, off the tick grid, negative, too loud, not a number
        let text = "ORB-338X GENERATE 1\nbaze1.sub=300\nbaze1.sub.track=48:5,7:1,-24:3,0:200,x\n";
        let st = decode(text.as_bytes()).unwrap();
        assert_eq!(st.sub, [127, 0]);
        assert_eq!(st.sub_track[0], [(0, 127), (48, 5)]);
        assert!(st.sub_track[1].is_empty());
    }

    #[test]
    fn decoding_is_lenient_but_keeps_the_rules() {
        // unknown names are skipped, MOVE keeps one button, a BAZE 2 that does not fit BAZE 1
        // is left out, and something else than this format is no state
        let body = b"ORB-338X GENERATE 2\nfuture.thing=7\nbaze1.scale=IONIAN\nbaze1.key=C\n\
                     baze1.move=-2,+2\nbaze2.scale=BLUES?\nbaze2.key=D\n\
                     baze2.scale=HARM MINOR\n";
        let st = decode(body).unwrap();
        assert_eq!(
            st.scale_keys.get(0).mask(),
            Some(crate::scale::mask(s("IONIAN"), 0))
        );
        assert_eq!(
            st.sel[Op::Move as usize][0],
            [true, false, false, false, false]
        );
        assert_eq!(st.scale_keys.get(1), Default::default());
        assert_eq!(decode(b"something else"), None);
        assert_eq!(decode(&[0xff, 0xfe]), None);
    }

    #[test]
    fn an_rbs_song_carries_the_chunk_at_its_end_and_gives_it_back() {
        let song = rbs::Song::empty();
        let plain = song.write().unwrap();
        // nothing set: no chunk, the same bytes
        assert_eq!(attach(&song, &GenState::default()).write().unwrap(), plain);
        let with = attach(&song, &sample()).write().unwrap();
        assert!(with.len() > plain.len());
        // the song's own chunks come first, unchanged; the RB40 size grows
        assert_eq!(with[12..plain.len()], plain[12..]);
        let mut back = rbs::Song::parse(&with).unwrap();
        assert_eq!(split(&mut back), Some(sample()));
        // taken out again, the song writes as it was
        assert_eq!(back.write().unwrap(), plain);
        let mut none = rbs::Song::parse(&plain).unwrap();
        assert_eq!(split(&mut none), None);
    }

    #[test]
    fn the_rbsx_extension_is_known_in_any_case() {
        assert!(is_rbsx(Path::new("a/Song.rbsx")));
        assert!(is_rbsx(Path::new("Song.RBSX")));
        assert!(!is_rbsx(Path::new("Song.rbs")));
        assert!(!is_rbsx(Path::new("Song")));
    }
}
