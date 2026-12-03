//! The engine in a browser (this fork, the web app's first step): a WebAssembly module with plain
//! exported functions, no glue, so that an `AudioWorkletProcessor` (`www/worklet.js`) can run it
//! in every browser. The page passes the song's bytes in ([`orb_alloc`], [`orb_load`]), the
//! worklet asks for 128 frames at a time ([`orb_render`]) and reads the two channels as floats.
//!
//! One engine per module instance, as the app has one: the state is a `static` the worklet's
//! single thread alone touches.

use std::cell::RefCell;
use std::sync::Arc;

use orb_engine::frame::export::apply_fork;
use orb_engine::frame::{Activation, Devices, Engine};
use orb_engine::song::Song;
use orb_engine::tables::Tables;

/// The most frames one call renders.
pub const MAX_FRAMES: usize = 4096;

struct State {
    engine: Engine,
    /// The interleaved int16 frames the engine writes, then the two channels as floats.
    buf: Vec<i16>,
    left: Vec<f32>,
    right: Vec<f32>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Reads an `.rbs` song (RBS 4.x or a ReBirth 1.x MIDI file) into the engine's song.
pub fn read_song(data: &[u8]) -> Result<Song, String> {
    if rbs::rb1x::is_1x(data) {
        let parsed = rbs::rb1x::Song1x::parse(data).map_err(|e| format!("{e}"))?;
        return orb_engine::load::convert_1x(&parsed).map_err(|e| format!("{e}"));
    }
    let parsed = rbs::Song::parse(data).map_err(|e| format!("{e}"))?;
    orb_engine::load::convert(&parsed).map_err(|e| format!("{e:?}"))
}

/// A new engine with `song` loaded and activated, stopped at its start, with the built-in kit.
pub fn engine_with(song: &Song) -> Result<Engine, String> {
    let samples = Some(rbm::standard::builtin_samples());
    let mut engine = Engine::new(Arc::new(Tables::new()), Devices::implemented(samples));
    engine.load(song).map_err(|e| format!("{e}"))?;
    engine.activate(Activation::ReplacesCurrent {
        current_playing: false,
    });
    apply_fork(&mut engine, song);
    engine.render(&mut [], 0);
    Ok(engine)
}

/// Room for `len` bytes in the module's memory, for the page to copy a song into.
#[unsafe(no_mangle)]
pub extern "C" fn orb_alloc(len: usize) -> *mut u8 {
    let mut v = vec![0u8; len];
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// Frees what [`orb_alloc`] gave.
///
/// # Safety
/// `ptr` and `len` are one [`orb_alloc`]'s, freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn orb_free(ptr: *mut u8, len: usize) {
    drop(unsafe { Vec::from_raw_parts(ptr, len, len) });
}

/// Loads the song of the `len` bytes at `ptr` (freed here) into a new engine: 0, or -1 when it
/// is no song the engine plays.
///
/// # Safety
/// `ptr` and `len` are one [`orb_alloc`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn orb_load(ptr: *mut u8, len: usize) -> i32 {
    let data = unsafe { Vec::from_raw_parts(ptr, len, len) };
    let Ok(engine) = read_song(&data).and_then(|s| engine_with(&s)) else {
        return -1;
    };
    STATE.with(|s| {
        *s.borrow_mut() = Some(State {
            engine,
            buf: vec![0; 2 * MAX_FRAMES],
            left: vec![0.0; MAX_FRAMES],
            right: vec![0.0; MAX_FRAMES],
        })
    });
    0
}

/// Play (1) or stop (0) the loaded song.
#[unsafe(no_mangle)]
pub extern "C" fn orb_play(on: i32) {
    STATE.with(|s| {
        if let Some(st) = s.borrow_mut().as_mut() {
            if on != 0 {
                st.engine.play();
            } else {
                st.engine.stop();
            }
            st.engine.render(&mut [], 0);
        }
    });
}

/// Renders `n` (at most [`MAX_FRAMES`]) frames; their left channel is at [`orb_left`], the right
/// at [`orb_right`]. Silence before a song is loaded.
#[unsafe(no_mangle)]
pub extern "C" fn orb_render(n: usize) {
    let n = n.min(MAX_FRAMES);
    STATE.with(|s| {
        if let Some(st) = s.borrow_mut().as_mut() {
            st.engine.render(&mut st.buf, n);
            for i in 0..n {
                st.left[i] = f32::from(st.buf[2 * i]) / 32768.0;
                st.right[i] = f32::from(st.buf[2 * i + 1]) / 32768.0;
            }
        }
    });
}

/// Where [`orb_render`] puts the left channel (null before a song is loaded).
#[unsafe(no_mangle)]
pub extern "C" fn orb_left() -> *const f32 {
    STATE.with(|s| {
        s.borrow()
            .as_ref()
            .map_or(std::ptr::null(), |st| st.left.as_ptr())
    })
}

/// Where [`orb_render`] puts the right channel (null before a song is loaded).
#[unsafe(no_mangle)]
pub extern "C" fn orb_right() -> *const f32 {
    STATE.with(|s| {
        s.borrow()
            .as_ref()
            .map_or(std::ptr::null(), |st| st.right.as_ptr())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shipped song plays: its frames are not all silent.
    #[test]
    fn a_shipped_song_plays() {
        let data = std::fs::read("../../tests/songs/shipped/Calm.rbs").unwrap();
        let song = read_song(&data).unwrap();
        let mut engine = engine_with(&song).unwrap();
        engine.play();
        let mut buf = vec![0i16; 2 * 44100];
        engine.render(&mut buf, 44100);
        assert!(buf.iter().any(|&s| s != 0));
    }
}
