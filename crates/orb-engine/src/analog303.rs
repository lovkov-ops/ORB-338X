//! This fork: "Analog 303", the 303's third sound model (not in the original). The original's
//! two models ([`crate::tb303`]) are left as they are; this one is chosen per song.
//!
//! The voice is modelled on the known structure of the TB-303's circuit, and its numbers were
//! fitted by measuring the sound only (the tools and the measurements live in the `NEW 303`
//! project, `voice303` and `tools/fit.py`):
//! - the gate follows the 303's sequencer as ReBirth's two sounds do ([`crate::tb303`]): a note
//!   opens it, the sequencer closes it half a step later unless the step slides; a sliding step
//!   holds it into the next step, which then glides (in log pitch) instead of retriggering, and a
//!   rest after a slide keeps it open while the pitch glides to the rest's note;
//! - the oscillator is a band-limited saw or pulse (PolyBLEP), the pulse's tops sagging through a
//!   high-pass as the 303's square does;
//! - the filter is four one-pole stages in a ladder with resonance feedback through a high-pass and
//!   a `tanh` input stage, run 4x oversampled and decimated by a 64-tap windowed sinc;
//! - the filter envelope (MEG) jumps to 1 at a retriggered note (the filter follows it with a 0.4
//!   ms attack, [`P::meg_attack`]) and decays by DECAY, or by [`P::acc_decay`] on an accented note;
//!   an accented note also charges the accent circuit (an RC smoother), which lifts the cutoff and
//!   the VCA and builds up over consecutive accents;
//! - the VCA closes fast with a small leak that fades slowly, and an accent adds a short level of
//!   its own that does not wait for the gate.
//!
//! The model computes in f64 with the pure-Rust `libm` functions, so it renders the same on
//! every platform.

const SR: f64 = 44100.0;
/// The oversampling factor of the filter.
const OS: usize = 4;
const TAPS: usize = 64;
/// The level that puts the model next to the 2.0 sound in the mix: an accented note as loud
/// (RMS) as the 2.0 model plays it, the notes without one 1 to 2 dB quieter than its.
const LEVEL: f64 = 1.7 * 3.0 / (1.0 + 2.0 * ACC_LOUD);
/// How much of the reference's accent loudness this model keeps, by ear: the reference's notes
/// without an accent sit 8 to 11 dB under the accented ones, which sounds like a drop next to
/// the 2.0 model's 3 to 7 dB. An accented note keeps its level ([`LEVEL`] makes up for it), the
/// others are louder.
const ACC_LOUD: f64 = 0.3;
/// CUTOFF toward the 2.0 model's, by ear: the reference's filter sits about an octave lower
/// than the 2.0 model's at the same knob, which sounds dull and without mids next to it. These
/// octaves, `a + b k + c k^2` at CUTOFF `k`, move it: the saw half of the way (the whole way is
/// too bright where ENV MOD and the accent open it further), its resonance's peak (RESONANCE
/// full, ENV MOD 0) at 330 Hz at 32, 590 Hz at 74, 920 Hz at 95; the square the whole way, onto
/// the 2.0 model's 460, 915, 1300 Hz (half of the way, it sounded hollow).
const CUT_SHIFT_SAW: (f64, f64, f64) = (0.428_534, 0.961_008, -1.175_886);
const CUT_SHIFT_SQUARE: (f64, f64, f64) = (0.857_067, 1.922_015, -2.351_771);
/// The part of the square's shift its envelope's reach gives back (fitted with the ones below).
const CUT_SHIFT_SQUARE_ENV: f64 = 0.15;
/// The envelope's reach (octaves) at ENV MOD 0. ReBirth 2.0's envelope never goes to nothing:
/// its depth is `0.08 + 0.38 k`, so DECAY still moves the cutoff with ENV MOD at 0. The knob's
/// reach joins it smoothly: `sqrt(reach^2 + ENV_FLOOR^2)`.
///
/// This floor, the envelope's reach, its curve and offset ([`P::env_oct`]) were fitted so that ENV
/// MOD and DECAY change the sound as they change ReBirth 2.0's: a 5x5 grid of the two knobs, each
/// setting's spectrogram against ENV MOD 0 / DECAY 0's, with the sound at the TEST song's setting
/// kept.
const ENV_FLOOR: f64 = 1.428;
/// The square's floor, 1.1 octaves fitted, 1.4 by the user's ear: with CUTOFF and RESONANCE full
/// and ENV MOD low the plain notes sing at about 4 kHz as the 2.0 model's do, at 1.1 they hardly
/// did.
const ENV_FLOOR_SQUARE: f64 = 1.4;
/// The square's level at the output, by ear (dB).
const SQUARE_TRIM_DB: f64 = -3.0;
/// The level against ReBirth 2.0's, by the knobs: dB, the sum of these times [`trim_terms`], for
/// the saw and for the square, so that the model sounds as loud (LUFS) as the 2.0 model on the
/// same pattern. Fitted in two rounds on 120 settings of each, CUTOFF, RESONANCE and ENV MOD from
/// 0 to full, rendered below the output's clip (`NEW 303`, `tools/level_grid.py`).
const TRIM_SAW: [f64; 10] = [
    -2.35, 5.08, 3.20, 1.94, -1.99, 1.37, -5.81, -1.54, -2.65, 1.54,
];
const TRIM_SQUARE: [f64; 10] = [
    -3.56, 5.25, -6.87, 1.25, -2.67, 9.01, -10.14, -0.66, -1.43, 6.37,
];

fn trim_terms(k: &Knobs) -> [f64; 10] {
    let (c, r, e) = (k.cutoff, k.resonance, k.env_mod);
    let cr = c * r;
    [1.0, c, r, e, c * c, r * r, cr, c * e, r * e, cr * cr]
}

fn level_trim_db(k: &Knobs) -> f64 {
    let t = if k.square { &TRIM_SQUARE } else { &TRIM_SAW };
    trim_terms(k).iter().zip(t).map(|(x, t)| x * t).sum()
}

/// The treble, by ear: a first-order high shelf at the output (its corner in Hz and its gain in
/// dB) for the saw and for the square; with [`CUT_SHIFT_SAW`] and [`CUT_SHIFT_SQUARE`] neither
/// needs one (0 dB), kept to try by ear.
const SHELF_SAW: (f64, f64) = (2500.0, -2.5);
const SHELF_SQUARE: (f64, f64) = (1500.0, 0.0);

/// The model's numbers (`proto/params.json` of `NEW 303`, the third fitting round), then by
/// ear and measured against the reference: `res_max` raised from 2.57 (to 5.1, as strong as the
/// 2.0 model's in an acid line; it still dies away after a note; then by the user's ear 4.29,
/// what 5.1 gave at 3/4 of the knob, and 4.7 once `fb_hp` kept the bass, then again what that
/// gave at 3/4, 3.955: spread over the whole knob), with
/// `res_curve` 0.6 so that the knob's first quarter already rings as the 2.0 model's does
/// (a 1.22 curve left it nearly without resonance there) and the stages' `spread`
/// halved toward one cutoff, so the resonance rings on through a cycle as the reference's does
/// and an accent's first cycles do not crack; `meg_attack` and the soft clip added; the
/// square a band-limited pulse (fitted again, to more squares); `vca_release` from 14 to 30 ms
/// by ear, as the 2.0 model's notes fade).
struct P {
    /// The slide's time constant (s), in log pitch.
    slide_tau: f64,
    /// The saw ramp's curvature (0 straight).
    saw_curve: f64,
    /// The square: a pulse of this duty, its tops sagging through a high-pass (Hz), and its
    /// level.
    sq_duty: f64,
    sq_hp: f64,
    sq_level: f64,
    /// CUTOFF `k` to log2(Hz): `cut_a + cut_b k + cut_c k^2`, minus `env_offset` octaves at full
    /// ENV MOD.
    cut_a: f64,
    cut_b: f64,
    cut_c: f64,
    /// The envelope's reach in octaves at ENV MOD `k`: `env_oct * k^env_curve`.
    env_oct: f64,
    env_curve: f64,
    env_offset: f64,
    /// The MEG's time constant on an accented note.
    acc_decay: f64,
    /// The resonance feedback at RESONANCE `k`: `res_max * k^res_curve`.
    res_max: f64,
    res_curve: f64,
    /// The feedback path's high-pass (Hz): the bass is fed back less, so RESONANCE does not choke
    /// the note's body (fitted 36 Hz; 105 by the user's ear, so that at full RESONANCE the
    /// fundamental drops as in ReBirth 2.0, some 8-9 dB, not 12-13).
    fb_hp: f64,
    /// The ladder stages' cutoffs relative to the cutoff.
    spread: [f64; 4],
    /// The input stage's drive.
    drive: f64,
    /// The accent: the cutoff's lift in octaves at full ACCENT, the RC's charge and discharge
    /// time constants, how much RESONANCE adds to the lift, the VCA's boost at full ACCENT.
    acc_oct: f64,
    acc_charge: f64,
    acc_discharge: f64,
    acc_res: f64,
    acc_vca: f64,
    /// The VCA: attack, decay while the gate is open, release (time constants, s). While the
    /// gate stays open the level decays toward `-vca_floor` times its peak, so a held (sliding)
    /// note fades and ends after some 6.5 s, as ABL3x's does (fitted to it: 1.22 s, 0.005).
    vca_attack: f64,
    vca_decay: f64,
    vca_floor: f64,
    vca_release: f64,
    /// The part of the level the VCA leaks at the gate's close, and its fade (s).
    vca_leak: f64,
    vca_leak_tau: f64,
    /// The accent's own level at full ACCENT and its fade (s); it rises with the VCA's attack.
    acc_amp: f64,
    acc_amp_tau: f64,
    /// The output high-pass (Hz) and gain; the gain grows with the feedback by `res_comp`.
    out_hp: f64,
    out_gain: f64,
    res_comp: f64,
    /// Fine tuning in cents.
    tune_cents: f64,
    /// How much of the ladder's second and third stages joins the output.
    mix2: f64,
    mix3: f64,
    /// The bass drops with RESONANCE: a low shelf below `bass_f` (Hz), `bass_res` dB lower at
    /// full RESONANCE.
    bass_f: f64,
    bass_res: f64,
    /// The output's clip, soft: linear up to `soft_knee * clip`, then bending smoothly toward
    /// `clip` (a hard clip popped at the first cycles of a fully accented note).
    clip: f64,
    soft_knee: f64,
    /// The filter follows the MEG through a one-pole of this time constant (s): a retrigger
    /// opens it in under a ms (3 ms rounded the snap ReBirth 2.0's notes start with), not in one
    /// sample, which would click at a high RESONANCE.
    meg_attack: f64,
}

const PARAMS: P = P {
    slide_tau: 0.024_612_063,
    saw_curve: -1.432_717_784,
    sq_duty: 0.522_35,
    sq_hp: 62.334,
    sq_level: 1.699_9,
    cut_a: 6.957_470_797,
    cut_b: 0.990_697_839,
    cut_c: 2.515_052_031,
    env_oct: 5.459,
    env_curve: 0.892,
    env_offset: 1.134,
    acc_decay: 0.058_154_065,
    res_max: 3.955,
    res_curve: 0.6,
    fb_hp: 105.0,
    spread: [1.0, 0.85, 1.3, 1.9],
    drive: 0.975_195_399,
    acc_oct: 2.448_338_943,
    acc_charge: 0.025_346_647,
    acc_discharge: 0.084_131_295,
    acc_res: 0.094_700_260,
    acc_vca: 2.015_854_698,
    vca_attack: 0.000_7,
    vca_decay: 1.22,
    vca_floor: 0.005,
    vca_release: 0.03,
    vca_leak: 0.001_094_771,
    vca_leak_tau: 0.027_231_330,
    acc_amp: 3.871_655_614,
    acc_amp_tau: 0.060_522_063,
    out_hp: 106.253_322_9,
    out_gain: 0.165_874_843,
    res_comp: 0.162_465_738,
    tune_cents: 5.061_165_992,
    mix2: 0.037_628_029,
    mix3: 0.507_529_489,
    bass_f: 35.406_996_84,
    bass_res: 3.701_080_0,
    clip: 1.0,
    soft_knee: 0.7,
    meg_attack: 0.000_4,
};

/// The click of "Analog 303 Opti" ([`Knobs::click`]): what ABL3x's VCA CLICKS switch changes at
/// the start of a note, the same at any knobs and accent. The VCA opens further by
/// `CLICK * (1 - exp(-t / CLICK_RISE)) * exp(-(t / CLICK_FALL)^2)` (s) and passes `CLICK_THUMP`
/// of itself.
const CLICK: f64 = 0.6;
const CLICK_RISE: f64 = 0.000_5;
const CLICK_FALL: f64 = 0.003;
const CLICK_THUMP: f64 = 0.016;

/// The knobs as the model reads them, each 0..1 (the controller over 127).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Knobs {
    pub cutoff: f64,
    pub resonance: f64,
    pub env_mod: f64,
    pub decay: f64,
    pub accent: f64,
    pub square: bool,
    /// Not a knob: a note that is not slid into starts with a knock ("Analog 303 Opti").
    pub click: bool,
}

/// A step as note-on gives it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Note {
    /// The pitch in octaves from A 440 (C2 = -2.75).
    pub pitch: f64,
    pub accent: bool,
    /// A rest: no note, but the pitch follows it.
    pub rest: bool,
    /// The step before slid into this one.
    pub slid_into: bool,
}

/// The voice's state.
#[derive(Debug, Clone, PartialEq)]
pub struct Analog {
    phase: f64,
    /// The square's high-pass state.
    sq_lp: f64,
    sub_hi: bool,
    pitch: f64,
    pitch_target: f64,
    sliding: bool,
    meg: f64,
    /// The note's snap ([`ATTACK_ENV`]), `1 - depth` at a retrigger.
    attack: f64,
    /// How much of [`TAIL_OCT`] and [`RING_OCT`] the note gets: 1 for a plain note, 0 for an
    /// accented one.
    tail: f64,
    /// Which attack times the note has: a plain note's at 1, an accent's at 0.
    snap: f64,
    /// The MEG as the filter follows it ([`P::meg_attack`]).
    meg_s: f64,
    meg_coef: f64,
    acc_on: bool,
    /// The MEG's value at its last retrigger: an accent on a note slid into works with what is
    /// left of it, `meg / meg_start`.
    meg_start: f64,
    /// How much of the accent circuit's input an accent on a note slid into gets (1 otherwise).
    acc_level: f64,
    accented: bool,
    acc_state: f64,
    gate: bool,
    amp_peak: f64,
    /// Where the gated level decays to: `-vca_floor` times the note's peak.
    amp_end: f64,
    /// The VCA's boost by an accent on a note slid into: it lasts to the next note.
    amp_acc: f64,
    amp_fast: f64,
    amp_slow: f64,
    released: bool,
    acc_amp_env: f64,
    /// The accent's own level as the VCA plays it: `acc_amp_env` through the VCA's attack.
    acc_amp: f64,
    stage: [f64; 4],
    fb_lp: f64,
    y4: f64,
    bass_lp: f64,
    out_lp: f64,
    /// The treble shelf's low-pass state.
    shelf_lp: f64,
    ring: [f64; TAPS],
    ring_pos: usize,
    /// The decimator's taps ([`fir`]).
    taps: [f64; TAPS],
    /// Seconds since the last retrigger, for the click.
    since: f64,
}

impl Default for Analog {
    fn default() -> Self {
        Self::new()
    }
}

fn one_pole_coef(fc: f64, fs: f64) -> f64 {
    let g = libm::tan(std::f64::consts::PI * fc.clamp(1.0, 0.49 * fs) / fs);
    g / (1.0 + g)
}

/// A plain note's envelope falls this much slower than ReBirth 2.0's, by the user's numbers for
/// a held note (the TEST song's pattern 2: the resonance at 920 Hz after 1 s, 520 after 2; 2.0
/// 867 and 476). It starts and ends higher than 2.0's, so the note stays a little brighter.
const MEG_SLOW: f64 = 0.97;

/// The accent's VCA boost and cutoff lift times these (1: as fitted), so that an accent stands
/// out over a plain note as ReBirth 2.0's does: the user's START song, pattern 1 of the first
/// 303, +4.2 dB (2.0 +4.5; more is held back by the soft clip).
/// How high (log2 Hz) the accent lifts the cutoff at most, by ear: ReBirth 2.0's resonance
/// sings at about 4 kHz with CUTOFF and RESONANCE full, an uncapped lift sizzled at 7-8.
const ACC_TOP: f64 = 12.2;
const ACC_BOOST: f64 = 1.6;
const ACC_LIFT: f64 = 1.35;
/// And all that ACCENT adds, the VCA's boost, the accent's own level and the cutoff's lift, times
/// this, by the user's ear (after the numbers above and below were set).
const ACC_AMOUNT: f64 = 0.9;

/// The VCA's boost by an accent on a note slid into, times the plain accent's at what is left
/// of the envelope; set by ear, louder than ABL3x's (the user's pattern: its start 4.1 dB over
/// a plain note at 2.4, ReBirth 2.0's 6.6).
const TIED_ACC_VCA: f64 = 3.5;
/// The MEG's time constant (s) from an accent on a note slid into: between an accented note's
/// ([`P::acc_decay`], ABL3x's, darker) and DECAY's, by ear.
const TIED_ACC_DECAY: f64 = 0.101;

/// How high the MEG of a note without an accent reaches at DECAY 0, 1/8, ..., 1 (its peak; 1
/// on an accented note): ABL3x's envelope opens the filter less the shorter it is, about 1
/// octave at DECAY 0 and 3.6 at DECAY full with ENV MOD full. Fitted on the same held notes.
const MEG_DEPTH: [f64; 9] = [0.34, 0.45, 0.60, 0.62, 0.63, 0.69, 0.73, 0.73, 0.75];

/// The snap a note starts with: the octaves the filter opens on top of [`MEG_DEPTH`]'s envelope,
/// `(1 - depth) * (ATTACK_ENV * reach + ATTACK_OCT)`, and the time constant (s) they fall with.
/// [`MEG_DEPTH`] was measured on long notes, where this short peak does not show; without it a
/// note at a short DECAY started dull. Fitted, with the attack times ([`P::meg_attack`],
/// [`P::vca_attack`]) and [`TAIL_OCT`], to the first 60 ms of ReBirth 2.0's notes, whose filter
/// opens at once and whose VCA takes 1.5 ms.
const ATTACK_ENV: f64 = 0.52;
const ATTACK_OCT: f64 = 0.72;
const ATTACK_TAU: f64 = 0.031;
/// And the octaves the filter sits lower by at CUTOFF and ENV MOD full and DECAY 0, so that the
/// note is darker after its snap, as ReBirth 2.0's: `TAIL_OCT * cutoff * env_mod * (1 - decay)^2`.
const TAIL_OCT: f64 = 0.86;
/// RESONANCE lifts a plain note's cutoff at its start, so that the resonance sings as high as
/// ReBirth 2.0's (with CUTOFF, RESONANCE and ENV MOD full and DECAY 0 from 13 kHz down to 3.7;
/// without it 1.3 octaves lower, a whistle instead of a sizzle). With
/// `rise(x, k) = 1 - exp(-x / k)`, octaves: `rise(resonance, RING_RES) * rise(env_mod, RING_ENV)`
/// times `RING_OCT + RING_MID * 4 c (1 - c) + RING_SHORT * (1 - decay)^2` at CUTOFF `c`, with
/// `RING_OCT_SQUARE` for the square; [`TAIL_OCT`] goes away by the first factor, and
/// [`ATTACK_ENV`]'s snap gets smaller by up to `RING_SNAP` (in full from DECAY 1/2 on). As the
/// MEG falls, all of it gives way to [`hold_oct`]: kept for the whole note, it left the sound
/// half an octave to an octave more open than ReBirth 2.0's. Fitted to the resonance's peak at 3
/// to 45 ms at 240 settings of each waveform.
const RING_RES: f64 = 0.51;
const RING_ENV: f64 = 0.31;
const RING_OCT: f64 = 0.83;
const RING_OCT_SQUARE: f64 = 0.30;
const RING_MID: f64 = 0.33;
const RING_SHORT: f64 = 0.67;
const RING_SNAP: f64 = 0.50;
/// The feedback of such a plain note: the saw's falls by `RING_DAMP` of it an octave above 4 kHz
/// (12 in log2), so that the first ms do not hiss louder than ReBirth 2.0's; the square's, held
/// back by the input stage, rises by `RING_SQUARE` of it with RESONANCE and ENV MOD.
const RING_DAMP: f64 = 0.07;
const RING_SQUARE: f64 = 0.16;
/// The plain "Analog 303" sizzles more than its Opti, by the user's ear: at RESONANCE
/// `r`, `rise(r, RING_RES)` times `MORE_OCT` octaves on top of a plain note's start and
/// `MORE_FB` of the feedback on every note's (some 4 dB more of 2 to 6 kHz in an acid line); and
/// `MORE_DB` times (CUTOFF * RESONANCE * ENV MOD)^2 keeps the level.
const MORE_OCT: f64 = 0.2;
const MORE_FB: f64 = 0.20;
const MORE_DB: f64 = -1.6;
/// From this ACCENT on an accented note has the accent's own envelope (full height,
/// [`P::acc_decay`]); below it the envelope nears a plain note's, and at ACCENT 0 an accented
/// note sounds as a plain one, as in ReBirth 2.0 and ABL3x.
const ACC_ENV_FULL: f64 = 0.25;
/// The VCA's and the filter's attack times (s) on such an accented note, by ear: with a plain
/// note's ([`P::vca_attack`], [`P::meg_attack`]) its start cracked.
const ACC_VCA_ATTACK: f64 = 0.002_245_521;
const ACC_MEG_ATTACK: f64 = 0.003;

/// [`MEG_DEPTH`] at DECAY `k`, between its points in log.
fn decay_table(t: &[f64; 9], k: f64) -> f64 {
    let x = k.clamp(0.0, 1.0) * (t.len() - 1) as f64;
    let i = (x as usize).min(t.len() - 2);
    let f = x - i as f64;
    libm::exp(libm::log(t[i]) * (1.0 - f) + libm::log(t[i + 1]) * f)
}

/// DECAY `k` to the MEG's time constant (s): as ReBirth 2.0's envelope falls, by the factor
/// `0.99999 - (1 - k)^2 * 0.0003` a sample (73 ms at 0, 2.3 s at full), times [`MEG_SLOW`].
fn meg_tau(k: f64) -> f64 {
    let short = 1.0 - k.clamp(0.0, 1.0);
    -MEG_SLOW / (SR * libm::log(0.999_99 - short * short * 0.000_3))
}

/// Where a plain note's cutoff ends up once its envelope has fallen: octaves from the model's
/// own. Over ReBirth 2.0's by 0.12 octaves for the square and by 0.2 for the saw, which nears
/// 0.12 at CUTOFF and ENV MOD full (800 Hz there, 2.0 735: the user's numbers). Fitted to the
/// resonance's peak 1.1 s into held notes at 90 settings (off by 0.02 octaves).
const HOLD_SAW: [f64; 8] = [0.195, 1.042, -1.225, -0.368, -0.003, 0.395, -0.209, 0.017];
const HOLD_SQUARE: [f64; 8] = [-0.086, 0.052, -0.033, -0.435, 0.037, 0.195, -0.121, 0.019];

fn hold_oct(k: &Knobs) -> f64 {
    let (c, r, e) = (k.cutoff, k.resonance, k.env_mod);
    let t = if k.square { &HOLD_SQUARE } else { &HOLD_SAW };
    let x = [1.0, c, c * c, e, e * e, r, c * e, r * e];
    x.iter().zip(t).map(|(x, t)| x * t).sum()
}

/// From `a` (at `x` 0) to `b` (at 1), evenly in log.
fn between(a: f64, b: f64, x: f64) -> f64 {
    a * libm::pow(b / a, x)
}

fn decay_coef(tau: f64, fs: f64) -> f64 {
    libm::exp(-1.0 / (tau.max(1e-5) * fs))
}

/// Linear up to `knee`, then bending smoothly (`tanh`) toward `top`, without a corner.
fn soft_clip(x: f64, knee: f64, top: f64) -> f64 {
    let a = x.abs();
    if a <= knee {
        return x;
    }
    let room = top - knee;
    let y = knee + room * libm::tanh((a - knee) / room);
    if x < 0.0 { -y } else { y }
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

/// The decimator: a Blackman-windowed sinc at 0.45 of the output rate, normalised to unity gain.
/// Each voice keeps its own copy, so the audio thread shares nothing.
fn fir() -> [f64; TAPS] {
    use std::f64::consts::PI;
    let fc = 0.45 / OS as f64;
    let m = (TAPS - 1) as f64;
    let mut h = [0.0; TAPS];
    for (i, v) in h.iter_mut().enumerate() {
        let x = i as f64 - m / 2.0;
        let sinc = if x == 0.0 {
            2.0 * fc
        } else {
            libm::sin(2.0 * PI * fc * x) / (PI * x)
        };
        let w = 0.42 - 0.5 * libm::cos(2.0 * PI * i as f64 / m)
            + 0.08 * libm::cos(4.0 * PI * i as f64 / m);
        *v = sinc * w;
    }
    let s: f64 = h.iter().sum();
    h.iter_mut().for_each(|v| *v /= s);
    h
}

impl Analog {
    pub fn new() -> Self {
        Analog {
            phase: 0.0,
            sq_lp: 0.0,
            sub_hi: false,
            pitch: -2.75,
            pitch_target: -2.75,
            sliding: false,
            meg: 0.0,
            attack: 0.0,
            tail: 0.0,
            snap: 1.0,
            meg_s: 0.0,
            meg_coef: 0.0,
            acc_on: false,
            meg_start: 1.0,
            acc_level: 1.0,
            accented: false,
            acc_state: 0.0,
            gate: false,
            amp_peak: 1.0,
            amp_end: 0.0,
            amp_acc: 0.0,
            amp_fast: 0.0,
            amp_slow: 0.0,
            released: true,
            acc_amp_env: 0.0,
            acc_amp: 0.0,
            stage: [0.0; 4],
            fb_lp: 0.0,
            y4: 0.0,
            bass_lp: 0.0,
            out_lp: 0.0,
            shelf_lp: 0.0,
            ring: [0.0; TAPS],
            ring_pos: 0,
            taps: fir(),
            since: f64::INFINITY,
        }
    }

    /// A step, as the sequencer's note-on gives it: the pitch follows every step, gliding when
    /// the step before slid into it with the gate still open. A note opens the gate and, unless
    /// it glides, retriggers the envelopes; a rest leaves the gate as it is.
    pub fn note_on(&mut self, n: Note, k: &Knobs) {
        let p = &PARAMS;
        let tied = n.slid_into && self.gate;
        self.pitch_target = n.pitch + p.tune_cents / 1200.0;
        if n.rest {
            self.sliding = tied;
            if !tied {
                self.pitch = self.pitch_target;
            }
            return;
        }
        self.accented = n.accent;
        self.amp_acc = 0.0;
        if tied {
            // a glide does not retrigger the VCA: a held note keeps fading
            self.sliding = true;
            if n.accent {
                // nor the MEG: the accent gets what is left of it, as ABL3x's does (strong at
                // a long DECAY, little at a short one)
                let left = (self.meg / self.meg_start).clamp(0.0, 1.0);
                // squared: fitted to ABL3x's (its accent there 2 dB at DECAY 0, 8 at full)
                let left = left * left;
                self.acc_level = left;
                self.snap = 0.0;
                self.amp_acc = TIED_ACC_VCA * left * ACC_LOUD * p.acc_vca * ACC_AMOUNT * k.accent;
                self.acc_amp_env = self.acc_amp_env.max(left);
                self.acc_on = true;
                // and it shortens the MEG's decay, less than ABL3x's does (which darkens the
                // note), by ear
                self.meg_coef = decay_coef(TIED_ACC_DECAY, SR);
            }
        } else {
            self.amp_peak = 1.0
                + if n.accent {
                    ACC_BOOST * ACC_LOUD * p.acc_vca * ACC_AMOUNT * k.accent
                } else {
                    0.0
                };
            self.amp_end = -p.vca_floor * self.amp_peak;
            self.sliding = false;
            self.since = 0.0;
            self.pitch = self.pitch_target;
            // how much of the accent's own envelope the note has
            let acc_env = if n.accent {
                (k.accent / ACC_ENV_FULL).min(1.0)
            } else {
                0.0
            };
            let depth = decay_table(&MEG_DEPTH, k.decay);
            self.meg = depth + (1.0 - depth) * acc_env;
            let tau = meg_tau(k.decay);
            let tau = between(tau, p.acc_decay, acc_env);
            self.meg_coef = decay_coef(tau, SR);
            self.meg_start = self.meg;
            self.attack = 1.0 - self.meg;
            self.tail = 1.0 - acc_env;
            self.snap = 1.0 - acc_env;
            self.acc_level = 1.0;
            self.acc_on = n.accent;
            if n.accent {
                self.acc_amp_env = 1.0;
            }
        }
        self.gate = true;
    }

    /// The gate closes: the sequencer's note-off.
    pub fn close(&mut self) {
        self.gate = false;
    }

    /// The song starts: the oscillator starts its cycle, so a song sounds the same however long
    /// the voice ran before.
    pub fn restart(&mut self) {
        self.phase = 0.0;
        self.sub_hi = false;
    }

    /// Everything back to silence (the device's reset).
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// One block of output; `sub` is the sub-oscillator's level (0: off), an octave below and
    /// locked to the oscillator.
    pub fn process(&mut self, out: &mut [f32], k: &Knobs, sub: f64) {
        let p = &PARAMS;
        let fs_os = SR * OS as f64;
        let (cs, give) = if k.square {
            (CUT_SHIFT_SQUARE, CUT_SHIFT_SQUARE_ENV)
        } else {
            (CUT_SHIFT_SAW, 0.0)
        };
        let shift = cs.0 + cs.1 * k.cutoff + cs.2 * k.cutoff * k.cutoff;
        let base_oct = p.cut_a + p.cut_b * k.cutoff + p.cut_c * k.cutoff * k.cutoff
            - p.env_offset * k.env_mod
            + shift;
        let mut env_reach = p.env_oct * libm::pow(k.env_mod.max(0.0), p.env_curve);
        if give > 0.0 {
            env_reach = (env_reach - give * shift).max(0.0);
        }
        let floor = if k.square {
            ENV_FLOOR_SQUARE
        } else {
            ENV_FLOOR
        };
        let env_reach = libm::sqrt(env_reach * env_reach + floor * floor);
        let k_res = p.res_max * libm::pow(k.resonance.max(0.0), p.res_curve);
        let accent = ACC_AMOUNT * k.accent;
        let acc_lift = ACC_LIFT * p.acc_oct * accent * (1.0 + p.acc_res * k.resonance);
        let acc_amp_level = ACC_BOOST * ACC_LOUD * p.acc_amp * accent;
        let out_scale = p.out_gain * (1.0 + p.res_comp * k_res);
        let bass_gain = libm::pow(10.0, -p.bass_res * k.resonance / 20.0);
        let two_pi = 2.0 * std::f64::consts::PI;
        let bass_c = 1.0 - decay_coef(1.0 / (two_pi * p.bass_f), SR);
        let hp_fb = 1.0 - decay_coef(1.0 / (two_pi * p.fb_hp), fs_os);
        let hp_out = 1.0 - decay_coef(1.0 / (two_pi * p.out_hp), SR);
        let (shelf_f, shelf_db) = if k.square { SHELF_SQUARE } else { SHELF_SAW };
        let shelf_c = 1.0 - decay_coef(1.0 / (two_pi * shelf_f), SR);
        let shelf_g = libm::pow(10.0, shelf_db * k.cutoff * k.cutoff / 20.0) - 1.0;
        let more_db = if k.click {
            0.0
        } else {
            let cre = k.cutoff * k.resonance * k.env_mod;
            MORE_DB * cre * cre
        };
        let level = LEVEL
            * if k.square {
                libm::pow(10.0, SQUARE_TRIM_DB / 20.0)
            } else {
                1.0
            }
            * libm::pow(10.0, (level_trim_db(k) + more_db) / 20.0);
        let c_att = decay_coef(between(ACC_VCA_ATTACK, p.vca_attack, self.snap), SR);
        let c_rel = decay_coef(p.vca_release, SR);
        let c_vdec = decay_coef(p.vca_decay, SR);
        let c_leak = decay_coef(p.vca_leak_tau, SR);
        let c_acc_amp = decay_coef(p.acc_amp_tau, SR);
        let rise = |x: f64, k: f64| 1.0 - libm::exp(-x / k);
        let ring = rise(k.resonance, RING_RES);
        let attack_reach = (ATTACK_ENV + ATTACK_OCT / env_reach)
            * (1.0 - RING_SNAP * ring * (2.0 * k.decay).min(1.0));
        let short = 1.0 - k.decay;
        let tail = TAIL_OCT * k.cutoff * k.env_mod * short * short * (1.0 - ring);
        // the Opti keeps the sound without it
        let more = if k.click { 0.0 } else { ring };
        let ring_oct = if k.square { RING_OCT_SQUARE } else { RING_OCT };
        let sing = ring
            * rise(k.env_mod, RING_ENV)
            * (ring_oct
                + RING_MID * 4.0 * k.cutoff * (1.0 - k.cutoff)
                + RING_SHORT * short * short)
            + MORE_OCT * more;
        let hold = hold_oct(k) / env_reach;
        let start_shift = (sing - tail) / env_reach - hold;
        let k_res = k_res * (1.0 + MORE_FB * more);
        let (fb_rise, fb_fall) = if k.square {
            (RING_SQUARE * ring * rise(k.env_mod, RING_ENV), 0.0)
        } else {
            (0.0, RING_DAMP)
        };
        let c_attack = decay_coef(ATTACK_TAU, SR);
        let c_meg = decay_coef(between(ACC_MEG_ATTACK, p.meg_attack, self.snap), SR);
        let c_slide = decay_coef(p.slide_tau, SR);
        let c_charge = 1.0 - decay_coef(p.acc_charge, SR);
        let c_dis = 1.0 - decay_coef(p.acc_discharge, SR);
        let taps = self.taps;
        let sq_hp = 1.0 - decay_coef(1.0 / (two_pi * p.sq_hp), fs_os);
        let sub_level = sub
            * if k.square {
                p.sq_level
            } else {
                0.577_350_269_189_625_8
            };
        for o in out.iter_mut() {
            // control rate: pitch, envelopes, VCA, accent
            if self.sliding {
                self.pitch = self.pitch_target + (self.pitch - self.pitch_target) * c_slide;
            }
            let acc_src = if self.acc_on && self.accented {
                self.acc_level * self.meg / self.meg_start
            } else {
                0.0
            };
            let c = if acc_src > self.acc_state {
                c_charge
            } else {
                c_dis
            };
            self.acc_state += (acc_src - self.acc_state) * c;
            if self.gate {
                self.amp_peak = (self.amp_end + (self.amp_peak - self.amp_end) * c_vdec).max(0.0);
                self.amp_acc *= c_vdec;
                let top = self.amp_peak + self.amp_acc;
                self.amp_fast = top + (self.amp_fast + self.amp_slow - top) * c_att;
                self.amp_slow = 0.0;
                self.released = false;
            } else {
                if !self.released {
                    self.amp_slow = self.amp_fast * p.vca_leak;
                    self.amp_fast *= 1.0 - p.vca_leak;
                    self.released = true;
                }
                self.amp_fast *= c_rel;
                self.amp_slow *= c_leak;
            }
            // the accent's own level rises with the VCA's attack: a step would click, also where
            // an accented note follows another one whose level still sounds
            self.acc_amp = self.acc_amp_env + (self.acc_amp - self.acc_amp_env) * c_att;
            let amp = self.amp_fast + self.amp_slow + acc_amp_level * self.acc_amp;
            self.acc_amp_env *= c_acc_amp;
            self.attack *= c_attack;
            let left = self.meg / self.meg_start;
            let env =
                self.meg + self.attack * attack_reach + self.tail * (hold + start_shift * left);
            self.meg_s = env + (self.meg_s - env) * c_meg;
            let open = base_oct + env_reach * self.meg_s;
            // the accent lifts the cutoff, bending toward ACC_TOP: from a cutoff already high it
            // would only sizzle
            let room = (ACC_TOP - open).max(0.0);
            let lift = acc_lift * self.acc_state;
            let oct = open
                + if room > 1e-9 {
                    room * libm::tanh(lift / room)
                } else {
                    0.0
                };
            let fc = libm::exp2(oct);
            let g: [f64; 4] = std::array::from_fn(|s| one_pole_coef(fc * p.spread[s], fs_os));
            let k_fb = k_res * (1.0 + self.tail * (fb_rise - fb_fall * (oct - 12.0).max(0.0)));
            let dph = 440.0 * libm::exp2(self.pitch) / fs_os;
            self.meg *= self.meg_coef;

            // audio rate, oversampled
            for _ in 0..OS {
                self.phase += dph;
                if self.phase >= 1.0 {
                    self.phase -= 1.0;
                    self.sub_hi = !self.sub_hi;
                }
                let ph = self.phase;
                let ramp = if p.saw_curve.abs() > 1e-6 {
                    (libm::exp(p.saw_curve * ph) - 1.0) / (libm::exp(p.saw_curve) - 1.0)
                } else {
                    ph
                };
                let saw = 1.0 - 2.0 * ramp + poly_blep(ph, dph);
                let mut x = if k.square {
                    let mut f = ph - p.sq_duty;
                    if f < 0.0 {
                        f += 1.0;
                    }
                    let pulse = if ph < p.sq_duty { 1.0 } else { -1.0 } + poly_blep(ph, dph)
                        - poly_blep(f, dph);
                    self.sq_lp += (pulse - self.sq_lp) * sq_hp;
                    (pulse - self.sq_lp) * p.sq_level
                } else {
                    saw
                };
                if sub_level != 0.0 {
                    x += if self.sub_hi { sub_level } else { -sub_level };
                }
                // the ladder
                self.fb_lp += (self.y4 - self.fb_lp) * hp_fb;
                let fb = self.y4 - self.fb_lp;
                let mut u = libm::tanh(p.drive * (x - k_fb * fb)) / p.drive;
                let mut tap = 0.0;
                for (s, st) in self.stage.iter_mut().enumerate() {
                    let v = (u - *st) * g[s];
                    let y = v + *st;
                    *st = y + v;
                    u = y;
                    tap += match s {
                        1 => p.mix2 * y,
                        2 => p.mix3 * y,
                        _ => 0.0,
                    };
                }
                self.y4 = u;
                self.ring[self.ring_pos] = u + tap;
                self.ring_pos = (self.ring_pos + 1) % TAPS;
            }
            let mut y = 0.0;
            for (j, h) in taps.iter().enumerate() {
                y += h * self.ring[(self.ring_pos + j) % TAPS];
            }
            self.bass_lp += (y - self.bass_lp) * bass_c;
            let y = y + (bass_gain - 1.0) * self.bass_lp;
            // past 5 times its fall nothing of the click is left
            let click = if k.click && self.since < 5.0 * CLICK_FALL {
                let x = self.since / CLICK_FALL;
                CLICK * (1.0 - libm::exp(-self.since / CLICK_RISE)) * libm::exp(-x * x)
            } else {
                0.0
            };
            self.since += 1.0 / SR;
            let v = y * (amp + click) + CLICK_THUMP * click;
            self.out_lp += (v - self.out_lp) * hp_out;
            let hp = v - self.out_lp;
            self.shelf_lp += (hp - self.shelf_lp) * shelf_c;
            let bright = hp + shelf_g * (hp - self.shelf_lp);
            let s = soft_clip(bright * out_scale, p.soft_knee * p.clip, p.clip);
            *o = (s * level) as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KNOBS: Knobs = Knobs {
        cutoff: 0.5,
        resonance: 0.5,
        env_mod: 0.5,
        decay: 0.5,
        accent: 1.0,
        square: false,
        click: false,
    };

    fn note(accent: bool, rest: bool, slid_into: bool) -> Note {
        Note {
            pitch: -2.75,
            accent,
            rest,
            slid_into,
        }
    }

    /// The RMS (dB) of `blocks` blocks.
    fn level(a: &mut Analog, blocks: usize) -> f64 {
        let mut sum = 0.0;
        let mut b = [0f32; 64];
        for _ in 0..blocks {
            a.process(&mut b, &KNOBS, 0.0);
            sum += b.iter().map(|x| (*x as f64) * (*x as f64)).sum::<f64>();
        }
        10.0 * (sum / (64 * blocks) as f64 + 1e-30).log10()
    }

    #[test]
    fn a_note_sounds_and_its_gate_closes() {
        let mut a = Analog::new();
        assert!(level(&mut a, 20) < -200.0, "silent before a note");
        a.note_on(note(false, false, false), &KNOBS);
        let on = level(&mut a, 30);
        assert!(on > -40.0, "{on}");
        // the sequencer closes the gate; 130 ms later only the VCA's small leak is left
        a.close();
        level(&mut a, 100);
        let off = level(&mut a, 30);
        assert!(off < on - 30.0, "{on} {off}");
    }

    #[test]
    fn an_accent_is_louder_and_a_slide_does_not_retrigger() {
        let mut plain = Analog::new();
        plain.note_on(note(false, false, false), &KNOBS);
        let mut acc = Analog::new();
        acc.note_on(note(true, false, false), &KNOBS);
        assert!(level(&mut acc, 20) > level(&mut plain, 20) + 3.0);

        let mut a = Analog::new();
        a.note_on(note(false, false, false), &KNOBS);
        level(&mut a, 200);
        let meg = a.meg;
        a.note_on(note(false, false, true), &KNOBS);
        assert!(a.sliding);
        assert_eq!(a.meg, meg, "the envelope goes on");
    }

    #[test]
    fn a_plain_note_starts_bright_at_a_short_decay() {
        let k = Knobs {
            cutoff: 1.0,
            env_mod: 1.0,
            ..Knobs::default()
        };
        let mut a = Analog::new();
        a.note_on(note(false, false, false), &k);
        // the level of the output's second difference against its own: its brightness (dB)
        let (mut x1, mut x2) = (0.0, 0.0);
        let mut bright = |blocks: usize| {
            let (mut d, mut sum) = (0.0, 0.0);
            let mut b = [0f32; 64];
            for _ in 0..blocks {
                a.process(&mut b, &k, 0.0);
                for x in b {
                    let x = f64::from(x);
                    let dd = x - 2.0 * x1 + x2;
                    d += dd * dd;
                    sum += x * x;
                    (x2, x1) = (x1, x);
                }
            }
            10.0 * (d / sum).log10()
        };
        // the first 23 ms against 23 ms from 70 ms on
        let start = bright(16);
        bright(32);
        let later = bright(16);
        assert!(start > later + 8.0, "{start} {later}");
    }

    /// The frequency (Hz, in steps of 50) at which `x` is the loudest, of 400 Hz to 12 kHz, its
    /// own fall of 12 dB an octave taken out.
    fn peak(x: &[f32]) -> f64 {
        let power = |f: f64| {
            let w = 2.0 * std::f64::consts::PI * f / SR;
            let (mut re, mut im) = (0.0, 0.0);
            for (i, v) in x.iter().enumerate() {
                let hann = (std::f64::consts::PI * i as f64 / x.len() as f64)
                    .sin()
                    .powi(2);
                re += f64::from(*v) * hann * (w * i as f64).cos();
                im += f64::from(*v) * hann * (w * i as f64).sin();
            }
            (re * re + im * im) * f.powi(4)
        };
        (8..240)
            .map(|i| f64::from(i) * 50.0)
            .max_by(|a, b| power(*a).total_cmp(&power(*b)))
            .unwrap()
    }

    #[test]
    fn the_resonance_sizzles_and_closes_as_rebirths() {
        // CUTOFF, RESONANCE and ENV MOD full, DECAY 0: 2.0's peak is at 4.2 kHz after 40 ms and
        // settles at 720 Hz
        for square in [false, true] {
            let k = Knobs {
                cutoff: 1.0,
                resonance: 1.0,
                env_mod: 1.0,
                square,
                ..Knobs::default()
            };
            let mut a = Analog::new();
            a.note_on(note(false, false, false), &k);
            let mut out = vec![0f32; 64 * 800];
            for b in out.chunks_mut(64) {
                a.process(b, &k, 0.0);
            }
            let early = peak(&out[1536..2304]);
            assert!((3000.0..5500.0).contains(&early), "{square} {early}");
            let late = peak(&out[48_000..]);
            assert!((720.0..1000.0).contains(&late), "{square} {late}");
        }
    }

    #[test]
    fn the_plain_sound_sizzles_more_than_the_opti() {
        // with both played past the click: the share of the second difference, the treble
        let treble = |click: bool, resonance: f64| {
            let k = Knobs {
                click,
                resonance,
                cutoff: 0.4,
                env_mod: 0.7,
                ..KNOBS
            };
            let mut a = Analog::new();
            a.note_on(note(false, false, false), &k);
            let mut out = vec![0f32; 64 * 120];
            for b in out.chunks_mut(64) {
                a.process(b, &k, 0.0);
            }
            let out = &out[1600..];
            let sum: f64 = out.iter().map(|&x| f64::from(x).powi(2)).sum();
            let d: f64 = out
                .windows(3)
                .map(|w| f64::from(w[0] - 2.0 * w[1] + w[2]).powi(2))
                .sum();
            10.0 * (d / sum).log10()
        };
        let more = treble(false, 0.8) - treble(true, 0.8);
        assert!((1.0..6.0).contains(&more), "{more}");
        // RESONANCE 0 has no sizzle to add to
        let none = treble(false, 0.0) - treble(true, 0.0);
        assert!(none.abs() < 0.05, "{none}");
    }

    #[test]
    fn the_click_is_at_a_notes_start_only_and_not_on_one_slid_into() {
        let run = |click: bool| {
            // at RESONANCE 0 the click is all that the two sounds differ by
            let k = Knobs {
                click,
                resonance: 0.0,
                ..KNOBS
            };
            let mut a = Analog::new();
            a.note_on(note(false, false, false), &k);
            let mut out = vec![0f32; 64 * 100];
            for (i, b) in out.chunks_mut(64).enumerate() {
                if i == 50 {
                    a.note_on(note(false, false, true), &k);
                }
                a.process(b, &k, 0.0);
            }
            out
        };
        let (with, without) = (run(true), run(false));
        let diff = |from: usize, to: usize| {
            (from..to)
                .map(|i| f64::from((with[i] - without[i]).abs()))
                .fold(0.0, f64::max)
        };
        assert!(diff(0, 400) > 0.01, "{}", diff(0, 400));
        // the output's high-pass settles after it
        assert!(diff(1600, 6400) < 1e-4, "{}", diff(1600, 6400));
    }

    #[test]
    fn an_accent_is_a_plain_note_at_accent_0() {
        let k = Knobs {
            accent: 0.0,
            ..KNOBS
        };
        let run = |accent: bool| {
            let mut a = Analog::new();
            a.note_on(note(accent, false, false), &k);
            let mut out = vec![0f32; 64 * 50];
            for b in out.chunks_mut(64) {
                a.process(b, &k, 0.0);
            }
            out
        };
        assert_eq!(run(true), run(false));
    }

    #[test]
    fn a_held_note_fades_through_its_glides_and_ends() {
        let mut a = Analog::new();
        a.note_on(note(false, false, false), &KNOBS);
        let start = level(&mut a, 100);
        // a glide every step (107 ms at 140 BPM) for 2 s: about 7 dB a second down
        for _ in 0..18 {
            a.note_on(note(false, false, true), &KNOBS);
            level(&mut a, 74);
        }
        let later = level(&mut a, 100);
        assert!(
            later < start - 10.0 && later > start - 25.0,
            "{start} {later}"
        );
        // after some 6.5 s nothing is left
        for _ in 0..45 {
            a.note_on(note(false, false, true), &KNOBS);
            level(&mut a, 74);
        }
        assert!(level(&mut a, 100) < -150.0);
    }

    #[test]
    fn an_accent_on_a_note_slid_into_is_heard_with_what_is_left_of_the_envelope() {
        // a note, then one slid into, with or without an accent, at DECAY `decay`
        let slid = |accent: bool, decay: f64| {
            let k = Knobs { decay, ..KNOBS };
            let mut a = Analog::new();
            a.note_on(note(false, false, false), &k);
            let mut b = [0f32; 64];
            for _ in 0..74 {
                a.process(&mut b, &k, 0.0);
            }
            a.note_on(note(accent, false, true), &k);
            let mut sum = 0.0;
            for _ in 0..74 {
                a.process(&mut b, &k, 0.0);
                sum += b.iter().map(|x| (*x as f64) * (*x as f64)).sum::<f64>();
            }
            10.0 * (sum / (64.0 * 74.0)).log10()
        };
        let long = slid(true, 1.0) - slid(false, 1.0);
        let short = slid(true, 0.0) - slid(false, 0.0);
        assert!(long > 2.0, "{long}");
        assert!(short > 0.3 && short < long - 1.0, "{short} {long}");
    }

    #[test]
    fn a_rest_after_a_slide_keeps_the_note_and_glides() {
        let mut a = Analog::new();
        a.note_on(note(false, false, false), &KNOBS);
        level(&mut a, 40);
        a.note_on(
            Note {
                pitch: -3.0,
                ..note(false, true, true)
            },
            &KNOBS,
        );
        assert!(a.gate && a.sliding);
        let held = level(&mut a, 40);
        assert!(held > -40.0, "{held}");
        assert!(a.pitch < -2.9, "the pitch glides to the rest's note");
        // a rest not slid into: the pitch jumps, the gate stays as it was
        a.close();
        a.note_on(note(false, true, false), &KNOBS);
        assert!(!a.gate && !a.sliding && a.pitch == a.pitch_target);
    }

    #[test]
    fn it_renders_the_same_every_time() {
        let run = || {
            let mut a = Analog::new();
            a.note_on(note(true, false, false), &KNOBS);
            let mut out = vec![0f32; 64 * 50];
            for b in out.chunks_mut(64) {
                a.process(b, &KNOBS, 0.5);
            }
            out
        };
        assert_eq!(run(), run());
    }
}
