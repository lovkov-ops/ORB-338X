//! The parts cut out of the mockup (this fork, mockup.rs): [`apply`] replaces the generated
//! parts of the sections done so far by the mockup's own shapes, [`place`] puts their controls
//! where the mockup has them.
//!
//! A control of the mockup is a group of it, named here by its chain of child indexes
//! (`"1.21"`: the shuffle knob, the 21st child of the top bar, the document's child 1). A part
//! is that group's shapes under a `viewBox` of the part's box; the section's background is
//! what is left of the section when its controls are taken out. A state the mockup does not
//! show (a pressed button) is the shown one recolored, the way the generated parts make it.

use std::collections::{HashMap, HashSet};

use crate::mockup::{self, Bx, Mockup, Shape};
use crate::svg::Part;

/// The chorus's, the flanger's and the phaser's faces (this fork): the section, its mockup
/// group, its display's id and its knobs' ids.
pub const MOD_FACES: [(&str, usize, &str, [&str; 4]); 3] = [
    ("cho", 21, "type", ["delay", "rate", "depth", "voices"]),
    ("fla", 22, "type", ["delay", "rate", "depth", "fdbk"]),
    ("pha", 23, "stages", ["tone", "rate", "depth", "fdbk"]),
];

/// The DIST's kind lamps' keys (this fork): the well and the label below it.
pub const DIST_LAMP_W: f32 = 14.0;
pub const DIST_LAMP_H: f32 = 13.0;
/// The COMP's RATIO and THRES labels' width (this fork: BAL and MIX while its OTT is on).
pub const OTT_LABEL_W: f32 = 24.0;

/// The shapes of group `chain` (`"1.21"`) of mockup `m`.
pub fn grp<'a>(m: &'a Mockup, chain: &str) -> Vec<&'a Shape> {
    let want: Vec<usize> = chain.split('.').map(|c| c.parse().unwrap()).collect();
    let v: Vec<&Shape> = m
        .shapes
        .iter()
        .filter(|s| s.chain.starts_with(&want))
        .collect();
    assert!(!v.is_empty(), "mockup group {chain} is empty");
    v
}

/// The shapes of several groups, in paint order.
pub fn grps<'a>(m: &'a Mockup, chains: &[&str]) -> Vec<&'a Shape> {
    let mut v: Vec<&Shape> = chains.iter().flat_map(|c| grp(m, c)).collect();
    v.sort_by_key(|s| s.index);
    v.dedup_by_key(|s| s.index);
    v
}

/// The box of the shapes.
pub fn bbox(v: &[&Shape]) -> Bx {
    v.iter().skip(1).fold(v[0].bbox, |b, s| b.union(&s.bbox))
}

/// The SVG of the shapes, in paint order.
pub fn body(v: &[&Shape]) -> String {
    v.iter().map(|s| s.svg()).collect()
}

/// A part of size `w` x `h` (rounded up to whole pixels, as every part is) whose top-left
/// corner is panel point (`x`, `y`) of the mockup.
pub fn part(name: &str, x: f32, y: f32, w: f32, h: f32, body: &str) -> Part {
    Part {
        name: name.to_string(),
        w: (w - 0.01).ceil(),
        h: (h - 0.01).ceil(),
        body: format!(
            r#"<g transform="translate({} {})">{body}</g>"#,
            crate::svg::n(-x),
            crate::svg::n(-y)
        ),
    }
}

/// A part of the shapes, its box their box rounded out to whole pixels.
pub fn part_of(name: &str, v: &[&Shape]) -> (Part, Bx) {
    let b = bbox(v);
    let (x, y) = (b.x0.floor(), b.y0.floor());
    let (w, h) = ((b.x1 - x).ceil(), (b.y1 - y).ceil());
    (part(name, x, y, w, h, &body(v)), Bx::new(x, y, w, h))
}

/// `body` with the shapes' plain colors swapped as `swaps` says (hex `#rrggbb`).
pub fn recolor(v: &[&Shape], swaps: &[(&str, &str)]) -> String {
    let mut s = body(v);
    for (a, b) in swaps {
        s = s.replace(&format!("\"{a}\""), &format!("\"{b}\""));
    }
    s
}

/// The shapes' SVG painted black at `opacity`: a shade over a pressed button.
pub fn shade(v: &[&Shape], opacity: f32) -> String {
    let mut s = String::new();
    for sh in v {
        let mut t = sh.svg();
        if let Some(hex) = sh.hex() {
            t = t.replace(&format!("fill=\"{hex}\""), "fill=\"#000000\"");
        }
        s.push_str(&t);
    }
    format!(r#"<g opacity="{opacity}">{s}</g>"#)
}

/// Controls of a section and kind, each placed at the nearest of the centers.
type Near = (String, &'static str, Vec<(f32, f32)>);

/// What the cut parts of the done sections are, and where their controls go.
pub struct Cuts {
    pub parts: Vec<Part>,
    /// Control id (or `id#kind`): its top-left corner in panel pixels.
    pub places: HashMap<String, (f32, f32)>,
    /// The mockup's shapes taken by controls (mockup, index), left out of the backgrounds.
    taken: HashSet<(u8, usize)>,
    /// Controls placed by the nearest of the mockup's centers: section, kind, the centers.
    near: Vec<Near>,
    /// The mockup's shapes drawn otherwise in the backgrounds (mockup, index): their SVG.
    swaps: HashMap<(u8, usize), String>,
}

impl Cuts {
    fn new() -> Self {
        Cuts {
            parts: Vec::new(),
            places: HashMap::new(),
            taken: HashSet::new(),
            near: Vec::new(),
            swaps: HashMap::new(),
        }
    }

    fn take(&mut self, v: &[&Shape]) {
        self.taken.extend(v.iter().map(|s| (s.doc, s.index)));
    }

    /// Draws `svg` in the backgrounds in place of the shapes `v` (at the first one's depth).
    fn replace(&mut self, v: &[&Shape], svg: &str) {
        for (i, s) in v.iter().enumerate() {
            let with = if i == 0 {
                svg.to_string()
            } else {
                String::new()
            };
            self.swaps.insert((s.doc, s.index), with);
        }
    }

    fn place(&mut self, id: &str, x: f32, y: f32) {
        self.places.insert(id.to_string(), (x, y));
    }

    /// The background `name` of section `sec` at its panel box `b`: the section's shapes no
    /// control took.
    fn background(&mut self, m: &Mockup, sec: &str, name: &str, b: Bx) {
        self.background_with(m, sec, name, b, "");
    }

    /// [`Cuts::background`] with `extra` drawn over it (panel coordinates).
    fn background_with(&mut self, m: &Mockup, sec: &str, name: &str, b: Bx, extra: &str) {
        let mut svg: String = m
            .section(sec)
            .filter(|s| !self.taken.contains(&(s.doc, s.index)))
            .map(|s| match self.swaps.get(&(s.doc, s.index)) {
                Some(with) => with.clone(),
                None => s.svg(),
            })
            .collect();
        svg.push_str(extra);
        self.parts.push(part(name, b.x0, b.y0, b.w(), b.h(), &svg));
    }
}

/// The cut parts and places of every section done.
pub fn cuts() -> &'static Cuts {
    static C: std::sync::OnceLock<Cuts> = std::sync::OnceLock::new();
    C.get_or_init(|| {
        let mut c = Cuts::new();
        top_bar(&mut c);
        for r in 0..4 {
            pattern(&mut c, r);
        }
        tb303(&mut c, 0);
        tb303(&mut c, 1);
        tr808(&mut c);
        tr909(&mut c);
        mixer_and_effects(&mut c);
        shift_face(&mut c);
        glitch_face(&mut c);
        channel_comp(&mut c);
        channel_comp_sc(&mut c);
        drum_solo(&mut c);
        app_icon(&mut c);
        generate_symbols(&mut c);
        c
    })
}

/// The pitch shifter's face (this fork): the user's drawing (`assets/mockup/fx_shift.svg`) in
/// the PCF's slot. Its header LED, meter (well and ten segments) and title (the menu); its two
/// displays, each a sign cell (the minus and the point, `segsign_*`) and two digits drawn with
/// the top bar's digit parts; the TUNE knobs (the effects' knob) and the VOL and SPREAD knobs
/// (the small one), the arcs the app's. The labels stay the background's.
fn shift_face(c: &mut Cuts) {
    let m = Mockup::fx_shift();
    let v = grp(m, "0.9");
    let (cx, cy) = center(&[v[1]]);
    c.take(&v);
    c.place("shift.on", cx - 7.0, cy - 7.0);
    let well = grp(m, "0.3");
    let wb = bbox(&well);
    let segs: Vec<&Shape> = (0..10).map(|i| grp(m, &format!("0.10.{i}"))[0]).collect();
    meter(c, "meter_10x16", wb, Some(&well), &segs);
    c.take(&well);
    c.take(&segs);
    c.place("shift.meter", wb.x0, wb.y0);
    c.place("shift.menu", 549.0, 332.0);
    // the displays: the cells 9 apart, a digit's 2 left of its top segment and 1.5 above it
    // (the drawing orders each display's segments its own way: the minus is the leftmost one,
    // the point the square one)
    for (g, id) in [("0.5", "disp1"), ("0.6", "disp2")] {
        let all = grp(m, &format!("{g}.2"));
        assert_eq!(all.len(), 16, "display {g}");
        c.take(&all);
        let minus = *all
            .iter()
            .min_by(|a, b| a.bbox.x0.total_cmp(&b.bbox.x0))
            .unwrap();
        let point = *all
            .iter()
            .find(|s| (s.bbox.w() - s.bbox.h()).abs() < 0.1)
            .unwrap();
        let top = all.iter().map(|s| s.bbox.y0).fold(f32::MAX, f32::min);
        let (x, y) = (minus.bbox.x0 - 2.0, top - 1.5);
        c.place(&format!("shift.{id}"), x, y);
        if id == "disp1" {
            let lit = |s: &Shape, on: bool| {
                let col = if on { SEG_ON } else { SEG_OFF };
                let hex = s.hex().unwrap();
                s.svg()
                    .replace(&format!("\"{hex}\""), &format!("\"{col}\""))
            };
            for (name, m_on, p_on) in [
                ("none", false, false),
                ("m", true, false),
                ("d", false, true),
                ("md", true, true),
            ] {
                let svg = format!("{}{}", lit(minus, m_on), lit(point, p_on));
                c.parts
                    .push(part(&format!("segsign_{name}"), x, y, 9.0, 16.0, &svg));
            }
        }
    }
    // a knob's center: its body's (the drawing has an arc before it in some)
    let body_of = |g: &str| {
        let v: Vec<&Shape> = grp(m, g)
            .into_iter()
            .filter(|s| s.hex().as_deref() == Some("#2c3542"))
            .collect();
        center(&v)
    };
    for (g, id) in [("0.11", "tune1"), ("0.12", "tune2")] {
        let v = grp(m, g);
        let (x, y) = body_of(g);
        c.take(&v);
        c.place(&format!("shift.{id}"), x - 11.0, y - 11.0);
    }
    for (g, id) in [("0.13", "vol1"), ("0.14", "spread"), ("0.15", "vol2")] {
        let v = grp(m, g);
        let (x, y) = body_of(g);
        c.take(&v);
        c.place(&format!("shift.{id}"), x - 7.0, y - 7.0);
    }
    c.background(
        m,
        "pitch-shifter",
        "bg_shift",
        Bx::new(526.0, 330.0, 82.0, 90.0),
    );
}

/// The sizes of GLTCH's steps as its SIZE label shows them, the labels' parts `glitchlbl_0`..
pub const GLITCH_SIZES: [&str; 13] = [
    "1/128", "1/64", "1/32T", "1/32", "1/16T", "1/16", "1/8T", "1/8", "1/4T", "1/4", "1/2T", "1/2",
    "RND",
];

/// (this fork) GLTCH's RANGE switch's places as its label shows them (`glitchlbl_r0`..): the
/// shortest and the longest of [`GLITCH_SIZES`] (`orb_engine::glitch::RANGES`).
pub const GLITCH_RANGES: [(usize, usize); 9] = [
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

/// The LFO's tempo sync note: the Randomizer's note, 5 x 8 (the user's `sync on blue.svg`).
const SYNC_NOTE: &str = "M2.87,5.8C2.87,6.323 2.536,6.869 1.902,7.165C1.151,7.514 0.334,7.352 \
    0.078,6.801C-0.179,6.251 0.222,5.521 0.972,5.171C1.382,4.98 1.812,4.941 2.159,5.035C2.155,\
    3.536 2.168,0.608 2.169,0.267C2.17,0.116 2.325,-0.203 2.88,0.184C3.892,0.857 5.2,1.715 \
    4.348,3.603C4.327,3.649 4.199,3.885 4.194,3.753C4.178,3.276 4.214,1.624 2.869,1.625L2.87,5.8Z";

/// GLTCH's face (this fork): the user's drawing (`assets/mockup/fx_glitch.svg`) in the PCF's
/// slot. Its header as the pitch shifter's; the screen without its steps, which the app draws;
/// the Repeater / Stutter switch (drawn on S); the bars' keys 1 to 4 (the four-bar drawing's);
/// the SIZE knob, its dots R's or S's, its label a part for each size; the GATE knob and CHANCE
/// in its place.
fn glitch_face(c: &mut Cuts) {
    let m = Mockup::fx_glitch();
    let v = grp(m, "0.16");
    let (cx, cy) = center(&[v[1]]);
    c.take(&v);
    c.place("glitch.on", cx - 7.0, cy - 7.0);
    let well = grp(m, "0.13");
    let wb = bbox(&well);
    c.take(&well);
    c.take(&grp(m, "0.17"));
    c.place("glitch.meter", wb.x0, wb.y0);
    c.place("glitch.menu", 549.0, 332.0);
    // the screen
    let screen = grps(m, &["0.15.0", "0.15.1"]);
    let b = bbox(&screen);
    let screen = part("glitch_screen", b.x0, b.y0, b.w(), b.h(), &body(&screen));
    c.parts.push(screen);
    c.take(&grp(m, "0.15"));
    c.place("glitch.steps", b.x0, b.y0);
    // the switch: the handle as far from the left on R as from the right on S
    let track = grp(m, "0.5.0");
    let handle = grp(m, "0.5.1");
    let (b, h) = (bbox(&track), bbox(&handle));
    let left = (b.x0 + b.x1) - (h.x0 + h.x1);
    for (i, dx) in [(0, left), (1, 0.0)] {
        let svg = format!("{}{}", body(&track), moved(&handle, dx, 0.0));
        c.parts.push(part(
            &format!("switch_rs_{i}"),
            b.x0,
            b.y0,
            b.w(),
            b.h(),
            &svg,
        ));
    }
    c.take(&grp(m, "0.5"));
    c.place("glitch.mode", b.x0, b.y0);
    // the old drawing's 32 and pages' keys are gone; the bars' keys 1 to 4 are the four-bar
    // drawing's (`assets/mockup/fx_glitch_bars.svg`): the base, the cap and its number; the
    // number orange on the bar that plays, the key orange (its number dark) on the one edited
    for g in ["0.6", "0.7", "0.8"] {
        c.take(&grp(m, g));
    }
    let bars = Mockup::fx_glitch_bars();
    let (gray, orange, dark) = ("#9aa7b8", "#f08a24", "#1b1c1e");
    let (gray_base, gray_cap) = ("#2a323d", "#4b5767");
    let (orange_base, orange_cap) = ("#a85d14", "#f08a24");
    for (g, bar) in [("0.7", 1), ("0.6", 2), ("0.9", 3), ("0.8", 4)] {
        let v = grp(bars, g);
        let b = bbox(&v);
        let paint = |part: &str, color: &str| -> String {
            let shapes = grp(bars, &format!("{g}.{part}"));
            shapes.iter().map(|s| tint(s, color, 1.0)).collect()
        };
        // (the drawing has 3 edited: each key's colors are given)
        let looks = [
            ("off", gray_base, gray_cap, gray),
            ("play", gray_base, gray_cap, orange),
            ("edit", orange_base, orange_cap, dark),
        ];
        for (state, base, cap, sign) in looks {
            let svg = format!(
                "{}{}{}",
                paint("0", base),
                paint("1", cap),
                paint("2", sign)
            );
            let name = format!("glitchbar{bar}_{state}");
            c.parts.push(part(&name, b.x0, b.y0, b.w(), b.h(), &svg));
        }
        c.place(&format!("glitch.bar{bar}"), b.x0, b.y0);
    }
    // the knobs
    let cap = grp(m, "0.9.8");
    let pointer = grp(m, "0.9.9");
    let (x, y) = center(&cap);
    // SIZE's dots: the drawing's thirteen (R), and on S eight where the knob stops (the
    // drawing `fx glitch stutter.svg` has them), each the color of its size's steps
    let dots: Vec<String> = (0..8).map(|d| format!("0.9.{d}")).collect();
    let dots = grps(m, &dots.iter().map(String::as_str).collect::<Vec<_>>());
    let (bx, by) = (x - 11.0, y - 11.0);
    c.parts
        .push(part("glitchdots_r", bx, by, 22.0, 22.0, &body(&dots)));
    let colors = [
        "#4c7fe6", "#4dd9e5", "#4dd9e5", "#4ce666", "#4ce666", "#c0e01f", "#c0e01f", "#ff3b2f",
    ];
    let s: String = colors
        .iter()
        .enumerate()
        .map(|(k, color)| {
            let a = (-135.0 + 270.0 * k as f32 / 7.0).to_radians();
            let (cx, cy) = (x + 10.1 * a.sin(), y - 10.1 * a.cos());
            let (cx, cy) = (crate::svg::n(cx), crate::svg::n(cy));
            format!(r#"<circle cx="{cx}" cy="{cy}" r="0.7" fill="{color}"/>"#)
        })
        .collect();
    c.parts.push(part("glitchdots_s", bx, by, 22.0, 22.0, &s));
    c.take(&dots);
    c.place("glitch.dots", bx, by);
    knob(c, "knob_size", &cap, &pointer, (x, y, 22.0, 22.0));
    c.take(&cap);
    c.take(&pointer);
    // (this fork) the knobs spread for one between (`fx glitch stutter.svg`, `fx glitch
    // repeater.svg`): SIZE, then the small GATE (S) or the RANGE switch (R), then CHANCE
    let (st, rp) = (Mockup::fx_glitch_stutter(), Mockup::fx_glitch_repeater());
    let (sx, sy) = center(&grp(st, "0.0.12.8"));
    c.place("glitch.dots", sx - 11.0, sy - 11.0);
    c.place("glitch.size", sx - 11.0, sy - 11.0);
    c.take(&grp(m, "0.11"));
    let (gx, gy) = center(&grp(st, "0.0.2.1"));
    c.place("glitch.gate", gx - 7.0, gy - 7.0);
    // RANGE's nine places, the one it is at amber (the others dark): -150 to 150 degrees
    let (rx, ry) = center(&grp(rp, "0.0.3.0"));
    let dot = bbox(&grp(rp, "0.0.3.2"));
    let rr = ((dot.cx() - rx).powi(2) + (dot.cy() - ry).powi(2)).sqrt();
    for k in 0..9 {
        let s: String = (0..9)
            .map(|d| {
                let a = (-150.0 + 37.5 * d as f32).to_radians();
                let (cx, cy) = (rx + rr * a.sin(), ry - rr * a.cos());
                let (cx, cy) = (crate::svg::n(cx), crate::svg::n(cy));
                let fill = if d == k { "#ffb000" } else { "#00000040" };
                format!(r#"<circle cx="{cx}" cy="{cy}" r="0.7" fill="{fill}"/>"#)
            })
            .collect();
        let name = format!("glitchrange_{k}");
        c.parts
            .push(part(&name, rx - 9.0, ry - 9.0, 18.0, 18.0, &s));
    }
    c.place("glitch.range", rx - 9.0, ry - 9.0);
    let (cx, cy) = center(&grp(st, "0.0.14.1"));
    c.place("glitch.chance", cx - 11.0, cy - 11.0);
    // the SIZE label and the sizes in its place
    let label = grp(m, "0.4");
    let (w, h) = (24.0, 5.0);
    let (lx, ly) = (x - w / 2.0, bbox(&label).cy() - h / 2.0);
    c.parts
        .push(part("glitchlbl_size", lx, ly, w, h, &body(&label)));
    for (i, size) in GLITCH_SIZES.iter().enumerate() {
        c.parts.push(Part::new(format!("glitchlbl_{i}"), w, h, |s| {
            crate::font::label(s, w / 2.0, h / 2.0, 3.0, "#e9edf2", size);
        }));
    }
    c.take(&label);
    c.place("glitch.size_label", sx - w / 2.0, ly);
    // the middle label: GATE, or RANGE and its ranges in its place (wider, for "1/32T-1/2")
    c.take(&grp(m, "0.10"));
    let mw = 30.0;
    let gate = grp(st, "0.0.3");
    let ly = bbox(&gate).cy() - h / 2.0;
    let gate_box = (gx - mw / 2.0, ly);
    c.parts
        .push(part("glitchlbl_gate", gate_box.0, ly, mw, h, &body(&gate)));
    let range = grp(rp, "0.0.4");
    let range_y = bbox(&range).cy() - h / 2.0;
    c.parts.push(part(
        "glitchlbl_range",
        rx - mw / 2.0,
        range_y,
        mw,
        h,
        &body(&range),
    ));
    for k in 0..9u8 {
        let (lo, hi) = GLITCH_RANGES[k as usize];
        let name = format!("{}-{}", GLITCH_SIZES[lo], GLITCH_SIZES[hi]);
        c.parts
            .push(Part::new(format!("glitchlbl_r{k}"), mw, h, |s| {
                crate::font::label(s, mw / 2.0, h / 2.0, 3.0, "#e9edf2", &name);
            }));
    }
    c.place("glitch.gate_label", gate_box.0, gate_box.1);
    // CHANCE's label (the drawing's)
    let chance = grp(st, "0.0.13");
    let ly = bbox(&chance).cy() - h / 2.0;
    c.parts.push(part(
        "glitchlbl_chance",
        cx - w / 2.0,
        ly,
        w,
        h,
        &body(&chance),
    ));
    c.place("glitch.chance_label", cx - w / 2.0, ly);
    c.background(m, "glitch", "bg_glitch", Bx::new(526.0, 330.0, 82.0, 90.0));
    // and the second one's
    second_faces(c, &["glitch"]);
}

/// The app icon (this fork): the user's drawing (`assets/mockup/icon.svg`, 512 x 512) on a
/// tile inset like a macOS icon's, 52 x 52 at (6, 6) with corners of 12, in the 64 x 64 part.
fn app_icon(c: &mut Cuts) {
    let all: Vec<&Shape> = Mockup::icon().shapes.iter().collect();
    let body = format!(
        "<defs><clipPath id=\"app-icon-tile\">\
         <rect x=\"6\" y=\"6\" width=\"52\" height=\"52\" rx=\"12\"/></clipPath></defs>\
         <g clip-path=\"url(#app-icon-tile)\">\
         <g transform=\"matrix(0.1015625 0 0 0.1015625 6 6)\">{}</g></g>",
        body(&all)
    );
    c.parts.push(part("app_icon", 0.0, 0.0, 64.0, 64.0, &body));
}

/// The GENERATE menu's button symbols (this fork), from `assets/mockup/randomizer.svg`: the
/// white ones of the ALTER row, made pure white for the app to tint. Each is the 17 x 17 box
/// around the middle of its button (the left column, from 4 to 88.5, in five), in the menu's
/// order there: up, down, accent, slide, note.
pub const GENERATE_SYMBOLS: [&str; 5] = [
    "gen_sym_up",
    "gen_sym_down",
    "gen_sym_accent",
    "gen_sym_slide",
    "gen_sym_note",
];

fn generate_symbols(c: &mut Cuts) {
    let (y0, y1) = (37.5, 54.5);
    let cell = (88.5 - 4.0) / 5.0;
    let m = Mockup::randomizer();
    for (i, name) in GENERATE_SYMBOLS.into_iter().enumerate() {
        let x = 4.0 + cell * i as f32;
        let v: Vec<&Shape> = m
            .shapes
            .iter()
            .filter(|s| s.hex().as_deref() == Some("#e9edf2"))
            .filter(|s| (x..x + cell).contains(&s.bbox.cx()) && (y0..y1).contains(&s.bbox.cy()))
            .collect();
        assert!(!v.is_empty(), "randomizer.svg has no symbol {name}");
        let cx = x + cell / 2.0;
        let white = recolor(&v, &[("#e9edf2", "#ffffff")]);
        c.parts.push(part(name, cx - 8.5, y0, 17.0, 17.0, &white));
    }
}

/// Replaces the generated parts by the cut ones of the same name (and adds new ones).
pub fn apply(parts: &mut Vec<Part>) {
    for p in &cuts().parts {
        match parts.iter_mut().find(|q| q.name == p.name) {
            Some(q) => *q = p.clone(),
            None => parts.push(p.clone()),
        }
    }
}

/// Puts the controls of the done sections where the mockup has them.
pub fn place(l: &mut crate::layout::Layout) {
    let places = &cuts().places;
    for (sec, kind, centers) in &cuts().near {
        for c in l
            .ctls
            .iter_mut()
            .filter(|c| &c.section == sec && c.kind == *kind)
        {
            let (x, y) = (c.x + c.w / 2.0, c.y + c.h / 2.0);
            let d = |p: &(f32, f32)| (p.0 - x).powi(2) + (p.1 - y).powi(2);
            let best = centers
                .iter()
                .min_by(|a, b| d(a).total_cmp(&d(b)))
                .expect("centers");
            assert!(d(best) < 14.0 * 14.0, "{} has no mockup center near", c.id);
            c.x = best.0 - c.w / 2.0;
            c.y = best.1 - c.h / 2.0;
        }
    }
    for c in &mut l.ctls {
        // `id#kind` for an id two controls share (the 303's ACCENT knob and flag)
        let both = format!("{}#{}", c.id, c.kind);
        if let Some(&(x, y)) = places.get(&both).or_else(|| places.get(&c.id)) {
            c.x = x;
            c.y = y;
        }
    }
}

/// The seven segments a .. g of each digit 0 ..= 9.
const DIGITS: [[bool; 7]; 10] = {
    const T: bool = true;
    const F: bool = false;
    [
        [T, T, T, T, T, T, F],
        [F, T, T, F, F, F, F],
        [T, T, F, T, T, F, T],
        [T, T, T, T, F, F, T],
        [F, T, T, F, F, T, T],
        [T, F, T, T, F, T, T],
        [T, F, T, T, T, T, T],
        [T, T, T, F, F, F, F],
        [T, T, T, T, T, T, T],
        [T, T, T, T, F, T, T],
    ]
};

/// This fork: the letters a display shows (the reverb's TYPEs, `crate::layout`), as digits'
/// frames `{family}_{letter}`: H, A, r, P, L (O is the 0, S the 5).
const LETTERS: [(char, [bool; 7]); 5] = {
    const T: bool = true;
    const F: bool = false;
    [
        ('H', [F, T, T, F, T, T, T]),
        ('A', [T, T, T, F, T, T, T]),
        ('r', [F, F, F, F, T, F, T]),
        ('P', [T, T, F, F, T, T, T]),
        ('L', [F, F, F, T, T, T, F]),
    ]
};

/// The lit and unlit color of the segments.
const SEG_ON: &str = "#ff3b2f";
const SEG_OFF: &str = "#3a1a17";

/// The digit frames `{family}_0` .. `_9` and `_blank`, 9 x 16, cut from the seven segments
/// `seg` (a .. g, the mockup's order) of a digit whose cell's top-left corner is (`x`, `y`).
fn digits(c: &mut Cuts, family: &str, seg: &[&Shape], x: f32, y: f32) {
    let one = |on: [bool; 7]| -> String {
        seg.iter()
            .zip(on)
            .map(|(s, on)| {
                let col = if on { SEG_ON } else { SEG_OFF };
                let hex = s.hex().unwrap();
                s.svg()
                    .replace(&format!("\"{hex}\""), &format!("\"{col}\""))
            })
            .collect()
    };
    for (d, on) in DIGITS.iter().enumerate() {
        c.parts
            .push(part(&format!("{family}_{d}"), x, y, 9.0, 16.0, &one(*on)));
    }
    if family == "segb" {
        for (ch, on) in LETTERS {
            c.parts
                .push(part(&format!("{family}_{ch}"), x, y, 9.0, 16.0, &one(on)));
        }
    }
    c.parts.push(part(
        &format!("{family}_blank"),
        x,
        y,
        9.0,
        16.0,
        &one([false; 7]),
    ));
}

/// The rotation in degrees of the pointer shapes `v` (the mockup draws a knob at some value).
fn pointer_angle(v: &[&Shape]) -> f32 {
    v[0].rot
}

/// A knob's body and pointer parts, `w` x `h` around the center (`cx`, `cy`) of the mockup's
/// knob: the pointer turned back upright.
fn knob(c: &mut Cuts, name: &str, body_v: &[&Shape], ptr: &[&Shape], k: (f32, f32, f32, f32)) {
    let (cx, cy, w, h) = k;
    let (x, y) = (cx - w / 2.0, cy - h / 2.0);
    c.parts
        .push(part(&format!("{name}_body"), x, y, w, h, &body(body_v)));
    let a = -pointer_angle(ptr);
    let up = format!(
        r#"<g transform="rotate({} {} {})">{}</g>"#,
        crate::svg::n(a),
        crate::svg::n(cx),
        crate::svg::n(cy),
        body(ptr)
    );
    c.parts
        .push(part(&format!("{name}_pointer"), x, y, w, h, &up));
}

/// The top bar: the shuffle knob, the displays and their arrows, the mode switch, the
/// transport buttons, the loop button and the logo.
fn top_bar(c: &mut Cuts) {
    let m = Mockup::panel_1();
    // the shuffle knob: its track and body, the value arc (drawn by the app) left out
    let kb = grps(m, &["1.21.0", "1.21.1"]);
    let kp = grp(m, "1.21.3");
    let ka = grp(m, "1.21.2");
    let body_c = bbox(&grp(m, "1.21.1"));
    let (cx, cy) = (body_c.cx(), body_c.cy());
    knob(c, "knob_22", &kb, &kp, (cx, cy, 22.0, 22.0));
    c.take(&kb);
    c.take(&kp);
    c.take(&ka);
    c.place("transport.shuffle", cx - 11.0, cy - 11.0);

    // the displays: the segments are the digit frames, the wells stay in the background
    let segs = |d: &str, k: usize| -> Vec<&Shape> {
        (0..7)
            .map(|i| grp(m, &format!("{d}.{}", 2 + 7 * k + i))[0])
            .collect()
    };
    let tempo = segs("1.4", 0);
    let cell = bbox(&tempo);
    // the cell's top-left corner: the segments sit 1.2 in and 1.5 down
    let (sx, sy) = ((cell.x0 - 1.2).round(), (cell.y0 - 1.5).round());
    digits(c, "seg", &tempo, sx, sy);
    digits(c, "segb", &tempo, sx, sy);
    for (d, id) in [
        ("1.4", "tempo"),
        ("1.5", "bar"),
        ("1.6", "loop_start"),
        ("1.7", "loop_length"),
    ] {
        for k in 0..3 {
            c.take(&segs(d, k));
        }
        let b = bbox(&segs(d, 0));
        c.place(
            &format!("transport.{id}"),
            (b.x0 - 1.2).round(),
            (b.y0 - 1.5).round(),
        );
    }

    // the arrows: the two keys of each pair (its frame stays in the background)
    let inc = grps(m, &["1.22.1", "1.22.2"]);
    let dec = grps(m, &["1.22.3", "1.22.4"]);
    for (name, v) in [("arrow_inc", &inc), ("arrow_dec", &dec)] {
        let b = bbox(&grp(
            m,
            if name == "arrow_inc" {
                "1.22.1"
            } else {
                "1.22.3"
            },
        ));
        let rest = body(v);
        let pressed = recolor(v, &[("#2c3542", "#56647a")]);
        c.parts.push(part(
            &format!("{name}_rest"),
            b.x0,
            b.y0,
            b.w(),
            b.h(),
            &rest,
        ));
        c.parts.push(part(
            &format!("{name}_pressed"),
            b.x0,
            b.y0,
            b.w(),
            b.h(),
            &pressed,
        ));
    }
    for (g, id) in [
        ("1.22", "tempo"),
        ("1.39", "bar"),
        ("1.40", "loop_start"),
        ("1.41", "loop_length"),
    ] {
        let up = grp(m, &format!("{g}.1"));
        let down = grp(m, &format!("{g}.3"));
        c.take(&grp(m, &format!("{g}.1")));
        c.take(&grp(m, &format!("{g}.2")));
        c.take(&grp(m, &format!("{g}.3")));
        c.take(&grp(m, &format!("{g}.4")));
        let (u, d) = (bbox(&up), bbox(&down));
        c.place(&format!("transport.{id}_up"), u.x0, u.y0);
        c.place(&format!("transport.{id}_down"), d.x0, d.y0);
    }

    // the mode switch (this fork): three keys side by side over the transport keys, PAT, SNG
    // and ARR, in place of the drawing's switch and its two labels
    let old = grps(m, &["1.8", "1.9", "1.23", "1.24", "1.25"]);
    c.take(&old);
    for pos in 0..3 {
        c.parts.push(crate::parts::mode_switch(pos));
    }
    c.place("transport.mode", 157.0, 4.5);

    // the transport keys (the user's top bar, in the transport section's coordinates): face and
    // icon; lit is the play key's face, pressed a shade. The first mockup's keys, their frame
    // and its loop key are left out of the background, the frame is the top bar's
    let t = Mockup::top_bar();
    for g in 27..=38 {
        c.take(&grp(m, &format!("1.{g}")));
    }
    c.take(&grp(m, "1.42"));
    let frame: String = (grp(t, "0.16.0").iter())
        .map(|s| s.transformed("translate(16 0)"))
        .collect();
    c.replace(&grp(m, "1.26"), &frame);
    let keys: [(&str, &[&str], bool); 5] = [
        ("play", &["0.16.1", "0.16.2"], true),
        ("stop", &["0.16.3", "0.16.4"], false),
        ("rewind", &["0.16.5", "0.16.6", "0.16.7"], false),
        ("ff", &["0.16.8", "0.16.9", "0.16.10"], false),
        ("record", &["0.16.11", "0.16.15"], true),
    ];
    for (name, chains, has_lit) in keys {
        let v = grps(t, chains);
        let face = grp(t, chains[0]);
        let b = bbox(&face);
        let face_hex = face[0].hex().unwrap();
        let rest = recolor(&face, &[(face_hex.as_str(), "#2c3542")]) + &body(&v[1..]);
        let pressed = format!("{rest}{}", shade(&face, 0.2));
        let mk = |state: &str, svg: &str| {
            part(
                &format!("btn_{name}_{state}"),
                b.x0,
                b.y0,
                b.w(),
                b.h(),
                svg,
            )
        };
        c.parts.push(mk("rest", &rest));
        c.parts.push(mk("pressed", &pressed));
        if has_lit {
            let lit = if name == "record" {
                recolor(&face, &[(face_hex.as_str(), "#e2413b")])
                    + &recolor(&v[1..], &[("#e2413b", "#fbfbf8")])
            } else {
                recolor(&face, &[(face_hex.as_str(), "#56647a")]) + &body(&v[1..])
            };
            c.parts.push(mk("lit", &lit));
        }
        c.place(&format!("transport.{name}"), b.x0 + 16.0, b.y0);
    }

    // the loop key, the sixth of them: on is amber with a dark sign, off dark with an amber one
    let face = grp(t, "0.16.13");
    let sign = grp(t, "0.16.14");
    let b = bbox(&face);
    let on = format!("{}{}", body(&face), body(&sign));
    let off =
        recolor(&face, &[("#ffb000", "#2c3542")]) + &recolor(&sign, &[("#1b1c1e", "#ffb000")]);
    c.parts
        .push(part("toggle_loop_on", b.x0, b.y0, b.w(), b.h(), &on));
    c.parts
        .push(part("toggle_loop_off", b.x0, b.y0, b.w(), b.h(), &off));
    c.place("transport.loop", b.x0 + 16.0, b.y0);

    // the old logo's shapes are left out of the background: the ORB-338X logo is drawn over
    // it (`logo`)
    for g in 13..=20 {
        c.take(&grp(m, &format!("1.{g}")));
    }
    logo(c);

    c.background(
        m,
        "top-bar",
        "bg_transport",
        Bx::new(16.0, 0.0, 592.0, 50.0),
    );

    // the wood at the panel's sides
    let wood = grp(m, "0.1");
    c.parts
        .push(part("wood", 0.0, 0.0, 16.0, 510.0, &body(&wood)));
}

/// The ORB-338X logo (this fork), from the user's top bar (`Mockup::top_bar`, in the transport
/// section's coordinates): each piece of `parts::LOGO_PIECES` on the logo's box, and `logo`,
/// all of them. The icon's stripes are clipped to its rounded tile, as in the drawing.
fn logo(c: &mut Cuts) {
    use crate::parts::{LOGO_BOX, LOGO_H, LOGO_PIECES, LOGO_W};
    let m = Mockup::top_bar();
    let groups = [
        "0.11.1.0.0",
        "0.11.1.0.1",
        "0.11.1.0.2",
        "0.11.1.0.3",
        "0.11.1.1",
        "0.11.1.2",
        "0.11.1.3",
        "0.11.1.4",
        "0.11.0",
        "0.12",
    ];
    let mut whole = String::new();
    for (name, g) in LOGO_PIECES.iter().zip(groups) {
        let shapes = grp(m, g);
        assert!(!shapes.is_empty(), "the top bar's group {g}");
        let mut b = body(&shapes);
        if *name == "logo_icon" {
            b = format!(
                "<defs><clipPath id=\"logo-icon-tile\">\
                 <rect x=\"555\" y=\"13\" width=\"24\" height=\"24\" rx=\"3\"/></clipPath></defs>\
                 <g clip-path=\"url(#logo-icon-tile)\">{b}</g>"
            );
        }
        whole.push_str(&b);
        c.parts
            .push(part(name, LOGO_BOX.0, LOGO_BOX.1, LOGO_W, LOGO_H, &b));
    }
    c.parts
        .push(part("logo", LOGO_BOX.0, LOGO_BOX.1, LOGO_W, LOGO_H, &whole));
}

/// The shapes `v` with shape `i`'s plain fill painted `cols[i]` (`""` keeps it).
fn restyle(v: &[&Shape], cols: &[&str]) -> String {
    let mut out = String::new();
    for (i, sh) in v.iter().enumerate() {
        let mut t = sh.svg();
        if let (Some(hex), Some(col)) = (sh.hex(), cols.get(i))
            && !col.is_empty()
        {
            t = t.replace(&format!("fill=\"{hex}\""), &format!("fill=\"{col}\""));
        }
        out.push_str(&t);
    }
    out
}

/// An LED part `w` x `h` around the center of the shapes' circle `core` (the dark disc).
fn led(c: &mut Cuts, name: &str, v: &[&Shape], core: &Shape, w: f32, h: f32) {
    let (cx, cy) = (core.bbox.cx(), core.bbox.cy());
    c.parts
        .push(part(name, cx - w / 2.0, cy - h / 2.0, w, h, &body(v)));
}

/// The pattern sections of mockup 1, by row.
const PATTERN_SEC: [&str; 4] = [
    "pattern-303-a",
    "pattern-303-b",
    "pattern-808",
    "pattern-909",
];

/// The pattern section of row `r`: the on LED, the eight pattern and four bank buttons, the
/// shuffle key, the steps display and its arrows, and the row's focus bar.
fn pattern(c: &mut Cuts, r: usize) {
    let m = Mockup::panel_1();
    let g = 6 + r;
    let at = |k: usize| format!("{g}.{k}");
    let sec = format!("pattern{}", r + 1);
    // the on LED (lit in the mockup; unlit as the mixer's second channel has it)
    let on = grp(m, &at(8));
    if r == 0 {
        led(c, "power_13x13_on", &on, grp(m, &at(8))[1], 13.0, 13.0);
        let off = grp(m, "11.4");
        led(c, "power_13x13_off", &off, off[1], 13.0, 13.0);
    }
    let core = on[1].bbox;
    c.place(&format!("{sec}.on"), core.cx() - 6.5, core.cy() - 6.5);
    c.take(&on);

    // the pattern buttons: rim, face, digit; the lit one red with a white digit
    const PAT_ON: [&str; 3] = ["#9c2b25", "#e8503f", "#fbfbf8"];
    const PAT_OFF: [&str; 3] = ["#a7afba", "#dde1e6", "#1b1c1e"];
    // (this fork: a pattern with nothing in it gray, the arranger's chosen one green)
    const PAT_EMPTY: [&str; 3] = ["#6e7b8c", "#a1acba", "#1b1c1e"];
    const PAT_PICK: [&str; 3] = ["#25a23a", "#53d86a", "#fbfbf8"];
    for k in 0..8 {
        let v = grp(m, &at(9 + k));
        let b = bbox(&v);
        if r == 0 {
            for (state, cols) in [
                ("on", PAT_ON),
                ("off", PAT_OFF),
                ("empty", PAT_EMPTY),
                ("pick", PAT_PICK),
            ] {
                let name = format!("pat_btn_{}_{state}", k + 1);
                c.parts
                    .push(part(&name, b.x0, b.y0, b.w(), b.h(), &restyle(&v, &cols)));
            }
        }
        c.take(&v);
        c.place(&format!("{sec}.pattern{}", k + 1), b.x0, b.y0);
    }
    // the bank buttons: the chosen one orange
    const BANK_ON: [&str; 3] = ["#a85d14", "#f08a24", "#1b1c1e"];
    const BANK_OFF: [&str; 3] = ["#2c3542", "#4e5a6b", "#9aa7b8"];
    for (i, name) in ["A", "B", "C", "D"].into_iter().enumerate() {
        let v = grp(m, &at(17 + i));
        let b = bbox(&v);
        if r == 0 {
            for (state, cols) in [("on", BANK_ON), ("off", BANK_OFF)] {
                let part_name = format!("bank_btn_{name}_{state}");
                c.parts.push(part(
                    &part_name,
                    b.x0,
                    b.y0,
                    b.w(),
                    b.h(),
                    &restyle(&v, &cols),
                ));
            }
        }
        c.take(&v);
        c.place(&format!("{sec}.bank{name}"), b.x0, b.y0);
    }
    // the shuffle key: light, red while on
    let v = grp(m, &at(21));
    let b = bbox(&v);
    if r == 0 {
        for (state, cols) in [("on", PAT_ON), ("off", PAT_OFF)] {
            let name = format!("toggle_shuffle_{state}");
            c.parts
                .push(part(&name, b.x0, b.y0, b.w(), b.h(), &restyle(&v, &cols)));
        }
    }
    c.take(&v);
    c.place(&format!("{sec}.shuffle"), b.x0, b.y0);
    // the steps display (its well stays) and its arrows (their frame stays)
    let digits_v: Vec<&Shape> = (0..14)
        .map(|i| grp(m, &format!("{g}.5.2.{i}"))[0])
        .collect();
    c.take(&digits_v);
    let (x, y) = display_at(&digits_v[..7], 19.0, 2);
    c.place(&format!("{sec}.steps"), x, y);
    for (k, id) in [(1, "steps_up"), (3, "steps_down")] {
        let key = grp(m, &format!("{g}.22.{k}"));
        let b = bbox(&key);
        c.take(&key);
        c.take(&grp(m, &format!("{g}.22.{}", k + 1)));
        c.place(&format!("{sec}.{id}"), b.x0, b.y0);
    }
    // the row's focus bar, right of the section
    let gap = grp(m, &at(6));
    let bar = grp(m, &at(7));
    if r == 0 {
        let b = bbox(&gap);
        let lit = format!("{}{}", body(&gap), body(&bar));
        let unlit = format!("{}{}", body(&gap), recolor(&bar, &[("#f08a24", "#2c3542")]));
        c.parts
            .push(part("focus_on", b.x0, b.y0, b.w(), b.h(), &lit));
        c.parts
            .push(part("focus_off", b.x0, b.y0, b.w(), b.h(), &unlit));
    }
    c.take(&gap);
    c.take(&bar);
    if r == 0 {
        c.background(
            m,
            PATTERN_SEC[0],
            "bg_pattern",
            Bx::new(16.0, 50.0, 70.0, 115.0),
        );
    }
}

/// A press overlay over box `b`: the generated parts' gray veil.
fn veil(b: &Bx) -> String {
    format!(
        "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"2\" fill=\"#808080\" \
         fill-opacity=\"0.4\"/>",
        crate::svg::n(b.x0),
        crate::svg::n(b.y0),
        crate::svg::n(b.w()),
        crate::svg::n(b.h())
    )
}

/// The shape's SVG with color `from` (fill or stroke) replaced by `to`.
fn swap(s: &Shape, from: &str, to: &str) -> String {
    s.svg()
        .replace(&format!("\"{from}\""), &format!("\"{to}\""))
}

/// The SVG of the shapes moved by (`dx`, `dy`).
fn moved(v: &[&Shape], dx: f32, dy: f32) -> String {
    format!(
        r#"<g transform="translate({} {})">{}</g>"#,
        crate::svg::n(dx),
        crate::svg::n(dy),
        body(v)
    )
}

/// The ids of the 303's keys by the mockup's key groups: the white keys (left to right),
/// then the black ones.
const KEYS_303: [(usize, &str); 13] = [
    (93, "key0"),
    (94, "key2"),
    (95, "key4"),
    (96, "key5"),
    (97, "key7"),
    (98, "key9"),
    (99, "key11"),
    (100, "key12"),
    (101, "key1"),
    (102, "key3"),
    (103, "key6"),
    (108, "key8"),
    (110, "key10"),
];

/// The 303's flags, by the mockup's groups.
const FLAGS_303: [(usize, &str, &str); 5] = [
    (111, "down", "down_led"),
    (112, "up", "up_led"),
    (113, "accent", "accent_led"),
    (114, "slide", "slide_led"),
    (115, "note_pause", "note_led"),
];

/// The 303's chosen waveform, lit (this fork: light cyan).
const CYAN: &str = "#b0f6ff";
/// A 303 key of the chosen scale (this fork, from `assets/mockup/303.svg`): the light cyan
/// face and the darker cyan border.
const SCALE_KEY: [(&str, &str); 2] = [("#fbfbf8", CYAN), ("#c4c7cb", "#4fbfcb")];

/// The 303's knobs, left to right.
const KNOBS_303: [&str; 6] = ["tune", "cutoff", "reso", "envmod", "decay", "accent"];

/// Bass synth `k` (0, 1): its waveform, knobs, LFO rows, key band and step editor.
fn tb303(c: &mut Cuts, k: usize) {
    let m = Mockup::panel_1();
    let g = 2 + k;
    let at = |i: usize| format!("{g}.{i}");
    let sub = |i: usize, j: usize| format!("{g}.{i}.{j}");
    let sec = format!("tb303_{}", k + 1);
    let first = k == 0;

    // the waveform: the saw (chosen, white) and the square (dim)
    let wave = grp(m, &at(67));
    if first {
        let frame = grps(m, &[&sub(67, 0), &sub(67, 1), &sub(67, 2)]);
        let saw = grp(m, &sub(67, 4))[0];
        let square = grp(m, &sub(67, 5))[0];
        let b = bbox(&frame);
        // the chosen one light cyan (this fork's wish over the mockup's white)
        let (white, dim) = ("#fbfbf8", "#68696b");
        let w0 = format!("{}{}{}", body(&frame), swap(saw, white, CYAN), square.svg());
        let w1 = format!(
            "{}{}{}",
            body(&frame),
            swap(saw, white, dim),
            swap(square, dim, CYAN)
        );
        c.parts
            .push(part("switch_wave_0", b.x0, b.y0, b.w(), b.h(), &w0));
        c.parts
            .push(part("switch_wave_1", b.x0, b.y0, b.w(), b.h(), &w1));
    }
    let b = bbox(&wave);
    c.take(&wave);
    c.place(&format!("{sec}.wave"), b.x0, b.y0);
    // the sub-oscillator's knob right of the waveform (this fork, the user's 303.svg): the
    // LFO rows' small knob, its center level with theirs
    let s3 = Mockup::tb303();
    let sub_knob = bbox(&grp(s3, SUB_KNOB_303));
    let (sx, sy) = (sub_knob.cx(), sub_knob.cy());
    let oy = 50.0 + 115.0 * k as f32;
    c.place(&format!("{sec}.sub"), 90.0 + sx - 6.0, oy + sy - 6.0);

    // the knobs: track, bezel and body; the lower cap turns with the pointer
    for (i, id) in KNOBS_303.iter().enumerate() {
        let gi = 68 + i;
        let v = grp(m, &at(gi));
        let bezel = bbox(&grp(m, &format!("{g}.{gi}.1")));
        let (cx, cy) = (bezel.cx(), bezel.cy());
        if first && i == 0 {
            let kb = grps(m, &[&sub(gi, 0), &sub(gi, 1), &sub(gi, 2)]);
            let kp = grps(m, &[&sub(gi, 3), &sub(gi, 5)]);
            knob(c, "knob_303", &kb, &kp, (cx, cy, 27.0, 27.0));
        }
        c.take(&v);
        c.place(&format!("{sec}.{id}#knob"), cx - 13.5, cy - 13.5);
    }

    // the LFO rows: RATE and AMOUNT knobs and the mode buttons, under CUTOFF .. ACCENT
    for (j, id) in KNOBS_303[1..].iter().enumerate() {
        let (rate, amt, mode) = (74 + 3 * j, 75 + 3 * j, 76 + 3 * j);
        for (gi, ctl) in [(rate, "lfo"), (amt, "amt")] {
            let v = grp(m, &at(gi));
            let body_b = bbox(&grp(m, &sub(gi, 1)));
            let (cx, cy) = (body_b.cx(), body_b.cy());
            if first && j == 0 && ctl == "lfo" {
                let kb = grps(m, &[&sub(gi, 0), &sub(gi, 1)]);
                let kp = grp(m, &sub(gi, 3));
                knob(c, "knob_lfo", &kb, &kp, (cx, cy, 12.0, 12.0));
            }
            c.take(&v);
            c.place(&format!("{sec}.{id}_{ctl}"), cx - 6.0, cy - 6.0);
        }
        let v = grp(m, &at(mode));
        let b = bbox(&v);
        if first && j == 0 {
            // the note lit (tempo sync) or dim; the sine or (from the next row) the random sine
            let frame = grps(m, &[&sub(mode, 0), &sub(mode, 1), &sub(mode, 2)]);
            let note = grp(m, &sub(mode, 3));
            let sine = grp(m, &sub(mode, 4));
            let random = grp(m, &sub(mode + 3, 4));
            let dx = b.x0 - bbox(&grp(m, &at(mode + 3))).x0;
            for sync in [false, true] {
                for hold in [false, true] {
                    // the Randomizer's note (the user's `sync on blue.svg`, `sync off blue.svg`)
                    // in the mockup's note's place: blue when lit, dim blue when not
                    let nb = bbox(&note);
                    let (x, y) = (nb.cx() - 2.5, nb.cy() - 4.0);
                    let color = if sync { "#3593ff" } else { "#34557f" };
                    let n = format!(
                        r#"<path d="{SYNC_NOTE}" transform="translate({} {})" fill="{color}"/>"#,
                        crate::svg::n(x),
                        crate::svg::n(y)
                    );
                    let w = if hold {
                        moved(&random, dx, 0.0)
                    } else {
                        body(&sine)
                    };
                    let name = format!("lfo_mode_{}{}", sync as u8, hold as u8);
                    let svg = format!("{}{n}{w}", body(&frame));
                    c.parts.push(part(&name, b.x0, b.y0, b.w(), b.h(), &svg));
                }
            }
        }
        c.take(&v);
        c.place(&format!("{sec}.{id}_lfo_mode"), b.x0, b.y0);
    }

    // the step LEDs and their numbers
    for i in 0..16 {
        let led_v = grp(m, &format!("{g}.89.{i}"));
        let num = grp(m, &format!("{g}.89.{}", 16 + i));
        let lb = bbox(&led_v);
        let (x, y) = (lb.x0 - 1.0, lb.y0 - 1.0);
        if first {
            if i == 0 {
                for (state, col) in [
                    ("off", "#4a2a28"),
                    ("on", "#e2413b"),
                    ("sel", "#53d86a"),
                    ("play", "#f2c531"),
                ] {
                    let svg = recolor(&led_v, &[("#e2413b", col)]);
                    c.parts
                        .push(part(&format!("stepled_{state}"), x, y, 8.0, 8.0, &svg));
                }
            }
            let n = i + 1;
            c.parts
                .push(part(&format!("stepnum_{n}"), x, y, 8.0, 8.0, &body(&num)));
            let dim = recolor(&num, &[("#1b1c1e", "#9a5c56")]);
            c.parts
                .push(part(&format!("stepnum_{n}_off"), x, y, 8.0, 8.0, &dim));
        }
        c.take(&led_v);
        c.take(&num);
        c.place(&format!("{sec}.stepled{}", i + 1), x, y);
    }

    // RNDM: the GENERATE menu's key; its name green while the menu is open
    let v = grp(m, &at(90));
    let b = bbox(&v);
    if first {
        let rest = body(&v);
        c.parts
            .push(part("btn_rndm_rest", b.x0, b.y0, b.w(), b.h(), &rest));
        let pressed = format!("{rest}{}", veil(&bbox(&grp(m, &sub(90, 1)))));
        c.parts
            .push(part("btn_rndm_pressed", b.x0, b.y0, b.w(), b.h(), &pressed));
        let on = recolor(&v, &[("#1b1c1e", "#2fbf4a")]);
        c.parts
            .push(part("btn_rndm_on", b.x0, b.y0, b.w(), b.h(), &on));
    }
    c.take(&v);
    c.place(&format!("{sec}.generate"), b.x0, b.y0);

    // an LED part 8 x 8 around the mockup's 6 x 6 LED
    let led_at = |v: &[&Shape]| {
        let b = bbox(v);
        (b.cx() - 4.0, b.cy() - 4.0)
    };
    // pitch mode (its LED over it) and clear
    for (gi, name, id) in [
        (91, "btn_pitch", "pitch_button"),
        (92, "btn_clear", "clear"),
    ] {
        let key = grps(m, &[&sub(gi, 0), &sub(gi, 1)]);
        let b = bbox(&key);
        if first {
            let rest = body(&key);
            let pressed = format!("{rest}{}", veil(&bbox(&grp(m, &sub(gi, 0)))));
            c.parts.push(part(
                &format!("{name}_rest"),
                b.x0,
                b.y0,
                b.w(),
                b.h(),
                &rest,
            ));
            c.parts.push(part(
                &format!("{name}_pressed"),
                b.x0,
                b.y0,
                b.w(),
                b.h(),
                &pressed,
            ));
        }
        c.take(&grp(m, &at(gi)));
        c.place(&format!("{sec}.{id}"), b.x0, b.y0);
    }
    let pitch_led = grp(m, &sub(91, 2));
    let (x, y) = led_at(&pitch_led);
    c.place(&format!("{sec}.pitch_led"), x, y);

    // the keys and the flags: the key (border, rim, face) and its LED above it
    let key_parts = |c: &mut Cuts, name: &str, gi: usize, scale: bool| {
        let key = grps(m, &[&sub(gi, 0), &sub(gi, 1)]);
        let b = bbox(&key);
        let rest = body(&key);
        let pressed = format!("{rest}{}", veil(&bbox(&grp(m, &sub(gi, 0)))));
        c.parts.push(part(
            &format!("{name}_rest"),
            b.x0,
            b.y0,
            b.w(),
            b.h(),
            &rest,
        ));
        c.parts.push(part(
            &format!("{name}_pressed"),
            b.x0,
            b.y0,
            b.w(),
            b.h(),
            &pressed,
        ));
        if scale {
            let lit = recolor(&key, &SCALE_KEY);
            c.parts.push(part(
                &format!("{name}_scale"),
                b.x0,
                b.y0,
                b.w(),
                b.h(),
                &lit,
            ));
        }
    };
    if first {
        key_parts(c, "key_white", 94, true);
        key_parts(c, "key_black", 101, true);
        key_parts(c, "btn_flag", 111, false);
        // the LEDs: lit as the first key's, unlit as the second's
        for (gi, name) in [(93, "led_8_on"), (94, "led_8_off")] {
            let v = grp(m, &sub(gi, 2));
            let (x, y) = led_at(&v);
            c.parts.push(part(name, x, y, 8.0, 8.0, &body(&v)));
        }
    }
    let mut keys: Vec<(usize, String, String)> = KEYS_303
        .iter()
        .map(|&(gi, id)| (gi, id.to_string(), format!("{id}_led")))
        .collect();
    keys.extend(
        FLAGS_303
            .iter()
            .map(|&(gi, id, led)| (gi, id.to_string(), led.to_string())),
    );
    for (gi, id, led_id) in keys {
        let key = grps(m, &[&sub(gi, 0), &sub(gi, 1)]);
        let b = bbox(&key);
        c.place(&format!("{sec}.{id}#trigger"), b.x0, b.y0);
        let (x, y) = led_at(&grp(m, &sub(gi, 2)));
        c.place(&format!("{sec}.{led_id}"), x, y);
        c.take(&grp(m, &at(gi)));
    }
    // the mockup's second copy of a black key
    c.take(&grp(m, &at(109)));

    if first {
        // the dark panels left (PITCH, CLEAR) and right (EDIT STEP .. NOTE) of the keys: the
        // user's drawings (assets/mockup/303_left.svg, 303_right.svg) at the mockup's corners
        for (chains, svg, prefix) in [
            (["2.30", "2.31"], mockup::TB303_LEFT, "ml"),
            (["2.44", "2.45"], mockup::TB303_RIGHT, "mn"),
        ] {
            let old = grps(m, &chains);
            let b = bbox(&old);
            let new = Mockup::parse(svg, prefix);
            let all: Vec<&Shape> = new.shapes.iter().collect();
            let at = format!("translate({} {})", b.x0, b.y0);
            c.replace(&old, &format!(r#"<g transform="{at}">{}</g>"#, body(&all)));
        }
        // the SUB label over the sub-oscillator's knob (this fork, the user's 303.svg)
        let label: Vec<&Shape> = grp(Mockup::tb303(), SUB_LABEL_303);
        let extra = format!(r#"<g transform="translate(90 50)">{}</g>"#, body(&label));
        c.background_with(
            m,
            "_303-a",
            "bg_tb303",
            Bx::new(90.0, 50.0, 366.0, 115.0),
            &extra,
        );
    }
}

/// The groups of the user's 303.svg (`Mockup::tb303`): the SUB label and the sub-oscillator's
/// knob's body (this fork).
const SUB_LABEL_303: &str = "0.4";
const SUB_KNOB_303: &str = "0.79.1";

/// The shape's SVG with its plain fill `color` at `opacity` (1: opaque).
fn tint(s: &Shape, color: &str, opacity: f32) -> String {
    let hex = s.hex().unwrap_or_default();
    let mut svg = s.svg();
    if let Some(i) = svg.find(" fill-opacity=\"") {
        let end = svg[i + 15..].find('"').unwrap() + i + 16;
        svg.replace_range(i..end, "");
    }
    let to = if opacity < 1.0 {
        format!("fill=\"{color}\" fill-opacity=\"{opacity}\"")
    } else {
        format!("fill=\"{color}\"")
    };
    svg.replace(&format!("fill=\"{hex}\""), &to)
}

/// The center of the shapes' box.
fn center(v: &[&Shape]) -> (f32, f32) {
    let b = bbox(v);
    (b.cx(), b.cy())
}

/// The 808's knobs in the order of the mockup's groups 4.21 ...
const KNOBS_808: [&str; 22] = [
    "ac_level",
    "bd_level",
    "bd_tone",
    "bd_decay",
    "sd_level",
    "sd_tone",
    "sd_snappy",
    "lt_level",
    "lt_tuning",
    "mt_level",
    "mt_tuning",
    "ht_level",
    "ht_tuning",
    "rs_level",
    "cp_level",
    "cb_level",
    "cy_level",
    "cy_tone",
    "cy_decay",
    "oh_level",
    "oh_decay",
    "ch_level",
];

/// The 808's name pills by the mockup's groups: the twelve lower ones (AC .. CH), then the
/// upper ones (LC .. MA).
const PILLS_808: [(usize, &str); 17] = [
    (4, "AC"),
    (5, "BD"),
    (6, "SD"),
    (8, "LT"),
    (10, "MT"),
    (12, "HT"),
    (14, "RS"),
    (16, "CP"),
    (17, "CB"),
    (18, "CY"),
    (19, "OH"),
    (20, "CH"),
    (7, "LC"),
    (9, "MC"),
    (11, "HC"),
    (13, "CL"),
    (15, "MA"),
];

/// A drum knob's body and pointer parts from mockup group `g` (track, body, outline, arc,
/// pointer), 13 x 13.
fn drum_knob(c: &mut Cuts, m: &Mockup, name: &str, g: &str) {
    let kb = grps(
        m,
        &[&format!("{g}.0"), &format!("{g}.1"), &format!("{g}.2")],
    );
    let kp = grp(m, &format!("{g}.4"));
    let (cx, cy) = center(&grp(m, &format!("{g}.1")));
    knob(c, name, &kb, &kp, (cx, cy, 13.0, 13.0));
}

/// Drum machine A, both faces: knobs, the instrument switches, FLIP, the name pills, the steps;
/// on the FLIP face (mockup 2) the pans and the effects keys.
fn tr808(c: &mut Cuts) {
    let (m, m8) = (Mockup::panel_1(), Mockup::flip_808());
    drum_knob(c, m, "knob_808_red", "4.21");
    drum_knob(c, m, "knob_808_white", "4.23");
    for (i, id) in KNOBS_808.iter().enumerate() {
        let g = format!("4.{}", 21 + i);
        let (cx, cy) = center(&grp(m, &format!("{g}.1")));
        c.take(&grp(m, &g));
        c.place(&format!("tr808.{id}"), cx - 6.5, cy - 6.5);
    }
    // the instrument switches: the handle down (1, the mockup's) or up (0)
    for s in 0..5 {
        let g = format!("4.{}", 43 + s);
        let v = grp(m, &g);
        let b = bbox(&v);
        if s == 0 {
            let slot = grp(m, &format!("{g}.0"));
            let handle = grps(m, &[&format!("{g}.1"), &format!("{g}.2")]);
            let dy = (b.y0 + 1.0) - bbox(&handle).y0;
            let down = body(&v);
            let up = format!("{}{}", body(&slot), moved(&handle, 0.0, dy));
            c.parts
                .push(part("switch_808_1", b.x0, b.y0, b.w(), b.h(), &down));
            c.parts
                .push(part("switch_808_0", b.x0, b.y0, b.w(), b.h(), &up));
        }
        c.take(&v);
        c.place(&format!("tr808.slot{}_switch", s + 3), b.x0, b.y0);
    }
    // FLIP: off on the face, on (its LED red) on the FLIP face; the effects keys the same key
    let flip = grp(m, "4.48");
    let b = bbox(&flip);
    c.parts
        .push(part("flip_off", b.x0, b.y0, b.w(), b.h(), &body(&flip)));
    let flip_on = grp(m8, "0.32");
    c.parts
        .push(part("flip_on", b.x0, b.y0, b.w(), b.h(), &body(&flip_on)));
    c.take(&flip);
    c.take(&flip_on);
    c.place("tr808.flip", b.x0, b.y0);
    // the steps: lit and unlit of each color
    for (ci, color) in ["red", "orange", "yellow", "white"].into_iter().enumerate() {
        for (state, g) in [("on", 49 + 4 * ci), ("off", 50 + 4 * ci)] {
            let v = grp(m, &format!("4.{g}"));
            let b = bbox(&v);
            let name = format!("step808_{color}_{state}");
            c.parts
                .push(part(&name, b.x0, b.y0, b.w(), b.h(), &body(&v)));
        }
    }
    for i in 0..16 {
        let v = grp(m, &format!("4.{}", 49 + i));
        let b = bbox(&v);
        c.take(&v);
        c.place(&format!("tr808.step{}", i + 1), b.x0, b.y0);
        c.take(&grp(m8, &format!("0.{}", 85 + i)));
    }
    // the name pills: chosen, the red veil of the mockup's chosen BD over each
    let veil_v = grp(m, "4.5.1");
    let vb = bbox(&veil_v);
    for (g, name) in PILLS_808 {
        let pill = grp(m, &format!("4.{g}.0"));
        let text = grp(m, &format!("4.{g}.{}", if g == 5 { 2 } else { 1 }));
        let b = bbox(&pill);
        let svg = format!(
            "{}{}{}",
            body(&pill),
            moved(&veil_v, b.x0 - vb.x0, b.y0 - vb.y0),
            body(&text)
        );
        c.parts.push(part(
            &format!("pill808_{name}_on"),
            b.x0,
            b.y0,
            b.w(),
            b.h(),
            &svg,
        ));
    }
    c.take(&veil_v);
    c.take(&grp(m8, "0.5.1"));
    // the FLIP face (assets/mockup/flip_808.svg): the pans and the effects lamps
    for k in 1..=11 {
        let g = format!("0.{}", 20 + k);
        let (cx, cy) = center(&grp(m8, &format!("{g}.1")));
        c.take(&grp(m8, &g));
        c.place(&format!("tr808f.pan{k}"), cx - 6.5, cy - 6.5);
    }
    let lamps = |k: usize| match k {
        1 => "0.34".to_string(),
        _ => format!("0.{}", 39 + 5 * (k - 2)),
    };
    let labels = |k: usize, i: usize| match k {
        1 => format!("0.3.{}", 2 + i),
        _ => format!("0.{}", 35 + 5 * (k - 2) + i),
    };
    let look = FlipLook {
        name: "flip808",
        on: "0.34.1",
        off: "0.34.0",
        label_dx: 6.0,
        color: "#e9edf2",
    };
    flip_lamps(c, m8, "tr808f", &look, &lamps, &labels);
    let face = Bx::new(90.0, 280.0, 366.0, 115.0);
    c.background(m, "_808", "bg_tr808", face);
    c.background(m8, "_808-flipped", "bg_tr808_flip", face);
}

/// The 909's names by the mockup's lower pill groups 5.16 ... (RC first, then BD .. CC).
const NAMES_909: [(usize, &str); 11] = [
    (16, "RC"),
    (17, "BD"),
    (18, "SD"),
    (19, "LT"),
    (20, "MT"),
    (21, "HT"),
    (22, "RS"),
    (23, "CP"),
    (24, "CH"),
    (25, "OH"),
    (26, "CC"),
];

/// Drum machine B, both faces: knobs (placed by the nearest of the mockup's), FLIP, flam, the
/// header and name pills, the steps; on the FLIP face the pans and the effects keys.
fn tr909(c: &mut Cuts) {
    let (m, m9) = (Mockup::panel_1(), Mockup::flip_909());
    drum_knob(c, m, "knob_909", "5.27");
    let mut centers = Vec::new();
    for g in 27..=54 {
        let v = grp(m, &format!("5.{g}"));
        centers.push(center(&grp(m, &format!("5.{g}.1"))));
        c.take(&v);
    }
    c.near.push(("tr909".into(), "knob", centers));
    // FLIP (off on the face, on orange on the FLIP face) and flam (on red, off as FLIP's LED)
    let flip = grp(m, "5.56");
    let b = bbox(&flip);
    c.parts
        .push(part("flip909_off", b.x0, b.y0, b.w(), b.h(), &body(&flip)));
    let flip_on = grp(m9, "0.40");
    c.parts.push(part(
        "flip909_on",
        b.x0,
        b.y0,
        b.w(),
        b.h(),
        &body(&flip_on),
    ));
    c.take(&flip);
    c.take(&flip_on);
    c.place("tr909.flip", b.x0, b.y0);
    let flam = grp(m, "5.55");
    let fb = bbox(&flam);
    let led = grp(m, "5.55.2")[0];
    let key = grps(m, &["5.55.0", "5.55.1"]);
    let off_led = tint(led, "#000000", 0.188);
    // on: its LED green (this fork's wish over the mockup's red)
    let on = format!("{}{}", body(&key), tint(led, "#53d86a", 1.0));
    c.parts
        .push(part("toggle_flam_on", fb.x0, fb.y0, fb.w(), fb.h(), &on));
    let off = format!("{}{off_led}", body(&key));
    c.parts
        .push(part("toggle_flam_off", fb.x0, fb.y0, fb.w(), fb.h(), &off));
    c.take(&flam);
    c.take(&grp(m9, "0.39"));
    c.take(&grp(m9, "0.38"));
    c.place("tr909.flam_button", fb.x0, fb.y0);
    // the FLIP face (assets/mockup/flip_909.svg): the pans and the effects lamps
    for k in 1..=11 {
        let g = format!("0.{}", 26 + k);
        let (cx, cy) = center(&grp(m9, &format!("{g}.1")));
        c.take(&grp(m9, &g));
        c.place(&format!("tr909f.pan{k}"), cx - 6.5, cy - 6.5);
    }
    let lamps = |k: usize| format!("0.{}", 45 + 5 * (k - 1));
    let labels = |k: usize, i: usize| format!("0.{}", 41 + 5 * (k - 1) + i);
    let look = FlipLook {
        name: "flip909",
        on: "0.45.1",
        off: "0.45.0",
        label_dx: 6.3,
        color: "#1a1b1d",
    };
    flip_lamps(c, m9, "tr909f", &look, &lamps, &labels);
    // the steps: the light (a) and darker (b) keys, unlit, and their LED in each value's
    // color (orange, red, green) taken from a key that shows it
    let led_of = |g: usize| grp(m, &format!("5.{g}.2"));
    let x_of = |g: usize| bbox(&grp(m, &format!("5.{g}"))).x0;
    for (grp_name, base) in [("a", 58usize), ("b", 62usize)] {
        let key = grps(m, &[&format!("5.{base}.0"), &format!("5.{base}.1")]);
        let b = bbox(&key);
        let x0 = x_of(base);
        for (value, src) in [(0usize, base), (1, 57), (2, 61), (3, 67)] {
            let l = moved(&led_of(src), x0 - x_of(src), 0.0);
            let name = format!("step909_{grp_name}_{value}");
            let svg = format!("{}{l}", body(&key));
            c.parts.push(part(&name, b.x0, b.y0, b.w(), b.h(), &svg));
        }
    }
    for i in 0..16 {
        let v = grp(m, &format!("5.{}", 57 + i));
        let b = bbox(&v);
        c.take(&v);
        c.place(&format!("tr909.step{}", i + 1), b.x0, b.y0);
        c.take(&grp(m9, &format!("0.{}", 96 + i)));
    }
    // the header pill of the accent, chosen: orange with dark letters
    let head = grp(m, "5.4");
    let hb = bbox(&head);
    let on = recolor(&grp(m, "5.4.0"), &[("#4f5050", "#f08a24")])
        + &recolor(&grp(m, "5.4.1"), &[("#f08a24", "#1b1c1e")]);
    c.parts
        .push(part("head909_AC_on", hb.x0, hb.y0, hb.w(), hb.h(), &on));
    // the name pills, chosen: the orange veil (the mockup's BD has it)
    for (g, name) in NAMES_909 {
        let pill = grp(m, &format!("5.{g}.0"));
        let text = grp(m, &format!("5.{g}.{}", if g == 17 { 2 } else { 1 }));
        let b = bbox(&pill);
        let veil_svg = format!("{}{}", tint(pill[0], "#f08a24", 0.749), pill[1].svg());
        let svg = format!("{}{veil_svg}{}", body(&pill), body(&text));
        c.parts.push(part(
            &format!("name909_{name}_on"),
            b.x0,
            b.y0,
            b.w(),
            b.h(),
            &svg,
        ));
    }
    c.take(&grp(m, "5.17.1"));
    c.take(&grp(m9, "0.17.1"));
    let face = Bx::new(90.0, 395.0, 366.0, 115.0);
    c.background(m, "_909", "bg_tr909", face);
    c.background(m9, "_909-flipped", "bg_tr909_flip", face);
}

/// The FLIP lamps' box (this fork): a lamp and the label right of it, as wide as a label fits.
pub const FLIP_LAMP_W: f32 = 25.0;
pub const FLIP_LAMP_H: f32 = 7.0;

/// How a drum machine's FLIP lamps look: their parts' names (`{name}lamp_on`, `_off`,
/// `{name}lbl_{fx}`), the mockup's lit and unlit lamp, the label's distance from the lamp's
/// left and its color.
struct FlipLook {
    name: &'static str,
    on: &'static str,
    off: &'static str,
    label_dx: f32,
    color: &'static str,
}

/// The FLIP face's effects lamps (this fork): four under every sound (`fx{k}_{i}`, one per
/// effects slot, top to bottom), from mockup groups `lamps(k)` (its `.i` the lamps) and
/// `labels(k, i)`. The parts: the lamp lit and unlit at the left of its box, and the label of
/// every effect (the app draws the one its slot holds over the lamp).
fn flip_lamps(
    c: &mut Cuts,
    m: &Mockup,
    sec: &str,
    look: &FlipLook,
    lamps: &dyn Fn(usize) -> String,
    labels: &dyn Fn(usize, usize) -> String,
) {
    let at = |b: Bx| (b.x0 - 1.0, b.cy() - FLIP_LAMP_H / 2.0);
    for (state, g) in [("on", look.on), ("off", look.off)] {
        let v = grp(m, g);
        let (x, y) = at(bbox(&v));
        let name = format!("{}lamp_{state}", look.name);
        c.parts
            .push(part(&name, x, y, FLIP_LAMP_W, FLIP_LAMP_H, &body(&v)));
    }
    for fx in FLIP_LABELS {
        let mut t = crate::svg::Svg::new();
        let yc = FLIP_LAMP_H / 2.0;
        let cap = 2.81;
        let x = 1.0 + look.label_dx;
        crate::font::text(
            &mut t,
            x,
            yc,
            cap,
            crate::font::Anchor::Start,
            look.color,
            fx.1,
        );
        let name = format!("{}lbl_{}", look.name, fx.0);
        c.parts
            .push(part(&name, 0.0, 0.0, FLIP_LAMP_W, FLIP_LAMP_H, &t.s));
    }
    for k in 1..=11 {
        for i in 0..4 {
            let v = grp(m, &format!("{}.{i}", lamps(k)));
            let (x, y) = at(bbox(&v));
            c.take(&v);
            c.take(&grp(m, &labels(k, i)));
            c.place(&format!("{sec}.fx{k}_{i}"), x, y);
        }
    }
}

/// The FLIP lamps' labels: the effects' names (the app's) and what the label says.
const FLIP_LABELS: [(&str, &str); 10] = [
    ("rvrb", "RVRB"),
    ("delay", "DLY"),
    ("dist", "DIST"),
    ("pcf", "PCF"),
    ("cho", "CHO"),
    ("fla", "FLA"),
    ("pha", "PHA"),
    ("comp", "COMP"),
    ("shift", "SHFT"),
    ("glitch", "GLCH"),
];

/// A display's top-left corner so that its first digit's cell is the mockup's: `seg` the
/// first digit's segments, `w` the display's width, `n` its digits (the app draws the digits
/// right-aligned in it).
fn display_at(seg: &[&Shape], w: f32, n: usize) -> (f32, f32) {
    let b = bbox(seg);
    (b.x0 - 1.2 - (w - 9.0 * n as f32), b.y0 - 1.5)
}

/// A knob_22-like knob (track, body, an optional arc, pointer) of group `g`: its center (the
/// body's) and, when `name` is given, its parts.
fn knob22(c: &mut Cuts, m: &Mockup, g: &str, name: Option<&str>) -> (f32, f32) {
    let v = grp(m, g);
    let (cx, cy) = center(&grp(m, &format!("{g}.1")));
    if let Some(name) = name {
        // the pointer is the last child; the arc (amber) is drawn by the app
        let last = v.last().unwrap().chain.clone();
        let ptr: Vec<&Shape> = v.iter().copied().filter(|s| s.chain == last).collect();
        let kb: Vec<&Shape> = v
            .iter()
            .copied()
            .filter(|s| {
                s.chain != last
                    && s.stroke
                        .map(|c| c[..3] != [0xff, 0xb0, 0x00])
                        .unwrap_or(true)
            })
            .collect();
        knob(c, name, &kb, &ptr, (cx, cy, 22.0, 22.0));
    }
    c.take(&v);
    (cx, cy)
}

/// A meter's frames `{name}_0` .. `_10` from its well (`None`: no well) and its ten segments,
/// bottom first: `n` lit in the colors of the generated parts, the others unlit as the
/// mockup's.
fn meter(c: &mut Cuts, name: &str, b: Bx, well: Option<&[&Shape]>, segs: &[&Shape]) {
    const LIT: [&str; 10] = [
        "#53d86a", "#53d86a", "#53d86a", "#53d86a", "#53d86a", "#53d86a", "#ffb000", "#ffb000",
        "#e2413b", "#e2413b",
    ];
    for n in 0..=10 {
        let mut svg = well.map(body).unwrap_or_default();
        for (i, s) in segs.iter().enumerate() {
            svg.push_str(&if i < n {
                tint(s, LIT[i], 1.0)
            } else {
                tint(s, "#ffffff", 0.0784)
            });
        }
        c.parts
            .push(part(&format!("{name}_{n}"), b.x0, b.y0, b.w(), b.h(), &svg));
    }
}

/// The segments of a meter group `g`, bottom first (the mockup draws them bottom first).
fn segments<'a>(m: &'a Mockup, g: &str, from: usize) -> Vec<&'a Shape> {
    (from..from + 10)
        .map(|i| grp(m, &format!("{g}.{i}"))[0])
        .collect()
}

/// A fader at mockup groups `track` and `handle`: its place (the track's box 3 px above the
/// ticks and 0.5 px left of them, as the generated track).
fn fader(c: &mut Cuts, m: &Mockup, id: &str, track: &str, handle: &str, parts: bool) {
    let t = grp(m, track);
    let h = grp(m, handle);
    let tb = bbox(&t);
    let (x, y) = (tb.x0 - 0.5, tb.y0 - 3.0);
    if parts {
        c.parts
            .push(part("fader_track", x, y, 15.0, 54.0, &body(&t)));
        let hb = bbox(&h);
        c.parts
            .push(part("fader_handle", x, hb.y0, 15.0, 11.0, &body(&h)));
    }
    c.take(&t);
    c.take(&h);
    c.place(id, x, y);
}

/// The effects a slot can hold (this fork), as part names and as the mixer's knob labels.
pub const FX_KINDS: [&str; 10] = [
    "rvrb", "delay", "dist", "pcf", "cho", "fla", "pha", "comp", "shift", "glitch",
];
const FX_LABELS: [&str; 10] = [
    "RVRB", "DELAY", "DIST", "PCF", "CHO", "FLA", "PHA", "COMP", "SHIFT", "GLTCH",
];
/// The width of a mixer knob's label part.
pub const MIX_LABEL_W: f32 = 20.0;

/// The mixer channels, the master and the four effects.
fn mixer_and_effects(c: &mut Cuts) {
    let m = Mockup::panel_1();
    // the LEDs: on as channel 1's, off as channel 2's
    led(
        c,
        "power_14x14_on",
        &grp(m, "10.4"),
        grp(m, "10.4")[1],
        14.0,
        14.0,
    );
    led(
        c,
        "power_14x14_off",
        &grp(m, "11.4"),
        grp(m, "11.4")[1],
        14.0,
        14.0,
    );
    led(
        c,
        "solo_14x14_on",
        &grp(m, "10.5"),
        grp(m, "10.5")[1],
        14.0,
        14.0,
    );
    led(
        c,
        "solo_14x14_off",
        &grp(m, "11.5"),
        grp(m, "11.5")[1],
        14.0,
        14.0,
    );
    // the routing keys: off as channel 1's; on with channel 2's lit PCF LED and a light label
    let lit_led = grp(m, "11.15.2");
    let lit_b = bbox(&grp(m, "11.15"));
    for (g, name) in [("10.14", "dist"), ("10.15", "pcf"), ("10.16", "comp")] {
        let v = grp(m, g);
        let b = bbox(&v);
        let base = grps(m, &[&format!("{g}.0"), &format!("{g}.1")]);
        let label = grp(m, &format!("{g}.3"));
        c.parts.push(part(
            &format!("mixsw_{name}_off"),
            b.x0,
            b.y0,
            b.w(),
            b.h(),
            &body(&v),
        ));
        let on = format!(
            "{}{}{}",
            body(&base),
            moved(&lit_led, b.x0 - lit_b.x0, b.y0 - lit_b.y0),
            recolor(&label, &[("#9aa7b8", "#e9edf2")])
        );
        c.parts.push(part(
            &format!("mixsw_{name}_on"),
            b.x0,
            b.y0,
            b.w(),
            b.h(),
            &on,
        ));
    }
    // the header meter: 8 wide, its segments in the well's frame
    // (the mockup draws the segments bottom first)
    let segs = segments(m, "10.9", 0);
    let hb = bbox(&segs);
    let head_box = Bx::new(hb.x0, hb.y0, 8.0, hb.h().ceil());
    meter(c, "meter_8x12", head_box, None, &segs);
    // the fader's parts as mockup 1 draws them
    fader(c, m, "mixer1.level", "10.12", "10.13", true);
    // the channels as the user's panel with the effects rack draws them (`Mockup::panel_fx`):
    // PAN, the fader, a small knob per effects slot under its label, the EQ's three knobs
    // (their labels stay the background's)
    let mf = Mockup::panel_fx();
    for (k, kind) in FX_KINDS.iter().enumerate() {
        c.parts
            .push(Part::new(format!("mixlbl_{kind}"), MIX_LABEL_W, 4.0, |s| {
                crate::font::label(s, MIX_LABEL_W / 2.0, 2.0, 3.0, "#9aa7b8", FX_LABELS[k]);
            }));
    }
    // the groups of each channel (channel 2's are numbered otherwise): the LEDs, the meter,
    // PAN, the fader and its handle, the slots' knobs and their labels
    struct Ch {
        leds: [usize; 2],
        meter: usize,
        pan: usize,
        knobs: [(usize, usize); 4],
        // the EQ's HI, MID and LO knobs (their labels stay the background's)
        eq: [usize; 3],
    }
    let one = Ch {
        leds: [19, 20],
        meter: 23,
        pan: 24,
        knobs: [(3, 2), (5, 4), (7, 6), (13, 8)],
        eq: [14, 15, 16],
    };
    let two = Ch {
        leds: [4, 5],
        meter: 8,
        pan: 9,
        knobs: [(11, 10), (13, 12), (15, 14), (21, 16)],
        eq: [22, 23, 24],
    };
    for ch in 0..4 {
        let g = 12 + ch;
        let at = |i: usize| format!("{g}.{i}");
        let sec = format!("mixer{}", ch + 1);
        let n = if ch == 1 { &two } else { &one };
        for (i, id) in [(n.leds[0], "activity"), (n.leds[1], "solo")] {
            let v = grp(mf, &at(i));
            let (cx, cy) = center(&[v[1]]);
            c.take(&v);
            c.place(&format!("{sec}.{id}"), cx - 7.0, cy - 7.0);
        }
        let mv = grp(mf, &at(n.meter));
        c.take(&mv);
        let mb = bbox(&mv);
        c.place(&format!("{sec}.meter"), mb.x0, mb.y0);
        let (px, py) = knob22(c, mf, &at(n.pan), None);
        c.place(&format!("{sec}.pan"), px - 11.0, py - 11.0);
        fader(c, mf, &format!("{sec}.level"), &at(25), &at(26), false);
        // the EQ's knobs (this fork)
        for (&g_eq, band) in n.eq.iter().zip(["hi", "mid", "lo"]) {
            let v = grp(mf, &at(g_eq));
            let kb = bbox(&v);
            c.take(&v);
            c.place(&format!("{sec}.eq_{band}"), kb.cx() - 7.0, kb.cy() - 7.0);
        }
        // the slots' knobs (the default kinds: DELAY's send, DIST, PCF, COMP) and their labels
        for (slot, &(knob_g, label_g)) in n.knobs.iter().enumerate() {
            let v = grp(mf, &at(knob_g));
            let kb = bbox(&grp(mf, &format!("{g}.{knob_g}.1")));
            c.take(&v);
            let id = ["delay", "dist", "pcf", "comp"][slot];
            c.place(&format!("{sec}.{id}"), kb.cx() - 7.0, kb.cy() - 7.0);
            let lv = grp(mf, &at(label_g));
            let lb = bbox(&lv);
            c.take(&lv);
            c.place(
                &format!("{sec}.{id}_label"),
                kb.cx() - MIX_LABEL_W / 2.0,
                lb.cy() - 2.0,
            );
        }
    }
    // the channels' knobs of the chorus, the flanger and the phaser (this fork): where the
    // PCF's are (the panel moves each to its slot)
    let pcf: Vec<(String, (f32, f32))> = c
        .places
        .iter()
        .filter(|(k, _)| {
            k.starts_with("mixer") && (k.ends_with(".pcf") || k.ends_with(".pcf_label"))
        })
        .map(|(k, &at)| (k.clone(), at))
        .collect();
    for (k, at) in pcf {
        for fx in ["cho", "fla", "pha", "shift", "glitch"] {
            c.place(&k.replacen(".pcf", &format!(".{fx}"), 1), at.0, at.1);
        }
    }
    // and of the reverb: where the delay's send is
    let delay: Vec<(String, (f32, f32))> = c
        .places
        .iter()
        .filter(|(k, _)| {
            k.starts_with("mixer") && (k.ends_with(".delay") || k.ends_with(".delay_label"))
        })
        .map(|(k, &at)| (k.clone(), at))
        .collect();
    for (k, at) in delay {
        c.place(&k.replacen(".delay", ".rvrb", 1), at.0, at.1);
    }
    c.background(
        mf,
        "mix-303-a",
        "bg_mixer",
        Bx::new(456.0, 50.0, 70.0, 115.0),
    );

    // the master: its meters (well and segments), fader, LIMIT key and AMT knob (this fork:
    // the user's panel with the effects rack, `Mockup::panel_fx`, in place of the COMP key)
    let ml = grp(m, "14.14");
    let mlb = bbox(&ml);
    let well = grp(m, "14.14.0");
    meter(c, "meter_15x56", mlb, Some(&well), &segments(m, "14.14", 1));
    for (g, id) in [("16.14", "meter_l"), ("16.15", "meter_r")] {
        let v = grp(mf, g);
        let b = bbox(&v);
        c.take(&v);
        c.place(&format!("master.{id}"), b.x0, b.y0);
    }
    fader(c, mf, "master.fader", "16.16", "16.17", false);
    // the LIMIT key: off as drawn, on with the lit LED of channel 2's PCF key and a light label
    let v = grp(mf, "16.18");
    let b = bbox(&v);
    let base = grps(mf, &["16.18.0", "16.18.1"]);
    let label = grp(mf, "16.18.3");
    c.parts
        .push(part("mixsw_limit_off", b.x0, b.y0, b.w(), b.h(), &body(&v)));
    let on = format!(
        "{}{}{}",
        body(&base),
        moved(&lit_led, b.x0 - lit_b.x0, b.y0 - lit_b.y0),
        recolor(&label, &[("#9aa7b8", "#e9edf2")])
    );
    c.parts
        .push(part("mixsw_limit_on", b.x0, b.y0, b.w(), b.h(), &on));
    c.take(&v);
    c.place("master.limit", b.x0, b.y0);
    // the AMT knob: the small knob (14 x 14), centered on the drawn one's body
    let amt = grp(mf, "16.20");
    let ab = bbox(&grp(mf, "16.20.1"));
    c.take(&amt);
    c.place("master.limit_amt", ab.cx() - 7.0, ab.cy() - 7.0);
    c.background(mf, "master", "bg_master", Bx::new(526.0, 50.0, 82.0, 100.0));

    // the effects slots, 82 x 90 each under the master (this fork: the user's panel with the
    // effects rack, `Mockup::panel_fx`): the header LED and meter, the title (the menu), then
    // each one's controls. The generated parts (the switch, the GR LEDs) are mockup 1's.
    let header = |c: &mut Cuts, fx: &str, ledg: &str, meterg: &str| {
        let v = grp(mf, ledg);
        let (cx, cy) = center(&[v[1]]);
        c.take(&v);
        c.place(&format!("{fx}.on"), cx - 7.0, cy - 7.0);
        let mv = grp(mf, meterg);
        let mb = bbox(&mv);
        c.take(&mv);
        c.place(&format!("{fx}.meter"), mb.x0, mb.y0);
    };
    let arrows = |c: &mut Cuts, fx: &str, g: &str, id: &str| {
        for (k, dir) in [(1, "up"), (3, "down")] {
            let key = grp(mf, &format!("{g}.{k}"));
            let b = bbox(&key);
            c.take(&key);
            c.take(&grp(mf, &format!("{g}.{}", k + 1)));
            c.place(&format!("{fx}.{id}_{dir}"), b.x0, b.y0);
        }
    };
    let digits_of = |g: &str, n: usize| -> Vec<&Shape> {
        (0..7 * n)
            .map(|i| grp(mf, &format!("{g}.2.{i}"))[0])
            .collect()
    };
    let small_knob = |c: &mut Cuts, g: &str, id: &str| {
        let v = grp(mf, g);
        let kb = bbox(&grp(mf, &format!("{g}.1")));
        c.take(&v);
        c.place(id, kb.cx() - 7.0, kb.cy() - 7.0);
    };
    // a vertical switch: the handle up (0, the delay's) or down (1, the PCF's)
    let sw = grp(m, "15.15");
    let swb = bbox(&sw);
    let slot = grp(m, "15.15.0");
    let handle = grp(m, "15.15.1");
    let down = bbox(&grp(m, "17.17.1")).y0 - bbox(&grp(m, "17.17")).y0;
    let up = bbox(&handle).y0 - swb.y0;
    c.parts.push(part(
        "switch_fx_0",
        swb.x0,
        swb.y0,
        swb.w(),
        swb.h(),
        &body(&sw),
    ));
    let sw1 = format!("{}{}", body(&slot), moved(&handle, 0.0, down - up));
    c.parts
        .push(part("switch_fx_1", swb.x0, swb.y0, swb.w(), swb.h(), &sw1));
    // the knob_fx design, as mockup 1's delay PAN draws it
    knob22(c, m, "15.16", Some("knob_fx"));
    // the title's hit area (the effect menu), over the title and its arrow
    c.parts.push(Part::new("hit_fx_title", 36.0, 15.0, |_| {}));
    let title = |c: &mut Cuts, fx: &str, y0: f32| c.place(&format!("{fx}.menu"), 549.0, y0 + 2.0);

    // delay (slot 1, 150..240)
    header(c, "delay", "17.12", "17.13");
    title(c, "delay", 150.0);
    let d = digits_of("17.5", 2);
    c.take(&d);
    let (x, y) = display_at(&d[..7], 19.0, 2);
    c.place("delay.steps", x, y);
    arrows(c, "delay", "17.14", "steps");
    let v = grp(mf, "17.15");
    let b = bbox(&v);
    c.take(&v);
    c.place("delay.triplet", b.x0, b.y0);
    let (px, py) = knob22(c, mf, "17.16", None);
    c.place("delay.pan", px - 11.0, py - 11.0);
    let (fx, fy) = knob22(c, mf, "17.17", None);
    c.place("delay.feedback", fx - 11.0, fy - 11.0);
    // this fork: the TAPE's lamp (its well and label the background's), lit as a DIST kind's
    let well = bbox(&grp(mf, "17.19"));
    let lamp_at = |w: Bx| (w.x0 + w.w() / 2.0 - DIST_LAMP_W / 2.0, w.y0 - 0.2);
    let (x, y) = lamp_at(well);
    c.place("delay.tape", x, y);
    c.background(mf, "delay", "bg_delay", Bx::new(526.0, 150.0, 82.0, 90.0));
    // the reverb (this fork; the mockup has it in the delay's slot): its TYPE display and
    // arrows, its MODE switch, SIZE and DECAY
    header(c, "rvrb", "18.12", "18.13");
    title(c, "rvrb", 150.0);
    let d = digits_of("18.5", 2);
    c.take(&d);
    let (x, y) = display_at(&d[..7], 18.0, 2);
    c.place("rvrb.type", x, y);
    arrows(c, "rvrb", "18.14", "type");
    let v = grp(mf, "18.15");
    let b = bbox(&v);
    c.take(&v);
    c.place("rvrb.mode", b.x0, b.y0);
    for (g, id) in [("18.16", "size"), ("18.17", "decay")] {
        let (x, y) = knob22(c, mf, g, None);
        c.place(&format!("rvrb.{id}"), x - 11.0, y - 11.0);
    }
    c.background(mf, "rev", "bg_rvrb", Bx::new(526.0, 150.0, 82.0, 90.0));
    // dist (slot 2, 240..330): its kinds' lamps (their wells and labels the background's,
    // the third's RECT in place of the mockup's SAT); a lamp's key is its well and its label,
    // lit by the lit LED
    header(c, "dist", "19.23", "19.24");
    title(c, "dist", 240.0);
    for (g, id) in [("19.25", "amount"), ("19.26", "shape")] {
        let (x, y) = knob22(c, mf, g, None);
        c.place(&format!("dist.{id}"), x - 11.0, y - 11.0);
    }
    let lamp = |i: usize| bbox(&grp(mf, &format!("19.{}", 6 + 2 * i)));
    let first = lamp(0);
    let (lx, ly) = (
        first.x0 + first.w() / 2.0 - DIST_LAMP_W / 2.0,
        first.y0 - 0.2,
    );
    for i in 0..8 {
        let b = lamp(i);
        c.place(
            &format!("dist.kind{i}"),
            lx + b.x0 - first.x0,
            ly + b.y0 - first.y0,
        );
    }
    let lit = moved(
        &lit_led,
        first.x0 - lit_b.x0 - 1.95,
        first.y0 - lit_b.y0 - 2.32,
    );
    c.parts
        .push(part("distlamp_on", lx, ly, DIST_LAMP_W, DIST_LAMP_H, &lit));
    c.parts
        .push(Part::new("distlamp_off", DIST_LAMP_W, DIST_LAMP_H, |_| {}));
    let sat = grp(mf, "19.11");
    let sb = bbox(&sat);
    c.take(&sat);
    let mut rect = crate::svg::Svg::new();
    crate::font::text(
        &mut rect,
        lamp(3).x0 + lamp(3).w() / 2.0,
        sb.y0 + sb.h() / 2.0,
        sb.h() - 0.07,
        crate::font::Anchor::Middle,
        "#9aa7b8",
        "RECT",
    );
    c.background_with(
        mf,
        "dist",
        "bg_dist",
        Bx::new(526.0, 240.0, 82.0, 90.0),
        &rect.s,
    );
    // pcf (slot 3, 330..420): its sliders are small knobs
    header(c, "pcf", "20.14", "20.15");
    title(c, "pcf", 330.0);
    let d = digits_of("20.5", 2);
    c.take(&d);
    let (x, y) = display_at(&d[..7], 18.0, 2);
    c.place("pcf.pattern", x, y);
    arrows(c, "pcf", "20.16", "pattern");
    let v = grp(mf, "20.17");
    let b = bbox(&v);
    c.take(&v);
    c.place("pcf.mode", b.x0, b.y0);
    for (i, id) in ["freq", "q", "amt", "dec"].into_iter().enumerate() {
        small_knob(c, &format!("20.{}", 18 + i), &format!("pcf.{id}"));
    }
    c.background(mf, "pcf", "bg_pcf", Bx::new(526.0, 330.0, 82.0, 90.0));
    // the chorus, the flanger and the phaser (this fork; the mockup has them in the PCF's
    // slot): faces as the PCF's, the display their TYPE (the phaser's STAGES)
    for (sec, g, disp, knobs) in MOD_FACES {
        let at = |i: usize| format!("{g}.{i}");
        header(c, sec, &at(14), &at(15));
        title(c, sec, 330.0);
        let d = digits_of(&at(5), 2);
        c.take(&d);
        let (x, y) = display_at(&d[..7], 18.0, 2);
        c.place(&format!("{sec}.{disp}"), x, y);
        arrows(c, sec, &at(16), disp);
        let v = grp(mf, &at(17));
        let b = bbox(&v);
        c.take(&v);
        c.place(&format!("{sec}.mode"), b.x0, b.y0);
        for (i, id) in knobs.into_iter().enumerate() {
            small_knob(c, &at(18 + i), &format!("{sec}.{id}"));
        }
        c.background(
            mf,
            sec,
            &format!("bg_{sec}"),
            Bx::new(526.0, 330.0, 82.0, 90.0),
        );
    }
    // comp (slot 4, 420..510): the gain-reduction LEDs (well and light)
    header(c, "comp", "24.14", "24.15");
    title(c, "comp", 420.0);
    for i in 0..9 {
        let well = grp(mf, &format!("24.16.{}", 2 * i));
        let light = grp(mf, &format!("24.16.{}", 2 * i + 1));
        let wb = bbox(&well);
        let (x, y) = (wb.x0 - 0.5, wb.y0 - 0.5);
        if i == 0 {
            for (state, col) in [
                ("off", None),
                ("green", Some("#53d86a")),
                ("amber", Some("#ffb000")),
                ("red", Some("#e2413b")),
            ] {
                let l = match col {
                    None => body(&light),
                    Some(col) => tint(light[0], col, 1.0),
                };
                let svg = format!("{}{l}", body(&well));
                c.parts
                    .push(part(&format!("gr_led_{state}"), x, y, 7.0, 10.0, &svg));
            }
        }
        c.take(&well);
        c.take(&light);
        c.place(&format!("comp.gr{}", i + 1), x, y);
    }
    for (g, id) in [("24.17", "ratio"), ("24.18", "threshold")] {
        let (x, y) = knob22(c, mf, g, None);
        c.place(&format!("comp.{id}"), x - 11.0, y - 11.0);
    }
    // this fork: the OTT's lamp, and the RATIO and THRES labels, BAL and MIX while it is on
    let (x, y) = lamp_at(bbox(&grp(mf, "24.12")));
    c.place("comp.ott", x, y);
    for (g, id, alt) in [("24.10", "ratio", "BAL"), ("24.13", "thres", "MIX")] {
        let v = grp(mf, g);
        let lb = bbox(&v);
        c.take(&v);
        let (w, h) = (OTT_LABEL_W, lb.h() + 1.0);
        let (x, y) = (lb.cx() - w / 2.0, lb.y0 - 0.5);
        c.parts
            .push(part(&format!("complbl_{id}_off"), x, y, w, h, &body(&v)));
        let mut t = crate::svg::Svg::new();
        crate::font::text(
            &mut t,
            lb.cx(),
            lb.y0 + lb.h() / 2.0,
            lb.h() - 0.07,
            crate::font::Anchor::Middle,
            "#9aa7b8",
            alt,
        );
        c.parts
            .push(part(&format!("complbl_{id}_on"), x, y, w, h, &t.s));
        c.place(&format!("comp.{id}_label"), x, y);
    }
    c.background(mf, "comp", "bg_comp", Bx::new(526.0, 420.0, 82.0, 90.0));
    second_faces(
        c,
        &["rvrb", "delay", "dist", "pcf", "cho", "fla", "pha", "comp"],
    );
}

/// The second effects of `fx` (this fork: two slots that hold an effect): the same faces, their
/// controls and their mixer knobs where the first ones' are (the panel moves them to the slot
/// that holds them).
fn second_faces(c: &mut Cuts, effects: &[&str]) {
    for fx in effects {
        let mut bg = c
            .parts
            .iter()
            .find(|p| p.name == format!("bg_{fx}"))
            .cloned()
            .expect("an effect's background");
        bg.name = format!("bg_{fx}_b");
        c.parts.push(bg);
    }
    let dup: Vec<(String, (f32, f32))> = c
        .places
        .iter()
        .filter_map(|(k, &at)| {
            let (sec, name) = k.split_once('.')?;
            if effects.contains(&sec) {
                return Some((format!("{sec}_b.{name}"), at));
            }
            let fx = name.strip_suffix("_label").unwrap_or(name);
            (sec.starts_with("mixer") && effects.contains(&fx)).then(|| {
                let b = format!("{fx}_b");
                (format!("{sec}.{}", name.replacen(fx, &b, 1)), at)
            })
        })
        .collect();
    c.places.extend(dup);
}

/// The size of a drum machine sound's MUTE and SOLO lamps (this fork), the 808's and the
/// 909's: the user's lamps sit 7 px apart on the 808 and 9 px on the 909, so each one's box is
/// as wide.
const SOLO_LAMP_W: [f32; 2] = [7.0, 9.0];

/// (this fork) Each sound's MUTE and SOLO lamps on the 808 and the 909 (`Mockup::solo_808`,
/// `solo_909`): on the 808 MUTE over SOLO right of the LEVEL (PAN) knob, on the 909 MUTE left
/// of SOLO over the LEVEL label. MUTE lit green while the sound plays, SOLO amber; each drum
/// machine's own pictures, the mockup's BD showing both unlit and SD both lit; every lamp the
/// same pictures, by the cores' centers.
fn drum_solo(c: &mut Cuts) {
    let core = |m: &Mockup, g: &str| {
        let b = bbox(&grp(m, &format!("{g}.0")));
        (b.cx(), b.cy())
    };
    for (k, (sec, m, g0)) in [
        ("tr808", Mockup::solo_808(), 20),
        ("tr909", Mockup::solo_909(), 26),
    ]
    .into_iter()
    .enumerate()
    {
        let w = SOLO_LAMP_W[k];
        let dev = &sec[2..];
        for (i, id) in ["mute", "solo"].into_iter().enumerate() {
            for (state, g) in [("off", g0 + 1), ("on", g0 + 2)] {
                let g = format!("0.{g}.{i}");
                let (cx, cy) = core(m, &g);
                let name = format!("drum{dev}{id}_{state}");
                let v = grp(m, &g);
                c.parts
                    .push(part(&name, cx - w / 2.0, cy - w / 2.0, w, w, &body(&v)));
            }
        }
        for n in 1..=11 {
            for (i, id) in ["mute", "solo"].into_iter().enumerate() {
                let (cx, cy) = core(m, &format!("0.{}.{i}", g0 + n));
                c.place(&format!("{sec}.{id}{n}"), cx - w / 2.0, cy - w / 2.0);
            }
        }
    }
}

/// The size of the channel COMP face's COMP and OTT lamps (this fork): the lit one's glow fits.
const CCOMP_LAMP_W: f32 = 10.0;
/// The width of the sidechain lamp's label (808 / 909) on the 303s' COMP face.
const SC_LABEL_W: f32 = 12.0;

/// (this fork) Each mixer channel's C key and its COMP face (`Mockup::mix_c`, `comp_m`, drawn
/// at the first channel's place; the other channels' 115 px lower each): the C key under LO
/// (its letter green while the channel's COMP or OTT is on); on the face the gain-reduction
/// LEDs, the COMP and OTT lamps (one lit at a time), RATIO and THRES, and the back key. The
/// face's header LEDs and meter are the channel's own (the mixer's, drawn over it).
fn channel_comp(c: &mut Cuts) {
    let (mc, mm) = (Mockup::mix_c(), Mockup::comp_m());
    let rows = |c: &mut Cuts, id: &str, x: f32, y: f32| {
        for ch in 0..4 {
            let id = id.replace('#', &(ch + 1).to_string());
            c.place(&id, x, y + 115.0 * ch as f32);
        }
    };
    // the C key
    let key = grp(mc, "0.2");
    let kb = bbox(&key);
    let face = grps(mc, &["0.2.0", "0.2.1"]);
    let letter = grp(mc, "0.2.2");
    c.parts
        .push(part("mixc_off", kb.x0, kb.y0, kb.w(), kb.h(), &body(&key)));
    // lit green while the channel's COMP or OTT is on
    let lit = format!(
        "{}{}",
        body(&face),
        recolor(&letter, &[("#9aa7b8", "#53d86a")])
    );
    c.parts
        .push(part("mixc_on", kb.x0, kb.y0, kb.w(), kb.h(), &lit));
    rows(c, "mixer#.c", kb.x0, kb.y0);
    // the back key: as drawn, pressed with a darker face
    let back = grp(mm, "0.2");
    let bb = bbox(&back);
    c.parts.push(part(
        "ccompback_rest",
        bb.x0,
        bb.y0,
        bb.w(),
        bb.h(),
        &body(&back),
    ));
    let pressed = recolor(&back, &[("#4b5767", "#3b4656")]);
    c.parts.push(part(
        "ccompback_pressed",
        bb.x0,
        bb.y0,
        bb.w(),
        bb.h(),
        &pressed,
    ));
    c.take(&back);
    rows(c, "ccomp#.back", bb.x0, bb.y0);
    // the header's LEDs and meter: the channel's own (the meter's well stays)
    for g in ["0.4", "0.5", "0.19"] {
        c.take(&grp(mm, g));
    }
    // the gain-reduction LEDs (the effects' COMP face's parts)
    for i in 0..9 {
        let well = grp(mm, &format!("0.20.{}", 2 * i));
        let light = grp(mm, &format!("0.20.{}", 2 * i + 1));
        let wb = bbox(&well);
        c.take(&well);
        c.take(&light);
        rows(c, &format!("ccomp#.gr{}", i + 1), wb.x0 - 0.5, wb.y0 - 0.5);
    }
    // RATIO and THRES, and their labels: BAL and MIX while the OTT is on
    for (g, lg, id, alt) in [
        ("0.21", "0.11", "ratio", "BAL"),
        ("0.22", "0.16", "thres", "MIX"),
    ] {
        let (x, y) = knob22(c, mm, g, None);
        rows(c, &format!("ccomp#.{id}"), x - 11.0, y - 11.0);
        let v = grp(mm, lg);
        let lb = bbox(&v);
        c.take(&v);
        let (w, h) = (OTT_LABEL_W, lb.h() + 1.0);
        let (x, y) = (lb.cx() - w / 2.0, lb.y0 - 0.5);
        c.parts
            .push(part(&format!("ccomplbl_{id}_off"), x, y, w, h, &body(&v)));
        let mut t = crate::svg::Svg::new();
        crate::font::text(
            &mut t,
            lb.cx(),
            lb.y0 + lb.h() / 2.0,
            lb.h() - 0.07,
            crate::font::Anchor::Middle,
            "#9aa7b8",
            alt,
        );
        c.parts
            .push(part(&format!("ccomplbl_{id}_on"), x, y, w, h, &t.s));
        rows(c, &format!("ccomp#.{id}_label"), x, y);
    }
    // the COMP and OTT lamps: the mockup draws COMP lit and OTT dark; each lamp's two
    // pictures are those, moved to its place (by the cores' centers); the labels stay
    let (lit, dark) = (grp(mm, "0.13"), grp(mm, "0.14"));
    let core = |g: &str| {
        let b = bbox(&grp(mm, g));
        (b.cx(), b.cy())
    };
    let (comp_at, ott_at) = (core("0.13.1"), core("0.14.1"));
    let w = CCOMP_LAMP_W;
    for (name, (cx, cy)) in [("on", comp_at), ("ott", ott_at)] {
        let (x, y) = (cx - w / 2.0, cy - w / 2.0);
        for (state, v, (fx, fy)) in [("off", &dark, ott_at), ("on", &lit, comp_at)] {
            let svg = moved(v, cx - fx, cy - fy);
            c.parts
                .push(part(&format!("ccomp{name}_{state}"), x, y, w, w, &svg));
        }
        rows(c, &format!("ccomp#.{name}"), x, y);
    }
    c.take(&lit);
    c.take(&dark);
    c.background(mm, "comp", "bg_ccomp", Bx::new(456.0, 50.0, 70.0, 115.0));
}

/// The 303s' channels' COMP face with the sidechain (this fork, the user's `comp sc 303 1` and
/// `2`): the controls of [`channel_comp`] a little higher, and under them the SC knob and the
/// lamp that picks the BD the channel dips to, red at the 808 (the mockup `1`) and orange at
/// the 909 (`2`), with its label. The drum machines' channels have it too (this fork), their
/// lamp the other one's.
fn channel_comp_sc(c: &mut Cuts) {
    let (ms, md) = (Mockup::comp_sc(), Mockup::comp_sc2());
    let rows = |c: &mut Cuts, id: &str, x: f32, y: f32| {
        for ch in 0..4 {
            let id = id.replace('#', &(ch + 1).to_string());
            c.place(&id, x, y + 115.0 * ch as f32);
        }
    };
    // the back key, the header's LEDs and meter (the meter's well stays)
    let back = grp(ms, "0.3");
    let bb = bbox(&back);
    c.take(&back);
    rows(c, "ccomp#.back", bb.x0, bb.y0);
    for g in ["0.5", "0.6", "0.24"] {
        c.take(&grp(ms, g));
    }
    for i in 0..9 {
        let well = grp(ms, &format!("0.25.{}", 2 * i));
        let light = grp(ms, &format!("0.25.{}", 2 * i + 1));
        let wb = bbox(&well);
        c.take(&well);
        c.take(&light);
        rows(c, &format!("ccomp#.gr{}", i + 1), wb.x0 - 0.5, wb.y0 - 0.5);
    }
    // RATIO and THRES and their labels (the COMP face's pictures)
    for (g, lg, id) in [("0.26", "0.12", "ratio"), ("0.27", "0.17", "thres")] {
        let (x, y) = knob22(c, ms, g, None);
        rows(c, &format!("ccomp#.{id}"), x - 11.0, y - 11.0);
        let v = grp(ms, lg);
        let lb = bbox(&v);
        c.take(&v);
        rows(
            c,
            &format!("ccomp#.{id}_label"),
            lb.cx() - OTT_LABEL_W / 2.0,
            lb.y0 - 0.5,
        );
    }
    // the COMP (RB338) and OTT lamps, by their cores' centers
    let w = CCOMP_LAMP_W;
    for (name, g) in [("on", "0.14"), ("ott", "0.15")] {
        let core = bbox(&grp(ms, &format!("{g}.1")));
        c.take(&grp(ms, g));
        rows(
            c,
            &format!("ccomp#.{name}"),
            core.cx() - w / 2.0,
            core.cy() - w / 2.0,
        );
    }
    // the SC knob: the small knob (14 x 14), centered on the drawn one's body
    let sc = grp(ms, "0.20");
    let kb = bbox(&grp(ms, "0.20.1"));
    c.take(&sc);
    rows(c, "ccomp#.sc", kb.cx() - 7.0, kb.cy() - 7.0);
    // the source lamp: off the 808 (red, the mockup 1's), on the 909 (orange, the mockup 2's),
    // by the core's center; and its label, 808 or 909
    let core = bbox(&grp(ms, "0.21.4"));
    let (x, y) = (core.cx() - w / 2.0, core.cy() - w / 2.0);
    for (state, m) in [("off", ms), ("on", md)] {
        let v = grp(m, "0.21");
        let b = bbox(&grp(m, "0.21.4"));
        let svg = moved(&v, core.cx() - b.cx(), core.cy() - b.cy());
        c.parts
            .push(part(&format!("ccompsrc_{state}"), x, y, w, w, &svg));
    }
    c.take(&grp(ms, "0.21"));
    // the 303s' alone (a drum machine's BD is the other one's, no lamp)
    for ch in 0..2 {
        c.place(&format!("ccomp{}.sc_src", ch + 1), x, y + 115.0 * ch as f32);
    }
    let lb = bbox(&grp(ms, "0.19"));
    let (lw, lh) = (SC_LABEL_W, lb.h() + 1.0);
    let (lx, ly) = (lb.cx() - lw / 2.0, lb.y0 - 0.5);
    for (state, m) in [("off", ms), ("on", md)] {
        let v = grp(m, "0.19");
        let b = bbox(&v);
        let svg = moved(&v, lb.cx() - b.cx(), lb.y0 - b.y0);
        c.parts
            .push(part(&format!("ccompsclbl_{state}"), lx, ly, lw, lh, &svg));
    }
    c.take(&grp(ms, "0.19"));
    // a drum machine's higher, by the knob
    for ch in 0..4 {
        let up = if ch < 2 {
            0.0
        } else {
            crate::layout::SC_LABEL_UP
        };
        let id = format!("ccomp{}.sc_label", ch + 1);
        c.place(&id, lx, ly - up + 115.0 * ch as f32);
    }
    c.background(
        ms,
        "comp-303-a",
        "bg_ccomp_sc",
        Bx::new(456.0, 50.0, 70.0, 115.0),
    );
}
