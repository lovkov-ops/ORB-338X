//! This fork: the pitch shifter (SHIFT), a send effect in an effects slot
//! ([`crate::frame::SHIFT`]). Not a device of the original: like the chorus, each channel's knob
//! of the slot sends into the effect's send bus, and the frame runs the effect after the delays,
//! its output into the master. Only one slot holds it at a time. An effect no slot holds,
//! switched off or sent nothing does not run (the original's sound).
//!
//! It adds two voices, each the send bus shifted in pitch: TUNE 1, VOL 1, TUNE 2, VOL 2, and
//! SPREAD, which pans the two voices apart (voice 1 left, voice 2 right). The original stays
//! in the mixer: a channel that sends at full to a voice at full VOL hears the voice as loud as
//! itself.
//!
//! A TUNE knob is ±12 semitones around its middle (64): its first [`DETUNE_STEPS`] steps each
//! way (about 30° of the knob) detune by hundredths of a semitone, the rest steps by whole
//! semitones ([`semitones`]).
//!
//! Each voice reads a delay line with a tap gliding at the pitch ratio's rate; at the end of
//! its range it fades into a tap whole periods of the sound away (found by comparing the line),
//! so the voice keeps its pitch.

use crate::frame::Block;

/// The controllers.
pub const ON: usize = 0;
pub const TUNE1: usize = 1;
pub const VOL1: usize = 2;
pub const TUNE2: usize = 3;
pub const VOL2: usize = 4;
pub const SPREAD: usize = 5;
pub const PARAMS: usize = 6;
/// The controllers at first: on, the voices detuned 0.35 semitones up and down, both at 75%,
/// spread 75%.
pub const DEFAULTS: [u8; PARAMS] = [1, 69, 96, 59, 96, 96];

/// A TUNE knob's middle (no shift).
pub const MIDDLE: u8 = 64;
/// How many steps each way from the middle detune (the rest are whole semitones).
pub const DETUNE_STEPS: u8 = 14;
/// The detune of one of those steps (semitones).
const DETUNE_STEP: f64 = 0.07;
/// The farthest shift (semitones).
pub const RANGE: i32 = 12;

/// The delay line's length (a power of two).
const LINE: usize = 4096;
/// A tap glides (at the pitch ratio's rate) between these delays (samples), then fades into
/// another, a jump of about [`JUMP`] away: one with whole periods of the sound more or less, so
/// the two are in phase (no slip in pitch, little roughness). Where a voice starts.
const D_MIN: f64 = 600.0;
const D_MAX: f64 = 2600.0;
const START: f64 = 1024.0;
const JUMP: usize = 1400;
/// The jumps tried: up to a period of 43 Hz either way of [`JUMP`].
const JUMP_MIN: usize = JUMP - 512;
const JUMP_MAX: usize = JUMP + 512;
/// The stretch of the line compared, and the fade's length (samples).
const MATCH: usize = 512;
const FADE: usize = 512;
/// How fast a voice's level follows its knob (per sample).
const GLIDE: f64 = 0.002;
/// The meter's decay per mixer update.
const METER_DECAY: f64 = 0.92;

/// A knob's 0..1.
fn n(v: u8) -> f64 {
    v.min(127) as f64 / 127.0
}

/// The shift of a TUNE controller value, in semitones: 0 at [`MIDDLE`], hundredths of a
/// semitone the first [`DETUNE_STEPS`] steps each way (up to ±0.98), then whole semitones up
/// to ±[`RANGE`].
pub fn semitones(v: u8) -> f64 {
    let o = v.min(127) as i32 - MIDDLE as i32;
    let a = o.abs();
    let s = if a <= DETUNE_STEPS as i32 {
        a as f64 * DETUNE_STEP
    } else {
        // the semitone steps: 1 at DETUNE_STEPS + 1 .. RANGE at the knob's ends
        let span = 127 - MIDDLE as i32 - DETUNE_STEPS as i32;
        (1 + (a - DETUNE_STEPS as i32 - 1) * RANGE / span).min(RANGE) as f64
    };
    s * o.signum() as f64
}

/// The text of a TUNE controller value on its display: `0`, a detune as `.35` / `-.35`, a
/// shift in semitones as `7` / `-12`.
pub fn tune_text(v: u8) -> String {
    let s = semitones(v);
    if s == 0.0 {
        "0".to_string()
    } else if s.abs() < 1.0 {
        let h = (s.abs() * 100.0).round() as u32;
        format!("{}.{h:02}", if s < 0.0 { "-" } else { "" })
    } else {
        format!("{}", s as i32)
    }
}

/// One voice's memory: the tap it reads, and while it moves to another, that one and how far
/// the fade is.
#[derive(Clone, Debug)]
struct Voice {
    /// The tap's delay (samples).
    d: f64,
    /// The next tap's delay and the samples faded so far.
    fade: Option<(f64, usize)>,
    /// The level, gliding to its knob.
    gain: f64,
}

impl Default for Voice {
    fn default() -> Self {
        Voice {
            d: START,
            fade: None,
            gain: 0.0,
        }
    }
}

/// The pitch shifter and its memory.
#[derive(Clone, Debug)]
pub struct Shift {
    line: Vec<f64>,
    pos: usize,
    voices: [Voice; 2],
    /// The output's peak (the meter).
    peak: f64,
}

impl Default for Shift {
    fn default() -> Self {
        Self::new()
    }
}

impl Shift {
    /// Silent.
    pub fn new() -> Self {
        Shift {
            line: vec![0.0; LINE],
            pos: 0,
            voices: Default::default(),
            peak: 0.0,
        }
    }

    /// The meter byte of the output's peak since the last call (127 full scale); the peak then
    /// decays.
    pub fn meter(&mut self) -> u8 {
        let m = (self.peak.min(1.0) * 127.0) as u8;
        self.peak *= METER_DECAY;
        m
    }

    /// The line `d` samples back (whole samples).
    fn at(&self, d: usize) -> f64 {
        self.line[(self.pos + LINE - d) & (LINE - 1)]
    }

    /// The line read `d` samples back (cubic between samples).
    fn read(&self, d: f64) -> f64 {
        let at = self.pos as f64 + LINE as f64 - d;
        let i = at.floor();
        let f = at - i;
        let i = i as usize;
        let x = |k: usize| self.line[(i + k + LINE - 1) & (LINE - 1)];
        let (xm, x0, x1, x2) = (x(0), x(1), x(2), x(3));
        // 4-point Hermite
        let c1 = 0.5 * (x1 - xm);
        let c2 = xm - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
        let c3 = 0.5 * (x2 - xm) + 1.5 * (x0 - x1);
        ((c3 * f + c2) * f + c1) * f + x0
    }

    /// How far a tap at delay `d` jumps (`up`: to a longer delay, else a shorter): the jump
    /// in [`JUMP_MIN`]..=[`JUMP_MAX`] whose stretch of the line looks most like the tap's
    /// (so the two are in phase as they fade), coarse then fine.
    fn jump(&self, d: f64, up: bool) -> f64 {
        let d = d.round() as usize;
        let score = |j: usize, step: usize| {
            let e = if up { d + j } else { d - j };
            let (mut xy, mut yy) = (0.0, 0.0);
            for k in (0..MATCH).step_by(step) {
                let (x, y) = (self.at(d + k), self.at(e + k));
                xy += x * y;
                yy += y * y;
            }
            xy / (yy + 1e-9).sqrt()
        };
        let mut best = (JUMP, score(JUMP, 4));
        for j in (JUMP_MIN..=JUMP_MAX).step_by(2) {
            let s = score(j, 4);
            if s > best.1 + 1e-9 {
                best = (j, s);
            }
        }
        let c = best.0;
        let mut fine = (c, score(c, 1));
        for j in c.saturating_sub(2).max(JUMP_MIN)..=(c + 2).min(JUMP_MAX) {
            let s = score(j, 1);
            if s > fine.1 + 1e-9 {
                fine = (j, s);
            }
        }
        fine.0 as f64
    }

    /// One block: the send bus `send` (mono) through the effect with controllers `p`, its
    /// output added into the master `l` and `r`.
    pub fn process(&mut self, p: &[u8; PARAMS], send: &Block, l: &mut Block, r: &mut Block) {
        let spread = n(p[SPREAD]);
        let mut set = [(0.0, 0.0, 0.0, 0.0); 2];
        for (k, s) in set.iter_mut().enumerate() {
            let (tune, vol) = if k == 0 {
                (p[TUNE1], p[VOL1])
            } else {
                (p[TUNE2], p[VOL2])
            };
            let ratio = 2f64.powf(semitones(tune) / 12.0);
            // voice 1 to the left, voice 2 to the right; 1 both sides at the middle
            let pan = if k == 0 { -spread } else { spread };
            *s = (
                1.0 - ratio,
                n(vol),
                (1.0 - pan).min(1.0),
                (1.0 + pan).min(1.0),
            );
        }
        for (j, &x) in send.iter().enumerate() {
            self.line[self.pos] = x as f64;
            let (mut a, mut b) = (0.0, 0.0);
            for (k, &(step, target, gl, gr)) in set.iter().enumerate() {
                // a tap at its end starts the fade to the next (whole periods on or back)
                let v = &self.voices[k];
                if v.fade.is_none() && ((step < 0.0 && v.d < D_MIN) || (step > 0.0 && v.d > D_MAX))
                {
                    let up = step < 0.0;
                    let jump = self.jump(v.d, up);
                    let e = if up { v.d + jump } else { v.d - jump };
                    self.voices[k].fade = Some((e, 0));
                }
                let v = &self.voices[k];
                let (d, fade) = (v.d, v.fade);
                let gain = v.gain + (target - v.gain) * GLIDE;
                let y = if gain < 1e-6 {
                    0.0
                } else if let Some((e, t)) = fade {
                    let w = (std::f64::consts::FRAC_PI_2 * t as f64 / FADE as f64).sin();
                    let w = w * w;
                    (1.0 - w) * self.read(d) + w * self.read(e)
                } else {
                    self.read(d)
                };
                let v = &mut self.voices[k];
                v.gain = gain;
                v.d += step;
                if let Some((e, t)) = v.fade {
                    v.fade = Some((e + step, t + 1));
                    if t + 1 >= FADE {
                        v.d = e + step;
                        v.fade = None;
                    }
                }
                a += y * gain * gl;
                b += y * gain * gr;
            }
            self.peak = self.peak.max(a.abs()).max(b.abs());
            l[j] = (l[j] as f64 + a) as f32;
            r[j] = (r[j] as f64 + b) as f32;
            self.pos = (self.pos + 1) & (LINE - 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::BLOCK;

    /// The sample rate.
    const RATE: f64 = 44_100.0;

    /// The effect's output (left, right) of a sine of `hz` sent for `blocks` blocks.
    fn run(p: [u8; PARAMS], hz: f64, blocks: usize) -> Vec<(f64, f64)> {
        let mut s = Shift::new();
        let mut v = Vec::new();
        let mut ph = 0.0f64;
        for _ in 0..blocks {
            let mut b = [0.0f32; BLOCK];
            for x in b.iter_mut() {
                *x = (0.5 * (2.0 * std::f64::consts::PI * ph).sin()) as f32;
                ph = (ph + hz / RATE).fract();
            }
            let (mut l, mut r) = ([0.0f32; BLOCK], [0.0f32; BLOCK]);
            s.process(&p, &b, &mut l, &mut r);
            v.extend(l.iter().zip(r.iter()).map(|(&a, &b)| (a as f64, b as f64)));
        }
        v
    }

    fn rms(x: impl Iterator<Item = f64>) -> f64 {
        let (s, n) = x.fold((0.0, 0), |(s, n), v| (s + v * v, n + 1));
        (s / n as f64).sqrt()
    }

    /// The frequency of `x` by its rising zero crossings (the voices' fades keep a sine's
    /// crossings, not its spectrum's one line).
    fn crossings_hz(x: &[f64]) -> f64 {
        // the rising crossings' places, between samples
        let at: Vec<f64> = x
            .windows(2)
            .enumerate()
            .filter(|(_, w)| w[0] < 0.0 && w[1] >= 0.0)
            .map(|(i, w)| i as f64 + w[0] / (w[0] - w[1]))
            .collect();
        (at.len() - 1) as f64 * RATE / (at[at.len() - 1] - at[0])
    }

    /// Only voice 1, at `tune`, full and in the middle.
    fn one(tune: u8) -> [u8; PARAMS] {
        [1, tune, 127, MIDDLE, 0, 0]
    }

    #[test]
    fn the_tune_knob() {
        assert_eq!(semitones(MIDDLE), 0.0);
        assert!((semitones(MIDDLE + 5) - 0.35).abs() < 1e-9);
        assert!((semitones(MIDDLE - DETUNE_STEPS) + 0.98).abs() < 1e-9);
        assert_eq!(semitones(MIDDLE + DETUNE_STEPS + 1), 1.0);
        assert_eq!(semitones(MIDDLE - DETUNE_STEPS - 1), -1.0);
        assert_eq!((semitones(127), semitones(0)), (12.0, -12.0));
        // every semitone has a step, and the steps only grow
        let up: Vec<i32> = (MIDDLE + DETUNE_STEPS + 1..=127)
            .map(|v| semitones(v) as i32)
            .collect();
        assert!(up.windows(2).all(|w| w[1] >= w[0]));
        assert_eq!(
            up.iter()
                .copied()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            12
        );
        let texts: Vec<String> = [64, 69, 59, 79, 127, 0]
            .iter()
            .map(|&v| tune_text(v))
            .collect();
        assert_eq!(texts, ["0", ".35", "-.35", "1", "12", "-12"]);
    }

    #[test]
    fn a_voice_is_shifted_by_its_tune() {
        let semi = 2f64.powf(1.0 / 12.0);
        for hz in [55.0, 110.0, 440.0] {
            for (tune, ratio) in [(127, 2.0), (0, 0.5), (MIDDLE, 1.0), (MIDDLE + 15, semi)] {
                let out = run(one(tune), hz, 1000);
                let tail: Vec<f64> = out[BLOCK * 100..BLOCK * 100 + 44100]
                    .iter()
                    .map(|x| x.0)
                    .collect();
                let got = crossings_hz(&tail);
                // within 0.5% (a semitone is 6%): the jumps keep the phase
                assert!(
                    (got / (hz * ratio) - 1.0).abs() < 0.005,
                    "{hz} Hz tune {tune}: {got}"
                );
            }
        }
    }

    #[test]
    fn full_volume_is_as_loud_as_the_original() {
        let input = 0.5 / 2f64.sqrt();
        for tune in [MIDDLE, MIDDLE + 5, 127, 0, MIDDLE + 40] {
            let out = run(one(tune), 220.0, 400);
            let level = rms(out[BLOCK * 100..].iter().map(|x| x.0));
            let db = 20.0 * (level / input).log10();
            assert!(db.abs() < 1.5, "tune {tune}: {db} dB");
        }
        // and nothing at 0
        let out = run([1, 127, 0, 0, 0, 127], 220.0, 50);
        assert!(out.iter().all(|&(a, b)| a == 0.0 && b == 0.0));
    }

    #[test]
    fn spread_pans_the_voices_apart() {
        let mut p = [1, 127, 127, MIDDLE, 0, 0];
        let mid = run(p, 220.0, 200);
        assert!(mid.iter().all(|(a, b)| a == b));
        p[SPREAD] = 127;
        let wide = run(p, 220.0, 200);
        assert!(wide.iter().all(|&(_, b)| b == 0.0));
        assert!(rms(wide[BLOCK * 50..].iter().map(|x| x.0)) > 0.2);
        let p = [1, MIDDLE, 0, 0, 127, 127];
        let right = run(p, 220.0, 200);
        assert!(right.iter().all(|&(a, _)| a == 0.0));
    }

    #[test]
    fn every_setting_stays_in_range() {
        for knobs in [[0u8; 5], [127; 5], [64; 5], [20, 127, 100, 127, 64]] {
            let mut p = [1; PARAMS];
            p[1..].copy_from_slice(&knobs);
            let out = run(p, 110.0, 200);
            assert!(
                out.iter()
                    .all(|(a, b)| a.is_finite() && a.abs() < 2.0 && b.abs() < 2.0)
            );
        }
        let mut s = Shift::new();
        assert_eq!(s.meter(), 0);
        s.peak = 0.5;
        assert_eq!(s.meter(), 63);
        assert!(s.meter() < 63);
    }
}
