//! A braille dot canvas, two dots wide and four tall per cell, drawn in
//! layers. Used for the needles and the knob.

use crate::color::jround;
use crate::grid::{Col, Grid};

const BR: [[u32; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];

pub(crate) struct Layer {
    color: Col,
    // a filled layer turns into half blocks or a solid background where it can
    fill: bool,
    // a soft fill stays braille, so its edge reads as a row of dots
    soft: bool,
    d: Vec<bool>,
}

pub(crate) struct Dots {
    cw: i32,
    ch: i32,
    w: i32,
    h: i32,
    layers: Vec<Layer>,
}

pub(crate) type LayerId = usize;

impl Dots {
    pub fn new(cw: i32, ch: i32) -> Dots {
        Dots {
            cw,
            ch,
            w: cw * 2,
            h: ch * 4,
            layers: Vec::with_capacity(4),
        }
    }

    pub fn layer(&mut self, color: Col, fill: bool, soft: bool) -> LayerId {
        self.layers.push(Layer {
            color,
            fill,
            soft,
            d: vec![false; (self.w * self.h).max(0) as usize],
        });
        self.layers.len() - 1
    }

    pub fn set(&mut self, l: LayerId, x: f64, y: f64) {
        let (x, y) = (jround(x), jround(y));
        if x < 0.0 || y < 0.0 || x >= self.w as f64 || y >= self.h as f64 {
            return;
        }
        let i = (y as i32 * self.w + x as i32) as usize;
        self.layers[l].d[i] = true;
    }

    pub fn line(&mut self, l: LayerId, x0: f64, y0: f64, x1: f64, y1: f64) {
        let n = ((x1 - x0).hypot(y1 - y0) * 2.0).ceil() + 1.0;
        let steps = n as i32;
        for i in 0..=steps {
            let k = i as f64;
            self.set(l, x0 + (x1 - x0) * k / n, y0 + (y1 - y0) * k / n);
        }
    }

    pub fn disc(&mut self, l: LayerId, cx: f64, cy: f64, r: f64) {
        for y in 0..self.h {
            for x in 0..self.w {
                if (x as f64 + 0.5 - cx).powi(2) + (y as f64 + 0.5 - cy).powi(2) <= r * r {
                    self.layers[l].d[(y * self.w + x) as usize] = true;
                }
            }
        }
    }

    fn dot(&self, l: &Layer, cx: i32, cy: i32, dx: i32, dy: i32) -> bool {
        l.d[((cy * 4 + dy) * self.w + cx * 2 + dx) as usize]
    }

    pub fn cell_has(&self, l: LayerId, cx: i32, cy: i32) -> bool {
        if cx < 0 || cy < 0 || cx >= self.cw || cy >= self.ch {
            return false;
        }
        let l = &self.layers[l];
        (0..4).any(|dy| (0..2).any(|dx| self.dot(l, cx, cy, dx, dy)))
    }

    pub fn blit(&self, g: &mut Grid, gx: i32, gy: i32) {
        for cy in 0..self.ch {
            for cx in 0..self.cw {
                let (x, y) = (gx + cx, gy + cy);
                if !g.ok(x, y) {
                    continue;
                }
                let mut bg: Option<Col> = None;
                let mut fg: Option<Col> = None;
                let mut mask = 0u32;
                let mut blk: Option<char> = None;
                let mut any = false;
                for l in &self.layers {
                    let (mut m, mut n, mut t, mut b, mut lf, mut rt) = (0u32, 0, 0, 0, 0, 0);
                    for dy in 0..4 {
                        for dx in 0..2 {
                            if self.dot(l, cx, cy, dx, dy) {
                                m |= BR[dy as usize][dx as usize];
                                n += 1;
                                if dy < 2 {
                                    t += 1;
                                } else {
                                    b += 1;
                                }
                                if dx == 0 {
                                    lf += 1;
                                } else {
                                    rt += 1;
                                }
                            }
                        }
                    }
                    if m == 0 {
                        continue;
                    }
                    any = true;
                    if l.fill {
                        if n >= 7 {
                            bg = Some(l.color);
                            fg = None;
                            mask = 0;
                            blk = None;
                            continue;
                        }
                        if l.soft {
                            blk = None;
                            mask = m;
                            fg = Some(l.color);
                            continue;
                        }
                        let c = if t >= 3 && b <= 1 {
                            Some('▀')
                        } else if b >= 3 && t <= 1 {
                            Some('▄')
                        } else if lf >= 3 && rt <= 1 {
                            Some('▌')
                        } else if rt >= 3 && lf <= 1 {
                            Some('▐')
                        } else if n >= 5 {
                            bg = Some(l.color);
                            fg = None;
                            mask = 0;
                            blk = None;
                            continue;
                        } else {
                            None
                        };
                        fg = Some(l.color);
                        if c.is_some() {
                            blk = c;
                            mask = 0;
                        } else {
                            blk = None;
                            mask = m;
                        }
                    } else {
                        mask = if blk.is_some() { m } else { mask | m };
                        blk = None;
                        fg = Some(l.color);
                    }
                }
                if !any {
                    continue;
                }
                let cell = g.at_mut(x, y);
                if let Some(bg) = bg {
                    cell.bg = bg;
                }
                cell.at = 0;
                if let Some(c) = blk {
                    cell.ch = c;
                    if let Some(f) = fg {
                        cell.fg = f;
                    }
                } else if mask != 0 {
                    cell.ch = char::from_u32(0x2800 + mask).unwrap_or(' ');
                    if let Some(f) = fg {
                        cell.fg = f;
                    }
                } else {
                    cell.ch = ' ';
                }
            }
        }
    }
}
