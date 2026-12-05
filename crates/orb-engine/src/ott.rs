//! This fork: the COMP's OTT ([`crate::frame::OTT`], the lamp on the compressor's face), a
//! multiband compressor that presses each band down above a threshold and lifts it up below
//! another. Not a device of the original: with it off the compressor is the original's, bit
//! for bit.
//!
//! The bus is split in three bands (Linkwitz-Riley crossovers, fourth order, at
//! [`CROSSOVERS`]; the low band through the high crossover's allpass, so the bands sum flat).
//! Each band's envelope follows its level; above [`DOWN_DB`] the band is pressed down
//! ([`DOWN_RATIO`]), below [`UP_DB`] lifted up ([`UP_RATIO`], at most [`UP_MAX_DB`], and not
//! at all near silence, [`FLOOR_DB`]). With OTT on the COMP's knobs mean other things: RATIO
//! is the BALANCE of the bands (left the lows louder, right the highs, the middle flat) and
//! THRES the MIX (left only the dry sound, right only the OTT's).
//!
//! The dry sound goes through two second-order allpass filters at the crossovers: the bands of
//! a Linkwitz-Riley crossover sum to exactly that allpass, so the dry sound is in phase with
//! the bands at every frequency and no MIX cancels any of it. An automatic gain then keeps the
//! output as loud as the input: slow mean-square levels of both ([`LEVEL_TIME`]), their ratio
//! smoothed ([`GAIN_TIME`]), at most [`AUTO_DB`] either way, held while the input is near
//! silence ([`AUTO_FLOOR_DB`]).

use crate::frame::Block;

/// The sample rate.
const RATE: f64 = 44_100.0;
/// The crossovers, in Hz: low/mid and mid/high.
pub const CROSSOVERS: [f64; 2] = [120.0, 2500.0];
/// The downward threshold (dBFS) and ratio.
pub const DOWN_DB: f64 = -24.0;
pub const DOWN_RATIO: f64 = 4.0;
/// The upward threshold (dBFS), ratio and largest lift.
pub const UP_DB: f64 = -30.0;
pub const UP_RATIO: f64 = 4.0;
pub const UP_MAX_DB: f64 = 24.0;
/// No lift below this level (dBFS), full lift 10 dB above it.
pub const FLOOR_DB: f64 = -66.0;
/// The BALANCE's tilt at its ends, in dB (the lows up and the highs down, or the other way).
const TILT_DB: f64 = 6.0;
/// The bands' envelope attack and release times, in seconds (low, mid, high).
const ATTACK: [f64; 3] = [0.010, 0.005, 0.002];
const RELEASE: [f64; 3] = [0.150, 0.100, 0.060];
/// The automatic gain: the levels' and the gain's times (seconds), its largest change either
/// way (dB), and the input level (dBFS, mean square) below which it holds.
pub const LEVEL_TIME: f64 = 0.4;
pub const GAIN_TIME: f64 = 1.0;
pub const AUTO_DB: f64 = 24.0;
pub const AUTO_FLOOR_DB: f64 = -60.0;

fn db(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

fn time_coef(t: f64) -> f64 {
    1.0 - (-1.0 / (t * RATE)).exp()
}

/// A second-order Butterworth biquad's coefficients (`/a0`): a lowpass or a highpass.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Coef {
    b: [f64; 3],
    a: [f64; 2],
}

impl Coef {
    fn butter(fc: f64, high: bool) -> Coef {
        let w0 = 2.0 * std::f64::consts::PI * fc / RATE;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / std::f64::consts::SQRT_2;
        let a0 = 1.0 + alpha;
        let b = if high {
            [(1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0]
        } else {
            [(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0]
        };
        Coef {
            b: b.map(|x| x / a0),
            a: [-2.0 * cos / a0, (1.0 - alpha) / a0],
        }
    }

    /// The second-order allpass a Linkwitz-Riley (fourth order) crossover at `fc` sums to
    /// (Q 1/sqrt 2, as the Butterworth halves).
    fn allpass(fc: f64) -> Coef {
        let w0 = 2.0 * std::f64::consts::PI * fc / RATE;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / std::f64::consts::SQRT_2;
        let a0 = 1.0 + alpha;
        Coef {
            b: [(1.0 - alpha) / a0, -2.0 * cos / a0, 1.0],
            a: [-2.0 * cos / a0, (1.0 - alpha) / a0],
        }
    }
}

/// A biquad's memory (direct form I).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Biquad {
    x: [f64; 2],
    y: [f64; 2],
}

impl Biquad {
    fn run(&mut self, c: &Coef, x: f64) -> f64 {
        let y = c.b[0] * x + c.b[1] * self.x[0] + c.b[2] * self.x[1]
            - c.a[0] * self.y[0]
            - c.a[1] * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

/// The filters' coefficients: each crossover's lowpass, highpass and allpass (the dry
/// sound's), and the automatic gain's times.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Filters {
    lp: [Coef; 2],
    hp: [Coef; 2],
    ap: [Coef; 2],
    level: f64,
    gain: f64,
}

fn filters() -> Filters {
    Filters {
        lp: CROSSOVERS.map(|f| Coef::butter(f, false)),
        hp: CROSSOVERS.map(|f| Coef::butter(f, true)),
        ap: CROSSOVERS.map(Coef::allpass),
        level: time_coef(LEVEL_TIME),
        gain: time_coef(GAIN_TIME),
    }
}

/// The gain in dB a band at level `lvl` dBFS gets (before the BALANCE and the GAIN).
pub fn band_gain_db(lvl: f64) -> f64 {
    if lvl > DOWN_DB {
        DOWN_DB + (lvl - DOWN_DB) / DOWN_RATIO - lvl
    } else if lvl < UP_DB {
        let up = (UP_DB - (UP_DB - lvl) / UP_RATIO - lvl).min(UP_MAX_DB);
        up * ((lvl - FLOOR_DB) / 10.0).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// One bus's OTT: its crossovers', its envelopes' and its automatic gain's memory.
#[derive(Clone, Debug, PartialEq)]
pub struct Ott {
    /// The low/mid crossover's lowpass and highpass, two biquads each (fourth order).
    lo: [Biquad; 2],
    rest: [Biquad; 2],
    /// The mid/high crossover's, on the rest.
    mid: [Biquad; 2],
    high: [Biquad; 2],
    /// The low band through the mid/high crossover's lowpass and highpass (its allpass).
    lo_lp: [Biquad; 2],
    lo_hp: [Biquad; 2],
    /// The dry sound's allpass filters, one at each crossover.
    dry: [Biquad; 2],
    /// The bands' envelopes.
    env: [f64; 3],
    /// The automatic gain: the input's and the mixed output's mean-square levels, and the gain.
    level_in: f64,
    level_out: f64,
    gain: f64,
    /// The filters' coefficients, made at the first block (no lock in the audio thread).
    filters: Option<Filters>,
}

impl Default for Ott {
    fn default() -> Ott {
        Ott {
            lo: Default::default(),
            rest: Default::default(),
            mid: Default::default(),
            high: Default::default(),
            lo_lp: Default::default(),
            lo_hp: Default::default(),
            dry: Default::default(),
            env: [0.0; 3],
            level_in: 0.0,
            level_out: 0.0,
            gain: 1.0,
            filters: None,
        }
    }
}

impl Ott {
    /// Silence in the memory (the engine's reset).
    pub fn silence(&mut self) {
        *self = Ott::default();
    }

    /// The input `x0` split: the three bands and the dry sound through the allpass filters
    /// (the bands' sum, as long as no band's gain changes it).
    fn split(&mut self, f: &Filters, x0: f64) -> ([f64; 3], f64) {
        let two = |q: &mut [Biquad; 2], c: &Coef, x: f64| {
            let y = q[0].run(c, x);
            q[1].run(c, y)
        };
        let lo = two(&mut self.lo, &f.lp[0], x0);
        let rest = two(&mut self.rest, &f.hp[0], x0);
        let lo = two(&mut self.lo_lp, &f.lp[1], lo) + two(&mut self.lo_hp, &f.hp[1], lo);
        let mid = two(&mut self.mid, &f.lp[1], rest);
        let high = two(&mut self.high, &f.hp[1], rest);
        let d = self.dry[0].run(&f.ap[0], x0);
        let d = self.dry[1].run(&f.ap[1], d);
        ([lo, mid, high], d)
    }

    /// The OTT on bus `b`, in place, with the COMP's ENABLED `on` (nothing when off), RATIO
    /// as the BALANCE `bal` and THRES as the MIX `mix` (0 only the dry sound, 127 only the
    /// OTT's).
    pub fn process(&mut self, on: bool, bal: u8, mix: u8, b: &mut Block) {
        if !on {
            return;
        }
        let f = *self.filters.get_or_insert_with(filters);
        let tilt = (bal.min(127) as f64 - 64.0) / 63.0;
        let band_db = [-tilt * TILT_DB, 0.0, tilt * TILT_DB];
        let m = mix.min(127) as f64 / 127.0;
        let att = ATTACK.map(time_coef);
        let rel = RELEASE.map(time_coef);
        let (lo, hi) = (db(-AUTO_DB), db(AUTO_DB));
        // (a mean square: the level's square)
        let floor = db(AUTO_FLOOR_DB).powi(2);
        for x in b.iter_mut() {
            let x0 = *x as f64;
            let (bands, dry) = self.split(&f, x0);
            let mut y = 0.0;
            for (k, band) in bands.into_iter().enumerate() {
                let a = band.abs();
                let c = if a > self.env[k] { att[k] } else { rel[k] };
                self.env[k] += c * (a - self.env[k]);
                let lvl = 20.0 * (self.env[k] + 1e-12).log10();
                y += band * db(band_gain_db(lvl) + band_db[k]);
            }
            let o = dry + (y - dry) * m;
            self.level_in += f.level * (x0 * x0 - self.level_in);
            self.level_out += f.level * (o * o - self.level_out);
            if self.level_in > floor && self.level_out > 0.0 {
                let want = (self.level_in / self.level_out).sqrt().clamp(lo, hi);
                self.gain += f.gain * (want - self.gain);
            }
            *x = (o * self.gain) as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::BLOCK;

    fn sine(freq: f64, amp: f64, blocks: usize) -> Vec<Block> {
        let mut v = Vec::new();
        for blk in 0..blocks {
            let mut b = [0.0f32; BLOCK];
            for (i, x) in b.iter_mut().enumerate() {
                let t = (blk * BLOCK + i) as f64 / RATE;
                *x = (amp * (2.0 * std::f64::consts::PI * freq * t).sin()) as f32;
            }
            v.push(b);
        }
        v
    }

    fn rms(v: &[Block]) -> f64 {
        let n = (v.len() * BLOCK) as f64;
        (v.iter().flatten().map(|&x| (x as f64).powi(2)).sum::<f64>() / n).sqrt()
    }

    fn run(input: &[Block], bal: u8, gain: u8) -> Vec<Block> {
        let mut o = Ott::default();
        let mut out = input.to_vec();
        for b in out.iter_mut() {
            o.process(true, bal, gain, b);
        }
        out
    }

    #[test]
    fn the_gain_curve() {
        assert_eq!(band_gain_db(-30.0), 0.0);
        assert!((band_gain_db(0.0) + 18.0).abs() < 1e-9);
        assert!((band_gain_db(-48.0) - 13.5).abs() < 1e-9);
        assert_eq!(band_gain_db(-90.0), 0.0);
    }

    #[test]
    fn off_leaves_the_bus_and_silence_stays_silence() {
        let input = sine(440.0, 0.5, 4);
        let mut o = Ott::default();
        for b in &input {
            let mut y = *b;
            o.process(false, 127, 127, &mut y);
            assert_eq!(&y, b);
        }
        let out = run(&[[0.0; BLOCK]; 20], 64, 127);
        assert!(out.iter().flatten().all(|&x| x == 0.0));
    }

    /// The blocks of `a` and then of `b`.
    fn then(a: Vec<Block>, b: Vec<Block>) -> Vec<Block> {
        a.into_iter().chain(b).collect()
    }

    #[test]
    fn loud_comes_down_and_quiet_comes_up() {
        // a quiet tone, then loud: at the step the loud is far less above the quiet than at
        // the input (the bands' gains react at once, the automatic gain in a second)
        let input = then(sine(1000.0, 0.01, 1400), sine(1000.0, 0.9, 40));
        let out = run(&input, 64, 127);
        let (q, l) = (1300..1400, 1410..1440);
        let step_in = rms(&input[l.clone()]) / rms(&input[q.clone()]);
        let step_out = rms(&out[l]) / rms(&out[q]);
        assert!(step_out < step_in / 8.0, "{step_in} {step_out}");
    }

    #[test]
    fn the_bands_sum_to_the_dry_sound_through_the_allpass_filters() {
        // a noise (the same every run) and a sweep through both crossovers
        let mut o = Ott::default();
        let f = filters();
        let mut seed = 1u32;
        for i in 0..44_100 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 8) as f64 / (1u32 << 24) as f64 - 0.5;
            let t = i as f64 / RATE;
            let sweep = (2.0 * std::f64::consts::PI * (20.0 + 2000.0 * t) * t).sin();
            let (bands, dry) = o.split(&f, 0.5 * noise + 0.4 * sweep);
            assert!((bands.iter().sum::<f64>() - dry).abs() < 1e-9, "{i}");
        }
    }

    #[test]
    fn no_mix_cancels_and_the_level_stays() {
        // tones at the crossovers (where the bands are 180 degrees off the input) and between
        // (after 4 s: the automatic gain has settled)
        let r = |v: &[Block]| rms(&v[2800..]);
        for freq in [120.0, 550.0, 2500.0] {
            for amp in [0.9, 0.1, 0.01] {
                let tone = sine(freq, amp, 3100);
                let want = r(&tone);
                for mix in [0, 32, 64, 96, 127] {
                    let got = r(&run(&tone, 64, mix));
                    let off = 20.0 * (got / want).log10();
                    assert!(off.abs() < 0.5, "{freq} Hz {amp}: MIX {mix} {off} dB");
                }
            }
        }
    }

    #[test]
    fn the_balance_tilts() {
        let lowtone = sine(60.0, 0.1, 300);
        let r = |v: &[Block]| rms(&v[150..]);
        // (the automatic gain has not yet moved much in 0.4 s)
        let (a, b) = (r(&run(&lowtone, 0, 127)), r(&run(&lowtone, 127, 127)));
        assert!(a > b * 1.5, "{a} {b}");
    }

    #[test]
    fn mix_0_is_the_dry_sound_through_the_allpass_filters() {
        let tone = sine(440.0, 0.3, 50);
        let out = run(&tone, 64, 0);
        let mut o = Ott::default();
        let f = filters();
        for (b, ob) in tone.iter().zip(&out) {
            for (&x, &y) in b.iter().zip(ob) {
                let (_, dry) = o.split(&f, x as f64);
                // (the automatic gain stays within a hair of 1: the levels are the same)
                assert!((dry - y as f64).abs() < 0.3 * 0.02);
            }
        }
    }
}
