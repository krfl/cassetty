//! The speakers either side of the wide deck: a walnut cabinet with a
//! tweeter, a midrange, a woofer and a bass port on a black baffle. Each cone
//! moves with its own part of the spectrum.
//!
//! The baffle is drawn like the cassette window, in half block pixels that
//! come out about square, so the drivers are round.

use crate::color::{Palette, Rgb};
use crate::grid::{Col, Grid, KEEP};
use crate::parts::cheeks;

/// Cabinet size in cells, walnut included.
pub(crate) const W: i32 = 32;
pub(crate) const H: i32 = 32;

/// The baffle inside the walnut, in pixels.
const BW: usize = (W - 4) as usize;
const BH: usize = ((H - 2) * 2) as usize;

const BAFFLE: Rgb = Rgb::hex(0x121214);
const SURROUND: Rgb = Rgb::hex(0x1b1b1e);
const SURROUND_LIT: Rgb = Rgb::hex(0x3c3c42);
const CONE_OUTER: Rgb = Rgb::hex(0x2c2c30);
const CONE_INNER: Rgb = Rgb::hex(0x1d1d20);
const CONE_PUSHED: Rgb = Rgb::hex(0x4e4e55);
const CAP: Rgb = Rgb::hex(0x34343a);
const CAP_LIT: Rgb = Rgb::hex(0x60606a);
const DOME: Rgb = Rgb::hex(0x6c6f75);
const DOME_LIT: Rgb = Rgb::hex(0xc4c7cc);
const FACEPLATE: Rgb = Rgb::hex(0x1f1f23);
const PORT: Rgb = Rgb::hex(0x050506);

/// One cone driver: centre and radii in baffle pixels.
struct Driver {
    cx: f64,
    cy: f64,
    /// Outside of the trim ring.
    trim: f64,
    /// Inside of the rubber surround, where the cone starts.
    cone: f64,
    /// The dust cap at rest.
    cap: f64,
}

const TWEETER: (f64, f64, f64, f64) = (14.0, 7.0, 5.0, 3.4);
const MID: Driver = Driver {
    cx: 14.0,
    cy: 20.0,
    trim: 7.0,
    cone: 5.4,
    cap: 2.2,
};
const WOOFER: Driver = Driver {
    cx: 14.0,
    cy: 41.0,
    trim: 13.0,
    cone: 10.6,
    cap: 3.8,
};
/// The port: a rounded slot, centre, half width and half height.
const PORT_SLOT: (f64, f64, f64, f64) = (14.0, 57.0, 6.0, 1.3);

fn mix(a: Rgb, b: Rgb, t: f64) -> [f64; 3] {
    let (a, b) = (a.to_f64(), b.to_f64());
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Light comes from the top left: 1 on that side of a ring, 0 opposite.
fn lit(dx: f64, dy: f64, d: f64) -> f64 {
    if d < 1e-6 {
        return 0.5;
    }
    (0.5 - 0.5 * (dx + dy) / (d * std::f64::consts::SQRT_2)).clamp(0.0, 1.0)
}

fn trim_ring(trim: Rgb, dx: f64, dy: f64, d: f64) -> [f64; 3] {
    mix(trim.mix(BAFFLE, 0.45), trim, lit(dx, dy, d))
}

/// A cone driver at one sample point, or `None` outside it. `e` is the
/// excursion: the cone catches more light and the cap swells as it pushes out.
fn cone_at(dr: &Driver, x: f64, y: f64, e: f64, trim: Rgb) -> Option<[f64; 3]> {
    let (dx, dy) = (x - dr.cx, y - dr.cy);
    let d = (dx * dx + dy * dy).sqrt();
    if d > dr.trim {
        return None;
    }
    if d > dr.trim - 0.9 {
        return Some(trim_ring(trim, dx, dy, d));
    }
    if d > dr.cone {
        // the rolled surround is convex, so its lit side faces the light
        let l = lit(dx, dy, d);
        return Some(mix(SURROUND, SURROUND_LIT, l * (0.6 + 0.4 * e)));
    }
    let cap = dr.cap * (1.0 + 0.22 * e);
    if d <= cap {
        // a dome: bright on the side toward the light
        let l = lit(dx, dy, d) * (d / cap);
        return Some(mix(CAP, CAP_LIT, 0.35 + 0.65 * l));
    }
    // the cone falls away toward the cap, with one pressed ridge part way down
    let t = (d - cap) / (dr.cone - cap);
    let base = mix(CONE_INNER, CONE_OUTER, t);
    let ridge = if (t - 0.55).abs() < 0.06 { 0.08 } else { 0.0 };
    let push = (0.45 * e + ridge).min(1.0);
    let pushed = CONE_PUSHED.to_f64();
    Some([
        base[0] + (pushed[0] - base[0]) * push,
        base[1] + (pushed[1] - base[1]) * push,
        base[2] + (pushed[2] - base[2]) * push,
    ])
}

fn tweeter_at(x: f64, y: f64, e: f64, trim: Rgb) -> Option<[f64; 3]> {
    let (cx, cy, r_trim, r_dome) = TWEETER;
    let (dx, dy) = (x - cx, y - cy);
    let d = (dx * dx + dy * dy).sqrt();
    if d > r_trim {
        return None;
    }
    if d > r_trim - 0.9 {
        return Some(trim_ring(trim, dx, dy, d));
    }
    let dome = r_dome * (1.0 + 0.12 * e);
    if d > dome {
        return Some(FACEPLATE.to_f64());
    }
    // a soft dome with a highlight up and to the left that brightens on a hit
    let (hx, hy) = (dx + dome * 0.35, dy + dome * 0.35);
    let spot = (1.0 - (hx * hx + hy * hy).sqrt() / dome).clamp(0.0, 1.0);
    Some(mix(DOME.mix(FACEPLATE, 0.35), DOME_LIT, spot * (0.75 + 0.25 * e)))
}

fn port_at(x: f64, y: f64, trim: Rgb) -> Option<[f64; 3]> {
    let (cx, cy, hw, hh) = PORT_SLOT;
    // a stadium: distance from the centre line, rounded at the ends
    let dx = ((x - cx).abs() - (hw - hh)).max(0.0);
    let dy = y - cy;
    let d = (dx * dx + dy * dy).sqrt();
    if d > hh + 0.8 {
        return None;
    }
    if d > hh {
        return Some(trim_ring(trim, dx.max(0.01), dy, d));
    }
    Some(PORT.to_f64())
}

fn baffle_at(x: f64, y: f64, cone: [f64; 3], trim: Rgb) -> [f64; 3] {
    tweeter_at(x, y, cone[2], trim)
        .or_else(|| cone_at(&MID, x, y, cone[1], trim))
        .or_else(|| cone_at(&WOOFER, x, y, cone[0], trim))
        .or_else(|| port_at(x, y, trim))
        .unwrap_or_else(|| BAFFLE.to_f64())
}

/// Baffle pixels, row by row as (top, bottom) pairs like the window's.
/// Truecolor averages 3 by 3 samples a pixel; 256 colours take one.
pub(crate) fn compute(cone: [f64; 3], hard: bool, p: &Palette) -> Vec<[Rgb; 2]> {
    let ss = if hard { 1 } else { 3 };
    let n = (ss * ss) as f64;
    let mut out = Vec::with_capacity(BW * BH / 2);
    for cy in 0..BH / 2 {
        for x in 0..BW {
            let mut pair = [Rgb(0, 0, 0); 2];
            for (half, slot) in pair.iter_mut().enumerate() {
                let py = cy * 2 + half;
                let mut acc = [0.0; 3];
                for i in 0..ss {
                    for j in 0..ss {
                        let c = baffle_at(
                            x as f64 + (i as f64 + 0.5) / ss as f64,
                            py as f64 + (j as f64 + 0.5) / ss as f64,
                            cone,
                            p.trim,
                        );
                        acc[0] += c[0];
                        acc[1] += c[1];
                        acc[2] += c[2];
                    }
                }
                *slot = Rgb::from_f64([acc[0] / n, acc[1] / n, acc[2] / n]);
            }
            out.push(pair);
        }
    }
    out
}

/// The last baffle worked out. Both cabinets share it and the cones only
/// move in steps, so most frames reuse it.
#[derive(Default)]
pub(crate) struct SpeakerCache {
    key: Option<([u64; 3], bool, Rgb)>,
    pixels: Vec<[Rgb; 2]>,
    /// Times the pixels were worked out, for the cache test.
    pub computes: u64,
}

impl SpeakerCache {
    pub fn get(&mut self, cone: [f64; 3], hard: bool, p: &Palette) -> &[[Rgb; 2]] {
        let key = (cone.map(f64::to_bits), hard, p.trim);
        if self.key != Some(key) {
            self.pixels = compute(cone, hard, p);
            self.key = Some(key);
            self.computes += 1;
        }
        &self.pixels
    }
}

/// One cabinet with its top left corner at `x`, `y`.
pub(crate) fn cabinet(g: &mut Grid, p: &Palette, quant: bool, x: i32, y: i32, pix: &[[Rgb; 2]]) {
    cheeks(g, p, quant, x, x + W - 2, y, H);
    for c in 2..W - 2 {
        g.put(x + c, y, "▄", p.wood, Col::Tb, 0);
        g.put(x + c, y + H - 1, "▀", p.wood, Col::Tb, 0);
    }
    for r in 0..BH / 2 {
        for c in 0..BW {
            let [t, b] = pix[r * BW + c];
            let (xx, yy) = (x + 2 + c as i32, y + 1 + r as i32);
            if t == b {
                g.put(xx, yy, " ", KEEP, t, 0);
            } else {
                g.put(xx, yy, "▀", t, b, 0);
            }
        }
    }
}
