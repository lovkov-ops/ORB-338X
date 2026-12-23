//! This fork's arranger, zoomed (a Shift click): the parameters of a row that a song can move,
//! and what it moves them to: the tracks' events, and the points drawn over them.
//!
//! A parameter's [`Lane`] is its points, in tick order, and the events under them (what was
//! recorded before). From the song's start to the last point the song plays the points, after
//! it what is under them; a point's [`Shape`] says how the values go to it from the point
//! before (the first one: from the song's start value, pattern mode's). Two points can be at one
//! place: the values jump there from the first one to the second. The link sends a lane as the
//! events it makes ([`Lane::render`]), so a song plays and saves it as any other.
//!
//! A song moves every knob, fader, switch and lamp of the panel but the arrangement's (the rows'
//! patterns and on/off), the effects' choice of slots and the drum machines' FLIP faces, and the
//! LFOs' buttons. What the original has no controller for is the mixer's track's here
//! (`orb_engine::frame::LFO`.., `LIMIT`..), only an `.rbsx` keeps it. The tempo's values are BPM,
//! [`TEMPO_MIN`]..=[`TEMPO_MAX`].

use std::collections::HashMap;
use std::sync::OnceLock;

use orb_engine::frame::{MASTER, SHUFFLE, TEMPO, TEMPO_MAX, TEMPO_MIN};
use orb_engine::seq::{LAST_EVENT_TICK, automates};
use orb_engine::song::Device;

use crate::link::{MixerTarget, ccomp_of, controls, mixer_target, song_comp_id};
use crate::model::{FX_KINDS, is_second_of_two};

/// A parameter in a row's list.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    /// The panel's control.
    pub id: String,
    pub label: String,
    /// The track it is in and its controller there.
    pub device: Device,
    pub ctrl: u8,
    /// Its values.
    pub min: u8,
    pub max: u8,
}

const SYNTH: [(&str, &str); 6] = [
    ("tune", "TUNE"),
    ("cutoff", "CUTOFF"),
    ("reso", "RESO"),
    ("envmod", "ENV MOD"),
    ("decay", "DECAY"),
    ("accent", "ACCENT"),
];

/// The drum machines' switches have the names of their two sounds.
const SWITCHES: [(&str, &str); 5] = [
    ("slot3_switch", "LT/LC"),
    ("slot4_switch", "MT/MC"),
    ("slot5_switch", "HT/HC"),
    ("slot6_switch", "RS/CL"),
    ("slot7_switch", "CP/MA"),
];

const DELAY: &[(&str, &str)] = &[
    ("feedback", "FEEDBACK"),
    ("pan", "PAN"),
    ("steps", "STEPS"),
    ("triplet", "MODE"),
    ("tape", "TAPE"),
    ("on", "ON"),
];
const DIST: &[(&str, &str)] = &[
    ("amount", "AMOUNT"),
    ("shape", "SHAPE"),
    ("kind", "KIND"),
    ("on", "ON"),
];
const PCF: &[(&str, &str)] = &[
    ("freq", "FREQ"),
    ("q", "Q"),
    ("amt", "AMT"),
    ("dec", "DECAY"),
    ("pattern", "PATTERN"),
    ("mode", "MODE"),
    ("on", "ON"),
];
const CHO: &[(&str, &str)] = &[
    ("type", "TYPE"),
    ("delay", "DELAY"),
    ("rate", "RATE"),
    ("depth", "DEPTH"),
    ("voices", "VOICES"),
    ("mode", "MODE"),
    ("on", "ON"),
];
const FLA: &[(&str, &str)] = &[
    ("type", "TYPE"),
    ("delay", "DELAY"),
    ("rate", "RATE"),
    ("depth", "DEPTH"),
    ("fdbk", "FDBK"),
    ("mode", "MODE"),
    ("on", "ON"),
];
const PHA: &[(&str, &str)] = &[
    ("stages", "STAGES"),
    ("tone", "TONE"),
    ("rate", "RATE"),
    ("depth", "DEPTH"),
    ("fdbk", "FDBK"),
    ("mode", "MODE"),
    ("on", "ON"),
];
const RVRB: &[(&str, &str)] = &[
    ("type", "TYPE"),
    ("size", "SIZE"),
    ("decay", "DECAY"),
    ("mode", "MODE"),
    ("on", "ON"),
];
const SHIFT: &[(&str, &str)] = &[
    ("tune1", "TUNE 1"),
    ("vol1", "VOL 1"),
    ("tune2", "TUNE 2"),
    ("vol2", "VOL 2"),
    ("spread", "SPREAD"),
    ("on", "ON"),
];
/// (GATE and CHANCE are each step's, the bars the steps', no row.)
const GLITCH: &[(&str, &str)] = &[("on", "ON")];
/// A channel's EQ and COMP face, after its sends.
const CHANNEL: [(&str, &str); 3] = [("eq_lo", "EQ LO"), ("eq_mid", "EQ MID"), ("eq_hi", "EQ HI")];
const COMP: [(&str, &str); 4] = [
    ("on", "COMP"),
    ("ratio", "RATIO"),
    ("thres", "THRES"),
    ("ott", "OTT"),
];
/// The LFOs' knobs' names, as their targets'.
const LFOS: [&str; 5] = ["CUT", "RES", "ENV", "DEC", "ACC"];

/// The devices' controls by id.
fn map() -> &'static HashMap<String, (Device, u8)> {
    static MAP: OnceLock<HashMap<String, (Device, u8)>> = OnceLock::new();
    MAP.get_or_init(controls)
}

fn control(id: &str, comp_id: u8) -> Option<(Device, u8)> {
    if let Some(&c) = map().get(id) {
        return Some(c);
    }
    let ctrl = match id {
        "master.fader" => MASTER,
        "transport.tempo" => TEMPO,
        "transport.shuffle" => SHUFFLE,
        _ => {
            // the COMP face of the channel the song's compressor is on is that one's
            if let Some((c, i)) = ccomp_of(id)
                && comp_id as usize == c + 2
            {
                return control(song_comp_id(i), 0);
            }
            match mixer_target(id)? {
                MixerTarget::Global(g) => g,
                MixerTarget::Channel(_, 0) => return None,
                MixerTarget::Channel(c, k) => 5 + 6 * c + k,
            }
        }
    };
    Some((Device::Mixer, ctrl))
}

fn param(id: String, label: &str, comp_id: u8) -> Option<Param> {
    let (device, ctrl) = control(&id, comp_id)?;
    let (sec, name) = id.split_once('.').unwrap_or_default();
    let (min, max) = match name {
        "on" | "wave" | "triplet" | "limit" | "mode" | "tape" | "ott" | "sc_src" | "solo"
        | "activity" | "long" => (0, 1),
        "steps" => (1, 32),
        "pattern" => (0, 54),
        "kind" => (0, 7),
        "type" if sec.starts_with("rvrb") => (0, 3),
        "type" => (1, 4),
        "stages" => (2, 12),
        "tempo" => (TEMPO_MIN, TEMPO_MAX),
        _ if name.ends_with("_switch") => (0, 1),
        _ => (0, 127),
    };
    Some(Param {
        label: label.to_string(),
        id,
        device,
        ctrl,
        min,
        max,
    })
}

/// An effect's name as its face has it (`glitch` GLTCH).
pub fn label_of(kind: &str) -> String {
    match kind {
        "glitch" => "GLTCH".into(),
        _ => kind.to_uppercase(),
    }
}

/// The effect in slot `s` as the panel's controls name it: its kind, and whether it is the
/// second of two.
pub fn slot_effect(slots: &[u8; 4], s: usize) -> Option<(&'static str, bool)> {
    let fx = orb_engine::frame::fx_in(*slots.get(s)?);
    let kind = *FX_KINDS.get(fx as usize)?;
    Some((kind, orb_engine::frame::instance_in(slots, s) > 0))
}

/// The parameters of the arranger's row `row`: a machine's (0..=3), an effects slot's (4..=7)
/// or the master's, with the effects that are in `slots` (`Panel::slot_codes`) and the song's
/// compressor on `comp_id`'s channel (2..=5: 1..=4).
pub fn params(row: usize, slots: &[u8; 4], comp_id: u8) -> Vec<Param> {
    let param = |id: String, label: &str| param(id, label, comp_id);
    let mut l: Vec<Option<Param>> = Vec::new();
    match row {
        0..=3 => {
            let channel = format!("mixer{}", row + 1);
            if row < 2 {
                let sec = format!("tb303_{}", row + 1);
                l.extend(SYNTH.map(|(n, label)| param(format!("{sec}.{n}"), label)));
            } else {
                l.extend(drums(row));
            }
            l.push(param(format!("{channel}.pan"), "PAN"));
            l.push(param(format!("{channel}.level"), "LEVEL"));
            if row < 2 {
                l.push(param(format!("tb303_{}.sub", row + 1), "SUB"));
                l.push(param(format!("tb303_{}.wave", row + 1), "WAVE"));
            }
            for s in 0..4 {
                let Some((kind, second)) = slot_effect(slots, s) else {
                    continue;
                };
                let id = match (kind, second) {
                    (_, true) => format!("{channel}.{kind}_b"),
                    ("dist" | "pcf", false) => format!("{channel}.{kind}_wet"),
                    _ => format!("{channel}.{kind}"),
                };
                let n = if is_second_of_two(slots, s) { " 2" } else { "" };
                l.push(param(id, &format!("{}{n}", label_of(kind))));
            }
            l.extend(CHANNEL.map(|(n, label)| param(format!("{channel}.{n}"), label)));
            let comp = format!("ccomp{}", row + 1);
            l.extend(COMP.map(|(n, label)| param(format!("{comp}.{n}"), label)));
            l.push(param(format!("{comp}.sc"), "SC"));
            // a drum machine's dips to the other one's BD (its lamp only shows it)
            if row < 2 {
                l.push(param(format!("{comp}.sc_src"), "SC SRC"));
            }
            l.push(param(format!("{channel}.activity"), "MUTE"));
            l.push(param(format!("{channel}.solo"), "SOLO"));
            if row < 2 {
                for (p, name) in LFOS.into_iter().enumerate() {
                    let [_, rate, amount, _] = crate::lfo::ids(row, p);
                    l.push(param(rate, &format!("{name} RATE")));
                    l.push(param(amount, &format!("{name} AMT")));
                }
            }
        }
        4..=7 => {
            let Some((kind, second)) = slot_effect(slots, row - 4) else {
                return Vec::new();
            };
            let sec = format!("{kind}{}", if second { "_b" } else { "" });
            let names = match kind {
                "delay" => DELAY,
                "dist" => DIST,
                "pcf" => PCF,
                "cho" => CHO,
                "fla" => FLA,
                "pha" => PHA,
                "rvrb" => RVRB,
                "shift" => SHIFT,
                "glitch" => GLITCH,
                _ => &[],
            };
            l.extend(names.iter().map(|(n, d)| param(format!("{sec}.{n}"), d)));
        }
        _ => {
            l.push(param("master.fader".into(), "LEVEL"));
            l.push(param("transport.tempo".into(), "TEMPO"));
            l.push(param("transport.shuffle".into(), "SHUFFLE"));
            l.push(param("master.limit_amt".into(), "LIMIT AMT"));
            l.push(param("master.limit".into(), "LIMIT"));
        }
    }
    l.into_iter().flatten().collect()
}

/// A drum machine's knobs and switches, in their controllers' order.
fn drums(row: usize) -> Vec<Option<Param>> {
    let sec = if row == 2 { "tr808" } else { "tr909" };
    let mut ids: Vec<(u8, String)> = map()
        .iter()
        .filter(|(id, _)| id.split('.').next() == Some(sec))
        .map(|(id, (_, c))| (*c, id.clone()))
        .collect();
    ids.sort();
    ids.into_iter()
        .map(|(_, id)| {
            let name = id.split('.').nth(1).unwrap_or_default().to_string();
            let label = match SWITCHES.iter().find(|s| s.0 == name) {
                Some(s) => s.1.to_string(),
                None => name.replace('_', " ").to_uppercase(),
            };
            param(id, &label, 0)
        })
        .collect()
}

/// What a song moves a parameter to: the ticks and the values of `events` of controller `ctrl`,
/// one a tick (of one tick the last one counts). Empty when it only has its start value.
pub fn curve(events: &[orb_engine::seq::Event], ctrl: u8) -> Vec<(i32, u8)> {
    let mut c: Vec<(i32, u8)> = Vec::new();
    for e in events.iter().filter(|e| e.ctrl == ctrl) {
        match c.last_mut() {
            Some(l) if l.0 == e.tick => l.1 = e.value,
            _ => c.push((e.tick, e.value)),
        }
    }
    if c.iter().all(|p| p.0 <= 0) {
        c.clear();
    }
    c
}

/// A parameter of the song: its track's device (by id) and its controller.
pub type Key = (u8, u8);
/// The points of the song's lanes.
pub type Points = std::collections::BTreeMap<Key, Vec<Point>>;

/// The ticks between a track's events, and of the points' places (a step).
pub const UNIT: i32 = 24;
pub const STEP: i32 = 48;
/// The last place of a point.
pub const LAST_POINT: i32 = LAST_EVENT_TICK / STEP * STEP;
/// A line's strongest bend.
pub const BEND: i8 = 100;

/// How the values go to a point from the one before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// In a line, bent up (above 0) or down, to [`BEND`].
    Line(i8),
    /// They stay (a switch's).
    Hold,
    /// As what is under the points (recorded over the points there).
    Under,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    pub tick: i32,
    pub value: u8,
    pub shape: Shape,
}

/// A parameter's points and the events under them (one at the song's start among these).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lane {
    pub points: Vec<Point>,
    pub under: Vec<(i32, u8)>,
}

/// The device whose id is `d`.
pub fn device(d: u8) -> Option<Device> {
    Device::ALL.into_iter().find(|x| x.id() == d)
}

/// Whether a lane can be `key`'s.
pub fn can_have(key: Key) -> bool {
    device(key.0).is_some_and(|d| automates(d, key.1))
}

/// The value that `events` (in tick order) have at `tick`.
pub fn value_at(events: &[(i32, u8)], tick: i32) -> u8 {
    let i = events.partition_point(|e| e.0 <= tick);
    i.checked_sub(1).map_or(0, |i| events[i].1)
}

/// The part of the way (0..1) from `a` to `b` at the part `u` of the time, bent.
fn bent(u: f64, a: u8, b: u8, bend: i8) -> f64 {
    // up is to the higher value sooner when the line rises, later when it falls
    let c = f64::from(bend) / 20.0 * if b < a { -1.0 } else { 1.0 };
    if c == 0.0 {
        u
    } else {
        (1.0 - (-c * u).exp()) / (1.0 - (-c).exp())
    }
}

impl Lane {
    /// The point the values at `tick` go to, if there is one.
    pub fn next(&self, tick: i32) -> Option<usize> {
        let i = self.points.partition_point(|p| p.tick <= tick);
        (i < self.points.len()).then_some(i)
    }

    /// The points at `tick`.
    pub fn points_at(&self, tick: i32) -> &[Point] {
        let i = self.points.partition_point(|p| p.tick < tick);
        let n = self.points[i..].partition_point(|p| p.tick == tick);
        &self.points[i..i + n]
    }

    /// The last point's tick.
    fn last(&self) -> i32 {
        self.points.last().map_or(-1, |p| p.tick)
    }

    /// The value at `tick`, before it is rounded.
    pub fn at(&self, tick: f64) -> f64 {
        let t = tick as i32;
        let i = self.points.partition_point(|p| f64::from(p.tick) <= tick);
        let before = i.checked_sub(1).map(|i| self.points[i]);
        let Some(to) = self.points.get(i) else {
            // after the last point: its value until the next event under the points
            let later = self
                .under
                .iter()
                .take_while(|e| f64::from(e.0) <= tick)
                .filter(|e| e.0 > self.last())
                .last();
            let v = later.map(|e| e.1).or(before.map(|p| p.value));
            return f64::from(v.unwrap_or_else(|| value_at(&self.under, t)));
        };
        let start = value_at(&self.under, 0);
        let (t0, a) = before.map_or((0, start), |p| (p.tick, p.value));
        match to.shape {
            Shape::Hold => f64::from(a),
            // at the point itself its own value
            Shape::Under if before.is_some() && t == t0 => f64::from(a),
            Shape::Under => f64::from(value_at(&self.under, t)),
            Shape::Line(bend) => {
                let u = (tick - f64::from(t0)) / f64::from(to.tick - t0);
                let (x, y) = (f64::from(a), f64::from(to.value));
                x + (y - x) * bent(u, a, to.value, bend)
            }
        }
    }

    /// The events the song plays for the lane: one at its start, then one where the value
    /// changes.
    pub fn render(&self) -> Vec<(i32, u8)> {
        let mut out: Vec<(i32, u8)> = Vec::new();
        let mut put = |t: i32, v: u8| {
            if out.last().is_none_or(|l| l.1 != v) {
                out.push((t, v));
            }
        };
        if self.points.is_empty() {
            return self.under.clone();
        }
        let last = self.last();
        for t in (0..=last).step_by(UNIT as usize) {
            put(t, self.at(f64::from(t)).round() as u8);
        }
        for &(t, v) in self.under.iter().filter(|e| e.0 > last) {
            put(t, v);
        }
        out
    }

    /// `events`, what the song has now for the lane, were recorded over it: in `lo..hi`
    /// ([`changed`]) the points go, and the part between the points around it is what was
    /// recorded.
    pub fn record(&mut self, lo: i32, hi: i32, events: &[(i32, u8)]) {
        let before = self.points.iter().rev().find(|p| p.tick < lo);
        let after = self.points.iter().find(|p| p.tick >= hi);
        let from = before.map_or(0, |p| p.tick);
        let to = after.map_or(hi, |p| p.tick);
        // past the last point the song had what is under it already
        let mut under = self.under.clone();
        under.retain(|e| e.0 < from);
        under.push((from, value_at(events, from)));
        under.extend(events.iter().filter(|e| e.0 > from && e.0 < to));
        let held = value_at(&self.under, to);
        let back = if after.is_some() {
            held
        } else {
            value_at(events, to)
        };
        under.push((to, back));
        let rest = if after.is_some() {
            &self.under[..]
        } else {
            events
        };
        under.extend(rest.iter().filter(|e| e.0 > to));
        self.under = under;
        erase(&mut self.points, lo, hi);
    }
}

/// The points after something was recorded in `lo..hi`: the ones there go, and what is under
/// them plays between the ones around it.
pub fn erase(points: &mut Vec<Point>, lo: i32, hi: i32) {
    points.retain(|p| !(lo..hi).contains(&p.tick));
    let mut from = 0;
    for p in points {
        // the values between `from` and the point
        if from < hi && p.tick > lo {
            p.shape = Shape::Under;
        }
        from = p.tick;
    }
}

/// Where the values of two lists of events differ: the first tick and the one after the last;
/// none when they do not.
pub fn changed(a: &[(i32, u8)], b: &[(i32, u8)]) -> Option<(i32, i32)> {
    let mut ticks: Vec<i32> = a.iter().chain(b).map(|e| e.0).collect();
    ticks.sort_unstable();
    ticks.dedup();
    let differ = |t: &i32| value_at(a, *t) != value_at(b, *t);
    let lo = ticks.iter().copied().find(differ)?;
    let last = ticks.iter().rposition(differ)?;
    let hi = ticks.get(last + 1).copied().unwrap_or(LAST_EVENT_TICK + 1);
    Some((lo, hi))
}

/// Puts a point of `value` at `tick`; which one it is. One that is there already goes before
/// it: the values jump from the one to the other. Of two there (a switch: of one) the nearest
/// takes the value.
pub fn put(points: &mut Vec<Point>, tick: i32, value: u8, switch: bool) -> usize {
    let i = points.partition_point(|p| p.tick <= tick);
    let first = points.partition_point(|p| p.tick < tick);
    let shape = if switch { Shape::Hold } else { Shape::Line(0) };
    if i - first >= if switch { 1 } else { 2 } {
        let near = |&k: &usize| points[k].value.abs_diff(value);
        let k = (first..i).min_by_key(near).unwrap_or(first);
        points[k].value = value;
        return k;
    }
    // a line through what is recorded between two points is drawn over it
    if let Some(p) = points.get_mut(i) {
        p.shape = shape;
    }
    points.insert(i, Point { tick, value, shape });
    i
}

/// Moves point `i` to `tick` and `value`, between the ones around it, also right above or below
/// one of them (no two of a switch, no three at a place).
pub fn shift(points: &mut [Point], i: usize, tick: i32, value: u8) {
    let at = |k: usize| points.get(k).map(|p| p.tick);
    let two = points[i].shape != Shape::Hold;
    let gap = |next: Option<i32>, t: i32| if two && next != Some(t) { 0 } else { STEP };
    let lo = i.checked_sub(1).map_or(0, |b| {
        let before = b.checked_sub(1).and_then(at);
        points[b].tick + gap(before, points[b].tick)
    });
    let hi = at(i + 1).map_or(LAST_POINT, |t| t - gap(at(i + 2), t));
    points[i].tick = tick.min(hi).max(lo);
    points[i].value = value;
}

/// Moves the points `which` (in order) by so many ticks and so much, together, as far as the
/// first of them can go: in the song, and in `lo..=hi`. Those of the others that are where one of
/// them comes to go. What the points are then, and which they are.
pub fn shift_marked(
    points: &[Point],
    which: &[usize],
    (ticks, value): (i32, i32),
    (lo, hi): (u8, u8),
) -> (Vec<Point>, Vec<usize>) {
    let of = |f: fn(&Point) -> i32| which.iter().map(move |&i| f(&points[i]));
    let (first, last) = (of(|p| p.tick).min(), of(|p| p.tick).max());
    let (least, most) = (of(|p| p.value.into()).min(), of(|p| p.value.into()).max());
    let (Some(first), Some(last)) = (first, last) else {
        return (points.to_vec(), Vec::new());
    };
    let ticks = ticks.min(LAST_POINT - last).max(-first);
    let value =
        (value.min(i32::from(hi) - most.unwrap_or(0))).max(i32::from(lo) - least.unwrap_or(0));
    let mut out: Vec<(usize, Point)> = points.iter().copied().enumerate().collect();
    for &i in which {
        let p = &mut out[i].1;
        p.tick += ticks;
        p.value = (i32::from(p.value) + value) as u8;
    }
    if ticks != 0 {
        let at: Vec<i32> = which.iter().map(|&i| out[i].1.tick).collect();
        for k in (0..points.len()).rev() {
            if !which.contains(&out[k].0) && at.contains(&out[k].1.tick) {
                out.remove(k);
            }
        }
        out.sort_by_key(|q| q.1.tick);
    }
    let mut points: Vec<Point> = out.iter().map(|q| q.1).collect();
    // a line through what is recorded between two points is drawn over it when they are others
    for (k, p) in points.iter_mut().enumerate() {
        let before = k.checked_sub(1).map(|b| out[b].0);
        if p.shape == Shape::Under && before != out[k].0.checked_sub(1) {
            p.shape = Shape::Line(0);
        }
    }
    let which = (0..out.len()).filter(|&k| which.contains(&out[k].0));
    (points, which.collect())
}

/// Takes point `i` away; the next one's values then go to it in a straight line.
pub fn take(points: &mut Vec<Point>, i: usize) {
    points.remove(i);
    if let Some(p) = points.get_mut(i)
        && let Shape::Line(_) = p.shape
    {
        p.shape = Shape::Line(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orb_engine::frame::{DEFAULT_SLOTS, FX_DELAY, FX_DIST, FX_FLA, FX_PCF, FX_RVRB};
    use orb_engine::seq::Event;

    fn labels(row: usize, slots: [u8; 4]) -> Vec<String> {
        params(row, &slots, 0)
            .into_iter()
            .map(|p| p.label)
            .collect()
    }

    #[test]
    fn the_lists() {
        let l = labels(0, DEFAULT_SLOTS);
        let drawing = [
            "TUNE", "CUTOFF", "RESO", "ENV MOD", "DECAY", "ACCENT", "PAN", "LEVEL",
        ];
        assert_eq!(l[..8], drawing);
        assert_eq!(l[8..14], ["SUB", "WAVE", "DELAY", "DIST", "PCF", "RVRB"]);
        let rest = [
            "EQ LO", "EQ MID", "EQ HI", "COMP", "RATIO", "THRES", "OTT", "SC", "SC SRC", "MUTE",
            "SOLO", "CUT RATE", "CUT AMT", "RES RATE", "RES AMT",
        ];
        assert_eq!(l[14..29], rest);
        assert_eq!(l.len(), 35);
        let two = [FX_DIST, FX_FLA, FX_DIST, FX_DELAY];
        assert_eq!(labels(1, two)[10..14], ["DIST", "FLA", "DIST 2", "DELAY"]);
        assert_eq!(labels(2, two)[..3], ["AC LEVEL", "BD LEVEL", "BD TONE"]);
        assert!(labels(2, two).contains(&"LT/LC".to_string()));
        assert_eq!(labels(2, two).last().map(String::as_str), Some("SOLO"));
        assert_eq!(labels(3, two)[2], "BD TUNE");
        assert_eq!(labels(4, two), ["AMOUNT", "SHAPE", "KIND", "ON"]);
        assert_eq!(labels(5, two)[..3], ["TYPE", "DELAY", "RATE"]);
        assert_eq!(params(6, &two, 0)[0].id, "dist_b.amount");
        assert_eq!(labels(7, two)[..2], ["FEEDBACK", "PAN"]);
        let master = ["LEVEL", "TEMPO", "SHUFFLE", "LIMIT AMT", "LIMIT"];
        assert_eq!(labels(8, two), master);
        let rvrb = ["TYPE", "SIZE", "DECAY", "MODE", "ON"];
        assert_eq!(labels(4, [FX_RVRB, FX_PCF, FX_PCF, FX_DELAY]), rvrb);
        // no two parameters of one row are one controller, and a song can move each one
        for row in 0..9 {
            let l = params(row, &two, 0);
            for (i, p) in l.iter().enumerate() {
                assert!(can_have((p.device.id(), p.ctrl)), "{}", p.id);
                let same = |q: &Param| (q.device, q.ctrl) == (p.device, p.ctrl);
                assert!(!l[..i].iter().any(same), "{}", p.id);
            }
        }
        // the song's compressor on the 808's channel is its COMP face's
        let comp = |id| {
            let l = params(2, &two, id);
            let p = l.iter().find(|p| p.label == "RATIO").unwrap();
            (p.device, p.ctrl)
        };
        assert_eq!(comp(4), (Device::Compressor, 1));
        assert_eq!(comp(3), (Device::Mixer, orb_engine::frame::CCOMP + 9));
    }

    fn point(tick: i32, value: u8, shape: Shape) -> Point {
        Point { tick, value, shape }
    }

    #[test]
    fn a_lane_plays_its_points_and_then_what_is_under() {
        let mut lane = Lane {
            points: vec![
                point(96, 40, Shape::Line(0)),
                point(192, 40, Shape::Hold),
                point(240, 0, Shape::Line(0)),
            ],
            under: vec![(0, 0), (24, 90), (480, 7)],
        };
        let r = [
            (0, 0),
            (24, 10),
            (48, 20),
            (72, 30),
            (96, 40),
            (216, 20),
            (240, 0),
            (480, 7),
        ];
        assert_eq!(lane.render(), r);
        // a bend: up is above the line, rising and falling, down below it
        for (a, b) in [(0u8, 100u8), (100, 0)] {
            lane.under = vec![(0, a)];
            let at = |lane: &Lane| lane.at(384.0);
            for (bend, above) in [(60, true), (-60, false)] {
                lane.points = vec![point(768, b, Shape::Line(bend))];
                assert_eq!(at(&lane) > 50.0, above, "{a} {b} {bend}: {}", at(&lane));
            }
            lane.points = vec![point(768, b, Shape::Line(0))];
            assert_eq!(at(&lane), 50.0);
            let r = lane.render();
            assert_eq!((r[0], *r.last().unwrap()), ((0, a), (768, b)));
            assert_eq!(r.len(), 33);
        }
        lane.points.clear();
        assert_eq!(lane.render(), lane.under);
    }

    #[test]
    fn a_recording_takes_the_points_it_crosses() {
        let mut lane = Lane {
            points: vec![
                point(0, 10, Shape::Line(0)),
                point(768, 100, Shape::Line(30)),
                point(1536, 10, Shape::Line(0)),
                point(2304, 100, Shape::Line(0)),
            ],
            under: vec![(0, 64), (3072, 1)],
        };
        let was = lane.render();
        // 600..1200 is recorded, which goes back to the lane after it
        let mut now: Vec<(i32, u8)> = was.clone();
        now.retain(|e| e.0 < 600 || e.0 >= 1200);
        now.extend([(600, 3), (720, 5), (1200, value_at(&was, 1200))]);
        now.sort_unstable();
        now.dedup_by_key(|e| e.0);
        let (lo, hi) = changed(&was, &now).unwrap();
        assert_eq!((lo, hi), (600, 1200));
        lane.record(lo, hi, &now);
        assert_eq!(changed(&lane.render(), &now), None);
        assert_eq!(lane.points.len(), 3);
        assert_eq!(lane.points[1], point(1536, 10, Shape::Under));
        assert_eq!(lane.points[2].shape, Shape::Line(0));
        // over the last point: what follows is under it
        let was = lane.render();
        let mut now = was.clone();
        now.retain(|e| e.0 < 2000);
        now.extend([(2016, 77), (2400, 100), (3072, 1)]);
        let (lo, hi) = changed(&was, &now).unwrap();
        lane.record(lo, hi, &now);
        assert_eq!(lane.points.len(), 2);
        assert_eq!(changed(&lane.render(), &now), None);
        // all of them
        let was = lane.render();
        let now = [(0, 5), (4000, 6)];
        let (lo, hi) = changed(&was, &now).unwrap();
        lane.record(lo, hi, &now);
        assert!(lane.points.is_empty());
        assert_eq!(changed(&lane.render(), &now), None);
    }

    #[test]
    fn points_are_put_moved_and_taken() {
        let mut l = Vec::new();
        assert_eq!(put(&mut l, 480, 10, false), 0);
        assert_eq!(put(&mut l, 96, 20, false), 0);
        assert_eq!(put(&mut l, 960, 1, false), 2);
        shift(&mut l, 1, 600, 30);
        assert_eq!((l[1].tick, l[1].value), (600, 30));
        // between the ones around it, also right above or below one of them
        shift(&mut l, 1, 5000, 9);
        assert_eq!((l[1].tick, l[1].value), (960, 9));
        shift(&mut l, 1, -5, 9);
        assert_eq!(l[1].tick, 96);
        // never three
        assert_eq!(put(&mut l, 480, 70, false), 2);
        shift(&mut l, 2, 0, 70);
        assert_eq!(l[2].tick, 96 + STEP);
        assert_eq!(
            put(&mut l, 96, 12, false),
            1,
            "the nearest one takes the value"
        );
        assert_eq!((l[0].value, l[1].value, l.len()), (20, 12, 4));
        shift(&mut l, 3, i32::MAX, 9);
        assert_eq!(l[3].tick, LAST_POINT);
        l[1].shape = Shape::Line(50);
        take(&mut l, 0);
        assert_eq!(l[0].shape, Shape::Line(0));
        // one of a switch
        let mut l = Vec::new();
        assert_eq!(put(&mut l, 96, 1, true), 0);
        assert_eq!(put(&mut l, 96, 0, true), 0);
        assert_eq!(put(&mut l, 480, 1, true), 1);
        assert_eq!((l[0].value, l[1].shape), (0, Shape::Hold));
        shift(&mut l, 1, 0, 1);
        assert_eq!(l[1].tick, 96 + STEP);
    }

    #[test]
    fn two_points_at_one_place_jump() {
        let lane = Lane {
            points: vec![
                point(96, 40, Shape::Line(0)),
                point(96, 100, Shape::Line(0)),
                point(192, 60, Shape::Line(0)),
                point(192, 10, Shape::Line(0)),
            ],
            under: vec![(0, 0)],
        };
        let r = [
            (0, 0),
            (24, 10),
            (48, 20),
            (72, 30),
            (96, 100),
            (120, 90),
            (144, 80),
            (168, 70),
            (192, 10),
        ];
        assert_eq!(lane.render(), r);
        assert!(lane.at(95.9) < 41.0 && lane.at(191.9) > 59.0);
        assert_eq!(lane.points_at(96), &lane.points[..2]);
        assert!(lane.points_at(95).is_empty());
        assert_eq!((lane.next(95), lane.next(96)), (Some(0), Some(2)));
    }

    #[test]
    fn a_curve_is_the_controllers_events() {
        let e = |tick, ctrl, value| Event { tick, ctrl, value };
        let ev = [
            e(0, 3, 9),
            e(0, 4, 1),
            e(24, 4, 2),
            e(48, 3, 7),
            e(48, 3, 8),
        ];
        assert_eq!(curve(&ev, 3), [(0, 9), (48, 8)]);
        assert_eq!(curve(&ev, 4), [(0, 1), (24, 2)]);
        assert!(curve(&ev[..2], 3).is_empty(), "a start value alone");
        assert!(curve(&ev, 5).is_empty());
    }
}
