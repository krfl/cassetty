//! Tests against the design page, the HTML mockup the deck was built from.
//! The page isn't kept in this repository. The goldens in `tests/golden` are
//! its engine rendered in Node at fixed times with motion frozen; each
//! test rebuilds the same moment as a Frame plus motion state and compares
//! every cell: character, both colours and attributes.

mod fixtures;
mod golden;
mod perf;
mod sizes;
mod snapshots;

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use crate::grid::{Col, Grid, Quantizer};
use crate::model::*;
use crate::motion::Motion;
use crate::scene::Scene;
use crate::speaker::SpeakerCache;
use crate::window::WindowCache;
use std::cell::RefCell;

/// A station as the page lists it.
pub(super) struct Pick {
    pub name: &'static str,
    pub note: &'static str,
    pub tags: &'static [&'static str],
    pub cc: &'static str,
    pub place: &'static str,
    pub lang: &'static str,
    pub codec: Codec,
    pub kbps: u32,
    pub khz: &'static str,
    pub votes: u64,
    pub clicks: u64,
    pub home: &'static str,
    pub url: &'static str,
    pub track: &'static str,
}

impl Pick {
    pub fn station(&self) -> Station {
        Station {
            name: self.name.into(),
            place: self.place.into(),
            country: self.cc.into(),
            language: self.lang.into(),
            codec: self.codec,
            bitrate_kbps: self.kbps,
            tags: self.tags.iter().map(|s| s.to_string()).collect(),
            homepage: self.home.into(),
            stream_url: self.url.into(),
            votes: self.votes,
            clicks: self.clicks,
            last_check_ok: true,
            last_check_age_secs: Some(2 * 86400),
            has_favicon: true,
        }
    }

    pub fn sample_rate(&self) -> u32 {
        (self.khz.parse::<f64>().unwrap_or(44.1) * 1000.0).round() as u32
    }
}

pub(super) fn pick(name: &str) -> &'static Pick {
    fixtures::PICKS
        .iter()
        .chain(std::iter::once(&fixtures::CAPRICE))
        .find(|p| p.name == name)
        .unwrap_or_else(|| panic!("no station {name}"))
}

/// The search results in the page's find mockup.
pub(super) fn jazz() -> Vec<Station> {
    fixtures::JAZZ
        .iter()
        .map(|&(name, tags, cc, codec, kbps, clicks, ok)| Station {
            name: name.into(),
            tags: tags.split(", ").map(String::from).collect(),
            country: cc.into(),
            codec,
            bitrate_kbps: kbps,
            clicks,
            last_check_ok: ok,
            ..Default::default()
        })
        .collect()
}

/// One golden: the page's grid plus the model values it was drawn from.
pub(super) struct Golden {
    pub name: String,
    pub p: HashMap<String, String>,
    pub before: HashMap<String, String>,
    pub w: u16,
    pub h: u16,
    pub chars: Vec<Vec<char>>,
    pub colors: Vec<Vec<String>>,
}

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("golden")
}

fn parse_params(s: &str) -> HashMap<String, String> {
    s.lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

impl Golden {
    pub fn load(name: &str) -> Golden {
        let dir = golden_dir();
        let read = |ext: &str| fs::read_to_string(dir.join(format!("{name}.{ext}"))).unwrap_or_default();
        let p = parse_params(&read("params"));
        let before = parse_params(&read("before"));
        let chars = read("txt").lines().map(|l| l.chars().collect()).collect();
        let colors = read("colors")
            .lines()
            .map(|l| l.split(' ').map(String::from).collect())
            .collect();
        let w = p["w"].parse().unwrap();
        let h = p["h"].parse().unwrap();
        Golden {
            name: name.into(),
            p,
            before,
            w,
            h,
            chars,
            colors,
        }
    }

    pub fn s(&self, k: &str) -> &str {
        self.p.get(k).map(String::as_str).unwrap_or("")
    }

    pub fn f(&self, k: &str) -> f64 {
        self.s(k).parse().unwrap_or(0.0)
    }

    pub fn v(&self, k: &str) -> Vec<f64> {
        vec_of(self.s(k))
    }

    pub fn quant(&self) -> bool {
        self.s("quant") == "1"
    }

    pub fn finish(&self) -> Finish {
        if self.s("finish") == "silver" {
            Finish::Silver
        } else {
            Finish::Black
        }
    }
}

pub(super) fn vec_of(s: &str) -> Vec<f64> {
    s.split(',')
        .filter(|x| !x.is_empty())
        .map(|x| x.parse().unwrap())
        .collect()
}

/// The owned data a frame borrows from.
pub(super) struct Setup {
    pub station: Station,
    pub list_name: String,
    pub list: Option<(usize, usize)>,
    pub track: String,
    pub junk: String,
    pub hints: Vec<Hint<'static>>,
}

impl Setup {
    pub fn from(g: &Golden, hints: &[Hint<'static>]) -> Setup {
        let station = pick(g.s("station")).station();
        let (list_name, list) = match g.s("list").split('|').collect::<Vec<_>>()[..] {
            [name, i, n] => (
                name.to_string(),
                Some((i.parse::<usize>().unwrap() + 1, n.parse().unwrap())),
            ),
            _ => (String::new(), None),
        };
        Setup {
            station,
            list_name,
            list,
            track: g.s("track").to_string(),
            junk: g.s("junk").to_string(),
            hints: hints.to_vec(),
        }
    }

    pub fn track(&self) -> Track<'_> {
        if !self.junk.is_empty() {
            return Track::Junk { raw: &self.junk };
        }
        if self.track.is_empty() {
            return Track::NoTitles;
        }
        match self.track.split_once(" - ") {
            Some((a, t)) => Track::Title {
                artist: Some(a),
                title: t,
            },
            None => Track::Title {
                artist: None,
                title: &self.track,
            },
        }
    }

    /// The frame the page's model describes, with lamps decided the way the
    /// page's `lampSet` decides them.
    pub fn frame(&self, g: &Golden) -> Frame<'_> {
        let state = g.s("state");
        let buf = g.f("buf");
        let play = match state {
            "play" => PlayState::Playing,
            "pause" => PlayState::Paused,
            "stop" => PlayState::Stopped,
            "buffer" => PlayState::Buffering {
                held_secs: buf as f32,
                preroll_secs: 4.0,
            },
            "lost" => PlayState::Lost {
                retry_in_secs: g.f("lostT") as f32,
                attempt: g.f("attempt") as u32,
                max_attempts: 5,
            },
            other => panic!("state {other}"),
        };
        let track = self.track();
        let lamps = Lamps {
            icy: match track {
                Track::Junk { .. } => IcyLamp::Amber,
                Track::Title { .. } => IcyLamp::Green,
                Track::NoTitles => IcyLamp::Off,
            },
            link: match state {
                "lost" => LinkLamp::BlinkRed,
                "stop" => LinkLamp::Off,
                _ => LinkLamp::On,
            },
            buffer: match state {
                "buffer" => BufferLamp::Blink,
                "play" if buf < 2.0 => BufferLamp::Steady,
                _ => BufferLamp::Off,
            },
        };
        Frame {
            station: &self.station,
            list: self.list.map(|(position, total)| ListContext {
                name: &self.list_name,
                position,
                total,
                names: &[],
            }),
            play,
            rewinding: g.f("ff") >= 0.0,
            stalled: g.s("stall") == "true",
            track,
            stereo: true,
            lamps,
            buffer_secs: buf as f32,
            listened_secs: g.f("listen"),
            levels: Levels::default(),
            volume_db: g.f("vol") as f32,
            muted: g.s("mute") == "true",
            look: Look {
                finish: g.finish(),
                depth: if g.quant() {
                    ColorDepth::Ansi256
                } else {
                    ColorDepth::TrueColor
                },
                unicode: true,
            },
            message: None,
            hints: &self.hints,
            clock: g.f("t"),
        }
    }
}

/// Motion state copied from the page's model: needles, meters, reels.
pub(super) fn motion_from(p: &HashMap<String, String>) -> Motion {
    let g = |k: &str| vec_of(p.get(k).map(String::as_str).unwrap_or(""));
    let one = |k: &str| g(k).first().copied().unwrap_or(0.0);
    let mut m = Motion::default();
    let (nl, nr) = (g("nL"), g("nR"));
    m.needle = [nl[0], nr[0]];
    m.needle_v = [nl[1], nr[1]];
    m.peak_lamp = [one("pkL"), one("pkR")];
    m.lid_peak = [one("phL"), one("phR")];
    m.lid_hold = [one("htL"), one("htR")];
    let (rot, rq, pq) = (g("rot"), g("rotQ"), g("packQ"));
    m.rot = [rot[0], rot[1]];
    m.rot_q = [rq[0], rq[1]];
    m.pack_q = [pq[0], pq[1]];
    m.buf = one("buf");
    m.listen = one("listen");
    m.primed = true;
    m
}

/// Draws one screen into a grid the size of the golden.
pub(super) fn draw(g: &Golden, frame: &Frame, m: &Motion, f: impl FnOnce(&mut Grid, &Scene)) -> Grid {
    let cache = RefCell::new(WindowCache::default());
    let speakers = RefCell::new(SpeakerCache::default());
    let sc = Scene::new(frame, m, &cache, &speakers);
    let mut grid = Grid::new(g.w, g.h);
    f(&mut grid, &sc);
    grid
}

fn col_str(c: Col, quant: bool, q: &mut Quantizer) -> String {
    match c {
        Col::Fg => "FG".into(),
        Col::Dim => "DIM".into(),
        Col::Tb => "TB".into(),
        Col::C(rgb) if quant => format!("i{}", q.index(rgb)),
        Col::C(rgb) => format!("{:02x}{:02x}{:02x}", rgb.0, rgb.1, rgb.2),
    }
}

/// Compares every cell. Returns the number of cells that differ, after
/// printing the first few.
pub(super) fn diff(g: &Golden, grid: &Grid) -> usize {
    diff_masked(g, grid, &[])
}

/// Like `diff`, but cells inside any of the `(x0, y0, x1, y1)` rectangles
/// (inclusive) are skipped, for places where the app deliberately differs
/// from the page.
pub(super) fn diff_masked(g: &Golden, grid: &Grid, skip: &[(i32, i32, i32, i32)]) -> usize {
    let quant = g.quant();
    let mut q = Quantizer::default();
    let mut bad = 0;
    let mut shown = 0;
    for y in 0..g.h as i32 {
        for x in 0..g.w as i32 {
            if skip
                .iter()
                .any(|&(x0, y0, x1, y1)| (x0..=x1).contains(&x) && (y0..=y1).contains(&y))
            {
                continue;
            }
            let c = grid.at(x, y);
            let want_ch = g.chars[y as usize][x as usize];
            let want = &g.colors[y as usize][x as usize];
            let got = format!(
                "{}/{}/{}",
                col_str(c.fg, quant, &mut q),
                col_str(c.bg, quant, &mut q),
                c.at
            );
            // colours of a blank cell's foreground don't show, so the page and
            // the port may leave different values there
            let same = if c.ch == ' ' && want_ch == ' ' {
                got.split('/').nth(1) == want.split('/').nth(1)
            } else {
                c.ch == want_ch && &got == want
            };
            if !same {
                bad += 1;
                if shown < 12 {
                    shown += 1;
                    eprintln!("{} ({x},{y}): got {:?} {got}, want {:?} {want}", g.name, c.ch, want_ch);
                }
            }
        }
    }
    if bad > 0 {
        eprintln!("{}: {bad} cells differ", g.name);
        for y in 0..g.h as i32 {
            eprintln!("{}", grid.row_text(y));
        }
    }
    bad
}

/// A ready-made world for tests that don't come from the page: the starter
/// picks, KEXP playing and views for find and the sheet.
pub(super) struct Demo {
    pub picks: Vec<Station>,
    pub jazz: Vec<Station>,
    /// The picks' names, for the tuner dial.
    pub names: Vec<&'static str>,
}

/// States the snapshots cover.
#[derive(Clone, Copy, Debug)]
pub(super) enum Mode {
    Playing,
    Lost,
    Junk,
    Buffering,
    Rewinding,
    Failed,
}

impl Demo {
    pub fn new() -> Demo {
        Demo {
            picks: fixtures::PICKS.iter().map(Pick::station).collect(),
            jazz: jazz(),
            names: fixtures::PICKS.iter().map(|p| p.name).collect(),
        }
    }

    pub fn frame(&self, mode: Mode, look: Look) -> Frame<'_> {
        let kexp = &self.picks[0];
        let mut f = Frame {
            station: kexp,
            list: Some(ListContext {
                name: "STARTER PICKS",
                position: 1,
                total: 14,
                names: &self.names,
            }),
            play: PlayState::Playing,
            rewinding: false,
            stalled: false,
            track: Track::Title {
                artist: Some("Khruangbin"),
                title: "Maria También",
            },
            stereo: true,
            lamps: Lamps {
                icy: IcyLamp::Green,
                link: LinkLamp::On,
                buffer: BufferLamp::Off,
            },
            buffer_secs: 6.2,
            listened_secs: 2537.0,
            levels: Levels {
                rms_dbfs: [-15.0, -13.5],
                peak_over: [false, true],
                bands_dbfs: std::array::from_fn(|b| -20.0 - b as f32 * 2.5),
            },
            volume_db: -18.0,
            muted: false,
            look,
            message: None,
            hints: crate::hints::DECK_PLAYING,
            clock: 0.1,
        };
        match mode {
            Mode::Playing => {}
            Mode::Lost => {
                f.play = PlayState::Lost {
                    retry_in_secs: 3.2,
                    attempt: 2,
                    max_attempts: 5,
                };
                f.lamps = Lamps {
                    icy: IcyLamp::Off,
                    link: LinkLamp::BlinkRed,
                    buffer: BufferLamp::Off,
                };
                f.buffer_secs = 0.0;
                f.hints = crate::hints::DECK_LOST;
            }
            Mode::Junk => {
                f.track = Track::Junk {
                    raw: "nocturnedrone.example",
                };
                f.lamps.icy = IcyLamp::Amber;
                f.list = Some(ListContext {
                    name: "TAG ambient",
                    position: 6,
                    total: 212,
                    names: &[],
                });
            }
            Mode::Buffering => {
                f.play = PlayState::Buffering {
                    held_secs: 1.7,
                    preroll_secs: 4.0,
                };
                f.lamps = Lamps {
                    icy: IcyLamp::Off,
                    link: LinkLamp::On,
                    buffer: BufferLamp::Blink,
                };
                f.buffer_secs = 1.7;
                f.listened_secs = 0.0;
                f.hints = crate::hints::DECK_IDLE;
            }
            Mode::Rewinding => {
                f.station = &self.picks[1];
                f.list = Some(ListContext {
                    name: "STARTER PICKS",
                    position: 2,
                    total: 14,
                    names: &self.names,
                });
                f.play = PlayState::Buffering {
                    held_secs: 0.0,
                    preroll_secs: 4.0,
                };
                f.rewinding = true;
                f.buffer_secs = 0.0;
                f.listened_secs = 0.0;
            }
            Mode::Failed => {
                f.play = PlayState::Failed {
                    reason: "server said 404",
                };
                f.lamps = Lamps::default();
                f.buffer_secs = 0.0;
                f.message = Some("Gave up on KEXP 90.3 FM after 5 tries");
            }
        }
        f
    }

    pub fn find_rows(&self, picks: bool) -> Vec<FindRow<'_>> {
        if picks {
            self.picks
                .iter()
                .enumerate()
                .map(|(i, s)| FindRow {
                    station: s,
                    playing: i == 0,
                    note: Some(fixtures::PICKS[i].note),
                    icy: if fixtures::PICKS[i].track.is_empty() {
                        IcyTitles::No
                    } else {
                        IcyTitles::Yes
                    },
                })
                .collect()
        } else {
            self.jazz
                .iter()
                .map(|s| FindRow {
                    station: s,
                    playing: false,
                    note: None,
                    icy: IcyTitles::Unknown,
                })
                .collect()
        }
    }

    pub fn find_view<'a>(&self, rows: &'a [FindRow<'a>], picks: bool, selected: usize) -> FindView<'a> {
        FindView {
            band: if picks { Band::Picks } else { Band::Name },
            query: if picks { "" } else { "jazz" },
            cursor: if picks { 0 } else { 4 },
            editing: true,
            sort: if picks { "OUR ORDER" } else { "MOST PLAYED" },
            rows,
            selected: Some(selected),
            scroll: 0,
            total: if picks { rows.len() } else { 412 },
            status: FindStatus::Ready,
        }
    }

    pub fn sheet(&self) -> SheetView<'_> {
        SheetView {
            station: &self.picks[0],
            is_playing: true,
            title_age_secs: Some(72.0),
            icy_name: Some("KEXP 90.3 FM"),
            sample_rate_hz: Some(44100),
            buffer_target_secs: 8.0,
            dropouts: 0,
        }
    }
}

/// A deck that has seen two seconds of `before` and then `now`, so the
/// needles and reels have somewhere to be. A rewind is caught a third of the
/// way through.
pub(super) fn warmed(before: &Frame, now: &Frame) -> crate::Deck {
    let mut deck = crate::Deck::new();
    let mut f = *before;
    for k in 0..60 {
        f.clock = now.clock + k as f64 / 30.0 - 2.0;
        deck.update(&f, 1.0 / 30.0);
    }
    let steps = if now.rewinding { 6 } else { 1 };
    for _ in 0..steps {
        deck.update(now, 1.0 / 30.0);
    }
    deck
}

/// The characters of a buffer, one line a row.
pub(super) fn buffer_text(buf: &ratatui::buffer::Buffer) -> String {
    let a = buf.area;
    let mut out = String::new();
    for y in a.top()..a.bottom() {
        let mut skip = 0;
        for x in a.left()..a.right() {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            let s = buf[(x, y)].symbol();
            skip = unicode_width::UnicodeWidthStr::width(s).saturating_sub(1);
            out.push_str(s);
        }
        out.push('\n');
    }
    out
}
