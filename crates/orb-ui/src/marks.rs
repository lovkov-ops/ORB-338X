//! This fork: the notes a drag of the right button marks in PATTERN EDIT (notes.rs): a synth's
//! notes, a drum machine's hits. They blink; a drag of one of them moves them all (by steps, and
//! by notes, by the scale's while SCALE is on, or to other sounds), as far as the first of them
//! can go; what they come to rest on goes. Delete or Backspace takes them away; a click beside them
//! or Escape only unmarks them. A step's ACCENT and SLIDE go with its note; a drum machine's
//! ACCENT, FLAM and effects stay with the step.

use eframe::egui::Pos2;
use orb_engine::step_own;

use crate::app::App;
use crate::arranger::BLINK;
use crate::drum_notes::{ROW_H, has_alternate};
use crate::model::Step303;
use crate::notes::{GRID_X, GRID_Y, Grab, STEP_DX, STEP_W, TOP_NOTE, pitch, with_pitch};
use crate::scale::key_in;

/// A synth's grid's height.
const BASS_H: f32 = 168.0;
/// A drum machine's sounds.
const SOUNDS: usize = 11;

/// What a pattern has where notes can be marked: a synth's steps, a drum machine's hits (their
/// values and the 808's own sounds, a sound after another, its steps).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Seen {
    Bass([Step303; 16]),
    Drums(Vec<(u8, Option<bool>)>),
}

/// The marked notes: (step, note) of a synth, (step, sound) of a drum machine; the window's
/// pattern as it has them, and as a drag of them began.
#[derive(Clone, Debug, PartialEq)]
pub struct NoteMarks {
    row: usize,
    pattern: u8,
    seen: Seen,
    pub items: Vec<(usize, u8)>,
    was: (Seen, Vec<(usize, u8)>),
}

impl App {
    /// What the window's pattern has.
    fn note_seen(&self) -> Option<Seen> {
        let n = self.notes.as_ref()?;
        if n.row < 2 {
            return Some(Seen::Bass(self.notes_steps()?));
        }
        let mut hits = Vec::with_capacity(SOUNDS * 16);
        for inst in 1..=SOUNDS {
            for step in 0..16 {
                let v = self.drum_step(n.row, n.pattern, inst, step);
                let own = self.panel.step_own(n.row, n.pattern, step, inst);
                let alternate = step_own::alternate(own).filter(|_| has_alternate(n.row, inst));
                hits.push((v, alternate));
            }
        }
        Some(Seen::Drums(hits))
    }

    /// Whether a place of the window is on its notes.
    pub(crate) fn in_note_grid(&self, p: Pos2) -> bool {
        let (Some(n), Some(len)) = (self.notes.as_ref(), self.notes_len()) else {
            return false;
        };
        let h = if n.row < 2 {
            BASS_H
        } else {
            ROW_H * SOUNDS as f32
        };
        (GRID_X..GRID_X + STEP_DX * len as f32).contains(&p.x)
            && (GRID_Y..GRID_Y + h).contains(&p.y)
    }

    /// The note (a synth's) or the sound (a drum machine's) and the step at a place.
    fn note_at(&self, p: Pos2) -> Option<(usize, u8)> {
        let n = self.notes.as_ref()?;
        Some(if n.row < 2 {
            self.note_place(p)
        } else {
            let (inst, step) = self.drum_place(p);
            (step, inst as u8)
        })
    }

    /// Whether a note is marked; then whether it shows as lit now, as it blinks.
    pub(crate) fn note_marked(&self, step: usize, note: u8) -> Option<bool> {
        let m = self.notes.as_ref()?.marks.as_ref()?;
        m.items.contains(&(step, note)).then(|| {
            let t = self.blink_time;
            t % (2.0 * BLINK) < BLINK
        })
    }

    /// The marked notes, (step, note) of a synth, (step, sound) of a drum machine.
    pub fn note_marks(&self) -> Vec<(usize, u8)> {
        (self.notes.as_ref())
            .and_then(|n| n.marks.as_ref())
            .map_or(Vec::new(), |m| m.items.clone())
    }

    pub(crate) fn unmark_notes(&mut self) {
        if let Some(n) = &mut self.notes {
            n.marks = None;
        }
    }

    /// Notes that are no more what the window's pattern has (an undo, another pattern) are not
    /// marked.
    pub(crate) fn follow_note_marks(&mut self) {
        let seen = self.note_seen();
        let Some(n) = &mut self.notes else {
            return;
        };
        let same = |m: &NoteMarks| {
            (m.row, m.pattern) == (n.row, n.pattern) && Some(&m.seen) == seen.as_ref()
        };
        if n.marks.as_ref().is_some_and(|m| !same(m)) {
            n.marks = None;
        }
    }

    /// Marks the notes in a rectangle (places of the window).
    pub(crate) fn mark_notes(&mut self, a: Pos2, b: Pos2) {
        let (Some(seen), Some(n), Some(len)) =
            (self.note_seen(), self.notes.as_ref(), self.notes_len())
        else {
            return;
        };
        let rect = eframe::egui::Rect::from_two_pos(a, b);
        let x = |s: usize| GRID_X + STEP_DX * s as f32 + STEP_W / 2.0;
        let mut items = Vec::new();
        match &seen {
            Seen::Bass(steps) => {
                let rows = self.notes_rows();
                let h = BASS_H / rows.len().max(1) as f32;
                for (s, st) in steps.iter().enumerate().take(len) {
                    let q = pitch(st);
                    let Some(i) = rows.iter().position(|&r| r == q).filter(|_| !st.rest) else {
                        continue;
                    };
                    let y = GRID_Y + h * (i as f32 + 0.5);
                    if rect.contains(Pos2::new(x(s), y)) {
                        items.push((s, q));
                    }
                }
            }
            Seen::Drums(hits) => {
                for inst in 1..=SOUNDS {
                    let y = GRID_Y + ROW_H * (inst as f32 - 0.5);
                    for s in 0..len {
                        let v = hits[(inst - 1) * 16 + s].0;
                        if v != 0 && rect.contains(Pos2::new(x(s), y)) {
                            items.push((s, inst as u8));
                        }
                    }
                }
            }
        }
        let marks = (!items.is_empty()).then(|| NoteMarks {
            row: n.row,
            pattern: n.pattern,
            was: (seen.clone(), items.clone()),
            seen,
            items,
        });
        if let Some(n) = &mut self.notes {
            n.marks = marks;
        }
    }

    /// A press while notes are marked: on one of them it takes hold of them all, beside them on
    /// the notes it only unmarks them. None: it is as any press (they are unmarked).
    pub(crate) fn press_note_marks(&mut self, p: Pos2) -> Option<Option<Grab>> {
        self.notes.as_ref()?.marks.as_ref()?;
        let on = self.in_note_grid(p);
        let at = self.note_at(p).filter(|_| on);
        let n = self.notes.as_mut()?;
        let m = n.marks.as_mut()?;
        if at.is_some_and(|at| m.items.contains(&at)) {
            m.was = (m.seen.clone(), m.items.clone());
            self.undo.drawing();
            return Some(Some(Grab::Marked(p)));
        }
        n.marks = None;
        on.then_some(None)
    }

    /// The marked notes moved from where the press took hold of them to `p`.
    pub(crate) fn move_note_marks(&mut self, from: Pos2, p: Pos2) {
        let (Some(n), Some(len)) = (self.notes.as_ref(), self.notes_len()) else {
            return;
        };
        let Some(m) = n.marks.clone() else {
            return;
        };
        let (row, pattern) = (n.row, n.pattern);
        let (Some(a), Some(b)) = (self.note_at(from), self.note_at(p)) else {
            return;
        };
        let (items, was) = (&m.was.1, &m.was.0);
        let steps = items.iter().map(|i| i.0 as i32);
        let (lo, hi) = (steps.clone().min().unwrap_or(0), steps.max().unwrap_or(0));
        let ds = (b.0 as i32 - a.0 as i32).clamp(-lo, len as i32 - 1 - hi);
        let to_step = |s: usize| (s as i32 + ds) as usize;
        let moved: Vec<(usize, u8)>;
        match was {
            Seen::Bass(steps) => {
                // by the rows: the scale's notes while SCALE is on
                let mask = self.notes_mask();
                let all: Vec<u8> = (0..=TOP_NOTE)
                    .filter(|&q| mask.is_none_or(|m| key_in(m, q as usize)))
                    .collect();
                let rows = self.notes_rows();
                let row_of = |q: u8| rows.iter().position(|&r| r == q).unwrap_or(0) as i32;
                let place = |q: u8| all.partition_point(|&r| r < q) as i32;
                let places = items.iter().map(|i| place(i.1));
                let (low, high) = (places.clone().min().unwrap_or(0), places.max().unwrap_or(0));
                let last = all.len() as i32 - 1;
                let dn = (row_of(a.1) - row_of(b.1)).clamp(-low, last - high);
                let to_note = |q: u8| {
                    if dn == 0 {
                        q
                    } else {
                        all[(place(q) + dn) as usize]
                    }
                };
                let mut out = *steps;
                for &(s, _) in items {
                    out[s] = Step303::default();
                }
                for &(s, q) in items {
                    out[to_step(s)] = with_pitch(&steps[s], to_note(q));
                }
                moved = items
                    .iter()
                    .map(|&(s, q)| (to_step(s), to_note(q)))
                    .collect();
                self.put_notes(out);
            }
            Seen::Drums(hits) => {
                let insts = items.iter().map(|i| i32::from(i.1));
                let (low, high) = (insts.clone().min().unwrap_or(1), insts.max().unwrap_or(1));
                let di = (i32::from(b.1) - i32::from(a.1)).clamp(1 - low, SOUNDS as i32 - high);
                let to_inst = |i: u8| (i32::from(i) + di) as usize;
                let at = |inst: usize, s: usize| (inst - 1) * 16 + s;
                let mut out = hits.clone();
                for &(s, i) in items {
                    out[at(i.into(), s)] = (0, None);
                }
                for &(s, i) in items {
                    let (v, own) = hits[at(i.into(), s)];
                    let keeps = has_alternate(row, to_inst(i)) && has_alternate(row, i.into());
                    out[at(to_inst(i), to_step(s))] = (v, own.filter(|_| keeps));
                }
                moved = items
                    .iter()
                    .map(|&(s, i)| (to_step(s), to_inst(i) as u8))
                    .collect();
                self.put_hits(row, pattern, &out);
            }
        }
        let seen = self.note_seen();
        if let (Some(m), Some(seen)) = (self.notes.as_mut().and_then(|n| n.marks.as_mut()), seen) {
            m.seen = seen;
            m.items = moved;
        }
    }

    /// The window's drum pattern gets `hits` where it has others.
    fn put_hits(&mut self, row: usize, pattern: u8, hits: &[(u8, Option<bool>)]) {
        let Some(Seen::Drums(now)) = self.note_seen() else {
            return;
        };
        for (k, (&want, &is)) in hits.iter().zip(&now).enumerate() {
            let (inst, step) = (1 + k / 16, k % 16);
            if want.0 != is.0 {
                self.put_drum_step(row, pattern, inst, step, want.0);
            }
            if has_alternate(row, inst) && want.1 != is.1 {
                self.put_drum_alternate(pattern, step, inst, want.1);
            }
        }
    }

    /// Takes the marked notes away.
    pub(crate) fn take_note_marks(&mut self) {
        let Some(n) = self.notes.as_mut() else {
            return;
        };
        let Some(m) = n.marks.take() else {
            return;
        };
        self.undo.drawing();
        match m.seen {
            Seen::Bass(mut steps) => {
                for &(s, _) in &m.items {
                    steps[s] = Step303::default();
                }
                self.put_notes(steps);
            }
            Seen::Drums(mut hits) => {
                for &(s, i) in &m.items {
                    hits[(usize::from(i) - 1) * 16 + s] = (0, None);
                }
                self.put_hits(m.row, m.pattern, &hits);
            }
        }
    }
}
