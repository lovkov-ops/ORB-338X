//! (this fork) os_open.rs: a second start of the app hands its song to the running one
//! (Windows and Linux), and the songs wait for the app in their queue.

#![cfg(not(target_arch = "wasm32"))]

use orb_ui::os_open::{self, instance};

#[test]
fn a_second_start_hands_its_song_to_the_running_app() {
    let dir = std::env::temp_dir().join(format!("orb-os-open-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // SAFETY: the only test of this binary
    unsafe { std::env::set_var("ORB_UI_CONFIG", dir.join("ui.toml")) };
    let song = dir.join("Song.rbsx");
    // no app runs: the start opens the song itself
    assert!(!instance::hand_over(&song));
    // one runs
    assert!(instance::serve());
    assert!(instance::port_file().unwrap().is_file());
    assert!(instance::hand_over(&song));
    assert!(instance::hand_over(&dir.join("Other.rbs")));
    assert_eq!(os_open::take(), [song, dir.join("Other.rbs")]);
    assert!(os_open::take().is_empty());
    // a file with a port nobody answers on
    std::fs::write(instance::port_file().unwrap(), "1").unwrap();
    assert!(!instance::hand_over(&dir.join("Third.rbs")));
    let _ = std::fs::remove_dir_all(&dir);
}
