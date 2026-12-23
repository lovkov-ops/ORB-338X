//! This fork: the "Cutting" sound, the 303s' third (some 3% of a core per 303 on an Apple
//! M-series Mac).
//!
//! It does not compute a schematic's parts. Each part of the voice is a short law fitted to
//! measurements, stage by stage: the oscillator's waves, a diode ladder of four stages with its
//! feedback, the envelope, the accent circuit, the VCA. The control laws run once a sample, the
//! sound four times.

use crate::screaming::{Knobs, Note};

const SR: f64 = 44100.0;
const OS: usize = 4;
const RATE: f64 = SR * OS as f64;

/// The ladder: its rate per ampere (rad/s), what it gains for each unit RESONANCE is short of its
/// end, and its stages' rates over it.
const LADDER_RATE: f64 = 5.548e8;
const LADDER_RESO: f64 = -0.01708;
const LADDER_STAGE: [f64; 4] = [1.881, 0.4704, 0.5179, 0.3417];
/// The filter's gain; the high-passes (Hz) of its input and of its feedback, both in the loop, and
/// the two of its output.
const FILTER_GAIN: f64 = 0.971;
const FILTER_IN_HZ: f64 = 7.624;
const FEEDBACK_HZ: f64 = 119.3;
const FILTER_OUT_HZ: [f64; 2] = [86.59, 2.305];
/// The feedback at RESONANCE 0, 1/8, ..., 1.
const FEEDBACK: [f64; 9] = [0.0, 2.238, 4.258, 6.114, 8.112, 10.23, 12.48, 15.12, 18.17];
/// What the filter's current (A) changes of both, so that the peak of a full RESONANCE is the
/// reference's in pitch, height and width from 260 Hz up: at a small current a slower ladder and
/// less feedback, less feedback around a large one, and a little less the larger it is.
const LOW_AT: f64 = 1.779e-6;
const LOW_RATE: f64 = 0.05185;
const LOW_FEEDBACK: f64 = 0.191;
const HIGH_AT: f64 = 1.5e-4;
const HIGH_FEEDBACK: f64 = 0.014;
const FEEDBACK_DROOP: f64 = 161.0;
/// How hard the ladder's input and its stages saturate (per volt).
const DRIVE_IN: f64 = 0.1844;
const DRIVE_STAGE: f64 = 0.1595;
/// Into the VCA: this much of the filter's output, and what RESONANCE `r` adds, `b r + c r^2`,
/// each through its own high-pass (Hz).
const VCA_IN: f64 = 0.2294;
const VCA_RESO: [f64; 2] = [0.3576, 0.1129];
const VCA_HZ: [f64; 2] = [60.35, 140.4];
/// The VCA's saturation (per volt), its gain (per uA) and the rails after it.
const VCA_DRIVE: f64 = 1.1692;
const VCA_GAIN: f64 = -0.0124;
const VCA_RAIL: f64 = 0.7517;
/// The output's high-pass (Hz), and how much of a lower one is added to it.
const OUT_HZ: [f64; 2] = [139.7, 16.14];
const OUT_MIX: f64 = 6.7736;
/// A last touch of tone against the reference's: 0.8 dB less around 65 Hz, 0.7 over 1.3 kHz.
const DIP: f64 = 0.1914;
const DIP_HZ: f64 = 64.6;
const SHELF: f64 = 0.0819;
const SHELF_HZ: f64 = 1330.0;

/// ln of the filter's current (A) at CUTOFF 0, 0.05, ..., 1, with ENV MOD at 0 and the envelope
/// at rest.
const CUT: [f64; 21] = [
    -12.4823, -12.4179, -12.3575, -12.2446, -12.1434, -12.0477, -11.9604, -11.903, -11.8487,
    -11.7929, -11.7401, -11.7063, -11.6737, -11.4185, -11.2154, -10.87, -10.6094, -10.4118,
    -10.2406, -10.2349, -10.2293,
];
/// What ENV MOD 0, 0.05, ..., 1 adds to it with the envelope at rest: it closes the filter.
const ENV_DOWN: [f64; 21] = [
    0.0, -0.0457, -0.0911, -0.1362, -0.1811, -0.2261, -0.2712, -0.3165, -0.3621, -0.4082, -0.4549,
    -0.5024, -0.5507, -0.6, -0.6504, -0.7021, -0.7553, -0.8101, -0.8667, -0.9254, -0.9863,
];
/// What a volt of the envelope over its rest adds to it at ENV MOD 0, 0.05, ..., 1.
const ENV: [f64; 21] = [
    0.05766, 0.07234, 0.08689, 0.10135, 0.11578, 0.13021, 0.14467, 0.1592, 0.17385, 0.18865,
    0.20364, 0.21887, 0.23436, 0.25018, 0.26636, 0.28295, 0.30001, 0.3176, 0.33577, 0.35459,
    0.37413,
];
/// The envelope's time constant (s) at DECAY 0, 0.05, ..., 1; an accented note has the first.
const TAU: [f64; 21] = [
    0.06783, 0.08252, 0.0972, 0.11016, 0.12312, 0.1368, 0.15048, 0.15984, 0.1692, 0.18, 0.1908,
    0.20376, 0.21672, 0.29376, 0.3708, 0.4536, 0.5364, 0.612, 0.6876, 0.75771, 0.82783,
];
/// The envelope (V): its rest, its top, and the time constant and length of its rise.
const MEG_REST: f64 = 0.2;
const MEG_TOP: f64 = 9.93;
const MEG_RISE: f64 = 0.000_103;
const MEG_PULSE: usize = 44;
/// What a volt of the accent's sweep adds to ln of the filter's current.
const SWEEP: f64 = 0.8235;
/// The accent circuit: the voltage its diode opens at, the resistors into and across RESONANCE's
/// second track, the load after it (ohm) and the capacitor (F).
const SWEEP_OVER: f64 = 3.9176;
const R_IN: f64 = 37_576.0;
const R_POT: f64 = 40_006.0;
const R_LOAD: f64 = 81_756.0;
const C_SWEEP: f64 = 1e-6;
/// The VCA's current (uA): a note's, the level its fall heads for below 0, and the fall's time.
const NOTE_UA: f64 = 47.29;
const NOTE_UNDER: f64 = 5.89;
const NOTE_FALL: f64 = 1.514;
const OFF_UNDER: f64 = 5.34;
const OFF_FALL: f64 = 0.005_39;
const OFF_DELAY: f64 = 0.0025;
/// A note after a long rest sounds this late, sooner after a short one ([`ON_REST`]).
const ON_DELAY: f64 = 0.0040;
const ON_REST: f64 = 0.121;
/// The VCA opens as a one-pole of this time.
const VCA_RISE: f64 = 0.002;
/// The accent's part of the VCA's current: over this voltage, by this much a volt, this late.
const ACC_OVER: f64 = 1.25;
const ACC_UA: f64 = 13.79;
const ACC_LAG: f64 = 0.000_714;
/// A slide's time constant.
const SLIDE: f64 = 0.0235;
/// C1 at the panel's middle TUNE: 6.7 cents under.
const C1_HZ: f64 = 32.577;
/// The saw's half height (V).
const SAW: f64 = 2.95;
/// The square (V over its low): its top, where the top sinks to and in what time; it rises as a
/// cube, over this part of the cycle and from this long before the middle (the fall is sharp).
const SQ_TOP: f64 = 3.37;
const SQ_END: f64 = 1.85;
const SQ_FALL: f64 = 0.0082;
const SQ_RISE: f64 = 0.0175;
const SQ_EARLY: f64 = 0.0125;
/// The sub-oscillator (V) under the saw and the square, and its fade with the gate (s).
const SUB_SAW: f64 = 2.1;
const SUB_SQUARE: f64 = 2.5;
const SUB_FADE: f64 = 0.03;
/// The output's level before its trim by the knobs: as loud as the reference, at the gain that
/// puts it next to the other sounds (the mean of 64 recordings, K-weighted).
const LEVEL: f64 = 0.953;
/// The level against ReBirth 2.0's, by the knobs: dB, the sum of these times the Screaming's
/// trim terms (1, CUTOFF, RESONANCE, ENV MOD and their products), for the saw and for the square,
/// so that the voice sounds as loud (LUFS) as the 2.0 model on the same pattern. Fitted on 120
/// settings of each (`NEW 303`, `tools/level_grid.py`): within 0.7 dB of it (spread), at most 2.1
/// dB off, never clipping where 2.0 does not.
const TRIM_SAW: [f64; 10] = [
    -1.78, -4.09, 8.89, -3.15, -0.02, -6.31, 1.09, 2.62, 1.56, 0.17,
];
const TRIM_SQUARE: [f64; 10] = [
    -1.47, -4.63, 10.70, -3.12, 0.51, -8.35, 1.20, 2.63, 1.73, 0.16,
];

fn level_trim_db(k: &Knobs) -> f64 {
    let (c, r, e) = (k.cutoff, k.resonance, k.env_mod);
    let cr = c * r;
    let terms = [1.0, c, r, e, c * c, r * r, cr, c * e, r * e, cr * cr];
    let t = if k.square { &TRIM_SQUARE } else { &TRIM_SAW };
    terms.iter().zip(t).map(|(x, t)| x * t).sum()
}

/// How fast a knob's change is followed, as the reference's: 5 ms.
const KNOB_SLEW: f64 = 0.005;
/// The pitches the voice has, C1 up, in octaves from C1.
const PITCH_MAX: f64 = 52.0 / 12.0;
/// A 440's octaves over C1.
const A440: f64 = 3.75;

fn table(t: &[f64], x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0) * (t.len() - 1) as f64;
    let i = (x as usize).min(t.len() - 2);
    t[i] + (t[i + 1] - t[i]) * (x - i as f64)
}

fn pole(tau: f64, fs: f64) -> f64 {
    1.0 - libm::exp(-1.0 / (tau * fs))
}

/// tanh, to 1e-4, cheaply.
fn sat(x: f64) -> f64 {
    let x = x.clamp(-4.97, 4.97);
    let y = x * x;
    x * (135_135.0 + y * (17_325.0 + y * (378.0 + y)))
        / (135_135.0 + y * (62_370.0 + y * (3_150.0 + 28.0 * y)))
}

/// A one-pole high-pass, trapezoidal.
#[derive(Debug, Clone, Copy, Default)]
struct Hp {
    g: f64,
    s: f64,
}

impl Hp {
    fn new(hz: f64, rate: f64) -> Self {
        let g = std::f64::consts::PI * hz / rate;
        Hp {
            g: g / (1.0 + g),
            s: 0.0,
        }
    }
    fn tick(&mut self, x: f64) -> f64 {
        let v = (x - self.s) * self.g;
        let low = self.s + v;
        self.s = low + v;
        // no denormals after a long silence
        if self.s.abs() < 1e-20 {
            self.s = 0.0;
        }
        x - low
    }
}

/// `sat(x) / x`, to a percent.
fn slope(x: f64) -> f64 {
    let y = (x * x).min(9.0);
    (27.0 + y) / (27.0 + 9.0 * y)
}

/// The diode ladder with its feedback: each stage passes `tanh` of the voltage across it on, and
/// all is solved together, the slopes from the tick before.
#[derive(Debug, Clone)]
struct Filter {
    hp_in: Hp,
    fb: Hp,
    out: [Hp; 2],
    s: [f64; 4],
    y: [f64; 4],
    g: [f64; 4],
    k: f64,
}

impl Filter {
    fn new() -> Self {
        Filter {
            hp_in: Hp::new(FILTER_IN_HZ, RATE),
            fb: Hp::new(FEEDBACK_HZ, RATE),
            out: FILTER_OUT_HZ.map(|hz| Hp::new(hz, RATE)),
            s: [0.0; 4],
            y: [0.0; 4],
            g: [0.0; 4],
            k: 0.0,
        }
    }

    /// The current that sets the cutoff, the ladder's rate per ampere, and the feedback.
    fn set(&mut self, amps: f64, rate: f64, k: f64) {
        let low = 1.0 / (1.0 + amps / LOW_AT);
        let x = (amps / HIGH_AT) * (amps / HIGH_AT);
        let high = x / (1.0 + x * x);
        let w = rate * amps * (1.0 - LOW_RATE * low) / (2.0 * RATE);
        self.g = LADDER_STAGE.map(|c| w * c);
        self.k =
            k * (1.0 - LOW_FEEDBACK * low - HIGH_FEEDBACK * high) / (1.0 + FEEDBACK_DROOP * amps);
    }

    fn tick(&mut self, x: f64) -> f64 {
        let (g, s, y, q) = (&self.g, &self.s, &self.y, DRIVE_STAGE);
        // how much each diode pair still passes
        let h = [
            slope(q * (y[0] - y[1])),
            slope(q * (y[1] - y[2])),
            slope(q * (y[2] - y[3])),
            slope(q * y[3]),
        ];
        // from the end back: y[i] = a[i] + b[i] y[i - 1]
        let d3 = 1.0 / (1.0 + g[3] * (h[2] + h[3]));
        let (a3, b3) = (d3 * s[3], d3 * g[3] * h[2]);
        let d2 = 1.0 / (1.0 + g[2] * (h[1] + h[2] * (1.0 - b3)));
        let (a2, b2) = (d2 * (s[2] + g[2] * h[2] * a3), d2 * g[2] * h[1]);
        let d1 = 1.0 / (1.0 + g[1] * (h[0] + h[1] * (1.0 - b2)));
        let (a1, b1) = (d1 * (s[1] + g[1] * h[1] * a2), d1 * g[1] * h[0]);
        let d0 = 1.0 / (1.0 + g[0] * h[0] * (1.0 - b1));
        let (a0, b0) = (d0 * (s[0] + g[0] * h[0] * a1), d0 * g[0]);
        // the end, at no input, and per input
        let still = a3 + b3 * (a2 + b2 * (a1 + b1 * a0));
        let per = b3 * b2 * b1 * b0;
        // the feedback through its high-pass, solved with the ladder; the input's is in the loop
        let through = 1.0 - self.fb.g;
        let kept = -through * self.fb.s;
        let c = 1.0 - self.hp_in.g;
        let v = c * (x - self.hp_in.s - self.k * (through * still + kept));
        let ck = c * self.k * through * per;
        let u = v / (1.0 + ck);
        // the input pair saturates too: one Newton-like step from the slope at the linear answer
        let m = slope(DRIVE_IN * u);
        let u = m * v / (1.0 + ck * m);
        let y0 = a0 + b0 * u;
        let y1 = a1 + b1 * y0;
        let y2 = a2 + b2 * y1;
        let y3 = a3 + b3 * y2;
        self.y = [y0, y1, y2, y3];
        for i in 0..4 {
            self.s[i] = 2.0 * self.y[i] - self.s[i];
        }
        let back = self.fb.tick(y3);
        self.hp_in.tick(x - self.k * back);
        let y = self.out[0].tick(y3);
        self.out[1].tick(y) * FILTER_GAIN
    }
}

const TAPS: usize = 64;

/// The decimator: a Blackman-windowed sinc at 0.45 of the output rate.
fn fir() -> [f64; TAPS] {
    use std::f64::consts::PI;
    let fc = 0.45 / OS as f64;
    let m = (TAPS - 1) as f64;
    let mut h: [f64; TAPS] = std::array::from_fn(|i| {
        let x = i as f64 - m / 2.0;
        let w = 0.42 - 0.5 * libm::cos(2.0 * PI * i as f64 / m)
            + 0.08 * libm::cos(4.0 * PI * i as f64 / m);
        w * libm::sin(2.0 * PI * fc * x) / (PI * x)
    });
    let sum: f64 = h.iter().sum();
    h.iter_mut().for_each(|v| *v /= sum);
    h
}

fn poly_blep(t: f64, dt: f64) -> f64 {
    if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

/// What the knobs set, as the sample loop reads it; it glides from block to block.
#[derive(Debug, Clone, Copy)]
struct Laws {
    /// ln of the filter's current with the envelope at rest, and what a volt of it adds.
    cut: f64,
    env: f64,
    rate: f64,
    feedback: f64,
    /// RESONANCE's part of the VCA's input.
    reso: f64,
    level: f64,
}

impl Laws {
    fn new(k: &Knobs) -> Self {
        let r = k.resonance;
        Laws {
            cut: table(&CUT, k.cutoff) + table(&ENV_DOWN, k.env_mod),
            env: table(&ENV, k.env_mod),
            rate: LADDER_RATE * (1.0 + LADDER_RESO * (1.0 - r)),
            feedback: table(&FEEDBACK, r),
            reso: r * (VCA_RESO[0] + VCA_RESO[1] * r),
            level: LEVEL * libm::pow(10.0, level_trim_db(k) / 20.0),
        }
    }

    fn toward(&self, to: &Laws, part: f64) -> Self {
        let f = |a: f64, b: f64| a + (b - a) * part;
        Laws {
            cut: f(self.cut, to.cut),
            env: f(self.env, to.env),
            rate: f(self.rate, to.rate),
            feedback: f(self.feedback, to.feedback),
            reso: f(self.reso, to.reso),
            level: f(self.level, to.level),
        }
    }
}

/// The voice.
#[derive(Debug, Clone)]
pub struct Cutting {
    knobs: Option<Knobs>,
    phase: f64,
    /// The sub-oscillator's half of its cycle.
    odd: bool,
    /// Octaves over C1: the pitch, and where it glides to.
    pitch: f64,
    target: f64,
    slide: bool,
    gate: bool,
    accent: bool,
    meg: f64,
    pulse: usize,
    /// The accent circuit's capacitor (V over its rest).
    sweep: f64,
    /// The accent as the VCA gets it.
    acc: f64,
    /// Seconds the gate has been open, or shut; the wait until the note sounds.
    since: f64,
    wait: f64,
    /// The note has yet to sound.
    struck: bool,
    /// The note's part of the VCA's current, and the whole (uA).
    note: f64,
    amp: f64,
    sq: f64,
    /// The square's top at the end of its last cycle.
    top: f64,
    fade: f64,
    filter: Filter,
    vca: [Hp; 2],
    out: [Hp; 2],
    tone: [Hp; 3],
    ring: [f64; TAPS],
    at: usize,
    fir: [f64; TAPS],
}

impl Default for Cutting {
    fn default() -> Self {
        Self::new()
    }
}

impl Cutting {
    pub fn new() -> Self {
        Cutting {
            knobs: None,
            phase: 0.0,
            odd: false,
            pitch: 1.0,
            target: 1.0,
            slide: false,
            gate: false,
            accent: false,
            meg: MEG_REST,
            pulse: 0,
            sweep: 0.0,
            acc: 0.0,
            since: 10.0,
            wait: 0.0,
            struck: false,
            note: 0.0,
            amp: 0.0,
            sq: SQ_TOP,
            top: SQ_TOP,
            fade: 0.0,
            filter: Filter::new(),
            vca: VCA_HZ.map(|hz| Hp::new(hz, RATE)),
            out: OUT_HZ.map(|hz| Hp::new(hz, SR)),
            tone: [DIP_HZ, DIP_HZ, SHELF_HZ].map(|hz| Hp::new(hz, SR)),
            ring: [0.0; TAPS],
            at: 0,
            fir: fir(),
        }
    }

    /// A step, as the sequencer's note-on gives it: the pitch follows every step (gliding while
    /// the step before slid into it with the gate up); a note opens the gate and, unless it
    /// glides, strikes the envelopes; a rest leaves the gate as it is.
    pub fn note_on(&mut self, n: Note) {
        let tied = n.slid_into && self.gate;
        self.target = (n.pitch + A440).clamp(0.0, PITCH_MAX);
        self.slide = tied;
        if n.rest {
            return;
        }
        self.accent = n.accent;
        if !tied {
            self.pulse = MEG_PULSE;
            if !self.gate {
                self.wait = ON_DELAY * (1.0 - libm::exp(-self.since / ON_REST));
            }
            self.since = 0.0;
            self.struck = true;
        }
        self.gate = true;
    }

    /// The gate closes: the sequencer's note-off.
    pub fn close(&mut self) {
        if self.gate {
            self.gate = false;
            self.since = 0.0;
        }
    }

    /// Everything back to silence.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// One block of output; `sub` is the sub-oscillator's level (0: off).
    pub fn process(&mut self, out: &mut [f32], k: &Knobs, sub: f64) {
        let dt = 1.0 / SR;
        let was = self.knobs.unwrap_or(*k);
        let k = &{
            let c = 1.0 - libm::exp(-(out.len() as f64) / (KNOB_SLEW * SR));
            let to = |a: f64, b: f64| {
                if (b - a).abs() < 1e-4 {
                    b
                } else {
                    a + (b - a) * c
                }
            };
            Knobs {
                cutoff: to(was.cutoff, k.cutoff),
                resonance: to(was.resonance, k.resonance),
                env_mod: to(was.env_mod, k.env_mod),
                decay: to(was.decay, k.decay),
                accent: to(was.accent, k.accent),
                ..*k
            }
        };
        self.knobs = Some(*k);
        let (from, to) = (Laws::new(&was), Laws::new(k));
        let moving = was != *k;
        let mut laws = to;
        let blocks = 1.0 / out.len().max(1) as f64;
        let fall = pole(
            if self.accent {
                TAU[0]
            } else {
                table(&TAU, k.decay)
            },
            SR,
        );
        let rise = pole(MEG_RISE, SR);
        // the accent pot loads its source once the diodes behind it conduct
        let a = k.accent;
        let load = 0.689 * a * (1.0 - a);
        let load = load / (1.0 + load);
        // RESONANCE's second track: the part before its wiper, and the part to the capacitor
        let before = R_POT * k.resonance;
        let after = 1.0 / (R_POT * (1.0 - k.resonance)).max(1.0);
        let c_acc = pole(ACC_LAG, SR);
        let c_vca = pole(VCA_RISE, SR);
        let c_slide = 1.0 - pole(SLIDE, SR);
        let c_note = libm::exp(-dt / NOTE_FALL);
        let c_off = libm::exp(-dt / OFF_FALL);
        let gain = VCA_GAIN / VCA_DRIVE;
        let sq_fall = pole(SQ_FALL, RATE);
        let sub_volts = sub * if k.square { SUB_SQUARE } else { SUB_SAW };
        for (i, o) in out.iter_mut().enumerate() {
            if moving {
                laws = from.toward(&to, (i + 1) as f64 * blocks);
            }
            // the control laws, once a sample
            self.pitch = if self.slide {
                self.target + (self.pitch - self.target) * c_slide
            } else {
                self.target
            };
            if self.pulse > 0 {
                self.pulse -= 1;
                self.meg += (MEG_TOP - self.meg) * rise;
            } else {
                self.meg += (MEG_REST - self.meg) * fall;
            }
            let wiper = if self.accent {
                let w = a * self.meg;
                w - (w - ACC_OVER).max(0.0) * load
            } else {
                0.0
            };
            let source = wiper - SWEEP_OVER;
            let r_in = 1.0 / (R_IN + before);
            let on = (source * r_in + self.sweep * after) / (r_in + after + 1.0 / R_LOAD);
            let node = if source > on {
                on
            } else {
                self.sweep * after / (after + 1.0 / R_LOAD)
            };
            self.sweep += dt * (node - self.sweep) * after / C_SWEEP;
            let amps = libm::exp(laws.cut + laws.env * (self.meg - MEG_REST) + SWEEP * node);
            self.filter.set(amps.min(1e-3), laws.rate, laws.feedback);

            self.since += dt;
            if self.gate {
                if self.since >= self.wait {
                    if self.struck {
                        self.struck = false;
                        self.note = NOTE_UA;
                    }
                    self.note = ((self.note + NOTE_UNDER) * c_note - NOTE_UNDER).max(0.0);
                }
            } else if self.since > OFF_DELAY {
                self.note = ((self.note + OFF_UNDER) * c_off - OFF_UNDER).max(0.0);
            }
            self.acc += (wiper - self.acc) * c_acc;
            let amp = self.note + (self.acc - ACC_OVER).max(0.0) * ACC_UA;
            let before_amp = self.amp;
            self.amp = if amp > self.amp {
                self.amp + (amp - self.amp) * c_vca
            } else {
                amp
            };
            self.fade = if self.gate {
                (self.fade + dt / SUB_FADE).min(1.0)
            } else {
                (self.fade - dt / SUB_FADE).max(0.0)
            };
            let sub_now = sub_volts * self.fade * self.fade * (3.0 - 2.0 * self.fade);

            let step = C1_HZ * libm::exp2(self.pitch) / RATE;
            // the square is high for less of the cycle the higher the note
            let oct = self.pitch;
            let duty = 0.62743 + oct * (-0.09487 + oct * (0.02305 - oct * 0.0036));
            let ramp = 1.0 / SQ_RISE.max(3.0 * step);

            for j in 0..OS {
                self.phase += step;
                if self.phase >= 1.0 {
                    self.phase -= 1.0;
                    self.odd = !self.odd;
                }
                let ph = self.phase;
                let mut x = if k.square {
                    // low from the saw's reset, then up
                    let t = ((ph - (1.0 - duty) + SQ_EARLY) * ramp).clamp(0.0, 1.0);
                    let open = t * t * t;
                    if t >= 1.0 {
                        self.sq += (SQ_END - self.sq) * sq_fall;
                    } else if t <= 0.0 {
                        self.sq = SQ_TOP;
                    }
                    // half of the step from the top it had, before and after the reset
                    if ph > 0.5 {
                        self.top = self.sq;
                    }
                    self.sq * open - 0.5 * self.top * poly_blep(ph, step)
                } else {
                    SAW * (1.0 - 2.0 * ph + poly_blep(ph, step))
                };
                if sub_now > 0.0 {
                    let t = 0.5 * (ph + if self.odd { 1.0 } else { 0.0 });
                    let down = if t >= 0.5 { t - 0.5 } else { t + 0.5 };
                    let s = if t < 0.5 { 1.0 } else { -1.0 };
                    x += sub_now * (s + poly_blep(t, 0.5 * step) - poly_blep(down, 0.5 * step));
                }
                let v = self.filter.tick(x);
                let v = VCA_IN * self.vca[0].tick(v) + laws.reso * self.vca[1].tick(v);
                let amp = before_amp + (self.amp - before_amp) * (j + 1) as f64 / OS as f64;
                self.ring[self.at] = (sat(v * VCA_DRIVE) * gain * amp).clamp(-VCA_RAIL, VCA_RAIL);
                self.at = (self.at + 1) % TAPS;
            }
            let (old, new) = self.ring.split_at(self.at);
            let y: f64 = new
                .iter()
                .chain(old)
                .zip(&self.fir)
                .map(|(x, h)| x * h)
                .sum();
            let y = self.out[0].tick(y) + OUT_MIX * self.out[1].tick(y);
            let low = y - self.tone[0].tick(y);
            let y = y - DIP * self.tone[1].tick(low) - SHELF * self.tone[2].tick(y);
            *o = (y * laws.level) as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCK: usize = 64;

    fn note(semitone: i32, accent: bool, slid_into: bool) -> Note {
        Note {
            pitch: -2.75 + semitone as f64 / 12.0,
            accent,
            rest: false,
            slid_into,
        }
    }

    /// A bar of 16ths at 130 BPM, half of each its gate: some accents, a slide, a rest.
    fn line(
        mut on: impl FnMut(Note),
        mut close: impl FnMut(),
        mut play: impl FnMut(&mut [f32]),
    ) -> Vec<f32> {
        let steps = [0, 0, 12, 0, 3, -1, 0, 7, 0, 12, 0, 3, 10, -1, 0, 5];
        let mut out = Vec::new();
        for (i, &s) in steps.iter().enumerate() {
            let slid = i == 8;
            if s >= 0 {
                on(note(s, i % 3 == 1, slid));
            }
            for b in 0..80 {
                if b == 40 && i != 7 {
                    close();
                }
                let mut buf = [0.0f32; BLOCK];
                play(&mut buf);
                out.extend(buf);
            }
        }
        out
    }

    fn ladder(k: &Knobs, sub: f64) -> Vec<f32> {
        let c = std::cell::RefCell::new(Cutting::new());
        line(
            |n| c.borrow_mut().note_on(n),
            || c.borrow_mut().close(),
            |b| c.borrow_mut().process(b, k, sub),
        )
    }

    /// The level, whole and high-passed twice at 1.5 kHz, in dB.
    fn levels(x: &[f32]) -> [f64; 2] {
        let a = 1.0 - (-2.0 * std::f64::consts::PI * 1500.0 / SR).exp();
        let (mut l1, mut l2, mut all, mut high) = (0.0, 0.0, 0.0, 0.0);
        for &v in x {
            let v = v as f64;
            l1 += (v - l1) * a;
            l2 += (v - l1 - l2) * a;
            all += v * v;
            high += (v - l1 - l2).powi(2);
        }
        [all, high].map(|e| 10.0 * (e / x.len() as f64).log10())
    }

    fn knobs(cutoff: f64, resonance: f64, env_mod: f64, square: bool) -> Knobs {
        Knobs {
            cutoff,
            resonance,
            env_mod,
            decay: 0.5,
            accent: 0.6,
            square,
        }
    }

    #[test]
    fn it_sounds_as_the_reference() {
        // the reference's levels on the same line, as [`levels`] measured them
        for (c, r, e, square, sub, a) in [
            (0.3, 0.2, 0.5, false, 0.0, [-14.386, -41.145]),
            (0.6, 0.7, 0.4, false, 0.0, [-15.628, -33.028]),
            (0.9, 0.5, 0.2, true, 0.0, [-16.864, -33.780]),
            (0.2, 0.8, 0.8, true, 0.0, [-16.842, -32.391]),
            (0.5, 0.4, 0.5, false, 0.7, [-14.386, -36.551]),
        ] {
            let b = levels(&ladder(&knobs(c, r, e, square), sub));
            let off = [b[0] - a[0], b[1] - a[1]];
            assert!(off[0].abs() < 1.0, "CUTOFF {c} RESO {r}: level {off:?} dB");
            assert!(off[1].abs() < 2.0, "CUTOFF {c} RESO {r}: treble {off:?} dB");
        }
    }

    /// A second of sound, the voice told where it starts.
    fn held(mut on: impl FnMut(&mut [f32], bool)) -> Vec<f32> {
        let mut x = vec![0.0f32; 44100];
        for (i, b) in x.chunks_mut(BLOCK).enumerate() {
            on(b, i == 0);
        }
        x
    }

    #[test]
    fn a_full_reso_whistles_at_the_references_pitch_and_level() {
        // a held note at a still filter: its strongest partial over 200 Hz (C1's
        // partials, dB), the reference's as measured. The first fit was 60 cents flat
        for (cutoff, at, level) in [
            (0.0, 7.6896, 64.342),
            (0.4, 14.4897, 69.394),
            (0.7, 27.0575, 74.525),
            (0.9, 70.9882, 82.434),
        ] {
            let k = Knobs {
                cutoff,
                resonance: 1.0,
                env_mod: 0.0,
                decay: 0.0,
                ..Knobs::default()
            };
            let mut l = Cutting::new();
            let x = held(|b, start| {
                if start {
                    l.note_on(note(-12, false, false));
                }
                l.process(b, &k, 0.0);
            });
            // C1's partials (32.577 Hz) over a windowed half second
            let x = &x[17640..39690];
            let partial = |h: usize| {
                let (mut re, mut im) = (0.0, 0.0);
                for (i, v) in x.iter().enumerate() {
                    let w = (std::f64::consts::PI * i as f64 / x.len() as f64).sin();
                    let a = 2.0 * std::f64::consts::PI * 32.577 * h as f64 * i as f64 / SR;
                    re += *v as f64 * w * w * a.cos();
                    im += *v as f64 * w * w * a.sin();
                }
                10.0 * (re * re + im * im).log10() + 20.0 * (h as f64).log10()
            };
            let db: Vec<f64> = (0..240).map(|h| partial(h.max(1))).collect();
            let i = (7..239).max_by(|&a, &b| db[a].total_cmp(&db[b])).unwrap();
            // between the partials: a parabola
            let (a, b, c) = (db[i - 1], db[i], db[i + 1]);
            let off = 0.5 * (a - c) / (a - 2.0 * b + c);
            let cents = 1200.0 * ((i as f64 + off) / at).log2();
            let db = b - 0.25 * (a - c) * off - level;
            assert!(cents.abs() < 25.0, "CUTOFF {cutoff}: {cents} cents");
            assert!(db.abs() < 2.0, "CUTOFF {cutoff}: {db} dB");
        }
    }

    #[test]
    fn every_corner_of_the_knobs_is_finite_and_not_too_loud() {
        for i in 0..64 {
            let bit = |b: u32| (i >> b & 1) as f64;
            let k = Knobs {
                cutoff: bit(0),
                resonance: bit(1),
                env_mod: bit(2),
                decay: bit(3),
                accent: bit(4),
                square: bit(5) == 1.0,
            };
            let peak = ladder(&k, 1.0).iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(
                peak.is_finite() && peak > 0.01 && peak < 8.0,
                "{k:?}: {peak}"
            );
        }
    }

    #[test]
    fn a_closed_gate_falls_silent_and_a_held_note_sounds_once() {
        let k = knobs(0.6, 0.3, 0.4, false);
        let mut c = Cutting::new();
        let peak = |c: &mut Cutting, seconds: f64| {
            let mut m = 0.0f32;
            for _ in 0..(seconds * SR) as usize / BLOCK {
                let mut b = [0.0f32; BLOCK];
                c.process(&mut b, &k, 0.0);
                m = b.iter().fold(m, |m, v| m.max(v.abs()));
            }
            m
        };
        c.note_on(note(0, false, false));
        let loud = peak(&mut c, 0.1);
        assert!(loud > 0.05, "{loud}");
        // the VCA's own fall ends a held note after some 3.3 s: it must not start again
        peak(&mut c, 3.9);
        let held = peak(&mut c, 2.0);
        assert!(held < loud / 100.0, "{held}");
        c.note_on(note(0, false, false));
        assert!(peak(&mut c, 0.1) > loud / 2.0);
        c.close();
        peak(&mut c, 0.5);
        assert!(peak(&mut c, 0.5) < loud / 1000.0);
    }

    #[test]
    fn a_turned_knob_makes_no_step() {
        // RESO, CUTOFF and their level trim jump during a held note: no jump in the sound
        // sharper than the note's own edges
        let step = |turn: bool| {
            let mut c = Cutting::new();
            c.note_on(note(0, false, false));
            let mut out = Vec::new();
            for i in 0..200 {
                let k = if turn && i >= 100 {
                    knobs(0.3, 0.9, 0.0, false)
                } else {
                    knobs(0.3, 0.1, 0.0, false)
                };
                let mut b = [0.0f32; BLOCK];
                c.process(&mut b, &k, 0.0);
                out.extend(b);
            }
            let sharp = |x: &[f32]| {
                x.windows(2)
                    .map(|w| (w[1] - w[0]).abs())
                    .fold(0.0, f32::max)
            };
            (sharp(&out[3200..6400]), sharp(&out[6400..7000]))
        };
        let (before, at) = step(true);
        assert!(at < before * 2.0, "{at} against {before}");
    }
}
