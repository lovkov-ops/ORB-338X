//! The note of a 303 key in pitch mode, heard (this fork): the original makes no sound when a
//! key is pressed, the note is heard only when its step plays. Here, while the song is stopped,
//! a key pressed in pitch mode is played once: the song as the panel shows it is loaded into a
//! second engine of its own, the 303's selected pattern there gets the note on its first step
//! and rests after it, every other mixer channel is muted, and half a second of pattern-mode
//! playback is rendered. The player plays that as its preview sample (the one the mod's startup
//! sound uses), mixed after the song, so the song and the running engine are not touched.
//!
//! A click on a drum machine's instrument button (the legend over its steps) plays that drum
//! the same way, at any time: one hit of the instrument on the first step, with the knobs as
//! they are and the kit that plays (`render_drum`).

use std::sync::Arc;

use orb_engine::frame::export::REALTIME_FRAMES;
use orb_engine::frame::{Activation, Devices, Engine};
use orb_engine::frame::{MASTER, MUTE};
use orb_engine::samples::SampleSet;
use orb_engine::song::{Device, ForkTrack, Song};
use orb_engine::tables::Tables;

use crate::app::App;
use crate::model::Step303;

/// How long the heard note is, in frames (44100 a second): the step and the tail of its decay.
pub const FRAMES: usize = 26_460;
/// How long a heard drum hit is: long enough for a cymbal's tail.
pub const DRUM_FRAMES: usize = 66_150;

/// How much of a heard drum's end is faded out.
const FADE: usize = 8_820;

/// How long the stopped engine runs before a heard note or drum, in frames (128 blocks of 64):
/// the mixer reaches its channels' levels in small steps, one a block, so without it a muted
/// channel's drums are heard in the first tenth of a second (a 909 BD under an 808 hi-hat).
const SETTLE_FRAMES: usize = 128 * 64;

/// `engine`'s pattern-mode playback from the start, `frames` long, mono (left and right
/// averaged), after the mixer has settled.
fn play_mono(engine: &mut Engine, frames: usize) -> Vec<i16> {
    let mut buf = vec![0i16; 2 * REALTIME_FRAMES];
    for _ in 0..SETTLE_FRAMES / REALTIME_FRAMES {
        engine.render(&mut buf, REALTIME_FRAMES);
    }
    engine.locate(0);
    engine.play();
    let mut out = Vec::with_capacity(frames);
    while out.len() < frames {
        let n = REALTIME_FRAMES.min(frames - out.len());
        engine.render(&mut buf, n);
        out.extend(
            buf[..2 * n]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|[l, r]| ((*l as i32 + *r as i32) / 2) as i16),
        );
    }
    engine.stop();
    out
}

/// Renders one hit of drum `inst` (the panel's instrument index, 1 BD .. 11; 0 the accent,
/// which makes no sound of its own: None) of the 808 (`is808`) or the 909, as the first step of
/// its pattern `pattern` of `song`, the other channels muted, with the drum `samples` of the
/// kit that plays, the step with what it has of its `own`: mono, [`DRUM_FRAMES`] long.
pub fn render_drum(
    tables: Arc<Tables>,
    samples: Option<Arc<SampleSet>>,
    song: &Song,
    is808: bool,
    pattern: u8,
    inst: usize,
    own: u16,
) -> Option<Vec<i16>> {
    if inst == 0 || inst >= 12 {
        return None;
    }
    let mut engine = Engine::new(tables, Devices::implemented(samples));
    engine.load(song).ok()?;
    engine.activate(Activation::ReplacesCurrent {
        current_playing: false,
    });
    // this fork's settings, the effects and the FLIP faces' lamps and pans
    orb_engine::frame::export::apply_fork(&mut engine, song);
    engine.stop();
    engine.set_song_mode(0);
    let (dev, channel) = if is808 {
        (Device::Tr808, 2)
    } else {
        (Device::Tr909, 3)
    };
    for s in 0..16u8 {
        let mut bytes = [0u8; 12];
        if s == 0 {
            bytes[inst] = 1;
        }
        engine.step(dev, pattern, s, &bytes);
    }
    engine.step_own(dev, pattern, 0, inst as u8, own);
    engine.pattern_field(dev, pattern, 1, 16);
    engine.device_param(dev, 1, pattern);
    for c in 0..4u8 {
        engine.mixer_channel(c, 0, (c == channel) as u8);
    }
    Some(play_mono(&mut engine, DRUM_FRAMES))
}

/// Renders 303 `synth`'s `step` as the first step of its pattern `pattern` of `song`, the other
/// channels muted, with the "Analog 303" or the "Ladder 303" sound when the song has it: mono int16
/// (left and right averaged), [`FRAMES`] long. None when the engine
/// refuses the song.
pub fn render_note(
    tables: Arc<Tables>,
    song: &Song,
    synth: usize,
    pattern: u8,
    step: Step303,
    (analog, ladder): (bool, bool),
) -> Option<Vec<i16>> {
    // a 303 plays no drum sample: the engine's silent placeholders are enough
    let mut engine = Engine::new(tables, Devices::implemented(None));
    engine.load(song).ok()?;
    engine.activate(Activation::ReplacesCurrent {
        current_playing: false,
    });
    engine.stop();
    engine.set_song_mode(0);
    engine.set_analog(analog);
    engine.set_ladder(ladder);
    // a song file may hold a selection past 31 (the panel and the player keep 31): the
    // other rows tick too, and their arrays have 32 patterns
    for d in [
        Device::Tb303_1,
        Device::Tb303_2,
        Device::Tr808,
        Device::Tr909,
    ] {
        if song.device_payload(d)[1] > 31 {
            engine.device_param(d, 1, 31);
        }
    }
    let dev = if synth == 0 {
        Device::Tb303_1
    } else {
        Device::Tb303_2
    };
    // the note on step 1, rests after it, in a pattern long enough not to repeat it
    let bytes = |s: Step303, rest: bool| {
        [
            s.note,
            s.slide as u8,
            s.accent as u8,
            s.up as u8,
            s.down as u8,
            rest as u8,
        ]
    };
    for s in 0..16u8 {
        let b = if s == 0 {
            bytes(step, false)
        } else {
            bytes(Step303::default(), true)
        };
        engine.step(dev, pattern, s, &b);
    }
    engine.pattern_field(dev, pattern, 1, 16);
    engine.device_param(dev, 1, pattern);
    for c in 0..4u8 {
        engine.mixer_channel(c, 0, (c as usize == synth) as u8);
    }
    Some(play_mono(&mut engine, FRAMES))
}

impl App {
    /// A click on a drum machine's instrument button: the drum is heard (any time, the song
    /// playing or not), as a step with its `own` (0: as the panel). Nothing for the accent or
    /// without a player.
    pub(crate) fn audition_drum(&mut self, is808: bool, inst: usize, own: u16) {
        if inst == 0 || self.link.is_none() || std::mem::take(&mut self.heard_early) {
            return;
        }
        let Ok(mut song) = self.song_with_fork() else {
            return;
        };
        // heard whatever SOLO and MUTE say
        let lamp = |t: &ForkTrack| t.device == Device::Mixer && (MUTE..MASTER).contains(&t.ctrl);
        song.fork_tracks.retain(|t| !lamp(t));
        for mix in &mut song.voice_mix {
            mix.silent = [false; 12];
        }
        // and whole, whatever the GLTCHes' steps do to the song
        for g in &mut song.glitch {
            g.on = false;
        }
        let on = |t: &ForkTrack| {
            t.ctrl == orb_engine::glitch::ctrl(0, 0) || t.ctrl == orb_engine::glitch::ctrl(1, 0)
        };
        song.fork_tracks
            .retain(|t| !(t.device == Device::Delay && on(t)));
        let tables = self
            .audition_tables
            .get_or_insert_with(|| Arc::new(Tables::new()))
            .clone();
        let row = if is808 { 2 } else { 3 };
        let pattern = self.panel.rows[row].pattern;
        let Some(link) = &mut self.link else {
            return;
        };
        let dev = if is808 { Device::Tr808 } else { Device::Tr909 };
        let kit = link.kit_of(dev);
        if let Some(mut audio) = render_drum(tables, kit, &song, is808, pattern, inst, own) {
            // an effect that goes on does not end in a click
            for (i, s) in audio.iter_mut().rev().enumerate().take(FADE) {
                *s = (f64::from(*s) * i as f64 / FADE as f64) as i16;
            }
            link.preview(&audio);
        }
    }

    /// The song as the panel shows it, for the engine of a heard note or drum.
    fn audition_song(&mut self) -> Option<Song> {
        let bytes = self.song_bytes().ok()?;
        let parsed = rbs::Song::parse(&bytes).ok()?;
        orb_engine::load::convert(&parsed).ok()
    }

    /// A 303 key pressed this frame ([`crate::model::Panel::audition`]): heard while there is a
    /// player; in pitch mode only while the song is stopped, out of it (this fork) at any time.
    pub(crate) fn audition_step(&mut self) {
        let Some((synth, pattern, step, any_time)) = self.panel.audition.take() else {
            return;
        };
        if (self.panel.transport.playing && !any_time) || self.link.is_none() {
            return;
        }
        if std::mem::take(&mut self.heard_early) {
            return;
        }
        let note = self.panel.synth[synth].patterns[pattern as usize][step];
        self.audition_note(synth, pattern, note);
    }

    /// 303 `synth`'s note `note`, heard (a key of the notes' window, notes.rs).
    pub(crate) fn audition_note(&mut self, synth: usize, pattern: u8, note: Step303) {
        if self.link.is_none() || std::mem::take(&mut self.heard_early) {
            return;
        }
        let Some(song) = self.audition_song() else {
            return;
        };
        let tables = self
            .audition_tables
            .get_or_insert_with(|| Arc::new(Tables::new()))
            .clone();
        if let (Some(audio), Some(link)) = (
            render_note(
                tables,
                &song,
                synth,
                pattern,
                note,
                (self.panel.analog, self.panel.ladder),
            ),
            &mut self.link,
        ) {
            link.preview(&audio);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orb_engine::frame::voices::VoiceMix;

    fn song() -> Song {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/songs/shipped/Silent Default Song.rbs");
        let parsed = rbs::Song::parse(&std::fs::read(p).unwrap()).unwrap();
        orb_engine::load::convert(&parsed).unwrap()
    }

    /// The tests that make engines take the fork's global drum-gain switch, which one test
    /// turns on for a moment: they run one at a time, so no engine is made in that moment.
    static DRUM_GAIN: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn drum_gain_lock() -> std::sync::MutexGuard<'static, ()> {
        DRUM_GAIN.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// [`render_note`]'s sound: not the "Analog 303".
    const REBIRTH: (bool, bool) = (false, false);

    fn peak(a: &[i16]) -> i32 {
        a.iter().map(|&s| (s as i32).abs()).max().unwrap_or(0)
    }

    #[test]
    fn a_drum_button_plays_its_drum() {
        let tables = Arc::new(Tables::new());
        let song = song();
        let kit = Some(rbm::standard::builtin_samples());
        // the accent makes no sound of its own
        assert!(render_drum(tables.clone(), kit.clone(), &song, true, 0, 0, 0).is_none());
        for is808 in [true, false] {
            let bd = render_drum(tables.clone(), kit.clone(), &song, is808, 0, 1, 0).unwrap();
            let sd = render_drum(tables.clone(), kit.clone(), &song, is808, 0, 2, 0).unwrap();
            assert_eq!(bd.len(), DRUM_FRAMES);
            assert!(peak(&bd) > 1000, "808 {is808}: BD peak {}", peak(&bd));
            assert!(peak(&sd) > 1000, "808 {is808}: SD peak {}", peak(&sd));
            assert_ne!(bd, sd, "each button its own drum");
        }
    }

    /// (this fork) A step's own alternate sound is the one the panel's switch gives, whatever
    /// the switch says; a step without its own follows it.
    /// The other drum machine is not heard under a hit, though it has a step at the same
    /// place (an 808 hi-hat heard with a 909 BD under it).
    #[test]
    fn a_hit_is_heard_without_the_other_drum_machine() {
        let tables = Arc::new(Tables::new());
        let kit = Some(rbm::standard::builtin_samples());
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/songs/shipped/Silent Default Song.rbs");
        let mut parsed = rbs::Song::parse(&std::fs::read(p).unwrap()).unwrap();
        let alone = orb_engine::load::convert(&parsed).unwrap();
        for st in &mut parsed.tr909.patterns[0].steps {
            st[1] = 1;
        }
        let with_bd = orb_engine::load::convert(&parsed).unwrap();
        let hat = |song: &Song| render_drum(tables.clone(), kit.clone(), song, true, 0, 11, 0);
        let (a, b) = (hat(&alone).unwrap(), hat(&with_bd).unwrap());
        let most = a
            .iter()
            .zip(&b)
            .map(|(x, y)| (*x as i32 - *y as i32).abs())
            .max();
        assert!(most.unwrap() <= 2, "the 909 heard: {most:?}");
    }

    #[test]
    fn a_step_plays_its_own_alternate_sound() {
        let _one_at_a_time = drum_gain_lock();
        let tables = Arc::new(Tables::new());
        let kit = Some(rbm::standard::builtin_samples());
        for (inst, ctrl) in [(3, 11), (4, 14), (5, 17), (6, 19), (7, 21)] {
            let hit = |switch: u8, own: u16| {
                let mut song = song();
                song.tr808.params[ctrl] = switch;
                render_drum(tables.clone(), kit.clone(), &song, true, 0, inst, own).unwrap()
            };
            let (first, alternate) = (hit(1, 0), hit(0, 0));
            assert_ne!(first, alternate, "{inst}");
            for switch in [0, 1] {
                assert!(hit(switch, 1) == first, "{inst}");
                assert!(hit(switch, 2) == alternate, "{inst}");
            }
        }
    }

    /// (this fork) With the fork's drum gains on (the app turns them on at its start), the
    /// drum machines are louder than the original by `DRUM_GAINS`, the hi-hats by
    /// `VOICE_TRIMS` more; off, they are the original's.
    #[test]
    fn the_drum_machines_take_the_forks_gains() {
        let _one_at_a_time = drum_gain_lock();
        let tables = Arc::new(Tables::new());
        // the channels lower, so the louder hit does not reach full scale
        let mut song = song();
        for ch in &mut song.mixer.channels {
            ch.level = 70;
        }
        let kit = Some(rbm::standard::builtin_samples());
        use orb_engine::frame::{DRUM_GAINS, VOICE_TRIMS};
        // the SD, and the hi-hats (CH, and the 808's OH) more
        for (k, is808, inst, more) in [
            (0, true, 2, 1.0),
            (1, false, 2, 1.0),
            (0, true, 11, 1.995),
            (0, true, 10, 1.585),
            (1, false, 8, 1.585),
        ] {
            assert_eq!(VOICE_TRIMS[k][inst], more);
            let render = |on: bool| {
                orb_engine::frame::set_fork_drum_gain(on);
                let a = render_drum(tables.clone(), kit.clone(), &song, is808, 0, inst, 0);
                orb_engine::frame::set_fork_drum_gain(false);
                a.unwrap()
            };
            let (orig, loud) = (render(false), render(true));
            let ratio = peak(&loud) as f64 / peak(&orig) as f64;
            let gain = DRUM_GAINS[k] * more;
            assert!(
                (ratio / gain - 1.0).abs() < 0.02,
                "808 {is808} {inst}: {ratio}"
            );
        }
    }

    /// (this fork) One drum hit of the 808 or the 909 with the drum machine's `mix`, the
    /// distortion on (amount and shape up) and routed for it: the left and right peaks.
    fn stereo_hit(is808: bool, inst: usize, mix: VoiceMix, dist: bool) -> (i32, i32) {
        let out = stereo_hits(is808, inst, mix, dist, &[(0, 0)]);
        let peak = |k: usize| out.iter().map(|s| (s[k] as i32).abs()).max().unwrap();
        (peak(0), peak(1))
    }

    /// [`stereo_hit`]'s sound, with a hit on each of `steps`, with what it has of its own.
    fn stereo_hits(
        is808: bool,
        inst: usize,
        mix: VoiceMix,
        dist: bool,
        steps: &[(u8, u16)],
    ) -> Vec<[i16; 2]> {
        hits_through(is808, inst, mix, steps, |engine, channel| {
            // the channel's distortion switch
            engine.mixer_channel(channel, 4, dist as u8);
            engine.device_param(Device::Distortion, 0, dist as u8);
            engine.device_param(Device::Distortion, 1, 127);
            engine.device_param(Device::Distortion, 2, 127);
        })
    }

    /// The hits' sound, the engine (and the machine's mixer channel) first given its effects.
    fn hits_through(
        is808: bool,
        inst: usize,
        mix: VoiceMix,
        steps: &[(u8, u16)],
        effects: impl Fn(&mut Engine, u8),
    ) -> Vec<[i16; 2]> {
        let _one_at_a_time = drum_gain_lock();
        let tables = Arc::new(Tables::new());
        let song = song();
        let kit = Some(rbm::standard::builtin_samples());
        let mut engine = Engine::new(tables, Devices::implemented(kit));
        engine.load(&song).unwrap();
        engine.activate(Activation::ReplacesCurrent {
            current_playing: false,
        });
        engine.stop();
        engine.set_song_mode(0);
        let (dev, channel) = if is808 {
            (Device::Tr808, 2)
        } else {
            (Device::Tr909, 3)
        };
        for st in 0..16u8 {
            let mut bytes = [0u8; 12];
            let own = steps.iter().find(|s| s.0 == st);
            bytes[inst] = own.is_some() as u8;
            engine.step(dev, 0, st, &bytes);
            engine.step_own(dev, 0, st, inst as u8, own.map_or(0, |s| s.1));
        }
        engine.pattern_field(dev, 0, 1, 16);
        engine.device_param(dev, 1, 0);
        for c in 0..4u8 {
            engine.mixer_channel(c, 0, (c == channel) as u8);
        }
        // the channel's pan in the middle
        engine.mixer_channel(channel, 2, 64);
        effects(&mut engine, channel);
        engine.voice_mix(dev, mix);
        engine.locate(0);
        engine.play();
        let mut buf = vec![0i16; 2 * REALTIME_FRAMES];
        let mut out = Vec::new();
        for _ in 0..DRUM_FRAMES / REALTIME_FRAMES {
            engine.render(&mut buf, REALTIME_FRAMES);
            out.extend_from_slice(buf.as_chunks::<2>().0);
        }
        out
    }

    /// (this fork) A hit with a lamp of its own goes to that slot's effect or around it, whatever
    /// its sound's lamp says; the machine's other hits go as their sounds.
    #[test]
    fn a_hit_takes_its_own_effects_lamps() {
        use orb_engine::step_own::with_lamp;
        for is808 in [true, false] {
            for inst in [1, 2, 5] {
                let mix = |lamps: u8| {
                    let mut m = VoiceMix::default();
                    m.lamps[inst] = lamps;
                    // apart in any case
                    m.pan[11] = 0;
                    m
                };
                let hits =
                    |m: VoiceMix, steps: &[(u8, u16)]| stereo_hits(is808, inst, m, true, steps);
                // the DIST is in the second slot
                let off = with_lamp(0, 1, Some(false));
                let on = with_lamp(0, 1, Some(true));
                let wet = hits(mix(0b1111), &[(0, 0)]);
                let dry = hits(mix(0b1101), &[(0, 0)]);
                assert!(wet != dry, "808 {is808} {inst}");
                assert!(hits(mix(0b1111), &[(0, off)]) == dry);
                assert!(hits(mix(0b1101), &[(0, off)]) == dry);
                assert!(hits(mix(0b1101), &[(0, on)]) == wet);
                assert!(hits(mix(0b1111), &[(0, on)]) == wet);
                // a step of its own splits the machine: as dry with the panel as it starts
                let alone = hits(VoiceMix::default(), &[(0, off)]);
                assert!(alone == dry, "808 {is808} {inst}");
                // two hits, the first or the second with its own
                let step = 44_100 * 60 / 140 / 4;
                let two = hits(mix(0b1111), &[(0, 0), (8, off)]);
                let until = 7 * step;
                assert!(two[..until] == wet[..until], "808 {is808} {inst}");
                let two = hits(mix(0b1111), &[(0, off), (8, 0)]);
                assert!(two[..until] == dry[..until], "808 {is808} {inst}");
            }
        }
    }

    /// (this fork) A drum that is heard goes to the effects as the FLIP face's lamps and the
    /// step's own have it.
    #[test]
    fn a_heard_drum_goes_through_its_effects() {
        use orb_engine::frame::*;
        use orb_engine::step_own::with_lamp;
        let _one_at_a_time = drum_gain_lock();
        let tables = Arc::new(Tables::new());
        let kit = Some(rbm::standard::builtin_samples());
        for (is808, c) in [(true, 2u8), (false, 3)] {
            // a reverb, which only the fork's settings have, in the fourth slot
            let hit = |lit: bool, own: Option<bool>| {
                let mut song = song();
                for (ctrl, value) in [(RVRB, 1), (RVRB_SEND + 2 * c, 100)] {
                    song.fork_tracks.push(ForkTrack {
                        device: Device::Mixer,
                        ctrl,
                        value,
                        events: Vec::new(),
                    });
                }
                if !lit {
                    song.voice_mix[c as usize - 2].lamps[2] = 0b0111;
                }
                let own = with_lamp(0, 3, own);
                render_drum(tables.clone(), kit.clone(), &song, is808, 0, 2, own).unwrap()
            };
            let (wet, dry) = (hit(true, None), hit(false, None));
            assert!(wet != dry, "808 {is808}");
            assert!(hit(true, Some(false)) == dry, "808 {is808}");
            assert!(hit(false, Some(true)) == wet, "808 {is808}");
        }
    }

    /// (this fork) A hit that sounds goes on through its step's own effects when the step follows
    /// the panel again, until the FLIP face's lamp changes.
    #[test]
    fn a_hit_that_sounds_keeps_its_effects_until_the_lamp_changes() {
        use orb_engine::step_own::with_lamp;
        let _one_at_a_time = drum_gain_lock();
        // two sounds' lamps, so that the machine is split in any case
        let mix = |lit: bool| {
            let mut m = VoiceMix::default();
            m.lamps[2] = if lit { 0b1111 } else { 0b1101 };
            m.pan[11] = 0;
            m
        };
        let play = |dev: Device, own: Option<bool>, change: &dyn Fn(&mut Engine)| {
            let c = if dev == Device::Tr808 { 2 } else { 3 };
            let kit = Some(rbm::standard::builtin_samples());
            let mut e = Engine::new(Arc::new(Tables::new()), Devices::implemented(kit));
            e.load(&song()).unwrap();
            e.activate(Activation::ReplacesCurrent {
                current_playing: false,
            });
            e.stop();
            e.set_song_mode(0);
            for st in 0..16 {
                let mut bytes = [0u8; 12];
                bytes[2] = u8::from(st == 0);
                e.step(dev, 0, st, &bytes);
            }
            e.step_own(dev, 0, 0, 2, with_lamp(0, 1, own));
            e.device_param(dev, 1, 0);
            e.mixer_channel(c, 4, 1);
            e.device_param(Device::Distortion, 0, 1);
            e.device_param(Device::Distortion, 1, 127);
            e.device_param(Device::Distortion, 2, 127);
            e.voice_mix(dev, mix(false));
            e.locate(0);
            e.play();
            let mut out = Vec::new();
            let mut buf = vec![0i16; 2 * REALTIME_FRAMES];
            for k in 0..8 {
                if k == 1 {
                    change(&mut e);
                }
                e.render(&mut buf, REALTIME_FRAMES);
                out.extend_from_slice(&buf);
            }
            out
        };
        for dev in [Device::Tr808, Device::Tr909] {
            let wet = play(dev, Some(true), &|_| ());
            let dry = play(dev, None, &|_| ());
            assert!(wet != dry, "{dev:?}");
            let follows = play(dev, Some(true), &|e| e.step_own(dev, 0, 0, 2, 0));
            assert!(follows == wet, "{dev:?}");
            // off as the panel's lamp, which goes on, then off again: at once
            let on = |e: &mut Engine| e.voice_mix(dev, mix(true));
            let (a, b) = (play(dev, Some(false), &on), play(dev, None, &on));
            assert!(a == b && a != dry, "{dev:?}");
        }
    }

    /// (this fork) Every effect, the first and the second of its kind, hears a hit with its own
    /// lamp on as one of a sound whose lamp is on, and does not hear one with its own off.
    #[test]
    fn every_effect_takes_a_hits_own_lamp() {
        use orb_engine::frame::*;
        use orb_engine::step_own::with_lamp;
        // the effects, each in two slots
        let pairs = [
            [FX_RVRB, FX_DELAY],
            [FX_DIST, FX_PCF],
            [FX_CHO, FX_FLA],
            [FX_PHA, FX_RVRB],
        ];
        for (is808, inst) in [(true, 1), (true, 2), (false, 2), (false, 9)] {
            for [a, b] in pairs {
                let slots = [a, b, a, b];
                let effects = |on: usize| {
                    move |e: &mut Engine, c: u8| {
                        for (s, fx) in slots.into_iter().enumerate() {
                            e.mixer_global(SLOT + s as u8, fx);
                        }
                        let inst = (on / 2) as u8;
                        match slots[on] {
                            FX_RVRB => {
                                e.mixer_global(RVRB + 5 * inst, 1);
                                e.mixer_global(RVRB_SEND + 2 * c + inst, 100);
                            }
                            FX_DELAY if inst == 0 => {
                                e.device_param(Device::Delay, 0, 1);
                                e.mixer_channel(c, 3, 100);
                            }
                            FX_DELAY => {
                                e.mixer_global(DELAY_B, 1);
                                e.mixer_global(SEND_B + c, 100);
                            }
                            FX_DIST if inst == 0 => {
                                e.device_param(Device::Distortion, 0, 1);
                                e.device_param(Device::Distortion, 1, 120);
                                e.mixer_channel(c, 4, 1);
                            }
                            FX_PCF if inst == 0 => {
                                e.device_param(Device::Pcf, 0, 1);
                                e.mixer_global(2, c + 1);
                                e.mixer_global(MORE + 2 * c, 1);
                            }
                            FX_DIST => {
                                e.mixer_global(DIST_B, 1);
                                e.mixer_global(WET_B + 3 * c, 127);
                            }
                            FX_PCF => {
                                e.mixer_global(PCF_B, 1);
                                e.mixer_global(WET_B + 3 * c + 1, 127);
                            }
                            fx => {
                                let k = fx - FX_CHO;
                                e.mixer_global(MOD + 7 * (2 * k + inst), 1);
                                e.mixer_global(MOD_SEND + 6 * c + 2 * k + inst, 100);
                            }
                        }
                    }
                };
                for slot in 0..4 {
                    let hits = |lamps: u8, own: Option<bool>| {
                        let mut m = VoiceMix::default();
                        m.lamps[inst] = lamps;
                        // apart in any case
                        m.pan[11] = 0;
                        let own = with_lamp(0, slot, own);
                        let steps = [(0, own), (2, own), (5, own)];
                        hits_through(is808, inst, m, &steps, effects(slot))
                    };
                    let what = format!("808 {is808} {inst}, {:?} slot {slot}", slots);
                    let (with, without) = (0b1111, 0b1111 & !(1 << slot));
                    let wet = hits(with, None);
                    let dry = hits(without, None);
                    assert!(wet != dry, "{what}: not heard");
                    assert!(hits(with, Some(false)) == dry, "{what}: off");
                    assert!(hits(without, Some(true)) == wet, "{what}: on");
                }
            }
        }
    }

    /// (this fork) GLTCH, the same: a drum machine's hit goes through it or around it by its
    /// own lamp of GLTCH's slot, together with the machine's other sounds' pans or not.
    #[test]
    fn the_glitch_takes_a_hits_own_lamp() {
        use orb_engine::frame::{FX_GLITCH, SLOT};
        use orb_engine::glitch::{Cell, Glitch};
        use orb_engine::step_own::with_lamp;
        for (is808, inst) in [(true, 1), (false, 2)] {
            for stutter in [false, true] {
                let hits = |lamps: u8, own: Option<bool>, knob: u8, apart: bool| {
                    let mut m = VoiceMix::default();
                    m.lamps[inst] = lamps;
                    if apart {
                        m.pan[11] = 0;
                    }
                    let own = with_lamp(0, 3, own);
                    let mut g = Glitch::default();
                    g.cells[0] = Cell {
                        len: 3,
                        size: 1,
                        stutter,
                        gate: 20,
                        ..Cell::default()
                    };
                    hits_through(is808, inst, m, &[(0, own), (2, own)], |e, c| {
                        e.mixer_global(SLOT + 3, FX_GLITCH);
                        let mut g = g;
                        g.send[c as usize] = knob;
                        e.glitch(0, g);
                    })
                };
                let what = format!("808 {is808}, stutter {stutter}");
                let dry = hits(0b1111, None, 0, true);
                let cut = hits(0b1111, None, 127, true);
                assert!(cut != dry, "{what}: not heard");
                assert!(hits(0b0111, None, 127, true) == dry, "{what}");
                assert!(hits(0b1111, Some(false), 127, true) == dry, "{what}: off");
                assert!(hits(0b0111, Some(true), 127, true) == cut, "{what}: on");
                // the machine's sides summed as one: the same cut
                let one = hits(0b1111, None, 127, false);
                let near = |a: &[i16; 2], b: &[i16; 2]| (0..2).all(|k| (a[k] - b[k]).abs() <= 2);
                assert!(one.iter().zip(&cut).all(|(a, b)| near(a, b)), "{what}: one");
            }
        }
    }

    /// (this fork) A sound panned to one side is heard on that side only; in the middle both
    /// sides as before; with its effects off it does not go through the distortion.
    #[test]
    fn a_drum_sound_takes_its_own_pan_and_effects_switch() {
        for is808 in [true, false] {
            let (l, r) = stereo_hit(is808, 2, VoiceMix::default(), false);
            assert!(l > 1000 && (l - r).abs() < l / 50, "808 {is808}: {l} {r}");
            let mut left = VoiceMix::default();
            left.pan[2] = 0;
            let (l2, r2) = stereo_hit(is808, 2, left, false);
            assert!(l2 > 1000 && r2 == 0, "808 {is808}: left {l2} {r2}");
            let mut right = VoiceMix::default();
            right.pan[2] = 127;
            let (l3, r3) = stereo_hit(is808, 2, right, false);
            assert!(r3 > 1000 && l3 == 0, "808 {is808}: right {l3} {r3}");
            // the distortion changes the hit; without its effects the sound is as dry
            let (wet, _) = stereo_hit(is808, 2, VoiceMix::default(), true);
            let mut dry = VoiceMix::default();
            dry.lamps[2] = 0;
            let (d, _) = stereo_hit(is808, 2, dry, true);
            assert!(
                (wet - l).abs() > l / 20,
                "808 {is808}: distorted {wet} vs {l}"
            );
            assert!((d - l).abs() < l / 50, "808 {is808}: dry {d} vs {l}");
            // the lamps by slot (the DIST in the second): its lamp alone distorts, every other
            // lamp leaves the sound dry
            let mut only = VoiceMix::default();
            only.lamps[2] = 0b0010;
            let (o, _) = stereo_hit(is808, 2, only, true);
            assert!(
                (o - wet).abs() < wet / 50,
                "808 {is808}: DIST lamp {o} vs {wet}"
            );
            let mut others = VoiceMix::default();
            others.lamps[2] = 0b1101;
            let (n, _) = stereo_hit(is808, 2, others, true);
            assert!(
                (n - l).abs() < l / 50,
                "808 {is808}: no DIST lamp {n} vs {l}"
            );
            // the sounds still on take the distortion on both sides
            let mut other = VoiceMix::default();
            other.lamps[1] = 0;
            other.pan[2] = 0;
            let (wl, wr) = stereo_hit(is808, 2, other, true);
            assert!(
                (wl - wet).abs() < wet / 50 && wr < wl / 20,
                "808 {is808}: {wl} {wr}"
            );
        }
    }

    /// (this fork) A silent sound (the drum machine's SOLO and MUTE) is not heard at all, dry or
    /// through the distortion; another sound silent leaves it as it was.
    #[test]
    fn a_silent_drum_sound_is_not_heard() {
        for is808 in [true, false] {
            let (l, _) = stereo_hit(is808, 2, VoiceMix::default(), false);
            for dist in [false, true] {
                let mut quiet = VoiceMix::default();
                quiet.silent[2] = true;
                assert_eq!(
                    stereo_hit(is808, 2, quiet, dist),
                    (0, 0),
                    "808 {is808} {dist}"
                );
            }
            let mut other = VoiceMix::default();
            other.silent[1] = true;
            let (o, _) = stereo_hit(is808, 2, other, false);
            assert!((o - l).abs() < l / 50, "808 {is808}: {o} vs {l}");
        }
    }

    /// (this fork) With the same switch both 303s are quieter than the original by
    /// `BASS_GAIN`.
    #[test]
    fn the_303s_take_the_forks_gain() {
        let _one_at_a_time = drum_gain_lock();
        let tables = Arc::new(Tables::new());
        let song = song();
        let note = Step303 {
            note: 7,
            rest: false,
            ..Step303::default()
        };
        for synth in 0..2 {
            let render = |on: bool| {
                orb_engine::frame::set_fork_drum_gain(on);
                let a = render_note(tables.clone(), &song, synth, 0, note, REBIRTH);
                orb_engine::frame::set_fork_drum_gain(false);
                peak(&a.unwrap()) as f64
            };
            let ratio = render(true) / render(false);
            let gain = orb_engine::frame::BASS_GAIN;
            assert!((ratio / gain - 1.0).abs() < 0.02, "synth {synth}: {ratio}");
        }
    }

    #[test]
    fn a_note_is_heard_with_the_songs_sound() {
        let _one_at_a_time = drum_gain_lock();
        let tables = Arc::new(Tables::new());
        let song = song();
        let note = Step303 {
            note: 7,
            rest: false,
            ..Step303::default()
        };
        for synth in 0..2 {
            let play = |sound| render_note(tables.clone(), &song, synth, 0, note, sound).unwrap();
            let (rebirth, analog, ladder) =
                (play(REBIRTH), play((true, false)), play((true, true)));
            assert!(peak(&analog) > 1000, "{}", peak(&analog));
            assert!(peak(&ladder) > 1000, "{}", peak(&ladder));
            assert_ne!(rebirth, analog);
            assert_ne!(analog, ladder);
        }
    }

    #[test]
    fn a_note_is_heard_quickly_and_dies_out() {
        let _one_at_a_time = drum_gain_lock();
        let tables = Arc::new(Tables::new());
        let song = song();
        for synth in 0..2 {
            let note = Step303 {
                note: 7,
                rest: false,
                ..Step303::default()
            };
            let t = web_time::Instant::now();
            let a = render_note(tables.clone(), &song, synth, 0, note, REBIRTH).unwrap();
            assert_eq!(a.len(), FRAMES);
            assert!(peak(&a) > 1000, "synth {synth}: peak {}", peak(&a));
            // fast enough to play at the key press (a debug build is slower still)
            assert!(t.elapsed().as_millis() < 500, "{:?}", t.elapsed());
            // the decay dies out: the last tenth is quieter than the start
            assert!(peak(&a[FRAMES * 9 / 10..]) < peak(&a[..FRAMES / 4]));
        }
        // a different note is a different sound
        let hi = render_note(
            tables.clone(),
            &song,
            0,
            0,
            Step303 {
                note: 12,
                rest: false,
                ..Step303::default()
            },
            REBIRTH,
        )
        .unwrap();
        let lo = render_note(
            tables,
            &song,
            0,
            0,
            Step303 {
                note: 0,
                rest: false,
                ..Step303::default()
            },
            REBIRTH,
        )
        .unwrap();
        assert_ne!(hi, lo);
    }
}
