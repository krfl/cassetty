//! The cassette window: half-block pixels, a pixel being one column by half
//! a row so it comes out square. Each cell is `▀` with the top pixel as
//! foreground and the bottom one as background.

use std::f64::consts::PI;

use crate::color::{Palette, Rgb};

/// Window geometry for one tier, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Geom {
    /// Width in cells (and pixels).
    pub w: usize,
    /// Height in cells; the pixel height is twice this.
    pub h: usize,
    /// Reel centre height in pixels.
    pub cy: f64,
    pub cx: [f64; 2],
    pub hub: f64,
    pub hole: f64,
    /// Radius of a full pack.
    pub max: f64,
}

pub(crate) const GEOM_XL: Geom = Geom {
    w: 50,
    h: 10,
    cy: 10.0,
    cx: [13.0, 37.0],
    hub: 3.9,
    hole: 2.6,
    max: 9.2,
};
pub(crate) const GEOM_L: Geom = Geom {
    w: 38,
    h: 8,
    cy: 8.0,
    cx: [10.0, 28.0],
    hub: 3.1,
    hole: 2.1,
    max: 7.3,
};
pub(crate) const GEOM_M: Geom = Geom {
    w: 36,
    h: 6,
    cy: 6.0,
    cx: [9.5, 26.5],
    hub: 2.4,
    hole: 1.6,
    max: 5.5,
};
pub(crate) const GEOM_S: Geom = Geom {
    w: 41,
    h: 6,
    cy: 6.0,
    cx: [11.0, 30.0],
    hub: 2.4,
    hole: 1.6,
    max: 5.5,
};

/// Pack radius for a fill from 0 to 1: a straight line from just outside the
/// hub to full.
pub(crate) fn pack_radius(g: &Geom, f: f64) -> f64 {
    let a = g.hub + 0.35;
    a + (g.max - a) * f.clamp(0.0, 1.0)
}

pub(crate) fn radii(packs: [f64; 2], g: &Geom) -> [f64; 2] {
    [pack_radius(g, packs[0]), pack_radius(g, packs[1])]
}

fn seg_dist(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let (dx, dy) = (bx - ax, by - ay);
    let t = (((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    let x = ax + t * dx - px;
    let y = ay + t * dy - py;
    (x * x + y * y).sqrt()
}

const TOOTH: f64 = PI / 3.0;
/// Half the width of the sheen line across each pack, in radians.
const SHEEN: f64 = 0.17;

fn mixc(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

struct Inks {
    smoke: [f64; 3],
    spindle: [f64; 3],
    oxide: [f64; 3],
    sheen: [f64; 3],
    hub: [f64; 3],
}

/// What every sample in one window shares, worked out once a compute.
struct Reels {
    r: [f64; 2],
    rot: [f64; 2],
    /// Sine and cosine of each reel's angle.
    axis: [(f64, f64); 2],
    /// Each tape strand as a segment, from its pack to its guide.
    strands: [[f64; 4]; 2],
}

impl Reels {
    fn new(g: &Geom, packs: [f64; 2], rot: [f64; 2]) -> Reels {
        let r = radii(packs, g);
        let px_h = g.h as f64 * 2.0;
        let strands = [0, 1].map(|s| {
            let ang = if s == 1 { PI * 0.25 } else { PI * 0.75 };
            let ax = g.cx[s] + ang.cos() * r[s] * 0.97;
            let ay = g.cy + ang.sin() * r[s] * 0.97;
            let bx = if s == 1 { g.w as f64 - 1.0 } else { 1.0 };
            let by = px_h - 0.7;
            [ax, ay, bx, by]
        });
        Reels {
            r,
            rot,
            axis: rot.map(f64::sin_cos),
            strands,
        }
    }
}

/// The colour of the window at one sample point.
#[allow(clippy::needless_range_loop)]
fn scene_at(x: f64, y: f64, g: &Geom, reels: &Reels, hard: bool, k: &Inks) -> [f64; 3] {
    let Reels { r, rot, axis, .. } = *reels;
    let mut col = k.smoke;
    // tape strands from each pack down to the guides in the bottom corners
    for [ax, ay, bx, by] in reels.strands {
        if seg_dist(x, y, ax, ay, bx, by) < 0.42 {
            col = k.oxide;
        }
    }
    for s in 0..2 {
        let dx = x - g.cx[s];
        let dy = y - g.cy;
        let d = (dx * dx + dy * dy).sqrt();
        if d <= r[s] {
            if d > g.hub {
                col = k.oxide;
                // within SHEEN of the line through the hub at the reel's
                // angle, either way along it: the same test as the angle
                // against the line, without the trig
                let (sin, cos) = axis[s];
                if d > g.hub + 0.9 && d < r[s] - 0.6 && (dx * sin - dy * cos).abs() < SHEEN.sin() * d {
                    col = k.sheen;
                }
            } else if d > g.hole {
                col = k.hub;
            } else {
                let a = dy.atan2(dx) - rot[s];
                let tt = ((a % TOOTH) + TOOTH) % TOOTH;
                let tooth = !(0.26..=TOOTH - 0.26).contains(&tt);
                col = if tooth && d > g.hole * 0.42 { k.hub } else { k.spindle };
            }
        }
    }
    if !hard {
        // the glare streaks in the glass
        let u = (x + 1.2 * y) / g.w as f64;
        if (u > 0.67 && u < 0.76) || (u > 0.82 && u < 0.845) {
            col = mixc(col, [255.0, 255.0, 255.0], 0.035);
        }
    }
    col
}

/// Window pixels, row by row, as (top, bottom) pairs.
pub(crate) type Pixels = Vec<[Rgb; 2]>;

/// Works out every pixel. Truecolor averages 3 by 3 samples; 256 colours take
/// one hard edged sample, since averaged shades turn to noise once quantised.
pub(crate) fn compute(g: &Geom, packs: [f64; 2], rot: [f64; 2], hard: bool, p: &Palette) -> Pixels {
    let inks = Inks {
        smoke: p.smoke.to_f64(),
        spindle: p.spindle.to_f64(),
        oxide: p.oxide.to_f64(),
        sheen: p.sheen.to_f64(),
        hub: p.hub.to_f64(),
    };
    let reels = Reels::new(g, packs, rot);
    let ss = if hard { 1 } else { 3 };
    let n = (ss * ss) as f64;
    let mut out = Vec::with_capacity(g.w * g.h);
    for cy in 0..g.h {
        for x in 0..g.w {
            let mut pair = [Rgb(0, 0, 0); 2];
            for (half, slot) in pair.iter_mut().enumerate() {
                let py = (cy * 2 + half) as f64;
                let mut acc = [0.0; 3];
                for i in 0..ss {
                    for j in 0..ss {
                        let c = scene_at(
                            x as f64 + (i as f64 + 0.5) / ss as f64,
                            py + (j as f64 + 0.5) / ss as f64,
                            g,
                            &reels,
                            hard,
                            &inks,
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

/// What the window pixels depend on: size, pack sizes and reel angles (as
/// bits), hard edges for 256 colours and the tape colours.
type WindowKey = (usize, usize, [u64; 4], bool, [Rgb; 5]);

/// The last window worked out, kept until the packs or the reels move.
#[derive(Default)]
pub(crate) struct WindowCache {
    key: Option<WindowKey>,
    pixels: Pixels,
    /// Times the pixels were worked out, for the cache test.
    pub computes: u64,
}

impl WindowCache {
    pub fn get(&mut self, g: &Geom, packs: [f64; 2], rot: [f64; 2], hard: bool, p: &Palette) -> &Pixels {
        let key = (
            g.w,
            g.h,
            [
                packs[0].to_bits(),
                packs[1].to_bits(),
                rot[0].to_bits(),
                rot[1].to_bits(),
            ],
            hard,
            // the tape colours, so a finish that changes them can't show a stale window
            [p.smoke, p.spindle, p.oxide, p.sheen, p.hub],
        );
        if self.key != Some(key) {
            self.pixels = compute(g, packs, rot, hard, p);
            self.key = Some(key);
            self.computes += 1;
        }
        &self.pixels
    }
}
