//! This fork's arranger: the bars a track is set to, and that everything else of it stays.

use super::*;

fn seq(track: usize, events: &[(i32, u8, u8)]) -> (Sequencer, Devices) {
    let mut d = Devices::implemented(None);
    let mut s = Sequencer::default();
    for &(t, c, v) in events {
        let mut tr = s.track_mut(track);
        tr.insert(t, c, v);
    }
    s.tracks[track].chase(&s.pool, 0);
    d.for_each(|_| ());
    (s, d)
}

fn bars(s: &Sequencer, track: usize, n: usize) -> Vec<u8> {
    cells(s.events(track))[..n].to_vec()
}

const E: u8 = EMPTY;

#[test]
fn one_bar_set_leaves_the_bars_around_it() {
    let (mut s, mut d) = seq(1, &[(0, 0, 1), (0, 1, 0), (0, 4, 77), (768 * 2, 1, 9)]);
    assert_eq!(bars(&s, 1, 5), [0, 0, 9, 9, 9]);
    s.arrange(Device::Tb303_1, 1, &[5], &mut d);
    assert_eq!(bars(&s, 1, 5), [0, 5, 9, 9, 9]);
    s.arrange(Device::Tb303_1, 3, &[E], &mut d);
    assert_eq!(bars(&s, 1, 6), [0, 5, 9, E, 9, 9]);
    // the first bar, whose start values stay
    s.arrange(Device::Tb303_1, 0, &[E], &mut d);
    assert_eq!(bars(&s, 1, 6), [E, 5, 9, E, 9, 9]);
    for c in 0..2 {
        assert!(s.events(1).iter().any(|e| e.tick == 0 && e.ctrl == c));
    }
    // the other controllers' events stay
    assert!(s.events(1).contains(&Event {
        tick: 0,
        ctrl: 4,
        value: 77
    }));
    assert!(s.events(1).is_sorted_by_key(|e| e.tick));
}

#[test]
fn a_range_set_and_set_back() {
    let (mut s, mut d) = seq(3, &[(0, 0, 1), (0, 1, 0)]);
    let was = bars(&s, 3, ARRANGE_BARS);
    s.arrange(Device::Tr808, 0, &[E; ARRANGE_BARS], &mut d);
    assert!(cells(s.events(3)).iter().all(|&c| c == E));
    s.arrange(Device::Tr808, 4, &[3, 3, E, 31], &mut d);
    assert_eq!(bars(&s, 3, 10), [E, E, E, E, 3, 3, E, 31, E, E]);
    // the last bar, and bars past it are dropped
    s.arrange(Device::Tr808, ARRANGE_BARS - 1, &[2, 2], &mut d);
    assert_eq!(cells(s.events(3))[ARRANGE_BARS - 2..], [E, 2]);
    s.arrange(Device::Tr808, 0, &was, &mut d);
    assert_eq!(bars(&s, 3, ARRANGE_BARS), was);
    assert_eq!(s.events(3).len(), 2, "back to the start values alone");
}

#[test]
fn random_edits_change_the_bars_they_name_only() {
    let mut x = 12345u32;
    let mut rnd = move |n: u32| {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x % n
    };
    // mid-bar events too, as a song file's 808 track can have
    let (mut s, mut d) = seq(
        3,
        &[
            (0, 0, 1),
            (0, 1, 0),
            (792, 1, 4),
            (1560, 0, 0),
            (3096, 0, 1),
        ],
    );
    let mut want = cells(s.events(3));
    for _ in 0..3000 {
        let at = rnd(24) as usize;
        let new: Vec<u8> = (0..1 + rnd(6))
            .map(|_| if rnd(3) == 0 { E } else { rnd(32) as u8 })
            .collect();
        want[at..at + new.len()].copy_from_slice(&new);
        s.arrange(Device::Tr808, at, &new, &mut d);
        // the pattern an empty bar hides is not seen, the cells are
        assert_eq!(cells(s.events(3)), want);
        assert!(s.events(3).is_sorted_by_key(|e| e.tick));
        if rnd(4) == 0 {
            s.tracks[3].prune(&mut s.pool);
            assert_eq!(cells(s.events(3)), want);
        }
    }
}

#[test]
fn the_other_tracks_and_the_effects_stay() {
    let (mut s, mut d) = seq(2, &[(0, 0, 1), (768, 4, 9)]);
    let mut tr = s.track_mut(5);
    tr.insert(768, 2, 3);
    let (a, b) = (s.events(5).to_vec(), s.events(2).to_vec());
    s.arrange(Device::Delay, 0, &[E; 4], &mut d);
    assert_eq!((s.events(5).to_vec(), s.events(2).to_vec()), (a.clone(), b));
    s.arrange(Device::Tb303_2, 0, &[E; 4], &mut d);
    assert_eq!(s.events(5), a);
    assert!(s.events(2).contains(&Event {
        tick: 768,
        ctrl: 4,
        value: 9
    }));
}

#[test]
fn the_device_has_what_its_bar_has() {
    let (mut s, mut d) = seq(1, &[(0, 0, 1), (0, 1, 0)]);
    let live = |d: &mut Devices| d.device_mut(Device::Tb303_1).live()[..2].to_vec();
    // pattern mode: the device is the panel's
    s.arrange(Device::Tb303_1, 0, &[7], &mut d);
    assert_eq!(live(&mut d), [1, 0]);
    s.set_song_mode(1, &mut d);
    assert_eq!(live(&mut d), [1, 7]);
    s.arrange(Device::Tb303_1, 0, &[E], &mut d);
    assert_eq!(live(&mut d)[0], 0);
    s.locate(BAR, &mut d);
    assert_eq!(live(&mut d), [1, 0]);
}

#[test]
fn the_end_is_the_last_pattern_of_any_row() {
    let row = |bars: &[usize]| {
        let mut r = vec![E; ARRANGE_BARS];
        bars.iter().for_each(|&b| r[b] = 3);
        r
    };
    let end = |rows: &[&[usize]]| arrangement_end(&rows.iter().map(|r| row(r)).collect::<Vec<_>>());
    assert_eq!(end(&[&[], &[], &[], &[]]), NO_END);
    assert_eq!(end(&[&[0], &[], &[], &[]]), BAR);
    assert_eq!(end(&[&[0, 9], &[], &[4], &[12, 2]]), 13 * BAR);
    assert_eq!(end(&[&[997], &[]]), 998 * BAR);
    // up to the last bar: the original's end
    assert_eq!(end(&[&[2], &[998]]), NO_END);
    assert_eq!(Sequencer::default().end, NO_END);
}
