//! Copy, Cut and Paste of a pattern (this fork): the selected pattern of the row with the focus
//! (or the pattern whose button was right-clicked, cell_menu.rs). Cmd+C / Cmd+X / Cmd+V on macOS,
//! Ctrl+C / Ctrl+X / Ctrl+V elsewhere: egui turns the platform's shortcuts into its Copy, Cut
//! and Paste events, which the panel takes while no text field has the keyboard.
//!
//! A pattern holds its 16 steps (a 303's notes and flags, or a drum machine's 12 instruments),
//! its length and its shuffle flag. A 303's pattern pastes into either 303; the 808's and the
//! 909's only into their own machine. Cut is Copy, then the steps are cleared (as the 303's
//! Clear button does); the length and the shuffle flag stay. Delete (of the menus, it has no
//! shortcut) clears them as Cut does, and what was copied before stays copied.
//!
//! The copied pattern is also put on the system clipboard as text ([`PatternClip::to_text`]):
//! egui sends a Paste event only when the clipboard holds text, and the text lets a pattern go
//! from one window of the app to another. A Paste of any other text does nothing. The menus'
//! Paste uses the app's own copy.

use eframe::egui::{self, Key, KeyboardShortcut, Modifiers, Ui};

use orb_engine::{step_fx, step_own};

use crate::app::App;
use crate::model::{Event, Panel, Step303};

pub const COPY: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::C);
pub const CUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::X);
pub const PASTE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::V);

/// The first line of a pattern's text.
const HEADER: &str = "ORB-338X pattern 1";

/// The steps of a pattern, by machine.
#[derive(Clone, Debug, PartialEq)]
pub enum Steps {
    Bass([Step303; 16]),
    Tr808([[bool; 16]; 12]),
    Tr909([[u8; 16]; 12]),
}

/// A copied pattern.
#[derive(Clone, Debug, PartialEq)]
pub struct PatternClip {
    pub steps: Steps,
    /// 1..=16.
    pub len: u8,
    pub shuffle: bool,
    /// What a drum machine's steps have of their own, or a 303's steps' effects lamps
    /// ([`Panel::pattern_own`]).
    pub own: Vec<u16>,
}

impl PatternClip {
    /// The pattern without its steps and what they have of their own.
    fn emptied(&self) -> Self {
        let steps = match self.steps {
            Steps::Bass(_) => Steps::Bass([Step303::default(); 16]),
            Steps::Tr808(_) => Steps::Tr808([[false; 16]; 12]),
            Steps::Tr909(_) => Steps::Tr909([[0; 16]; 12]),
        };
        Self {
            steps,
            own: Vec::new(),
            ..*self
        }
    }

    /// Whether it pastes into row `r` (0 and 1 the 303s, 2 the 808, 3 the 909).
    pub fn fits(&self, r: usize) -> bool {
        matches!(
            (&self.steps, r),
            (Steps::Bass(_), 0 | 1) | (Steps::Tr808(_), 2) | (Steps::Tr909(_), 3)
        )
    }

    /// The text form: a header, the kind, the length and the shuffle flag, then a line per
    /// step of a 303 (note slide accent up down rest) or per instrument of a drum machine (its
    /// 16 step values).
    pub fn to_text(&self) -> String {
        let kind = match self.steps {
            Steps::Bass(_) => "303",
            Steps::Tr808(_) => "808",
            Steps::Tr909(_) => "909",
        };
        let mut t = format!(
            "{HEADER}\nkind {kind}\nlen {}\nshuffle {}\n",
            self.len, self.shuffle as u8
        );
        let line = |vals: &mut dyn Iterator<Item = u8>| {
            vals.map(|v| v.to_string()).collect::<Vec<_>>().join(" ") + "\n"
        };
        match &self.steps {
            Steps::Bass(s) => {
                for st in s {
                    t += &line(
                        &mut [
                            st.note,
                            st.slide as u8,
                            st.accent as u8,
                            st.up as u8,
                            st.down as u8,
                            st.rest as u8,
                        ]
                        .into_iter(),
                    );
                }
            }
            Steps::Tr808(s) => {
                for inst in s {
                    t += &line(&mut inst.iter().map(|&b| b as u8));
                }
            }
            Steps::Tr909(s) => {
                for inst in s {
                    t += &line(&mut inst.iter().copied());
                }
            }
        }
        // what steps have of their own, a line each: the step, the sound, the value; a 303's
        // effects lamps: the step, the lamps
        for (i, v) in self.own.iter().enumerate().filter(|(_, v)| **v != 0) {
            t += &match self.steps {
                Steps::Bass(_) => format!("fx {i} {v}\n"),
                _ => format!("own {} {} {v}\n", i / 12, i % 12),
            };
        }
        t
    }

    /// Reads [`PatternClip::to_text`]'s form; any other text is None.
    pub fn from_text(text: &str) -> Option<Self> {
        let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
        if lines.next()? != HEADER {
            return None;
        }
        let mut field = |name: &str| -> Option<String> {
            Some(lines.next()?.strip_prefix(name)?.trim().to_string())
        };
        let kind = field("kind")?;
        let len: u8 = field("len")?
            .parse()
            .ok()
            .filter(|l| (1..=16).contains(l))?;
        let shuffle = match field("shuffle")?.as_str() {
            "0" => false,
            "1" => true,
            _ => return None,
        };
        let (owns, lines): (Vec<&str>, Vec<&str>) =
            lines.partition(|l| l.starts_with("own ") || l.starts_with("fx "));
        let (fxs, owns): (Vec<&str>, Vec<&str>) =
            owns.into_iter().partition(|l| l.starts_with("fx"));
        let mut own = Vec::new();
        for l in fxs {
            let mut f = l.split_whitespace().skip(1).map(str::parse::<u8>);
            let (Some(Ok(step)), Some(Ok(v)), true) = (f.next(), f.next(), kind == "303") else {
                return None;
            };
            let at = step_fx::at(0, step.into())?;
            own.resize(16, 0);
            own[at] = step_fx::valid(v).into();
        }
        for l in owns {
            let mut f = l.split_whitespace().skip(1).map(str::parse::<u16>);
            let (Some(Ok(step)), Some(Ok(inst)), Some(Ok(v))) = (f.next(), f.next(), f.next())
            else {
                return None;
            };
            let at = step_own::at(0, step.into(), inst.into())?;
            own.resize(192, 0);
            own[at] = step_own::valid(v);
        }
        let rows: Vec<Vec<u8>> = lines
            .into_iter()
            .map(|l| l.split_whitespace().map(|v| v.parse().ok()).collect())
            .collect::<Option<_>>()?;
        let flag = |v: u8| (v <= 1).then_some(v == 1);
        let steps = match kind.as_str() {
            "303" if rows.len() == 16 => {
                let mut s = [Step303::default(); 16];
                for (st, r) in s.iter_mut().zip(&rows) {
                    let [note, slide, accent, up, down, rest] = r[..] else {
                        return None;
                    };
                    *st = Step303 {
                        note,
                        slide: flag(slide)?,
                        accent: flag(accent)?,
                        up: flag(up)?,
                        down: flag(down)?,
                        rest: flag(rest)?,
                    };
                }
                Steps::Bass(s)
            }
            "808" if rows.len() == 12 => {
                let mut s = [[false; 16]; 12];
                for (inst, r) in s.iter_mut().zip(&rows) {
                    if r.len() != 16 {
                        return None;
                    }
                    for (b, &v) in inst.iter_mut().zip(r) {
                        *b = flag(v)?;
                    }
                }
                Steps::Tr808(s)
            }
            "909" if rows.len() == 12 => {
                let mut s = [[0u8; 16]; 12];
                for (inst, r) in s.iter_mut().zip(&rows) {
                    if r.len() != 16 {
                        return None;
                    }
                    inst.copy_from_slice(r);
                }
                Steps::Tr909(s)
            }
            _ => return None,
        };
        Some(Self {
            steps,
            len,
            shuffle,
            own,
        })
    }
}

impl Panel {
    /// The selected pattern of row `r`.
    pub fn copy_pattern(&self, r: usize) -> PatternClip {
        let row = &self.rows[r];
        let p = row.pattern as usize;
        let steps = match r {
            0 | 1 => Steps::Bass(self.pattern_303(r)),
            2 => Steps::Tr808(self.steps808),
            _ => Steps::Tr909(self.steps909),
        };
        PatternClip {
            steps,
            len: row.len[p],
            shuffle: row.shuffle[p],
            own: self.pattern_own(r, p as u8),
        }
    }

    /// Copies the selected pattern of row `r`, then clears its steps.
    pub fn cut_pattern(&mut self, r: usize) -> PatternClip {
        let clip = self.copy_pattern(r);
        self.clear_pattern(r);
        clip
    }

    /// Clears the steps of row `r`'s selected pattern.
    pub fn clear_pattern(&mut self, r: usize) {
        self.put_pattern_own(r, self.rows[r].pattern, &[]);
        match r {
            0 | 1 => self.press(&format!("tb303_{}.clear", r + 1), 0.0),
            2 => {
                for i in 0..12 {
                    for s in 0..16 {
                        self.put_step808(i, s, false);
                    }
                }
            }
            _ => {
                for i in 0..12 {
                    for s in 0..16 {
                        self.put_step909(i, s, 0);
                    }
                }
            }
        }
    }

    /// Writes `clip` into the selected pattern of row `r`, sending each change as the panel's
    /// own buttons would; false (and nothing changes) when it does not fit the row.
    pub fn paste_pattern(&mut self, r: usize, clip: &PatternClip) -> bool {
        if !clip.fits(r) {
            return false;
        }
        match &clip.steps {
            Steps::Bass(s) => self.set_pattern_303(r, *s),
            Steps::Tr808(s) => {
                for (i, inst) in s.iter().enumerate() {
                    for (step, &on) in inst.iter().enumerate() {
                        self.put_step808(i, step, on);
                    }
                }
            }
            Steps::Tr909(s) => {
                for (i, inst) in s.iter().enumerate() {
                    for (step, &v) in inst.iter().enumerate() {
                        self.put_step909(i, step, v);
                    }
                }
            }
        }
        self.put_pattern_own(r, self.rows[r].pattern, &clip.own);
        let p = self.rows[r].pattern as usize;
        if self.rows[r].len[p] != clip.len {
            self.rows[r].len[p] = clip.len;
            self.set_event(&format!("pattern{}.steps", r + 1), clip.len as i32);
        }
        if self.rows[r].shuffle[p] != clip.shuffle {
            self.rows[r].shuffle[p] = clip.shuffle;
            self.set_event(&format!("pattern{}.shuffle", r + 1), clip.shuffle as i32);
        }
        true
    }
}

/// Which command of the four.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipCmd {
    Copy,
    Cut,
    Paste,
    Delete,
}

impl App {
    /// Copy or Cut of row `r`'s selected pattern: kept by the app, and its text goes to the
    /// system clipboard at the end of the frame (`App::show`).
    pub fn pattern_copy(&mut self, r: usize, cut: bool) {
        let clip = if cut {
            self.panel.cut_pattern(r)
        } else {
            self.panel.copy_pattern(r)
        };
        self.clip_text = Some(clip.to_text());
        self.pattern_clip = Some(clip);
    }

    /// The pattern Copy or Cut took last.
    pub fn copied_pattern(&self) -> Option<&PatternClip> {
        self.pattern_clip.as_ref()
    }

    /// Paste into row `r`'s selected pattern: `clip`, or the app's own copy.
    pub fn pattern_paste(&mut self, r: usize, clip: Option<PatternClip>) {
        if let Some(c) = clip.or_else(|| self.pattern_clip.clone()) {
            self.panel.paste_pattern(r, &c);
        }
    }

    /// The Copy, Cut and Paste events of this frame, on the row with the focus. The caller
    /// calls it only while the panel takes keys and no text field has the keyboard.
    pub(crate) fn pattern_clipboard_keys(&mut self, ui: &Ui) {
        let events = ui.input(|i| i.events.clone());
        let r = self.panel.focus;
        for ev in events {
            // the arranger's chosen cells (cell_menu.rs)
            if self.cells_clipboard(&ev) {
                continue;
            }
            match ev {
                egui::Event::Copy => self.pattern_copy(r, false),
                egui::Event::Cut => self.pattern_copy(r, true),
                // only a pattern's text pastes; other text on the clipboard does nothing
                egui::Event::Paste(text) => {
                    if let Some(clip) = PatternClip::from_text(&text) {
                        self.pattern_paste(r, Some(clip));
                    }
                }
                _ => {}
            }
        }
    }

    /// Pattern `p` of row `r`, selected or not.
    fn pattern_at(&self, r: usize, p: u8) -> Option<PatternClip> {
        let row = &self.panel.rows[r];
        if row.pattern == p {
            return Some(self.panel.copy_pattern(r));
        }
        let n = p as usize;
        let steps = if r < 2 {
            Steps::Bass(self.panel.synth[r].patterns[n])
        } else {
            // the panel has only the selected one of a drum machine
            let bytes = &self.link.as_ref()?.patterns()[r];
            let of = |i: usize, s: usize| bytes[194 * n + 2 + 12 * s + i];
            let all = std::array::from_fn(|i| std::array::from_fn(|s| of(i, s)));
            match r {
                2 => Steps::Tr808(all.map(|inst: [u8; 16]| inst.map(|b| b != 0))),
                _ => Steps::Tr909(all),
            }
        };
        Some(PatternClip {
            steps,
            len: row.len[n],
            shuffle: row.shuffle[n],
            own: self.panel.pattern_own(r, p),
        })
    }

    /// Pattern `p` of row `r`, not the selected one, becomes `clip`, which fits the row.
    fn write_pattern(&mut self, r: usize, p: u8, clip: &PatternClip) {
        self.panel.set_pattern_len(r, p, clip.len);
        self.panel.put_pattern_own(r, p, &clip.own);
        let shuffle = &mut self.panel.rows[r].shuffle[p as usize];
        if std::mem::replace(shuffle, clip.shuffle) != clip.shuffle {
            self.panel.events.push(Event::PatternByte {
                row: r,
                pattern: p,
                at: 0,
                value: u8::from(clip.shuffle),
            });
        }
        let drums: [[u8; 16]; 12] = match &clip.steps {
            Steps::Bass(s) => return self.panel.set_pattern_303_at(r, p, *s),
            Steps::Tr808(s) => s.map(|inst| inst.map(u8::from)),
            Steps::Tr909(s) => *s,
        };
        let Some(link) = &mut self.link else {
            return;
        };
        let base = 194 * p as usize;
        for (i, inst) in drums.iter().enumerate() {
            for (s, &value) in inst.iter().enumerate() {
                let at = 2 + 12 * s + i;
                if link.patterns()[r][base + at] != value {
                    self.panel.events.push(Event::PatternByte {
                        row: r,
                        pattern: p,
                        at,
                        value,
                    });
                }
            }
        }
    }

    /// Copy or Cut of row `r`'s pattern `p`, selected or not ([`App::pattern_copy`]).
    pub fn pattern_copy_at(&mut self, r: usize, p: u8, cut: bool) {
        self.panel.focus = r;
        if self.panel.rows[r].pattern == p {
            return self.pattern_copy(r, cut);
        }
        let Some(clip) = self.pattern_at(r, p) else {
            return;
        };
        if cut {
            self.write_pattern(r, p, &clip.emptied());
        }
        self.clip_text = Some(clip.to_text());
        self.pattern_clip = Some(clip);
    }

    /// Clears row `r`'s pattern `p`, selected or not; what was copied stays copied.
    pub fn pattern_delete_at(&mut self, r: usize, p: u8) {
        self.panel.focus = r;
        if self.panel.rows[r].pattern == p {
            self.panel.clear_pattern(r);
        } else if let Some(clip) = self.pattern_at(r, p) {
            self.write_pattern(r, p, &clip.emptied());
        }
    }

    /// Paste into row `r`'s pattern `p`, selected or not: `clip`, or the app's own copy.
    pub fn pattern_paste_at(&mut self, r: usize, p: u8, clip: Option<PatternClip>) {
        self.panel.focus = r;
        if self.panel.rows[r].pattern == p {
            return self.pattern_paste(r, clip);
        }
        let clip = clip.or_else(|| self.pattern_clip.clone());
        if let Some(clip) = clip.filter(|c| c.fits(r)) {
            self.write_pattern(r, p, &clip);
        }
    }

    /// Runs a command of the Edit menu on row `r`.
    pub fn run_clip_cmd(&mut self, r: usize, c: ClipCmd) {
        self.panel.focus = r;
        match c {
            ClipCmd::Copy => self.pattern_copy(r, false),
            ClipCmd::Cut => self.pattern_copy(r, true),
            ClipCmd::Paste => self.pattern_paste(r, None),
            ClipCmd::Delete => self.panel.clear_pattern(r),
        }
    }

    /// Whether the app's copy pastes into the row with the focus (the Edit menu's Paste).
    pub fn can_paste_pattern(&self) -> bool {
        self.pattern_clip
            .as_ref()
            .is_some_and(|c| c.fits(self.panel.focus))
    }
}

/// The four items with their shortcuts; the one clicked (the menu closes).
pub(crate) fn pattern_menu_items(ui: &mut Ui, can_paste: bool) -> Option<ClipCmd> {
    let mut cmd = None;
    for (label, sc, c, on) in [
        ("Copy Pattern", Some(COPY), ClipCmd::Copy, true),
        ("Cut Pattern", Some(CUT), ClipCmd::Cut, true),
        ("Paste Pattern", Some(PASTE), ClipCmd::Paste, can_paste),
        ("Delete Pattern", None, ClipCmd::Delete, true),
    ] {
        let mut b = egui::Button::new(label);
        if let Some(sc) = sc {
            b = b.shortcut_text(crate::shortcuts::text(ui.ctx(), &sc));
        }
        if ui.add_enabled(on, b).clicked() {
            cmd = Some(c);
            ui.close();
        }
    }
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_round_trips_and_other_text_is_refused() {
        let mut s = [Step303::default(); 16];
        s[3] = Step303 {
            note: 12,
            slide: true,
            accent: true,
            up: false,
            down: true,
            rest: false,
        };
        let mut d = [[0u8; 16]; 12];
        d[8][2] = 3;
        let mut e = [[false; 16]; 12];
        e[0][15] = true;
        let mut own = vec![0; 192];
        own[12 * 5 + 3] = 2;
        own[12 * 15 + 7] = 1;
        for (steps, own) in [
            (Steps::Bass(s), vec![]),
            (Steps::Tr909(d), vec![]),
            (Steps::Tr808(e), vec![]),
            (Steps::Tr808(e), own),
        ] {
            let c = PatternClip {
                steps,
                len: 7,
                shuffle: true,
                own,
            };
            assert_eq!(PatternClip::from_text(&c.to_text()), Some(c.clone()));
            // Windows line ends
            let crlf = c.to_text().replace('\n', "\r\n");
            assert_eq!(PatternClip::from_text(&crlf), Some(c));
        }
        assert_eq!(PatternClip::from_text("hello"), None);
        assert_eq!(PatternClip::from_text(""), None);
        let c = PatternClip {
            steps: Steps::Tr808(e),
            len: 16,
            shuffle: false,
            own: Vec::new(),
        };
        let bad = c.to_text() + "own 16 3 2\n";
        assert_eq!(PatternClip::from_text(&bad), None);
        let bad = c.to_text().replace("len 16", "len 17");
        assert_eq!(PatternClip::from_text(&bad), None);
        let short: String = c.to_text().lines().take(10).collect::<Vec<_>>().join("\n");
        assert_eq!(PatternClip::from_text(&short), None);
    }
}
