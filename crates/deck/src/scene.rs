//! One frame's worth of everything the screens draw from: the app's frame,
//! the motion state and the look, plus the panels several screens share.

use std::cell::RefCell;

use crate::color::{BLACK, Palette, Rgb, SILVER};
use crate::font::{big_cols, big_fit, big_scroll, big_text, needs_fallback};
use crate::glyphs::{self, Glyphs};
use crate::grid::{BOLD, Col, Grid, KEEP};
use crate::model::{BufferLamp, ColorDepth, Finish, Frame, IcyLamp, LinkLamp, PlayState, Station, Track};
use crate::motion::{Motion, St};
use crate::parts::{self, LidLevels, bar, chip, glass, keycap, keycap_tall, lamp, seg, silk};
use crate::speaker::SpeakerCache;
use crate::text::{buffer_secs, center, cut, cut_i, fixed1, hms, marquee, pad_l, pad_r, width};
use crate::window::{Geom, WindowCache};

pub(crate) struct Scene<'a> {
    pub f: &'a Frame<'a>,
    pub st: &'a Station,
    pub p: &'static Palette,
    pub gl: &'static Glyphs,
    pub quant: bool,
    /// Clock for blink phases.
    pub t: f64,
    pub state: St,
    /// The deck is rewinding after a station change.
    pub ff: bool,
    pub buf: f64,
    pub listen: f64,
    pub m: &'a Motion,
    pub window: &'a RefCell<WindowCache>,
    pub speakers: &'a RefCell<SpeakerCache>,
}

pub(crate) fn palette(f: Finish) -> &'static Palette {
    match f {
        Finish::Black => &BLACK,
        Finish::Silver => &SILVER,
    }
}

impl<'a> Scene<'a> {
    pub fn new(
        f: &'a Frame<'a>,
        m: &'a Motion,
        window: &'a RefCell<WindowCache>,
        speakers: &'a RefCell<SpeakerCache>,
    ) -> Scene<'a> {
        let ff = m.rewinding();
        // before the first update, draw what the app says rather than zeros
        let (buf, listen) = if m.primed {
            (m.buf, m.listen)
        } else {
            ((f.buffer_secs as f64).max(0.0), f.listened_secs.max(0.0))
        };
        Scene {
            f,
            st: f.station,
            p: palette(f.look.finish),
            gl: glyphs::for_unicode(f.look.unicode),
            quant: f.look.depth == ColorDepth::Ansi256,
            t: f.clock,
            state: St::of(&f.play),
            ff,
            buf,
            listen,
            m,
            window,
            speakers,
        }
    }

    /// Audio is moving: playing and not winding.
    pub fn active(&self) -> bool {
        self.state == St::Play && !self.ff
    }

    /// 2 Hz lamp blink.
    pub fn lamp_blink(&self) -> bool {
        (self.t * 4.0).floor() as i64 % 2 == 0
    }

    /// 1 Hz blink for the track line and the PLAY key while buffering.
    pub fn slow_blink(&self) -> bool {
        (self.t * 2.0).floor() as i64 % 2 == 0
    }

    pub fn chip_phase(&self) -> usize {
        if self.ff {
            (self.t * 16.0).floor() as i64 as usize % 4
        } else if self.active() {
            (self.t * 4.0).floor() as i64 as usize % 4
        } else {
            0
        }
    }

    /// The title as one string, if the stream sent a real one.
    pub fn track_text(&self) -> Option<String> {
        match self.f.track {
            Track::Title { artist: Some(a), title } if !a.is_empty() => Some(format!("{a} - {title}")),
            Track::Title { title, .. } => Some(title.to_string()),
            _ => None,
        }
    }

    pub fn junk(&self) -> Option<&'a str> {
        match self.f.track {
            Track::Junk { raw } => Some(raw),
            _ => None,
        }
    }

    pub fn window_pixels<R>(&self, geom: &Geom, draw: impl FnOnce(&crate::window::Pixels) -> R) -> R {
        let mut cache = self.window.borrow_mut();
        draw(cache.get(geom, self.m.pack_q, self.m.rot_q, self.quant, self.p))
    }

    pub fn speaker_pixels<R>(&self, draw: impl FnOnce(&[[Rgb; 2]]) -> R) -> R {
        let mut cache = self.speakers.borrow_mut();
        draw(cache.get(self.m.cone_q, self.quant, self.p))
    }

    /// The meter lamps are on while audio is coming in, buffering included,
    /// and go out when it's paused, stopped, failed or the link is lost.
    /// They're an indicator, so nothing else switches them.
    pub fn meters_lit(&self) -> bool {
        matches!(self.state, St::Play | St::Buffer)
    }

    /// Needle positions and PEAK lamps. Dark meters show no PEAK.
    pub fn needles(&self) -> ([f64; 2], [bool; 2]) {
        let lit = self.meters_lit();
        let peak = |ch: usize| lit && self.m.peak_lamp[ch] > 0.0;
        (self.m.needle, [peak(0), peak(1)])
    }

    pub fn lid_levels(&self) -> LidLevels {
        let rest = !self.active() && self.m.needle[0] < 0.02 && self.m.needle[1] < 0.02;
        LidLevels {
            needle: self.m.needle,
            peak: self.m.lid_peak,
            show: !rest,
        }
    }

    pub fn name_fg(&self) -> Rgb {
        if matches!(self.state, St::Lost | St::Stop | St::Failed) {
            self.p.amber_mid
        } else {
            self.p.amber
        }
    }
}

/// The four lamps along the top. The app decides ICY, LINK and BUFFER; the
/// deck only adds the blink and darkens them between stations.
pub(crate) fn lamp_set(sc: &Scene, short: bool) -> [(&'static str, bool, Rgb); 4] {
    let p = sc.p;
    let blink = sc.lamp_blink();
    let l = sc.f.lamps;
    let playing = sc.active();
    [
        (if short { "ST" } else { "STEREO" }, playing && sc.f.stereo, p.green),
        (
            "ICY",
            playing && l.icy != IcyLamp::Off,
            if l.icy == IcyLamp::Amber { p.amber } else { p.green },
        ),
        (
            "LINK",
            match l.link {
                LinkLamp::On => !sc.ff,
                LinkLamp::BlinkRed => blink,
                LinkLamp::Off => false,
            },
            if l.link == LinkLamp::BlinkRed { p.red } else { p.green },
        ),
        (
            if short { "BUF" } else { "BUFFER" },
            match l.buffer {
                BufferLamp::Blink => blink,
                BufferLamp::Steady => true,
                BufferLamp::Off => false,
            },
            p.amber,
        ),
    ]
}

pub(crate) struct TrackLine {
    pub s: String,
    pub c: Rgb,
    pub bold: bool,
    /// Byte length of the artist when it should be drawn in bold.
    pub artist: Option<usize>,
}

/// What the track line says, by state. Plain words when there's no title.
pub(crate) fn track_info(sc: &Scene) -> TrackLine {
    let p = sc.p;
    let plain = |s: String, c: Rgb| TrackLine {
        s,
        c,
        bold: false,
        artist: None,
    };
    let blink = sc.slow_blink();
    let name = &sc.st.name;
    if sc.ff {
        let pos = match &sc.f.list {
            Some(l) => format!(", {} of {}", l.position, l.total),
            None => String::new(),
        };
        return plain(format!("REWINDING · connecting to {name}{pos}"), p.amber_mid);
    }
    if sc.f.stalled && sc.state == St::Play {
        return TrackLine {
            s: format!("NETWORK STALLED · playing from the buffer, {} s left", fixed1(sc.buf)),
            c: if blink { p.amber } else { p.amber_mid },
            bold: true,
            artist: None,
        };
    }
    match sc.f.play {
        PlayState::Buffering {
            held_secs,
            preroll_secs,
        } => {
            let held = held_secs.max(0.0) as f64;
            let pre = (preroll_secs as f64).max(0.1);
            let pct = ((held / pre * 100.0).floor() as i64).clamp(0, 99);
            return plain(
                format!(
                    "BUFFERING {pct}% · {} of {} s before it plays",
                    fixed1(held),
                    fixed1(pre)
                ),
                p.amber,
            );
        }
        PlayState::Lost {
            retry_in_secs,
            attempt,
            max_attempts,
        } => {
            let secs = (retry_in_secs as f64).ceil().max(1.0) as i64;
            return TrackLine {
                s: format!("LINK LOST · retrying in {secs} s · try {attempt} of {max_attempts}"),
                c: if blink { p.amber } else { p.amber_mid },
                bold: true,
                artist: None,
            };
        }
        PlayState::Failed { reason } => {
            let s = if reason.is_empty() {
                "GAVE UP · space tries again".to_string()
            } else {
                format!("GAVE UP · {reason} · space tries again")
            };
            return TrackLine {
                s,
                c: p.amber_mid,
                bold: true,
                artist: None,
            };
        }
        PlayState::Stopped => return plain(format!("STOPPED · space plays {name} again"), p.amber_mid),
        // say so whatever the station sends, since the meters are dark too
        PlayState::Paused => {
            let s = match sc.track_text() {
                Some(track) if sc.junk().is_none() => format!("PAUSED · {track}"),
                _ => "PAUSED · space plays".to_string(),
            };
            return TrackLine {
                s,
                c: p.amber_mid,
                bold: true,
                artist: None,
            };
        }
        _ => {}
    }
    if sc.junk().is_some() {
        return plain("no track info".into(), p.amber_dim);
    }
    let Some(track) = sc.track_text() else {
        return plain("no track info, this stream doesn't send titles".into(), p.amber_dim);
    };
    let artist = match sc.f.track {
        Track::Title { artist: Some(a), .. } if !a.is_empty() => Some(a.len()),
        _ => None,
    };
    TrackLine {
        s: track,
        c: p.amber,
        bold: false,
        artist,
    }
}

/// The track line, with the artist in bold when it has an "Artist - Title"
/// shape and fits, or scrolling when it doesn't fit.
pub(crate) fn track_row(g: &mut Grid, sc: &Scene, x: i32, y: i32, w: i32, with_name: bool) {
    let p = sc.p;
    let mut px = x;
    if with_name {
        px = g.put(x, y, &cut(&sc.st.name, 30), p.amber, KEEP, BOLD);
        px = g.put(px, y, " · ", p.amber_dim, KEEP, 0);
    }
    let avail = x + w - px;
    let tl = track_info(sc);
    match tl.artist {
        Some(k) if width(&tl.s) as i32 <= avail => {
            let q = g.put(px, y, &tl.s[..k], tl.c, KEEP, BOLD);
            let q = g.put(q, y, " - ", p.amber_mid, KEEP, 0);
            g.put(q, y, &pad_r(&tl.s[k + 3..], (x + w - q).max(0) as usize), tl.c, KEEP, 0);
        }
        _ => {
            let s = marquee(&tl.s, avail.max(0) as usize, sc.m.track_t, 4.0, 2.0);
            g.put(px, y, &s, tl.c, KEEP, if tl.bold { BOLD } else { 0 });
        }
    }
}

fn short_home(home: &str) -> &str {
    let s = home
        .strip_prefix("https://")
        .or_else(|| home.strip_prefix("http://"))
        .unwrap_or(home);
    if s.len() < home.len() {
        s.strip_prefix("www.").unwrap_or(s)
    } else {
        s
    }
}

/// The line under the track: tags and homepage, or what went wrong.
pub(crate) fn info_row(g: &mut Grid, sc: &Scene, x: i32, y: i32, w: i32, with_home: bool) {
    let p = sc.p;
    if matches!(sc.state, St::Lost | St::Failed) {
        let mut s = if sc.listen < 1.0 {
            "nothing played from this stream yet".to_string()
        } else {
            format!("last audio at {}", hms(sc.listen))
        };
        if let Some(t) = sc.track_text().filter(|t| !t.is_empty()) {
            s.push_str(" · ");
            s.push_str(&t);
        }
        g.put(x, y, &cut_i(&s, w), p.amber_dim, KEEP, 0);
        return;
    }
    if let Some(j) = sc.junk() {
        let s = format!("the stream sends \"{j}\" as its title, so it is hidden");
        g.put(x, y, &cut_i(&s, w), p.amber_dim, KEEP, 0);
        return;
    }
    let home = if with_home {
        cut_i(short_home(&sc.st.homepage), w / 2).into_owned()
    } else {
        String::new()
    };
    let room = w - if home.is_empty() { 0 } else { width(&home) as i32 + 3 };
    let tags = sc.st.tags.join(" · ");
    g.put(x, y, &cut_i(&tags, room), p.amber_dim, KEEP, 0);
    if !home.is_empty() {
        g.put(x + w - width(&home) as i32, y, &home, p.amber_mid, KEEP, 0);
    }
}

pub(crate) fn origin(st: &Station) -> String {
    if !st.country.is_empty() {
        if st.language.is_empty() {
            st.country.clone()
        } else {
            format!("{} · {}", st.country, st.language)
        }
    } else if !st.language.is_empty() {
        st.language.clone()
    } else {
        "unknown".into()
    }
}

/// "AAC 160 kbps", leaving out whatever isn't known.
pub(crate) fn format_line(st: &Station, sep: &str) -> String {
    let codec = st.codec.label();
    match (codec.is_empty(), st.bitrate_kbps) {
        (false, 0) => codec.to_string(),
        (true, 0) => "unknown format".into(),
        (true, k) => format!("{k} kbps"),
        (false, k) => format!("{codec}{sep}{k} kbps"),
    }
}

/// Codec and bitrate as short as they go, for rows: "AAC 160".
pub(crate) fn format_short(st: &Station) -> String {
    let codec = st.codec.label();
    match st.bitrate_kbps {
        0 => codec.to_string(),
        k if codec.is_empty() => k.to_string(),
        k => format!("{codec} {k}"),
    }
}

pub(crate) fn buffer_colour(sc: &Scene) -> Rgb {
    if sc.state == St::Play && sc.buf < 2.0 {
        sc.p.red
    } else {
        sc.p.amber
    }
}

/// Format, buffer and origin beside the name.
pub(crate) fn readouts(g: &mut Grid, sc: &Scene, x: i32, y: i32, compact: bool) {
    let p = sc.p;
    let buf_f = (sc.buf / 8.0).clamp(0.0, 1.0);
    let bt = pad_l(&buffer_secs(sc.buf), 5);
    let fmt = format_line(sc.st, " ");
    if !compact {
        g.put(x, y, "FORMAT", p.amber_dim, KEEP, 0);
        g.put(x + 8, y, &cut(&fmt, 17), p.amber, KEEP, 0);
        g.put(x, y + 1, "BUFFER", p.amber_dim, KEEP, 0);
        bar(g, x + 8, y + 1, 10, buf_f, buffer_colour(sc), p.amber_ghost);
        g.put(x + 19, y + 1, &bt, p.amber_mid, KEEP, 0);
        g.put(x, y + 2, "ORIGIN", p.amber_dim, KEEP, 0);
        g.put(x + 8, y + 2, &cut(&origin(sc.st), 17), p.amber, KEEP, 0);
    } else {
        g.put(x, y, &cut(&fmt, 21), p.amber, KEEP, 0);
        g.put(x, y + 1, "BUF", p.amber_dim, KEEP, 0);
        bar(g, x + 4, y + 1, 10, buf_f, buffer_colour(sc), p.amber_ghost);
        g.put(x + 15, y + 1, &bt, p.amber_mid, KEEP, 0);
        g.put(x, y + 2, &cut(&origin(sc.st), 21), p.amber_mid, KEEP, 0);
    }
}

/// The station name on the dot-matrix display, scrolling a character at a
/// time when it doesn't fit. A name the font can't spell gets a bold line,
/// and so does every name when the look is ASCII.
pub(crate) fn name_display(g: &mut Grid, sc: &Scene, x: i32, y: i32, w: i32, fg: Rgb) {
    let vw = big_fit(w);
    let name = &sc.st.name;
    if !sc.f.look.unicode || needs_fallback(name) {
        let s = marquee(name, vw.max(0) as usize, sc.m.name_t, 4.0, 2.0);
        g.put(x, y + 1, &s, fg, KEEP, BOLD);
        return;
    }
    let cols = big_cols(name);
    let ghost = if sc.quant { sc.p.glass } else { sc.p.vfd_ghost };
    let off = big_scroll(cols.len(), vw, sc.m.name_t);
    big_text(g, x, y, vw, &cols, Col::C(fg), Col::C(ghost), Col::C(sc.p.glass), off);
}

/// The amber display: name, readouts, track and info lines.
#[allow(clippy::too_many_arguments)]
pub(crate) fn vfd(g: &mut Grid, sc: &Scene, x: i32, y: i32, w: i32, name_w: i32, ro_x: i32, compact: bool) {
    glass(g, sc.p, x, y, w, 5);
    let nx = x + 2;
    let tw = w - 4;
    name_display(g, sc, nx, y, name_w, sc.name_fg());
    readouts(g, sc, ro_x, y, compact);
    track_row(g, sc, nx, y + 3, tw, false);
    info_row(g, sc, nx, y + 4, tw, true);
}

/// The five transport keys. PLAY, PAUSE or STOP is latched; rewind lights
/// while the tape winds.
#[allow(clippy::too_many_arguments)]
pub(crate) fn transport(g: &mut Grid, sc: &Scene, x: i32, y: i32, kw: i32, gap: i32, labels: bool) {
    for (i, (legend, key, lit)) in transport_keys(sc).iter().enumerate() {
        let kx = x + i as i32 * (kw + gap);
        keycap(g, sc.p, kx, y, kw, legend, *lit, true);
        if labels {
            g.put(kx, y + 2, &center(key, kw.max(0) as usize), sc.p.silk_dim, KEEP, 0);
        }
    }
}

/// The transport keys at the height of the counter, for the decks with room:
/// a key and a half tall with the lip under it and the key names below.
pub(crate) fn transport_tall(g: &mut Grid, sc: &Scene, x: i32, y: i32, kw: i32, gap: i32) {
    for (i, (legend, key, lit)) in transport_keys(sc).iter().enumerate() {
        let kx = x + i as i32 * (kw + gap);
        keycap_tall(g, sc.p, kx, y, kw, legend, *lit);
        g.put(kx, y + 3, &center(key, kw.max(0) as usize), sc.p.silk_dim, KEEP, 0);
    }
}

/// Legend, key name and whether it's latched, for each transport key.
fn transport_keys(sc: &Scene) -> [(&'static str, &'static str, bool); 5] {
    let blink = sc.slow_blink();
    let s = sc.state;
    let gl = sc.gl;
    [
        (gl.rewind, "p", sc.ff),
        (
            gl.play,
            "spc",
            (s == St::Play && !sc.ff) || (s == St::Buffer && !sc.ff && blink),
        ),
        (gl.pause, "spc", s == St::Pause),
        (gl.stop, "s", matches!(s, St::Stop | St::Failed)),
        (gl.forward, "n", false),
    ]
}

pub(crate) fn volume_text(sc: &Scene) -> (String, Rgb) {
    if sc.f.muted {
        ("MUTE".into(), sc.p.red)
    } else {
        let v = sc.f.volume_db.clamp(-60.0, 0.0).round() as i32;
        (format!("{v} dB"), sc.p.amber)
    }
}

pub(crate) fn volume(g: &mut Grid, sc: &Scene, x: i32, y: i32) {
    silk(g, sc.p, x, y, "VOLUME", false);
    glass(g, sc.p, x, y + 1, 7, 1);
    let (s, c) = volume_text(sc);
    g.put(x, y + 1, &center(&s, 7), c, KEEP, BOLD);
    lamp(g, sc.p, sc.gl, x, y + 2, "MUTE", sc.f.muted, sc.p.red);
}

pub(crate) fn knob_value(sc: &Scene) -> f64 {
    (sc.f.volume_db.clamp(-60.0, 0.0) as f64 + 60.0) / 60.0
}

/// The glyph between the lid meter's two halves.
pub(crate) fn jewel(sc: &Scene) -> (char, Rgb) {
    let (p, gl) = (sc.p, sc.gl);
    if sc.ff {
        return (gl.winding, p.amber);
    }
    match sc.state {
        St::Lost | St::Failed => (gl.lost, p.red),
        St::Stop => (gl.stopped, p.amber_mid),
        St::Pause => (gl.paused, p.amber),
        St::Buffer => (gl.waiting, p.amber_mid),
        St::Play => (gl.playing, p.amber),
    }
}

/// The state glyph beside the chip.
pub(crate) fn state_glyph(sc: &Scene) -> (char, Rgb) {
    let (p, gl) = (sc.p, sc.gl);
    if sc.ff {
        return (gl.winding, p.amber);
    }
    match sc.state {
        St::Play => (gl.playing, p.amber),
        St::Pause => (gl.paused, p.amber),
        St::Stop => (gl.stopped, p.silk_dim),
        St::Buffer => (gl.waiting, p.amber),
        St::Lost | St::Failed => (gl.lost, p.red),
    }
}

/// The now playing strip that replaces the silkscreen row in find and on the
/// sheet: a turning chip, the name, the track and a small level meter.
pub(crate) fn now_strip(g: &mut Grid, sc: &Scene, x: i32, y: i32, w: i32, compact: bool) {
    let p = sc.p;
    chip(g, p, sc.gl, x, y, sc.chip_phase());
    let (ch, col) = state_glyph(sc);
    g.put_ch(x + 7, y, ch, col, KEEP, 0);
    let (nb, rw) = if compact { (5, 15) } else { (8, 21) };
    let rx = x + w - rw;
    let name_room = if compact { rx - x - 11 } else { 28 };
    let nx = g.put(x + 9, y, &cut_i(&sc.st.name, name_room), p.silk, KEEP, BOLD);
    let avail = rx - 2 - (nx + 2);
    if avail > 6 {
        let t = sc.track_text().unwrap_or_else(|| "no track info".into());
        g.put(nx + 2, y, &cut_i(&t, avail), p.silk_dim, KEEP, 0);
    }
    g.put(rx, y, "L", p.silk_dim, KEEP, 0);
    bar(g, rx + 2, y, nb, seg(sc.m.needle[0]), p.amber, p.lamp_off);
    g.put(rx + nb + 3, y, "R", p.silk_dim, KEEP, 0);
    bar(g, rx + nb + 5, y, nb, seg(sc.m.needle[1]), p.amber, p.lamp_off);
}

/// The footer for any screen: the message if there is one, else the hints.
pub(crate) fn footer(g: &mut Grid, sc: &Scene, y: i32) {
    parts::footer(g, y, sc.f.message, sc.f.hints);
}
