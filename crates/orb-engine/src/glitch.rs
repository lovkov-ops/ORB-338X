//! This fork (not the original): GLTCH, an effect of a slot (two slots can hold one each) that
//! cuts the channels' sound in time with the tempo. It has steps of its own ([`Glitch::cells`]), 16
//! (a bar) or 32 (two), as long as 1 to 16 sixteenths, each with a size ([`SIZES`]).
//!
//! While a step plays, as the Repeater it plays the step's first `size` of the sound over and
//! over; as the Stutter the sound goes on, switched on and off at each `size`. GATE is how much
//! of each repeat is heard. Outside the steps the sound passes as it is, bit for bit.
//!
//! Each channel goes through it as an insert, as much as its knob says, after the DIST and the
//! PCF and before the channel's compressor and EQ, so the sends take the cut sound. A step
//! starts in the block its sixteenth does (shuffled as the patterns are), as the notes do.
//!
//! Its switches and knobs ([`Glitch::settings`]) are controllers a song can move: the mixer has
//! no numbers left, so they are the delay's, [`ctrl`] (no `.rbs` song carries them, an `.rbsx`
//! does). The steps are no controller: [`crate::frame::Engine::glitch_steps`].

use crate::frame::{BLOCK, Block};

/// The sixteenths of two bars, and of one (what the panel shows at once).
pub const STEPS: usize = 32;
pub const PAGE: usize = 16;
/// The longest step (sixteenths).
pub const LONGEST: u8 = 16;

/// The sizes' names and lengths as parts of a whole note `(n, d)`; the last is another of the
/// others each time its step comes.
pub const SIZES: [(&str, u32, u32); 13] = [
    ("1/128", 1, 128),
    ("1/64", 1, 64),
    ("1/32", 1, 32),
    ("1/32T", 1, 48),
    ("1/16", 1, 16),
    ("1/16T", 1, 24),
    ("1/8", 1, 8),
    ("1/8T", 1, 12),
    ("1/4", 1, 4),
    ("1/4T", 1, 6),
    ("1/2", 1, 2),
    ("1/2T", 1, 3),
    ("RND", 0, 1),
];
/// [`SIZES`]' random one.
pub const RANDOM: u8 = 12;
/// The size a new song's knob is at (1/32).
pub const FIRST_SIZE: u8 = 2;

/// The shortest step (sixteenths) a size fits in: a step is never shorter than its size.
pub fn min_len(size: u8) -> u8 {
    let (_, n, d) = SIZES[(size.min(RANDOM)) as usize];
    (16 * n).div_ceil(d).max(1) as u8
}

/// `size`, or when it does not fit in `room` sixteenths the longest before it that does.
pub fn fitting(size: u8, room: u8) -> u8 {
    let size = size.min(RANDOM);
    if min_len(size) <= room {
        return size;
    }
    (0..size).rev().find(|&s| min_len(s) <= room).unwrap_or(0)
}

/// The GLTCHes a song has at most (two slots).
pub const COUNT: usize = 2;
/// A GLTCH's controllers: ON, the Stutter, 32, GATE, and each channel's knob (`SEND + c`).
pub const ON: u8 = 0;
pub const STUTTER: u8 = 1;
pub const LONG: u8 = 2;
pub const GATE: u8 = 3;
pub const SEND: u8 = 4;
pub const PARAMS: u8 = 8;
/// The delay's first controller of them (its own are 0..=4).
pub const CTRL: u8 = 64;

/// The delay's controller of GLTCH `i`'s (0, 1) setting `p`.
pub const fn ctrl(i: usize, p: u8) -> u8 {
    CTRL + PARAMS * i as u8 + p
}

/// Which GLTCH's setting the delay's controller `ctrl` is, `(i, p)`.
pub fn of_ctrl(ctrl: u8) -> Option<(usize, u8)> {
    let k = ctrl.checked_sub(CTRL)?;
    ((k as usize) < COUNT * PARAMS as usize).then_some(((k / PARAMS) as usize, k % PARAMS))
}

/// A controller's value as a setting has it: the switches 0 or 1, the knobs 0..=127.
pub fn value_of(p: u8, value: u8) -> u8 {
    if p < GATE {
        (value != 0).into()
    } else {
        value.min(127)
    }
}

/// A step: its length in sixteenths (0: none starts here) and its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Cell {
    pub len: u8,
    pub size: u8,
}

/// GLTCH's settings. The steps do not overlap, end by the 32nd sixteenth and are as long as
/// their size at least ([`Glitch::valid`]); the edits keep that.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Glitch {
    pub on: bool,
    /// The Stutter (else the Repeater).
    pub stutter: bool,
    /// 32 sixteenths (else 16: the second page's steps stay, not heard).
    pub long: bool,
    /// 0..=127.
    pub gate: u8,
    /// Each channel's knob, 0..=127 (all of it goes through).
    pub send: [u8; 4],
    /// The steps, at the sixteenth they start at.
    pub cells: [Cell; STEPS],
}

impl Default for Glitch {
    fn default() -> Self {
        Glitch {
            on: true,
            stutter: false,
            long: false,
            gate: 64,
            send: [0; 4],
            cells: [Cell::default(); STEPS],
        }
    }
}

/// The bytes of [`Glitch::to_bytes`].
pub const BYTES: usize = 8 + 2 * STEPS;

impl Glitch {
    /// The sixteenths it goes round.
    pub fn steps(&self) -> usize {
        if self.long { STEPS } else { PAGE }
    }

    /// The step over sixteenth `at`: where it starts.
    pub fn step_at(&self, at: usize) -> Option<usize> {
        let s = (0..=at.min(STEPS - 1))
            .rev()
            .find(|&s| self.cells[s].len > 0)?;
        (at < s + self.cells[s].len as usize).then_some(s)
    }

    /// The sixteenths free from `start` (or taken by the step there), at most [`LONGEST`], to
    /// the next step or the end.
    pub fn room(&self, start: usize) -> u8 {
        let end = if start < self.steps() {
            self.steps()
        } else {
            STEPS
        };
        let next = (start + 1..end)
            .find(|&s| self.cells[s].len > 0)
            .unwrap_or(end);
        (next - start).min(LONGEST as usize) as u8
    }

    /// A new step at free sixteenth `at`, of `size` or the nearest shorter one that fits.
    pub fn add(&mut self, at: usize, size: u8) -> bool {
        if at >= self.steps() || self.step_at(at).is_some() {
            return false;
        }
        let size = fitting(size, self.room(at));
        self.cells[at] = Cell {
            len: min_len(size),
            size,
        };
        true
    }

    pub fn remove(&mut self, start: usize) {
        if let Some(c) = self.cells.get_mut(start) {
            *c = Cell::default();
        }
    }

    /// The step at `start` as long as `len`, its size and its room permitting.
    pub fn resize(&mut self, start: usize, len: u8) {
        let room = self.room(start);
        let Some(c) = self.cells.get_mut(start).filter(|c| c.len > 0) else {
            return;
        };
        c.len = len.min(room).max(min_len(c.size));
    }

    /// The step at `start` of `size` (or the nearest shorter one that fits), `len` long or as
    /// long as the size needs.
    pub fn set_size(&mut self, start: usize, size: u8, len: u8) {
        let room = self.room(start);
        let Some(c) = self.cells.get_mut(start).filter(|c| c.len > 0) else {
            return;
        };
        c.size = fitting(size, room);
        c.len = len.min(room).max(min_len(c.size));
    }

    /// These settings without what no panel gives (a file edited by hand).
    pub fn valid(mut self) -> Self {
        self.gate = self.gate.min(127);
        self.send = self.send.map(|s| s.min(127));
        let mut free = 0;
        for at in 0..STEPS {
            let c = &mut self.cells[at];
            if c.len == 0 || at < free {
                *c = Cell::default();
                continue;
            }
            let room = (STEPS - at).min(LONGEST as usize) as u8;
            c.size = fitting(c.size, room);
            c.len = c.len.max(min_len(c.size)).min(room);
            free = at + c.len as usize;
        }
        self
    }

    /// The settings by controller ([`ON`]..[`PARAMS`]).
    pub fn settings(&self) -> [u8; PARAMS as usize] {
        let s = &self.send;
        let (on, stutter, long) = (self.on.into(), self.stutter.into(), self.long.into());
        [on, stutter, long, self.gate, s[0], s[1], s[2], s[3]]
    }

    /// The settings of [`Glitch::settings`]' values.
    pub fn set_settings(&mut self, v: &[u8; PARAMS as usize]) {
        let v: [u8; PARAMS as usize] = std::array::from_fn(|p| value_of(p as u8, v[p]));
        (self.on, self.stutter, self.long) = (v[0] != 0, v[1] != 0, v[2] != 0);
        self.gate = v[3];
        self.send.copy_from_slice(&v[4..]);
    }

    /// The message of the panel: the settings, then the steps' lengths and sizes.
    pub fn to_bytes(&self) -> [u8; BYTES] {
        let mut b = [0; BYTES];
        b[0] = self.on.into();
        b[1] = self.stutter.into();
        b[2] = self.long.into();
        b[3] = self.gate;
        b[4..8].copy_from_slice(&self.send);
        for (b, c) in b[8..].chunks_mut(2).zip(&self.cells) {
            b.copy_from_slice(&[c.len, c.size]);
        }
        b
    }

    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        let b: &[u8; BYTES] = b.try_into().ok()?;
        let g = Glitch {
            on: b[0] != 0,
            stutter: b[1] != 0,
            long: b[2] != 0,
            gate: b[3],
            send: [b[4], b[5], b[6], b[7]],
            cells: std::array::from_fn(|i| Cell {
                len: b[8 + 2 * i],
                size: b[9 + 2 * i],
            }),
        };
        Some(g.valid())
    }
}

/// The samples a change fades over (0.7 ms): the sound does not click, a drum keeps its attack.
const FADE: usize = 32;
/// The least of a repeat GATE leaves.
const GATE_LEAST: f64 = 0.06;
/// The meter's decay per mixer update.
const METER_DECAY: f64 = 0.92;

/// A step that plays.
#[derive(Debug, Clone, Copy)]
struct Voice {
    /// Which one it is: a line recorded for another does not serve it.
    id: u32,
    start: usize,
    /// Its size in samples.
    len: f64,
    /// How much of a repeat is heard; 1 all of it.
    gate: f64,
    stutter: bool,
    /// The samples since it started, at the block's start.
    pos: usize,
}

impl Voice {
    /// Where repeat `k` starts.
    fn repeat(&self, k: usize) -> usize {
        (k as f64 * self.len).round() as usize
    }

    /// The samples a line records: the first repeat and what fades out after it.
    fn needs(&self) -> usize {
        self.len.ceil() as usize + FADE + 2
    }

    /// How open the gate is `t` samples into a repeat of `len`.
    fn open(&self, t: usize, len: usize) -> f64 {
        if self.gate >= 1.0 {
            return 1.0;
        }
        let end = (self.gate * len as f64).max(FADE as f64);
        ((end - t as f64) / FADE as f64).clamp(0.0, 1.0)
    }
}

/// One signal's memory: the start of the step that plays.
#[derive(Debug, Clone, Default)]
struct Line {
    buf: Vec<f32>,
    /// The samples recorded, and of which step.
    n: usize,
    id: u32,
}

impl Line {
    /// Block `x` by step `v`, or as it is when the line did not hear the step from its start.
    fn play(&self, v: &Voice, x: &Block) -> Block {
        if !self.has(v) {
            return *x;
        }
        std::array::from_fn(|j| {
            let p = v.pos + j;
            let mut k = (p as f64 / v.len) as usize;
            if v.repeat(k) > p {
                k -= 1;
            } else if v.repeat(k + 1) <= p {
                k += 1;
            }
            let (from, to) = (v.repeat(k), v.repeat(k + 1));
            let t = p - from;
            let open = v.open(t, to - from);
            // (what this block brings is not in the line yet)
            let at = |i: usize| match i.checked_sub(v.pos) {
                Some(i) => x[i] as f64,
                None => self.buf[i] as f64,
            };
            if k == 0 {
                return (x[j] as f64 * open) as f32;
            }
            let now = if v.stutter { x[j] as f64 } else { at(t) };
            if t >= FADE {
                return (now * open) as f32;
            }
            // from where the repeat before it ended
            let w = (t as f64 + 0.5) / FADE as f64;
            let last = if v.gate < 1.0 {
                0.0
            } else if v.stutter {
                x[j] as f64
            } else {
                at(from - v.repeat(k - 1) + t)
            };
            (now * open * w + last * (1.0 - w)) as f32
        })
    }

    /// Whether the line heard step `v` from its start to this block.
    fn has(&self, v: &Voice) -> bool {
        v.pos == 0 || (self.id == v.id && self.n == v.pos.min(v.needs()))
    }

    /// Records block `x` of step `v`.
    fn record(&mut self, v: &Voice, x: &Block) {
        if !self.has(v) {
            return;
        }
        let needs = v.needs();
        if v.pos == 0 {
            (self.n, self.id) = (0, v.id);
            if self.buf.len() < needs {
                self.buf.resize(needs.next_power_of_two(), 0.0);
            }
        }
        let n = (needs - self.n).min(BLOCK);
        self.buf[self.n..self.n + n].copy_from_slice(&x[..n]);
        self.n += n;
    }
}

/// What the steps do in a block: the step that plays, and the one that ended as it began.
#[derive(Debug, Clone, Copy, Default)]
pub struct Now {
    voice: Option<Voice>,
    /// Fades out over the block's first [`FADE`] samples (`Some(None)`: the sound as it is).
    before: Option<Option<Voice>>,
}

impl Now {
    /// Whether the sound is as it is in all of the block.
    pub fn passes(&self) -> bool {
        self.voice.is_none() && self.before.is_none()
    }
}

/// The steps' clock.
#[derive(Debug, Clone)]
pub struct Clock {
    voice: Option<Voice>,
    /// The sixteenth of the last block, while the song played.
    last: Option<usize>,
    ids: u32,
    random: u32,
}

impl Default for Clock {
    fn default() -> Self {
        Clock {
            voice: None,
            last: None,
            ids: 0,
            random: 0x2F6E_2B1D,
        }
    }
}

impl Clock {
    /// The next block: `tick` the song's (shuffled) tick while it plays and a slot holds the
    /// effect, `tempo` in BPM * 1000.
    pub fn block(&mut self, g: &Glitch, tick: Option<i32>, tempo: u32) -> Now {
        if let Some(v) = &mut self.voice {
            v.pos += BLOCK;
        }
        let tick = tick.filter(|&t| g.on && t >= 0);
        let at = tick.map(|t| t as usize / TICKS % g.steps());
        let new = at != self.last;
        self.last = at;
        let start = at.and_then(|at| g.step_at(at));
        let next = match (start, self.voice) {
            (None, _) => None,
            // it goes on (its size, the gate and the mode follow the panel at its next start)
            (Some(s), Some(v)) if v.start == s && !(new && at == Some(s)) => {
                return Now {
                    voice: self.voice,
                    before: None,
                };
            }
            (Some(s), _) if new => Some(self.voice_of(g, s, tempo)),
            // a step made under the playing sixteenth waits for the next
            _ => None,
        };
        let before = (self.voice.is_some()).then_some(self.voice);
        self.voice = next;
        Now {
            voice: next,
            before,
        }
    }

    fn voice_of(&mut self, g: &Glitch, start: usize, tempo: u32) -> Voice {
        let c = g.cells[start];
        let size = if c.size >= RANDOM {
            // one of those that fit the step
            let fit = (0..RANDOM).filter(|&s| min_len(s) <= c.len);
            let n = fit.clone().count() as u32;
            self.random ^= self.random << 13;
            self.random ^= self.random >> 17;
            self.random ^= self.random << 5;
            fit.clone()
                .nth((self.random % n.max(1)) as usize)
                .unwrap_or(0)
        } else {
            c.size
        };
        let (_, n, d) = SIZES[size as usize];
        // a whole note is 4 beats of 60 * 44100 * 1000 / tempo samples
        let whole = 4.0 * 2_646_000_000.0 / tempo.max(1000) as f64;
        self.ids = self.ids.wrapping_add(1);
        let gate = g.gate.min(127) as f64 / 127.0;
        Voice {
            id: self.ids,
            start,
            len: whole * n as f64 / d as f64,
            gate: if g.gate >= 127 {
                1.0
            } else {
                GATE_LEAST + (1.0 - GATE_LEAST) * gate
            },
            stutter: g.stutter,
            pos: 0,
        }
    }

    /// The sixteenth the panel is at, for a light; the step that plays.
    pub fn playing(&self) -> Option<usize> {
        self.voice.map(|v| v.start)
    }
}

/// The ticks of a sixteenth.
const TICKS: usize = 48;

/// The signals of a channel: its bus, or a split drum machine's sides and four sends.
pub const LINES: usize = 6;

/// A channel's GLTCH.
#[derive(Debug, Clone, Default)]
pub struct Channel {
    lines: [Line; LINES],
    /// Its knob (0..1), where it is; the peak for the meter.
    amount: f64,
    peak: f64,
}

impl Channel {
    /// The amounts of the block's samples, on the way to the knob's `send`; `None` at 0.
    pub fn amounts(&mut self, send: u8) -> Option<[f64; BLOCK]> {
        let to = send.min(127) as f64 / 127.0;
        let from = std::mem::replace(&mut self.amount, to);
        (from != 0.0 || to != 0.0)
            .then(|| std::array::from_fn(|j| from + (to - from) * (j + 1) as f64 / BLOCK as f64))
    }

    /// Signal `line`: what goes in (`x`, a part of `all`), as much as `amounts` says, cut.
    pub fn process(
        &mut self,
        line: usize,
        now: &Now,
        amounts: &[f64; BLOCK],
        x: &Block,
        all: &mut Block,
    ) {
        if now.passes() {
            return;
        }
        let line = &mut self.lines[line];
        let before = now.before.map(|v| v.map_or(*x, |v| line.play(&v, x)));
        let mut y = match &now.voice {
            Some(v) => {
                let y = line.play(v, x);
                line.record(v, x);
                y
            }
            None => *x,
        };
        if let Some(b) = before {
            for (j, (y, b)) in y.iter_mut().zip(b).take(FADE).enumerate() {
                let w = (j as f64 + 0.5) / FADE as f64;
                *y = (*y as f64 * w + b as f64 * (1.0 - w)) as f32;
            }
        }
        for j in 0..BLOCK {
            let a = amounts[j];
            all[j] = (all[j] as f64 + (y[j] as f64 - x[j] as f64) * a) as f32;
            if now.voice.is_some() {
                self.peak = self.peak.max((y[j] as f64 * a).abs());
            }
        }
    }

    /// The peak since the last mixer update, let fall after.
    pub fn peak(&mut self) -> f64 {
        let p = self.peak;
        self.peak *= METER_DECAY;
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEMPO: u32 = 120_000;
    /// A sixteenth at 120 BPM: 5512.5 samples.
    const SIXTEENTH: f64 = 5512.5;

    /// `blocks` blocks of a ramp (each sample its own number) through `g` from the song's start.
    fn run(g: &Glitch, blocks: usize) -> Vec<f32> {
        let mut clock = Clock::default();
        let mut ch = Channel::default();
        let mut out = Vec::new();
        for b in 0..blocks {
            let tick = (b * BLOCK) as f64 / SIXTEENTH * TICKS as f64;
            let now = clock.block(g, Some(tick as i32), TEMPO);
            let x: Block = std::array::from_fn(|j| (b * BLOCK + j) as f32);
            let mut y = x;
            let a = [1.0; BLOCK];
            ch.process(0, &now, &a, &x, &mut y);
            out.extend(y);
        }
        out
    }

    fn with(at: usize, len: u8, size: u8) -> Glitch {
        let mut g = Glitch {
            gate: 127,
            ..Glitch::default()
        };
        g.cells[at] = Cell { len, size };
        g
    }

    #[test]
    fn a_step_is_as_long_as_its_size() {
        let lens: Vec<u8> = (0..13).map(min_len).collect();
        assert_eq!(lens, [1, 1, 1, 1, 1, 1, 2, 2, 4, 3, 8, 6, 1]);
        assert_eq!(fitting(10, 8), 10);
        assert_eq!(fitting(10, 7), 9);
        assert_eq!(fitting(9, 2), 7);
        assert_eq!(fitting(RANDOM, 1), RANDOM);
        let mut g = Glitch::default();
        assert!(g.add(4, 8) && g.cells[4].len == 4);
        assert!(!g.add(6, 0), "taken");
        g.resize(4, 2);
        assert_eq!(g.cells[4].len, 4, "no shorter than 1/4");
        g.resize(4, 40);
        assert_eq!(g.cells[4].len, 12, "to the end of 16 steps");
        g.resize(4, 4);
        assert!(g.add(8, 2));
        g.resize(4, 9);
        assert_eq!(g.cells[4].len, 4, "to the next step");
        // a longer size makes the step longer, where there is room
        g.set_size(8, 10, 1);
        assert_eq!(g.cells[8], Cell { len: 8, size: 10 });
        g.set_size(8, 2, 1);
        assert_eq!(g.cells[8], Cell { len: 1, size: 2 });
        g.set_size(4, 10, 4);
        assert_eq!(g.cells[4], Cell { len: 4, size: 9 });
        // 32 steps: over into the second bar
        g.long = true;
        g.resize(8, 16);
        assert_eq!((g.cells[8].len, g.step_at(23)), (16, Some(8)));
        assert_eq!(g.step_at(24), None);
        assert_eq!(Glitch::from_bytes(&g.to_bytes()), Some(g));
        // what does not fit is put right
        g.cells[10] = Cell { len: 3, size: 1 };
        g.cells[31] = Cell { len: 9, size: 200 };
        let v = g.valid();
        assert_eq!(v.cells[10].len, 0);
        assert_eq!(v.cells[31], Cell { len: 1, size: 12 });
    }

    #[test]
    fn outside_the_steps_the_sound_is_as_it_was() {
        let same: Vec<f32> = (0..BLOCK * 800).map(|i| i as f32).collect();
        assert_eq!(run(&Glitch::default(), 800), same);
        let out = run(&with(2, 1, 2), 800);
        let (a, b) = (2.0 * SIXTEENTH, 3.0 * SIXTEENTH);
        let first = out.iter().zip(&same).position(|(a, b)| a != b).unwrap();
        assert!(first as f64 > a + SIXTEENTH / 2.0 - 1.0, "{first}");
        let last = out.iter().zip(&same).rposition(|(a, b)| a != b).unwrap();
        assert!((last as f64) < b + (2 * BLOCK) as f64, "{last}");
        // switched off: as it was
        let g = Glitch {
            on: false,
            ..with(2, 1, 2)
        };
        assert_eq!(run(&g, 800), same);
    }

    #[test]
    fn the_repeater_repeats_the_start_of_its_step() {
        // the first sixteenth's half, twice; then four sixteenths of 1/16T
        let out = run(&with(0, 1, 2), 200);
        let half = (SIXTEENTH / 2.0).round() as usize;
        for t in [FADE, 500, half - 200] {
            assert_eq!(out[half + t], t as f32);
        }
        let len = SIXTEENTH * 2.0 / 3.0;
        let out = run(&with(0, 4, 5), 340);
        for k in 1..5 {
            let from = (k as f64 * len).round() as usize;
            assert_eq!(out[from + 1000], 1000.0, "repeat {k}");
        }
        // no jump in between: the fade
        let sine = |i: usize| (i as f32 * 0.02).sin();
        let mut clock = Clock::default();
        let mut ch = Channel::default();
        let (mut last, mut most) = (0.0f32, 0.0f32);
        let mut g = with(0, 16, 0);
        for gate in [127, 40] {
            g.gate = gate;
            for b in 0..1300 {
                let tick = (b * BLOCK) as f64 / SIXTEENTH * TICKS as f64;
                let now = clock.block(&g, Some(tick as i32), TEMPO);
                let x: Block = std::array::from_fn(|j| sine(b * BLOCK + j));
                let mut y = x;
                ch.process(0, &now, &[1.0; BLOCK], &x, &mut y);
                for v in y {
                    most = most.max((v - last).abs());
                    last = v;
                }
            }
        }
        assert!(most < 0.1, "{most}");
    }

    #[test]
    fn the_stutter_goes_on_and_the_gate_cuts() {
        let g = Glitch {
            stutter: true,
            gate: 64,
            ..with(0, 4, 4)
        };
        let out = run(&g, 340);
        for k in 0..4 {
            let from = (k as f64 * SIXTEENTH).round() as usize;
            assert_eq!(out[from + 1000], (from + 1000) as f32, "repeat {k}");
            assert_eq!(out[from + 4000], 0.0);
        }
        // all of the gate: the stutter is the sound
        let g = Glitch { gate: 127, ..g };
        let out = run(&g, 340);
        assert!(out.iter().enumerate().all(|(i, &v)| v == i as f32));
        // the repeater's gate
        let g = Glitch {
            stutter: false,
            gate: 64,
            ..g
        };
        let out = run(&g, 340);
        let from = SIXTEENTH.round() as usize;
        assert_eq!((out[from + 1000], out[from + 4000]), (1000.0, 0.0));
    }

    #[test]
    fn the_steps_go_round_in_one_bar_or_two() {
        let starts = |long: bool| {
            let mut g = with(0, 1, 0);
            g.long = long;
            g.cells[17] = Cell { len: 1, size: 0 };
            let mut clock = Clock::default();
            let mut seen = Vec::new();
            for s in 0..64 {
                for _ in 0..3 {
                    clock.block(&g, Some((s * TICKS) as i32), TEMPO);
                }
                if clock.playing().is_some() {
                    seen.push(s);
                }
            }
            seen
        };
        assert_eq!(starts(false), [0, 16, 32, 48]);
        assert_eq!(starts(true), [0, 17, 32, 49]);
        // a step over the whole bar starts again at each
        let g = with(0, 16, 0);
        let mut clock = Clock::default();
        for s in 0..48 {
            let now = clock.block(&g, Some((s * TICKS) as i32), TEMPO);
            assert_eq!(now.voice.unwrap().pos == 0, s % 16 == 0, "{s}");
        }
        // stopped: it ends
        assert!(!clock.block(&g, None, TEMPO).passes());
        assert!(clock.block(&g, None, TEMPO).passes());
    }

    #[test]
    fn random_sizes_fit_their_step() {
        let g = with(0, 3, RANDOM);
        let mut clock = Clock::default();
        let mut seen = std::collections::BTreeSet::new();
        for bar in 0..400 {
            let now = clock.block(&g, Some(bar * 768), TEMPO);
            clock.block(&g, Some(bar * 768 + 400), TEMPO);
            let len = now.voice.unwrap().len;
            assert!(len <= 3.0 * SIXTEENTH);
            seen.insert(len as u64);
        }
        // 1/128 to 1/8T and 1/4T
        assert_eq!(seen.len(), 9);
    }

    #[test]
    fn a_line_that_missed_the_start_passes_the_sound() {
        let g = with(0, 4, 2);
        let mut clock = Clock::default();
        let mut ch = Channel::default();
        for b in 0..100 {
            let now = clock.block(&g, Some((b * BLOCK) as i32 * 48 / 5513), TEMPO);
            if b < 5 {
                continue;
            }
            let x: Block = std::array::from_fn(|j| (b * BLOCK + j) as f32);
            let mut y = x;
            ch.process(0, &now, &[1.0; BLOCK], &x, &mut y);
            assert_eq!(y, x);
        }
    }
}
