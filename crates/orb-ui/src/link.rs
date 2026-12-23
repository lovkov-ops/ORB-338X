//! The panel wired to the real-time player (task-045).
//!
//! [`Link`] owns the UI half of an [`orb_player::Player`] and sits between it and the
//! [`Panel`] model:
//!
//! - **Out.** The model's events (`Panel::events`) become the messages the original's panel sends
//!   ([`Msg`]: song msg 35 `{id, v}` and the device messages of msg 41, the senders listed in
//!   `docs/song_load.md` section 4.10), and each message becomes the player's [`Command`] that
//!   stands for it. The messages are kept in [`Link::log`] when asked, which is what the tests
//!   compare with the original's wire format.
//! - **In.** After each engine call the snapshot the audio callback publishes moves the panel: the
//!   transport (position, play, mode, loop, tempo), every control's live value (so the song's
//!   automation moves the knobs), the pattern each section selects, the running lights of the drum
//!   machines and the meters. The panel shows the engine's values, as the original's does
//!   (`docs/ui_spec.md` section 11).
//!
//! # Timing
//!
//! A command takes effect in the next engine call (`orb_player` crate doc), and the snapshot
//! shows it after that call. Until then the snapshot still has the old values, and taking them
//! would put the controls back: [`Link::sync`] takes the engine's values only from a snapshot
//! that is newer than the last commands it sent. A loaded song that waits for Play (the old one
//! plays on) is not followed: the panel shows the song the commands address, the newest, as the
//! original's panel does.
//!
//! # Patterns
//!
//! The panel shows the selected pattern of each section at once, and an edit goes to that
//! pattern (the original's views keep a current pattern, `docs/song_load.md` section 4.10). The
//! link keeps a copy of the four pattern arrays ([`Link::patterns`], from the song and the edits
//! it sends) to fill the 303 step editor, the drum step strips and the length and shuffle
//! displays when a pattern is selected.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;

use orb_engine::frame::voices::VoiceMix;
use orb_engine::frame::{Engine, LoadRefused, MixerParams};
use orb_engine::glitch::{Cell, Glitch};
use orb_engine::samples::{STARTUP_ID, SampleSet};
use orb_engine::seq::{Event as TrackEvent, POOL_NODES};
use orb_engine::song::{Device, Song};
use orb_engine::tables::Tables;
use orb_engine::tr909;
use orb_player::{Audio, CALL_FRAMES, Command, LiveBlock, Player, Preview};

use crate::automation::{Key, Lane, Point, Points, UNIT, can_have, changed, value_at};
use crate::model::{Event, Panel, Step303};

/// The devices of the four pattern sections (rows).
pub const ROW_DEVICES: [Device; 4] = [
    Device::Tb303_1,
    Device::Tb303_2,
    Device::Tr808,
    Device::Tr909,
];

/// This fork: the message of what a drum machine's step has of its own, `{p, step, sound, lo,
/// hi}`, and of a 303's step's effects lamps, `{p, step, lamps}` (no message of the
/// original's).
const OWN_SUB: u8 = 250;

/// This fork: the msg 35 id of the "Analog 303" sound (not a message of the original).
const ANALOG: u8 = 30;
/// And of its being the "Ladder 303".
const LADDER: u8 = 31;

/// What the original's panel sends: a song message of the exe's `sub_423C98` family, without the
/// song and slot bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Msg {
    /// Song msg 35 `{id, v}` (`docs/song_load.md` section 3): 0 song mode, 1 play, 2 record,
    /// 3 loop, 4 tempo (BPM * 1000), 8 locate (ticks), 12 loop start, 16 loop end, 20 shuffle,
    /// 21 the original's second sound model (not sent). This fork: 9 where the arranger's song
    /// starts (ticks), 30 the "Analog 303" sound, 31 that it is the "Ladder 303".
    Global { id: u8, value: u32 },
    /// Song msg 41 `[device, sub, data...]`.
    Device { dev: u8, sub: u8, data: Vec<u8> },
}

impl Msg {
    /// The message's bytes after the song and slot bytes, as the exe writes them
    /// (`docs/song_load.md` sections 2 and 3): msg 35 is `[35, id, value]` with the value a
    /// big-endian u32 for the ids 4, 8, 12 and 16 and one byte for the others; msg 41 is
    /// `[41, dev, sub, data...]`.
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Msg::Global { id, value } => {
                let mut b = vec![35, *id];
                if matches!(id, 4 | 8 | 12 | 16) {
                    b.extend(value.to_be_bytes());
                } else {
                    b.push(*value as u8);
                }
                b
            }
            Msg::Device { dev, sub, data } => {
                let mut b = vec![41, *dev, *sub];
                b.extend(data);
                b
            }
        }
    }
}

/// The `{ctrl, v}` sub of a device (`docs/song_load.md` section 4.10).
pub fn param_sub(d: Device) -> Option<u8> {
    Some(match d {
        Device::Tb303_1 | Device::Tb303_2 => 40,
        Device::Tr808 => 57,
        Device::Tr909 => 74,
        Device::Delay => 84,
        Device::Distortion => 92,
        Device::Compressor => 102,
        Device::Pcf => 114,
        Device::Mixer => return None,
    })
}

/// The pattern header message `{p, field, v}` of a pattern device (303 42, 808 59, 909 76); the
/// pattern (44, 61, 78), step byte (45, 62, 79) messages follow at +2 and +3.
fn header_sub(d: Device) -> u8 {
    match d {
        Device::Tb303_1 | Device::Tb303_2 => 42,
        Device::Tr808 => 59,
        _ => 76,
    }
}

/// Where a pattern array starts in the device's data block, the pattern length and the step
/// length (`docs/song_load.md` sections 4.6 to 4.8).
fn layout(row: usize) -> (usize, usize, usize) {
    match row {
        0 | 1 => (12, 98, 6),
        2 => (32, 194, 12),
        _ => (33, 194, 12),
    }
}

/// The index of a control's device and controller: the knobs, faders and switches of the 303s,
/// the 808, the 909 and the effects, and the pattern sections' on/off buttons (controller 0).
/// The controller numbers are those of `docs/song_load.md` section 5.
pub fn controls() -> HashMap<String, (Device, u8)> {
    let mut m = HashMap::new();
    let mut add = |id: String, d: Device, c: u8| {
        m.insert(id, (d, c));
    };
    for (k, d) in [(1, Device::Tb303_1), (2, Device::Tb303_2)] {
        for (n, c) in [
            ("tune", 2),
            ("cutoff", 3),
            ("reso", 4),
            ("envmod", 5),
            ("decay", 6),
            ("accent", 7),
            ("wave", 8),
            // this fork: the sub-oscillator
            ("sub", orb_engine::tb303::SUB),
        ] {
            add(format!("tb303_{k}.{n}"), d, c);
        }
    }
    for (n, c) in [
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
    ] {
        add(format!("tr808.{n}"), Device::Tr808, c);
    }
    for (n, c) in [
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
    ] {
        add(format!("tr909.{n}"), Device::Tr909, c);
    }
    for (id, d, c) in [
        ("delay.on", Device::Delay, 0),
        ("delay.steps", Device::Delay, 1),
        ("delay.triplet", Device::Delay, 2),
        ("delay.feedback", Device::Delay, 3),
        ("delay.pan", Device::Delay, 4),
        ("dist.on", Device::Distortion, 0),
        ("dist.amount", Device::Distortion, 1),
        ("dist.shape", Device::Distortion, 2),
        ("comp.on", Device::Compressor, 0),
        ("comp.ratio", Device::Compressor, 1),
        ("comp.threshold", Device::Compressor, 2),
        ("pcf.on", Device::Pcf, 0),
        ("pcf.freq", Device::Pcf, 1),
        ("pcf.q", Device::Pcf, 2),
        ("pcf.amt", Device::Pcf, 3),
        ("pcf.pattern", Device::Pcf, 4),
        ("pcf.dec", Device::Pcf, 5),
        ("pcf.mode", Device::Pcf, 6),
    ] {
        add(id.to_string(), d, c);
    }
    for (r, d) in ROW_DEVICES.into_iter().enumerate() {
        add(format!("pattern{}.on", r + 1), d, 0);
    }
    // this fork: the GLTCHes' switches, and the channels' knobs of them, the delay's
    // controllers (orb_engine::glitch; GATE and CHANCE are each step's, glitch_ui.rs)
    for i in 0..orb_engine::glitch::COUNT {
        use crate::glitch_ui::{id, send_id};
        use orb_engine::glitch::{ON, SEND, ctrl};
        add(id(i, "on"), Device::Delay, ctrl(i, ON));
        for c in 0..4 {
            add(send_id(i, c), Device::Delay, ctrl(i, SEND + c as u8));
        }
    }
    m
}

/// The mixer message a control id sends: `Global(id)` is msg 145 `{id, v}`, `Channel(c, k)` is
/// msg 147 `{c, k, v}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixerTarget {
    Global(u8),
    Channel(u8, u8),
}

/// The compressor's gain reduction LEDs for `n` (0..=4) lit left of the centre ("0") one.
fn gr_leds(n: usize) -> [u8; 9] {
    let mut l = [0; 9];
    l[4] = 1;
    for k in 1..=n.min(4) {
        l[4 - k] = if k <= 2 { 2 } else { 3 };
    }
    l
}

/// This fork: the second effects' sections, the mixer controller of their first control, and
/// their controls' names in controller order.
pub const SECOND_FX: [(&str, u8, &[&str]); 13] = [
    (
        "delay_b",
        orb_engine::frame::DELAY_B,
        &["on", "steps", "triplet", "feedback", "pan"],
    ),
    (
        "dist_b",
        orb_engine::frame::DIST_B,
        &["on", "amount", "shape"],
    ),
    (
        "pcf_b",
        orb_engine::frame::PCF_B,
        &["on", "freq", "q", "amt", "pattern", "dec", "mode"],
    ),
    (
        "comp_b",
        orb_engine::frame::COMP_B,
        &["on", "ratio", "threshold"],
    ),
    // the chorus, the flanger and the phaser, first and second (not second effects of the
    // original's, but their controls the same way)
    ("cho", orb_engine::frame::MOD, CHO_NAMES),
    ("cho_b", orb_engine::frame::MOD + 7, CHO_NAMES),
    ("fla", orb_engine::frame::MOD + 14, FLA_NAMES),
    ("fla_b", orb_engine::frame::MOD + 21, FLA_NAMES),
    ("pha", orb_engine::frame::MOD + 28, PHA_NAMES),
    ("pha_b", orb_engine::frame::MOD + 35, PHA_NAMES),
    // and the reverb
    ("rvrb", orb_engine::frame::RVRB, RVRB_NAMES),
    ("rvrb_b", orb_engine::frame::RVRB + 5, RVRB_NAMES),
    // and the pitch shifter (one only)
    ("shift", orb_engine::frame::SHIFT, SHIFT_NAMES),
];

/// This fork: the pitch shifter's controls in controller order ([`orb_engine::shift::ON`]..).
pub const SHIFT_NAMES: &[&str] = &["on", "tune1", "vol1", "tune2", "vol2", "spread"];

/// This fork: the reverb's controls in controller order ([`orb_engine::reverb::ON`]..).
const RVRB_NAMES: &[&str] = &["on", "type", "mode", "size", "decay"];

/// This fork: the chorus's, the flanger's and the phaser's controls in controller order
/// ([`orb_engine::modfx::ON`]..).
const CHO_NAMES: &[&str] = &["on", "type", "mode", "delay", "rate", "depth", "voices"];
const FLA_NAMES: &[&str] = &["on", "type", "mode", "delay", "rate", "depth", "fdbk"];
const PHA_NAMES: &[&str] = &["on", "stages", "mode", "tone", "rate", "depth", "fdbk"];

/// This fork: the channels' knobs of the chorus, the flanger and the phaser (their sends), in
/// controller order ([`orb_engine::frame::MOD_SEND`]).
const MOD_KNOBS: [&str; 6] = ["cho", "cho_b", "fla", "fla_b", "pha", "pha_b"];

/// This fork: the panel id of each of this fork's mixer controllers that an `.rbsx` keeps by
/// name (all but the master's limiter's, `rbsx.rs`), in controller order: the inserts' wet
/// amounts, the PCF and COMP on more channels, the slots, the second effects and the channels'
/// knobs of them.
pub fn fork_mixer_ids() -> Vec<(String, u8)> {
    let mut ids = Vec::new();
    for c in 1..=4 {
        for n in [
            "dist_wet",
            "pcf_wet",
            "comp_wet",
            "pcf_more",
            "comp_more",
            "delay_b",
            "dist_b",
            "pcf_b",
            "comp_b",
            "eq_lo",
            "eq_mid",
            "eq_hi",
        ]
        .into_iter()
        .chain(MOD_KNOBS)
        .chain(["rvrb", "rvrb_b", "shift"])
        {
            ids.push(format!("mixer{c}.{n}"));
        }
    }
    for s in 1..=4 {
        ids.push(format!("mixer.slot{s}"));
    }
    for (sec, _, names) in SECOND_FX {
        for n in names {
            ids.push(format!("{sec}.{n}"));
        }
    }
    ids.push("dist.kind".into());
    ids.push("dist_b.kind".into());
    ids.extend(TAPE_OTT.iter().map(|x| x.0.to_string()));
    for c in 1..=4 {
        for n in CCOMP_NAMES {
            ids.push(format!("ccomp{c}.{n}"));
        }
    }
    for c in 1..=4 {
        for n in SC_NAMES {
            ids.push(format!("ccomp{c}.{n}"));
        }
    }
    let mut v: Vec<(String, u8)> = ids
        .into_iter()
        .filter_map(|id| match mixer_target(&id) {
            Some(MixerTarget::Global(g)) => Some((id, g)),
            _ => None,
        })
        .collect();
    v.sort_by_key(|x| x.1);
    v
}

/// This fork: the mixer controllers between the original's and this fork's effects
/// ([`orb_engine::frame::LFO`]..): what a song's automation moves that a song keeps elsewhere
/// (the LFOs' knobs, SOLO and MUTE, the master's fader, the tempo, the shuffle), so an `.rbsx` has
/// their song-mode tracks only, under these names.
pub fn song_mixer_ids() -> Vec<(String, u8)> {
    use orb_engine::frame::{LFO, MASTER, MUTE, SHUFFLE, SOLO, TEMPO};
    let mut v = Vec::new();
    for k in 0..2usize {
        for (p, name) in crate::lfo::PARAMS.into_iter().enumerate() {
            for (w, which) in ["rate", "amount"].into_iter().enumerate() {
                let g = LFO + (10 * k + 2 * p + w) as u8;
                v.push((format!("song.lfo{}.{name}.{which}", k + 1), g));
            }
        }
    }
    v.extend((0..4).map(|c| (format!("song.mute{}", c + 1), MUTE + c)));
    v.extend((0..4).map(|c| (format!("song.solo{}", c + 1), SOLO + c)));
    v.push(("song.master".into(), MASTER));
    v.push(("song.tempo".into(), TEMPO));
    v.push(("song.shuffle".into(), SHUFFLE));
    v
}

/// This fork: the mixer controller of an LFO's RATE or AMOUNT knob (`tb303_1.cutoff_lfo`).
pub fn lfo_ctrl(id: &str) -> Option<u8> {
    let (knob, which) = id.rsplit_once('_')?;
    let w = ["lfo", "amt"].iter().position(|&n| n == which)?;
    let (k, p) = crate::lfo::target_of(knob)?;
    Some(orb_engine::frame::LFO + (10 * k + 2 * p + w) as u8)
}

/// This fork: the mixer controller of a second effect's control (`dist_b.amount`), or of a
/// channel's knob of one (`mixer2.delay_b`: the send into the second delay; `mixer2.pcf_b`:
/// how much of the second PCF the channel hears).
fn second_fx(id: &str) -> Option<u8> {
    use orb_engine::frame::{SEND_B, WET_B};
    let (sec, name) = id.split_once('.')?;
    if let Some(&(_, first, names)) = SECOND_FX.iter().find(|f| f.0 == sec) {
        let p = names.iter().position(|&n| n == name)?;
        return Some(first + p as u8);
    }
    let c = sec
        .strip_prefix("mixer")
        .and_then(|n| n.parse::<u8>().ok())
        .filter(|n| (1..=4).contains(n))?
        - 1;
    match name {
        // the channel's EQ (not a second effect's, but named as one: the channel's knob)
        "eq_lo" => Some(orb_engine::frame::EQ + 3 * c),
        "eq_mid" => Some(orb_engine::frame::EQ + 3 * c + 1),
        "eq_hi" => Some(orb_engine::frame::EQ + 3 * c + 2),
        "delay_b" => Some(SEND_B + c),
        "dist_b" => Some(WET_B + 3 * c),
        "pcf_b" => Some(WET_B + 3 * c + 1),
        "comp_b" => Some(WET_B + 3 * c + 2),
        // the sends into the reverbs
        "rvrb" => Some(orb_engine::frame::RVRB_SEND + 2 * c),
        "rvrb_b" => Some(orb_engine::frame::RVRB_SEND + 2 * c + 1),
        // and into the pitch shifter
        "shift" => Some(orb_engine::frame::SHIFT_SEND + c),
        _ => MOD_KNOBS
            .iter()
            .position(|&n| n == name)
            .map(|i| orb_engine::frame::MOD_SEND + 6 * c + i as u8),
    }
}

/// This fork: the channel (0..4) and insert (0 DIST, 1 PCF, 2 COMP) of a mixer knob's wet
/// amount id (`mixerN.dist_wet`, `.pcf_wet`, `.comp_wet`).
pub fn wet_of(id: &str) -> Option<(usize, usize)> {
    let base = id.strip_suffix("_wet")?;
    let (c, name) = crate::model::mixer_insert(base)?;
    let k = ["dist", "pcf", "comp"].iter().position(|&n| n == name)?;
    Some((c, k))
}

/// This fork: the lamps of the delays' TAPE and of the COMPs' OTT, and their controllers.
pub const TAPE_OTT: [(&str, u8); 4] = {
    use orb_engine::frame::{OTT, TAPE};
    [
        ("delay.tape", TAPE),
        ("delay_b.tape", TAPE + 1),
        ("comp.ott", OTT),
        ("comp_b.ott", OTT + 1),
    ]
};

/// This fork: a mixer channel's COMP face's controls, in controller order
/// ([`orb_engine::frame::CCOMP`]).
pub const CCOMP_NAMES: [&str; 4] = ["on", "ratio", "thres", "ott"];

/// This fork: the channel (0..4) and control (`CCOMP_NAMES`) of a channel COMP face's id
/// (`ccomp2.ratio`).
pub fn ccomp_of(id: &str) -> Option<(usize, usize)> {
    let (sec, name) = id.split_once('.')?;
    let c = sec
        .strip_prefix("ccomp")?
        .parse::<usize>()
        .ok()?
        .checked_sub(1)?;
    let i = CCOMP_NAMES.iter().position(|&n| n == name)?;
    (c < 4).then_some((c, i))
}

/// This fork: the channels' sidechain controls on their COMP faces, in controller order
/// ([`orb_engine::frame::SC`]): the SC knob and the 808 / 909 lamp (a drum machine's shows the
/// other one, [`orb_engine::frame::sc_source`]).
pub const SC_NAMES: [&str; 2] = ["sc", "sc_src"];

/// This fork: the channel (0..4) and control (`SC_NAMES`) of a sidechain control's id
/// (`ccomp1.sc`).
pub fn sc_of(id: &str) -> Option<(usize, usize)> {
    let (sec, name) = id.split_once('.')?;
    let c = sec
        .strip_prefix("ccomp")?
        .parse::<usize>()
        .ok()?
        .checked_sub(1)?;
    let i = SC_NAMES.iter().position(|&n| n == name)?;
    (c < 4).then_some((c, i))
}

/// This fork: what a channel COMP face's control `(c, i)` sets on the channel the song's
/// compressor is on (`comp_id`, 2..5 channel 1..4): the song's compressor's ON, RATIO and THRES
/// and its OTT, which an `.rbs` keeps; the other channels have their own ([`CCOMP_NAMES`]).
pub fn song_comp_id(i: usize) -> &'static str {
    ["comp.on", "comp.ratio", "comp.threshold", "comp.ott"][i.min(3)]
}

/// The gain-reduction LEDs of the COMP, the second COMP and (this fork) the channels' own.
type GrLeds = ([u8; 9], [u8; 9], [[u8; 9]; 4]);

pub fn mixer_target(id: &str) -> Option<MixerTarget> {
    match id {
        "master.fader" => return Some(MixerTarget::Global(0)),
        "mixer.comp_id" => return Some(MixerTarget::Global(1)),
        "mixer.pcf_id" => return Some(MixerTarget::Global(2)),
        // this fork: the master's LIMIT key and its AMT knob
        "master.limit" => return Some(MixerTarget::Global(orb_engine::frame::LIMIT)),
        "master.limit_amt" => return Some(MixerTarget::Global(orb_engine::frame::LIMIT_AMT)),
        // this fork: the DISTs' kinds (their lamps)
        "dist.kind" => return Some(MixerTarget::Global(orb_engine::frame::DIST_KIND)),
        "dist_b.kind" => return Some(MixerTarget::Global(orb_engine::frame::DIST_KIND + 1)),
        _ => {}
    }
    // this fork: the channels' sidechain
    if let Some((c, i)) = sc_of(id) {
        return Some(MixerTarget::Global(
            orb_engine::frame::SC + 2 * c as u8 + i as u8,
        ));
    }
    // this fork: the channels' own compressors
    if let Some((c, i)) = ccomp_of(id) {
        return Some(MixerTarget::Global(
            orb_engine::frame::CCOMP + 4 * c as u8 + i as u8,
        ));
    }
    // this fork: the delays' TAPE and the COMPs' OTT (their lamps)
    if let Some(&(_, g)) = TAPE_OTT.iter().find(|x| x.0 == id) {
        return Some(MixerTarget::Global(g));
    }
    // this fork: a channel's DIST, PCF and COMP wet amounts (the knobs' values above 0)
    if let Some((c, k)) = wet_of(id) {
        return Some(MixerTarget::Global(
            orb_engine::frame::WET + 3 * c as u8 + k as u8,
        ));
    }
    // the second effects' controls, the channels' sends into the second delay and their wet
    // amounts of the other second effects
    if let Some(g) = second_fx(id) {
        return Some(MixerTarget::Global(g));
    }
    // the effects slots' effects
    if let Some(s) = id
        .strip_prefix("mixer.slot")
        .and_then(|n| n.parse::<u8>().ok())
        .filter(|n| (1..=4).contains(n))
    {
        return Some(MixerTarget::Global(orb_engine::frame::SLOT + s - 1));
    }
    // and the PCF and the COMP also on more channels
    if let Some((c, k)) = crate::model::more_of(id) {
        return Some(MixerTarget::Global(
            orb_engine::frame::MORE + 2 * c as u8 + k as u8,
        ));
    }
    if let Some(g) = lfo_ctrl(id) {
        return Some(MixerTarget::Global(g));
    }
    let (sec, name) = id.split_once('.')?;
    let c = sec
        .strip_prefix("mixer")?
        .parse::<u8>()
        .ok()?
        .checked_sub(1)?;
    // this fork: the channel's SOLO and MUTE lamps
    let lamp = match name {
        "solo" => Some(orb_engine::frame::SOLO),
        "activity" => Some(orb_engine::frame::MUTE),
        _ => None,
    };
    if let Some(g) = lamp.filter(|_| c < 4) {
        return Some(MixerTarget::Global(g + c));
    }
    let k = match name {
        "mute" => 0,
        "level" => 1,
        "pan" => 2,
        "delay" => 3,
        "dist" => 4,
        _ => return None,
    };
    (c < 4).then_some(MixerTarget::Channel(c, k))
}

/// The value of every knob and fader of the panel in `engine`, a new empty song as the song
/// constructor made it, by layout id: the values [`Link::follow_values`] gives the panel for such a
/// song (the devices' live blocks, the mixer's pan and delay send, the shuffle). The values are the
/// device constructors' and do not depend on the kit; a drum machine built without samples is
/// a placeholder with no live block, so its knobs are left out.
fn new_song_knobs(
    engine: &Engine,
    controls: &HashMap<String, (Device, u8)>,
) -> HashMap<String, u8> {
    let f = &engine.frame;
    let d = &f.devices;
    let live = |dev: Device, c: u8| {
        let (block, i) = match dev {
            Device::Mixer => return None,
            Device::Tr909 => (d.channels[3].live(), tr909::internal_index(c as usize)),
            Device::Tb303_1 | Device::Tb303_2 | Device::Tr808 => {
                (d.channels[dev as usize - 1].live(), c as usize)
            }
            Device::Delay => (d.delay.live(), c as usize),
            Device::Distortion => (d.dist.live(), c as usize),
            Device::Pcf => (d.pcf.live(), c as usize),
            Device::Compressor => (d.comp.live(), c as usize),
        };
        // this fork's controllers (the 303's sub, the GLTCHes') are not in the block
        let fork = match dev {
            Device::Tb303_1 | Device::Tb303_2 => d.channels[dev as usize - 1].fork_param(c),
            Device::Delay => d.delay.fork_param(c),
            _ => None,
        };
        fork.or_else(|| block.get(i).copied())
    };
    let mut knobs = HashMap::new();
    for c in crate::layout::controls() {
        if c.kind != "knob" && c.kind != "fader" {
            continue;
        }
        let v = match mixer_target(&c.id) {
            // the faders (this fork: a double click sets them too)
            Some(MixerTarget::Global(0)) => Some(d.mixer.live.master),
            Some(MixerTarget::Global(orb_engine::frame::LIMIT_AMT)) => Some(d.mixer.live.limit_amt),
            // this fork: the second effects' knobs and the channels' knobs of them
            Some(MixerTarget::Global(g)) if g >= orb_engine::frame::DELAY_B => d.mixer.live.fork(g),
            Some(MixerTarget::Channel(ch, 1)) => Some(d.mixer.live.channels[ch as usize].level),
            Some(MixerTarget::Channel(ch, 2)) => Some(d.mixer.live.channels[ch as usize].pan),
            Some(MixerTarget::Channel(ch, 3)) => Some(d.mixer.live.channels[ch as usize].send),
            Some(_) => None,
            None if c.id == "transport.shuffle" => Some(f.seq.globals.shuffle),
            None => controls.get(&c.id).and_then(|&(dev, ctrl)| live(dev, ctrl)),
        };
        if let Some(v) = v {
            knobs.insert(c.id, v);
        }
    }
    knobs
}

/// The meter state 0..=10 of a meter byte 0..=127 (the peak, linear: 127 is full scale). This
/// fork reads it in decibels, as the master meter's scale is printed (CLIP, -6, -12, -24 and
/// -36 dB at 94%, 76%, 56%, 32% and 8% of its height), so a signal well below full scale still
/// lights most of a meter; the linear reading this replaced lit a -12 dB signal three tenths
/// up. Any signal lights at least the first LED; 127 (full scale or more) lights them all.
pub fn meter_state(byte: u8) -> u8 {
    if byte == 0 {
        return 0;
    }
    if byte >= 127 {
        return 10;
    }
    const SCALE: [(f64, f64); 5] = [
        (-36.0, 0.08),
        (-24.0, 0.32),
        (-12.0, 0.56),
        (-6.0, 0.76),
        (0.0, 0.94),
    ];
    let db = 20.0 * (byte as f64 / 127.0).log10();
    let frac = if db <= SCALE[0].0 {
        // below -36 dB, down to nothing at -48 dB
        SCALE[0].1 * ((db + 48.0) / 12.0).max(0.0)
    } else {
        SCALE
            .windows(2)
            .find(|w| db <= w[1].0)
            .map(|w| {
                let ((d0, f0), (d1, f1)) = (w[0], w[1]);
                f0 + (f1 - f0) * (db - d0) / (d1 - d0)
            })
            .unwrap_or(SCALE[4].1)
    };
    ((frac * 10.0).ceil() as u8).clamp(1, 10)
}

/// The nodes of a song's pool the automation leaves free (for recording).
const ROOM: usize = 4000;

/// What was taken away of each parameter ([`Link::clear_lane`]), the last time last.
pub type Cleared = BTreeMap<Key, Vec<Vec<(i32, u8)>>>;

/// Controller `ctrl`'s events in a track, one a tick (of one tick the last one counts).
fn events_of(track: &[TrackEvent], ctrl: u8) -> Vec<(i32, u8)> {
    let mut l: Vec<(i32, u8)> = Vec::new();
    for e in track.iter().filter(|e| e.ctrl == ctrl) {
        match l.last_mut() {
            Some(x) if x.0 == e.tick => x.1 = e.value,
            _ => l.push((e.tick, e.value)),
        }
    }
    l
}

/// The channel (0..4) and insert (0 DIST, 1 PCF) that parameter `key` is the amount of. An
/// insert's amount is heard while its key is on, and the panel has one knob for the two: such a
/// parameter's values are the knob's, 0 while the key is off, and what is sent for them moves
/// the key as well ([`key_events`]).
fn insert_of((d, ctrl): Key) -> Option<(usize, usize)> {
    use orb_engine::frame::{MORE, WET};
    if d != Device::Mixer.id() || !(WET..MORE).contains(&ctrl) {
        return None;
    }
    let x = usize::from(ctrl - WET);
    (x % 3 < 2).then_some((x / 3, x % 3))
}

/// The controller of an insert's key that an automation moves: the DIST's own, the PCF's of
/// more channels.
fn key_ctrl((c, k): (usize, usize)) -> u8 {
    match k {
        0 => 9 + 6 * c as u8,
        _ => orb_engine::frame::MORE + 2 * c as u8,
    }
}

/// The song's PCF's channel.
const PCF_ID: u8 = 2;

/// Parameter `key`'s events in its track; of an insert's amount what its knob does (from the
/// song's start on; what has no event is as `mixer` has it), where `start`, if above 0, is the
/// amount at the song's start when the song has none. After the key goes off the next event of
/// the amount counts again, as of any other knob.
fn values_of(track: &[TrackEvent], mixer: &MixerParams, key: Key, start: u8) -> Vec<(i32, u8)> {
    use orb_engine::frame::WET_FULL;
    let Some((c, k)) = insert_of(key) else {
        return events_of(track, key.1);
    };
    let own = key_ctrl((c, k));
    let mut id = mixer.pcf_id;
    let mut on = match k {
        0 => mixer.channels[c].dist != 0,
        _ => mixer.more[c][0] != 0,
    };
    let mut wet = match start {
        0 => mixer.wet[c][k],
        v => v,
    };
    let mut out: Vec<(i32, u8)> = Vec::new();
    let mut i = 0;
    let mut tick = 0;
    loop {
        // the events of one tick, the first ones with those before the start
        let (mut keyed, mut moved) = (tick == 0, false);
        while let Some(e) = track.get(i).filter(|e| e.tick <= tick) {
            if e.ctrl == own {
                (on, keyed) = (e.value != 0, true);
            } else if k == 1 && e.ctrl == PCF_ID {
                (id, keyed) = (e.value, true);
            } else if e.ctrl == key.1 {
                (wet, moved) = (e.value.min(WET_FULL), true);
            }
            i += 1;
        }
        let sounds = on || (k == 1 && usize::from(id) == c + 1);
        if keyed || moved {
            let v = if sounds || !keyed { wet } else { 0 };
            if out.last().is_none_or(|l| l.1 != v) {
                out.push((tick, v));
            }
        }
        match track.get(i) {
            Some(e) => tick = e.tick,
            None => return out,
        }
    }
}

/// The key's events for an insert's amount's `values`: on while they are above 0.
fn key_events(values: &[(i32, u8)]) -> Vec<(i32, u8)> {
    let mut out: Vec<(i32, u8)> = Vec::new();
    for &(t, v) in values {
        let on = u8::from(v > 0);
        if out.last().is_none_or(|l| l.1 != on) {
            out.push((t, on));
        }
    }
    out
}

/// The bars of the rows' tracks (the arranger's, this fork).
fn row_cells(tracks: &[Vec<TrackEvent>; 9]) -> [Vec<u8>; 4] {
    ROW_DEVICES.map(|d| orb_engine::seq::cells(&tracks[d as usize]))
}

/// The panel's player link.
pub struct Link {
    player: Player,
    /// The drum machines' sounds' pans and effects switches the newest song has (this fork).
    voice_mix: [VoiceMix; 2],
    /// The GLTCHes' steps the newest song has ([`Link::sync_glitch`]).
    glitch: [[Cell; orb_engine::glitch::STEPS]; orb_engine::glitch::COUNT],
    controls: HashMap<String, (Device, u8)>,
    /// The value each knob has in a new empty song ([`Link::knob_default`]).
    knob_defaults: HashMap<String, u8>,
    /// The four pattern arrays (32 patterns each), as the engine holds them.
    patterns: [Vec<u8>; 4],
    /// The pattern each section edits: the selected one.
    row_pattern: [u8; 4],
    /// The pattern whose steps the model shows, per section.
    shown: [Option<u8>; 4],
    backlog: VecDeque<Command>,
    /// The engine's frame count when the last commands were queued.
    mark: u64,
    /// The messages sent so far, when turned on (`Some`).
    pub log: Option<Vec<Msg>>,
    /// The drum samples of the newest song (its mod's), whose startup sound
    /// [`Link::startup_sound`] plays.
    kit: Option<Arc<SampleSet>>,
    /// This fork's KIT menu: the 808's and the 909's own kits, `None` while it plays the
    /// song's (`kit`).
    machine_kit: [Option<Arc<SampleSet>>; 2],
    /// The generation and revision last published after recording changed the open song.
    recorded_at: Option<(u32, u64)>,
    /// The first player generation that can be the open song: a copy of an older song's tracks
    /// is not the open song's.
    tracks_from: u32,
    /// The open song's latest tracks, initially from its built engine, then from the callback.
    loaded: [Vec<TrackEvent>; 9],
    /// The generation and revision last copied into `loaded`.
    loaded_at: Option<(u32, u64)>,
    /// This fork's arranger: the bars of the four rows' tracks in `loaded`
    /// ([`orb_engine::seq::cells`]).
    cells: [Vec<u8>; 4],
    /// The arrangement changes sent to the open song: a publication of its tracks that does
    /// not count them all yet is older than `loaded`.
    arranges_sent: u64,
    /// This fork's automation: the song's lanes, the changes sent to the open song (as
    /// `arranges_sent`), and where a recording has changed them ([`Link::take_recorded`]).
    lanes: BTreeMap<Key, Lane>,
    automations_sent: u64,
    lanes_recorded: Vec<(Key, i32, i32)>,
    /// What [`Link::clear_lane`] took away, for Undo: the events under the points, or the
    /// track's.
    cleared: Cleared,
    /// The song's end sent last ([`Link::send_end`]).
    end_sent: i32,
    /// The open song's saved blocks while the engine plays it in song mode
    /// ([`Link::song_mode_blocks`]).
    saved: Option<SavedBlocks>,
    /// The gain-reduction LEDs [`Link::moving`] saw last.
    shown_gr: Option<GrLeds>,
    /// The mixer's live parameters the last snapshot had (this fork: what an `.rbsx` keeps of
    /// the effects slots, `rbsx.rs`).
    mixer: orb_engine::frame::MixerParams,
}

/// The device parameters the original's save writes for a song in song mode, as the engine
/// last published them (task-159): each device's pattern-mode copy, and the mixer's with its
/// live master and channel enables ([`orb_player::Snapshot::saved`],
/// [`orb_player::Snapshot::saved_mixer`]; `docs/song_load.md` section 4.10). The live values
/// the panel shows then are the tracks' and the panel's, which the save does not write.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SavedBlocks {
    /// By device id, indexed as the device's live block (index 0, the mixer, is empty).
    pub blocks: [LiveBlock; 9],
    pub mixer: MixerParams,
    /// This fork: the 303s' sub-oscillator levels (`Snapshot::saved_sub`), the GLTCHes'
    /// settings (`Snapshot::saved_glitch`).
    pub sub: [u8; 2],
    pub glitch: [[u8; orb_engine::glitch::PARAMS as usize]; orb_engine::glitch::COUNT],
}

impl SavedBlocks {
    /// Controller `c` of device `d` (not the mixer), by controller number.
    pub fn param(&self, d: Device, c: u8) -> Option<u8> {
        if d == Device::Delay
            && let Some((g, p)) = orb_engine::glitch::of_ctrl(c)
        {
            return Some(self.glitch[g][p as usize]);
        }
        if c == orb_engine::tb303::SUB {
            return match d {
                Device::Tb303_1 => Some(self.sub[0]),
                Device::Tb303_2 => Some(self.sub[1]),
                _ => None,
            };
        }
        let i = if d == Device::Tr909 {
            tr909::internal_index(c as usize)
        } else {
            c as usize
        };
        self.blocks[d as usize].as_slice().get(i).copied()
    }
}

impl Link {
    /// A link to a new player with the drum samples `samples` and the audio half to run in the
    /// callback.
    pub fn new(tables: Arc<Tables>, samples: Option<Arc<SampleSet>>) -> (Link, Audio) {
        let kit = samples.clone();
        let (player, mut audio) = Player::new(tables, samples);
        // the new empty song's patterns, as its constructor made them
        let patterns = std::array::from_fn(|c| {
            audio.current_mut().frame.devices.channels[c]
                .patterns_mut()
                .map(|p| p.to_vec())
                .unwrap_or_default()
        });
        let loaded = std::array::from_fn(|t| audio.current_mut().frame.seq.events(t).to_vec());
        let cells = row_cells(&loaded);
        let controls = controls();
        let knob_defaults = new_song_knobs(audio.current_mut(), &controls);
        let link = Link {
            player,
            controls,
            knob_defaults,
            patterns,
            row_pattern: [0; 4],
            shown: [None; 4],
            backlog: VecDeque::new(),
            mark: 0,
            log: None,
            kit,
            machine_kit: [None, None],
            recorded_at: None,
            tracks_from: 0,
            loaded,
            loaded_at: None,
            cells,
            arranges_sent: 0,
            lanes: BTreeMap::new(),
            automations_sent: 0,
            lanes_recorded: Vec::new(),
            cleared: Cleared::new(),
            end_sent: orb_engine::seq::NO_END,
            saved: None,
            shown_gr: None,
            mixer: Default::default(),
            voice_mix: [VoiceMix::default(); 2],
            glitch: [[Cell::default(); orb_engine::glitch::STEPS]; orb_engine::glitch::COUNT],
        };
        (link, audio)
    }

    /// The value (0..=127) the knob or fader `id` has in a new empty song, which a double click
    /// sets. `None` for an id that is neither, and for a drum machine's knob on a link made
    /// without samples.
    pub fn knob_default(&self, id: &str) -> Option<u8> {
        // the FLIP faces' pans (this fork): the middle
        let (sec, name) = id.split_once('.')?;
        if crate::model::FLIP_FACES.contains(&sec) && name.starts_with("pan") {
            return Some(orb_engine::frame::voices::PAN_CENTER);
        }
        self.knob_defaults.get(id).copied()
    }

    /// The open song's tracks when recording has changed them since it was opened (the merge
    /// of the loop wrap, record off or the song end), else `None`: Save writes these, as the
    /// original's save writes the tracks it reads back from the DLL (`sub_437CFF`).
    pub fn recorded_tracks(&self) -> Option<&[Vec<TrackEvent>; 9]> {
        self.recorded_at.map(|_| &self.loaded)
    }

    /// The open song's latest known engine tracks, including constructor events and any
    /// published merges or stop prunes. Before its load runs, these are the built song's tracks.
    /// The mixer's live parameters as the last [`Link::follow`] saw them.
    pub fn mixer(&self) -> &orb_engine::frame::MixerParams {
        &self.mixer
    }

    pub fn loaded_tracks(&self) -> &[Vec<TrackEvent>; 9] {
        &self.loaded
    }

    /// The device parameters Save writes when the engine plays the open song in song mode:
    /// `Some` from the first snapshot the panel follows that is in song mode, `None` in pattern
    /// mode (Save writes the panel's values, the live ones, as the original's queries do then)
    /// and after a load until the panel has followed the new song (the panel then holds the
    /// song's own blocks). The mode is the engine's, not the panel's: a mode switch the engine
    /// has not run yet has not moved the blocks either.
    pub fn song_mode_blocks(&self) -> Option<&SavedBlocks> {
        self.saved.as_ref()
    }

    /// Whether what the panel shows of the engine can still change by itself, after
    /// [`Link::sync`] (task-153, the repaint rule of `docs/ui_spec.md` section 16): the song
    /// plays, a meter is lit, the gain-reduction LEDs changed, or the snapshot does
    /// not show the last commands sent yet. While this holds the window repaints at the meter
    /// rate; otherwise only input (or an animation of its own) repaints it. A loaded song that
    /// waits for Play is not followed (module doc), so it moves nothing.
    pub fn moving(&mut self, panel: &Panel) -> bool {
        let mark = self.mark;
        let s = self.player.snapshot();
        let (playing, frames) = (s.playing, s.frames);
        // the compressor's reduction holds its last value in silence: it moves only when it
        // changes
        let gr = (panel.gr_leds, panel.gr_leds_b, panel.gr_ccomp);
        let gr_moved = self.shown_gr.replace(gr) != Some(gr);
        playing
            || frames <= mark
            || !self.backlog.is_empty()
            || panel.meters.values().any(|&m| m > 0)
            || gr_moved
    }

    /// Which copy [`Link::recorded_tracks`] is (the player's generation and track revision): it
    /// changes when recording changes the open song's tracks.
    pub fn recorded_revision(&self) -> Option<(u32, u64)> {
        self.recorded_at
    }

    /// The engine's values are taken only from a snapshot with more frames than this: the one
    /// after the first call that can have drained the commands sent last.
    pub fn adopts_after(&self) -> u64 {
        self.mark
    }

    pub fn player(&mut self) -> &mut Player {
        &mut self.player
    }

    /// The pattern arrays as the link knows them (the song's, with the panel's edits).
    pub fn patterns(&self) -> &[Vec<u8>; 4] {
        &self.patterns
    }

    /// This fork (undo.rs): the panel's views of the patterns (the 303s' steps, the rows'
    /// lengths and shuffles, the drum machines' selected patterns) read again from the
    /// pattern arrays, after an undo or a redo changed them.
    pub fn refresh_views(&mut self, panel: &mut Panel) {
        self.shown = [None; 4];
        self.fill_views(panel);
    }

    // ---- loading ------------------------------------------------------------------------

    /// Opens `song`: builds it and queues it as the newest song, and resets the panel to its
    /// values (the data blocks as the pattern mode shows them). A song that is playing is
    /// stopped first: the new song is current at once, stopped, and starts when Play is
    /// pressed. The song's own drum samples are `samples`. A song the node pool refuses
    /// ([`LoadRefused`]) is not opened: the current song, the panel and the kit stay as they
    /// were.
    pub fn load(
        &mut self,
        song: &Song,
        samples: Option<Arc<SampleSet>>,
        panel: &mut Panel,
    ) -> Result<(), LoadRefused> {
        let engine = self.player.build(song, samples.clone())?;
        self.queue_song(engine, samples, panel);
        let g = &song.globals;
        *panel = Panel::new();
        let t = &mut panel.transport;
        t.tempo = g.tempo as i32;
        t.song_mode = g.song_mode != 0;
        t.looping = g.loop_on != 0;
        t.loop_start = g.loop_start as i32;
        t.loop_end = g.loop_end as i32;
        panel.adopt("transport.shuffle", g.shuffle as i32);
        let payloads: Vec<Vec<u8>> = Device::ALL
            .iter()
            .map(|&d| song.device_payload(d))
            .collect();
        for (r, d) in ROW_DEVICES.into_iter().enumerate() {
            let payload = &payloads[d as usize];
            let (base, plen, _) = layout(r);
            self.patterns[r] = payload[base..base + 32 * plen].to_vec();
            // a song file may hold a selection past 31; the arrays have 32 patterns
            let sel = payload[1].min(31);
            self.row_pattern[r] = sel;
            panel.rows[r].pattern = sel;
            panel.rows[r].bank = sel / 8;
        }
        self.shown = [None; 4];
        for (id, &(d, c)) in &self.controls {
            // (this fork's controllers are not in the block: rbsx.rs gives them)
            if let Some(&v) = payloads[d as usize].get(c as usize)
                && !(d == Device::Delay && orb_engine::glitch::of_ctrl(c).is_some())
            {
                panel.adopt(id, v as i32);
            }
        }
        let m = &payloads[Device::Mixer as usize];
        panel.adopt("master.fader", m[0] as i32);
        panel.adopt("mixer.comp_id", m[1] as i32);
        panel.adopt("mixer.pcf_id", m[2] as i32);
        for c in 0..4 {
            for (k, name) in ["mute", "level", "pan", "delay", "dist"]
                .into_iter()
                .enumerate()
            {
                panel.adopt(&format!("mixer{}.{name}", c + 1), m[5 + 6 * c + k] as i32);
            }
        }
        self.fill_views(panel);
        self.flush_marked();
        Ok(())
    }

    /// File > New: a new empty song as the song constructor makes it (the state of the player
    /// at the app's start, [`Link::new`]), queued as [`Link::load`] queues a song: the open
    /// song stops, the panel is new and takes the engine's values at the next snapshot.
    pub fn load_new(&mut self, samples: Option<Arc<SampleSet>>, panel: &mut Panel) {
        let mut engine = self.player.build_new(samples.clone());
        let patterns = std::array::from_fn(|c| {
            engine.frame.devices.channels[c]
                .patterns_mut()
                .map(|p| p.to_vec())
                .unwrap_or_default()
        });
        // the old song's pending panel events are forwarded first, into the old mirror
        self.queue_song(engine, samples, panel);
        self.patterns = patterns;
        self.row_pattern = [0; 4];
        self.shown = [None; 4];
        *panel = Panel::new();
        self.fill_views(panel);
        self.flush_marked();
    }

    /// Queues `engine` as the newest song after a Stop, and forgets the old song's recording.
    fn queue_song(
        &mut self,
        engine: Box<Engine>,
        samples: Option<Arc<SampleSet>>,
        panel: &mut Panel,
    ) {
        // what the panel did before is sent first (the panel is replaced after)
        self.forward(panel);
        self.kit = samples;
        self.machine_kit = [None, None];
        self.loaded = std::array::from_fn(|t| engine.frame.seq.events(t).to_vec());
        self.mixer = engine.frame.devices.mixer.live;
        self.loaded_at = None;
        self.cells = row_cells(&self.loaded);
        self.arranges_sent = 0;
        self.lanes.clear();
        self.lanes_recorded.clear();
        self.cleared.clear();
        self.automations_sent = 0;
        // the open song stops first (task-090): the new song then becomes current at once, at
        // its start, stopped, instead of waiting as the pending song behind a playing one
        self.backlog.push_back(Command::Stop);
        self.backlog.push_back(Command::Load(engine));
        self.end_sent = orb_engine::seq::NO_END;
        self.send_end();
        // the new song's sounds' pans and effects switches are neutral (this fork)
        self.voice_mix = [VoiceMix::default(); 2];
        self.glitch = [[Cell::default(); orb_engine::glitch::STEPS]; orb_engine::glitch::COUNT];
        self.recorded_at = None;
        self.saved = None;
        // Every Load queued here becomes current at once (the Stop before it), so each raises
        // the player's generation by exactly one; a pending song would break `tracks_from`.
        debug_assert!(
            !self.player.snapshot().pending,
            "a load waits behind a playing song"
        );
        self.tracks_from = self.tracks_from.max(self.player.snapshot().generation) + 1;
    }

    /// The Mods menu's mod change of the open song (song msg 19): the pending panel events go
    /// first, then the drum machines of the newest song take `samples`
    /// ([`Player::set_mod`], docs/rbm.md section 14).
    pub fn set_mod(&mut self, samples: Arc<SampleSet>, panel: &mut Panel) {
        self.forward(panel);
        self.kit = Some(samples.clone());
        self.machine_kit = [None, None];
        if let Err(c) = self.player.set_mod(samples) {
            // a full queue: the change waits in the backlog, behind what is queued
            self.backlog.push_back(c);
        }
        self.flush_marked();
    }

    /// Top-level msg 58 with the newest song's mod: the preview player plays its startup
    /// sound (slot 46, [`Command::Preview`]; docs/export_state.md section 8). Nothing without
    /// drum samples.
    pub fn startup_sound(&mut self) {
        let Some(kit) = &self.kit else {
            return;
        };
        // behind what waits in the backlog
        let sample = kit.shared(STARTUP_ID);
        self.backlog
            .push_back(Command::Preview(Box::new(Preview::new(sample))));
        self.flush();
    }

    /// The drum samples of the kit that plays (this fork: a heard drum, `audition.rs`).
    pub fn kit(&self) -> Option<Arc<SampleSet>> {
        self.kit.clone()
    }

    /// The drum samples drum machine `device` plays: its own kit (this fork's KIT menu), else
    /// the song's.
    pub fn kit_of(&self, device: Device) -> Option<Arc<SampleSet>> {
        let k = usize::from(device == Device::Tr909);
        self.machine_kit[k].clone().or_else(|| self.kit.clone())
    }

    /// Whether drum machine `device` plays a kit of its own (this fork's KIT menu).
    pub fn has_kit_of(&self, device: Device) -> bool {
        self.machine_kit[usize::from(device == Device::Tr909)].is_some()
    }

    /// This fork's KIT menu: only drum machine `device` takes `samples`, its own kit (`own`) or
    /// the song's again. The pending panel events go first, as for the Mods menu.
    pub fn set_kit_of(
        &mut self,
        device: Device,
        samples: Arc<SampleSet>,
        own: bool,
        panel: &mut Panel,
    ) {
        self.forward(panel);
        let k = usize::from(device == Device::Tr909);
        self.machine_kit[k] = own.then(|| samples.clone());
        if let Err(c) = self.player().set_kit_of(device, samples) {
            self.backlog.push_back(c);
        }
        self.flush_marked();
    }

    /// The preview player plays `audio` (mono int16, this fork: the note a 303 key plays in
    /// pitch mode, `audition.rs`), in place of what it played.
    pub fn preview(&mut self, audio: &[i16]) {
        self.preview_sample(Arc::new(orb_engine::samples::Sample::from_audio(audio)));
    }

    /// The preview player plays `sample` (this fork's startup sound, startup.rs).
    pub fn preview_sample(&mut self, sample: Arc<orb_engine::samples::Sample>) {
        self.backlog
            .push_back(Command::Preview(Box::new(Preview::new(sample))));
        self.flush();
    }

    /// Fills the model's pattern views from the pattern arrays: the 303s' steps, the lengths and
    /// shuffle flags, and the drum step strips of a section whose selected pattern changed.
    fn fill_views(&mut self, panel: &mut Panel) {
        for r in 0..4 {
            let (_, plen, slen) = layout(r);
            let pat = &self.patterns[r];
            if self.shown[r].is_none() {
                for p in 0..32 {
                    let h = &pat[p * plen..];
                    panel.rows[r].shuffle[p] = h[0] != 0;
                    panel.rows[r].len[p] = h[1];
                    if r < 2 {
                        for s in 0..16 {
                            let b = &h[2 + slen * s..2 + slen * s + 6];
                            panel.synth[r].patterns[p][s] = Step303 {
                                note: b[0],
                                slide: b[1] != 0,
                                accent: b[2] != 0,
                                up: b[3] != 0,
                                down: b[4] != 0,
                                rest: b[5] != 0,
                            };
                        }
                    }
                }
            }
            // this fork: the patterns with something in them (a note, a hit)
            for p in 0..32 {
                let steps = &pat[p * plen + 2..(p + 1) * plen];
                panel.filled[r][p] = if r < 2 {
                    steps.chunks_exact(slen).any(|s| s[5] == 0)
                } else {
                    steps.iter().any(|&b| b != 0)
                };
            }
            let sel = panel.rows[r].pattern;
            if self.shown[r] != Some(sel) {
                self.shown[r] = Some(sel);
                self.row_pattern[r] = sel;
                let h = &pat[sel as usize * plen..];
                // only the drum rows have 12-byte steps; a 303 pattern is 98 bytes and the last
                // pattern (31) would run past the array
                if r >= 2 {
                    for s in 0..16 {
                        for i in 0..12 {
                            let b = h[2 + slen * s + i];
                            if r == 2 {
                                panel.steps808[i][s] = b != 0;
                            } else {
                                panel.steps909[i][s] = b;
                            }
                        }
                    }
                }
            }
        }
    }

    // ---- out ----------------------------------------------------------------------------

    /// The message(s) the original sends for a model event; updates the pattern arrays for the
    /// edits.
    pub fn messages(&mut self, e: &Event) -> Vec<Msg> {
        let dev = |d: Device, sub: u8, data: &[u8]| Msg::Device {
            dev: d.id(),
            sub,
            data: data.to_vec(),
        };
        match e {
            Event::Press { id } => match id.as_str() {
                "transport.play" => vec![Msg::Global { id: 1, value: 1 }],
                "transport.stop" => vec![Msg::Global { id: 1, value: 0 }],
                _ => vec![],
            },
            Event::Pattern { row, pattern } => {
                self.row_pattern[*row] = *pattern;
                let d = ROW_DEVICES[*row];
                vec![dev(d, param_sub(d).unwrap(), &[1, *pattern])]
            }
            Event::Set { id, value } => self.set_messages(id, *value),
            Event::Step808 {
                instrument,
                step,
                on,
            } => self.drum_step(2, *step, *instrument, *on as u8),
            Event::Step909 {
                instrument,
                step,
                value,
            } => self.drum_step(3, *step, *instrument, *value),
            Event::Step303 {
                synth,
                pattern,
                step,
                field,
                value,
            } => {
                let (_, plen, slen) = layout(*synth);
                self.patterns[*synth]
                    [plen * *pattern as usize + 2 + slen * step + *field as usize] = *value;
                vec![dev(
                    ROW_DEVICES[*synth],
                    header_sub(ROW_DEVICES[*synth]) + 3,
                    &[*pattern, *step as u8, *field, *value],
                )]
            }
            Event::PatternByte {
                row,
                pattern,
                at,
                value,
            } => {
                let (_, plen, slen) = layout(*row);
                if *row >= 4 || *pattern >= 32 || *at >= plen {
                    return vec![];
                }
                self.patterns[*row][plen * *pattern as usize + at] = *value;
                let d = ROW_DEVICES[*row];
                // the header's shuffle and length `{p, field, v}`, a step's byte
                // `{p, step, field, v}` (a 303's field, a drum machine's sound)
                let (sub, data) = match at {
                    0 | 1 => (header_sub(d), vec![*pattern, *at as u8, *value]),
                    _ => {
                        let (step, field) = ((at - 2) / slen, (at - 2) % slen);
                        let data = vec![*pattern, step as u8, field as u8, *value];
                        (header_sub(d) + 3, data)
                    }
                };
                vec![dev(d, sub, &data)]
            }
            Event::StepOwn {
                row,
                pattern,
                step,
                inst,
                value,
            } => {
                let [lo, hi] = value.to_le_bytes();
                let data = [*pattern, *step as u8, *inst as u8, lo, hi];
                vec![dev(ROW_DEVICES[*row], OWN_SUB, &data)]
            }
            Event::StepFx {
                row,
                pattern,
                step,
                value,
            } => {
                let data = [*pattern, *step as u8, *value];
                vec![dev(ROW_DEVICES[*row], OWN_SUB, &data)]
            }
            Event::Clear303 { synth, pattern } => {
                let (_, plen, _) = layout(*synth);
                let at = plen * *pattern as usize;
                let mut bytes = self.patterns[*synth][at..at + plen].to_vec();
                for s in 0..16 {
                    bytes[2 + 6 * s..8 + 6 * s].copy_from_slice(&[0, 0, 0, 0, 0, 1]);
                }
                self.patterns[*synth][at..at + plen].copy_from_slice(&bytes);
                let mut data = vec![*pattern];
                data.extend(bytes);
                vec![dev(
                    ROW_DEVICES[*synth],
                    header_sub(ROW_DEVICES[*synth]) + 2,
                    &data,
                )]
            }
        }
    }

    fn drum_step(&mut self, row: usize, step: usize, inst: usize, value: u8) -> Vec<Msg> {
        let p = self.row_pattern[row];
        let (_, plen, slen) = layout(row);
        self.patterns[row][plen * p as usize + 2 + slen * step + inst] = value;
        let d = ROW_DEVICES[row];
        vec![Msg::Device {
            dev: d.id(),
            sub: header_sub(d) + 3,
            data: vec![p, step as u8, inst as u8, value],
        }]
    }

    fn set_messages(&mut self, id: &str, value: i32) -> Vec<Msg> {
        let global = |id: u8| {
            vec![Msg::Global {
                id,
                value: value as u32,
            }]
        };
        match id {
            "transport.mode" => return global(0),
            "transport.record" => return global(2),
            "transport.loop" => return global(3),
            "transport.tempo" => return global(4),
            "transport.position" | "transport.bar" => return global(8),
            "transport.start" => return global(9),
            "transport.loop_start" => return global(12),
            "transport.loop_end" => return global(16),
            "transport.shuffle" => return global(20),
            "song.analog" => return global(ANALOG),
            "song.ladder" => return global(LADDER),
            _ => {}
        }
        // this fork: the COMP face of the channel the song's compressor is on sets that one
        if let Some((c, i)) = ccomp_of(id)
            && self.mixer.comp_id as usize == c + 2
        {
            return self.set_messages(song_comp_id(i), value);
        }
        if let Some(t) = mixer_target(id) {
            let data = match t {
                MixerTarget::Global(i) => vec![i, value as u8],
                MixerTarget::Channel(c, k) => vec![c, k, value as u8],
            };
            let sub = if matches!(t, MixerTarget::Global(_)) {
                145
            } else {
                147
            };
            return vec![Msg::Device {
                dev: Device::Mixer.id(),
                sub,
                data,
            }];
        }
        // the pattern section's Shuffle and Steps: the pattern header `{p, field, v}`
        if let Some((sec, name)) = id.split_once('.')
            && let Some(r) = sec
                .strip_prefix("pattern")
                .and_then(|n| n.parse::<usize>().ok())
                .and_then(|n| n.checked_sub(1))
                .filter(|&r| r < 4)
            && let Some(field) = match name {
                "shuffle" => Some(0u8),
                "steps" => Some(1),
                _ => None,
            }
        {
            let p = self.row_pattern[r];
            let (_, plen, _) = layout(r);
            self.patterns[r][plen * p as usize + field as usize] = value as u8;
            let d = ROW_DEVICES[r];
            return vec![Msg::Device {
                dev: d.id(),
                sub: header_sub(d),
                data: vec![p, field, value as u8],
            }];
        }
        if let Some(&(d, c)) = self.controls.get(id) {
            return vec![Msg::Device {
                dev: d.id(),
                sub: param_sub(d).unwrap(),
                data: vec![c, value as u8],
            }];
        }
        vec![]
    }

    /// The player's command for a message.
    pub fn command(m: &Msg) -> Option<Command> {
        match m {
            Msg::Global { id, value } => Some(match id {
                0 => Command::SongMode(*value != 0),
                1 if *value != 0 => Command::Play,
                1 => Command::Stop,
                2 => Command::Record(*value != 0),
                3 => Command::LoopOn(*value != 0),
                4 => Command::Tempo(*value),
                8 => Command::Locate(*value),
                9 => Command::StartAt(*value),
                12 => Command::LoopStart(*value),
                16 => Command::LoopEnd(*value),
                20 => Command::Shuffle(*value as u8),
                &ANALOG => Command::Analog(*value != 0),
                &LADDER => Command::Ladder(*value != 0),
                _ => return None,
            }),
            Msg::Device { dev, sub, data } => {
                let d = Device::from_id(*dev)?;
                let b = |i: usize| data.get(i).copied();
                if Some(*sub) == param_sub(d) {
                    return Some(Command::DeviceParam {
                        device: d,
                        ctrl: b(0)?,
                        value: b(1)?,
                    });
                }
                match (d, *sub) {
                    (Device::Tr808 | Device::Tr909, OWN_SUB) => Some(Command::StepOwn {
                        device: d,
                        pattern: b(0)?,
                        step: b(1)?,
                        inst: b(2)?,
                        value: u16::from_le_bytes([b(3)?, b(4)?]),
                    }),
                    (Device::Tb303_1 | Device::Tb303_2, OWN_SUB) => Some(Command::StepFx {
                        device: d,
                        pattern: b(0)?,
                        step: b(1)?,
                        value: b(2)?,
                    }),
                    (Device::Mixer, 145) => Some(Command::MixerGlobal {
                        id: b(0)?,
                        value: b(1)?,
                    }),
                    (Device::Mixer, 147) => Some(Command::MixerChannel {
                        channel: b(0)?,
                        field: b(1)?,
                        value: b(2)?,
                    }),
                    (d, s) if d.id() >= 1 && d.id() <= 4 && s == header_sub(d) => {
                        Some(Command::PatternField {
                            device: d,
                            pattern: b(0)?,
                            field: b(1)?,
                            value: b(2)?,
                        })
                    }
                    (d, s) if d.id() >= 1 && d.id() <= 4 && s == header_sub(d) + 2 => {
                        Some(Command::Pattern {
                            device: d,
                            pattern: b(0)?,
                            bytes: data[1..].into(),
                        })
                    }
                    (d, s) if d.id() >= 1 && d.id() <= 4 && s == header_sub(d) + 3 => {
                        Some(Command::StepField {
                            device: d,
                            pattern: b(0)?,
                            step: b(1)?,
                            field: b(2)?,
                            value: b(3)?,
                        })
                    }
                    _ => None,
                }
            }
        }
    }

    fn flush(&mut self) {
        while let Some(c) = self.backlog.pop_front() {
            if let Err(c) = self.player.send(c) {
                self.backlog.push_front(c);
                break;
            }
        }
    }

    /// Sends the control `id` the value `value` (0..=127) the way the panel's change of it
    /// would, but without the panel: the fork's LFO moves a knob's value in the engine while
    /// the panel keeps the user's (lfo.rs). With record on the engine records it as any change.
    pub fn send_value(&mut self, id: &str, value: u8) {
        // the tempo is a song's in BPM * 1000
        let v = match id {
            "transport.tempo" => orb_engine::frame::tempo_of(value) as i32,
            _ => i32::from(value),
        };
        for m in self.set_messages(id, v) {
            if let Some(c) = Self::command(&m) {
                self.backlog.push_back(c);
            }
            if let Some(log) = &mut self.log {
                log.push(m);
            }
        }
        self.flush();
    }

    /// This fork: what the song's points give control `id` at `tick`, if it has points.
    pub fn drawn_value(&self, id: &str, tick: i32) -> Option<u8> {
        let &(d, ctrl) = self.controls.get(id)?;
        let lane = self.lanes.get(&(d.id(), ctrl))?;
        // as the engine has it: the value of the last event
        let at = tick.max(0) / UNIT * UNIT;
        Some(lane.at(f64::from(at)).round() as u8)
    }

    /// This fork: an LFO's value of control `id`, whose points it moves around (`None`: no
    /// more), which is not recorded ([`Command::Modulate`]).
    pub fn send_modulated(&mut self, id: &str, value: Option<u8>) {
        if let Some(&(device, ctrl)) = self.controls.get(id) {
            self.backlog.push_back(Command::Modulate {
                device,
                ctrl,
                value,
            });
            self.flush();
        }
    }

    /// This fork: synth `k`'s (0, 1) sub-oscillator as a song keeps it, its level and its
    /// track events `(tick, level)`, to the newest song.
    pub fn send_sub(&mut self, k: usize, level: u8, events: &[(i32, u8)]) {
        let device = [Device::Tb303_1, Device::Tb303_2][k.min(1)];
        self.backlog.push_back(Command::Sub {
            device,
            level,
            events: Command::sub_events(events),
        });
        self.flush();
    }

    /// This fork: another controller this fork adds (the master's limiter) as a song keeps it,
    /// its value and its track events `(tick, value)`, to the newest song.
    pub fn send_fork_track(&mut self, device: Device, ctrl: u8, value: u8, events: &[(i32, u8)]) {
        if device == Device::Mixer {
            self.mixer.set_fork(ctrl, value);
        }
        self.backlog.push_back(Command::ForkTrack {
            device,
            ctrl,
            value,
            events: Command::sub_events(events),
        });
        self.flush_marked();
    }

    /// What a sound of a step of the 808 (`k` 0) or the 909 has of its own, as a song that was
    /// just loaded keeps it (`orb_engine::step_own`; 0 it has already).
    pub fn send_step_own(&mut self, k: usize, at: usize, value: u16) {
        if value != 0 {
            self.backlog.push_back(Command::StepOwn {
                device: ROW_DEVICES[k + 2],
                pattern: (at / 192) as u8,
                step: (at / 12 % 16) as u8,
                inst: (at % 12) as u8,
                value,
            });
            self.flush();
        }
    }

    /// The effects lamps of a step of 303 `k`, as a song that was just loaded keeps them
    /// (`orb_engine::step_fx`; 0 it has already).
    pub fn send_step_fx(&mut self, k: usize, at: usize, value: u8) {
        if value != 0 {
            self.backlog.push_back(Command::StepFx {
                device: ROW_DEVICES[k],
                pattern: (at / 16) as u8,
                step: (at % 16) as u8,
                value,
            });
            self.flush();
        }
    }

    /// This fork's pans and effects switches of the 808's or the 909's sounds (the FLIP face),
    /// to the newest song when they differ from what it has (a new song has them neutral).
    pub fn sync_voice_mix(&mut self, device: Device, mix: VoiceMix) {
        let k = usize::from(device == Device::Tr909);
        if self.voice_mix[k] != mix {
            self.voice_mix[k] = mix;
            self.backlog.push_back(Command::VoiceMix { device, mix });
            self.flush();
        }
    }

    /// GLTCH `i`'s steps (this fork; its settings are controls), to the newest song when they
    /// differ from what it has (a new song has none).
    pub fn sync_glitch(&mut self, i: usize, cells: &[Cell; orb_engine::glitch::STEPS]) {
        if self.glitch[i] != *cells {
            self.glitch[i] = *cells;
            self.backlog
                .push_back(Command::GlitchSteps(i, Box::new(*cells)));
            self.flush();
        }
    }

    /// GLTCH `i`'s settings and steps as a song keeps them (its `.rbsx` part), to the newest
    /// song: the settings' values, live and the pattern-mode copy, and its steps. Their song-mode
    /// events go with [`Link::send_fork_track`].
    /// This fork: the "Analog 303" sound, and whether it is the Ladder 303, as a
    /// song kept it (no edit of the song).
    pub fn send_analog(&mut self, on: bool, ladder: bool) {
        self.backlog.push_back(Command::Analog(on));
        self.backlog.push_back(Command::Ladder(ladder));
        self.flush();
    }

    pub fn send_glitch(&mut self, i: usize, g: Glitch) {
        self.glitch[i] = g.cells;
        self.backlog.push_back(Command::Glitch(i, Box::new(g)));
        self.flush();
    }

    /// This fork's arranger: the bars of row `row`'s track, each the pattern it plays (0..=31)
    /// or [`orb_engine::seq::EMPTY`].
    pub fn cells(&self, row: usize) -> &[u8] {
        &self.cells[row.min(3)]
    }

    /// Whether the open song has been arranged: an arrangement change was sent to it, if an
    /// empty one.
    pub fn arranged(&self) -> bool {
        self.arranges_sent > 0
    }

    /// Whether the rows' tracks have nothing after the song's start (a new song's).
    pub fn untouched(&self) -> bool {
        self.loaded[1..=4].iter().flatten().all(|e| e.tick <= 0)
    }

    /// This fork's arranger: bars `bar..` of row `row`'s track become `cells`, in the player
    /// ([`Command::Arrange`]) and, at once, in the link's copy of the tracks. No cells: the
    /// row's device takes what its track has at the position.
    pub fn arrange(&mut self, row: usize, bar: usize, cells: &[u8]) {
        let row = row.min(3);
        let device = ROW_DEVICES[row];
        let track = &mut self.loaded[device as usize];
        *track = orb_engine::seq::arrange_events(device, track, bar, cells);
        self.cells[row] = orb_engine::seq::cells(track);
        self.arranges_sent += 1;
        self.backlog.push_back(Command::Arrange {
            device,
            bar,
            cells: cells.into(),
        });
        self.send_end();
        self.flush_marked();
    }

    /// This fork's arranger: the song ends with the last bar any row has a pattern in
    /// ([`orb_engine::seq::arrangement_end`]); queued when that bar is another one.
    fn send_end(&mut self) {
        let end = orb_engine::seq::arrangement_end(&self.cells);
        if end != self.end_sent {
            self.end_sent = end;
            self.backlog.push_back(Command::SongEnd(end));
        }
    }

    /// Sends the panel's pending events to the player.
    pub fn forward(&mut self, panel: &mut Panel) {
        let events = std::mem::take(&mut panel.events);
        if events.is_empty() && self.backlog.is_empty() {
            return;
        }
        for e in &events {
            for m in self.messages(e) {
                if let Some(c) = Self::command(&m) {
                    self.backlog.push_back(c);
                }
                if let Some(log) = &mut self.log {
                    log.push(m);
                }
            }
        }
        self.flush_marked();
    }

    /// Flushes the backlog and sets `mark` to the first snapshot that can show the commands:
    /// the call that has already started when they are pushed does not drain them, so the
    /// snapshot after the next call is the first (`frames` of the snapshot read before the push,
    /// plus one call).
    fn flush_marked(&mut self) {
        let before = self.player.snapshot().frames;
        self.flush();
        self.mark = before + CALL_FRAMES as u64;
    }

    // ---- in -----------------------------------------------------------------------------

    /// Refreshes the open song's tracks from the latest callback publication.
    /// A stop's prune changes `loaded` (what Save writes) but not `recorded_revision`, so it
    /// does not mark an unrecorded song modified: it never changes playback.
    pub fn refresh_tracks(&mut self) {
        let t = self.player.tracks();
        let at = Some((t.generation, t.revision));
        if t.generation >= self.tracks_from
            && at != self.loaded_at
            && t.arranges >= self.arranges_sent
            && t.automations >= self.automations_sent
        {
            let was = std::mem::replace(
                &mut self.loaded,
                std::array::from_fn(|i| t.events[i].to_vec()),
            );
            self.cells = row_cells(&self.loaded);
            self.loaded_at = at;
            if t.merges > 0 {
                self.recorded_at = at;
            }
            self.send_end();
            self.follow_lanes(&was);
            self.flush();
        }
    }

    /// The lanes after the tracks, `was` until now, changed: what was recorded over a lane's
    /// points is what plays there.
    fn follow_lanes(&mut self, was: &[Vec<TrackEvent>; 9]) {
        let keys: Vec<Key> = self.lanes.keys().copied().collect();
        for key in keys {
            let before = values_of(&was[key.0 as usize], &self.mixer, key, 0);
            let now = self.values(key, 0);
            let Some((lo, hi)) = changed(&before, &now) else {
                continue;
            };
            self.lanes_recorded.push((key, lo, hi));
            if let Some(lane) = self.lanes.get_mut(&key) {
                lane.record(lo, hi, &now);
                // without points it is no lane any more
                if lane.points.is_empty() {
                    self.lanes.remove(&key);
                    self.send_values(key, false, &now);
                } else if !self.key_follows(key, &now) {
                    self.send_values(key, true, &now);
                }
            }
        }
    }

    /// This fork's automation: the parameters and the ticks a recording has changed the lanes
    /// in since the last call.
    pub fn take_recorded(&mut self) -> Vec<(Key, i32, i32)> {
        std::mem::take(&mut self.lanes_recorded)
    }

    /// The lanes by parameter.
    pub fn lanes(&self) -> &BTreeMap<Key, Lane> {
        &self.lanes
    }

    /// The lanes' points.
    pub fn points(&self) -> Points {
        let of = |(k, l): (&Key, &Lane)| (*k, l.points.clone());
        self.lanes.iter().map(of).collect()
    }

    /// Parameter `key`'s points become `points`, in the player and, at once, in the link's
    /// copy of the tracks; `start` is its value at the song's start when the song has none.
    /// False, with nothing changed, when a song has no room for them.
    pub fn set_points(&mut self, key: Key, points: &[Point], start: u8) -> bool {
        if !can_have(key) {
            return false;
        }
        let mut lane = self.lanes.get(&key).cloned().unwrap_or_else(|| {
            let mut under = self.values(key, start);
            if under.first().is_none_or(|e| e.0 > 0) {
                under.insert(0, (0, start));
            }
            Lane {
                points: Vec::new(),
                under,
            }
        });
        lane.points = points.to_vec();
        self.put_lane(key, lane)
    }

    /// Parameter `key`'s value at the song's start becomes `start`, if it has points; whether it
    /// was another one.
    pub fn set_start(&mut self, key: Key, start: u8) -> bool {
        let Some(lane) = self.lanes.get(&key) else {
            return false;
        };
        let mut lane = lane.clone();
        lane.under.retain(|e| e.0 > 0);
        lane.under.insert(0, (0, start));
        lane != self.lanes[&key] && self.put_lane(key, lane)
    }

    /// Takes parameter `key`'s points and everything recorded of it away: it stays at its value
    /// at the song's start, which is returned; none when it has nothing but that.
    pub fn clear_lane(&mut self, key: Key) -> Option<u8> {
        let under = match self.lanes.get(&key) {
            Some(lane) => lane.under.clone(),
            None => self.values(key, 0),
        };
        if !can_have(key) || !(self.lanes.contains_key(&key) || under.iter().any(|e| e.0 > 0)) {
            return None;
        }
        let start = value_at(&under, 0);
        // a track without a start value has none after
        let rest: Vec<(i32, u8)> = under.iter().copied().filter(|e| e.0 <= 0).collect();
        self.lanes.remove(&key);
        self.send_values(key, false, &rest);
        self.cleared.entry(key).or_default().push(under);
        self.flush_marked();
        Some(start)
    }

    /// What [`Link::clear_lane`] has taken away.
    pub fn cleared(&self) -> &Cleared {
        &self.cleared
    }

    /// Back to (Undo) or on to (Redo) a state that had `then` cleared; the points are the
    /// caller's.
    pub fn set_cleared(&mut self, then: &Cleared) {
        let keys: Vec<Key> = self.cleared.keys().chain(then.keys()).copied().collect();
        for key in keys {
            let depth = |c: &Cleared| c.get(&key).map_or(0, Vec::len);
            while depth(&self.cleared) > depth(then) {
                let under = self.cleared.get_mut(&key).and_then(Vec::pop);
                self.lanes.remove(&key);
                self.send_values(key, false, &under.unwrap_or_default());
            }
            while depth(&self.cleared) < depth(then) {
                if self.clear_lane(key).is_none() {
                    break;
                }
            }
            if let Some(c) = then.get(&key) {
                self.cleared.insert(key, c.clone());
            } else {
                self.cleared.remove(&key);
            }
        }
        self.flush_marked();
    }

    fn put_lane(&mut self, key: Key, lane: Lane) -> bool {
        let events = lane.render();
        let all: usize = self.loaded.iter().map(Vec::len).sum();
        let had = &self.loaded[key.0 as usize];
        let had = had.iter().filter(|e| e.ctrl == key.1).count();
        let keys = insert_of(key).map_or(0, |_| key_events(&events).len());
        if events.len() > had && all - had + events.len() + keys > POOL_NODES - ROOM {
            return false;
        }
        self.send_values(key, !lane.points.is_empty(), &events);
        if lane.points.is_empty() {
            self.lanes.remove(&key);
        } else {
            self.lanes.insert(key, lane);
        }
        self.flush_marked();
        true
    }

    /// Parameter `key`'s events as the song has them now ([`values_of`]).
    pub fn values(&self, key: Key, start: u8) -> Vec<(i32, u8)> {
        values_of(&self.loaded[key.0 as usize], &self.mixer, key, start)
    }

    /// Whether the key of an insert's amount is on where `values`, its amount's, are above 0.
    fn key_follows(&self, key: Key, values: &[(i32, u8)]) -> bool {
        let Some((c, k)) = insert_of(key) else {
            return true;
        };
        let track = &self.loaded[key.0 as usize];
        // the song's PCF is the channel's all along
        let ids = events_of(track, PCF_ID);
        let its = |id: u8| usize::from(id) == c + 1;
        if k == 1 && !ids.is_empty() && ids.iter().all(|e| its(e.1)) {
            return true;
        }
        events_of(track, key_ctrl((c, k))) == key_events(values)
    }

    /// Parameter `key`'s events become `events`; with an insert's amount its key goes on and
    /// off.
    fn send_values(&mut self, key: Key, kept: bool, events: &[(i32, u8)]) {
        self.send_events(key, kept, events);
        if let Some(at) = insert_of(key)
            && !self.key_follows(key, events)
        {
            self.send_events((key.0, key_ctrl(at)), kept, &key_events(events));
        }
    }

    fn send_events(&mut self, (d, ctrl): Key, kept: bool, events: &[(i32, u8)]) {
        let Some(device) = crate::automation::device(d) else {
            return;
        };
        let track = &mut self.loaded[d as usize];
        *track = orb_engine::seq::automate_events(track, ctrl, events);
        self.automations_sent += 1;
        self.backlog.push_back(Command::Automate {
            device,
            ctrl,
            kept,
            events: orb_engine::seq::event_bytes(events).into(),
        });
    }

    /// The lanes an `.rbsx` kept, into the song just loaded (after its `.rbsx` part's tracks).
    /// Where the song's track is another one (changed by another program) it counts as
    /// recorded over the points.
    pub fn load_lanes(&mut self, lanes: &[(Key, Lane)]) {
        for (key, lane) in lanes {
            let mut lane = lane.clone();
            if !can_have(*key) || lane.points.is_empty() {
                continue;
            }
            let has = events_of(&self.loaded[key.0 as usize], key.1);
            // a controller this fork adds is not in the song's own tracks
            if !has.is_empty()
                && let Some((lo, hi)) = changed(&lane.render(), &has)
            {
                lane.record(lo, hi, &has);
            }
            if !lane.points.is_empty() {
                self.put_lane(*key, lane);
            }
        }
    }

    /// Takes the engine's state into the panel.
    pub fn follow(&mut self, panel: &mut Panel) {
        let s = *self.player.snapshot();
        self.refresh_tracks();
        self.mixer = s.mixer;
        panel.insert_lanes = Default::default();
        for (c, k) in self.lanes.keys().filter_map(|&key| insert_of(key)) {
            panel.insert_lanes[c][k] = true;
        }
        // the meters and the running lights follow every call
        for c in 0..4 {
            panel.meters.insert(
                format!("mixer{}.meter", c + 1),
                meter_state(s.channel_meters[c]),
            );
        }
        panel
            .meters
            .insert("master.meter_l".into(), meter_state(s.master_meters[0]));
        panel
            .meters
            .insert("master.meter_r".into(), meter_state(s.master_meters[1]));
        let live = |d: Device, i: usize| s.live[d as usize].as_slice().get(i).copied();
        for (id, d, i) in [
            ("delay.meter", Device::Delay, 5),
            ("dist.meter", Device::Distortion, 3),
            ("pcf.meter", Device::Pcf, 7),
            ("comp.meter", Device::Compressor, 4),
        ] {
            panel
                .meters
                .insert(id.into(), meter_state(live(d, i).unwrap_or(0)));
        }
        // the gain reduction: the centre LED is "0", the reduction lights the ones to its left
        let n = ((live(Device::Compressor, 3).unwrap_or(0) as u32 * 4 + 63) / 127) as usize;
        panel.gr_leds = gr_leds(n);
        // this fork: the second DIST's, PCF's and COMP's meters (their channels' summed)
        let b = s.meters_b;
        for (id, v) in [
            ("dist_b.meter", b[0]),
            ("pcf_b.meter", b[1]),
            ("comp_b.meter", b[3]),
        ] {
            panel.meters.insert(id.into(), meter_state(v));
        }
        panel.gr_leds_b = gr_leds(((b[2] as u32 * 4 + 63) / 127) as usize);
        // and the channels' own compressors'
        for (c, &v) in s.meters_ccomp.iter().enumerate() {
            panel.gr_ccomp[c] = gr_leds(((v as u32 * 4 + 63) / 127) as usize);
        }
        // this fork: the chorus's, the flanger's and the phaser's meters
        for (k, fx) in ["cho", "fla", "pha"].into_iter().enumerate() {
            for (inst, sfx) in ["", "_b"].into_iter().enumerate() {
                let v = s.meters_mod[k][inst];
                panel
                    .meters
                    .insert(format!("{fx}{sfx}.meter"), meter_state(v));
            }
        }
        // and the reverbs'
        for (inst, id) in ["rvrb.meter", "rvrb_b.meter"].into_iter().enumerate() {
            let v = s.meters_rvrb[inst];
            panel.meters.insert(id.into(), meter_state(v));
        }
        // and the pitch shifter's
        panel
            .meters
            .insert("shift.meter".into(), meter_state(s.meters_shift));
        for (i, &v) in s.meters_glitch.iter().enumerate() {
            let id = crate::glitch_ui::id(i, "meter");
            panel.meters.insert(id, meter_state(v));
            panel.glitch_steps[i].at = s.glitch_at[i].filter(|_| s.playing).map(usize::from);
        }
        let step = |d: Device, i: usize| {
            live(d, i)
                .filter(|&b| s.playing && b < 16)
                .map(|b| b as usize)
        };
        panel.playing_step303 = [step(Device::Tb303_1, 9), step(Device::Tb303_2, 9)];
        panel.playing_step808 = step(Device::Tr808, 29);
        panel.playing_step909 = step(Device::Tr909, 30);

        // the values only from a call that ran the commands sent, and not of a waiting song
        if s.frames > self.mark && !s.pending {
            self.follow_values(panel, &s, &live);
        }
        self.fill_views(panel);
    }

    fn follow_values(
        &mut self,
        panel: &mut Panel,
        s: &orb_player::Snapshot,
        live: &dyn Fn(Device, usize) -> Option<u8>,
    ) {
        let t = &mut panel.transport;
        t.position = s.tick;
        // (this fork) the song's end goes to its start, and plays from there
        if t.playing && !s.playing {
            t.start = None;
        }
        t.playing = s.playing;
        t.song_mode = s.song_mode;
        t.arranger &= s.song_mode;
        t.looping = s.loop_on;
        t.loop_start = s.loop_start as i32;
        t.loop_end = s.loop_end as i32;
        if panel.held.as_deref() != Some("transport.tempo") {
            t.tempo = s.tempo as i32;
        }
        // record: the engine's byte (the song end turns it off, 0x1001F48C)
        t.recording = s.recording && t.song_mode;
        panel.adopt("transport.shuffle", s.shuffle as i32);
        panel.analog = s.analog;
        panel.ladder = s.ladder;
        self.saved = s.song_mode.then_some(SavedBlocks {
            blocks: s.saved,
            mixer: s.saved_mixer,
            sub: s.saved_sub,
            glitch: s.saved_glitch,
        });
        for (id, &(d, c)) in &self.controls {
            let i = if d == Device::Tr909 {
                tr909::internal_index(c as usize)
            } else {
                c as usize
            };
            // this fork: the 303's sub and the GLTCHes' settings are not in the live block
            let glitch = orb_engine::glitch::of_ctrl(c).filter(|_| d == Device::Delay);
            let v = match (d, c) {
                (Device::Tb303_1, orb_engine::tb303::SUB) => Some(s.sub[0]),
                (Device::Tb303_2, orb_engine::tb303::SUB) => Some(s.sub[1]),
                _ if let Some((g, p)) = glitch => Some(s.glitch[g][p as usize]),
                _ => live(d, i),
            };
            if let Some(v) = v {
                panel.adopt(id, v as i32);
            }
        }
        for (r, d) in ROW_DEVICES.into_iter().enumerate() {
            if let Some(p) = live(d, 1) {
                panel.adopt_pattern(r, p.min(31));
                self.row_pattern[r] = panel.rows[r].pattern;
            }
        }
        let m = &s.mixer;
        // this fork: the LFOs' knobs, the channels' SOLOs and MUTEs
        for (k, knobs) in m.lfo.iter().enumerate() {
            for (p, v) in knobs.iter().enumerate() {
                let [_, rate, amount, _] = crate::lfo::ids(k, p);
                panel.adopt(&rate, v[0] as i32);
                panel.adopt(&amount, v[1] as i32);
            }
        }
        for c in 0..4 {
            panel.adopt(&format!("mixer{}.solo", c + 1), m.solo[c] as i32);
            panel.adopt(&format!("mixer{}.activity", c + 1), m.mute[c] as i32);
        }
        panel.adopt("master.fader", m.master as i32);
        panel.adopt("mixer.comp_id", m.comp_id as i32);
        // this fork: the master's limiter
        panel.adopt("master.limit", m.limit as i32);
        panel.adopt("master.limit_amt", m.limit_amt as i32);
        // this fork: the inserts' wet amounts
        for (c, w) in m.wet.iter().enumerate() {
            for (k, name) in ["dist", "pcf", "comp"].into_iter().enumerate() {
                panel.adopt(&format!("mixer{}.{name}_wet", c + 1), w[k] as i32);
            }
            for (k, name) in ["pcf", "comp"].into_iter().enumerate() {
                panel.adopt(&format!("mixer{}.{name}_more", c + 1), m.more[c][k] as i32);
            }
        }
        for (s, &fx) in m.slots.iter().enumerate() {
            panel.adopt(&format!("mixer.slot{}", s + 1), fx as i32);
        }
        // the second effects' controls and the channels' knobs of them
        for (sec, first, names) in SECOND_FX {
            for (p, name) in names.iter().enumerate() {
                if let Some(v) = m.fork(first + p as u8) {
                    panel.adopt(&format!("{sec}.{name}"), v as i32);
                }
            }
        }
        for c in 0..4 {
            for fx in [
                "delay_b", "dist_b", "pcf_b", "comp_b", "eq_lo", "eq_mid", "eq_hi",
            ]
            .into_iter()
            .chain(MOD_KNOBS)
            .chain(["rvrb", "rvrb_b", "shift"])
            {
                let id = format!("mixer{}.{fx}", c + 1);
                if let Some(v) = second_fx(&id).and_then(|g| m.fork(g)) {
                    panel.adopt(&id, v as i32);
                }
            }
        }
        panel.adopt("dist.kind", m.dist_kind[0] as i32);
        panel.adopt("dist_b.kind", m.dist_kind[1] as i32);
        // the channels' COMP faces: the song's compressor on its channel, the others their own
        for c in 0..4 {
            for (i, name) in CCOMP_NAMES.into_iter().enumerate() {
                let v = if m.comp_id as usize == c + 2 {
                    match i {
                        3 => Some(m.ott[0]),
                        _ => live(Device::Compressor, i),
                    }
                } else {
                    Some(m.ccomp[c][i])
                };
                if let Some(v) = v {
                    panel.adopt(&format!("ccomp{}.{name}", c + 1), v as i32);
                }
            }
        }
        // the channels' sidechain
        for (c, p) in m.sc.iter().enumerate() {
            for (name, &v) in SC_NAMES.iter().zip(p) {
                panel.adopt(&format!("ccomp{}.{name}", c + 1), v as i32);
            }
        }
        for (id, g) in TAPE_OTT {
            if let Some(v) = m.fork(g) {
                panel.adopt(id, v as i32);
            }
        }
        panel.adopt("mixer.pcf_id", m.pcf_id as i32);
        for (c, ch) in m.channels.iter().enumerate() {
            let n = c + 1;
            panel.adopt(&format!("mixer{n}.mute"), ch.enabled as i32);
            panel.adopt(&format!("mixer{n}.level"), ch.level as i32);
            panel.adopt(&format!("mixer{n}.pan"), ch.pan as i32);
            panel.adopt(&format!("mixer{n}.delay"), ch.send as i32);
            panel.adopt(&format!("mixer{n}.dist"), ch.dist as i32);
        }
    }

    /// One turn of the UI loop: sends what the panel did, then takes what the engine did.
    pub fn sync(&mut self, panel: &mut Panel) {
        self.forward(panel);
        if !self.backlog.is_empty() {
            self.flush_marked();
        }
        self.player.collect_garbage();
        self.follow(panel);
    }
}

#[cfg(test)]
mod tests {
    use super::meter_state;

    /// (this fork) The meters read in decibels, as the master's scale is printed: a -12 dB
    /// peak lights about half (it lit three tenths), -6 dB about three quarters, any signal at
    /// least one LED, full scale all of them; more signal never lights fewer.
    #[test]
    fn meters_read_in_decibels() {
        let byte = |db: f64| (127.0 * 10f64.powf(db / 20.0)) as u8;
        assert_eq!(meter_state(0), 0);
        assert_eq!(meter_state(1), 1);
        assert_eq!(meter_state(127), 10);
        assert_eq!(meter_state(byte(-12.0)), 6);
        assert_eq!(meter_state(byte(-6.0)), 8);
        assert_eq!(meter_state(byte(-24.0)), 4);
        assert!(meter_state(byte(-36.0)) <= 1);
        let mut last = 0;
        for b in 0..=127u8 {
            let s = meter_state(b);
            assert!(s >= last, "{b}: {s} < {last}");
            last = s;
        }
    }

    /// (this fork) An `.rbsx` names each of this fork's mixer controllers but the limiter's
    /// once, by the panel id that sends it.
    #[test]
    fn every_fork_mixer_controller_has_one_name() {
        use super::fork_mixer_ids;
        use orb_engine::frame::{FORK_END, SHIFT_SEND, WET};
        let ids = fork_mixer_ids();
        let ctrls: Vec<u8> = ids.iter().map(|x| x.1).collect();
        // the pitch shifter's sends below the run, its controllers above it, to the last
        let want: Vec<u8> = (SHIFT_SEND..SHIFT_SEND + 4)
            .chain(WET..FORK_END)
            .chain(FORK_END..=255)
            .collect();
        assert_eq!(ctrls, want);
        assert!(
            ids.iter()
                .any(|(id, g)| id == "ccomp4.sc_src" && *g == FORK_END - 1)
        );
        assert!(
            ids.iter()
                .any(|(id, g)| id == "comp_b.ott" && *g == orb_engine::frame::OTT + 1)
        );
    }
}
