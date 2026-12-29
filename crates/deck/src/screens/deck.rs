//! The deck itself at each tier.

use crate::color::jround;
use crate::grid::{BOLD, Grid, KEEP};
use crate::parts::{
    self, bar, bezel, body, cheeks, counter_compact, draw_window, glass, knob, lamp, lamps_right, lid_meter, silk,
    tape_label, vu_meter,
};
use crate::scene::{
    Scene, footer, format_line, info_row, jewel, knob_value, lamp_set, name_display, state_glyph, track_row, transport,
    transport_tall, vfd, volume, volume_text,
};
use crate::speaker;
use crate::text::{buffer_secs, center, cut_i, hms, marquee, pad_l, width};
use crate::window::{GEOM_L, GEOM_M, GEOM_S, GEOM_XL, Geom};

fn meters(g: &mut Grid, sc: &Scene, xl: i32, xr: i32, y: i32, w: i32, h: i32) {
    let (pos, peak) = sc.needles();
    let lit = sc.meters_lit();
    vu_meter(g, sc.p, xl, y, w, h, pos[0], "L", peak[0], lit);
    vu_meter(g, sc.p, xr, y, w, h, pos[1], "R", peak[1], lit);
}

/// The rolling counter, or plain digits in its recess when the look is
/// ASCII, since the wheels' half block digits don't survive that.
fn counter(g: &mut Grid, sc: &Scene, x: i32, y: i32) {
    if sc.f.look.unicode {
        parts::counter(g, sc.p, x, y, sc.listen, sc.active());
    } else {
        g.rect(x, y, 21, 3, sc.p.recess);
        counter_compact(g, sc.p, x + 5, y + 1, sc.listen);
    }
}

fn window(g: &mut Grid, sc: &Scene, x: i32, y: i32, geom: &Geom) {
    sc.window_pixels(geom, |pix| draw_window(g, x, y, geom, pix));
}

/// The 100 column body between walnut cheeks, shared with find and the sheet.
pub(crate) fn deck_l(g: &mut Grid, sc: &Scene) {
    body(g, sc.p, sc.quant, 4, 1, 92, 26, true, true, true);
    cheeks(g, sc.p, sc.quant, 2, 96, 1, 26);
}

/// 100 by 30, the main target.
pub(crate) fn main_l(g: &mut Grid, sc: &Scene) {
    front_l(g, sc);
    footer(g, sc, 28);
}

/// The 100 column deck without its hint line.
pub(crate) fn front_l(g: &mut Grid, sc: &Scene) {
    let p = sc.p;
    deck_l(g, sc);
    silk(g, p, 6, 2, "cassetty", true);
    silk(g, p, 16, 2, "STEREO STREAM DECK", false);
    lamps_right(g, p, sc.gl, 93, 2, &lamp_set(sc, false), 2);
    bezel(g, p, 30, 3, 40, 11);
    tape_label(g, p, 31, 4, 38, sc.f.list.as_ref());
    window(g, sc, 31, 5, &GEOM_L);
    silk(g, p, 38, 14, "BUFFER", false);
    silk(g, p, 55, 14, "LISTENED", false);
    meters(g, sc, 6, 72, 5, 22, 8);
    vfd(g, sc, 6, 15, 88, 56, 68, false);
    counter(g, sc, 6, 21);
    silk(g, p, 6, 24, "LISTENING", false);
    // centred between the counter and VOLUME
    transport_tall(g, sc, 31, 21, 7, 1);
    volume(g, sc, 75, 21);
    knob(g, p, 84, 21, 9, 3, knob_value(sc));
}

/// 120 by 35: bigger meters and window, plus a display with a fourth line so
/// the name and the spectrum can show at once. Like the 100 column deck it
/// keeps one blank row above the body and one below the hints.
pub(crate) fn main_xl(g: &mut Grid, sc: &Scene) {
    deck_xl(g, sc, 0, false);
    footer(g, sc, 33);
}

/// 184 by 35: the large deck between two speakers, with a tuner dial under
/// its header. The dial takes the row the large deck leaves blank there, and
/// the hints move down into the bottom margin, so it fits 36 rows.
pub(crate) fn main_wide(g: &mut Grid, sc: &Scene) {
    sc.speaker_pixels(|pix| {
        speaker::cabinet(g, sc.p, sc.quant, 0, 1, pix);
        speaker::cabinet(g, sc.p, sc.quant, g.w - speaker::W, 1, pix);
    });
    deck_xl(g, sc, speaker::W, true);
    footer(g, sc, 34);
}

/// The large deck with its left cheek at column `ox + 2`. With the dial,
/// everything under the header moves down a row.
pub(crate) fn deck_xl(g: &mut Grid, sc: &Scene, ox: i32, with_dial: bool) {
    let p = sc.p;
    let d = i32::from(with_dial);
    body(g, p, sc.quant, ox + 4, 1, 112, 31 + d, true, true, true);
    cheeks(g, p, sc.quant, ox + 2, ox + 116, 1, 31 + d);
    silk(g, p, ox + 6, 2, "cassetty", true);
    silk(g, p, ox + 16, 2, "STEREO STREAM DECK", false);
    lamps_right(g, p, sc.gl, ox + 113, 2, &lamp_set(sc, false), 2);
    if with_dial {
        dial(g, sc, ox + 6, 3, 108);
    }
    bezel(g, p, ox + 34, 4 + d, 52, 13);
    tape_label(g, p, ox + 35, 5 + d, 50, sc.f.list.as_ref());
    window(g, sc, ox + 35, 6 + d, &GEOM_XL);
    silk(g, p, ox + 45, 17 + d, "BUFFER", false);
    silk(g, p, ox + 68, 17 + d, "LISTENED", false);
    meters(g, sc, ox + 6, ox + 88, 7 + d, 26, 9);

    // the display: the name, then a readouts line, the track and the info line
    let (x, y, w) = (ox + 6, 19 + d, 108);
    glass(g, p, x, y, w, 6);
    let nx = x + 2;
    name_display(g, sc, nx, y, w - 4, sc.name_fg());
    readouts_line(g, sc, nx, y + 3);
    track_row(g, sc, nx, y + 4, w - 4, false);
    info_row(g, sc, nx, y + 5, w - 4, true);

    let y = 26 + d;
    counter(g, sc, ox + 6, y);
    silk(g, p, ox + 6, y + 3, "LISTENING", false);
    // centred between the counter and VOLUME
    transport_tall(g, sc, ox + 35, y, 8, 2);
    volume(g, sc, ox + 91, y);
    knob(g, p, ox + 102, y, 9, 3, knob_value(sc));
}

/// Gap between names on the dial.
const DIAL_GAP: i32 = 4;
/// Longest name the dial prints.
const DIAL_NAME: i32 = 24;

/// The tuner dial: the list `n` and `p` step through as a ruler with a tick
/// a station, a red pointer that glides to the one playing, and the names
/// round it above, nearest brightest.
fn dial(g: &mut Grid, sc: &Scene, x: i32, y: i32, w: i32) {
    let p = sc.p;
    glass(g, p, x, y, w, 2);
    let (sx, sw) = (x + 2, w - 4);
    let at = |v: f64| sx + jround(v.clamp(0.0, 1.0) * (sw - 1) as f64) as i32;

    let list = sc.f.list.as_ref();
    let total = list.map_or(0, |l| l.total);
    for c in 0..sw {
        g.put(sx + c, y + 1, "─", p.amber_ghost, KEEP, 0);
    }
    // a tick a station while they stay apart, a plain scale once they'd run together
    let ticks = if total > 1 && total as i32 * 2 <= sw { total } else { 11 };
    for i in 0..ticks {
        g.put(at(i as f64 / (ticks - 1) as f64), y + 1, "┴", p.amber_dim, KEEP, 0);
    }
    let px = at(sc.m.dial);
    g.put(px, y + 1, "┃", p.red, KEEP, BOLD);

    // the name playing sits over the pointer and its neighbours spread out
    // from it; with no list of names there's only the one
    let names = list.map_or(&[][..], |l| l.names);
    let here = list.map_or(0, |l| l.position.max(1) - 1);
    let name_of = |i: usize| -> String {
        let n = if names.len() == total && i < names.len() {
            names[i]
        } else {
            sc.st.name.as_str()
        };
        cut_i(n, DIAL_NAME).into_owned()
    };
    let cur = name_of(here);
    let cw = width(&cur) as i32;
    let cx = (px - cw / 2).clamp(sx, (sx + sw - cw).max(sx));
    g.put(cx, y, &cur, p.amber, KEEP, BOLD);
    if names.len() != total || total < 2 {
        return;
    }
    let shade = |k: usize| if k == 1 { p.amber_mid } else { p.amber_dim };
    let mut left = cx - DIAL_GAP;
    for (k, i) in (0..here).rev().enumerate() {
        let s = name_of(i);
        let nw = width(&s) as i32;
        if left - nw < sx {
            break;
        }
        left -= nw;
        g.put(left, y, &s, shade(k + 1), KEEP, 0);
        left -= DIAL_GAP;
    }
    let mut right = cx + cw + DIAL_GAP;
    for (k, i) in (here + 1..total).enumerate() {
        let s = name_of(i);
        let nw = width(&s) as i32;
        if right + nw > sx + sw {
            break;
        }
        g.put(right, y, &s, shade(k + 1), KEEP, 0);
        right += nw + DIAL_GAP;
    }
}

/// Format, buffer and origin on one line, for the large display.
fn readouts_line(g: &mut Grid, sc: &Scene, x: i32, y: i32) {
    let p = sc.p;
    g.put(x, y, "FORMAT", p.amber_dim, KEEP, 0);
    g.put(x + 8, y, &cut_i(&format_line(sc.st, " "), 24), p.amber, KEEP, 0);
    g.put(x + 34, y, "BUFFER", p.amber_dim, KEEP, 0);
    bar(
        g,
        x + 42,
        y,
        10,
        (sc.buf / 8.0).clamp(0.0, 1.0),
        crate::scene::buffer_colour(sc),
        p.amber_ghost,
    );
    g.put(x + 53, y, &pad_l(&buffer_secs(sc.buf), 5), p.amber_mid, KEEP, 0);
    g.put(x + 62, y, "ORIGIN", p.amber_dim, KEEP, 0);
    g.put(x + 70, y, &cut_i(&crate::scene::origin(sc.st), 34), p.amber, KEEP, 0);
}

/// 80 by 24, the minimum full layout: no cheeks, smaller meters and window,
/// readouts without labels and no display lamps.
pub(crate) fn main_m(g: &mut Grid, sc: &Scene) {
    let p = sc.p;
    body(g, p, sc.quant, 1, 0, 78, 21, true, true, false);
    silk(g, p, 3, 1, "cassetty", true);
    silk(g, p, 13, 1, "STREAM DECK", false);
    lamps_right(g, p, sc.gl, 76, 1, &lamp_set(sc, true), 2);
    bezel(g, p, 21, 2, 38, 9);
    tape_label(g, p, 22, 3, 36, sc.f.list.as_ref());
    window(g, sc, 22, 4, &GEOM_M);
    meters(g, sc, 3, 60, 4, 17, 6);
    vfd(g, sc, 3, 11, 74, 48, 55, true);
    counter(g, sc, 3, 17);
    transport(g, sc, 27, 17, 4, 1, true);
    volume(g, sc, 55, 17);
    knob(g, p, 66, 17, 9, 3, knob_value(sc));
    footer(g, sc, 22);
}

/// 60 by 18, the tmux pane. The needles don't fit, so the level runs along
/// the bottom edge of the window.
pub(crate) fn main_s(g: &mut Grid, sc: &Scene) {
    let p = sc.p;
    body(g, p, sc.quant, 0, 0, 60, 17, false, true, false);
    silk(g, p, 1, 0, "cassetty", true);
    lamps_right(g, p, sc.gl, 58, 0, &lamp_set(sc, true), 1);
    for r in 1..=8 {
        g.put(9, r, "▐", p.well, KEEP, 0);
        g.put(51, r, "▌", p.well, KEEP, 0);
    }
    g.put(9, 9, "▝", p.well, KEEP, 0);
    g.put(51, 9, "▘", p.well, KEEP, 0);
    for c in 10..=50 {
        g.put(c, 9, "▀", p.well, KEEP, 0);
    }
    tape_label(g, p, 10, 1, 41, sc.f.list.as_ref());
    window(g, sc, 10, 2, &GEOM_S);
    lid_meter(g, p, 10, 8, 41, jewel(sc), &sc.lid_levels(), p.well);
    glass(g, p, 1, 10, 58, 3);
    let mut fmt_s = crate::scene::format_short(sc.st);
    if !sc.st.country.is_empty() {
        fmt_s.push_str(" · ");
        fmt_s.push_str(&sc.st.country);
    }
    let fw = width(&fmt_s) as i32;
    let name_fg = if sc.state == crate::motion::St::Lost {
        p.amber_mid
    } else {
        p.amber
    };
    g.put(2, 10, &cut_i(&sc.st.name, 54 - fw), name_fg, KEEP, BOLD);
    g.put(58 - fw, 10, &fmt_s, p.amber_mid, KEEP, 0);
    track_row(g, sc, 2, 11, 56, false);
    info_row(g, sc, 2, 12, 38, false);
    g.put(42, 12, "BUF", p.amber_dim, KEEP, 0);
    bar(g, 46, 12, 6, (sc.buf / 8.0).clamp(0.0, 1.0), p.amber, p.amber_ghost);
    g.put(53, 12, &pad_l(&buffer_secs(sc.buf), 5), p.amber_mid, KEEP, 0);
    counter_compact(g, p, 1, 14, sc.listen);
    silk(g, p, 1, 15, "LISTENING", false);
    transport(g, sc, 15, 14, 4, 1, false);
    glass(g, p, 43, 14, 7, 1);
    let (vs, vc) = volume_text(sc);
    g.put(43, 14, &center(&vs, 7), vc, KEEP, BOLD);
    silk(g, p, 43, 15, "VOLUME", false);
    lamp(g, p, sc.gl, 52, 14, "MUTE", sc.f.muted, p.red);
    footer(g, sc, 17);
}

/// Under 60 by 18 the deck folds down to its display: chip, station, time,
/// track and the lid meter. At one row it's just the top line.
pub(crate) fn mini(g: &mut Grid, sc: &Scene) {
    let p = sc.p;
    let (w, h) = (g.w, g.h);
    g.rect(0, 0, w, h, p.glass);
    crate::parts::chip(g, p, sc.gl, 0, 0, sc.chip_phase());
    let (ch, col) = state_glyph(sc);
    g.put_ch(7, 0, ch, col, KEEP, 0);
    let tm = hms(sc.listen);
    let tw = width(&tm) as i32;
    if w >= 9 + tw + 3 {
        g.put(w - tw, 0, &tm, p.amber, KEEP, 0);
        g.put(9, 0, &cut_i(&sc.st.name, w - 9 - tw - 2), p.amber, KEEP, BOLD);
    } else {
        g.put(9, 0, &cut_i(&sc.st.name, w - 9), p.amber, KEEP, BOLD);
    }
    if h >= 2 {
        let track = sc.track_text();
        let s = track.clone().unwrap_or_else(|| "no track info".into());
        let fg = if track.is_some() { p.amber_mid } else { p.amber_dim };
        g.put(
            9,
            1,
            &marquee(&s, (w - 9).max(0) as usize, sc.m.track_t, 4.0, 2.0),
            fg,
            KEEP,
            0,
        );
    }
    if h >= 3 {
        lid_meter(g, p, 9, 2, w - 9, jewel(sc), &sc.lid_levels(), p.glass);
    }
}
