//! Find swaps the deck's face for the search. The window and meters fold
//! away and a now playing strip keeps what's playing in view. On a wide
//! terminal the small layout opens beside the deck instead.

use crate::color::{Rgb, jround};
use crate::grid::{BOLD, Grid, ITALIC, KEEP, Paint};
use crate::model::{Band, FindRow, FindStatus, FindView, IcyTitles};
use crate::parts::{body, glass, keycap, silk};
use crate::scene::{Scene, footer, format_short, now_strip};
use crate::screens::deck::deck_l;
use crate::text::{clusters, cut, cut_i, pad_l, pad_r, thousands, width};

/// Station rows the large find shows at once.
pub(crate) const ROWS_L: usize = 14;
/// Station rows the small find shows at once, leaving a line for the note.
pub(crate) const ROWS_S: usize = 8;

/// The band keys. Returns the column after the last one.
fn bands(g: &mut Grid, sc: &Scene, x: i32, y: i32, cur: Band) -> i32 {
    let mut bx = x;
    for (b, label, w) in [
        (Band::Picks, "PICKS", 7),
        (Band::Name, "NAME", 6),
        (Band::Tag, "TAG", 5),
        (Band::Country, "COUNTRY", 9),
    ] {
        keycap(g, sc.p, bx, y, w, label, b == cur, true);
        bx += w + 1;
    }
    bx
}

/// First row to show: the app's scroll, moved just enough to keep the
/// selection on screen.
pub(crate) fn first_row(v: &FindView, vis: usize) -> usize {
    let len = v.rows.len();
    let mut s = v.scroll.min(len.saturating_sub(vis));
    if let Some(i) = v.selected.filter(|&i| i < len) {
        if i < s {
            s = i;
        } else if i >= s + vis {
            s = i + 1 - vis;
        }
    }
    s
}

fn cursor_on(sc: &Scene, v: &FindView) -> bool {
    v.editing && sc.slow_blink()
}

/// The typed query from `x`, scrolled so the cursor stays in `room` columns,
/// with a block cursor while editing. Scrolling and the cursor are both
/// measured in columns, so wide characters can't push the cursor out.
fn query_field(g: &mut Grid, sc: &Scene, v: &FindView, x: i32, y: i32, room: i32) {
    let p = sc.p;
    let pieces: Vec<(&str, usize)> = clusters(v.query).collect();
    // the cursor is given in characters; find the cluster it sits on
    let mut cur = pieces.len();
    let mut seen = 0;
    for (i, (piece, _)) in pieces.iter().enumerate() {
        if seen >= v.cursor {
            cur = i;
            break;
        }
        seen += piece.chars().count();
    }
    let room = room.max(1) as usize;
    // walk back from the cursor for as many columns as fit, cursor included
    let mut used = pieces.get(cur).map_or(1, |(_, w)| (*w).max(1));
    let mut start = cur;
    while start > 0 && used + pieces[start - 1].1 <= room {
        start -= 1;
        used += pieces[start].1;
    }
    let shown: String = pieces[start..].iter().map(|(piece, _)| *piece).collect();
    let shown = cut(&shown, room);
    g.put(x, y, &shown, p.amber, KEEP, BOLD);
    if cursor_on(sc, v) {
        let col: usize = pieces[start..cur].iter().map(|(_, w)| w).sum();
        let cx = x + col as i32;
        match pieces.get(cur) {
            Some((piece, _)) => {
                g.put(cx, y, piece, p.glass, p.amber, BOLD);
            }
            None => g.put_ch(cx, y, '█', p.amber, KEEP, 0),
        }
    } else if cur == pieces.len() {
        g.put(x + width(&shown) as i32, y, " ", p.amber, KEEP, 0);
    }
}

fn meta_line(v: &FindView) -> (String, bool) {
    match v.status {
        FindStatus::Loading => ("searching…".into(), false),
        FindStatus::Error(e) => (e.to_string(), true),
        FindStatus::Ready if v.band == Band::Picks && v.query.is_empty() => (
            format!("{} starter picks, chosen by us", v.total.max(v.rows.len())),
            false,
        ),
        FindStatus::Ready => {
            let field = match v.band {
                Band::Picks | Band::Name => format!("name contains \"{}\"", v.query),
                Band::Tag => format!("tagged \"{}\"", v.query),
                Band::Country => format!("country \"{}\"", v.query),
            };
            let n = v.total.max(v.rows.len());
            let noun = if n == 1 { "station" } else { "stations" };
            (format!("{field} · {} {noun}", thousands(n as u64)), false)
        }
    }
}

fn icy_mark(sc: &Scene, r: &FindRow, sel: bool) -> (char, Rgb) {
    let (p, gl) = (sc.p, sc.gl);
    let (ch, c) = match r.icy {
        IcyTitles::Yes => (gl.titles, p.green),
        IcyTitles::No => (gl.no_titles, p.amber_dim),
        IcyTitles::Unknown => (gl.unknown, p.amber_dim),
    };
    (ch, if sel { p.glass } else { c })
}

fn row_marker(sc: &Scene, r: &FindRow, sel: bool) -> &'static str {
    if r.playing {
        sc.gl.on_air
    } else if sel {
        sc.gl.selected
    } else {
        " "
    }
}

/// The last check column: OK, or failed and still listed.
fn check_mark(sc: &Scene, dead: bool, sel: bool) -> (char, Rgb) {
    let (p, gl) = (sc.p, sc.gl);
    let (ch, c) = if dead {
        (gl.failed, p.red)
    } else {
        (gl.check_ok, p.green)
    };
    (ch, if sel { p.glass } else { c })
}

/// Find at 100 by 30: search results or the starter picks.
pub(crate) fn find_l(g: &mut Grid, sc: &Scene, v: &FindView) {
    let p = sc.p;
    deck_l(g, sc);
    now_strip(g, sc, 6, 2, 88, false);
    let picks = v.band == Band::Picks;
    let bx = bands(g, sc, 6, 4, v.band);
    silk(g, p, bx + 1, 4, "tab", false);
    silk(g, p, 70, 4, "o SORT", false);
    glass(g, p, 77, 4, 17, 1);
    g.put(78, 4, &cut(v.sort, 15), p.amber, KEEP, BOLD);
    glass(g, p, 6, 6, 88, 19);
    g.put(7, 6, "SEEK", p.amber_dim, KEEP, 0);
    g.put(7, 7, &"─".repeat(86), p.amber_ghost, KEEP, 0);
    g.put(7, 23, &"─".repeat(86), p.amber_ghost, KEEP, 0);

    let (meta, err) = meta_line(v);
    let meta = cut(&meta, 50).into_owned();
    let mw = width(&meta) as i32;
    g.put(93 - mw, 6, &meta, if err { p.amber_mid } else { p.amber_dim }, KEEP, 0);
    if v.query.is_empty() {
        g.put(12, 6, if cursor_on(sc, v) { "█" } else { " " }, p.amber, KEEP, 0);
        if 14 + 36 < 93 - mw - 1 {
            g.put(14, 6, "type to search about 50,000 stations", p.amber_dim, KEEP, ITALIC);
        }
    } else {
        query_field(g, sc, v, 12, 6, 93 - mw - 2 - 12);
    }

    let h = |g: &mut Grid, x: i32, s: &str| {
        g.put(x, 8, s, p.amber_dim, KEEP, 0);
    };
    if picks {
        h(g, 9, "STATION");
        h(g, 37, "ABOUT");
        h(g, 77, "CC");
        h(g, 81, "FORMAT");
        h(g, 89, "ICY");
    } else {
        h(g, 9, "STATION");
        h(g, 37, "TAGS");
        h(g, 61, "CC");
        h(g, 65, "FORMAT");
        h(g, 74, "PLAYS, LAST DAY");
        h(g, 90, "OK");
    }

    let start = first_row(v, ROWS_L);
    let max_clicks = v.rows.iter().map(|r| r.station.clicks).max().unwrap_or(0).max(1);
    let shown = v.rows.len().saturating_sub(start).min(ROWS_L);
    for (k, r) in v.rows[start..start + shown].iter().enumerate() {
        let i = start + k;
        let y = 9 + k as i32;
        let sel = v.selected == Some(i);
        let st = r.station;
        let dead = !picks && !st.last_check_ok;
        let bg: Paint = if sel { p.amber.into() } else { KEEP };
        if sel {
            g.rect(7, y, 86, 1, p.amber);
        }
        let fg = if sel {
            p.glass
        } else if dead {
            p.amber_dim
        } else {
            p.amber_mid
        };
        let name_fg = if sel {
            p.glass
        } else if dead {
            p.amber_dim
        } else {
            p.amber
        };
        // the marker is bold only on the picks
        g.put(
            7,
            y,
            row_marker(sc, r, sel),
            if sel { p.glass } else { p.amber },
            bg,
            if picks { BOLD } else { 0 },
        );
        g.put(9, y, &pad_r(&st.name, 26), name_fg, bg, BOLD);
        let cc = if st.country.is_empty() {
            "  "
        } else {
            st.country.as_str()
        };
        if picks {
            g.put(37, y, &pad_r(r.note.unwrap_or(""), 38), fg, bg, 0);
            g.put(77, y, &cut(cc, 3), fg, bg, 0);
            g.put(81, y, &cut(&format_short(st), 8), fg, bg, 0);
            let (ch, c) = icy_mark(sc, r, sel);
            g.put_ch(90, y, ch, c, bg, 0);
        } else {
            g.put(37, y, &pad_r(&st.tags.join(", "), 22), fg, bg, 0);
            g.put(61, y, &cut(cc, 3), fg, bg, 0);
            g.put(65, y, &cut(&format_short(st), 8), fg, bg, 0);
            let lit = (jround(8.0 * (st.clicks as f64 / max_clicks as f64).sqrt()) as i32).max(1);
            for b in 0..8 {
                let on = b < lit;
                let c = match (sel, on) {
                    (true, true) => p.glass,
                    (true, false) => p.amber.mix(p.glass, 0.45),
                    (false, true) => p.amber_mid,
                    (false, false) => p.amber_ghost,
                };
                g.put(74 + b, y, if on { "━" } else { "─" }, c, bg, 0);
            }
            g.put(83, y, &pad_l(&thousands(st.clicks), 6), fg, bg, 0);
            let (ch, c) = check_mark(sc, dead, sel);
            g.put_ch(91, y, ch, c, bg, 0);
        }
    }
    if v.rows.is_empty() && v.status == FindStatus::Ready && !v.query.is_empty() {
        g.put(
            9,
            9,
            "nothing found, try another band or a shorter word",
            p.amber_dim,
            KEEP,
            0,
        );
    }

    if picks {
        g.put(7, 24, "▶ playing   ○ sends no track titles", p.amber_dim, KEEP, 0);
        let r = "enter plays it and goes back to the deck";
        g.put(93 - width(r) as i32, 24, r, p.amber_dim, KEEP, 0);
    } else {
        let total = v.total.max(v.rows.len());
        let range = if shown == 0 {
            format!("0 of {}", thousands(total as u64))
        } else {
            format!("{}-{} of {}", start + 1, start + shown, thousands(total as u64))
        };
        g.put(7, 24, &range, p.amber_dim, KEEP, 0);
        g.put(
            22,
            24,
            "× failed its last check. Still listed, still playable",
            p.amber_dim,
            KEEP,
            0,
        );
        if start + shown < total {
            g.put(84, 24, "PgDn more", p.amber_dim, KEEP, 0);
        }
    }
    footer(g, sc, 28);
}

/// Find at 60 by 18: no notes in the rows, the selected station's note on a
/// line under it.
pub(crate) fn find_s(g: &mut Grid, sc: &Scene, v: &FindView) {
    let p = sc.p;
    body(g, p, sc.quant, 0, 0, 60, 17, false, true, false);
    now_strip(g, sc, 1, 0, 58, true);
    bands(g, sc, 1, 2, v.band);
    silk(g, p, 33, 2, "tab", false);
    glass(g, p, 46, 2, 13, 1);
    g.put(48, 2, &cut(v.sort, 11), p.amber, KEEP, BOLD);
    silk(g, p, 44, 2, "o", false);
    glass(g, p, 1, 4, 58, 12);
    g.put(2, 4, "SEEK", p.amber_dim, KEEP, 0);
    if v.query.is_empty() {
        g.put(7, 4, if cursor_on(sc, v) { "█" } else { " " }, p.amber, KEEP, 0);
        let hint = match v.status {
            FindStatus::Loading => "searching…",
            FindStatus::Error(e) => e,
            FindStatus::Ready => "type to search about 50,000 stations",
        };
        g.put(9, 4, &cut(hint, 48), p.amber_dim, KEEP, ITALIC);
    } else {
        query_field(g, sc, v, 7, 4, 50);
    }
    g.put(2, 5, &"─".repeat(56), p.amber_ghost, KEEP, 0);

    let picks = v.band == Band::Picks;
    let start = first_row(v, ROWS_S);
    let mut y = 6;
    let mut last = start;
    for (k, r) in v.rows.iter().enumerate().skip(start) {
        if y > 14 {
            break;
        }
        let sel = v.selected == Some(k);
        let st = r.station;
        let dead = !picks && !st.last_check_ok;
        let bg: Paint = if sel { p.amber.into() } else { KEEP };
        if sel {
            g.rect(2, y, 56, 1, p.amber);
        }
        let fg = if sel {
            p.glass
        } else if dead {
            p.amber_dim
        } else {
            p.amber_mid
        };
        g.put(
            2,
            y,
            row_marker(sc, r, sel),
            if sel { p.glass } else { p.amber },
            bg,
            BOLD,
        );
        g.put(
            4,
            y,
            &pad_r(&st.name, 28),
            if sel {
                p.glass
            } else if dead {
                p.amber_dim
            } else {
                p.amber
            },
            bg,
            BOLD,
        );
        let cc = if st.country.is_empty() {
            "  "
        } else {
            st.country.as_str()
        };
        g.put(34, y, &cut(cc, 3), fg, bg, 0);
        g.put(38, y, &cut(&format_short(st), 12), fg, bg, 0);
        let (ch, c) = if picks {
            icy_mark(sc, r, sel)
        } else {
            check_mark(sc, dead, sel)
        };
        g.put_ch(56, y, ch, c, bg, 0);
        y += 1;
        last = k + 1;
        if sel && y <= 14 {
            let note = match r.note {
                Some(n) => n.to_string(),
                None => st.tags.join(", "),
            };
            g.put(4, y, &cut(&note, 52), p.amber_dim, KEEP, 0);
            y += 1;
        }
    }
    let total = v.total.max(v.rows.len());
    let left = if picks && v.query.is_empty() {
        format!("{total} starter picks")
    } else if v.rows.is_empty() {
        match v.status {
            FindStatus::Ready if !v.query.is_empty() => "nothing found".to_string(),
            _ => String::new(),
        }
    } else {
        format!("{}-{} of {}", start + 1, last, thousands(total as u64))
    };
    g.put(2, 15, &cut_i(&left, 44), p.amber_dim, KEEP, 0);
    if last < total {
        g.put(48, 15, "PgDn more", p.amber_dim, KEEP, 0);
    }
    footer(g, sc, 17);
}

/// Find squeezed into a mini pane: the field and as many rows as fit.
pub(crate) fn find_mini(g: &mut Grid, sc: &Scene, v: &FindView) {
    let p = sc.p;
    let w = g.w;
    g.rect(0, 0, w, g.h, p.glass);
    g.put(0, 0, "SEEK", p.amber_dim, KEEP, 0);
    if v.query.is_empty() {
        g.put(5, 0, if cursor_on(sc, v) { "█" } else { " " }, p.amber, KEEP, 0);
    } else {
        query_field(g, sc, v, 5, 0, w - 6);
    }
    let vis = (g.h - 1).max(0) as usize;
    let start = first_row(v, vis);
    for (k, r) in v.rows.iter().enumerate().skip(start).take(vis) {
        let y = 1 + (k - start) as i32;
        let sel = v.selected == Some(k);
        let bg: Paint = if sel { p.amber.into() } else { KEEP };
        if sel {
            g.rect(0, y, w, 1, p.amber);
        }
        g.put(
            0,
            y,
            row_marker(sc, r, sel),
            if sel { p.glass } else { p.amber },
            bg,
            BOLD,
        );
        g.put(
            2,
            y,
            &cut_i(&r.station.name, w - 2),
            if sel { p.glass } else { p.amber },
            bg,
            BOLD,
        );
    }
}
