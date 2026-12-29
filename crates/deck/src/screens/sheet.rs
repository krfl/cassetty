//! The station sheet: a rating plate on the deck's face, the printed sticker
//! on the back panel of every real unit. It looks the same in both finishes.

use crate::color::Rgb;
use crate::grid::{BOLD, Grid, KEEP};
use crate::model::{SheetView, Track};
use crate::parts::body;
use crate::scene::{Scene, footer, now_strip};
use crate::screens::deck::deck_l;
use crate::text::{cut_i, fixed1, hms, thousands, width};

/// "2 days ago" and friends.
fn ago(secs: u64) -> String {
    let plural = |n: u64, unit: &str| format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" });
    match secs {
        0..60 => "just now".into(),
        60..3600 => plural(secs / 60, "minute"),
        3600..86400 => plural(secs / 3600, "hour"),
        _ => plural(secs / 86400, "day"),
    }
}

/// m:ss, for how long ago the title changed.
fn min_sec(s: f64) -> String {
    let s = s.max(0.0);
    format!("{}:{:02}", (s / 60.0).floor() as u64, (s % 60.0).floor() as u64)
}

fn khz(hz: u32) -> String {
    let k = hz as f64 / 1000.0;
    if k.fract() == 0.0 {
        format!("{}", k as u64)
    } else {
        format!("{k:.1}")
    }
}

/// One row on the plate: label, value and the key that acts on it, if any.
type Row = (&'static str, String, &'static str);

/// The plate's rows. What the stream itself has told us only shows for the
/// station on the deck; one picked in find hasn't been listened to yet.
fn rows(sc: &Scene, v: &SheetView) -> Vec<Row> {
    let st = v.station;
    let live = v.is_playing;
    let not_tuned = || "not tuned in".to_string();

    let now = match (live, sc.track_text()) {
        (false, _) => not_tuned(),
        (true, Some(t)) => match v.title_age_secs {
            Some(a) => format!("{t} · changed {} ago", min_sec(a)),
            None => t,
        },
        (true, None) => "no title from this stream".into(),
    };
    let icy = match (live, sc.f.track) {
        (false, _) => "not known until you listen".to_string(),
        (true, Track::Junk { raw }) => format!("junk, lamp amber · sends \"{raw}\" every time"),
        (true, Track::Title { .. }) => match v.icy_name {
            Some(n) => format!("real titles, lamp green · name \"{n}\""),
            None => "real titles, lamp green".into(),
        },
        (true, Track::NoTitles) => "no titles, lamp dark".into(),
    };
    let tags = if st.tags.is_empty() {
        "none".into()
    } else {
        st.tags.join(", ")
    };

    let mut fmt = vec![st.codec.label().to_string()];
    if st.bitrate_kbps > 0 {
        fmt.push(format!("{} kbps", st.bitrate_kbps));
    }
    if live {
        if let Some(hz) = v.sample_rate_hz {
            fmt.push(format!("{} kHz", khz(hz)));
        }
        fmt.push(format!("{}, as decoded", if sc.f.stereo { "stereo" } else { "mono" }));
    } else {
        fmt.push("from the directory".into());
    }
    fmt.retain(|s| !s.is_empty());

    let buffer = if live {
        let drops = match v.dropouts {
            0 => "no dropouts".to_string(),
            1 => "1 dropout".to_string(),
            n => format!("{n} dropouts"),
        };
        format!(
            "{} s held, aiming for {} s · {drops}",
            fixed1(sc.buf),
            fixed1(v.buffer_target_secs as f64)
        )
    } else {
        not_tuned()
    };
    let listening = if live {
        format!("{} on this station", hms(sc.listen))
    } else {
        not_tuned()
    };
    let (home, home_key) = if st.homepage.is_empty() {
        ("none listed".to_string(), "")
    } else {
        (st.homepage.clone(), "h  open")
    };
    let mut check = if st.last_check_ok {
        "OK".to_string()
    } else {
        "failed".to_string()
    };
    if let Some(a) = st.last_check_age_secs {
        check.push_str(", ");
        check.push_str(&ago(a));
    }
    let logo = if st.has_favicon {
        "has a favicon, not drawn here (most terminals can't show images)"
    } else {
        "none listed"
    };
    vec![
        ("NOW PLAYING", now, ""),
        ("ICY", icy, ""),
        ("TAGS", tags, ""),
        ("FORMAT", fmt.join(" · "), ""),
        ("BUFFER", buffer, ""),
        ("LISTENING", listening, ""),
        ("HOMEPAGE", home, home_key),
        ("STREAM", st.stream_url.clone(), "y  copy"),
        (
            "DIRECTORY",
            // a station we couldn't find in radio-browser has no numbers to show
            if st.votes == 0 && st.clicks == 0 {
                "not found in radio-browser".to_string()
            } else {
                format!(
                    "{} votes · {} plays in the last day",
                    thousands(st.votes),
                    thousands(st.clicks)
                )
            },
            "",
        ),
        ("LAST CHECK", check, ""),
        ("LOGO", logo.into(), ""),
    ]
}

fn place_line(v: &SheetView) -> String {
    let st = v.station;
    let parts: Vec<&str> = [st.place.as_str(), st.country.as_str(), st.language.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        "no place given".into()
    } else {
        parts.join(" · ")
    }
}

fn format_head(v: &SheetView) -> String {
    let st = v.station;
    let codec = st.codec.label();
    match (codec.is_empty(), st.bitrate_kbps) {
        (_, 0) => codec.to_string(),
        (true, k) => format!("{k} kbps"),
        (false, k) => format!("{codec} · {k} kbps"),
    }
}

struct Plate {
    plate: Rgb,
    ink: Rgb,
    dim: Rgb,
}

/// The plate with its shadow and the dark band across the top, the title
/// knocked out of it.
#[allow(clippy::too_many_arguments)]
fn plate_head(g: &mut Grid, sc: &Scene, pl: &Plate, x: i32, y: i32, w: i32, h: i32, close: &str, inset: i32) {
    g.rect(x, y, w, h, pl.plate);
    for c in 1..w {
        g.put(x + c, y + h, "▀", sc.p.shadow, KEEP, 0);
    }
    g.rect(x, y, w, 1, pl.ink);
    g.put(x + inset, y, "STATION INFORMATION", pl.plate, pl.ink, BOLD);
    g.put(
        x + w - inset - width(close) as i32,
        y,
        close,
        pl.plate.mix(pl.ink, 0.35),
        pl.ink,
        0,
    );
}

/// The sheet at 100 by 30.
pub(crate) fn sheet_l(g: &mut Grid, sc: &Scene, v: &SheetView) {
    deck_l(g, sc);
    now_strip(g, sc, 6, 2, 88, false);
    let (x, y, w, h) = (7, 4, 86, 20);
    let p = sc.p;
    let pl = Plate {
        plate: p.plate,
        ink: p.plate_ink,
        dim: p.plate_dim,
    };
    plate_head(g, sc, &pl, x, y, w, h, "i or esc closes", 2);
    let fmt = format_head(v);
    let fw = width(&fmt) as i32;
    g.put(
        x + 2,
        y + 2,
        &cut_i(&v.station.name, w - 8 - fw),
        pl.ink,
        pl.plate,
        BOLD,
    );
    g.put(x + w - 2 - fw, y + 2, &fmt, pl.ink, pl.plate, BOLD);
    g.put(x + 2, y + 3, &cut_i(&place_line(v), w - 4), pl.dim, pl.plate, 0);
    for (i, (k, val, a)) in rows(sc, v).iter().enumerate() {
        let yy = y + 5 + i as i32;
        g.put(x + 2, yy, k, pl.dim, pl.plate, 0);
        let room = if a.is_empty() { w - 17 } else { w - 26 };
        g.put(
            x + 15,
            yy,
            &cut_i(val, room),
            pl.ink,
            pl.plate,
            if i == 0 { BOLD } else { 0 },
        );
        if !a.is_empty() {
            g.put(x + w - 2 - width(a) as i32, yy, a, pl.ink, pl.plate, BOLD);
        }
    }
    g.put(
        x + 2,
        y + 16,
        &"─".repeat((w - 4) as usize),
        pl.plate.mix(pl.ink, 0.25),
        pl.plate,
        0,
    );
    g.put(
        x + 2,
        y + 17,
        "Station data from radio-browser.info, public domain. Streams, names and",
        pl.dim,
        pl.plate,
        0,
    );
    g.put(x + 2, y + 18, "homepages belong to the stations.", pl.dim, pl.plate, 0);
    g.put(x + 2, y + 19, " esc ", p.key_text, p.key, 0);
    g.put(x + 8, y + 19, "back to the deck", pl.dim, pl.plate, 0);
    let serial = "PD-1 · 2026";
    g.put(
        x + w - 2 - width(serial) as i32,
        y + 19,
        serial,
        pl.plate.mix(pl.ink, 0.45),
        pl.plate,
        0,
    );
    footer(g, sc, 28);
}

/// The sheet at 60 by 18: the same plate without the credits and the logo row.
pub(crate) fn sheet_s(g: &mut Grid, sc: &Scene, v: &SheetView) {
    let p = sc.p;
    body(g, p, sc.quant, 0, 0, 60, 17, false, true, false);
    now_strip(g, sc, 1, 0, 58, true);
    let (x, y, w, h) = (1, 2, 58, 13);
    let pl = Plate {
        plate: p.plate,
        ink: p.plate_ink,
        dim: p.plate_dim,
    };
    plate_head(g, sc, &pl, x, y, w, h, "esc closes", 1);
    let fmt = format_head(v);
    let fw = width(&fmt) as i32;
    g.put(
        x + 1,
        y + 1,
        &cut_i(&v.station.name, w - 4 - fw),
        pl.ink,
        pl.plate,
        BOLD,
    );
    g.put(x + w - 1 - fw, y + 1, &fmt, pl.ink, pl.plate, BOLD);
    g.put(x + 1, y + 2, &cut_i(&place_line(v), w - 2), pl.dim, pl.plate, 0);
    for (i, (k, val, a)) in rows(sc, v).iter().take(10).enumerate() {
        let yy = y + 3 + i as i32;
        g.put(x + 1, yy, k, pl.dim, pl.plate, 0);
        let room = if a.is_empty() { w - 14 } else { w - 22 };
        g.put(
            x + 13,
            yy,
            &cut_i(val, room),
            pl.ink,
            pl.plate,
            if i == 0 { BOLD } else { 0 },
        );
        if !a.is_empty() {
            g.put(x + w - 1 - width(a) as i32, yy, a, pl.ink, pl.plate, BOLD);
        }
    }
    footer(g, sc, 17);
}

/// The sheet in a mini pane: label and value lines, as many as fit.
pub(crate) fn sheet_mini(g: &mut Grid, sc: &Scene, v: &SheetView) {
    let p = sc.p;
    let w = g.w;
    g.rect(0, 0, w, g.h, p.plate);
    g.put(0, 0, &cut_i(&v.station.name, w), p.plate_ink, p.plate, BOLD);
    for (i, (k, val, _)) in rows(sc, v).iter().enumerate() {
        let y = 1 + i as i32;
        if y >= g.h {
            break;
        }
        let x = g.put(0, y, k, p.plate_dim, p.plate, 0);
        g.put(x + 1, y, &cut_i(val, w - x - 1), p.plate_ink, p.plate, 0);
    }
}
