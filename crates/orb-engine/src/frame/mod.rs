//! The engine frame: the 64-frame block loop, the mixer, the int16 output conversion
//! (`docs/initial_investigation.md` sections 3 and 4) and, in [`export`], the export driver.
//!
//! The DLL's song object (ctor `sub_10011350`) renders through `sub_100139E0` (one
//! `SafeSoundCallback` worth of frames, the leftover buffer and the int16 conversion), which calls
//! the mixer block `sub_10013444` once per 64 frames; every 16 blocks that block runs the mixer
//! update `sub_10012C14`. [`Engine`] is that song object: [`Engine::render`] is `sub_100139E0`,
//! [`Frame::block`] is `sub_10013444`, [`Frame::mixer_update`] is `sub_10012C14`.
//!
//! The channel devices, the insert effects and the send effect plug in through the traits
//! [`ChannelDevice`], [`InsertEffect`] and [`SendEffect`], which share the slots the sequencer
//! and the song messages call, [`SongDevice`]; [`Silent`], [`Bypass`] and [`IdleSend`] are the
//! placeholders until their tasks implement them. The mixer device is [`MixerDevice`], and the
//! sequencer ([`crate::seq::Sequencer`]) runs at the start of every block.
//!
//! Every computation follows the crate's numerics rules: f64 arithmetic in the original's operand
//! order, an f32 rounding at every `fstp dword`/`fst dword`, no FMA.

pub mod edit;
pub mod export;
pub mod voices;

#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::process::ProcessState;
use crate::samples::{Retired, SampleSet};
use crate::seq::Sequencer;
use crate::song;
use crate::tables::Tables;

/// Frames per block.
pub const BLOCK: usize = 64;
/// One block of one mono bus.
pub type Block = [f32; BLOCK];
/// The denormal guard every bus is filled with before it accumulates (`0x358637BD`, the
/// immediate at 0x10013471 and 0x10013AD3).
pub const GUARD: f32 = f32::from_bits(0x3586_37BD);
/// The most frames one [`Engine::render`] call renders (`cmp eax, 4000h` at 0x100139ED).
pub const MAX_FRAMES: usize = 0x4000;
/// The mixer runs its update when `counter & 15 == 0` (0x10013453).
pub const UPDATE_PERIOD: u32 = 16;
/// The block counter's constructor value (0x1001145A).
pub const COUNTER_INIT: u32 = 10;

// The constants of the mixer block, update and conversion, decoded from their bytes.
/// `dbl_10151F48`: the smoothing's "keep" factor.
const KEEP: f64 = f64::from_bits(0x3FED_C28F_5C28_F5C3); // 0.93
/// `dbl_10151F50`: the smoothing's "take" factor.
const TAKE: f64 = f64::from_bits(0x3FB1_EB85_1EB8_51EC); // 0.07
/// `dbl_10151F58`: 1/32, the per-pair ramp step factor.
const RAMP: f64 = f64::from_bits(0x3FA0_0000_0000_0000);
/// `dbl_10151F70`: the int16 scale.
const SCALE: f64 = 32768.0;
/// `flt_10151F78`, `flt_10151F7C`: the int16 clamp.
const CLAMP_HI: f32 = f32::from_bits(0x46FF_FE00); // 32767.0
const CLAMP_LO: f32 = f32::from_bits(0xC700_0000); // -32768.0
/// `flt_10151F30`, `flt_10151F44`: the 1e-6 the update adds to every target.
const OFFSET: f32 = GUARD;
/// `dbl_10151F20`: the Vintage send's factor.
const VINTAGE_SEND: f64 = 0.5;
/// `dbl_10151F28`: 1e-6 as an f32 widened to f64 (`0x3EB0C6F7A0000000`).
const VINTAGE_OFFSET: f64 = f64::from_bits(0x3EB0_C6F7_A000_0000);
/// `flt_10151F34`: the meters' full scale.
const METER_FULL: f32 = 1.0;
/// `flt_10151F38`: the meters' decay per update.
const METER_DECAY: f32 = f32::from_bits(0x3F6B_851F); // 0.92
/// `flt_10151F3C`: the meter byte scale.
const METER_SCALE: f32 = 127.0;
/// `flt_10151F40`: the master gain factor.
const MASTER_SCALE: f32 = 2.0;
/// The meter index step per block (`add eax, 17h` at 0x10013481).
const METER_STEP: u16 = 23;

/// What every device and effect may read while it renders a block.
pub struct BlockContext<'a> {
    pub tables: &'a Tables,
    /// The song's meter sample index (`song+0xA0`), already advanced for this block; the
    /// devices' and effects' peak meters read their bus at this index (e.g. the delay,
    /// `sub_10003AD0(this)+160` in 0x1000F940).
    pub meter_index: usize,
    /// The song's tempo, BPM*1000 (`sub_1001FCF0`), which the delay's update reads.
    pub tempo: u32,
    /// The tick of the song's position (`sub_1001F870`), already advanced by this block's
    /// sequencer step; the PCF's pattern step follows it (0x10016756).
    pub tick: i32,
    /// The dword at an insert's entry `esp - 0x1C` when it is called ([`Frame::stack_word`]):
    /// the inserts are called from the same `esp` as the channel's audio slot (0x10013580,
    /// 0x100135C3), so it is what the PCF's uninitialised slot `var_1C` holds
    /// ([`crate::pcf::Pcf::quotient`]). `None` outside a channel's inserts, or where it is not
    /// known.
    pub stack_word: Option<i32>,
}

/// A block aborted by a CPU exception in the original: the PCF's division by a zero pattern
/// length (0x10016811). `SafeSoundCallback` (0x1001AE40) runs the render inside a C++
/// `try` with a `catch (...)` (FuncInfo 0x10152AD8, handler 0x1001B055), which catches the
/// divide error (the all-zero references of `pcf_*_wave127` show it); it resumes at 0x1001B03D,
/// past both the render and the zero fill of the buffer, so the call returns with the int16
/// buffer as the caller left it and with the song's state as far as the block got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// The PCF's step `q % len` (`idiv` at 0x10016811) with a pattern length of 0: the 17
    /// waves 55, 111 and 113..127 read one past the 55 patterns ([`crate::pcf::pattern`]).
    PcfZeroLength { wave: u8 },
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Fault::PcfZeroLength { wave } => write!(
                f,
                "the PCF's wave {wave} has pattern length 0 and divides by zero (0x10016811)"
            ),
        }
    }
}

/// The faults of an [`Engine`]'s render calls: the first one and how many calls faulted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FaultRecord {
    /// The first fault.
    pub first: Fault,
    /// The block it ended, counted from 0 over every block the engine started
    /// ([`Frame::blocks`]).
    pub block: u64,
    /// The render calls that faulted (each left its int16 buffer unwritten).
    pub calls: u64,
}

/// A msg-37 batch the DLL refused (`sub_10021010`: more events than free nodes in the pool,
/// reply `['K', 22]`). The exe then throws `XOutOfMemory` (0x436E95, 1.x 0x430305), sends no
/// further batch and no msg 32, shows the alert "There is not enough memory for opening the
/// Song." and opens no song window (`docs/song_load.md` section 5.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoadRefused {
    /// The batch's track.
    pub track: u8,
    /// The header's `first`: the track's events before the batch.
    pub first: u32,
    /// The batch's event count (`last - first`).
    pub count: u32,
    /// The pool's free nodes it was checked against.
    pub free: u32,
}

impl LoadRefused {
    /// The exe's alert text (sub_40B575, alert id 0x1DCF592A).
    pub const ALERT: &'static str = "There is not enough memory for opening the Song.";
}

impl std::fmt::Display for LoadRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "There is not enough memory for opening the Song (the engine refused {} events of \
             track {} after its first {}: {} nodes free of {})",
            self.count,
            self.track,
            self.first,
            self.free,
            crate::seq::POOL_NODES
        )
    }
}

impl std::error::Error for LoadRefused {}

/// The device vtable slots that the sequencer ([`crate::seq`]) and the song messages call
/// (`CDevice`, vtable 0x10032DB4; the 303 0x10033FD4, the 808 0x10034154, the 909 0x10034294).
///
/// **Timing.** Every call arrives between two blocks: the sequencer runs at the start of a block,
/// after the mixer update and before any device renders (0x1001346A), and song messages are
/// applied at the start of a `SafeSoundCallback` call. A step, a note and a parameter change
/// therefore take effect at sample 0 of the next block the device renders; the original has no
/// sub-block positions. Within one block the sequencer makes every set-param call (track order,
/// then list order) before any step call (song order).
///
/// Slots 1..3 are no-ops (`retn` at 0x10010380, 0x1001BF40, 0x10012C00) for the mixer, the delay
/// and the inserts; only the 303s, the 808 and the 909 override them.
///
/// `Send`, so that a whole [`Engine`] can be built on one thread and rendered on another (the
/// real-time player builds a song on the UI thread and renders it in the audio callback).
pub trait SongDevice: Send {
    /// Slot 1: the clock reached a new tick (0x1001F464): `tick` is `trunc(pos)`, `shuffled` its
    /// shuffled tick ([`crate::seq::shuffled`]), `tempo` the song's BPM*1000. Called in every
    /// block whose tick passed the last one, playing, in either mode; the 303's step function
    /// uses `shuffled` when the pattern's shuffle flag is set (0x100253D0).
    fn step(&mut self, _tick: i32, _shuffled: i32, _tempo: i32) {}
    /// Slot 2: the position moved to `tick` (locate, the loop wrap, pattern mode). `now` is
    /// `trunc(pos)` of the song's position at the call (`sub_1001F870`), which the 303's slot 2
    /// reads instead of its argument (0x100255E9); it differs from `tick` at the loop wrap and
    /// when pattern mode is entered.
    fn relocate(&mut self, _tick: i32, _now: i32) {}
    /// Slot 3: play started (0x1001F7E4); `now` is `trunc(pos)` (the 303 reads it, 0x100255B9).
    fn start(&mut self, _now: i32) {}
    /// Slot 4: stop (`sub_10021840`, only when the song was playing).
    fn stop(&mut self) {}
    /// Slot 5: msg 33's reset (0x100141D2).
    fn reset(&mut self) {}
    /// Slot 6: note-off and silence (song switch, `sub_10013D40`). The delay's slot 6
    /// (0x100100E0) clears the process-global delay buffer only.
    fn silence(&mut self) {}
    /// Slot 9: the song mode changed (`sub_10013FB0`).
    fn set_song_mode(&mut self, _on: bool) {}
    /// Slot 10 with the device's data `sub` (song msg 41): the parameter and pattern block of
    /// `song::Song::device_payload`. `song_mode` is the global byte 0 (`sub_1001FCB0`), which
    /// decides whether the block also goes live (`docs/song_load.md` section 4).
    fn data(&mut self, _payload: &[u8], _song_mode: bool) {}
    /// Slot 11: set controller `ctrl` (a track event, the chase).
    fn set_param(&mut self, _ctrl: u8, _value: u8) {}
    /// Slot 10 with the device's `{ctrl, v}` sub, the panel's knobs and switches
    /// ([`Engine::device_param`], `docs/song_load.md` section 4.10): for every controller slot 11
    /// accepts, the same store. The 303, 808 and 909 override it for their one extra byte.
    fn param_message(&mut self, ctrl: u8, value: u8) {
        self.set_param(ctrl, value);
    }
    /// Not a slot: the song's sound-model byte (`song+0x16D`, msg 36 byte 21) changed. The 303
    /// reads the byte at note-on, note-off and in its audio (`sub_10013DA0()+0x15`).
    fn set_sound_model(&mut self, _vintage: bool) {}
    /// Not a slot (this fork): the song plays the 303s' "Analog 303" sound
    /// ([`crate::analog303`]) instead of the sound-model byte's.
    fn set_analog(&mut self, _on: bool) {}
    /// Not a slot (this fork): the "Analog 303" sound is the "Analog 303 Opti", with a click.
    fn set_opti(&mut self, _on: bool) {}
    /// Slots 7 and 8, called once on every device by the song ctor (0x10011941, 0x10011985,
    /// slot 8 with tick 0) with the device's own track: the 303's set the track's quantisation
    /// and insert its initial events.
    fn init_track(&mut self, _track: &mut crate::seq::TrackMut) {}
    /// Not a slot: the live parameter block, the bytes the audio reads and the panel polls
    /// (controllers by number, plus the bytes the device writes itself: the 303's, 808's and
    /// 909's last step at 9, 29 and 30, the delay's meter at 5). Empty for a placeholder; the
    /// mixer's live set is [`MixerDevice::live`].
    fn live(&self) -> &[u8] {
        &[]
    }
    /// Not a slot (this fork): the live value of a controller this fork adds to a device (the
    /// 303's sub-oscillator, [`crate::tb303::SUB`]); `None` for every other controller.
    fn fork_param(&self, _ctrl: u8) -> Option<u8> {
        None
    }
    /// Not a slot (this fork): such a controller's pattern-mode copy, the value a save keeps
    /// (as [`SongDevice::pattern_params`] for the original's).
    fn fork_pattern_param(&self, _ctrl: u8) -> Option<u8> {
        None
    }
    /// Not a slot (this fork): sets such a controller's live value and its pattern-mode copy
    /// (a song's value as it is opened).
    fn fork_set(&mut self, _ctrl: u8, _value: u8) {}
    /// Not a slot: the pattern-mode copy of the parameter block (the 303's, 808's and 909's
    /// `+0x30`, the delay's `+0x3A`, the distortion's and the compressor's `+0x3D`, the PCF's
    /// `+0x40`), indexed as [`SongDevice::live`]. Empty for a placeholder.
    fn pattern_params(&self) -> &[u8] {
        &[]
    }
    /// Not a slot: the parameter block the device's whole-block query replies with, which the
    /// exe's save writes into the song file (303 31 at 0x10025751, 808 48 at 0x10028321, 909 65
    /// at 0x1002B951, delay 83 at 0x1000FC66, distortion 91 at 0x10010E7C, PCF 113 at
    /// 0x10016D80, compressor 101 at 0x1000F0FD; `docs/song_load.md` section 4.10): in pattern
    /// mode the query first copies the live block into the pattern copy, so it is the live
    /// block; in song mode it is the pattern copy as it is.
    fn saved_block(&self, song_mode: bool) -> &[u8] {
        if song_mode {
            self.pattern_params()
        } else {
            self.live()
        }
    }
}

/// A mixer channel's sound source: TB-303 #1, #2, TR-808 or TR-909.
pub trait ChannelDevice: SongDevice {
    /// Vtable slot 14 (0x10013580): render one block into `bus`, overwriting all of it.
    fn process(&mut self, bus: &mut Block, ctx: &BlockContext);
    /// Not a slot: the pattern the device plays (the 303's `+0xC94`, the 808's `+0x18D0`, the
    /// 909's `+0x18D3`), latched from controller 1 at a bar line. `None` for a placeholder.
    fn playing_pattern(&self) -> Option<u8> {
        None
    }
    /// Not a slot: the 32 patterns as the data block holds them (the 303's `+0x3C`, the 808's
    /// `+0x50`, the 909's `+0x51`), which the panel's pattern messages write
    /// ([`edit::PatternShape`]). `None` for a placeholder.
    fn patterns_mut(&mut self) -> Option<&mut [u8]> {
        None
    }
    /// Not a slot (this fork, [`crate::step_own`]): what a drum machine's steps have of their
    /// own. `None` for the 303s and the placeholders.
    fn step_own_mut(&mut self) -> Option<&mut crate::step_own::StepOwn> {
        None
    }
    /// Not a slot (this fork, [`crate::step_fx`]): the effects lamps of a 303's steps. `None`
    /// for the drum machines and the placeholders.
    fn step_fx_mut(&mut self) -> Option<&mut crate::step_fx::StepFx> {
        None
    }
    /// Not a slot (this fork, [`crate::step_fx`]): the effects lamps of the step a 303 plays;
    /// 0 (all on) for every other device.
    fn fx_off(&self) -> u8 {
        0
    }
    /// Not a slot (this fork): a drum machine's voices' values ([`crate::step_own`]), each with
    /// its sound, as [`ChannelDevice::process_voices`] gives them: every one through `f`.
    fn voices_own(&mut self, _f: &mut dyn FnMut(usize, &mut u16)) {}
    /// Not a slot: the dword slot 14 leaves at its entry `esp - 0x1C` in every block, whatever
    /// the device's state (the return address of its last call, which is made from
    /// `esp0 - 0x18`), or `None` when the audio slot does not write that stack address: the
    /// 303s' 0x10023F10 (locals at most at `esp0 - 0x64`, calls from `esp0 - 0x1AC`, the vintage
    /// 0x100248C4 called from `esp0 - 0x1B0`; task-072). [`Frame::stack_word`] takes it.
    fn stack_word(&self) -> Option<i32> {
        None
    }
    /// Not a slot: the drum machine's part of song msg 19, the mod change (`sub_10028290` for
    /// the 808, `sub_1002B8C0` for the 909): slot 6, then the sample table (`+0x18D8`,
    /// `+0x18DC`) becomes `samples`. The old table and the samples the voices held go into
    /// `retired`. The 303s and the placeholders have no table and do nothing.
    fn set_samples(&mut self, _samples: &Arc<SampleSet>, _retired: &mut Retired) {}
    /// Not a slot (this fork, [`voices`]): render one block voice by voice, calling `out` with
    /// the panel's instrument index (1 BD .. 11), what the voice's last hit had of its own
    /// ([`crate::step_own`]) and the voice's own block, in slot 14's order. `false` (nothing
    /// rendered) for a device that cannot: the 303s, the placeholders.
    fn process_voices(&mut self, _out: &mut dyn FnMut(usize, u16, &Block)) -> bool {
        false
    }
    /// Not a slot (this fork, [`crate::sidechain`]): whether the drum machine's BD was triggered
    /// since the last call (heard or not: a silent BD still counts); the call clears it.
    /// `false` for the 303s and the placeholders.
    fn take_bd_hit(&mut self) -> bool {
        false
    }
}

/// An insert effect: the distortion, the PCF or the compressor.
pub trait InsertEffect: SongDevice {
    /// Slot 15 (0x100135C3): process a channel bus in place.
    fn process(&mut self, bus: &mut Block, ctx: &BlockContext);
    /// Slot 14 (0x100138AC): process the master in place (only the compressor sits there).
    fn process_stereo(&mut self, _l: &mut Block, _r: &mut Block, _ctx: &BlockContext) {}
    /// Slot 16 (0x100130B2): the parameter update, run by every mixer update.
    fn update(&mut self, _ctx: &BlockContext) {}
    /// Not a slot: the fault of the last [`InsertEffect::process`], if it faulted; reading it
    /// clears it. Only the PCF faults.
    fn faulted(&mut self) -> Option<Fault> {
        None
    }
    /// Not a slot: the dword the last [`InsertEffect::process`] left at its entry `esp - 0x1C`
    /// ([`Frame::stack_word`]), `prev` when it did not write there.
    fn stack_word(&self, prev: Option<i32>) -> Option<i32> {
        prev
    }
    /// Not a slot (this fork, [`voices::RightInserts`]): a copy of the effect with its state,
    /// `None` for one that cannot be copied (a placeholder).
    fn fork_clone(&self) -> Option<Box<dyn InsertEffect>> {
        None
    }
}

/// The send effect (the delay).
pub trait SendEffect: SongDevice {
    /// Slot 14 (0x10013865): read the send bus, add into the master and refill the send bus with
    /// [`GUARD`] (the delay does that in both its enabled and disabled paths, 0x1000F940).
    fn process(&mut self, send: &mut Block, l: &mut Block, r: &mut Block, ctx: &BlockContext);
    /// Not a slot: the dword the last [`SendEffect::process`] left at the channel slots'
    /// `esp - 0x1C` ([`Frame::stack_word`]), `prev` when it did not write there; `out_end` is
    /// [`Frame::out_end`].
    fn stack_word(&self, _out_end: Option<i32>, prev: Option<i32>) -> Option<i32> {
        prev
    }
    /// Not a slot (this fork): the delay's TAPE on or off ([`crate::tape`]); others: nothing.
    fn set_tape(&mut self, _on: bool) {}
}

/// The song's devices, in the roles the mixer gives them.
pub struct Devices {
    /// Device 0, the mixer device (`CMixerDevice`, vtable 0x10033214), whose parameters the mixer
    /// update reads.
    pub mixer: MixerDevice,
    /// Channel c's source: 0 TB-303 #1, 1 TB-303 #2, 2 TR-808, 3 TR-909 (`song+0x1C8` list,
    /// filled by `sub_10014064` in the ctor's order).
    pub channels: [Box<dyn ChannelDevice>; 4],
    pub dist: Box<dyn InsertEffect>,
    pub pcf: Box<dyn InsertEffect>,
    pub comp: Box<dyn InsertEffect>,
    pub delay: Box<dyn SendEffect>,
    /// The process globals the devices share (the drum counters); a caller may preset them
    /// before an export ([`ProcessState::set_drum_counters`]).
    pub process: ProcessState,
}

impl Devices {
    /// Placeholders everywhere: silent sources, bypassing inserts, an idle send.
    pub fn placeholders() -> Self {
        Devices {
            mixer: MixerDevice::default(),
            channels: std::array::from_fn(|_| Box::new(Silent) as Box<dyn ChannelDevice>),
            dist: Box::new(Bypass),
            pcf: Box::new(Bypass),
            comp: Box::new(Bypass),
            delay: Box::new(IdleSend),
            process: ProcessState::new(),
        }
    }

    /// The engine's devices: the two TB-303s ([`crate::tb303::Tb303`]), the distortion
    /// ([`crate::dist::Distortion`]), the PCF ([`crate::pcf::Pcf`]), the compressor
    /// ([`crate::comp::Compressor`]), the delay ([`crate::delay::Delay`]) and, given the drum
    /// samples, the TR-808 ([`crate::tr808::Tr808`]) and the TR-909 ([`crate::tr909::Tr909`]);
    /// without samples silent drum machines (exact for a song whose drum machines play no
    /// step).
    pub fn implemented(samples: Option<Arc<SampleSet>>) -> Self {
        Self::implemented_with(samples, ProcessState::new())
    }

    /// [`Devices::implemented`] sharing the process globals `process` (the drum counters and
    /// the delay line) with the songs already built on it: in the original every song of the
    /// process shares the DLL's globals ([`crate::process`]).
    pub fn implemented_with(samples: Option<Arc<SampleSet>>, process: ProcessState) -> Self {
        let mut d = Self::placeholders();
        d.process = process;
        d.channels[0] = Box::new(crate::tb303::Tb303::new());
        d.channels[1] = Box::new(crate::tb303::Tb303::new());
        d.dist = Box::new(crate::dist::Distortion::new());
        d.pcf = Box::new(crate::pcf::Pcf::new());
        d.comp = Box::new(crate::comp::Compressor::new());
        d.delay = Box::new(crate::delay::Delay::new(d.process.clone()));
        if let Some(s) = samples {
            d.channels[2] = Box::new(crate::tr808::Tr808::new(s.clone(), d.process.clone()));
            d.channels[3] = Box::new(crate::tr909::Tr909::new(s, d.process.clone()));
        }
        d
    }

    /// The device with id `d` (`sub_10011E60`, `sub_10012B40`: the device list searched by id).
    pub fn device_mut(&mut self, d: song::Device) -> &mut dyn SongDevice {
        use song::Device as D;
        match d {
            D::Mixer => &mut self.mixer,
            D::Tb303_1 => &mut *self.channels[0],
            D::Tb303_2 => &mut *self.channels[1],
            D::Tr808 => &mut *self.channels[2],
            D::Tr909 => &mut *self.channels[3],
            D::Delay => &mut *self.delay,
            D::Distortion => &mut *self.dist,
            D::Pcf => &mut *self.pcf,
            D::Compressor => &mut *self.comp,
        }
    }

    /// Calls `f` on every device in the song's device order (`song+0x18C`, `song+0x1C4`
    /// entries, filled in the ctor's order: mixer, 303, 303, 808, 909, delay, dist, PCF, comp),
    /// which every loop over the devices uses.
    pub fn for_each(&mut self, mut f: impl FnMut(&mut dyn SongDevice)) {
        f(&mut self.mixer);
        for d in &mut self.channels {
            f(&mut **d);
        }
        f(&mut *self.delay);
        f(&mut *self.dist);
        f(&mut *self.pcf);
        f(&mut *self.comp);
    }

    /// Slot 4 on every device.
    pub fn stop_all(&mut self) {
        self.for_each(|d| d.stop());
    }

    /// Slot 5 on every device (msg 33, 0x100141BA..0x100141E5).
    pub fn reset_all(&mut self) {
        self.for_each(|d| d.reset());
    }

    /// Slot 6 on every device (`sub_10013D40`).
    pub fn silence_all(&mut self) {
        self.for_each(|d| d.silence());
    }
}

/// A placeholder source that outputs zeros: what an idle TR-808 or TR-909 outputs (their audio
/// slots 0x100280B0 and 0x1002B6F0 zero the bus, and a voice that is not active adds nothing:
/// the tests of its byte `+8` at 0x1001E4D7, 0x1001E707, 0x1001E9A7; task-023).
pub struct Silent;
impl SongDevice for Silent {}
impl ChannelDevice for Silent {
    fn process(&mut self, bus: &mut Block, _ctx: &BlockContext) {
        bus.fill(0.0);
    }
}

/// A placeholder insert that leaves the signal alone.
pub struct Bypass;
impl SongDevice for Bypass {}
impl InsertEffect for Bypass {
    fn process(&mut self, _bus: &mut Block, _ctx: &BlockContext) {}
}

/// A placeholder send effect that only refills the send bus, as the delay does
/// (0x1000F940; the disabled delay adds nothing to the master).
pub struct IdleSend;
impl SongDevice for IdleSend {}
impl SendEffect for IdleSend {
    fn process(&mut self, send: &mut Block, _l: &mut Block, _r: &mut Block, _ctx: &BlockContext) {
        send.fill(GUARD);
    }
}

/// One mixer channel's parameters (the mixer device's channel block, `sub_10015D10`: mixer
/// `+0x40 + 6c`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelParams {
    pub enabled: u8,
    pub level: u8,
    pub pan: u8,
    pub send: u8,
    pub dist: u8,
}

impl Default for ChannelParams {
    /// The mixer device ctor's values (`sub_10019D50`): enabled, level 100, centered, no send,
    /// no distortion.
    fn default() -> Self {
        ChannelParams {
            enabled: 1,
            level: 100,
            pan: 64,
            send: 0,
            dist: 0,
        }
    }
}

/// The mixer device's parameters, which the mixer update reads (`sub_10015D30`: mixer `+0x30`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MixerParams {
    pub master: u8,
    /// 0 off, 1 the master, 2..5 channel 0..3.
    pub comp_id: u8,
    /// 0 off, 1..4 channel 0..3.
    pub pcf_id: u8,
    pub channels: [ChannelParams; 4],
    /// This fork: the master's limiter, on (non-zero) or off ([`LIMIT`]), and its AMT
    /// ([`LIMIT_AMT`]); no song file of the original carries them.
    pub limit: u8,
    pub limit_amt: u8,
    /// This fork: how much of each channel's DIST, PCF and COMP is heard when the insert is on
    /// (`wet[c][k]`, k 0 DIST, 1 PCF, 2 COMP; [`WET`]): 127 only the effect (the original's
    /// insert), less the channel's sound mixed with it; no song file of the original carries
    /// them.
    pub wet: [[u8; 3]; 4],
    /// This fork: the PCF (`more[c][0]`) and the compressor (`[1]`) also on channel c, besides
    /// the channel `pcf_id` and `comp_id` choose ([`MORE`]): non-zero on. Such a channel runs
    /// its own copy of the insert ([`voices::InsertCopy`]), with the song's insert's settings.
    pub more: [[u8; 2]; 4],
    /// This fork: the effect each of the four effects slots holds ([`SLOT`], [`FX_DELAY`]..),
    /// top to bottom; a channel's inserts run in their slots' order.
    pub slots: [u8; 4],
    /// This fork: the second delay's controllers (ON, STEPS, MODE, FEEDBACK, PAN, as the
    /// delay's 0..4; [`DELAY_B`]), heard when two slots hold the delay.
    pub delay_b: [u8; 5],
    /// This fork: each channel's send into the second delay ([`SEND_B`]).
    pub send_b: [u8; 4],
    /// This fork: how much of the second DIST, PCF and COMP each channel hears (`wet_b[c][k]`,
    /// k as [`MixerParams::wet`]; [`WET_B`]): 0 off (not run), 127 only the effect. Heard when
    /// two slots hold the effect.
    pub wet_b: [[u8; 3]; 4],
    /// This fork: the second DIST's, PCF's and COMP's controllers ([`DIST_B`], [`PCF_B`],
    /// [`COMP_B`]), as the song's insert's first ones (without its meter bytes).
    pub dist_b: [u8; 3],
    pub pcf_b: [u8; 7],
    pub comp_b: [u8; 3],
    /// This fork: each channel's EQ (`eq[c][band]`, band 0 LO, 1 MID, 2 HI; [`EQ`]),
    /// [`crate::eq::NEUTRAL`] 0 dB.
    pub eq: [[u8; 3]; 4],
    /// This fork: the kind of the DIST (`dist_kind[0]`) and of the second DIST (`[1]`),
    /// [`crate::dist_kinds::CLASSIC`] the original's ([`DIST_KIND`]).
    pub dist_kind: [u8; 2],
    /// This fork: the chorus's, the flanger's and the phaser's controllers (`mods[k][inst]`, k
    /// [`crate::modfx::CHO`].., inst 0 the first, 1 the second; [`MOD`]).
    pub mods: [[[u8; crate::modfx::PARAMS]; 2]; 3],
    /// This fork: each channel's send into them (`mod_send[c][k][inst]`, [`MOD_SEND`]).
    pub mod_send: [[[u8; 2]; 3]; 4],
    /// This fork: the reverb's controllers (`rvrb[inst]`, inst 0 the first, 1 the second;
    /// [`RVRB`]) and each channel's send into it (`rvrb_send[c][inst]`, [`RVRB_SEND`]).
    pub rvrb: [[u8; crate::reverb::PARAMS]; 2],
    pub rvrb_send: [[u8; 2]; 4],
    /// This fork: the pitch shifter's controllers ([`SHIFT`], [`crate::shift::ON`]..) and each
    /// channel's send into it ([`SHIFT_SEND`]).
    pub shift: [u8; crate::shift::PARAMS],
    pub shift_send: [u8; 4],
    /// This fork: the TAPE of the delay (`tape[0]`) and of the second delay (`[1]`), non-zero
    /// on ([`TAPE`], [`crate::tape`]).
    pub tape: [u8; 2],
    /// This fork: the OTT of the COMP (`ott[0]`) and of the second COMP (`[1]`), non-zero on
    /// ([`OTT`], [`crate::ott`]).
    pub ott: [u8; 2],
    /// This fork: each channel's compressor (`ccomp[c][p]`, p [`CCOMP_ON`]..; [`CCOMP`]).
    pub ccomp: [[u8; 4]; 4],
    /// This fork: the channels' sidechain (`sc[c][p]`, c 0 the first 303 .. 3 the 909,
    /// p [`SC_AMOUNT`], [`SC_SOURCE`]; [`SC`], [`crate::sidechain`]).
    pub sc: [[u8; 2]; 4],
    /// This fork: the channels' MUTE and SOLO lamps, non-zero lit ([`MUTE`], [`SOLO`]): setting
    /// one sets the channels' enables ([`ChannelParams::enabled`]).
    pub mute: [u8; 4],
    pub solo: [u8; 4],
    /// This fork: the panel's LFOs' knobs (`lfo[k][p]`: synth k's knob p's RATE and AMOUNT;
    /// [`LFO`]). The panel reads them; nothing is heard of them here.
    pub lfo: [[[u8; 2]; 5]; 2],
}

/// This fork: the mixer's controller of channel c's insert k wet amount (0..=127, see
/// [`MixerParams::wet`]): `WET + 3c + k`, c 0..3, k 0 DIST, 1 PCF, 2 COMP.
pub const WET: u8 = 66;
/// The wet amount that is the original's insert (only the effect is heard).
pub const WET_FULL: u8 = 127;
/// This fork: the mixer's controller of the PCF (k 0) or the compressor (k 1) also on channel
/// c ([`MixerParams::more`]): `MORE + 2c + k`, 0 off, else on.
pub const MORE: u8 = WET + 12;
/// This fork: the mixer's controller of the effect in effects slot s (0..4, top to bottom):
/// `SLOT + s`, the effect [`FX_RVRB`]..[`FX_COMP`].
pub const SLOT: u8 = MORE + 8;
/// This fork: the effects a slot may hold (the panel's menu order).
pub const FX_RVRB: u8 = 0;
pub const FX_DELAY: u8 = 1;
pub const FX_DIST: u8 = 2;
pub const FX_PCF: u8 = 3;
pub const FX_CHO: u8 = 4;
pub const FX_FLA: u8 = 5;
pub const FX_PHA: u8 = 6;
pub const FX_COMP: u8 = 7;
/// This fork: the pitch shifter, in one slot at most (the first that holds it is heard).
pub const FX_SHIFT: u8 = 8;
/// This fork: GLTCH ([`crate::glitch`]), in two slots at most, each its own: its settings and the
/// channels' knobs are the delay's controllers ([`crate::glitch::ctrl`]), its steps
/// [`Frame::glitch`]'s.
pub const FX_GLITCH: u8 = 9;
/// This fork: the mixer's controllers of the second delay (the lower of two slots that hold
/// the delay): `DELAY_B + p`, p the delay's controller 0..4 ([`crate::delay::ENABLED`]..).
pub const DELAY_B: u8 = SLOT + 4;
/// This fork: the mixer's controller of channel c's send into the second delay, `SEND_B + c`.
pub const SEND_B: u8 = DELAY_B + 5;
/// This fork: the mixer's controller of channel c's second insert k wet amount
/// ([`MixerParams::wet_b`]): `WET_B + 3c + k`.
pub const WET_B: u8 = SEND_B + 4;
/// This fork: the mixer's controllers of the second DIST (`DIST_B + p`, p the distortion's
/// controller 0..3), the second PCF (`PCF_B + p`, 0..7) and the second COMP (`COMP_B + p`,
/// 0..3).
pub const DIST_B: u8 = WET_B + 12;
pub const PCF_B: u8 = DIST_B + 3;
pub const COMP_B: u8 = PCF_B + 7;
/// The second inserts' controllers at first: the song's inserts' ctor values.
const DIST_B_DEFAULTS: [u8; 3] = [1, 70, 0];
const PCF_B_DEFAULTS: [u8; 7] = [1, 70, 64, 40, 24, 90, 1];
const COMP_B_DEFAULTS: [u8; 3] = [1, 70, 64];
/// This fork: the mixer's controller of channel c's EQ band (0 LO, 1 MID, 2 HI,
/// [`MixerParams::eq`]): `EQ + 3c + band`. (Above 127: no song file of the original has a
/// mixer controller there.)
pub const EQ: u8 = COMP_B + 3;
/// This fork: the mixer's controller of the DIST's kind (`DIST_KIND`) and of the second DIST's
/// (`DIST_KIND + 1`), 0..[`crate::dist_kinds::KINDS`] ([`MixerParams::dist_kind`]).
pub const DIST_KIND: u8 = EQ + 12;
/// This fork: the mixer's controllers of the chorus, the flanger and the phaser:
/// `MOD + 7 * (2k + inst) + p`, k 0 CHO, 1 FLA, 2 PHA, inst 0 the first, 1 the second, p the
/// effect's controller ([`crate::modfx::ON`]..).
pub const MOD: u8 = DIST_KIND + 2;
/// This fork: the mixer's controller of channel c's send into them, `MOD_SEND + 6c + 2k + inst`.
pub const MOD_SEND: u8 = MOD + 42;
/// This fork: the mixer's controllers of the reverb, `RVRB + 5 * inst + p` (p the reverb's
/// controller, [`crate::reverb::ON`]..), and of channel c's send into it,
/// `RVRB_SEND + 2c + inst`.
pub const RVRB: u8 = MOD_SEND + 24;
pub const RVRB_SEND: u8 = RVRB + 10;
/// This fork: the mixer's controllers of the delays' TAPE, `TAPE + inst`, and of the COMPs'
/// OTT, `OTT + inst` (inst 0 the first, 1 the second; [`MixerParams::tape`],
/// [`MixerParams::ott`]).
pub const TAPE: u8 = RVRB_SEND + 8;
pub const OTT: u8 = TAPE + 2;
/// This fork: each channel's own compressor, the COMP face of its MIX section (no effects slot
/// holds the compressor): `CCOMP + 4c + p`, p [`CCOMP_ON`], [`CCOMP_AMOUNT`] (the RATIO knob),
/// [`CCOMP_THRES`], [`CCOMP_OTT`] ([`MixerParams::ccomp`]). The channel the song's compressor
/// is on (`comp_id`) hears the song's insert, with its settings (the original's); another
/// channel whose ON is set hears its own copy, with these settings.
pub const CCOMP: u8 = OTT + 2;
pub const CCOMP_ON: usize = 0;
pub const CCOMP_AMOUNT: usize = 1;
pub const CCOMP_THRES: usize = 2;
pub const CCOMP_OTT: usize = 3;
/// A channel's compressor at first: off, the song's compressor's ctor values, OTT off.
pub const CCOMP_DEFAULTS: [u8; 4] = [0, 70, 64, 0];
/// This fork: the channels' sidechain, the SC knob and the 808 / 909 lamp of their COMP
/// faces: `SC + 2c + p`, c 0 the first 303, 1 the second, 2 the 808, 3 the 909, p
/// [`SC_AMOUNT`] (0 off ..= 127), [`SC_SOURCE`] (0 the 808's BD, 1 the 909's; a drum machine's
/// channel dips to the other one's BD whatever it says, [`sc_source`]; [`MixerParams::sc`],
/// [`crate::sidechain`]).
pub const SC: u8 = CCOMP + 16;
pub const SC_AMOUNT: usize = 0;
pub const SC_SOURCE: usize = 1;
/// One past this fork's last mixer controller of the run from [`WET`].
pub const FORK_END: u8 = SC + 8;
/// This fork: the mixer's controllers of the pitch shifter, `SHIFT + p` (p
/// [`crate::shift::ON`]..; the last six controller numbers), and of channel c's send into it,
/// `SHIFT_SEND + c` (the four between [`LFO_END`] and [`LIMIT`]).
pub const SHIFT: u8 = FORK_END;
pub const SHIFT_SEND: u8 = LFO_END;

/// The BD channel `c`'s sidechain dips to (0 the 808's, 1 the 909's): a 303's the one its
/// lamp says (`source`), the 808's the 909's and the 909's the 808's.
pub fn sc_source(c: usize, source: u8) -> usize {
    match c {
        2 => 1,
        3 => 0,
        _ => source.min(1) as usize,
    }
}
/// The slots at first: the delay, the distortion, the PCF and the reverb (the original's
/// fourth, the compressor, is each channel's own now, [`CCOMP`]).
pub const DEFAULT_SLOTS: [u8; 4] = [FX_DELAY, FX_DIST, FX_PCF, FX_RVRB];

/// This fork: the mixer's controllers of what else a song's automation moves, between the
/// original's and [`LIMIT`]: the panel's LFOs' knobs, `LFO + 10k + 2p + w` (synth k's knob p's
/// RATE, w 0, or AMOUNT, 1), channel c's MUTE and SOLO lamp (`MUTE + c`, `SOLO + c`), the
/// master's fader (the original has no controller for it), the tempo ([`tempo_of`]) and the
/// shuffle (both the transport's, [`crate::seq::Sequencer::set`]).
pub const LFO: u8 = 29;
pub const MUTE: u8 = LFO + 20;
pub const SOLO: u8 = MUTE + 4;
pub const MASTER: u8 = SOLO + 4;
pub const TEMPO: u8 = MASTER + 1;
pub const SHUFFLE: u8 = TEMPO + 1;
/// One past the last of these.
pub const LFO_END: u8 = SHUFFLE + 1;
/// The LFOs' knobs at first: RATE and AMOUNT.
pub const LFO_DEFAULTS: [u8; 2] = [64, 0];

/// This fork: the tempos (in BPM) a song's automation has.
pub const TEMPO_MIN: u8 = 20;
pub const TEMPO_MAX: u8 = 254;

/// The tempo (BPM * 1000) of [`TEMPO`]'s value, and the value of a tempo.
pub fn tempo_of(value: u8) -> u32 {
    value.clamp(TEMPO_MIN, TEMPO_MAX) as u32 * 1000
}

pub fn tempo_value(tempo: u32) -> u8 {
    (tempo / 1000).clamp(TEMPO_MIN as u32, TEMPO_MAX as u32) as u8
}

/// This fork: whether `ctrl` is one of this fork's mixer controllers ([`LFO`].., [`LIMIT`],
/// [`LIMIT_AMT`], [`WET`].., [`MORE`]..).
pub fn is_fork_mixer(ctrl: u8) -> bool {
    matches!(ctrl, LIMIT | LIMIT_AMT)
        || (LFO..LFO_END).contains(&ctrl)
        || (WET..FORK_END).contains(&ctrl)
        || (SHIFT_SEND..SHIFT_SEND + 4).contains(&ctrl)
        || ctrl >= SHIFT
}

impl MixerParams {
    /// This fork's controller `ctrl` ([`is_fork_mixer`]).
    pub fn fork(&self, ctrl: u8) -> Option<u8> {
        match ctrl {
            LIMIT => Some(self.limit),
            LIMIT_AMT => Some(self.limit_amt),
            MASTER => Some(self.master),
            TEMPO | SHUFFLE => None,
            _ if ctrl >= SHIFT && is_fork_mixer(ctrl) => Some(self.shift[(ctrl - SHIFT) as usize]),
            _ if (SHIFT_SEND..SHIFT_SEND + 4).contains(&ctrl) => {
                Some(self.shift_send[(ctrl - SHIFT_SEND) as usize])
            }
            _ if (SOLO..MASTER).contains(&ctrl) => Some(self.solo[(ctrl - SOLO) as usize]),
            _ if (MUTE..SOLO).contains(&ctrl) => Some(self.mute[(ctrl - MUTE) as usize]),
            _ if (LFO..MUTE).contains(&ctrl) => {
                let x = (ctrl - LFO) as usize;
                Some(self.lfo[x / 10][x % 10 / 2][x % 2])
            }
            _ if ctrl >= SC && is_fork_mixer(ctrl) => {
                let x = (ctrl - SC) as usize;
                Some(self.sc[x / 2][x % 2])
            }
            _ if ctrl >= CCOMP && is_fork_mixer(ctrl) => {
                let x = (ctrl - CCOMP) as usize;
                Some(self.ccomp[x / 4][x % 4])
            }
            _ if ctrl >= OTT && is_fork_mixer(ctrl) => Some(self.ott[(ctrl - OTT) as usize]),
            _ if ctrl >= TAPE && is_fork_mixer(ctrl) => Some(self.tape[(ctrl - TAPE) as usize]),
            _ if ctrl >= RVRB_SEND && is_fork_mixer(ctrl) => {
                let x = (ctrl - RVRB_SEND) as usize;
                Some(self.rvrb_send[x / 2][x % 2])
            }
            _ if ctrl >= RVRB && is_fork_mixer(ctrl) => {
                let x = (ctrl - RVRB) as usize;
                Some(self.rvrb[x / 5][x % 5])
            }
            _ if ctrl >= MOD_SEND && is_fork_mixer(ctrl) => {
                let x = (ctrl - MOD_SEND) as usize;
                Some(self.mod_send[x / 6][x % 6 / 2][x % 2])
            }
            _ if ctrl >= MOD && is_fork_mixer(ctrl) => {
                let x = (ctrl - MOD) as usize;
                Some(self.mods[x / 14][x % 14 / 7][x % 7])
            }
            _ if ctrl >= DIST_KIND && is_fork_mixer(ctrl) => {
                Some(self.dist_kind[(ctrl - DIST_KIND) as usize])
            }
            _ if ctrl >= EQ && is_fork_mixer(ctrl) => {
                let x = (ctrl - EQ) as usize;
                Some(self.eq[x / 3][x % 3])
            }
            _ if ctrl >= WET_B && is_fork_mixer(ctrl) => Some(*self.b_ctrl(ctrl)),
            _ if ctrl >= SEND_B && is_fork_mixer(ctrl) => {
                Some(self.send_b[(ctrl - SEND_B) as usize])
            }
            _ if ctrl >= DELAY_B && is_fork_mixer(ctrl) => {
                Some(self.delay_b[(ctrl - DELAY_B) as usize])
            }
            _ if ctrl >= SLOT && is_fork_mixer(ctrl) => Some(self.slots[(ctrl - SLOT) as usize]),
            _ if ctrl >= MORE && is_fork_mixer(ctrl) => {
                let x = (ctrl - MORE) as usize;
                Some(self.more[x / 2][x % 2])
            }
            _ if is_fork_mixer(ctrl) => {
                let x = (ctrl - WET) as usize;
                Some(self.wet[x / 3][x % 3])
            }
            _ => None,
        }
    }

    /// Sets this fork's controller `ctrl` ([`is_fork_mixer`]); others: nothing.
    fn set_fork(&mut self, ctrl: u8, value: u8) {
        match ctrl {
            LIMIT => self.limit = value,
            LIMIT_AMT => self.limit_amt = value.min(127),
            MASTER => self.master = value.min(127),
            TEMPO | SHUFFLE => {}
            _ if ctrl >= SHIFT && is_fork_mixer(ctrl) => {
                self.shift[(ctrl - SHIFT) as usize] = value.min(127);
            }
            _ if (SHIFT_SEND..SHIFT_SEND + 4).contains(&ctrl) => {
                self.shift_send[(ctrl - SHIFT_SEND) as usize] = value.min(127);
            }
            _ if (SOLO..MASTER).contains(&ctrl) => {
                self.solo[(ctrl - SOLO) as usize] = value;
                self.enable_channels();
            }
            _ if (MUTE..SOLO).contains(&ctrl) => {
                self.mute[(ctrl - MUTE) as usize] = value;
                self.enable_channels();
            }
            _ if (LFO..MUTE).contains(&ctrl) => {
                let x = (ctrl - LFO) as usize;
                self.lfo[x / 10][x % 10 / 2][x % 2] = value.min(127);
            }
            _ if ctrl >= SC && is_fork_mixer(ctrl) => {
                let x = (ctrl - SC) as usize;
                let max = if x % 2 == SC_AMOUNT { 127 } else { 1 };
                self.sc[x / 2][x % 2] = value.min(max);
            }
            _ if ctrl >= CCOMP && is_fork_mixer(ctrl) => {
                let x = (ctrl - CCOMP) as usize;
                let knob = matches!(x % 4, CCOMP_AMOUNT | CCOMP_THRES);
                self.ccomp[x / 4][x % 4] = if knob { value.min(127) } else { value };
            }
            _ if ctrl >= OTT && is_fork_mixer(ctrl) => self.ott[(ctrl - OTT) as usize] = value,
            _ if ctrl >= TAPE && is_fork_mixer(ctrl) => self.tape[(ctrl - TAPE) as usize] = value,
            _ if ctrl >= RVRB_SEND && is_fork_mixer(ctrl) => {
                let x = (ctrl - RVRB_SEND) as usize;
                self.rvrb_send[x / 2][x % 2] = value.min(127);
            }
            _ if ctrl >= RVRB && is_fork_mixer(ctrl) => {
                let x = (ctrl - RVRB) as usize;
                self.rvrb[x / 5][x % 5] = value.min(127);
            }
            _ if ctrl >= MOD_SEND && is_fork_mixer(ctrl) => {
                let x = (ctrl - MOD_SEND) as usize;
                self.mod_send[x / 6][x % 6 / 2][x % 2] = value.min(127);
            }
            _ if ctrl >= MOD && is_fork_mixer(ctrl) => {
                let x = (ctrl - MOD) as usize;
                self.mods[x / 14][x % 14 / 7][x % 7] = value.min(127);
            }
            _ if ctrl >= DIST_KIND && is_fork_mixer(ctrl) => {
                self.dist_kind[(ctrl - DIST_KIND) as usize] =
                    value.min(crate::dist_kinds::KINDS - 1);
            }
            _ if ctrl >= EQ && is_fork_mixer(ctrl) => {
                let x = (ctrl - EQ) as usize;
                self.eq[x / 3][x % 3] = value.min(127);
            }
            _ if ctrl >= WET_B && is_fork_mixer(ctrl) => {
                let v = if ctrl < DIST_B {
                    value.min(WET_FULL)
                } else {
                    value
                };
                *self.b_ctrl_mut(ctrl) = v;
            }
            _ if ctrl >= SEND_B && is_fork_mixer(ctrl) => {
                self.send_b[(ctrl - SEND_B) as usize] = value
            }
            _ if ctrl >= DELAY_B && is_fork_mixer(ctrl) => {
                self.delay_b[(ctrl - DELAY_B) as usize] = value;
            }
            _ if ctrl >= SLOT && is_fork_mixer(ctrl) => {
                // the compressor is no slot's (each channel's own, [`CCOMP`]): the reverb
                let v = value.min(FX_GLITCH);
                self.slots[(ctrl - SLOT) as usize] = if v == FX_COMP { FX_RVRB } else { v };
            }
            _ if ctrl >= MORE && is_fork_mixer(ctrl) => {
                let x = (ctrl - MORE) as usize;
                self.more[x / 2][x % 2] = value;
            }
            _ if is_fork_mixer(ctrl) => {
                let x = (ctrl - WET) as usize;
                self.wet[x / 3][x % 3] = value.min(WET_FULL);
            }
            _ => {}
        }
    }

    /// This fork: the channels' enables as SOLO and MUTE make them (the panel's
    /// `apply_channels`): a soloed channel plays, muted or not; while any channel is soloed the
    /// others are off; else a channel plays unless muted.
    fn enable_channels(&mut self) {
        let any = self.solo.iter().any(|&s| s != 0);
        for (c, ch) in self.channels.iter_mut().enumerate() {
            let on = self.solo[c] != 0 || (!any && self.mute[c] == 0);
            ch.enabled = u8::from(on);
        }
    }

    /// This fork: the MUTE lamps of a song of the original, which has only the enables: lit
    /// where a channel does not play.
    fn mutes_of(channels: &[ChannelParams; 4]) -> [u8; 4] {
        channels.map(|c| u8::from(c.enabled == 0))
    }

    /// What the mixer has no controller for in the original, live in both modes: the master,
    /// the channels' enables, and (this fork) the SOLO and MUTE lamps that make these.
    fn take_live(&mut self, from: &MixerParams) {
        self.master = from.master;
        for c in 0..4 {
            self.channels[c].enabled = from.channels[c].enabled;
        }
        self.mute = from.mute;
        self.solo = from.solo;
    }

    /// This fork's controllers taken from `from` (a block of the original does not carry them;
    /// SOLO and MUTE are the enables').
    fn keep_fork(&mut self, from: &MixerParams) {
        self.limit = from.limit;
        self.limit_amt = from.limit_amt;
        self.wet = from.wet;
        self.more = from.more;
        self.slots = from.slots;
        self.delay_b = from.delay_b;
        self.send_b = from.send_b;
        self.wet_b = from.wet_b;
        self.dist_b = from.dist_b;
        self.pcf_b = from.pcf_b;
        self.comp_b = from.comp_b;
        self.eq = from.eq;
        self.dist_kind = from.dist_kind;
        self.mods = from.mods;
        self.mod_send = from.mod_send;
        self.rvrb = from.rvrb;
        self.rvrb_send = from.rvrb_send;
        self.shift = from.shift;
        self.shift_send = from.shift_send;
        self.tape = from.tape;
        self.ott = from.ott;
        self.ccomp = from.ccomp;
        self.sc = from.sc;
        self.lfo = from.lfo;
    }

    /// This fork: the byte of a second insert's controller `ctrl` ([`WET_B`]..[`FORK_END`]).
    fn b_ctrl(&self, ctrl: u8) -> &u8 {
        let x = ctrl as usize;
        match ctrl {
            _ if ctrl >= COMP_B => &self.comp_b[x - COMP_B as usize],
            _ if ctrl >= PCF_B => &self.pcf_b[x - PCF_B as usize],
            _ if ctrl >= DIST_B => &self.dist_b[x - DIST_B as usize],
            _ => &self.wet_b[(x - WET_B as usize) / 3][(x - WET_B as usize) % 3],
        }
    }

    fn b_ctrl_mut(&mut self, ctrl: u8) -> &mut u8 {
        let x = ctrl as usize;
        match ctrl {
            _ if ctrl >= COMP_B => &mut self.comp_b[x - COMP_B as usize],
            _ if ctrl >= PCF_B => &mut self.pcf_b[x - PCF_B as usize],
            _ if ctrl >= DIST_B => &mut self.dist_b[x - DIST_B as usize],
            _ => &mut self.wet_b[(x - WET_B as usize) / 3][(x - WET_B as usize) % 3],
        }
    }

    /// This fork: the second insert k's (0 DIST, 1 PCF, 2 COMP) controllers.
    pub fn ins_b(&self, k: usize) -> &[u8] {
        match k {
            0 => &self.dist_b,
            1 => &self.pcf_b,
            _ => &self.comp_b,
        }
    }

    /// How many slots hold effect `fx`.
    pub fn slots_of(&self, fx: u8) -> usize {
        self.slots.iter().filter(|&&s| s == fx).count()
    }

    /// The order a channel runs its inserts in (0 the distortion, 1 the PCF, 2 the
    /// compressor): their slots' order (the original's: 0, 1, 2). An insert no slot holds goes
    /// last, in the original's order.
    pub fn insert_order(&self) -> [usize; 3] {
        let at = |fx: u8| self.slots.iter().position(|&s| s == fx).unwrap_or(4);
        let mut order = [0, 1, 2];
        order.sort_by_key(|&k| at([FX_DIST, FX_PCF, FX_COMP][k]));
        order
    }
}

/// This fork: the mixer's controller of the master's LIMIT key (0 off, else on) and of its AMT
/// knob (0..=127, [`crate::limiter`]). Not controllers of the original (its mixer has 1, 2 and
/// `6..9 + 6c`), so `.rbs` songs never carry them; the app keeps them in `.rbsx` songs.
pub const LIMIT: u8 = 64;
pub const LIMIT_AMT: u8 = 65;

impl Default for MixerParams {
    /// The mixer device ctor's values (`sub_10015400` → `sub_10019CC0`: master 100, comp and PCF
    /// off).
    fn default() -> Self {
        MixerParams {
            master: 100,
            comp_id: 0,
            pcf_id: 0,
            channels: [ChannelParams::default(); 4],
            limit: 0,
            limit_amt: 0,
            wet: [[WET_FULL; 3]; 4],
            more: [[0; 2]; 4],
            slots: DEFAULT_SLOTS,
            delay_b: [1, 3, 1, 80, 64],
            send_b: [0; 4],
            wet_b: [[0; 3]; 4],
            dist_b: DIST_B_DEFAULTS,
            pcf_b: PCF_B_DEFAULTS,
            comp_b: COMP_B_DEFAULTS,
            eq: [[crate::eq::NEUTRAL; 3]; 4],
            dist_kind: [crate::dist_kinds::CLASSIC; 2],
            mods: crate::modfx::DEFAULTS.map(|d| [d; 2]),
            mod_send: [[[0; 2]; 3]; 4],
            rvrb: [crate::reverb::DEFAULTS; 2],
            rvrb_send: [[0; 2]; 4],
            shift: crate::shift::DEFAULTS,
            shift_send: [0; 4],
            tape: [0; 2],
            ott: [0; 2],
            ccomp: [CCOMP_DEFAULTS; 4],
            sc: [[0; 2]; 4],
            mute: [0; 4],
            solo: [0; 4],
            lfo: [[LFO_DEFAULTS; 5]; 2],
        }
    }
}

impl From<&song::Mixer> for MixerParams {
    fn from(m: &song::Mixer) -> Self {
        let channels = m.channels.map(|c| ChannelParams {
            enabled: c.enabled,
            level: c.level,
            pan: c.pan,
            send: c.delay_send,
            dist: c.dist,
        });
        MixerParams {
            master: m.master,
            comp_id: m.comp_id,
            pcf_id: m.pcf_id,
            channels,
            limit: 0,
            limit_amt: 0,
            wet: [[WET_FULL; 3]; 4],
            more: [[0; 2]; 4],
            slots: DEFAULT_SLOTS,
            delay_b: [1, 3, 1, 80, 64],
            send_b: [0; 4],
            wet_b: [[0; 3]; 4],
            dist_b: DIST_B_DEFAULTS,
            pcf_b: PCF_B_DEFAULTS,
            comp_b: COMP_B_DEFAULTS,
            eq: [[crate::eq::NEUTRAL; 3]; 4],
            dist_kind: [crate::dist_kinds::CLASSIC; 2],
            mods: crate::modfx::DEFAULTS.map(|d| [d; 2]),
            mod_send: [[[0; 2]; 3]; 4],
            rvrb: [crate::reverb::DEFAULTS; 2],
            rvrb_send: [[0; 2]; 4],
            shift: crate::shift::DEFAULTS,
            shift_send: [0; 4],
            tape: [0; 2],
            ott: [0; 2],
            ccomp: [CCOMP_DEFAULTS; 4],
            sc: [[0; 2]; 4],
            mute: Self::mutes_of(&channels),
            solo: [0; 4],
            lfo: [[LFO_DEFAULTS; 5]; 2],
        }
    }
}

impl MixerParams {
    /// The msg 41 `0/143` block (`sub_10019DE0`): master, comp id, PCF id, two unused bytes,
    /// then per channel enabled, level, pan, send, dist and an unused byte.
    fn from_payload(b: &[u8]) -> Self {
        let mut p = MixerParams {
            master: b[0],
            comp_id: b[1],
            pcf_id: b[2],
            channels: [ChannelParams::default(); 4],
            limit: 0,
            limit_amt: 0,
            wet: [[WET_FULL; 3]; 4],
            more: [[0; 2]; 4],
            slots: DEFAULT_SLOTS,
            delay_b: [1, 3, 1, 80, 64],
            send_b: [0; 4],
            wet_b: [[0; 3]; 4],
            dist_b: DIST_B_DEFAULTS,
            pcf_b: PCF_B_DEFAULTS,
            comp_b: COMP_B_DEFAULTS,
            eq: [[crate::eq::NEUTRAL; 3]; 4],
            dist_kind: [crate::dist_kinds::CLASSIC; 2],
            mods: crate::modfx::DEFAULTS.map(|d| [d; 2]),
            mod_send: [[[0; 2]; 3]; 4],
            rvrb: [crate::reverb::DEFAULTS; 2],
            rvrb_send: [[0; 2]; 4],
            shift: crate::shift::DEFAULTS,
            shift_send: [0; 4],
            tape: [0; 2],
            ott: [0; 2],
            ccomp: [CCOMP_DEFAULTS; 4],
            sc: [[0; 2]; 4],
            mute: [0; 4],
            solo: [0; 4],
            lfo: [[LFO_DEFAULTS; 5]; 2],
        };
        for (c, ch) in p.channels.iter_mut().enumerate() {
            let o = 5 + 6 * c;
            *ch = ChannelParams {
                enabled: b[o],
                level: b[o + 1],
                pan: b[o + 2],
                send: b[o + 3],
                dist: b[o + 4],
            };
        }
        p.mute = Self::mutes_of(&p.channels);
        p
    }
}

/// The mixer device (`CMixerDevice`, vtable 0x10033214, ctor `sub_10015400`): the live
/// parameters at `+0x30`, which the mixer update reads, and the pattern-mode copy at `+0x58`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MixerDevice {
    pub live: MixerParams,
    pub pattern: MixerParams,
}

impl MixerDevice {
    /// The set the mixer's whole-block query 138 (0x100155DA) replies with, which the exe's
    /// save (`sub_438BCE`, 0x438C1A) writes into the song file: pattern mode first copies the
    /// whole live set into the pattern copy (0x100155F4), song mode only the live master and
    /// channel enables (0x10015635..0x10015662), which no controller reaches; the reply is the
    /// pattern copy (0x10015671). The mixer view's query 137 (0x10015589) replies the live set.
    pub fn saved(&self, song_mode: bool) -> MixerParams {
        if !song_mode {
            return self.live;
        }
        let mut p = self.pattern;
        p.take_live(&self.live);
        p
    }
}

impl SongDevice for MixerDevice {
    /// Slot 9, 0x10016280: entering song mode saves the live set into the pattern copy; leaving
    /// it carries the live master and channel enables into the pattern copy, then restores the
    /// live set from it.
    fn set_song_mode(&mut self, on: bool) {
        if on {
            self.pattern = self.live;
        } else {
            self.pattern.take_live(&self.live);
            self.live = self.pattern;
        }
    }

    /// Msg 143, 0x1001588F: the block goes into the pattern copy; then song mode copies only the
    /// master and the channel enables live (no controller reaches them), pattern mode all of it.
    /// This fork: the limiter's controllers are not in the block; they keep their values.
    fn data(&mut self, payload: &[u8], song_mode: bool) {
        let mut pattern = MixerParams::from_payload(payload);
        pattern.keep_fork(&self.pattern);
        self.pattern = pattern;
        if song_mode {
            self.live.take_live(&self.pattern);
        } else {
            let live = self.live;
            self.live = self.pattern;
            self.live.keep_fork(&live);
        }
    }

    /// Slot 8, 0x100160F0, with tick 0 from the song ctor (slot 7 is the no-op 0x1000F4E0):
    /// the pattern copy's compressor id (controller 1, `+0x5C`) and PCF id (2, `+0x60`), then
    /// for each channel c its level, pan, send and dist (`6..9 + 6c`, `+0x69..+0x6C + 6c`)
    /// inserted into the mixer's track (`sub_1001F900`). The master and the enables have no
    /// controller.
    fn init_track(&mut self, track: &mut crate::seq::TrackMut) {
        let p = self.pattern;
        track.insert(0, 1, p.comp_id);
        track.insert(0, 2, p.pcf_id);
        for (c, ch) in p.channels.iter().enumerate() {
            let base = 5 + 6 * c as u8;
            track.insert(0, base + 1, ch.level);
            track.insert(0, base + 2, ch.pan);
            track.insert(0, base + 3, ch.send);
            track.insert(0, base + 4, ch.dist);
        }
    }

    /// Slot 11, 0x10015C00: controller 1 is the compressor id, 2 the PCF id, and `5 + 6c + k`
    /// sets channel c's field k (1 level, 2 pan, 3 send, 4 dist); field 0 (enabled) and the
    /// controllers below 5 are not set. The exe accepts only 1, 2 and `6..9 + 6c` (c = 0..3) on
    /// track 0 at load (`sub_42F8F0`, `docs/song_load.md` section 5; `load::control_range`), so
    /// c is at most 3 (a larger c would write past the channel blocks in the original).
    /// This fork: [`LIMIT`] and [`LIMIT_AMT`] set the master's limiter, [`WET`].. the inserts'
    /// wet amounts.
    fn set_param(&mut self, ctrl: u8, value: u8) {
        match ctrl {
            1 => self.live.comp_id = value,
            2 => self.live.pcf_id = value,
            _ if is_fork_mixer(ctrl) => self.live.set_fork(ctrl, value),
            _ => {
                let x = ctrl as i32 - 5;
                let (c, k) = ((x / 6) as u8 as usize, (x % 6) as u8);
                if let Some(ch) = self.live.channels.get_mut(c) {
                    match k {
                        1 => ch.level = value,
                        2 => ch.pan = value,
                        3 => ch.send = value,
                        4 => ch.dist = value,
                        _ => {}
                    }
                }
            }
        }
    }

    /// The mixer has no `{ctrl, v}` message: its live messages are 145 and 147
    /// ([`Engine::mixer_global`], [`Engine::mixer_channel`]).
    fn param_message(&mut self, _ctrl: u8, _value: u8) {}

    fn fork_param(&self, ctrl: u8) -> Option<u8> {
        self.live.fork(ctrl)
    }

    fn fork_pattern_param(&self, ctrl: u8) -> Option<u8> {
        self.pattern.fork(ctrl)
    }

    fn fork_set(&mut self, ctrl: u8, value: u8) {
        self.live.set_fork(ctrl, value);
        // the pattern-mode copy takes this fork's live values
        let live = self.live;
        self.pattern.keep_fork(&live);
    }
}

impl MixerDevice {
    /// Msg 145 `{0, v}` (0x10015928): the live master level. It has no controller, so the
    /// record hook is not called.
    pub fn set_master(&mut self, v: u8) {
        self.live.master = v;
    }

    /// Msg 147 `{c, 0, v}` (0x10015A12): channel c's live enabled byte (the panel's mute). It
    /// has no controller, so the record hook is not called. A channel above 3 is ignored (the
    /// original would write past the channel blocks; the panel sends only 0..3).
    pub fn set_enabled(&mut self, c: usize, v: u8) {
        if let Some(ch) = self.live.channels.get_mut(c) {
            ch.enabled = v;
        }
    }
}

/// The insert slots a mixer channel routes its bus through, in processing order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Routing {
    /// `+0xC4` of the channel block.
    pub dist: bool,
    /// `+0xC8`.
    pub pcf: bool,
    /// `+0xCC`.
    pub comp: bool,
    /// This fork: the PCF and the compressor on this channel too, each its own copy
    /// ([`MixerParams::more`]; not when the original's id chooses the channel).
    pub pcf_copy: bool,
    pub comp_copy: bool,
}

/// One mixer channel's state: the 44-byte block at `song+0xA4 + 44c`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChannelState {
    /// `+0xA8`: the left gain's target.
    pub target_l: f32,
    /// `+0xA4`: the right gain's target.
    pub target_r: f32,
    /// `+0xB0`: the left gain at the start of the next block.
    pub gain_l: f32,
    /// `+0xAC`.
    pub gain_r: f32,
    /// `+0xB4`: the send gain (no smoothing).
    pub send: f32,
    /// `+0xB8`: the peak meter (display only).
    pub peak: f32,
    /// The meter byte the update writes into the mixer device's channel block (`+5`).
    pub meter: u8,
    pub routing: Routing,
}

impl Default for ChannelState {
    /// The song ctor's values (0x100113AF..0x100113D1): every gain 1e-6, no peak, no insert.
    fn default() -> Self {
        ChannelState {
            target_l: GUARD,
            target_r: GUARD,
            gain_l: GUARD,
            gain_r: GUARD,
            send: GUARD,
            peak: 0.0,
            meter: 0,
            routing: Routing::default(),
        }
    }
}

/// The mixer's state in the song object.
#[derive(Debug, Clone, PartialEq)]
pub struct MixerState {
    /// `song+0x188`: the block counter; the update runs when `counter & 15 == 0`.
    pub counter: u32,
    /// `song+0xA0`: the meter sample index, `(i + 23) & 63` per block.
    pub meter_index: u16,
    pub channels: [ChannelState; 4],
    /// `song+0x17C`.
    pub master_target: f32,
    /// `song+0x180`.
    pub master: f32,
    /// `song+0x184` non-null: the compressor on the master.
    pub master_comp: bool,
    /// `song+0`, `song+4`: the master peak meters (display only).
    pub master_peak: [f32; 2],
    /// The master meter bytes (mixer device `+0x3C`, `+0x3D`).
    pub master_meter: [u8; 2],
    /// `song+0x160C`: the send bus (the delay's input), filled with 1e-6 at load and by msg 33.
    pub send: Block,
}

impl Default for MixerState {
    /// The song ctor's values, before its one mixer update (0x100119D4).
    fn default() -> Self {
        MixerState {
            counter: COUNTER_INIT,
            meter_index: 0,
            channels: [ChannelState::default(); 4],
            master_target: 1.0,
            master: 1.0,
            master_comp: false,
            master_peak: [0.0; 2],
            master_meter: [0; 2],
            send: [GUARD; BLOCK],
        }
    }
}

/// The output side of `sub_100139E0`: the leftover block and its position.
#[derive(Debug, Clone, PartialEq)]
pub struct OutputState {
    /// `song+0x208`: `L > 0` means samples `L..64` of the leftover block are still to be output.
    pub leftover_pos: i32,
    /// `song+0x20C`, channels 0 (L) and 1 (R) of the 18 (the others are never enabled).
    pub leftover: [Block; 2],
}

impl Default for OutputState {
    /// The song ctor's values (0x10011406, 0x10011519): position 0, zeros.
    fn default() -> Self {
        OutputState {
            leftover_pos: 0,
            leftover: [[0.0; BLOCK]; 2],
        }
    }
}

/// The frame's whole state, which a caller may set to reproduce a capture protocol
/// (`docs/export_state.md`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EngineState {
    pub mixer: MixerState,
    pub output: OutputState,
}

/// The mixer and its devices: everything one block touches.
pub struct Frame {
    pub state: MixerState,
    /// `song+0x16D`, the sound-model byte non-zero: the pan-dependent send.
    pub vintage: bool,
    /// This fork: the 303s play the "Analog 303" sound ([`Engine::set_analog`]).
    pub analog: bool,
    /// This fork: and that sound is "Analog 303 Opti" ([`Engine::set_opti`]).
    pub opti: bool,
    pub devices: Devices,
    /// `song+8`, run by every block.
    pub seq: Sequencer,
    tables: Arc<Tables>,
    /// `unk_1010012C`: the channel bus every device renders into in turn (a process global).
    bus: Block,
    /// Not in the original: the blocks started so far, for [`FaultRecord::block`].
    pub blocks: u64,
    /// The dword at the mixer block's `esp - 0x24`, which is the entry `esp - 0x1C` of the
    /// channel devices' and inserts' slots and so the PCF's uninitialised `var_1C`
    /// ([`BlockContext::stack_word`], [`crate::pcf::Pcf::quotient`]); `None` where the original
    /// leaves a heap address or something else the engine cannot know. Every code that writes
    /// that address sets it, in the original's order ([`Frame::block`], [`Engine::render`]).
    pub stack_word: Option<i32>,
    /// The address of the last right-channel sample the current block renders into, at the
    /// preferred base: `unk_100F012C + 4*(pos + 63)` for a whole block at frame `pos` of the
    /// call, `None` for the partial block, which renders into the leftover block in the song
    /// object (`song+0x30C`, a heap address). Set by [`Engine::render`]; the delay leaves it on
    /// the stack ([`SendEffect::stack_word`]).
    pub out_end: Option<i32>,
    /// This fork's gains on the drum machines' channels (808, 909): `DRUM_GAINS` when
    /// [`set_fork_drum_gain`] was on at the frame's making, else 1 (the original's sound).
    pub drum_gain: [f64; 2],
    /// And on the 303s' channels, by the same switch: [`BASS_GAIN`], else 1.
    pub bass_gain: f64,
    /// This fork's one set of settings for pattern and song mode ([`set_fork_shared_modes`]
    /// at the frame's making; off: the original's two sets).
    pub shared_modes: bool,
    /// This fork's pans and effects switches of the 808's and the 909's sounds ([`voices`]);
    /// neutral (the original's sound) until the panel sets them.
    pub voice_mix: [voices::VoiceMix; 2],
    /// This fork: the effects lamps the 808's and the 909's steps have of their own
    /// ([`crate::step_own::lamps_of`]), each sound's different ones; the machine's voices are
    /// rendered apart ([`voices`]) while there are any.
    own_lamps: [Vec<(usize, u16)>; 2],
    /// This fork: whether a step of the 808's and the 909's has a pan of its own
    /// ([`crate::step_own::pan`]): the machine's voices are rendered apart while one has.
    own_pans: [bool; 2],
    /// The steps' own values changed since `own_lamps` was made.
    pub(crate) own_changed: bool,
    /// The sets of lamps the machines' voices had in the last block (bit set): a set's inserts
    /// go on while a voice has it, also one no step has any more.
    voice_sets: [u16; 2],
    /// This fork: the 303s' gains of the effects slots, which follow the lamps of the steps
    /// they play ([`crate::step_fx`]).
    fx_gates: [crate::step_fx::Gates; 2],
    /// The inserts the drum machines' right wet buses go through, made when first needed.
    right: Option<Box<voices::RightInserts>>,
    /// This fork: each channel's own copies of the PCF and the compressor ([`Routing::pcf_copy`],
    /// [`Routing::comp_copy`]).
    copies: [[Option<Box<voices::InsertCopy>>; 2]; 4],
    /// This fork: the 808's and the 909's own compressor's copy for a split drum machine's
    /// right side ([`CCOMP`]), while the channel hears its own compressor.
    comp_right: [Option<Box<voices::InsertCopy>>; 2],
    /// This fork: each channel's copies of the second DIST, PCF and COMP (`copies_b[c][k]`:
    /// the bus's, or a split drum machine's left and right sides'), while two slots hold the
    /// insert and the channel hears it ([`MixerParams::wet_b`]).
    copies_b: [[[Option<Box<voices::InsertCopy>>; 2]; 3]; 4],
    /// This fork: the second inserts' meter bytes, each the sum of its channels' copies' (the
    /// loudest gain reduction for the compressor's): DIST, PCF, COMP gain, COMP peak.
    pub meters_b: [u8; 4],
    /// This fork: each channel's compressor's gain meter byte ([`crate::comp::GAIN_METER`]): the
    /// song's insert's on the channel it is on, the channel's own copy's on another, 0 off.
    pub meters_ccomp: [u8; 4],
    /// This fork: each channel's EQ ([`MixerParams::eq`]).
    eqs: [crate::eq::ChannelEq; 4],
    /// This fork: the channels' sidechain ([`MixerParams::sc`]).
    duckers: [crate::sidechain::Ducker; 4],
    /// This fork: each channel's DIST kinds' memory (`kinds[c][d][side]`: d 0 the DIST, 1 the
    /// second; side 0 the bus or a split drum machine's left, 1 its right;
    /// [`MixerParams::dist_kind`]).
    kinds: [[[crate::dist_kinds::KindFx; 2]; 2]; 4],
    /// This fork: each channel's OTTs' memory (`otts[c][comp][side]`, as [`Frame::kinds`];
    /// [`MixerParams::ott`]).
    otts: [[[crate::ott::Ott; 2]; 2]; 4],
    /// This fork: each drum machine's sets of lamps (not all on) that a sound has, and the
    /// inserts of their lit slots ([`voices::GroupChain`], `chains[d][set]`, d 0 the 808).
    chains: [[Option<Box<voices::GroupChain>>; voices::ALL as usize]; 2],
    /// This fork: the chorus, the flanger and the phaser (`mods[k][inst]`) while a slot holds
    /// one, it is on and a channel sends into it; their send buses and each channel's send
    /// gains into them; their meter bytes.
    mods: [[Option<Box<crate::modfx::ModFx>>; 2]; 3],
    mod_bus: [[Block; 2]; 3],
    mod_gain: [[[f32; 2]; 3]; 4],
    pub meters_mod: [[u8; 2]; 3],
    /// This fork: the reverbs (`rvrb[inst]`) while a slot holds one, it is on and a channel
    /// sends into it; their send buses, each channel's send gains, their meter bytes.
    rvrb: [Option<Box<crate::reverb::Reverb>>; 2],
    rvrb_bus: [Block; 2],
    rvrb_gain: [[f32; 2]; 4],
    pub meters_rvrb: [u8; 2],
    /// This fork: the pitch shifter while a slot holds it, it is on and a channel sends into
    /// it; its send bus, each channel's send gain, its meter byte.
    shift: Option<Box<crate::shift::Shift>>,
    shift_bus: Block,
    shift_gain: [f32; 4],
    pub meters_shift: u8,
    /// This fork: each GLTCH's settings (the delay's controllers, as the last block took them)
    /// and steps, its steps' clock, each channel's memory while its knob is up, its meter byte.
    pub glitch: [crate::glitch::Glitch; crate::glitch::COUNT],
    glitch_clock: [crate::glitch::Clock; crate::glitch::COUNT],
    glitches: [[crate::glitch::Channel; 4]; crate::glitch::COUNT],
    pub meters_glitch: [u8; crate::glitch::COUNT],
    /// This fork: the sixteenth each GLTCH's steps are at while the song plays (the panel's
    /// locator).
    pub glitch_at: [Option<u8>; crate::glitch::COUNT],
    /// This fork: the second delay (two slots hold the delay), with its own line, and the
    /// controllers it was last given; its send bus, and each channel's send gain into it.
    delay_b: Option<Box<crate::delay::Delay>>,
    delay_b_set: [u8; 5],
    send_b: Block,
    send_b_gain: [f32; 4],
    /// This fork's master LIMIT in place of the master COMP ([`set_fork_master_limit`] at the
    /// frame's making): a song's master COMP (`comp_id` 1) is not heard.
    pub master_limit: bool,
    /// This fork: the master's limiter ([`crate::limiter`]), run when the mixer's [`LIMIT`] is
    /// on (off: the master is the original's).
    pub limiter: crate::limiter::Limiter,
}

/// `unk_100F012C`: the right channel's float output of a render call (0x10013A3A), at the
/// preferred base 0x10000000.
pub const OUT_RIGHT: i32 = 0x100F_012C;

/// What the render call's try-lock (`sub_10009450` at 0x10013A5E: `WaitForSingleObject(h, 0)`
/// through `[0x1002F00C]`) leaves at [`Frame::stack_word`]'s address: the system DLLs' code
/// below it writes there, last a 0 (ntdll; measured with a write watchpoint on the test
/// machine's Windows 11 in every render call, task-072). It is the slot's value at the start of
/// every call's first block.
pub const LOCK_WORD: i32 = 0;

fn st(x: f64) -> f32 {
    x as f32
}

fn abs_bits(x: f32) -> f32 {
    // `cmp dword, 80000000h; jbe` then `fchs`: the sign cleared for every negative value
    f32::from_bits(x.to_bits() & 0x7FFF_FFFF)
}

/// The meter byte: `0x7F` above full scale, else `trunc(x * 127)` (`fistp` with truncation; the
/// low byte is stored).
fn meter_byte(x: f64, full: bool) -> u8 {
    if full {
        0x7F
    } else {
        (x * METER_SCALE as f64) as i64 as u8
    }
}

impl Frame {
    pub fn new(tables: Arc<Tables>, devices: Devices) -> Self {
        Frame {
            state: MixerState::default(),
            vintage: false,
            analog: false,
            opti: false,
            devices,
            seq: Sequencer::default(),
            tables,
            bus: [0.0; BLOCK],
            blocks: 0,
            stack_word: None,
            out_end: None,
            drum_gain: if FORK_DRUM_GAIN.load(Ordering::Relaxed) {
                DRUM_GAINS
            } else {
                [1.0; 2]
            },
            bass_gain: if FORK_DRUM_GAIN.load(Ordering::Relaxed) {
                BASS_GAIN
            } else {
                1.0
            },
            shared_modes: FORK_SHARED_MODES.load(Ordering::Relaxed),
            voice_mix: [voices::VoiceMix::default(); 2],
            own_lamps: Default::default(),
            own_pans: [false; 2],
            own_changed: false,
            voice_sets: [0; 2],
            fx_gates: Default::default(),
            right: None,
            copies: Default::default(),
            comp_right: Default::default(),
            copies_b: Default::default(),
            meters_b: [0; 4],
            meters_ccomp: [0; 4],
            eqs: Default::default(),
            duckers: Default::default(),
            kinds: Default::default(),
            otts: Default::default(),
            chains: Default::default(),
            mods: Default::default(),
            mod_bus: [[[0.0; BLOCK]; 2]; 3],
            mod_gain: [[[0.0; 2]; 3]; 4],
            meters_mod: [[0; 2]; 3],
            rvrb: Default::default(),
            rvrb_bus: [[0.0; BLOCK]; 2],
            rvrb_gain: [[0.0; 2]; 4],
            meters_rvrb: [0; 2],
            shift: None,
            shift_bus: [0.0; BLOCK],
            shift_gain: [0.0; 4],
            meters_shift: 0,
            glitch: Default::default(),
            glitch_clock: Default::default(),
            glitches: Default::default(),
            meters_glitch: [0; crate::glitch::COUNT],
            glitch_at: [None; crate::glitch::COUNT],
            delay_b: None,
            delay_b_set: [0; 5],
            send_b: [GUARD; BLOCK],
            send_b_gain: [0.0; 4],
            master_limit: FORK_MASTER_LIMIT.load(Ordering::Relaxed),
            limiter: crate::limiter::Limiter::default(),
        }
    }

    pub fn tables(&self) -> &Tables {
        &self.tables
    }

    /// The mixer update `sub_10012C14`, every 16 blocks and once at the end of the song ctor.
    pub fn mixer_update(&mut self) {
        let t = &self.tables.level;
        let pan = &self.tables.pan;
        let p = self.devices.mixer.live;
        let ctx = BlockContext {
            tables: &self.tables,
            meter_index: self.state.meter_index as usize,
            tempo: self.seq.globals.tempo,
            tick: self.seq.tick_pos(),
            stack_word: None,
        };
        for (c, ch) in self.state.channels.iter_mut().enumerate() {
            let cp = p.channels[c];
            let lev = if cp.enabled != 0 { cp.level } else { 0 } as usize;
            let pg = pan[lev][cp.pan as usize];
            // 0x10012C8C..0x10012CBC: fld 1e-6; fadd PAN[0] → +0xA8; fadd PAN[1] → +0xA4
            ch.target_l = st(OFFSET as f64 + pg[0] as f64);
            ch.target_r = st(OFFSET as f64 + pg[1] as f64);
            let ts = t[cp.send as usize] as f64;
            ch.send = if !self.vintage {
                // 0x10012CCD: T[lev] * T[send] + 1e-6
                st(t[lev] as f64 * ts + OFFSET as f64)
            } else {
                // 0x10012CF2: (PAN[0] + PAN[1]) * T[send] * 0.5 + 1e-6
                st((pg[0] as f64 + pg[1] as f64) * ts * VINTAGE_SEND + VINTAGE_OFFSET)
            };
            // this fork: the send into the second delay, as the delay's send
            let tb = t[p.send_b[c] as usize] as f64;
            self.send_b_gain[c] = if !self.vintage {
                st(t[lev] as f64 * tb + OFFSET as f64)
            } else {
                st((pg[0] as f64 + pg[1] as f64) * tb * VINTAGE_SEND + VINTAGE_OFFSET)
            };
            // this fork: the sends into the chorus, the flanger and the phaser, as the delay's but
            // along a gentler knob: its amount grows evenly up to the delay's full send (half the
            // knob -6 dB, not -23: the effects were hardly heard below its last quarter)
            for (k, g) in self.mod_gain[c].iter_mut().enumerate() {
                for (inst, g) in g.iter_mut().enumerate() {
                    let ts = t[127] as f64 * p.mod_send[c][k][inst].min(127) as f64 / 127.0;
                    *g = if !self.vintage {
                        st(t[lev] as f64 * ts + OFFSET as f64)
                    } else {
                        st((pg[0] as f64 + pg[1] as f64) * ts * VINTAGE_SEND + VINTAGE_OFFSET)
                    };
                }
            }
            // and into the reverbs
            for (inst, g) in self.rvrb_gain[c].iter_mut().enumerate() {
                let ts = t[p.rvrb_send[c][inst] as usize] as f64;
                *g = if !self.vintage {
                    st(t[lev] as f64 * ts + OFFSET as f64)
                } else {
                    st((pg[0] as f64 + pg[1] as f64) * ts * VINTAGE_SEND + VINTAGE_OFFSET)
                };
            }
            // and into the pitch shifter
            let ts = t[p.shift_send[c] as usize] as f64;
            self.shift_gain[c] = if !self.vintage {
                st(t[lev] as f64 * ts + OFFSET as f64)
            } else {
                st((pg[0] as f64 + pg[1] as f64) * ts * VINTAGE_SEND + VINTAGE_OFFSET)
            };
            // this fork: the channel's EQ
            self.eqs[c].set(p.eq[c]);
            // 0x10012D1A..0x10012D96: the meter byte, then the peak decays
            let m = t[lev] as f64 * ch.peak as f64;
            ch.meter = meter_byte(m, m > METER_FULL as f64);
            ch.peak = st(ch.peak as f64 * METER_DECAY as f64);
            let (pcf, comp) = (p.pcf_id as usize == c + 1, p.comp_id as usize == c + 2);
            ch.routing = Routing {
                dist: cp.dist != 0,
                pcf,
                comp,
                pcf_copy: !pcf && p.more[c][0] != 0,
                comp_copy: !comp && p.ccomp[c][CCOMP_ON] != 0,
            };
            // this fork: a channel off the DIST starts its kind anew when it comes back
            if cp.dist == 0 {
                for fx in &mut self.kinds[c][0] {
                    fx.silence();
                }
            }
            // and off the COMP its OTT
            if !comp && p.ccomp[c][CCOMP_ON] == 0 {
                for fx in &mut self.otts[c][0] {
                    fx.silence();
                }
            }
        }
        // 0x100130A4: slot 16 of every insert, in list order (`song+0x1EC`: dist, PCF, comp)
        self.devices.dist.update(&ctx);
        self.devices.pcf.update(&ctx);
        self.devices.comp.update(&ctx);
        if let Some(r) = &mut self.right {
            r.update(&ctx);
        }
        // this fork: the second delay while two slots hold the delay (made with its own line,
        // dropped with it), given the controllers that changed
        if p.slots_of(FX_DELAY) >= 2 {
            let db = self.delay_b.get_or_insert_with(|| {
                let mut d = crate::delay::Delay::new(crate::process::ProcessState::new());
                d.silence();
                self.delay_b_set = crate::delay::DEFAULTS[..5].try_into().unwrap();
                Box::new(d)
            });
            for (i, (&v, set)) in p
                .delay_b
                .iter()
                .zip(self.delay_b_set.iter_mut())
                .enumerate()
            {
                if v != *set {
                    db.set_param(i as u8, v);
                    *set = v;
                }
            }
            db.set_tape(p.tape[1] != 0);
        } else {
            self.delay_b = None;
        }
        // this fork: the delay's TAPE
        self.devices.delay.set_tape(p.tape[0] != 0);
        // this fork: the channels' own copies of the PCF and the compressor, made from the
        // song's insert when a channel takes it (so a copy starts where the song's insert is),
        // dropped when it leaves. A PCF copy follows the song's PCF; a compressor copy is the
        // channel's own compressor, with the channel's settings ([`CCOMP`]), and a split drum
        // machine's right side has one more
        let splits = self.splits();
        for (c, copies) in self.copies.iter_mut().enumerate() {
            let r = self.state.channels[c].routing;
            let src = [&self.devices.pcf, &self.devices.comp];
            let own = [1, p.ccomp[c][CCOMP_AMOUNT], p.ccomp[c][CCOMP_THRES]];
            for (k, want) in [r.pcf_copy, r.comp_copy].into_iter().enumerate() {
                let slot = &mut copies[k];
                if !want {
                    *slot = None;
                    continue;
                }
                match slot {
                    // a new copy is the song's insert as this update left it (a compressor
                    // given the channel's settings at once)
                    None => {
                        *slot = voices::InsertCopy::new(&**src[k]).map(Box::new);
                        if k == 1
                            && let Some(cp) = slot
                        {
                            cp.set_params(&own);
                            cp.ins.update(&ctx);
                        }
                    }
                    Some(cp) => {
                        if k == 1 {
                            cp.set_params(&own);
                        } else {
                            cp.follow(&**src[k]);
                        }
                        cp.ins.update(&ctx);
                    }
                }
            }
            let gain = |ins: &dyn InsertEffect| ins.live().get(crate::comp::GAIN_METER).copied();
            self.meters_ccomp[c] = if r.comp {
                gain(&**src[1])
            } else {
                copies[1].as_ref().and_then(|cp| gain(&*cp.ins))
            }
            .unwrap_or(0);
            if c >= 2 {
                let right = &mut self.comp_right[c - 2];
                if !r.comp_copy || !splits[c - 2] {
                    *right = None;
                } else if let Some(rc) = right {
                    rc.set_params(&own);
                    rc.ins.update(&ctx);
                } else if let Some(cp) = &copies[1] {
                    *right = voices::InsertCopy::new(&*cp.ins).map(Box::new);
                }
            }
        }
        // this fork: the second DIST, PCF and COMP: a channel that hears one while two slots
        // hold it runs its own copy (made from the song's insert as this update left it, given
        // the second one's controllers); the meters sum the copies'
        let mut meters = [0u32; 4];
        for (c, copies) in self.copies_b.iter_mut().enumerate() {
            for (k, sides) in copies.iter_mut().enumerate() {
                let fx = [FX_DIST, FX_PCF, FX_COMP][k];
                if p.slots_of(fx) < 2 || p.wet_b[c][k] == 0 {
                    *sides = [None, None];
                    if k == 0 {
                        for fx in &mut self.kinds[c][1] {
                            fx.silence();
                        }
                    }
                    if k == 2 {
                        for fx in &mut self.otts[c][1] {
                            fx.silence();
                        }
                    }
                    continue;
                }
                if sides[0].is_none() {
                    let src: &dyn InsertEffect = match k {
                        0 => &*self.devices.dist,
                        1 => &*self.devices.pcf,
                        _ => &*self.devices.comp,
                    };
                    sides[0] = voices::InsertCopy::new(src).map(Box::new);
                }
                for cp in sides.iter_mut().flatten() {
                    cp.set_params(p.ins_b(k));
                    cp.ins.update(&ctx);
                }
                if let Some(cp) = &sides[0] {
                    let live = cp.ins.live();
                    let at = |i: usize| live.get(i).copied().unwrap_or(0) as u32;
                    match k {
                        0 => meters[0] += at(crate::dist::METER),
                        1 => meters[1] += at(crate::pcf::METER),
                        _ => {
                            meters[2] = meters[2].max(at(crate::comp::GAIN_METER));
                            meters[3] += at(crate::comp::PEAK_METER);
                        }
                    }
                }
            }
        }
        self.meters_b = meters.map(|m| m.min(127) as u8);
        // this fork: a split drum machine's sets of lamps (not all on) and the inserts of their
        // lit slots the channel hears: their own copies, made from the song's insert, given the
        // first or the second one's controllers; dropped when no sound has the set
        for (d, split) in splits.into_iter().enumerate() {
            let c = d + 2;
            let mix = self.voice_mix[d];
            let r = self.state.channels[c].routing;
            let own = &self.own_lamps[d];
            let mut sets = self.voice_sets[d];
            for &l in &mix.lamps[1..] {
                sets |= 1 << (l & voices::ALL);
            }
            for &(inst, v) in own {
                sets |= 1 << crate::step_own::lamps(v, mix.lamps[inst] & voices::ALL);
            }
            for set in 0..voices::ALL {
                let used = split && sets & (1 << set) != 0;
                let slot = &mut self.chains[d][set as usize];
                if !used {
                    *slot = None;
                    continue;
                }
                let chain: &mut voices::GroupChain = slot.get_or_insert_with(Default::default);
                let mut seen = [0usize; 3];
                for s in 0..4 {
                    let Some(k) = insert_index(p.slots[s]) else {
                        chain.ins[s] = [None, None];
                        continue;
                    };
                    let inst = seen[k];
                    seen[k] += 1;
                    let hears = if inst == 0 {
                        [r.dist, r.pcf || r.pcf_copy, r.comp || r.comp_copy][k]
                    } else {
                        inst == 1 && p.wet_b[c][k] != 0
                    };
                    if set & (1 << s) == 0 || !hears {
                        chain.ins[s] = [None, None];
                        chain.kind[s] = Default::default();
                        chain.ott[s] = Default::default();
                        continue;
                    }
                    let src: &dyn InsertEffect = match k {
                        0 => &*self.devices.dist,
                        1 => &*self.devices.pcf,
                        _ => &*self.devices.comp,
                    };
                    for side in &mut chain.ins[s] {
                        if side.is_none() {
                            *side = voices::InsertCopy::new(src).map(Box::new);
                        }
                        if let Some(cp) = side {
                            if inst == 0 {
                                cp.follow(src);
                            } else {
                                cp.set_params(p.ins_b(k));
                            }
                            cp.ins.update(&ctx);
                        }
                    }
                }
            }
        }
        // this fork: the chorus, the flanger and the phaser, made when a slot holds one, it is
        // on and a channel sends into it, dropped (and silent) else
        for k in 0..3 {
            let fx = FX_CHO + k as u8;
            for inst in 0..2 {
                let on = p.slots_of(fx) > inst
                    && p.mods[k][inst][crate::modfx::ON] != 0
                    && (0..4).any(|c| p.mod_send[c][k][inst] != 0);
                if !on {
                    self.mods[k][inst] = None;
                    self.mod_bus[k][inst] = [0.0; BLOCK];
                    self.meters_mod[k][inst] = 0;
                    continue;
                }
                let m =
                    self.mods[k][inst].get_or_insert_with(|| Box::new(crate::modfx::ModFx::new(k)));
                self.meters_mod[k][inst] = m.meter();
            }
        }
        // and the reverbs
        for inst in 0..2 {
            let on = p.slots_of(FX_RVRB) > inst
                && p.rvrb[inst][crate::reverb::ON] != 0
                && (0..4).any(|c| p.rvrb_send[c][inst] != 0);
            if !on {
                self.rvrb[inst] = None;
                self.rvrb_bus[inst] = [0.0; BLOCK];
                self.meters_rvrb[inst] = 0;
                continue;
            }
            let rv = self.rvrb[inst].get_or_insert_with(|| Box::new(crate::reverb::Reverb::new()));
            self.meters_rvrb[inst] = rv.meter();
        }
        // and the pitch shifter
        let on = p.slots_of(FX_SHIFT) > 0
            && p.shift[crate::shift::ON] != 0
            && p.shift_send.iter().any(|&s| s != 0);
        if on {
            let s = self.shift.get_or_insert_with(Default::default);
            self.meters_shift = s.meter();
        } else {
            self.shift = None;
            self.shift_bus = [0.0; BLOCK];
            self.meters_shift = 0;
        }
        // and the GLTCHes' meters
        for (m, g) in self.meters_glitch.iter_mut().zip(&mut self.glitches) {
            let peaks = g.iter_mut().map(|g| g.peak());
            *m = meter_byte(peaks.fold(0.0, f64::max).min(1.0), false);
        }
        // 0x100130D7: 2 * T[master] + 1e-6
        self.state.master_target =
            st(MASTER_SCALE as f64 * t[p.master as usize] as f64 + OFFSET as f64);
        // this fork: with the master's LIMIT the master COMP is not heard
        self.state.master_comp = p.comp_id == 1 && !self.master_limit;
        // 0x10013189..0x100131FD: the master meters (an integer compare of the float bits)
        for k in 0..2 {
            let pk = self.state.master_peak[k];
            if pk.to_bits() as i32 > 1.0f32.to_bits() as i32 {
                self.state.master_peak[k] = 1.0;
                self.state.master_meter[k] = 0x7F;
            } else {
                self.state.master_meter[k] = meter_byte(pk as f64, false);
            }
        }
        for k in 0..2 {
            self.state.master_peak[k] = st(self.state.master_peak[k] as f64 * METER_DECAY as f64);
        }
    }

    /// Whether the 808's and the 909's voices are rendered apart ([`voices`]).
    fn splits(&self) -> [bool; 2] {
        [0, 1].map(|d| {
            !self.voice_mix[d].neutral() || !self.own_lamps[d].is_empty() || self.own_pans[d]
        })
    }

    /// Makes `own_lamps` and `own_pans` from the steps' own values.
    fn find_own_lamps(&mut self) {
        for (d, found) in self.own_lamps.iter_mut().enumerate() {
            found.clear();
            self.own_pans[d] = false;
            let Some(own) = self.devices.channels[d + 2].step_own_mut() else {
                continue;
            };
            let pans = own.iter().enumerate();
            self.own_pans[d] = pans
                .filter(|(i, _)| i % 12 != 0)
                .any(|(_, &v)| crate::step_own::pan(v).is_some());
            for (i, &v) in own.iter().enumerate() {
                let one = (i % 12, crate::step_own::lamps_of(v));
                if one.0 != 0 && one.1 != 0 && !found.contains(&one) {
                    found.push(one);
                }
            }
        }
    }

    /// The mixer block `sub_10013444`: one block into the master buses `l` and `r`. A
    /// [`Fault`] ends it where the original's exception does, right after the faulting insert:
    /// the rest of the block (later channels, the send, the master) does not run.
    pub fn block(&mut self, l: &mut Block, r: &mut Block) -> Result<(), Fault> {
        self.blocks += 1;
        if std::mem::take(&mut self.own_changed) {
            self.find_own_lamps();
        }
        if self.state.counter & (UPDATE_PERIOD - 1) == 0 {
            self.mixer_update();
            // 0x10012C3A: the compressor id (the dword at the mixer data's +4) into its local at
            // the slot's address
            self.stack_word = Some(self.devices.mixer.live.comp_id as i32);
        }
        self.state.counter = self.state.counter.wrapping_add(1);
        if self.seq.tick(&mut self.devices) {
            // 0x1001F3B3: the tempo (globals +4) the step loop passes, into its local there
            self.stack_word = Some(self.seq.globals.tempo as i32);
        }
        // this fork: the BDs the drum machines triggered in this step, for the 303s' sidechain
        // (taken every block, so none waits for a later one)
        let bd_hits = [2, 3].map(|c| self.devices.channels[c].take_bd_hit());
        let mi = (self.state.meter_index + METER_STEP) & 63;
        self.state.meter_index = mi;
        let mi = mi as usize;
        l.fill(GUARD);
        r.fill(GUARD);
        let mut ctx = BlockContext {
            tables: &self.tables,
            meter_index: mi,
            tempo: self.seq.globals.tempo,
            tick: self.seq.tick_pos(),
            stack_word: None,
        };
        let splits = self.splits();
        // this fork: the GLTCHes' settings (the delay's controllers), the slots that hold them
        // (the first one the lower) and their steps in this block (glitch.rs)
        let glitch_slots: [Option<usize>; crate::glitch::COUNT] =
            std::array::from_fn(|i| slot_of(&self.devices.mixer.live.slots, FX_GLITCH, i));
        for (i, g) in self.glitch.iter_mut().enumerate() {
            let was = g.settings();
            let delay = &self.devices.delay;
            let p = |p: usize| crate::glitch::ctrl(i, p as u8);
            g.set_settings(&std::array::from_fn(|k| {
                delay.fork_param(p(k)).unwrap_or(was[k])
            }));
        }
        let cuts: [crate::glitch::Now; crate::glitch::COUNT] = std::array::from_fn(|i| {
            let g = &self.seq.globals;
            let plays = g.play != 0 && glitch_slots[i].is_some();
            let tick = plays.then(|| crate::seq::shuffled(ctx.tick, g.shuffle));
            self.glitch_clock[i].block(&self.glitch[i], tick, g.tempo)
        });
        self.glitch_at = std::array::from_fn(|i| self.glitch_clock[i].at().map(|s| s as u8));
        let bus = &mut self.bus;
        // this fork: the split drum machines' buses (voices.rs), kept across the channels
        let mut split = voices::SplitBuses::new();
        for (c, ch) in self.state.channels.iter_mut().enumerate() {
            let mix = match c {
                2 | 3 if splits[c - 2] => Some(self.voice_mix[c - 2]),
                _ => None,
            };
            let split_now = match mix {
                Some(mix) => {
                    split = voices::SplitBuses::new();
                    let s = &mut split;
                    // the sets of the steps that do not play now too: their inserts go on
                    for (set, chain) in self.chains[c - 2].iter().enumerate() {
                        s.used |= u16::from(chain.is_some()) << set;
                    }
                    self.devices.channels[c]
                        .process_voices(&mut |inst, own, v| s.add(&mix, inst, own, v))
                }
                None => false,
            };
            if (2..4).contains(&c) {
                self.voice_sets[c - 2] = if split_now { split.voices } else { 0 };
            }
            if !split_now {
                self.devices.channels[c].process(bus, &ctx);
            }
            // this fork: a 303's effects lamps of the step it plays, each slot's gains
            // (step_fx.rs); none while they are all on
            let gates = match c {
                0 | 1 => {
                    let off = self.devices.channels[c].fx_off();
                    let g = &mut self.fx_gates[c];
                    (!g.open(off)).then(|| {
                        let mut out = [[0.0; BLOCK]; crate::step_fx::SLOTS];
                        g.run(off, &mut out);
                        out
                    })
                }
                _ => None,
            };
            // the word the audio slot leaves at its esp0 - 0x1C (the 303s leave the slot as it
            // was); the distortion (0x10010A50: no local there, calls only below its esp) leaves
            // it for the PCF after it
            if let Some(w) = self.devices.channels[c].stack_word() {
                self.stack_word = Some(w);
            }
            if split_now {
                let right = self
                    .right
                    .get_or_insert_with(|| Box::new(voices::RightInserts::new(&self.devices)));
                right.follow(&self.devices);
            }
            // this fork: how much of each insert is heard (the original's: all of it), and the
            // channel's own copies of the PCF and the compressor
            let wet = self.devices.mixer.live.wet[c];
            let [pcf_copy, comp_copy] = &mut self.copies[c];
            let rt = ch.routing;
            let mut inserts = [
                pick(rt.dist, &mut self.devices.dist, None),
                pick(
                    rt.pcf,
                    &mut self.devices.pcf,
                    copy_of(rt.pcf_copy, pcf_copy),
                ),
                pick(
                    rt.comp,
                    &mut self.devices.comp,
                    copy_of(rt.comp_copy, comp_copy),
                ),
            ];
            // this fork: in their slots' order (the original's: the distortion, the PCF, the
            // compressor); an insert no slot holds is not heard; the lower of two slots that
            // hold an insert is its second one, each channel's own copy
            let in_slots = self.devices.mixer.live.slots;
            let wet_b = self.devices.mixer.live.wet_b[c];
            let copies_b = &mut self.copies_b[c];
            // this fork: the DIST's kinds, the DIST's and the second DIST's, and the COMPs' OTT
            let kinds = self.devices.mixer.live.dist_kind;
            let otts = self.devices.mixer.live.ott;
            let ccomp_ott = self.devices.mixer.live.ccomp[c][CCOMP_OTT];
            let [kind_a, kind_b] = &mut self.kinds[c];
            let [ott_a, ott_b] = &mut self.otts[c];
            let mut seen = [false; 3];
            // the compressor, no slot's, after the slots' inserts (where the original's fourth
            // slot had it); a split drum machine's after its sets are summed (below)
            let chain = (in_slots.into_iter().enumerate())
                .filter(|&(_, fx)| fx != FX_COMP)
                .map(|(s, fx)| (Some(s), fx))
                .chain((!split_now).then_some((None, FX_COMP)));
            // this fork: the GLTCHes after the slots' inserts, before the compressor, the first
            // one first: as much as the channel's knob says, of a 303 what its slot's lamp lets
            // through
            let mut glitch = self.glitches.each_mut().map(|g| &mut g[c]);
            let amounts: [Option<[f64; BLOCK]>; crate::glitch::COUNT] = std::array::from_fn(|i| {
                let send = self.glitch[i].send[c];
                glitch_slots[i].and_then(|_| glitch[i].amounts(send))
            });
            let mut glitch_bus = |bus: &mut Block| {
                for (i, glitch) in glitch.iter_mut().enumerate() {
                    if let (Some(a), Some(s)) = (&amounts[i], glitch_slots[i])
                        && !cuts[i].passes()
                    {
                        let x = match &gates {
                            Some(g) => std::array::from_fn(|j| st(bus[j] as f64 * g[s][j])),
                            None => *bus,
                        };
                        glitch.process(0, &cuts[i], a, &x, bus);
                    }
                }
            };
            for (s, fx) in chain {
                if s.is_none() {
                    glitch_bus(bus);
                }
                let Some(k) = [FX_DIST, FX_PCF, FX_COMP].iter().position(|&f| f == fx) else {
                    continue;
                };
                // a 303's sound before the insert of a slot whose lamp fades (step_fx.rs)
                let before = s.zip(gates.as_ref()).map(|(s, g)| (g[s], *bus));
                if seen[k] {
                    let [left, right] = &mut copies_b[k];
                    let Some(lc) = left else {
                        continue;
                    };
                    let b = if split_now {
                        &mut split.wet_l
                    } else {
                        &mut *bus
                    };
                    let alt = alt_of(k, kinds[1], otts[1]);
                    let mem = AltMem {
                        kind: &mut kind_b[0],
                        ott: &mut ott_b[0],
                    };
                    run_copy(&mut lc.ins, b, wet_b[k], &ctx, alt, mem);
                    if split_now {
                        if right.is_none() {
                            *right = voices::InsertCopy::new(&*lc.ins).map(Box::new);
                        }
                        if let Some(rc) = right {
                            let b = &mut split.wet_r;
                            let mem = AltMem {
                                kind: &mut kind_b[1],
                                ott: &mut ott_b[1],
                            };
                            run_copy(&mut rc.ins, b, wet_b[k], &ctx, alt, mem);
                        }
                    }
                } else {
                    seen[k] = true;
                    if let Some((ins, song)) = inserts[k].take() {
                        ctx.stack_word = self.stack_word;
                        let b = if split_now {
                            &mut split.wet_l
                        } else {
                            &mut *bus
                        };
                        let dry = (wet[k] < WET_FULL).then_some(*b);
                        // a channel's own compressor has its own OTT
                        let ott = if k == 2 && !song { ccomp_ott } else { otts[0] };
                        let alt = alt_of(k, kinds[0], ott);
                        let params = ins_params(&**ins);
                        let mem = AltMem {
                            kind: &mut kind_a[0],
                            ott: &mut ott_a[0],
                        };
                        run_insert(ins, b, &ctx, alt, mem);
                        // a copy's faults are dropped (the original has no such call), and it
                        // leaves the stack word as it is
                        if let Some(f) = ins.faulted()
                            && song
                        {
                            return Err(f);
                        }
                        if let Some(dry) = &dry {
                            mix_wet(b, dry, wet[k]);
                        }
                        if song {
                            self.stack_word = ins.stack_word(self.stack_word);
                        }
                        if split_now && let Some(right) = &mut self.right {
                            let dry = (wet[k] < WET_FULL).then_some(split.wet_r);
                            match alt {
                                // the insert on a copy (its state as ever), the kind or the OTT
                                // on the side
                                Some(alt) => {
                                    let mut scratch = split.wet_r;
                                    right.process(k, &mut scratch, &ctx);
                                    let mem = AltMem {
                                        kind: &mut kind_a[1],
                                        ott: &mut ott_a[1],
                                    };
                                    run_alt(alt, params, mem, &mut split.wet_r);
                                }
                                None => right.process(k, &mut split.wet_r, &ctx),
                            }
                            if let Some(dry) = &dry {
                                mix_wet(&mut split.wet_r, dry, wet[k]);
                            }
                        }
                    }
                }
                if let Some((g, dry)) = before {
                    for ((x, &d), &g) in bus.iter_mut().zip(dry.iter()).zip(g.iter()) {
                        *x = st(d as f64 + (*x as f64 - d as f64) * g);
                    }
                }
            }
            // this fork: a split drum machine's other sets of lamps, each through its own copies
            // of the inserts of its lit slots, in the slots' order
            if split_now {
                let slots = self.devices.mixer.live.slots;
                let wb = self.devices.mixer.live.wet_b[c];
                for set in 0..voices::ALL as usize {
                    if split.used & (1 << set) == 0 {
                        continue;
                    }
                    let Some(chain) = &mut self.chains[c - 2][set] else {
                        continue;
                    };
                    let chain: &mut voices::GroupChain = chain;
                    let [pl, pr] = &mut split.parts[set];
                    let mut seen = [0usize; 3];
                    for (s, &fx) in slots.iter().enumerate() {
                        let Some(k) = insert_index(fx) else {
                            continue;
                        };
                        let inst = seen[k].min(1);
                        seen[k] += 1;
                        let w = if inst == 0 { wet[k] } else { wb[k] };
                        let alt = alt_of(k, kinds[inst], otts[inst]);
                        for (side, b) in [&mut *pl, &mut *pr].into_iter().enumerate() {
                            let Some(cp) = &mut chain.ins[s][side] else {
                                continue;
                            };
                            let mem = AltMem {
                                kind: &mut chain.kind[s][side],
                                ott: &mut chain.ott[s][side],
                            };
                            run_copy(&mut cp.ins, b, w, &ctx, alt, mem);
                        }
                    }
                }
            }
            // this fork: a split drum machine's sides, every set's buses summed, and each slot's
            // send source: the mean of the sides of the sets whose lamp of the slot is on (the
            // sounds with every lamp on: the wet sides')
            // (and what of each goes through each GLTCH)
            let mut lit = [[[0.0; BLOCK]; crate::glitch::LINES]; crate::glitch::COUNT];
            let glitch_lamp = glitch_slots.map(|s| s.map_or(0, |s| 1usize << s));
            if split_now {
                for j in 0..BLOCK {
                    let (wl, wr) = (split.wet_l[j], split.wet_r[j]);
                    let mean = st((wl as f64 + wr as f64) * 0.5);
                    for s in &mut split.sends {
                        s[j] = mean;
                    }
                    for lit in &mut lit {
                        lit[0][j] = wl;
                        lit[1][j] = wr;
                        for x in &mut lit[2..] {
                            x[j] = mean;
                        }
                    }
                }
                for set in 0..voices::ALL as usize {
                    if split.used & (1 << set) == 0 {
                        continue;
                    }
                    let [pl, pr] = split.parts[set];
                    let through = glitch_lamp.map(|l| set & l != 0);
                    for j in 0..BLOCK {
                        let (a, b) = (pl[j] as f64, pr[j] as f64);
                        split.wet_l[j] = st(split.wet_l[j] as f64 + a);
                        split.wet_r[j] = st(split.wet_r[j] as f64 + b);
                        for lit in (lit.iter_mut().zip(through)).filter(|x| x.1) {
                            lit.0[0][j] = st(lit.0[0][j] as f64 + a);
                            lit.0[1][j] = st(lit.0[1][j] as f64 + b);
                        }
                    }
                    for (s, send) in split.sends.iter_mut().enumerate() {
                        if set & (1 << s) == 0 {
                            continue;
                        }
                        for j in 0..BLOCK {
                            let m = (pl[j] as f64 + pr[j] as f64) * 0.5;
                            send[j] = st(send[j] as f64 + m);
                            for lit in (lit.iter_mut().zip(through)).filter(|x| x.1) {
                                lit.0[2 + s][j] = st(lit.0[2 + s][j] as f64 + m);
                            }
                        }
                    }
                }
            }
            // this fork: a split drum machine's GLTCHes, on its sides and each slot's send: of the
            // sets whose lamp of its slot is on (each hears the sets as they are, not as the
            // other one cut them)
            for i in (0..crate::glitch::COUNT).filter(|_| split_now) {
                let (Some(a), false) = (&amounts[i], cuts[i].passes()) else {
                    continue;
                };
                let glitch = &mut self.glitches[i][c];
                for (line, x) in lit[i].iter().enumerate() {
                    let all = match line {
                        0 => &mut split.wet_l,
                        1 => &mut split.wet_r,
                        n => &mut split.sends[n - 2],
                    };
                    glitch.process(line, &cuts[i], a, x, all);
                }
            }
            // this fork: a split drum machine's compressor on its summed sides (the sends were
            // taken before it): the left side the song's insert or the channel's own copy, the
            // right side the right inserts' or the own copy's right one
            if split_now && let Some((ins, song)) = inserts[2].take() {
                ctx.stack_word = self.stack_word;
                let ott = if song { otts[0] } else { ccomp_ott };
                let alt = alt_of(2, kinds[0], ott);
                let params = ins_params(&**ins);
                let dry = (wet[2] < WET_FULL).then_some(split.wet_l);
                let mem = AltMem {
                    kind: &mut kind_a[0],
                    ott: &mut ott_a[0],
                };
                run_insert(ins, &mut split.wet_l, &ctx, alt, mem);
                if let Some(f) = ins.faulted()
                    && song
                {
                    return Err(f);
                }
                if let Some(dry) = &dry {
                    mix_wet(&mut split.wet_l, dry, wet[2]);
                }
                if song {
                    self.stack_word = ins.stack_word(self.stack_word);
                }
                let mem = AltMem {
                    kind: &mut kind_a[1],
                    ott: &mut ott_a[1],
                };
                if song {
                    if let Some(right) = &mut self.right {
                        let dry = (wet[2] < WET_FULL).then_some(split.wet_r);
                        match alt {
                            Some(alt) => {
                                let mut scratch = split.wet_r;
                                right.process(2, &mut scratch, &ctx);
                                run_alt(alt, params, mem, &mut split.wet_r);
                            }
                            None => right.process(2, &mut split.wet_r, &ctx),
                        }
                        if let Some(dry) = &dry {
                            mix_wet(&mut split.wet_r, dry, wet[2]);
                        }
                    }
                } else if let Some(rc) = &mut self.comp_right[c - 2] {
                    run_copy(&mut rc.ins, &mut split.wet_r, wet[2], &ctx, alt, mem);
                }
            }
            // this fork (not the original): the drum machines' channels (808, 909) as loud as
            // the 303s, after their inserts, as a channel gain would be (only with the fork's
            // gains on)
            if c == 2 || c == 3 {
                let g = self.drum_gain[c - 2];
                if g != 1.0 {
                    let bufs: Vec<&mut Block> = if split_now {
                        let [s0, s1, s2, s3] = &mut split.sends;
                        vec![&mut split.wet_l, &mut split.wet_r, s0, s1, s2, s3]
                    } else {
                        vec![&mut *bus]
                    };
                    for b in bufs {
                        for x in b.iter_mut() {
                            *x = st(*x as f64 * g);
                        }
                    }
                }
            } else if self.bass_gain != 1.0 {
                // and the 303s' a little quieter, at the same place
                for x in bus.iter_mut() {
                    *x = st(*x as f64 * self.bass_gain);
                }
            }
            // this fork: the channel's EQ (not run while its bands are all at 0 dB), on the
            // bus, or a split drum machine's sides and send
            let eq = &mut self.eqs[c];
            if !eq.neutral() {
                if split_now {
                    eq.process(0, &mut split.wet_l);
                    eq.process(1, &mut split.wet_r);
                    for (s, send) in split.sends.iter_mut().enumerate() {
                        eq.process(2 + s, send);
                    }
                } else {
                    eq.process(0, bus);
                }
            }
            // this fork: the channel's sidechain, dipped by a drum machine's BD, a 303's the
            // chosen one's, a drum machine's the other one's (sidechain.rs; at SC 0 the bus is
            // untouched), a split drum machine's sides and sends alike
            let [amount, source] = self.devices.mixer.live.sc[c];
            let d = &mut self.duckers[c];
            if bd_hits[sc_source(c, source)] {
                d.hit();
            }
            if let Some((g, n)) = d.gains(amount, ctx.tempo) {
                if split_now {
                    crate::sidechain::apply(&g, n, &mut split.wet_l);
                    crate::sidechain::apply(&g, n, &mut split.wet_r);
                    for send in split.sends.iter_mut() {
                        crate::sidechain::apply(&g, n, send);
                    }
                } else {
                    crate::sidechain::apply(&g, n, bus);
                }
            }
            // the channel's left and right signals and its send sources (this fork: each slot's):
            // the bus for every channel the original's way
            // (a 303's: the bus as much as each slot's lamp lets through, step_fx.rs)
            let gated = gates.map(|g| g.map(|g| std::array::from_fn(|j| st(bus[j] as f64 * g[j]))));
            let (bl, br, srcs): (&Block, &Block, [&Block; 4]) = if split_now {
                let [s0, s1, s2, s3] = &split.sends;
                (&split.wet_l, &split.wet_r, [s0, s1, s2, s3])
            } else if let Some([s0, s1, s2, s3]) = &gated {
                (&*bus, &*bus, [s0, s1, s2, s3])
            } else {
                (&*bus, &*bus, [&*bus; 4])
            };
            let slots = self.devices.mixer.live.slots;
            let src = |fx: u8, inst: usize| srcs[slot_of(&slots, fx, inst).unwrap_or(0)];
            // 0x100135FA: the channel's peak meter
            let v = abs_bits(bl[mi]).max(abs_bits(br[mi]));
            if v > ch.peak {
                ch.peak = v;
            }
            // 0x10013650: send += bus * sendGain
            let sg = ch.send as f64;
            for (s, &b) in self.state.send.iter_mut().zip(src(FX_DELAY, 0).iter()) {
                *s = st(b as f64 * sg + *s as f64);
            }
            // this fork: and into the second delay
            if self.delay_b.is_some() {
                let sg = self.send_b_gain[c] as f64;
                for (s, &b) in self.send_b.iter_mut().zip(src(FX_DELAY, 1).iter()) {
                    *s = st(b as f64 * sg + *s as f64);
                }
            }
            // and into the chorus, the flanger and the phaser
            for k in 0..3 {
                for inst in 0..2 {
                    if self.mods[k][inst].is_none() {
                        continue;
                    }
                    let sg = self.mod_gain[c][k][inst] as f64;
                    let bs = src(FX_CHO + k as u8, inst);
                    for (s, &b) in self.mod_bus[k][inst].iter_mut().zip(bs.iter()) {
                        *s = st(b as f64 * sg + *s as f64);
                    }
                }
            }
            // and into the reverbs
            for inst in 0..2 {
                if self.rvrb[inst].is_none() {
                    continue;
                }
                let sg = self.rvrb_gain[c][inst] as f64;
                let bs = src(FX_RVRB, inst);
                for (s, &b) in self.rvrb_bus[inst].iter_mut().zip(bs.iter()) {
                    *s = st(b as f64 * sg + *s as f64);
                }
            }
            // and into the pitch shifter
            if self.shift.is_some() {
                let sg = self.shift_gain[c] as f64;
                for (s, &b) in self.shift_bus.iter_mut().zip(src(FX_SHIFT, 0).iter()) {
                    *s = st(b as f64 * sg + *s as f64);
                }
            }
            // 0x100136B7: smoothing, n = old*0.93 + target*0.07 stored as f32; the ramp steps
            // from the stored old value by (n_unrounded - old)/32 every two samples
            let old_l = ch.gain_l as f64;
            let old_r = ch.gain_r as f64;
            let new_l = old_l * KEEP + ch.target_l as f64 * TAKE;
            let new_r = old_r * KEEP + ch.target_r as f64 * TAKE;
            ch.gain_l = st(new_l);
            ch.gain_r = st(new_r);
            let dl = (new_l - old_l) * RAMP;
            let dr = (new_r - old_r) * RAMP;
            // 0x10013742: the pan and mix loop
            let (mut gl, mut gr) = (old_l, old_r);
            for i in (0..BLOCK).step_by(2) {
                for j in i..i + 2 {
                    l[j] = st(bl[j] as f64 * gl + l[j] as f64);
                    r[j] = st(br[j] as f64 * gr + r[j] as f64);
                }
                gl += dl;
                gr += dr;
            }
        }
        // 0x10013844: the send effect
        ctx.stack_word = None;
        if self.devices.mixer.live.slots.contains(&FX_DELAY) {
            self.devices.delay.process(&mut self.state.send, l, r, &ctx);
            self.stack_word = self.devices.delay.stack_word(self.out_end, self.stack_word);
        } else {
            // this fork: no slot holds the delay: not heard, its send bus emptied as it does
            self.state.send = [GUARD; BLOCK];
        }
        // this fork: the second delay, on its own send bus
        if let Some(db) = &mut self.delay_b {
            db.process(&mut self.send_b, l, r, &ctx);
        }
        // this fork: the chorus, the flanger and the phaser, each on its send bus
        let mods = self.devices.mixer.live.mods;
        for (k, row) in self.mods.iter_mut().enumerate() {
            for (inst, m) in row.iter_mut().enumerate() {
                if let Some(m) = m {
                    let bus = &mut self.mod_bus[k][inst];
                    m.process(&mods[k][inst], bus, l, r);
                    *bus = [0.0; BLOCK];
                }
            }
        }
        // this fork: the reverbs, each on its send bus
        let rvrb = self.devices.mixer.live.rvrb;
        for (inst, rv) in self.rvrb.iter_mut().enumerate() {
            if let Some(rv) = rv {
                let bus = &mut self.rvrb_bus[inst];
                rv.process(&rvrb[inst], bus, l, r);
                *bus = [0.0; BLOCK];
            }
        }
        // this fork: the pitch shifter, on its send bus
        if let Some(s) = &mut self.shift {
            s.process(&self.devices.mixer.live.shift, &self.shift_bus, l, r);
            self.shift_bus = [0.0; BLOCK];
        }
        // 0x10013883: the compressor on the master
        if self.state.master_comp {
            self.devices.comp.process_stereo(l, r, &ctx);
        }
        // 0x100138AE: the master gain, constant over the block, unrounded
        let m = self.state.master as f64 * KEEP + self.state.master_target as f64 * TAKE;
        self.state.master = st(m);
        for x in l.iter_mut().chain(r.iter_mut()) {
            *x = st(*x as f64 * m);
        }
        // this fork: the master's limiter (it leaves the master as it is while off)
        let live = &self.devices.mixer.live;
        self.limiter.process(l, r, live.limit != 0, live.limit_amt);
        // 0x10013960: the master peak meters
        for (k, buf) in [&*l, &*r].into_iter().enumerate() {
            let v = abs_bits(buf[mi]);
            if v > self.state.master_peak[k] {
                self.state.master_peak[k] = v;
            }
        }
        Ok(())
    }
}

/// This fork's gains on the drum machines' channels, 808 then 909: a new song's BD about 4 dB
/// louder than its 303 at their default values, as a kick is over a bass line. Measured as
/// heard (K-weighted, ITU-R BS.1770, the most of 400 ms): a 303 note on every step at -31.4
/// LUFS; one BD hit of the 808 at -31.6 with the former 1.79 (+4 dB: 2.84), of the 909 at
/// -33.6 with the former 1.44 (+6 dB: 2.87). With [`BASS_GAIN`] and [`VOICE_TRIMS`] the only
/// places the engine leaves the original's numbers on purpose.
pub const DRUM_GAINS: [f64; 2] = [2.84, 2.87];

/// This fork's gain on the 303s' channels, with [`DRUM_GAINS`]: 2 dB down, so the BD is about
/// 6 dB over them.
pub const BASS_GAIN: f64 = 0.794;

/// This fork: the gains of the quietest sounds of the drum machines over the others (with
/// [`DRUM_GAINS`]), by instrument index (1 BD .. 11), 808 then 909: the hi-hats, measured as
/// [`DRUM_GAINS`] 9 to 15 dB under the 303, the 808's CH +6 dB and OH +4 dB, the 909's CH
/// +4 dB.
pub const VOICE_TRIMS: [[f64; 12]; 2] = {
    let mut t = [[1.0; 12]; 2];
    t[0][crate::tr808::OH] = 1.585;
    t[0][crate::tr808::CH] = 1.995;
    t[1][crate::tr909::CH] = 1.585;
    t
};

/// The gains [`VOICE_TRIMS`] gives drum machine `k` (0 the 808): all 1 (the original's) while
/// this fork's drum gain is off.
pub fn voice_trims(k: usize) -> [f64; 12] {
    if FORK_DRUM_GAIN.load(Ordering::Relaxed) {
        VOICE_TRIMS[k]
    } else {
        [1.0; 12]
    }
}

static FORK_DRUM_GAIN: AtomicBool = AtomicBool::new(false);

/// Turns this fork's drum gain on or off for the engines made from now on. Off by default, so
/// the engine is the original's bit for bit (the reference tests); the app and the `orb` tool
/// turn it on at their start.
pub fn set_fork_drum_gain(on: bool) {
    FORK_DRUM_GAIN.store(on, Ordering::Relaxed);
}

static FORK_MASTER_LIMIT: AtomicBool = AtomicBool::new(false);

/// Turns this fork's master LIMIT in place of the master COMP on or off for the engines made
/// from now on. Off by default, so a song's master COMP (`comp_id` 1) is heard as in the
/// original (the reference tests); the app and the `orb` tool turn it on at their start, where
/// the panel has a LIMIT key and no master COMP key. The limiter itself is off until the
/// mixer's [`LIMIT`] turns it on, with this switch or without.
pub fn set_fork_master_limit(on: bool) {
    FORK_MASTER_LIMIT.store(on, Ordering::Relaxed);
}

static FORK_SHARED_MODES: AtomicBool = AtomicBool::new(false);

/// Turns this fork's one set of settings for pattern and song mode on or off for the engines
/// made from now on (off by default: the original's behavior, the reference tests). The
/// original keeps two sets: entering song mode saves the panel's settings aside and plays the
/// song's (its tracks' values at tick 0, the start values, unless recorded later), and leaving
/// it puts the saved ones back. With this on, entering song mode makes the panel's settings the
/// song's start values (recorded changes after the start still play), and leaving it keeps
/// what song mode had.
pub fn set_fork_shared_modes(on: bool) {
    FORK_SHARED_MODES.store(on, Ordering::Relaxed);
}

/// The live value of device `d`'s controller `ctrl` (the controller number its track uses), if
/// the device has one.
/// This fork: the insert a channel runs in a place: the song's `ins` when the original's
/// routing has it there (`song`, true in the result), else the channel's own copy, if any.
fn pick<'a>(
    song: bool,
    ins: &'a mut Box<dyn InsertEffect>,
    copy: Option<&'a mut Box<dyn InsertEffect>>,
) -> Option<(&'a mut Box<dyn InsertEffect>, bool)> {
    match (song, copy) {
        (true, _) => Some((ins, true)),
        (false, Some(cp)) => Some((cp, false)),
        (false, None) => None,
    }
}

/// This fork: a channel's own copy of an insert when the routing has it (`on`).
fn copy_of(
    on: bool,
    c: &mut Option<Box<voices::InsertCopy>>,
) -> Option<&mut Box<dyn InsertEffect>> {
    c.as_mut().filter(|_| on).map(|c| &mut c.ins)
}

/// This fork: a channel's copy of a second insert on `b`, `wet` of 127 heard ([`mix_wet`]);
/// its faults are dropped and it leaves the stack word as it is.
fn run_copy(
    ins: &mut Box<dyn InsertEffect>,
    b: &mut Block,
    wet: u8,
    ctx: &BlockContext,
    alt: Option<Alt>,
    mem: AltMem,
) {
    let dry = (wet < WET_FULL).then_some(*b);
    run_insert(ins, b, ctx, alt, mem);
    let _ = ins.faulted();
    if let Some(dry) = &dry {
        mix_wet(b, dry, wet);
    }
}

/// This fork: an insert's first three controllers, a distortion's ENABLED, AMOUNT and SHAPE
/// ([`crate::dist`]), a compressor's ENABLED, AMOUNT and THRESHOLD ([`crate::comp`]); 0 for a
/// placeholder.
fn ins_params(ins: &dyn InsertEffect) -> [u8; 3] {
    let l = ins.live();
    [0, 1, 2].map(|i| l.get(i).copied().unwrap_or(0))
}

/// This fork: what is heard in place of an insert: a DIST's kind other than the classic
/// ([`crate::dist_kinds`]), a COMP's OTT ([`crate::ott`]).
#[derive(Clone, Copy, Debug)]
enum Alt {
    Kind(u8),
    Ott,
}

/// This fork: the insert (0 DIST, 1 PCF, 2 COMP) effect `fx` of a slot is; none for a send.
fn insert_index(fx: u8) -> Option<usize> {
    [FX_DIST, FX_PCF, FX_COMP].iter().position(|&f| f == fx)
}

/// This fork: the slot that holds the `inst`th (0 the first) of effect `fx`.
fn slot_of(slots: &[u8; 4], fx: u8, inst: usize) -> Option<usize> {
    slots
        .iter()
        .enumerate()
        .filter(|x| *x.1 == fx)
        .nth(inst)
        .map(|x| x.0)
}

/// The alternative of insert k (0 DIST, 1 PCF, 2 COMP) given its DIST kind and its OTT.
fn alt_of(k: usize, kind: u8, ott: u8) -> Option<Alt> {
    match k {
        0 if kind != crate::dist_kinds::CLASSIC => Some(Alt::Kind(kind)),
        2 if ott != 0 => Some(Alt::Ott),
        _ => None,
    }
}

/// A bus's memory of the alternatives.
struct AltMem<'a> {
    kind: &'a mut crate::dist_kinds::KindFx,
    ott: &'a mut crate::ott::Ott,
}

/// Alternative `alt` on `b`, the insert's controllers `params` ([`ins_params`]).
fn run_alt(alt: Alt, params: [u8; 3], mem: AltMem, b: &mut Block) {
    let [on, x, y] = params;
    match alt {
        Alt::Kind(k) => mem.kind.process(k, on != 0, x, y, b),
        Alt::Ott => mem.ott.process(on != 0, x, y, b),
    }
}

/// This fork: insert `ins` on `b`. With an alternative ([`Alt`]) the insert runs on a copy of
/// the bus (its meter and its counters as ever) and the alternative, with memory `mem`, on the
/// bus.
fn run_insert(
    ins: &mut Box<dyn InsertEffect>,
    b: &mut Block,
    ctx: &BlockContext,
    alt: Option<Alt>,
    mem: AltMem,
) {
    match alt {
        Some(alt) => {
            let mut scratch = *b;
            ins.process(&mut scratch, ctx);
            run_alt(alt, ins_params(&**ins), mem, b);
        }
        None => ins.process(b, ctx),
    }
}

/// This fork: an insert's output `wet` (in place) mixed with its input `dry`, `amount` of 127
/// the insert's ([`MixerParams::wet`]).
fn mix_wet(wet: &mut Block, dry: &Block, amount: u8) {
    let w = amount.min(WET_FULL) as f64 / WET_FULL as f64;
    for (x, &d) in wet.iter_mut().zip(dry.iter()) {
        *x = st(d as f64 + (*x as f64 - d as f64) * w);
    }
}

fn live_value(
    devices: &mut Devices,
    globals: &song::Globals,
    d: song::Device,
    ctrl: u8,
) -> Option<u8> {
    match d {
        song::Device::Mixer => {
            let m = &devices.mixer.live;
            match ctrl {
                1 => Some(m.comp_id),
                2 => Some(m.pcf_id),
                TEMPO => Some(tempo_value(globals.tempo)),
                SHUFFLE => Some(globals.shuffle),
                _ if is_fork_mixer(ctrl) => m.fork(ctrl),
                5..=28 => {
                    let p = &m.channels[((ctrl - 5) / 6) as usize];
                    match (ctrl - 5) % 6 {
                        1 => Some(p.level),
                        2 => Some(p.pan),
                        3 => Some(p.send),
                        4 => Some(p.dist),
                        _ => None,
                    }
                }
                _ => None,
            }
        }
        song::Device::Tr909 => devices
            .device_mut(d)
            .live()
            .get(crate::tr909::internal_index(ctrl as usize))
            .copied(),
        _ => {
            let dev = devices.device_mut(d);
            dev.fork_param(ctrl)
                .or_else(|| dev.live().get(ctrl as usize).copied())
        }
    }
}

/// The float-to-int16 conversion of `sub_100139E0` (0x10013C4E): `x = f * 32768` in f64,
/// clamped to the f32 constants 32767 and -32768 (a NaN takes the lower bound), truncated
/// toward zero (`fistp` under a truncating control word).
pub fn to_i16(f: f32) -> i16 {
    let x = f as f64 * SCALE;
    let x = if x > CLAMP_HI as f64 {
        CLAMP_HI as f64
    } else if x.is_nan() || x < CLAMP_LO as f64 {
        CLAMP_LO as f64
    } else {
        x
    };
    x as i64 as i16
}

/// What top-level msg 53 finds when it makes a song current (`sub_1001BDA4`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activation {
    /// Another song was current: in the app always ("Untitled song" exists from the start, and
    /// an opened song replaces it), and in rbhost by default.
    ReplacesCurrent {
        /// The current song's play flag (`sub_10013DA0()+1`, its globals byte 1 at
        /// `song+0x159`, set by play 0x1001F80A and cleared by stop 0x100218CA), tested at
        /// 0x1001BDC7. `false` in every corpus capture: the untitled song is never played.
        current_playing: bool,
    },
    /// No song was current (rbhost `--no-untitled`).
    NoneCurrent,
}

/// The song object as `SafeSoundCallback` drives it.
pub struct Engine {
    pub frame: Frame,
    pub output: OutputState,
    /// `unk_100E012C`, `unk_100F012C`: the float output of the current call.
    out: [Box<[f32; MAX_FRAMES]>; 2],
    /// Not in the original: the render calls that ended in a [`Fault`].
    fault: Option<FaultRecord>,
    /// Not in the original: the batch [`Engine::load`] stopped at.
    refused: Option<LoadRefused>,
}

fn zero_buf() -> Box<[f32; MAX_FRAMES]> {
    vec![0.0; MAX_FRAMES]
        .into_boxed_slice()
        .try_into()
        .ok()
        .unwrap()
}

fn block_mut(buf: &mut [f32], at: usize) -> &mut Block {
    (&mut buf[at..at + BLOCK]).try_into().unwrap()
}

impl Engine {
    /// A new song as the ctor `sub_10011350` leaves it: the constructor state, every device's
    /// slot 7 then slot 8 with its own track ([`SongDevice::init_track`], 0x10011941 and
    /// 0x10011985), the tempo 140000 (`sub_1001FCD0`, 0x100119BF), a locate to 0 (0x100119CC,
    /// which relocates every device), then one mixer update with the mixer device's default
    /// parameters (0x100119D4).
    pub fn new(tables: Arc<Tables>, devices: Devices) -> Self {
        let mut e = Engine::with_state(tables, devices, EngineState::default());
        let f = &mut e.frame;
        for d in song::Device::ALL {
            f.devices
                .device_mut(d)
                .init_track(&mut f.seq.track_mut(d.id() as usize));
        }
        f.seq.set_tempo(140_000);
        f.seq.locate(0, &mut f.devices);
        f.mixer_update();
        e
    }

    /// A song with an explicit frame state, the sequencer's ctor state and no constructor
    /// update.
    pub fn with_state(tables: Arc<Tables>, devices: Devices, state: EngineState) -> Self {
        let mut frame = Frame::new(tables, devices);
        frame.state = state.mixer;
        Engine {
            frame,
            output: state.output,
            out: [zero_buf(), zero_buf()],
            fault: None,
            refused: None,
        }
    }

    /// The faults of the render calls so far: the first, and how many calls faulted. A faulting
    /// call leaves its int16 buffer as the caller had it, as the original does.
    pub fn fault(&self) -> Option<&FaultRecord> {
        self.fault.as_ref()
    }

    /// The batch the last [`Engine::load`] stopped at, if the pool refused one.
    pub fn load_refused(&self) -> Option<&LoadRefused> {
        self.refused.as_ref()
    }

    /// The song load's messages (`docs/song_load.md` section 2, steps 5 and 6), in order: msg
    /// 36, the msg-41 device blocks of the song's [`song::LoadForm`] in the exe's order (for a
    /// 1.x song then the 909's msg 74), the msg-37 batches of [`song::Song::batches`], then
    /// msg 32. None of them runs a mixer update.
    ///
    /// A batch the pool refuses ([`crate::seq::Sequencer::add_events`]) ends the load there, as
    /// the exe's `XOutOfMemory` does: no later batch and no msg 32. The engine keeps the events
    /// of the batches before it, as the DLL's song does (the exe never closes that song,
    /// `docs/original_bugs.md` OB-20); the exe opens no window for it, so the caller should not
    /// play it. The refusal is returned and kept ([`Engine::load_refused`]).
    pub fn load(&mut self, song: &song::Song) -> Result<(), LoadRefused> {
        self.refused = None;
        self.set_globals(&song.globals);
        for &d in song.form.device_blocks() {
            self.device_data(d, &song.device_payload(d));
        }
        if song.form == song::LoadForm::Rb1x {
            // 909 msg 74 {0, 0} (0x1002BF12): the live enabled byte, then the record hook,
            // which does nothing with record off
            self.set_param(song::Device::Tr909, 0, 0);
        }
        // the batches, then what they leave of each track as one more batch
        let rest = (0..song.tracks.len()).map(|t| (t, usize::MAX));
        let plan = song
            .batches
            .iter()
            .map(|b| (b.track as usize, b.len as usize));
        let mut sent = [0usize; 9];
        for (t, len) in plan.chain(rest) {
            let left = &song.tracks[t][sent[t]..];
            let batch = &left[..len.min(left.len())];
            // sub_436B6F and sub_430163 send no batch without events
            if batch.is_empty() {
                continue;
            }
            let free = self.frame.seq.free_nodes();
            if !self.frame.seq.add_events(t, batch) {
                let r = LoadRefused {
                    track: t as u8,
                    first: sent[t] as u32,
                    count: batch.len() as u32,
                    free: free as u32,
                };
                self.refused = Some(r);
                return Err(r);
            }
            sent[t] += batch.len();
        }
        self.relocate();
        Ok(())
    }

    /// Song msg 36, 0x100126B2: the global struct, applied field by field in this order: song
    /// mode, play or stop, record, loop on, tempo, locate, loop start, loop end, shuffle, then
    /// the stores of byte 21 (`+0x16D`, the sound model) and byte 22 (`+0x16E`).
    pub fn set_globals(&mut self, g: &song::Globals) {
        let f = &mut self.frame;
        let (seq, d) = (&mut f.seq, &mut f.devices);
        seq.set_song_mode(g.song_mode, d);
        if g.play == 0 {
            seq.stop(d);
        } else {
            seq.play(d);
        }
        seq.set_record(g.byte2, d);
        seq.set_loop_on(g.loop_on);
        seq.set_tempo(g.tempo);
        seq.locate(g.locate as i32, d);
        seq.set_loop_start(g.loop_start);
        seq.set_loop_end(g.loop_end);
        seq.set_shuffle(g.shuffle);
        seq.globals.vintage = g.vintage;
        seq.globals.byte22 = g.byte22;
        f.vintage = g.is_vintage();
        let v = f.vintage;
        f.devices.for_each(|d| d.set_sound_model(v));
    }

    /// Song msg 41 (0x1001285E): device `d`'s data block, with the current song mode.
    pub fn device_data(&mut self, d: song::Device, payload: &[u8]) {
        let f = &mut self.frame;
        let song_mode = f.seq.globals.song_mode != 0;
        f.devices.device_mut(d).data(payload, song_mode);
    }

    /// Song msg 32 (0x10012526): locate to the current tick, which chases the tracks in song
    /// mode and relocates the devices.
    pub fn relocate(&mut self) {
        let f = &mut self.frame;
        let t = f.seq.tick_pos();
        f.seq.locate(t, &mut f.devices);
    }

    /// Top-level msg 53, `sub_1001BDA4`, making this song the pending one (0x1001BDB6) and, unless
    /// the current song is playing, the current one.
    pub fn activate(&mut self, a: Activation) {
        match a {
            // 0x1001BDC7..0x1001BDCC: the current song is playing, so the routine returns at
            // 0x1001BE03 with no slot 6 and no switch; the switch is made later by
            // `sub_1001BE74`, when the pending song is played (msg 35 `{1,1}`, `sub_1001BF50`) or
            // on a MIDI Start (`sub_1001C524`). The engine holds one song, so this arm leaves the
            // new song not current; the real-time player (`orb-player`) models the switch
            // (docs/export_state.md §3)
            Activation::ReplacesCurrent {
                current_playing: true,
            } => {}
            // 0x1001BDD0: the old song's slot 6 (`sub_10013D40`); of it only the delay's
            // 0x100100E0 reaches this song: it refills the process-global delay line and sets
            // its gate. Every delay's slot 6 does only that, so this song's delay stands in for
            // the old one's ([`crate::delay::Delay`] refills [`ProcessState`]'s line).
            Activation::ReplacesCurrent {
                current_playing: false,
            } => self.frame.devices.delay.silence(),
            // 0x1001BDF3: slot 6 on this song's own devices
            Activation::NoneCurrent => self.frame.devices.silence_all(),
        }
    }

    /// The process globals of this song's devices.
    pub fn process_state(&self) -> &ProcessState {
        &self.frame.devices.process
    }

    pub fn state(&self) -> EngineState {
        EngineState {
            mixer: self.frame.state.clone(),
            output: self.output.clone(),
        }
    }

    /// `sub_100139E0(song, buf, n)`: renders `n` frames (clamped to 16384) of interleaved int16
    /// stereo into `buf[..2n]`, through the leftover block. A call with `n = 0` renders nothing
    /// but drops a pending leftover (`L` becomes `L - 64`).
    pub fn render(&mut self, buf: &mut [i16], n: usize) {
        let n = n.min(MAX_FRAMES);
        // 0x10013A5E: the song's try-lock, before the leftover and the first block
        self.frame.stack_word = Some(LOCK_WORD);
        let [ol, or] = &mut self.out;
        let lp = self.output.leftover_pos;
        let mut pos = 0usize;
        let mut rem = n as i32;
        if lp > 0 {
            // 0x10013AE6: samples L..63 of the leftover block first, refilled with the guard
            let lp = lp as usize;
            for (o, lo) in [&mut **ol, &mut **or]
                .into_iter()
                .zip(self.output.leftover.iter_mut())
            {
                o[..BLOCK - lp].copy_from_slice(&lo[lp..]);
                lo[lp..].fill(GUARD);
            }
            pos = BLOCK - lp;
            rem -= pos as i32;
        }
        while rem > 0 {
            let whole = rem > 63;
            let done = if whole {
                self.frame.out_end = Some(OUT_RIGHT + 4 * (pos + BLOCK - 1) as i32);
                self.frame
                    .block(block_mut(&mut ol[..], pos), block_mut(&mut or[..], pos))
            } else {
                // 0x10013BAA: the partial block is rendered whole into the leftover block
                self.frame.out_end = None;
                let [ll, lr] = &mut self.output.leftover;
                self.frame.block(ll, lr)
            };
            if let Err(f) = done {
                // a fault ([`Fault`]): the call ends here, before the leftover position is
                // stored (0x10013BBA) and before the int16 conversion, so `buf` keeps what the
                // caller had in it
                let block = self.frame.blocks - 1;
                let r = self.fault.get_or_insert(FaultRecord {
                    first: f,
                    block,
                    calls: 0,
                });
                r.calls += 1;
                return;
            }
            if !whole {
                break;
            }
            pos += BLOCK;
            rem -= BLOCK as i32;
        }
        self.output.leftover_pos = rem;
        if rem > 0 {
            let k = rem as usize;
            for (o, lo) in [&mut **ol, &mut **or]
                .into_iter()
                .zip(self.output.leftover.iter_mut())
            {
                o[pos..pos + k].copy_from_slice(&lo[..k]);
                lo[..k].fill(GUARD);
            }
        }
        for i in 0..n {
            buf[2 * i] = to_i16(ol[i]);
            buf[2 * i + 1] = to_i16(or[i]);
        }
    }

    /// Song msg 35 `{1,0}` (`sub_1001E100`).
    pub fn stop(&mut self) {
        let f = &mut self.frame;
        f.seq.stop(&mut f.devices);
    }

    /// Song msg 35 `{8,tick}` (`sub_1001BF70`; the u32 is used as a signed tick).
    pub fn locate(&mut self, tick: u32) {
        let f = &mut self.frame;
        f.seq.locate(tick as i32, &mut f.devices);
    }

    /// This fork (not a message of the original): where the arranger's song starts
    /// ([`crate::seq::Sequencer::start_at`]).
    pub fn start_at(&mut self, tick: u32) {
        let f = &mut self.frame;
        f.seq.start_at(tick as i32, &mut f.devices);
    }

    /// Song msg 35 `{1,1}` (`sub_1001BF50`).
    pub fn play(&mut self) {
        let f = &mut self.frame;
        f.seq.play(&mut f.devices);
    }

    /// The song's play flag (`song+0x159`, globals byte 1): what msg 53 and `sub_1001BE74` test
    /// on the current song.
    pub fn playing(&self) -> bool {
        self.frame.seq.globals.play != 0
    }

    /// `sub_100218A0`: the stop of `sub_1001BE74`'s song switch, without the bar locate of msg
    /// 35 `{1,0}`: when playing, clear the play flag and run slot 4; prune every track; in song
    /// mode chase every track to the current tick.
    pub fn halt(&mut self) {
        let f = &mut self.frame;
        f.seq.halt(&mut f.devices);
    }

    /// Song msg 19 `{u16 mod}`, the mod change of the Mods menu (`docs/rbm.md` section 14):
    /// the DLL defers it to its idle loop (top-level msg 78, 0x10011F67 → 0x1001D7B9 →
    /// `sub_10012940`), finds the loaded mod by id (`sub_1001A860`) and runs `sub_10011D84`:
    /// the song's mod pointer (`+0x174`), then the TR-808 (slot 6 and its table) and the
    /// TR-909 (the same), in that order. Nothing else changes: no new song, the transport,
    /// position and play state, the 303s, the effects, the mixer and the shared delay line
    /// stay as they are. What the drum machines let go of goes into `retired`.
    pub fn set_samples(&mut self, samples: &Arc<SampleSet>, retired: &mut Retired) {
        let d = &mut self.frame.devices;
        d.channels[2].set_samples(samples, retired);
        d.channels[3].set_samples(samples, retired);
    }

    /// This fork (the FLIP faces' KIT menu, not a message of the original): only the 808
    /// ([`song::Device::Tr808`]) or only the 909 takes `samples`, as [`Engine::set_samples`]
    /// gives them to both. Other devices: nothing.
    pub fn set_samples_of(
        &mut self,
        dev: song::Device,
        samples: &Arc<SampleSet>,
        retired: &mut Retired,
    ) {
        let c = match dev {
            song::Device::Tr808 => 2,
            song::Device::Tr909 => 3,
            _ => return,
        };
        self.frame.devices.channels[c].set_samples(samples, retired);
    }

    /// Song msg 35 `{0,m}` (`sub_1001FBE0`): song mode (1) or pattern mode (0).
    pub fn set_song_mode(&mut self, mode: u8) {
        let f = &mut self.frame;
        if f.shared_modes && f.seq.globals.song_mode != mode {
            if mode != 0 {
                // this fork: the panel's settings become the song's start values (its tracks'
                // events at tick 0), which song mode chases from
                for d in song::Device::ALL {
                    let i = d.id() as usize;
                    let starts: Vec<u8> = f
                        .seq
                        .events(i)
                        .iter()
                        .filter(|e| e.tick == 0)
                        .map(|e| e.ctrl)
                        .collect();
                    let arranged = f.seq.arranged(i);
                    for ctrl in starts {
                        // an arranged song's first bar is the song's, not the panel's
                        // (nor is an automation's start)
                        if (arranged && ctrl < 2) || f.seq.automated(i, ctrl) {
                            continue;
                        }
                        if let Some(v) = live_value(&mut f.devices, &f.seq.globals, d, ctrl) {
                            f.seq.track_mut(i).insert(0, ctrl, v);
                        }
                    }
                }
                // the tracks changed: the player hands the app the new copies (its save and
                // export take them)
                f.seq.revision += 1;
            } else {
                // this fork: leaving song mode keeps its settings: the pattern-mode copies take
                // the live values first, so the restore puts back what plays now (an arranged
                // song's bars are no setting: the pattern and the on switch stay pattern mode's)
                for d in song::Device::ALL {
                    if f.seq.arranged(d.id() as usize) {
                        let dev = f.devices.device_mut(d);
                        for ctrl in 0..2 {
                            if let Some(&v) = dev.pattern_params().get(ctrl) {
                                dev.set_param(ctrl as u8, v);
                            }
                        }
                    }
                    // what the song moves goes back to its start, not to where the song is
                    let i = d.id() as usize;
                    let mut start = [0xFF; crate::seq::CTRLS];
                    let mut moved = [false; crate::seq::CTRLS];
                    for e in f.seq.events(i) {
                        if e.tick <= 0 {
                            start[e.ctrl as usize] = e.value;
                        } else if crate::seq::automates(d, e.ctrl) {
                            moved[e.ctrl as usize] = true;
                        }
                    }
                    for (c, &v) in start.iter().enumerate() {
                        if moved[c] && v != 0xFF {
                            f.seq.set(d, c as u8, v, &mut f.devices);
                        }
                    }
                }
                f.devices.for_each(|d| d.set_song_mode(true));
            }
        }
        f.seq.set_song_mode(mode, &mut f.devices);
    }

    /// Song msg 35 `{2,v}` (`sub_10021194`): record on (non-zero) or off. Off while on merges
    /// every track's recording and, in song mode, chases ([`crate::seq::Sequencer::set_record`]).
    pub fn set_record(&mut self, v: u8) {
        let f = &mut self.frame;
        f.seq.set_record(v, &mut f.devices);
    }

    /// Globals byte 2: record is on.
    pub fn recording(&self) -> bool {
        self.frame.seq.globals.byte2 != 0
    }

    /// Song msg 35 `{3,v}`: the loop switch.
    pub fn set_loop_on(&mut self, v: u8) {
        self.frame.seq.set_loop_on(v);
    }

    /// Song msg 35 `{4,v}`: the tempo, BPM*1000. This fork: song mode records it.
    pub fn set_tempo(&mut self, v: u32) {
        self.record_fork(TEMPO, tempo_value(v));
        self.frame.seq.set_tempo(v);
    }

    /// Song msg 35 `{12,v}`: the loop start in ticks.
    pub fn set_loop_start(&mut self, v: u32) {
        self.frame.seq.set_loop_start(v);
    }

    /// Song msg 35 `{16,v}`: the loop end in ticks.
    pub fn set_loop_end(&mut self, v: u32) {
        self.frame.seq.set_loop_end(v);
    }

    /// Song msg 35 `{20,v}`: the shuffle amount. This fork: song mode records it.
    pub fn set_shuffle(&mut self, v: u8) {
        self.record_fork(SHUFFLE, v.min(127));
        self.frame.seq.set_shuffle(v);
    }

    /// Song msg 35 `{21,v}`: the sound-model byte (`song+0x16D`; the menu's "Vintage ReBirth
    /// Synth Sound", `docs/song_load.md` section 3), stored as msg 36 stores it; the 303s read
    /// it at note-on, note-off and in their audio, the mixer update in its send.
    pub fn set_vintage(&mut self, v: u8) {
        let f = &mut self.frame;
        f.seq.globals.vintage = v;
        f.vintage = v != 0;
        let on = f.vintage;
        f.devices.for_each(|d| d.set_sound_model(on));
    }

    /// This fork (not a message of the original): the 303s play the "Analog 303" sound
    /// ([`crate::analog303`]) instead of the one the sound-model byte chooses, which stays as
    /// it is (the mixer still reads it).
    pub fn set_analog(&mut self, on: bool) {
        self.frame.analog = on;
        self.frame.devices.for_each(|d| d.set_analog(on));
    }

    /// This fork: the "Analog 303" sound, while it plays, is the "Analog 303 Opti": its notes
    /// start with a click.
    pub fn set_opti(&mut self, on: bool) {
        self.frame.opti = on;
        self.frame.devices.for_each(|d| d.set_opti(on));
    }

    /// Slot 11 of device `d` with controller `ctrl` (`sub_10012B40`): what a track event does.
    /// The panel's knob and switch messages store as slot 11 does and then call the record hook
    /// (`Engine::device_param` and its siblings in [`edit`]); this does not.
    pub fn set_param(&mut self, d: song::Device, ctrl: u8, value: u8) {
        self.frame.devices.device_mut(d).set_param(ctrl, value);
    }

    /// Song msg 33, `sub_10014140`: the master's current gain and peaks to 0, the send buses to
    /// the guard, the leftover blocks to 0 (not its position), then slot 5 on every device.
    /// The three send buses are `song+0x160C + 0x100k`, one per send-effect slot registered by
    /// `sub_100140B4` (bus pointers `song+0x1FC + 4k`, count `song+0x1E8`); the ctor registers
    /// only the delay, so buses 1 and 2 (`+0x170C`, `+0x180C`) are never read and are not
    /// modelled.
    pub fn reset(&mut self) {
        let s = &mut self.frame.state;
        s.master = 0.0;
        s.master_peak = [0.0; 2];
        s.send = [GUARD; BLOCK];
        self.output.leftover = [[0.0; BLOCK]; 2];
        self.frame.devices.reset_all();
        // this fork: the channels' copies of the inserts start anew from the reset ones
        self.frame.copies = Default::default();
        self.frame.copies_b = Default::default();
        self.frame.chains = Default::default();
        self.frame.meters_b = [0; 4];
        for eq in &mut self.frame.eqs {
            eq.silence();
        }
        self.frame.duckers = Default::default();
        for fx in self.frame.kinds.iter_mut().flatten().flatten() {
            fx.silence();
        }
        for fx in self.frame.otts.iter_mut().flatten().flatten() {
            fx.silence();
        }
        // the chorus, the flanger and the phaser start anew
        self.frame.mods = Default::default();
        self.frame.mod_bus = [[[0.0; BLOCK]; 2]; 3];
        self.frame.meters_mod = [[0; 2]; 3];
        // and the reverbs
        self.frame.rvrb = Default::default();
        self.frame.rvrb_bus = [[0.0; BLOCK]; 2];
        self.frame.meters_rvrb = [0; 2];
        // and the pitch shifter
        self.frame.shift = None;
        self.frame.shift_bus = [0.0; BLOCK];
        self.frame.meters_shift = 0;
        // and GLTCH's steps
        self.frame.glitch_clock = Default::default();
        self.frame.glitches = Default::default();
        self.frame.meters_glitch = [0; crate::glitch::COUNT];
        self.frame.glitch_at = [None; crate::glitch::COUNT];
        // and the second delay's line
        if let Some(d) = &mut self.frame.delay_b {
            d.silence();
        }
    }
}
