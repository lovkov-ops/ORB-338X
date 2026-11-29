//! This fork's arranger, zoomed (a Shift click): the parameters of a row that a song can move,
//! and what it moves them to (the tracks' events; they are only shown here).
//!
//! A track has the controllers 0..=127 (`orb_engine::seq`, as the original's). A control of the
//! panel whose controller is past them (the EQ, the chorus, the flanger, the phaser, the reverb,
//! their sends, the DISTs' kinds, TAPE, the channels' compressors) or that has none (the
//! master's fader, SOLO and MUTE, the tempo, the LFOs, the FLIP faces) is not in a list.

use std::collections::HashMap;
use std::sync::OnceLock;

use orb_engine::song::Device;

use crate::link::{MixerTarget, controls, mixer_target};
use crate::model::FX_KINDS;

/// The last controller a track can have.
const LAST_CTRL: u8 = 127;

/// A parameter in a row's list.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    /// The panel's control.
    pub id: String,
    pub label: String,
    /// The track it is in and its controller there.
    pub device: Device,
    pub ctrl: u8,
    /// Its highest value.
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
    ("on", "ON"),
];
const DIST: &[(&str, &str)] = &[("amount", "AMOUNT"), ("shape", "SHAPE"), ("on", "ON")];
const PCF: &[(&str, &str)] = &[
    ("freq", "FREQ"),
    ("q", "Q"),
    ("amt", "AMT"),
    ("dec", "DECAY"),
    ("pattern", "PATTERN"),
    ("mode", "MODE"),
    ("on", "ON"),
];

/// The devices' controls by id.
fn map() -> &'static HashMap<String, (Device, u8)> {
    static MAP: OnceLock<HashMap<String, (Device, u8)>> = OnceLock::new();
    MAP.get_or_init(controls)
}

fn control(id: &str) -> Option<(Device, u8)> {
    if let Some(&c) = map().get(id) {
        return Some(c);
    }
    let ctrl = match mixer_target(id)? {
        // the master's fader has no controller
        MixerTarget::Global(0) => return None,
        MixerTarget::Global(g) => g,
        MixerTarget::Channel(_, 0) => return None,
        MixerTarget::Channel(c, k) => 5 + 6 * c + k,
    };
    Some((Device::Mixer, ctrl))
}

fn param(id: String, label: &str) -> Option<Param> {
    let (device, ctrl) = control(&id).filter(|c| c.1 <= LAST_CTRL)?;
    let name = id.rsplit('.').next().unwrap_or_default();
    let max = match name {
        "on" | "wave" | "triplet" | "limit" | "mode" => 1,
        "steps" => 32,
        "pattern" => 54,
        _ if name.ends_with("_switch") => 1,
        _ => 127,
    };
    Some(Param {
        label: label.to_string(),
        id,
        device,
        ctrl,
        max,
    })
}

/// The effect in slot `s` as the panel's controls name it: its kind, and whether it is the
/// second of two.
pub fn slot_effect(slots: &[u8; 4], s: usize) -> Option<(&'static str, bool)> {
    let fx = *slots.get(s)?;
    let kind = *FX_KINDS.get(fx as usize)?;
    Some((kind, slots[..s].contains(&fx)))
}

/// The parameters of the arranger's row `row`: a machine's (0..=3), an effects slot's (4..=7)
/// or the master's, with the effects that are in `slots`.
pub fn params(row: usize, slots: &[u8; 4]) -> Vec<Param> {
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
                let n = if second { " 2" } else { "" };
                l.push(param(id, &format!("{}{n}", kind.to_uppercase())));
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
                _ => &[],
            };
            l.extend(names.iter().map(|(n, d)| param(format!("{sec}.{n}"), d)));
        }
        _ => {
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
            param(id, &label)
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

#[cfg(test)]
mod tests {
    use super::*;
    use orb_engine::frame::{DEFAULT_SLOTS, FX_DELAY, FX_DIST, FX_FLA, FX_PCF, FX_RVRB};
    use orb_engine::seq::Event;

    fn labels(row: usize, slots: [u8; 4]) -> Vec<String> {
        params(row, &slots).into_iter().map(|p| p.label).collect()
    }

    #[test]
    fn the_lists() {
        let l = labels(0, DEFAULT_SLOTS);
        let drawing = [
            "TUNE", "CUTOFF", "RESO", "ENV MOD", "DECAY", "ACCENT", "PAN", "LEVEL",
        ];
        assert_eq!(l[..8], drawing);
        assert_eq!(l[8..], ["SUB", "WAVE", "DELAY", "DIST", "PCF"]);
        let two = [FX_DIST, FX_FLA, FX_DIST, FX_DELAY];
        assert_eq!(labels(1, two)[10..], ["DIST", "DIST 2", "DELAY"]);
        assert_eq!(labels(2, two)[..3], ["AC LEVEL", "BD LEVEL", "BD TONE"]);
        assert!(labels(2, two).contains(&"LT/LC".to_string()));
        assert_eq!(labels(3, two)[2], "BD TUNE");
        assert_eq!(labels(4, two), ["AMOUNT", "SHAPE", "ON"]);
        assert!(labels(5, two).is_empty());
        assert_eq!(params(6, &two)[0].id, "dist_b.amount");
        assert_eq!(labels(7, two)[0], "FEEDBACK");
        assert_eq!(labels(8, two), ["LIMIT AMT", "LIMIT"]);
        assert!(labels(4, [FX_RVRB, FX_PCF, FX_PCF, FX_DELAY]).is_empty());
        // no two parameters of one row are one controller, none past a track's
        for row in 0..9 {
            let l = params(row, &two);
            for (i, p) in l.iter().enumerate() {
                assert!(p.ctrl <= LAST_CTRL, "{}", p.id);
                let same = |q: &Param| (q.device, q.ctrl) == (p.device, p.ctrl);
                assert!(!l[..i].iter().any(same), "{}", p.id);
            }
        }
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
