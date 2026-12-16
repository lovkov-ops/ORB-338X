//! This fork (not the original): GLTCH, an effect of a slot (two slots can hold one each) that
//! cuts the channels' sound in time with the tempo. It has steps of its own ([`Glitch::cells`]) in
//! up to four bars, as long as 1 to 16 sixteenths, each with a size ([`SIZES`]); it goes round the
//! bars up to the last one a step is in ([`Glitch::steps`]).
//!
//! Each step is a Repeater's or a Stutter's ([`Cell::stutter`]). While a Repeater's step plays,
//! the step's first `size` of the sound plays over and over, if the step's CHANCE lets it play;
//! while a Stutter's plays the sound goes on, switched on and off at each `size`, the step's GATE
//! (25..75%) how much of each repeat is heard. Outside the steps the sound passes as it is, bit for
//! bit.
//!
//! Each channel goes through it as an insert, as much as its knob says, after the DIST and the
//! PCF and before the channel's compressor and EQ, so the sends take the cut sound. A step
//! starts in the block its sixteenth does (shuffled as the patterns are), as the notes do.
//!
//! Its switches and knobs ([`Glitch::settings`]) are controllers a song can move: the mixer has
//! no numbers left, so they are the delay's, [`ctrl`] (no `.rbs` song carries them, an `.rbsx`
//! does). The steps are no controller: [`crate::frame::Engine::glitch_steps`].

use crate::frame::{BLOCK, Block};

/// The sixteenths of four bars, and of one (what the panel shows at once), and the bars.
pub const STEPS: usize = 64;
pub const PAGE: usize = 16;
pub const BARS: usize = STEPS / PAGE;
/// The longest step (sixteenths).
pub const LONGEST: u8 = 16;

/// The sizes' names and lengths as parts of a whole note `(n, d)`, the shortest first (a
/// triplet before its note); the last is another of the others each time its step comes.
pub const SIZES: [(&str, u32, u32); 13] = [
    ("1/128", 1, 128),
    ("1/64", 1, 64),
    ("1/32T", 1, 48),
    ("1/32", 1, 32),
    ("1/16T", 1, 24),
    ("1/16", 1, 16),
    ("1/8T", 1, 12),
    ("1/8", 1, 8),
    ("1/4T", 1, 6),
    ("1/4", 1, 4),
    ("1/2T", 1, 3),
    ("1/2", 1, 2),
    ("RND", 0, 1),
];
/// [`SIZES`]' random one.
pub const RANDOM: u8 = 12;
/// The size a new song's knob is at (1/32).
pub const FIRST_SIZE: u8 = 3;
/// The sizes a Stutter's step can have (the SIZE knob's places on S): 1/64 to 1/8 and RND.
pub const STUTTER_SIZES: [u8; 8] = [1, 2, 3, 4, 5, 6, 7, RANDOM];

/// (this fork) The RANGE switch's nine places: the shortest and the longest of [`SIZES`] a
/// Repeater's random step chooses from (1/128 - 1/8 .. 1/8T - 1/2, the last all of them).
pub const RANGES: [(u8, u8); 9] = [
    (0, 7),
    (1, 7),
    (2, 9),
    (2, 11),
    (4, 9),
    (4, 11),
    (6, 9),
    (6, 11),
    (0, 11),
];
/// A new step's RANGE: all the sizes.
pub const FIRST_RANGE: u8 = 8;

/// The name of RANGE's place `r` ("1/32T-1/4").
pub fn range_name(r: u8) -> String {
    let (lo, hi) = RANGES[usize::from(r.min(FIRST_RANGE))];
    format!("{}-{}", SIZES[lo as usize].0, SIZES[hi as usize].0)
}

/// `size` as a Stutter's step can have it: the nearest of [`STUTTER_SIZES`].
pub fn stutter_size(size: u8) -> u8 {
    match size.min(RANDOM) {
        0 => 1,
        s if s > 7 && s < RANDOM => 7,
        s => s,
    }
}

/// `size` as a step of the kind can have it.
fn kind_size(size: u8, stutter: bool) -> u8 {
    if stutter { stutter_size(size) } else { size }
}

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
/// A GLTCH's controllers: ON and each channel's knob (`SEND + c`); 1 to 3 (CHANCE, 32 and GATE
/// before each step had its own CHANCE and GATE and the bars went by the steps) are no more.
pub const ON: u8 = 0;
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
    if p == ON {
        (value != 0).into()
    } else {
        value.min(127)
    }
}

/// A step: its length in sixteenths (0: none starts here), its size, whether it is a
/// Stutter's (else a Repeater's), its CHANCE, its GATE (a Stutter's) and its RANGE (a
/// Repeater's random one's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub len: u8,
    pub size: u8,
    pub stutter: bool,
    /// How sure the step is to play, 0..=127 (127 always).
    pub chance: u8,
    /// How much of each of a Stutter's repeats is heard, 0..=127 (25%..75%, 64 the half).
    pub gate: u8,
    /// The sizes a Repeater's random step chooses from, a place of [`RANGES`].
    pub range: u8,
}

/// A new step's CHANCE (always) and GATE (half).
pub const FIRST_CHANCE: u8 = 127;
pub const FIRST_GATE: u8 = 64;

impl Default for Cell {
    fn default() -> Self {
        Cell {
            len: 0,
            size: 0,
            stutter: false,
            chance: FIRST_CHANCE,
            gate: FIRST_GATE,
            range: FIRST_RANGE,
        }
    }
}

/// GLTCH's settings. The steps do not overlap, end by the 64th sixteenth and are as long as
/// their size at least ([`Glitch::valid`]); the edits keep that.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Glitch {
    pub on: bool,
    /// Each channel's knob, 0..=127 (all of it goes through).
    pub send: [u8; 4],
    /// The steps, at the sixteenth they start at.
    pub cells: [Cell; STEPS],
}

impl Default for Glitch {
    fn default() -> Self {
        Glitch {
            on: true,
            send: [0; 4],
            cells: [Cell::default(); STEPS],
        }
    }
}

impl Glitch {
    /// The sixteenths it goes round: all of the bars up to the last one a step is in (one with
    /// none).
    pub fn steps(&self) -> usize {
        let cells = self.cells.iter().enumerate().filter(|(_, c)| c.len > 0);
        let end = cells.map(|(s, c)| s + c.len as usize).max().unwrap_or(0);
        (end.div_ceil(PAGE).max(1) * PAGE).min(STEPS)
    }

    /// The step over sixteenth `at`: where it starts.
    pub fn step_at(&self, at: usize) -> Option<usize> {
        let s = (0..=at.min(STEPS - 1))
            .rev()
            .find(|&s| self.cells[s].len > 0)?;
        (at < s + self.cells[s].len as usize).then_some(s)
    }

    /// The sixteenths free from `start` (or taken by the step there), at most [`LONGEST`], to
    /// the next step or the fourth bar's end.
    pub fn room(&self, start: usize) -> u8 {
        let end = STEPS;
        let next = (start + 1..end)
            .find(|&s| self.cells[s].len > 0)
            .unwrap_or(end);
        (next - start).min(LONGEST as usize) as u8
    }

    /// A new step at free sixteenth `at`, of `size` or the nearest shorter one that fits, a
    /// Stutter's or a Repeater's.
    pub fn add(&mut self, at: usize, size: u8, stutter: bool) -> bool {
        if at >= STEPS || self.step_at(at).is_some() {
            return false;
        }
        let size = fitting(kind_size(size, stutter), self.room(at));
        self.cells[at] = Cell {
            len: min_len(size),
            size,
            stutter,
            ..Cell::default()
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
        c.size = fitting(kind_size(size, c.stutter), room);
        c.len = len.min(room).max(min_len(c.size));
    }

    /// The step at `start` a Stutter's or a Repeater's; a Stutter's of the nearest size it can
    /// have.
    pub fn set_stutter(&mut self, start: usize, stutter: bool) {
        let Some(c) = self.cells.get_mut(start).filter(|c| c.len > 0) else {
            return;
        };
        c.stutter = stutter;
        c.size = kind_size(c.size, stutter);
        c.len = c.len.max(min_len(c.size));
    }

    /// These settings without what no panel gives (a file edited by hand).
    pub fn valid(mut self) -> Self {
        self.send = self.send.map(|s| s.min(127));
        let mut free = 0;
        for at in 0..STEPS {
            let c = &mut self.cells[at];
            if c.len == 0 || at < free {
                *c = Cell::default();
                continue;
            }
            let room = (STEPS - at).min(LONGEST as usize) as u8;
            c.size = fitting(kind_size(c.size, c.stutter), room);
            (c.chance, c.gate) = (c.chance.min(127), c.gate.min(127));
            c.range = c.range.min(FIRST_RANGE);
            c.len = c.len.max(min_len(c.size)).min(room);
            free = at + c.len as usize;
        }
        self
    }

    /// The settings by controller ([`ON`]..[`PARAMS`]).
    pub fn settings(&self) -> [u8; PARAMS as usize] {
        let s = &self.send;
        [self.on.into(), 0, 0, 0, s[0], s[1], s[2], s[3]]
    }

    /// The settings of [`Glitch::settings`]' values.
    pub fn set_settings(&mut self, v: &[u8; PARAMS as usize]) {
        let v: [u8; PARAMS as usize] = std::array::from_fn(|p| value_of(p as u8, v[p]));
        self.on = v[ON as usize] != 0;
        self.send.copy_from_slice(&v[4..]);
    }
}

/// The samples a change fades over (0.7 ms): the sound does not click, a drum keeps its attack.
const FADE: usize = 32;
/// What of a Stutter's repeat GATE leaves at its ends.
const GATE_LEAST: f64 = 0.25;
const GATE_MOST: f64 = 0.75;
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
            (Some(s), _) if new => self.voice_of(g, s, tempo),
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

    /// The clock's next random number.
    fn random(&mut self) -> u32 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 17;
        self.random ^= self.random << 5;
        self.random
    }

    /// The step at `start` as it plays, or `None` when its CHANCE lets the sound pass this
    /// time.
    fn voice_of(&mut self, g: &Glitch, start: usize, tempo: u32) -> Option<Voice> {
        let c = g.cells[start];
        if c.chance < 127 && self.random() % 127 >= u32::from(c.chance) {
            return None;
        }
        let size = if c.size >= RANDOM {
            // one of those that fit the step (of a Stutter's, one of its; of a Repeater's,
            // one of its RANGE, or when none of those fits, any)
            let (lo, hi) = RANGES[usize::from(c.range.min(FIRST_RANGE))];
            let fits = |s: u8| min_len(s) <= c.len && (!c.stutter || stutter_size(s) == s);
            let ranged = (0..RANDOM).any(|s| fits(s) && (lo..=hi).contains(&s));
            let fit = (0..RANDOM)
                .filter(move |&s| fits(s) && (c.stutter || !ranged || (lo..=hi).contains(&s)));
            let n = fit.clone().count() as u32;
            let r = self.random();
            fit.clone().nth((r % n.max(1)) as usize).unwrap_or(0)
        } else {
            c.size
        };
        let (_, n, d) = SIZES[size as usize];
        // a whole note is 4 beats of 60 * 44100 * 1000 / tempo samples
        let whole = 4.0 * 2_646_000_000.0 / tempo.max(1000) as f64;
        self.ids = self.ids.wrapping_add(1);
        let gate = c.gate.min(127) as f64 / 127.0;
        Some(Voice {
            id: self.ids,
            start,
            len: whole * n as f64 / d as f64,
            // (a Repeater's step repeats all of its start)
            gate: if c.stutter {
                GATE_LEAST + (GATE_MOST - GATE_LEAST) * gate
            } else {
                1.0
            },
            stutter: c.stutter,
            pos: 0,
        })
    }

    /// The step that plays: where it starts.
    pub fn playing(&self) -> Option<usize> {
        self.voice.map(|v| v.start)
    }

    /// The sixteenth the last block was at, while the song plays (the panel's locator).
    pub fn at(&self) -> Option<usize> {
        self.last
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

    /// A Repeater's step.
    fn with(at: usize, len: u8, size: u8) -> Glitch {
        let mut g = Glitch::default();
        g.cells[at] = cell(len, size);
        g
    }

    fn cell(len: u8, size: u8) -> Cell {
        Cell {
            len,
            size,
            ..Cell::default()
        }
    }

    /// `g` with its step at 0 of CHANCE `chance` and GATE `gate`.
    fn step_of(g: &Glitch, chance: u8, gate: u8) -> Glitch {
        let mut g = *g;
        (g.cells[0].chance, g.cells[0].gate) = (chance, gate);
        g
    }

    #[test]
    fn a_step_is_as_long_as_its_size() {
        let lens: Vec<u8> = (0..13).map(min_len).collect();
        assert_eq!(lens, [1, 1, 1, 1, 1, 1, 2, 2, 3, 4, 6, 8, 1]);
        let names: Vec<&str> = SIZES.iter().map(|s| s.0).collect();
        assert_eq!(names[..5], ["1/128", "1/64", "1/32T", "1/32", "1/16T"]);
        assert_eq!(SIZES[FIRST_SIZE as usize].0, "1/32");
        assert_eq!(fitting(11, 8), 11);
        assert_eq!(fitting(11, 7), 10);
        assert_eq!(fitting(9, 2), 7);
        assert_eq!(fitting(RANDOM, 1), RANDOM);
        let mut g = Glitch::default();
        assert!(g.add(4, 9, false) && g.cells[4].len == 4 && !g.cells[4].stutter);
        assert!(!g.add(6, 0, false), "taken");
        g.resize(4, 2);
        assert_eq!(g.cells[4].len, 4, "no shorter than 1/4");
        g.resize(4, 40);
        assert_eq!(g.cells[4].len, 16, "16 at the most");
        g.resize(4, 4);
        assert!(g.add(8, 3, false));
        g.resize(4, 9);
        assert_eq!(g.cells[4].len, 4, "to the next step");
        // a longer size makes the step longer, where there is room
        g.set_size(8, 11, 1);
        assert_eq!(g.cells[8], cell(8, 11));
        g.set_size(8, 3, 1);
        assert_eq!(g.cells[8], cell(1, 3));
        g.set_size(4, 11, 4);
        assert_eq!((g.cells[4].len, g.cells[4].size), (4, 9));
        // over into the second bar, and to the fourth's end
        g.resize(8, 16);
        assert_eq!((g.cells[8].len, g.step_at(23)), (16, Some(8)));
        assert_eq!(g.step_at(24), None);
        assert!(g.add(60, 11, false) && g.cells[60] == cell(4, 9));
        assert!(!g.add(64, 0, false));
        g.remove(60);
        // what does not fit is put right
        g.cells[10] = cell(3, 1);
        g.cells[63] = cell(9, 200);
        let v = g.valid();
        assert_eq!(v.cells[10].len, 0);
        assert_eq!(v.cells[63], cell(1, 12));
    }

    #[test]
    fn outside_the_steps_the_sound_is_as_it_was() {
        let same: Vec<f32> = (0..BLOCK * 800).map(|i| i as f32).collect();
        assert_eq!(run(&Glitch::default(), 800), same);
        let out = run(&with(2, 1, 3), 800);
        let (a, b) = (2.0 * SIXTEENTH, 3.0 * SIXTEENTH);
        let first = out.iter().zip(&same).position(|(a, b)| a != b).unwrap();
        assert!(first as f64 > a + SIXTEENTH / 2.0 - 1.0, "{first}");
        let last = out.iter().zip(&same).rposition(|(a, b)| a != b).unwrap();
        assert!((last as f64) < b + (2 * BLOCK) as f64, "{last}");
        // switched off: as it was
        let g = Glitch {
            on: false,
            ..with(2, 1, 3)
        };
        assert_eq!(run(&g, 800), same);
    }

    #[test]
    fn the_repeater_repeats_the_start_of_its_step() {
        // the first sixteenth's half, twice; then four sixteenths of 1/16T
        let out = run(&with(0, 1, 3), 200);
        let half = (SIXTEENTH / 2.0).round() as usize;
        for t in [FADE, 500, half - 200] {
            assert_eq!(out[half + t], t as f32);
        }
        let len = SIXTEENTH * 2.0 / 3.0;
        let out = run(&with(0, 4, 4), 340);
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
        for stutter in [false, true] {
            g.cells[0].stutter = stutter;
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
        // a new song's GATE: half of each repeat
        let mut g = with(0, 4, 5);
        g.cells[0].stutter = true;
        assert_eq!(g.cells[0].gate, 64);
        let out = run(&g, 340);
        for k in 0..4 {
            let from = (k as f64 * SIXTEENTH).round() as usize;
            assert_eq!(out[from + 1000], (from + 1000) as f32, "repeat {k}");
            assert_eq!(out[from + 2600], (from + 2600) as f32, "repeat {k}");
            assert_eq!(out[from + 2900], 0.0);
        }
        // GATE's ends: a quarter, three quarters
        for (gate, open, shut) in [(0, 1300, 1400), (127, 4000, 4200)] {
            let out = run(&step_of(&g, 127, gate), 340);
            let from = SIXTEENTH.round() as usize;
            assert_eq!(out[from + open], (from + open) as f32, "{gate}");
            assert_eq!(out[from + shut], 0.0, "{gate}");
        }
        // a Repeater's step has no gate: all of each repeat
        g.cells[0].stutter = false;
        let out = run(&step_of(&g, 127, 0), 340);
        let from = SIXTEENTH.round() as usize;
        assert_eq!((out[from + 1000], out[from + 4000]), (1000.0, 4000.0));
    }

    #[test]
    fn chance_lets_a_step_play_or_not() {
        let same: Vec<f32> = (0..BLOCK * 1400).map(|i| i as f32).collect();
        // none: the sound as it is, a Stutter's step's too (this fork: each kind has CHANCE)
        let mut g = step_of(&with(0, 1, 3), 0, 64);
        assert_eq!(run(&g, 1400), same);
        g.cells[0].stutter = true;
        assert_eq!(run(&g, 1400), same);
        g.cells[0].chance = 127;
        assert_ne!(run(&g, 1400), same);
        // half: some bars it plays, some not
        let g = step_of(&with(0, 1, 3), 64, 64);
        let mut clock = Clock::default();
        let plays: Vec<bool> = (0..200)
            .map(|bar| {
                clock.block(&g, Some(bar * 768 + 400), TEMPO);
                let now = clock.block(&g, Some(bar * 768 + 768), TEMPO);
                now.voice.is_some()
            })
            .collect();
        let n = plays.iter().filter(|&&p| p).count();
        assert!((70..130).contains(&n), "{n}");
        // and all of them at the most
        let g = step_of(&g, 127, 64);
        let mut clock = Clock::default();
        for bar in 0..50 {
            clock.block(&g, Some(bar * 768 + 400), TEMPO);
            assert!(
                clock
                    .block(&g, Some(bar * 768 + 768), TEMPO)
                    .voice
                    .is_some()
            );
        }
    }

    #[test]
    fn each_step_its_own_chance() {
        // a step that always plays, one that never does
        let mut g = with(0, 1, 3);
        g.cells[8] = Cell {
            chance: 0,
            ..cell(1, 3)
        };
        let mut clock = Clock::default();
        for bar in 0..20 {
            let at = |s: i32| Some(bar * 768 + s * 48);
            let first = clock.block(&g, at(0), TEMPO);
            clock.block(&g, at(4), TEMPO);
            let second = clock.block(&g, at(8), TEMPO);
            clock.block(&g, at(12), TEMPO);
            assert!(first.voice.is_some() && second.voice.is_none(), "bar {bar}");
        }
        // what no panel gives is put right
        g.cells[8].gate = 200;
        assert_eq!(g.valid().cells[8].gate, 127);
    }

    #[test]
    fn the_steps_go_round_the_bars_up_to_the_last_one_with_a_step() {
        let starts = |cells: &[(usize, u8)]| {
            let mut g = Glitch::default();
            for &(at, len) in cells {
                g.cells[at] = cell(len, 0);
            }
            let mut clock = Clock::default();
            let mut seen = Vec::new();
            for s in 0..96 {
                for _ in 0..3 {
                    clock.block(&g, Some((s * TICKS) as i32), TEMPO);
                }
                assert_eq!(clock.at(), Some(s % g.steps()), "the locator");
                if clock.playing().is_some_and(|p| p == s % g.steps()) {
                    seen.push(s);
                }
            }
            (g.steps(), seen)
        };
        assert_eq!(starts(&[]), (16, vec![]));
        assert_eq!(starts(&[(0, 1)]).1, [0, 16, 32, 48, 64, 80]);
        assert_eq!(starts(&[(0, 1), (17, 1)]).1, [0, 17, 32, 49, 64, 81]);
        // a step in the third bar: three; one that goes on into it, too
        assert_eq!(starts(&[(0, 1), (40, 1)]), (48, vec![0, 40, 48, 88]));
        assert_eq!(starts(&[(30, 4)]).0, 48);
        assert_eq!(starts(&[(60, 4)]).0, 64);
        assert_eq!(starts(&[(12, 4)]).0, 16);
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
        // 1/128 to 1/8 and 1/4T
        assert_eq!(seen.len(), 9);
    }

    /// A Repeater's random step chooses from its RANGE (of those that fit; none: from all).
    #[test]
    fn random_sizes_of_the_range() {
        let len = |s: u8| {
            let (_, n, d) = SIZES[s as usize];
            (4.0 * 4.0 * SIXTEENTH * n as f64 / d as f64) as u64
        };
        let seen = |len_: u8, range: u8, stutter: bool| {
            let mut g = with(0, len_, RANDOM);
            (g.cells[0].range, g.cells[0].stutter) = (range, stutter);
            let mut clock = Clock::default();
            let mut seen = std::collections::BTreeSet::new();
            for bar in 0..600 {
                let now = clock.block(&g, Some(bar * 768), TEMPO);
                clock.block(&g, Some(bar * 768 + 400), TEMPO);
                seen.insert(now.voice.unwrap().len as u64);
            }
            seen
        };
        // 1/16T - 1/2 in eight sixteenths: 1/16T to 1/2
        assert_eq!(seen(8, 5, false), (4..=11).map(len).collect());
        // 1/8T - 1/4 in two: 1/8T and 1/8
        assert_eq!(seen(2, 6, false), (6..=7).map(len).collect());
        // 1/8T - 1/2 in one sixteenth: none fits, all that do
        assert_eq!(seen(1, 7, false), (0..=5).map(len).collect());
        // the full range, and a Stutter's, which has no RANGE
        assert_eq!(seen(16, FIRST_RANGE, false), (0..=11).map(len).collect());
        assert_eq!(seen(16, 6, true), (1..=7).map(len).collect());
        assert_eq!(range_name(0), "1/128-1/8");
        assert_eq!(range_name(3), "1/32T-1/2");
    }

    #[test]
    fn a_stutters_random_sizes_are_its() {
        let mut g = with(0, 3, RANDOM);
        g.cells[0].stutter = true;
        let mut clock = Clock::default();
        let mut seen = std::collections::BTreeSet::new();
        for bar in 0..400 {
            let now = clock.block(&g, Some(bar * 768), TEMPO);
            clock.block(&g, Some(bar * 768 + 400), TEMPO);
            seen.insert(now.voice.unwrap().len as u64);
        }
        // 1/64 to 1/8: no 1/128, no 1/4T
        let len = |s: usize| (4.0 * 4.0 * SIXTEENTH * SIZES[s].1 as f64 / SIZES[s].2 as f64) as u64;
        assert_eq!(seen, (1..=7).map(len).collect());
    }

    #[test]
    fn a_stutters_step_has_a_stutters_size() {
        let names = |v: &[u8]| v.iter().map(|&s| SIZES[s as usize].0).collect::<Vec<_>>();
        assert_eq!(
            names(&STUTTER_SIZES),
            [
                "1/64", "1/32T", "1/32", "1/16T", "1/16", "1/8T", "1/8", "RND"
            ]
        );
        let all: Vec<u8> = (0..=RANDOM).map(stutter_size).collect();
        assert_eq!(all, [1, 1, 2, 3, 4, 5, 6, 7, 7, 7, 7, 7, 12]);
        // a new one, a size set, the kind switched, a file's
        let mut g = Glitch::default();
        assert!(g.add(0, 0, true) && g.add(4, 9, true) && g.add(8, 11, false));
        assert_eq!(
            (g.cells[0].size, g.cells[4].size, g.cells[8].size),
            (1, 7, 11)
        );
        g.set_size(0, 10, 1);
        g.set_stutter(8, true);
        assert_eq!((g.cells[0].size, g.cells[8].size), (7, 7));
        assert_eq!(g.cells[8].len, 8);
        g.set_stutter(8, false);
        assert_eq!(g.cells[8].size, 7);
        g.cells[8] = Cell {
            len: 8,
            size: 0,
            stutter: true,
            ..Cell::default()
        };
        assert_eq!(g.valid().cells[8].size, 1);
    }

    #[test]
    fn a_line_that_missed_the_start_passes_the_sound() {
        let g = with(0, 4, 3);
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
