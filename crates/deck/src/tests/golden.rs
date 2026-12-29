use super::*;
use crate::color::{BLACK, Rgb, SILVER, to256};
use crate::font;
use crate::hints;
use crate::parts;
use crate::screens::{deck, find, keys, sheet};
use crate::text::center;
use crate::window::GEOM_L;

fn check(name: &str, hints: &[Hint<'static>], f: impl FnOnce(&mut Grid, &Scene)) {
    check_masked(name, hints, &[], f);
}

fn check_masked(name: &str, hints: &[Hint<'static>], skip: &[Mask], f: impl FnOnce(&mut Grid, &Scene)) {
    let g = Golden::load(name);
    let setup = Setup::from(&g, hints);
    let frame = setup.frame(&g);
    let m = motion_from(&g.p);
    let grid = draw(&g, &frame, &m, f);
    assert_eq!(diff_masked(&g, &grid, skip), 0, "{name} differs from the page");
}

type Mask = (i32, i32, i32, i32);

// The page still has display modes: the 100 column deck shows the NEEDLES,
// SPECTRUM and DARK lamps over "v DISPLAY", the 80 column goldens show the
// spectrum in place of the name, and the hint lines offer `v display`. The
// app dropped all of that, so the goldens skip those cells and the tests
// pass the page's own hint lines to keep the footers covered.

/// The transport keys and display lamps on the 100 column deck. With the
/// lamps gone the app draws bigger keys centred in their place.
const CONTROLS: Mask = (31, 21, 73, 24);
/// The meters on the 100 column deck. The page keeps them lit with the link
/// lost; the app turns them off whenever no audio is coming in.
const METERS: [Mask; 2] = [(6, 5, 27, 12), (72, 5, 93, 12)];
/// The 80 column display's name, and the track line that carries the name
/// while the spectrum is up.
const M80_SPECTRUM: [Mask; 2] = [(5, 11, 54, 13), (5, 14, 76, 14)];

const PAGE_PLAYING: &[Hint<'static>] = &[
    Hint::new("space", "pause"),
    Hint::new("n p", "station"),
    Hint::new("/", "find"),
    Hint::new("i", "info"),
    Hint::new("v", "display"),
    Hint::new("?", "keys"),
];
const PAGE_IDLE: &[Hint<'static>] = &[
    Hint::new("space", "play"),
    Hint::new("n p", "station"),
    Hint::new("/", "find"),
    Hint::new("i", "info"),
    Hint::new("v", "display"),
    Hint::new("?", "keys"),
];
const PAGE_STANDARD: &[Hint<'static>] = &[
    Hint::new("space", "pause"),
    Hint::new("n p", "station"),
    Hint::new("/", "find"),
    Hint::new("v", "display"),
    Hint::new("?", "keys"),
];

#[test]
fn hero_matches_the_page() {
    for v in ["hero", "hero_silver", "hero_256", "hero_silver_256"] {
        check_masked(v, PAGE_PLAYING, &[CONTROLS], deck::main_l);
    }
}

#[test]
fn standard_matches_the_page() {
    for v in ["m80", "m80_silver", "m80_256", "m80_silver_256"] {
        check_masked(v, PAGE_STANDARD, &M80_SPECTRUM, deck::main_m);
    }
}

#[test]
fn pane_matches_the_page() {
    for v in ["s60", "s60_silver", "s60_256", "s60_silver_256"] {
        check(v, hints::DECK_PANE, deck::main_s);
    }
}

#[test]
fn mini_matches_the_page() {
    check("mini", &[], deck::mini);
}

#[test]
fn problem_states_match_the_page() {
    check_masked(
        "problem_lost",
        hints::DECK_LOST,
        &[CONTROLS, METERS[0], METERS[1]],
        deck::main_l,
    );
    check_masked("problem_buffer", PAGE_IDLE, &[CONTROLS], deck::main_l);
    check_masked("problem_nometa", PAGE_PLAYING, &[CONTROLS], deck::main_l);
    check_masked("problem_junk", PAGE_PLAYING, &[CONTROLS], deck::main_l);
}

#[test]
fn keys_overlay_matches_the_page() {
    // the app has no mouse support, so the page's MOUSE column shows the
    // station sheet keys instead, the last line says where settings live and
    // the display column has lost its `v`
    let changed = [(51, 14, 81, 18), (20, 23, 81, 23), (20, 15, 50, 18)];
    for v in ["help", "help_silver"] {
        let g = Golden::load(v);
        let setup = Setup::from(&g, PAGE_PLAYING);
        let frame = setup.frame(&g);
        let m = motion_from(&g.p);
        let grid = draw(&g, &frame, &m, |g, sc| {
            deck::main_l(g, sc);
            g.dim_all(keys::DIM);
            keys::keys_box(g, sc, 17, 3);
        });
        assert_eq!(diff_masked(&g, &grid, &changed), 0, "{v} differs from the page");
    }
}

#[test]
fn sheet_matches_the_page() {
    for v in ["info", "info_silver", "info_256", "info_silver_256"] {
        let g = Golden::load(v);
        let p = pick(g.s("station"));
        let view = SheetView {
            station: &p.station(),
            is_playing: true,
            title_age_secs: Some(g.f("ago")),
            icy_name: Some(p.name),
            sample_rate_hz: Some(p.sample_rate()),
            buffer_target_secs: 8.0,
            dropouts: 0,
        };
        check(v, hints::SHEET, |g, sc| sheet::sheet_l(g, sc, &view));
    }
}

fn pick_rows<'a>(stations: &'a [Station], playing: usize) -> Vec<FindRow<'a>> {
    stations
        .iter()
        .enumerate()
        .map(|(i, s)| FindRow {
            station: s,
            playing: i == playing,
            note: Some(fixtures::PICKS[i].note),
            icy: if fixtures::PICKS[i].track.is_empty() {
                IcyTitles::No
            } else {
                IcyTitles::Yes
            },
        })
        .collect()
}

fn picks_view<'a>(rows: &'a [FindRow<'a>], selected: usize) -> FindView<'a> {
    FindView {
        band: Band::Picks,
        query: "",
        cursor: 0,
        editing: true,
        sort: "OUR ORDER",
        rows,
        selected: Some(selected),
        scroll: 0,
        total: rows.len(),
        status: FindStatus::Ready,
    }
}

#[test]
fn find_picks_matches_the_page() {
    let stations: Vec<Station> = fixtures::PICKS.iter().map(Pick::station).collect();
    let rows = pick_rows(&stations, 0);
    let view = picks_view(&rows, 0);
    for v in ["find_picks", "find_picks_256"] {
        check(v, hints::FIND_PICKS, |g, sc| find::find_l(g, sc, &view));
    }
    let rows = pick_rows(&stations, 1);
    let view = picks_view(&rows, 1);
    check("s60find", hints::FIND_PANE, |g, sc| find::find_s(g, sc, &view));
}

#[test]
fn find_search_matches_the_page() {
    let stations = jazz();
    let rows: Vec<FindRow> = stations
        .iter()
        .map(|s| FindRow {
            station: s,
            playing: false,
            note: None,
            icy: IcyTitles::Unknown,
        })
        .collect();
    let view = FindView {
        band: Band::Name,
        query: "jazz",
        cursor: 4,
        editing: true,
        sort: "MOST PLAYED",
        rows: &rows,
        selected: Some(0),
        scroll: 0,
        total: 412,
        status: FindStatus::Ready,
    };
    for v in ["find_search", "find_search_silver"] {
        check(v, hints::FIND_SEARCH, |g, sc| find::find_l(g, sc, &view));
    }
}

/// Twenty frames of play: the reels must turn exactly as the page's do,
/// snapshotting on 15 fps reel frames.
#[test]
fn reels_turn_like_the_page() {
    let g = Golden::load("play_steps");
    let setup = Setup::from(&g, PAGE_PLAYING);
    let mut m = motion_from(&g.before);
    let mut frame = setup.frame(&g);
    frame.levels = Levels::default();
    for (k, step) in g.s("steps").split(';').enumerate() {
        let v = vec_of(&step.replace(':', ","));
        frame.buffer_secs = v[0] as f32;
        frame.listened_secs = v[1];
        frame.clock = 0.1 + (k + 1) as f64 / 30.0;
        m.update(&frame, 1.0 / 30.0, &GEOM_L);
    }
    let want = |k: &str| g.v(k);
    for (got, want) in [(m.rot, want("rot")), (m.rot_q, want("rotQ")), (m.pack_q, want("packQ"))] {
        for i in 0..2 {
            assert!((got[i] - want[i]).abs() < 1e-6, "reel {i}: {got:?} vs {want:?}");
        }
    }
    // the needles run on the page's simulated audio, so take them from the page
    let page = motion_from(&g.p);
    m.needle = page.needle;
    m.peak_lamp = page.peak_lamp;
    frame.clock = g.f("t");
    let grid = draw(&g, &frame, &m, deck::main_l);
    assert_eq!(diff_masked(&g, &grid, &[CONTROLS]), 0);
}

/// A station change part way through its rewind: packs, reels, counter and
/// needles all wind down as the page's do.
#[test]
fn rewind_matches_the_page() {
    let g = Golden::load("rewind");
    let setup = Setup::from(&g, PAGE_IDLE);
    let mut m = motion_from(&g.before);
    let mut frame = setup.frame(&g);
    frame.levels = Levels::default();
    for (k, step) in g.s("steps").split(';').enumerate() {
        let v = vec_of(&step.replace(':', ","));
        // the app has already moved on; the deck winds down from what it drew
        frame.buffer_secs = 0.0;
        frame.listened_secs = 0.0;
        frame.clock = 0.1 + (k + 1) as f64 / 30.0;
        m.update(&frame, 1.0 / 30.0, &GEOM_L);
        assert!(
            (m.buf - v[0]).abs() < 1e-9 && (m.listen - v[1]).abs() < 1e-9,
            "step {k}: {} {}",
            m.buf,
            m.listen
        );
    }
    assert!(m.rewinding());
    let rot = g.v("rot");
    assert!((m.rot[0] - rot[0]).abs() < 1e-9 && (m.rot[1] - rot[1]).abs() < 1e-9);
    let nl = g.v("nL");
    assert!((m.needle[0] - nl[0]).abs() < 1e-9);
    frame.clock = g.f("t");
    let grid = draw(&g, &frame, &m, deck::main_l);
    assert_eq!(diff_masked(&g, &grid, &[CONTROLS]), 0);
}

fn spec_frame<'a>(g: &Golden, st: &'a Station) -> Frame<'a> {
    Frame {
        station: st,
        list: None,
        play: PlayState::Playing,
        rewinding: false,
        stalled: false,
        track: Track::NoTitles,
        stereo: true,
        lamps: Lamps::default(),
        buffer_secs: 6.2,
        listened_secs: 2537.0,
        levels: Levels::default(),
        volume_db: -18.0,
        muted: false,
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
        hints: &[],
        clock: 0.0,
    }
}

#[test]
fn specimens_match_the_page() {
    let st = pick("KEXP 90.3 FM").station();

    let g = Golden::load("spvu");
    let frame = spec_frame(&g, &st);
    let grid = draw(&g, &frame, &Motion::default(), |gr, sc| {
        parts::fascia(gr, sc.p, false, 0, 0, gr.w, gr.h);
        let at = [0.0, 10f64.powf(-7.0 / 20.0), 1.0, 10f64.powf(3.0 / 20.0)];
        let caps = ["at rest", "-7 VU", "0 VU", "+3 VU, PEAK lit"];
        for k in 0..4 {
            parts::vu_meter(gr, sc.p, 1 + k as i32 * 23, 0, 22, 8, at[k], "L", k == 3, true);
            gr.put(
                1 + k as i32 * 23,
                8,
                &center(caps[k], 22),
                sc.p.silk_dim,
                crate::grid::KEEP,
                0,
            );
        }
    });
    // on the page the pinned needle covers a letter of VU and PEAK; the app
    // prints the labels over the needle instead
    assert_eq!(diff_masked(&g, &grid, &[(84, 6, 88, 7)]), 0);

    for name in ["spwin", "spwin_256"] {
        let g = Golden::load(name);
        let frame = spec_frame(&g, &st);
        let grid = draw(&g, &frame, &Motion::default(), |gr, sc| {
            parts::fascia(gr, sc.p, sc.quant, 0, 0, gr.w, gr.h);
            let cases = [
                (6.2, 12.0 * 60.0, "buffer 6.2 s, 12 min on this station", 4),
                (1.4, 50.0 * 60.0, "buffer 1.4 s and falling, 50 min", 10),
            ];
            for (k, (buf, listen, cap, pos)) in cases.into_iter().enumerate() {
                let x = 1 + k as i32 * 44;
                let rot = [0.5 + k as f64, 1.1 + k as f64];
                parts::bezel(gr, sc.p, x, 0, 40, 11);
                let list = ListContext {
                    name: "STARTER PICKS",
                    position: pos,
                    total: 14,
                    names: &[],
                };
                parts::tape_label(gr, sc.p, x + 1, 1, 38, Some(&list));
                let pix = crate::window::compute(&GEOM_L, crate::motion::packs(buf, listen), rot, sc.quant, sc.p);
                parts::draw_window(gr, x + 1, 2, &GEOM_L, &pix);
                parts::silk(gr, sc.p, x + 1, 11, cap, false);
            }
        });
        assert_eq!(diff(&g, &grid), 0);
    }

    let g = Golden::load("spcounter");
    let frame = spec_frame(&g, &st);
    let grid = draw(&g, &frame, &Motion::default(), |gr, sc| {
        parts::fascia(gr, sc.p, false, 0, 0, gr.w, gr.h);
        for k in 0..=6 {
            let x = 1 + k * 7;
            gr.rect(x, 0, 5, 3, sc.p.recess);
            parts::wheel(gr, sc.p, x + 1, 0, font::digit(4), font::digit(5), k as usize);
            gr.put(x + 2, 3, &k.to_string(), sc.p.silk_dim, crate::grid::KEEP, 0);
        }
    });
    assert_eq!(diff(&g, &grid), 0);

    for name in ["spbits", "spbits_silver"] {
        let g = Golden::load(name);
        let frame = spec_frame(&g, &st);
        let mut m = Motion::default();
        m.primed = true;
        m.needle = [0.62, 1.05];
        m.lid_peak = [0.84, 0.98];
        let grid = draw(&g, &frame, &m, |gr, sc| {
            let p = sc.p;
            parts::fascia(gr, p, false, 0, 0, gr.w, gr.h);
            for k in 0..4 {
                parts::chip(gr, p, sc.gl, 1 + k * 8, 0, k as usize);
            }
            parts::lamp(gr, p, sc.gl, 36, 0, "STEREO", true, p.green);
            parts::lamp(gr, p, sc.gl, 46, 0, "LINK", true, p.red);
            parts::lamp(gr, p, sc.gl, 54, 0, "BUFFER", true, p.amber);
            parts::lamp(gr, p, sc.gl, 64, 0, "ICY", false, p.green);
            gr.rect(1, 2, 41, 1, p.well);
            parts::lid_meter(gr, p, 1, 2, 41, crate::scene::jewel(sc), &sc.lid_levels(), p.well);
            parts::silk(gr, p, 44, 2, "left -4 VU, right +1 VU", false);
            crate::scene::transport(gr, sc, 1, 4, 5, 1, true);
            crate::scene::volume(gr, sc, 36, 4);
            parts::knob(gr, p, 46, 4, 9, 3, 0.7);
            parts::silk(gr, p, 57, 5, "knob at -18 dB", false);
        });
        assert_eq!(diff(&g, &grid), 0);
    }
}

#[test]
fn palette_matches_the_page() {
    let text = fs::read_to_string(golden_dir().join("palette.txt")).unwrap();
    let pal = |fin: &str| if fin == "silver" { &SILVER } else { &BLACK };
    let mut checked = 0;
    for line in text.lines() {
        let [fin, key, hex, idx] = line.split(' ').collect::<Vec<_>>()[..] else {
            continue;
        };
        let want = Rgb::hex(u32::from_str_radix(&hex[1..], 16).unwrap());
        let p = pal(fin);
        let got = palette_entry(p, key).unwrap_or_else(|| panic!("no palette entry {key}"));
        assert_eq!(got, want, "{fin} {key}");
        assert_eq!(to256(got), idx.parse::<u8>().unwrap(), "{fin} {key} in 256");
        checked += 1;
    }
    assert!(checked > 90);
}

fn palette_entry(p: &crate::color::Palette, key: &str) -> Option<Rgb> {
    Some(match key {
        "fa" => p.fa,
        "fb" => p.fb,
        "fc" => p.fc,
        "silk" => p.silk,
        "silkDim" => p.silk_dim,
        "edge" => p.edge,
        "glass" => p.glass,
        "amber" => p.amber,
        "amberMid" => p.amber_mid,
        "amberDim" => p.amber_dim,
        "amberGhost" => p.amber_ghost,
        "vfdGhost" => p.vfd_ghost,
        "red" => p.red,
        "green" => p.green,
        "lampOff" => p.lamp_off,
        "face" => p.face,
        "faceEdge" => p.face_edge,
        "ink" => p.ink,
        "inkRed" => p.ink_red,
        "needle" => p.needle,
        "faceOff" => p.face_off,
        "faceOffEdge" => p.face_off_edge,
        "inkOff" => p.ink_off,
        "needleOff" => p.needle_off,
        "key" => p.key,
        "keyLit" => p.key_lit,
        "keyLip" => p.key_lip,
        "keyText" => p.key_text,
        "knob" => p.knob,
        "knobRim" => p.knob_rim,
        "well" => p.well,
        "smoke" => p.smoke,
        "spindle" => p.spindle,
        "oxide" => p.oxide,
        "sheen" => p.sheen,
        "hub" => p.hub,
        "label" => p.label,
        "labelInk" => p.label_ink,
        "recess" => p.recess,
        "wheel" => p.wheel,
        "digit" => p.digit,
        "digitDim" => p.digit_dim,
        "keyLitText" => p.key_lit_text,
        "knobDot" => p.knob_dot,
        "shadow" => p.shadow,
        "wood" => p.wood,
        "wood2" => p.wood2,
        "woodGrain" => p.wood_grain,
        "plate" => p.plate,
        "plateInk" => p.plate_ink,
        "plateDim" => p.plate_dim,
        _ => return None,
    })
}
