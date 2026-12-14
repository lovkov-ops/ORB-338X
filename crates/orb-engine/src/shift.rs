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
//! Each voice reads a delay line with a tap gliding at the pitch ratio's rate. It stays as near
//! to now as it can: as it runs out of line it fades into a tap one period of the sound back,
//! and as it falls a period behind it fades into one whole periods on (found by comparing the
//! line), so the voice keeps its pitch and is late by about half a period of the note, one at
//! most. After silence it starts with next to no delay.
//!
//! Its sound has a low cut ([`LOW_CUT`]): the deep bass stays the original's.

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

/// The delay line's length (a power of two): the farthest tap, jump and stretch fit.
const LINE: usize = 8192;
/// The jumps tried: the shortest (5 ms; a shorter one roughens high notes) and the longest (a
/// period of 23 Hz).
const JUMP_MIN: usize = 220;
const JUMP_MAX: usize = 1912;
/// The longest jump while the sound has no clear period (drums with the bass, a filter on the
/// move): a period of the lowest C, 33 Hz. Only a lower note that is sure takes a longer one.
const JUMP_UNSURE: usize = 1360;
/// How alike the stretches of such a note are at least, and how much more than any shorter
/// jump's.
const SURE: f64 = 0.9;
const SURER: f64 = 0.1;
/// The stretch of the line compared (longer than a period of the lowest C, 33 Hz, whose ringing
/// alone looks alike at wrong places) and the longest fade (samples).
const MATCH: usize = 1500;
const FADE: usize = 128;
/// A jump this much worse than the best one found is as good, when it is shorter.
const AS_GOOD: f64 = 0.015;
/// How much worse than the best a jump can be at the coarse look to get a fine one, and how
/// many get it at most.
const MAYBE: f64 = 0.15;
const PEAKS: usize = 10;
/// The nearest a gliding tap comes to now (the read needs samples around it).
const NEAR: f64 = 4.0;
/// Where a voice starts (samples).
const START: f64 = (FADE + JUMP_MIN) as f64 + NEAR;
/// How often a voice that falls behind looks for the sound's period (samples).
const LOOK: usize = 2048;
/// Under this the send is silent (-80 dB).
const SILENT: f64 = 1e-4;
/// The voices' low cut (Hz, 12 dB an octave): the bass under it stays the original's alone,
/// the two do not muddy each other.
pub const LOW_CUT: f64 = 100.0;
/// The engine's sample rate.
const RATE: f64 = 44_100.0;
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
    /// The next tap's delay, the samples faded so far and the fade's length.
    fade: Option<(f64, usize, usize)>,
    /// The sound's period as last found (samples; 0 not yet) and the samples until the next
    /// look.
    period: f64,
    look: usize,
    /// The level, gliding to its knob.
    gain: f64,
}

impl Default for Voice {
    fn default() -> Self {
        Voice {
            d: START,
            fade: None,
            period: 0.0,
            look: 0,
            gain: 0.0,
        }
    }
}

/// A side's low cut (a second-order Butterworth high pass): its last two inputs and outputs.
#[derive(Clone, Debug, Default)]
struct LowCut {
    x: [f64; 2],
    y: [f64; 2],
}

impl LowCut {
    /// The coefficients for [`LOW_CUT`]: b0 (b1 is -2 b0, b2 is b0), a1, a2.
    fn coefficients() -> [f64; 3] {
        let k = (std::f64::consts::PI * LOW_CUT / RATE).tan();
        let a0 = 1.0 + std::f64::consts::SQRT_2 * k + k * k;
        [
            1.0 / a0,
            2.0 * (k * k - 1.0) / a0,
            (1.0 - std::f64::consts::SQRT_2 * k + k * k) / a0,
        ]
    }

    fn run(&mut self, [b, a1, a2]: [f64; 3], x: f64) -> f64 {
        let y = b * (x - 2.0 * self.x[0] + self.x[1]) - a1 * self.y[0] - a2 * self.y[1];
        // (no denormals in the silence after)
        let y = if y.abs() < 1e-15 { 0.0 } else { y };
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

/// The pitch shifter and its memory.
#[derive(Clone, Debug)]
pub struct Shift {
    line: Vec<f64>,
    pos: usize,
    voices: [Voice; 2],
    /// The left and the right side's low cut.
    low_cut: [LowCut; 2],
    /// For how many samples the send has been silent.
    quiet: usize,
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
            low_cut: Default::default(),
            quiet: 0,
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

    /// How much the line's stretches at the delays `d` and `e` look alike (1 the same, 0
    /// not at all), every `step`th sample compared.
    fn alike(&self, d: usize, e: usize, step: usize) -> f64 {
        let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
        for k in (0..MATCH).step_by(step) {
            let (x, y) = (self.at(d + k), self.at(e + k));
            xx += x * x;
            xy += x * y;
            yy += y * y;
        }
        xy / (xx * yy + 1e-12).sqrt()
    }

    /// The period of the sound at delay `d`: the shortest jump back in
    /// [`JUMP_MIN`]..=[`JUMP_MAX`] whose stretch of the line looks like the tap's about as much
    /// as the best one's, coarse then fine.
    fn period(&self, d: f64) -> f64 {
        const COARSE: usize = 3;
        const N: usize = (JUMP_MAX - JUMP_MIN) / COARSE + 1;
        let d = d.round() as usize;
        let mut score = [0.0; N];
        for (i, s) in score.iter_mut().enumerate() {
            *s = self.alike(d, d + JUMP_MIN + i * COARSE, 8);
        }
        let most = |s: &[f64]| s.iter().copied().fold(f64::MIN, f64::max);
        let short = &score[..(JUMP_UNSURE - JUMP_MIN) / COARSE + 1];
        let (all, best) = (most(&score), most(short));
        let (score, best) = if all >= SURE && all > best + SURER {
            (&score[..], all)
        } else {
            (short, best)
        };
        let n = score.len();
        // the peaks near the best, the shortest first: a sharp wave's can fall between the
        // coarse steps, so each is looked at finely
        let peaks = (0..n).filter(|&i| {
            score[i] >= best - MAYBE
                && (i == 0 || score[i - 1] <= score[i])
                && (i + 1 == n || score[i + 1] <= score[i])
        });
        let mut found = [(JUMP_MIN, f64::MIN); PEAKS];
        let mut n = 0;
        for (i, f) in peaks.zip(found.iter_mut()) {
            let c = JUMP_MIN + i * COARSE;
            let near = c.saturating_sub(COARSE).max(JUMP_MIN)..=(c + COARSE).min(JUMP_MAX);
            *f = self.most_alike(near, |j| (d, d + j));
            n += 1;
        }
        let found = &found[..n.max(1)];
        let best = found.iter().map(|f| f.1).fold(f64::MIN, f64::max);
        let first = found.iter().find(|f| f.1 >= best - AS_GOOD);
        first.map_or(JUMP_MIN, |f| f.0) as f64
    }

    /// Of the jumps `near`, the one whose two stretches (`at` gives their delays) look most
    /// alike, and how much.
    fn most_alike(
        &self,
        near: std::ops::RangeInclusive<usize>,
        at: impl Fn(usize) -> (usize, usize),
    ) -> (usize, f64) {
        let mut best = (*near.start(), f64::MIN);
        for j in near {
            let (d, e) = at(j);
            let s = self.alike(d, e, 2);
            if s > best.1 {
                best = (j, s);
            }
        }
        best
    }

    /// Where voice `k`, not fading, whose tap's delay changes by `step` a sample, jumps to now:
    /// the next tap's delay, if it does.
    fn jump(&mut self, k: usize, step: f64) -> Option<f64> {
        let d = self.voices[k].d;
        if step == 0.0 {
            // no shift: the sound as it comes
            return (d > 0.0).then_some(0.0);
        }
        if step < 0.0 {
            // it runs out of line: a period back
            return (d < FADE as f64 * -step + NEAR).then(|| d + self.period(d));
        }
        // it falls behind: whole periods on, as soon as they fit
        if d <= JUMP_MIN as f64 + NEAR {
            return None;
        }
        let v = &self.voices[k];
        if v.look == 0 || v.period == 0.0 {
            let period = self.period(NEAR);
            let v = &mut self.voices[k];
            (v.period, v.look) = (period, LOOK);
        }
        let period = self.voices[k].period;
        if d <= period + NEAR {
            return None;
        }
        let at = d.round() as usize;
        let j = (period * ((d - NEAR) / period).floor()).round() as usize;
        let most = (j + 8).min(at - NEAR as usize + 1);
        let (j, _) = self.most_alike(j - 8..=most, |j| (at, at - j));
        Some(d - j as f64)
    }

    /// The nearest delay a voice whose tap's delay changes by `step` a sample can start at.
    fn nearest(step: f64) -> f64 {
        if step < 0.0 {
            FADE as f64 * -step + JUMP_MIN as f64 + NEAR
        } else if step > 0.0 {
            NEAR
        } else {
            0.0
        }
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
        let cut = LowCut::coefficients();
        for (j, &x) in send.iter().enumerate() {
            self.line[self.pos] = x as f64;
            self.quiet = if (x as f64).abs() < SILENT {
                (self.quiet + 1).min(LINE)
            } else {
                0
            };
            let (mut a, mut b) = (0.0, 0.0);
            for (k, &(step, target, gl, gr)) in set.iter().enumerate() {
                if self.voices[k].fade.is_none() {
                    let nearest = Self::nearest(step);
                    if self.quiet > self.voices[k].d.max(nearest) as usize + 4 {
                        // nothing to hear: the next note comes as soon as it can
                        self.voices[k].d = nearest;
                    } else if let Some(e) = self.jump(k, step) {
                        // (a fade ends before the next jump)
                        let v = &mut self.voices[k];
                        let most = 0.8 * (e - v.d).abs() / step.abs().max(1e-9);
                        v.fade = Some((e, 0, (FADE as f64).min(most).max(16.0) as usize));
                    }
                }
                let v = &self.voices[k];
                let (d, fade) = (v.d, v.fade);
                let gain = v.gain + (target - v.gain) * GLIDE;
                let y = if gain < 1e-6 {
                    0.0
                } else if let Some((e, t, len)) = fade {
                    let w = (std::f64::consts::FRAC_PI_2 * t as f64 / len as f64).sin();
                    let w = w * w;
                    (1.0 - w) * self.read(d) + w * self.read(e)
                } else {
                    self.read(d)
                };
                let v = &mut self.voices[k];
                v.gain = gain;
                v.look = v.look.saturating_sub(1);
                // (a TUNE turned while it sounds can leave a tap no room: it waits at now)
                let glide = |d: f64| {
                    if step < 0.0 {
                        (d + step).max(2.0)
                    } else {
                        d + step
                    }
                };
                v.d = glide(v.d);
                if let Some((e, t, len)) = v.fade {
                    v.fade = Some((glide(e), t + 1, len));
                    if t + 1 >= len {
                        v.d = glide(e);
                        v.fade = None;
                    }
                }
                a += y * gain * gl;
                b += y * gain * gr;
            }
            let a = self.low_cut[0].run(cut, a);
            let b = self.low_cut[1].run(cut, b);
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

    /// A saw of `hz`, `n` samples from sample `from` on.
    fn saw(hz: f64, from: usize, n: usize) -> Vec<f32> {
        (from..from + n)
            .map(|i| (0.6 * ((i as f64 * hz / RATE).fract() - 0.5)) as f32)
            .collect()
    }

    #[test]
    fn a_voice_is_about_half_a_period_late() {
        for hz in [41.2, 55.0, 110.0, 220.0] {
            for tune in [127, MIDDLE + 5, MIDDLE, MIDDLE - 5, 0] {
                let mut s = Shift::new();
                let (mut sum, mut most, mut n) = (0.0, 0.0f64, 0.0);
                for (i, c) in saw(hz, 0, 4000 * BLOCK)
                    .as_chunks::<BLOCK>()
                    .0
                    .iter()
                    .enumerate()
                {
                    let (mut l, mut r) = ([0.0f32; BLOCK], [0.0f32; BLOCK]);
                    s.process(&one(tune), c, &mut l, &mut r);
                    if i * BLOCK > 44_100 {
                        sum += s.voices[0].d;
                        most = most.max(s.voices[0].d);
                        n += 1.0;
                    }
                }
                // the jump: a period, or as few as make the shortest
                let period = RATE / hz;
                let jump = (JUMP_MIN as f64 / period).ceil() * period;
                let what = format!("{hz} Hz tune {tune}: {} {most}", sum / n);
                // (now and then two periods look more alike than one)
                assert!(most < (JUMP_MAX + FADE) as f64 + NEAR, "{what}");
                assert!(sum / n < 0.5 * jump + FADE as f64 + 20.0, "{what}");
            }
        }
    }

    #[test]
    fn a_note_after_silence_is_heard_at_once() {
        for tune in [127, 100, MIDDLE + 5, MIDDLE, MIDDLE - 5, 20, 0] {
            let mut s = Shift::new();
            // a note, a rest, a note
            let mut x = saw(110.0, 0, 200 * BLOCK);
            x.extend(vec![0.0; 80 * BLOCK]);
            let at = x.len();
            x.extend(saw(110.0, 0, 20 * BLOCK));
            let mut out = Vec::new();
            for c in x.as_chunks::<BLOCK>().0 {
                let (mut l, mut r) = ([0.0f32; BLOCK], [0.0f32; BLOCK]);
                s.process(&one(tune), c, &mut l, &mut r);
                out.extend(l);
            }
            // silent before it, there within 12 ms (it was up to 60)
            assert!(out[at - 100..at].iter().all(|v| v.abs() < 1e-3));
            let heard = out[at..].iter().position(|v| v.abs() > 0.1).unwrap();
            assert!(heard < 530, "tune {tune}: {heard}");
        }
    }

    #[test]
    fn tune_turned_while_a_note_sounds_does_not_click() {
        let mut s = Shift::new();
        let mut out = Vec::new();
        for i in 0..1200 {
            let mut b = [0.0f32; BLOCK];
            for (k, x) in b.iter_mut().enumerate() {
                let t = (i * BLOCK + k) as f64 / RATE;
                *x = (0.5 * (std::f64::consts::TAU * 110.0 * t).sin()) as f32;
            }
            // up, down, the middle, up ...
            let tune = [127, 0, MIDDLE, 90, 40, MIDDLE + 1, MIDDLE - 1][i / 37 % 7];
            let (mut l, mut r) = ([0.0f32; BLOCK], [0.0f32; BLOCK]);
            s.process(&one(tune), &b, &mut l, &mut r);
            out.extend(l);
        }
        // an octave up the sine moves at most 0.016 a sample; a click would be a jump
        let step = out
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(step < 0.04, "{step}");
    }

    #[test]
    fn full_volume_is_as_loud_as_the_original() {
        let input = 0.5 / 2f64.sqrt();
        // (above the low cut)
        for tune in [MIDDLE, MIDDLE + 5, 127, 0, MIDDLE + 40] {
            let out = run(one(tune), 440.0, 400);
            let level = rms(out[BLOCK * 100..].iter().map(|x| x.0));
            let db = 20.0 * (level / input).log10();
            assert!(db.abs() < 1.5, "tune {tune}: {db} dB");
        }
        // and nothing at 0
        let out = run([1, 127, 0, 0, 0, 127], 220.0, 50);
        assert!(out.iter().all(|&(a, b)| a == 0.0 && b == 0.0));
    }

    #[test]
    fn the_deep_bass_is_cut() {
        // an unshifted voice: 50 Hz an octave under the cut 12 dB down, 400 Hz as it was
        let input = 0.5 / 2f64.sqrt();
        for (hz, low, high) in [
            (50.0, -13.0, -11.5),
            (100.0, -3.5, -2.5),
            (400.0, -0.2, 0.1),
        ] {
            let out = run(one(MIDDLE), hz, 800);
            let level = rms(out[BLOCK * 200..].iter().map(|x| x.0));
            let db = 20.0 * (level / input).log10();
            assert!((low..high).contains(&db), "{hz} Hz: {db} dB");
        }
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
