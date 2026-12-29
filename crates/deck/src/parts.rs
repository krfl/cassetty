//! The fascia parts: body, cheeks, bezel, lamps, keys, meters, knob and
//! counter. Each one draws itself into a grid at a position the screen picks.

use std::f64::consts::PI;

use crate::color::{Palette, Rgb, jround};
use crate::dots::Dots;
use crate::font::{self, Glyph};
use crate::glyphs::Glyphs;
use crate::grid::{BOLD, Col, Grid, ITALIC, KEEP};
use crate::model::{Hint, ListContext};
use crate::text::{center, cut_i, thousands, width};
use crate::window::{Geom, Pixels};

/// The mockup's integer hash, which places the grain and the walnut blocks.
pub(crate) fn hash(a: i32, b: i32) -> f64 {
    let mut h = a.wrapping_mul(374761393).wrapping_add(b.wrapping_mul(668265263));
    h = (h ^ ((h as u32 >> 13) as i32)).wrapping_mul(1274126177);
    ((h ^ ((h as u32 >> 16) as i32)) as u32) as f64 / 4294967296.0
}

/// Needle position (1.0 is 0 VU) as a 0 to 1 level from -20 VU to +3 VU,
/// for the lid meter and the small level bars.
pub(crate) fn seg(p: f64) -> f64 {
    ((20.0 * p.max(1e-4).log10() + 20.0) / 23.0).clamp(0.0, 1.0)
}

/// Brushed metal: three close greys in streaks 11 cells long, flat on 256
/// colours.
pub(crate) fn fascia(g: &mut Grid, p: &Palette, quant: bool, x: i32, y: i32, w: i32, h: i32) {
    for r in 0..h {
        for c in 0..w {
            let (xx, yy) = (x + c, y + r);
            if !g.ok(xx, yy) {
                continue;
            }
            let mut col = p.fa;
            if !quant {
                let v = hash(yy, (xx + yy * 13).div_euclid(11));
                col = if v < 0.62 {
                    p.fa
                } else if v < 0.84 {
                    p.fb
                } else {
                    p.fc
                };
            }
            g.put(xx, yy, " ", Col::Fg, col, 0);
        }
    }
}

/// The deck body. The top and bottom rows are half blocks on the terminal
/// background, with quadrant corners unless it meets the cheeks.
#[allow(clippy::too_many_arguments)]
pub(crate) fn body(
    g: &mut Grid,
    p: &Palette,
    quant: bool,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    top: bool,
    bottom: bool,
    square: bool,
) {
    let y0 = if top { y + 1 } else { y };
    let y1 = if bottom { y + h - 2 } else { y + h - 1 };
    fascia(g, p, quant, x, y0, w, y1 - y0 + 1);
    let end = |c: i32, round: [&'static str; 2], flat: &'static str| {
        if !square && (c == 0 || c == w - 1) {
            round[if c == 0 { 0 } else { 1 }]
        } else {
            flat
        }
    };
    if top {
        for c in 0..w {
            g.put(x + c, y, end(c, ["▗", "▖"], "▄"), p.fa, Col::Tb, 0);
        }
    }
    if bottom {
        for c in 0..w {
            g.put(x + c, y + h - 1, end(c, ["▝", "▘"], "▀"), p.fa, Col::Tb, 0);
        }
    }
}

/// Walnut cheeks, two columns each side, in blocks of two rows with the odd
/// grain mark. Flat on 256 colours.
pub(crate) fn cheeks(g: &mut Grid, p: &Palette, quant: bool, xl: i32, xr: i32, y: i32, h: i32) {
    for x in [xl, xl + 1, xr, xr + 1] {
        for r in 0..h {
            let yy = y + r;
            let col = if quant || hash(x * 7 + 3, yy.div_euclid(2)) < 0.5 {
                p.wood
            } else {
                p.wood2
            };
            if r == 0 {
                let ch = if x == xl {
                    "▗"
                } else if x == xr + 1 {
                    "▖"
                } else {
                    "▄"
                };
                g.put(x, yy, ch, col, Col::Tb, 0);
            } else if r == h - 1 {
                let ch = if x == xl {
                    "▝"
                } else if x == xr + 1 {
                    "▘"
                } else {
                    "▀"
                };
                g.put(x, yy, ch, col, Col::Tb, 0);
            } else if !quant && hash(x, yy) < 0.18 {
                g.put(x, yy, "╎", p.wood_grain, col, 0);
            } else {
                g.put(x, yy, " ", KEEP, col, 0);
            }
        }
    }
}

/// The well round the cassette window, in quadrant blocks.
pub(crate) fn bezel(g: &mut Grid, p: &Palette, x: i32, y: i32, w: i32, h: i32) {
    for c in 1..w - 1 {
        g.put(x + c, y, "▄", p.well, KEEP, 0);
        g.put(x + c, y + h - 1, "▀", p.well, KEEP, 0);
    }
    g.put(x, y, "▗", p.well, KEEP, 0);
    g.put(x + w - 1, y, "▖", p.well, KEEP, 0);
    g.put(x, y + h - 1, "▝", p.well, KEEP, 0);
    g.put(x + w - 1, y + h - 1, "▘", p.well, KEEP, 0);
    for r in 1..h - 1 {
        g.put(x, y + r, "▐", p.well, KEEP, 0);
        g.put(x + w - 1, y + r, "▌", p.well, KEEP, 0);
    }
}

/// The cassette label: plain printed text saying which list `n` and `p` step
/// through and where you are in it.
pub(crate) fn tape_label(g: &mut Grid, p: &Palette, x: i32, y: i32, w: i32, list: Option<&ListContext>) {
    g.rect(x, y, w, 1, p.label);
    let (name, pos) = match list {
        Some(l) => (l.name, format!(" · {}/{}", l.position, thousands(l.total as u64))),
        None => ("SINGLE STATION", String::new()),
    };
    let room = w - 2 - width(&pos) as i32;
    let q = g.put(x + 1, y, &cut_i(name, room), p.label_ink, p.label, BOLD);
    g.put(q, y, &pos, p.label_ink, p.label, 0);
}

pub(crate) fn glass(g: &mut Grid, p: &Palette, x: i32, y: i32, w: i32, h: i32) {
    g.rect(x, y, w, h, p.glass);
}

pub(crate) fn silk(g: &mut Grid, p: &Palette, x: i32, y: i32, s: &str, bright: bool) -> i32 {
    if bright {
        g.put(x, y, s, p.silk, KEEP, BOLD)
    } else {
        g.put(x, y, s, p.silk_dim, KEEP, 0)
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn lamp(g: &mut Grid, p: &Palette, gl: &Glyphs, x: i32, y: i32, label: &str, on: bool, col: Rgb) -> i32 {
    let dot = if on { gl.lamp_on } else { gl.lamp_off };
    g.put_ch(x, y, dot, if on { col } else { p.lamp_off }, KEEP, 0);
    let text = if label.is_empty() {
        String::new()
    } else {
        format!(" {label}")
    };
    g.put(x + 1, y, &text, if on { p.silk } else { p.silk_dim }, KEEP, 0)
}

/// A row of lamps ending at column `xr`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn lamps_right(
    g: &mut Grid,
    p: &Palette,
    gl: &Glyphs,
    xr: i32,
    y: i32,
    items: &[(&str, bool, Rgb)],
    gap: i32,
) {
    let w: i32 = items
        .iter()
        .enumerate()
        .map(|(k, it)| 2 + width(it.0) as i32 + if k > 0 { gap } else { 0 })
        .sum();
    let mut x = xr - w + 1;
    for (k, it) in items.iter().enumerate() {
        if k > 0 {
            x += gap;
        }
        x = lamp(g, p, gl, x, y, it.0, it.1, it.2);
    }
}

/// A segment bar, one left half block a segment so the gaps come free.
pub(crate) fn bar(g: &mut Grid, x: i32, y: i32, n: i32, v: f64, on: Rgb, off: Rgb) {
    let lit = jround(v.clamp(0.0, 1.0) * n as f64) as i32;
    for k in 0..n {
        g.put(x + k, y, "▌", if k < lit { on } else { off }, KEEP, 0);
    }
}

/// A key: the legend on key grey with a darker lip under it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn keycap(g: &mut Grid, p: &Palette, x: i32, y: i32, w: i32, label: &str, lit: bool, lip: bool) {
    let (fg, bg, at) = if lit {
        (p.key_lit_text, p.key_lit, BOLD)
    } else {
        (p.key_text, p.key, 0)
    };
    g.put(x, y, &center(label, w.max(0) as usize), fg, bg, at);
    if lip {
        for k in 0..w {
            g.put(x + k, y + 1, "▀", p.key_lip, KEEP, 0);
        }
    }
}

/// A key a row and a half tall: the top half row and the lip are half
/// blocks on the fascia, with the legend on the full row between.
pub(crate) fn keycap_tall(g: &mut Grid, p: &Palette, x: i32, y: i32, w: i32, label: &str, lit: bool) {
    let (fg, bg, at) = if lit {
        (p.key_lit_text, p.key_lit, BOLD)
    } else {
        (p.key_text, p.key, 0)
    };
    for k in 0..w {
        g.put(x + k, y, "▄", bg, KEEP, 0);
        g.put(x + k, y + 2, "▀", p.key_lip, KEEP, 0);
    }
    g.put(x, y + 1, &center(label, w.max(0) as usize), fg, bg, at);
}

/// The hint line under the deck, in the terminal's own bold and dim.
pub(crate) fn hints(g: &mut Grid, y: i32, items: &[Hint]) {
    let total = |items: &[Hint]| -> i32 {
        items
            .iter()
            .enumerate()
            .map(|(i, h)| (width(h.key) + 1 + width(h.label)) as i32 + if i > 0 { 3 } else { 0 })
            .sum()
    };
    // a line too wide for the tier loses hints from the end rather than its edges
    let mut items = items;
    while items.len() > 1 && total(items) > g.w {
        items = &items[..items.len() - 1];
    }
    let tot = total(items);
    let mut x = (g.w - tot).div_euclid(2);
    for (i, h) in items.iter().enumerate() {
        if i > 0 {
            x += 3;
        }
        x = g.put(x, y, h.key, Col::Fg, KEEP, BOLD);
        x = g.put(x, y, &format!(" {}", h.label), Col::Dim, KEEP, 0);
    }
}

/// A message replaces the hints while it's set.
pub(crate) fn footer(g: &mut Grid, y: i32, msg: Option<&str>, items: &[Hint]) {
    if let Some(m) = msg {
        let s = cut_i(m, g.w - 4);
        g.put((g.w - width(&s) as i32).div_euclid(2), y, &s, Col::Dim, KEEP, ITALIC);
        return;
    }
    hints(g, y, items);
}

// ---------- needle meter ----------

const VU_A: f64 = 38.0 * PI / 180.0;
/// Needle travel: +3 VU, where the pin stops it.
pub(crate) const VU_MAX: f64 = 1.413;

fn vu_angle(p: f64) -> f64 {
    -VU_A + 2.0 * VU_A * p.clamp(0.0, VU_MAX) / VU_MAX
}

/// A backlit needle meter. The face is spaces whose background darkens toward
/// the edges; scale, ticks and needle are braille on a dot canvas with the
/// pivot below the face. `pos` is linear, 1.0 at 0 VU.
#[allow(clippy::too_many_arguments)]
pub(crate) fn vu_meter(
    g: &mut Grid,
    p: &Palette,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    pos: f64,
    chn: &str,
    peak: bool,
    lit: bool,
) {
    let (face, edge) = if lit {
        (p.face, p.face_edge)
    } else {
        (p.face_off, p.face_off_edge)
    };
    let (ink, ink_red, ndl) = if lit {
        (p.ink, p.ink_red, p.needle)
    } else {
        (p.ink_off, p.ink_off, p.needle_off)
    };
    let (wf, hf) = (w as f64, h as f64);
    for r in 0..h {
        for c in 0..w {
            let dx = (c as f64 + 0.5 - wf / 2.0) / (wf / 2.0);
            let dy = (r as f64 + 0.5 - hf * 0.42) / (hf * 0.8);
            let d = (dx * dx * 0.6 + dy * dy * 0.8).sqrt().min(1.0);
            g.rect(x + c, y + r, 1, 1, face.mix(edge, d.powf(2.2) * 0.85));
        }
    }
    let mut dots = Dots::new(w, h);
    let ink_l = dots.layer(ink.into(), false, false);
    let red = dots.layer(ink_red.into(), false, false);
    let nd = dots.layer(ndl.into(), false, false);
    let px = wf;
    let rad = (wf - 3.0) / VU_A.sin();
    let py = rad + 6.0;
    let mut a = -VU_A;
    while a <= VU_A + 1e-6 {
        let pp = (a + VU_A) / (2.0 * VU_A) * VU_MAX;
        if pp >= 1.0 {
            for rr in [rad, rad + 1.0] {
                dots.set(red, px + rr * a.sin(), py - rr * a.cos());
            }
        } else {
            dots.set(ink_l, px + rad * a.sin(), py - rad * a.cos());
        }
        a += 0.004;
    }
    for v in [-20, -10, -7, -5, -3, -2, -1, 0, 1, 2, 3] {
        let a = vu_angle(10f64.powf(v as f64 / 20.0));
        let major = matches!(v, -20 | -10 | -5 | 0 | 3);
        let mut rr = rad - if major { 1.5 } else { 0.5 };
        let end = rad + if major { 2.2 } else { 1.0 };
        while rr <= end {
            dots.set(if v > 0 { red } else { ink_l }, px + rr * a.sin(), py - rr * a.cos());
            rr += 0.5;
        }
    }
    let na = vu_angle(pos);
    let len = rad + 3.0;
    dots.line(nd, px, py, px + len * na.sin(), py - len * na.cos());
    dots.line(nd, px + 1.0, py, px + 1.0 + len * na.sin(), py - len * na.cos());
    dots.blit(g, x, y);

    // scale numbers at the arc radius plus 5 dots, skipped when they'd touch
    let mut used: Vec<i32> = Vec::with_capacity(16);
    for v in [0i32, -20, 3, -10, -5, -3, -7, 1, 2, -1, -2] {
        let a = vu_angle(10f64.powf(v as f64 / 20.0));
        let lr = rad + 5.2;
        let lx = px + lr * a.sin();
        let ly = py - lr * a.cos();
        let s = v.abs().to_string();
        let sl = s.len() as i32;
        let cx = (jround(lx / 2.0 - sl as f64 / 2.0) as i32).clamp(0, (w - sl).max(0));
        let cy = ((ly / 4.0).floor() as i32).clamp(0, (h - 1).max(0));
        if (-1..=sl).any(|k| used.contains(&(cy * 100 + cx + k))) {
            continue;
        }
        for (k, ch) in s.chars().enumerate() {
            let k = k as i32;
            used.push(cy * 100 + cx + k);
            if !dots.cell_has(nd, cx + k, cy) {
                g.put_ch(x + cx + k, y + cy, ch, if v > 0 { ink_red } else { ink }, KEEP, 0);
            }
        }
    }
    // the labels sit in the needle's sweep, and a needle in the red would
    // cover a letter at a time, so they print over it instead
    let (cxm, yb) = (w / 2, y + h - 1);
    let vu_y = if h >= 7 { yb - 1 } else { yb };
    let peak_col = if peak { p.red } else { edge.mix(ink, 0.25) };
    g.put(x + cxm - 2, yb, "▗▄▄▖", ndl, KEEP, 0);
    g.put(x + cxm + 3, vu_y, "VU", ink, KEEP, BOLD);
    g.put(x + 1, yb, chn, ink, KEEP, BOLD);
    if w >= 18 {
        g.put(x + w - 7, yb, "PEAK", ink.mix(face, 0.35), KEEP, 0);
    }
    g.put(x + w - 2, yb, "●", peak_col, KEEP, 0);
}

// ---------- lid meter ----------

/// What the lid meter needs to know.
pub(crate) struct LidLevels {
    /// Needle positions, linear.
    pub needle: [f64; 2],
    /// Held peaks, 0 to 1.
    pub peak: [f64; 2],
    /// Draw the levels at all (not at rest).
    pub show: bool,
}

/// The Walkman's lid-edge meter: left channel out to the left, right out to
/// the right, a red hot end and a peak dot, with the state glyph between.
#[allow(clippy::too_many_arguments)]
pub(crate) fn lid_meter(
    g: &mut Grid,
    p: &Palette,
    x: i32,
    y: i32,
    w: i32,
    jewel: (char, Rgb),
    lv: &LidLevels,
    bg: Rgb,
) {
    if w < 3 {
        return;
    }
    let half = (w - 1) / 2;
    let n = half - 2;
    let c = x + half;
    for i in 0..w {
        g.put(x + i, y, "─", p.amber_ghost, bg, 0);
    }
    g.put(x, y, "L", p.amber_dim, bg, 0);
    g.put(x + w - 1, y, "R", p.amber_dim, bg, 0);
    g.put_ch(c, y, jewel.0, jewel.1, bg, BOLD);
    if !lv.show {
        return;
    }
    for (side, d) in [(0usize, -1i32), (1, 1)] {
        let v = seg(lv.needle[side]);
        let pk = lv.peak[side];
        let lit = jround(v * 2.0 * n as f64) as i32;
        for k in 0..n {
            let hh = (lit - 2 * k).clamp(0, 2);
            let col = if k >= n - 3 { p.red } else { p.amber };
            let xx = c + d * (k + 1);
            if hh == 2 {
                g.put(xx, y, "━", col, bg, 0);
            } else if hh == 1 {
                g.put(xx, y, if d < 0 { "╼" } else { "╾" }, col, bg, 0);
            }
        }
        let pc = ((n - 1) as f64).min((pk * n as f64).floor()) as i32;
        if pc * 2 + 2 > lit && pk > 0.05 {
            g.put(c + d * (pc + 1), y, "━", p.red, bg, 0);
        }
    }
}

// ---------- knob ----------

pub(crate) fn knob(g: &mut Grid, p: &Palette, x: i32, y: i32, w: i32, h: i32, v01: f64) {
    let mut d = Dots::new(w, h);
    let (cx, cy) = (w as f64, h as f64 * 2.0);
    let r = (w as f64 - 1.5).min(h as f64 * 2.0 - 1.2);
    let tick = d.layer(p.silk_dim.into(), false, false);
    let body_l = d.layer(p.knob.into(), true, true);
    let rim = d.layer(p.knob_rim.into(), false, false);
    let mk = d.layer(p.knob_dot.into(), false, false);
    for k in 0..=10 {
        let a = (-135.0 + 27.0 * k as f64) * PI / 180.0;
        d.set(tick, cx + (r + 1.2) * a.sin(), cy - (r + 1.2) * a.cos());
    }
    d.disc(body_l, cx, cy, r - 0.6);
    for k in 0..48 {
        let a = k as f64 * PI / 24.0;
        if k % 2 == 0 {
            d.set(rim, cx + (r - 0.7) * a.sin(), cy - (r - 0.7) * a.cos());
        }
        d.set(rim, cx + (r - 1.6) * a.sin(), cy - (r - 1.6) * a.cos());
    }
    let a = (-135.0 + 270.0 * v01.clamp(0.0, 1.0)) * PI / 180.0;
    for o in [0.0, 1.0] {
        d.line(
            mk,
            cx + o + r * 0.25 * a.sin(),
            cy - r * 0.25 * a.cos(),
            cx + o + (r - 1.2) * a.sin(),
            cy - (r - 1.2) * a.cos(),
        );
    }
    d.blit(g, x, y);
}

// ---------- counter ----------

fn wheel_digits(n: u64) -> [u32; 5] {
    [
        ((n / 3600) % 10) as u32,
        ((n / 600) % 6) as u32,
        ((n / 60) % 10) as u32,
        ((n % 60) / 10) as u32,
        (n % 10) as u32,
    ]
}

/// The rolling counter, h:mm:ss in the dot-matrix font on five wheels. Each
/// second the wheels that change roll up in six half-block steps over 200 ms.
pub(crate) fn counter(g: &mut Grid, p: &Palette, x: i32, y: i32, secs: f64, running: bool) {
    g.rect(x, y, 21, 3, p.recess);
    let secs = secs.max(0.0);
    let s = secs.floor();
    let frac = secs - s;
    let s = s as u64;
    let cur = wheel_digits(s);
    let prev = wheel_digits(s.saturating_sub(1));
    let roll = if running { (frac / 0.2).clamp(0.0, 1.0) } else { 1.0 };
    for (k, xs) in [1, 5, 9, 13, 17].into_iter().enumerate() {
        let off = if cur[k] != prev[k] {
            jround(roll * 6.0) as usize
        } else {
            6
        };
        wheel(g, p, x + xs, y, font::digit(prev[k]), font::digit(cur[k]), off);
    }
    g.put(x + 4, y + 1, ":", p.silk_dim, KEEP, 0);
    g.put(x + 12, y + 1, ":", p.silk_dim, KEEP, 0);
}

/// One wheel showing a strip of [old digit, gap, new digit, gap] from pixel
/// row `off`. The top and bottom rows are a dimmer white so it reads as a drum.
pub(crate) fn wheel(g: &mut Grid, p: &Palette, x: i32, y: i32, old: Glyph, new: Glyph, off: usize) {
    let gap = "...";
    let strip: Vec<&str> = old
        .iter()
        .copied()
        .chain([gap])
        .chain(new.iter().copied())
        .chain([gap])
        .collect();
    for r in 0..3 {
        for c in 0..3 {
            let lit = |row: usize| strip.get(row).is_some_and(|s| s.as_bytes()[c] == b'#');
            let t = lit(off + r * 2);
            let b = lit(off + r * 2 + 1);
            let ch = match (t, b) {
                (true, true) => "█",
                (true, false) => "▀",
                (false, true) => "▄",
                _ => " ",
            };
            let fg = if r == 1 { p.digit } else { p.digit_dim };
            g.put(x + c as i32, y + r as i32, ch, fg, p.wheel, 0);
        }
    }
}

/// The one line counter for small tiers: plain digits on the wheel colour.
pub(crate) fn counter_compact(g: &mut Grid, p: &Palette, x: i32, y: i32, secs: f64) {
    g.rect(x, y, 11, 1, p.recess);
    let s = format!("{:>9}", crate::text::hms(secs));
    for (k, c) in s.chars().enumerate() {
        let xx = x + 1 + k as i32;
        if c == ':' {
            g.put(xx, y, ":", p.silk_dim, p.recess, 0);
        } else if c != ' ' {
            g.put_ch(xx, y, c, p.digit, p.wheel, BOLD);
        }
    }
}

// ---------- chip ----------

/// A tiny cassette: space, reel, two tape cells, reel, space on smoke.
pub(crate) fn chip(g: &mut Grid, p: &Palette, gl: &Glyphs, x: i32, y: i32, phase: usize) {
    let reel = gl.chip[phase % 4];
    g.put(x, y, " ", KEEP, p.smoke, 0);
    g.put_ch(x + 1, y, reel, p.hub, p.smoke, 0);
    g.put(x + 2, y, gl.chip_tape, p.sheen, p.smoke, 0);
    g.put_ch(x + 4, y, reel, p.hub, p.smoke, 0);
    g.put(x + 5, y, " ", KEEP, p.smoke, 0);
}

// ---------- window ----------

pub(crate) fn draw_window(g: &mut Grid, x: i32, y: i32, geom: &Geom, pix: &Pixels) {
    for r in 0..geom.h {
        for c in 0..geom.w {
            let [t, b] = pix[r * geom.w + c];
            let (xx, yy) = (x + c as i32, y + r as i32);
            if t == b {
                g.put(xx, yy, " ", KEEP, t, 0);
            } else {
                g.put(xx, yy, "▀", t, b, 0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::BLACK;

    /// A needle hard against the pin passes over the printed labels. It may
    /// cover them, but they should come back whole once it swings past.
    #[test]
    fn labels_survive_a_pinned_needle() {
        for (w, h) in [(17, 6), (22, 8), (26, 9)] {
            let mut g = Grid::new(w as u16, h as u16);
            vu_meter(&mut g, &BLACK, 0, 0, w, h, VU_MAX, "L", false, true);
            let text: String = (0..h).map(|y| g.row_text(y)).collect::<Vec<_>>().join("\n");
            assert!(text.contains("VU"), "{w}x{h}: VU covered\n{text}");
            if w >= 18 {
                assert!(text.contains("PEAK"), "{w}x{h}: PEAK covered\n{text}");
            }
        }
    }
}
