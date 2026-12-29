//! The keys overlay, laid over the dimmed deck, which keeps running under it.

use crate::grid::{BOLD, Grid, KEEP};
use crate::parts::{fascia, glass};
use crate::scene::Scene;
use crate::text::{cut_i, pad_r};

const PLAYING: [(&str, &str); 7] = [
    ("space", "play or pause"),
    ("s", "stop"),
    ("n", "next station"),
    ("p", "previous station"),
    ("+ -", "volume"),
    ("m", "mute"),
    ("r", "retry a lost link"),
];
const FINDING: [(&str, &str); 7] = [
    ("/", "find stations"),
    ("tab", "change band"),
    ("↑ ↓", "move"),
    ("enter", "play"),
    ("o", "sort"),
    ("i", "station sheet"),
    ("esc", "back to the deck"),
];
const DISPLAY: [(&str, &str); 3] = [("F", "black or silver"), ("?", "this list"), ("q", "quit")];
const SHEET: [(&str, &str); 3] = [
    ("h", "open the homepage"),
    ("y", "copy the stream url"),
    ("enter", "play this station"),
];

/// How much the deck darkens under the overlay.
pub(crate) const DIM: f64 = 0.62;

fn frame_box(g: &mut Grid, sc: &Scene, bx: i32, by: i32, bw: i32, bh: i32, close: &str) {
    let p = sc.p;
    fascia(g, p, sc.quant, bx, by, bw, bh);
    let rule = "─".repeat((bw - 2).max(0) as usize);
    g.put(bx, by, &format!("╭{rule}╮"), p.edge, KEEP, 0);
    for r in 1..bh - 1 {
        g.put(bx, by + r, "│", p.edge, KEEP, 0);
        g.put(bx + bw - 1, by + r, "│", p.edge, KEEP, 0);
    }
    g.put(bx, by + bh - 1, &format!("╰{rule}╯"), p.edge, KEEP, 0);
    g.put(bx + 2, by, " KEYS ", p.silk, KEEP, BOLD);
    g.put(
        bx + bw - 2 - close.chars().count() as i32,
        by,
        close,
        p.silk_dim,
        KEEP,
        0,
    );
}

fn column(g: &mut Grid, sc: &Scene, x: i32, y: i32, title: &str, items: &[(&str, &str)]) {
    let p = sc.p;
    if !title.is_empty() {
        g.put(x, y, title, p.silk_dim, KEEP, BOLD);
    }
    for (i, (k, l)) in items.iter().enumerate() {
        let yy = y + 1 + i as i32;
        g.put(x, yy, &pad_r(&format!(" {k} "), 7), p.key_text, p.key, BOLD);
        g.put(x + 8, yy, l, p.silk, KEEP, 0);
    }
}

/// The strip saying what the transport keys step through right now.
fn step_strip(g: &mut Grid, sc: &Scene, x: i32, y: i32, w: i32) {
    let p = sc.p;
    glass(g, p, x, y, w, 1);
    g.put(
        x + 1,
        y,
        &format!("{} {}", sc.gl.rewind, sc.gl.forward),
        p.amber,
        KEEP,
        BOLD,
    );
    let s = match &sc.f.list {
        Some(l) => format!("step through {}, now {} of {}", l.name, l.position, l.total),
        None => "nothing to step through yet".to_string(),
    };
    g.put(x + 8, y, &cut_i(&s, w - 9), p.amber_mid, KEEP, 0);
}

/// The full overlay, 66 by 23, with its top left corner at `(bx, by)`.
pub(crate) fn keys_box(g: &mut Grid, sc: &Scene, bx: i32, by: i32) {
    let (bw, bh) = (66, 23);
    frame_box(g, sc, bx, by, bw, bh, " ? or esc closes ");
    column(g, sc, bx + 3, by + 2, "PLAYING", &PLAYING);
    column(g, sc, bx + 34, by + 2, "FINDING", &FINDING);
    column(g, sc, bx + 3, by + 11, "DISPLAY", &DISPLAY);
    column(g, sc, bx + 34, by + 11, "STATION SHEET", &SHEET);
    step_strip(g, sc, bx + 3, by + 18, bw - 6);
    g.put(
        bx + 3,
        by + 20,
        "Settings live in ~/.config/cassetty/config.toml",
        sc.p.silk_dim,
        KEEP,
        0,
    );
}

/// A compact overlay for the 60 by 18 pane: the sheet keys go and the
/// display keys share two rows.
pub(crate) fn keys_box_s(g: &mut Grid, sc: &Scene) {
    let (bx, by, bw, bh) = (1, 0, 58, 17);
    frame_box(g, sc, bx, by, bw, bh, " esc closes ");
    column(g, sc, bx + 2, by + 1, "PLAYING", &PLAYING);
    column(g, sc, bx + 30, by + 1, "FINDING", &FINDING);
    g.put(bx + 2, by + 10, "DISPLAY", sc.p.silk_dim, KEEP, BOLD);
    column(g, sc, bx + 2, by + 10, "", &DISPLAY[..2]);
    column(g, sc, bx + 30, by + 10, "", &DISPLAY[2..]);
    step_strip(g, sc, bx + 2, by + 14, bw - 4);
}

/// The keys as plain lines, for the mini pane.
pub(crate) fn keys_mini(g: &mut Grid, sc: &Scene) {
    let p = sc.p;
    g.rect(0, 0, g.w, g.h, p.glass);
    let mut x = 0;
    let mut y = 0;
    for (k, l) in PLAYING.iter().chain(&FINDING).chain(&DISPLAY) {
        let w = (k.chars().count() + l.chars().count() + 3) as i32;
        if x > 0 && x + w > g.w {
            x = 0;
            y += 1;
        }
        if y >= g.h {
            break;
        }
        x = g.put(x, y, k, p.amber, KEEP, BOLD);
        x = g.put(x + 1, y, l, p.amber_mid, KEEP, 0) + 2;
    }
}
