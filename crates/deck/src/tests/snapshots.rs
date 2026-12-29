//! Snapshots of the rendered buffer: every screen at every tier, plus a few
//! states. Characters only: the goldens cover colour cell by cell, and the
//! probes below cover what the finish and colour depth change.

use std::fmt::Write;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use super::*;

const SIZES: [(u16, u16); 7] = [(184, 35), (120, 35), (100, 30), (80, 24), (60, 18), (48, 3), (40, 1)];

fn look(finish: Finish, depth: ColorDepth) -> Look {
    Look {
        finish,
        depth,
        unicode: true,
    }
}

fn shot(w: u16, h: u16, f: impl FnOnce(Rect, &mut Buffer)) -> String {
    let area = Rect::new(0, 0, w, h);
    let mut buf = Buffer::empty(area);
    f(area, &mut buf);
    buffer_text(&buf)
}

#[test]
fn every_screen_at_every_tier() {
    let demo = Demo::new();
    let frame = demo.frame(Mode::Playing, Look::default());
    let deck = warmed(&frame, &frame);
    let picks = demo.find_rows(true);
    let jazz = demo.find_rows(false);
    let sheet = demo.sheet();
    for (w, h) in SIZES {
        let tier = crate::Tier::for_size(w, h);
        insta::assert_snapshot!(
            format!("deck_{w}x{h}"),
            shot(w, h, |a, b| deck.render(&frame, a, b)),
            &format!("{tier:?}")
        );
        let view = demo.find_view(&picks, true, 3);
        insta::assert_snapshot!(
            format!("find_picks_{w}x{h}"),
            shot(w, h, |a, b| deck.render_find(&frame, &view, a, b))
        );
        let view = demo.find_view(&jazz, false, 2);
        insta::assert_snapshot!(
            format!("find_search_{w}x{h}"),
            shot(w, h, |a, b| deck.render_find(&frame, &view, a, b))
        );
        insta::assert_snapshot!(
            format!("sheet_{w}x{h}"),
            shot(w, h, |a, b| deck.render_sheet(&frame, &sheet, a, b))
        );
        insta::assert_snapshot!(
            format!("keys_{w}x{h}"),
            shot(w, h, |a, b| deck.render_keys(&frame, a, b))
        );
    }
}

#[test]
fn states() {
    let demo = Demo::new();
    let playing = demo.frame(Mode::Playing, Look::default());
    for mode in [Mode::Lost, Mode::Junk, Mode::Buffering, Mode::Rewinding, Mode::Failed] {
        let frame = demo.frame(mode, Look::default());
        let deck = warmed(&playing, &frame);
        for (w, h) in [(100, 30), (60, 18), (48, 3)] {
            insta::assert_snapshot!(
                format!("state_{mode:?}_{w}x{h}").to_lowercase(),
                shot(w, h, |a, b| deck.render(&frame, a, b))
            );
        }
    }
}

/// The meter lamps say whether audio is coming in: on while playing or
/// buffering, off when paused, stopped, failed or with the link lost.
#[test]
fn meters_light_while_audio_comes_in() {
    let demo = Demo::new();
    let face = |play: PlayState| {
        let mut frame = demo.frame(Mode::Playing, Look::default());
        frame.play = play;
        let deck = warmed(&frame, &frame);
        let area = Rect::new(0, 0, 100, 30);
        let mut buf = Buffer::empty(area);
        deck.render(&frame, area, &mut buf);
        buf[(16u16, 7u16)].bg
    };
    let lit = face(PlayState::Playing);
    let buffering = PlayState::Buffering {
        held_secs: 1.0,
        preroll_secs: 4.0,
    };
    assert_eq!(face(buffering), lit, "buffering should leave the meters lit");
    let dark = face(PlayState::Stopped);
    assert_ne!(dark, lit);
    for play in [
        PlayState::Paused,
        PlayState::Failed { reason: "404" },
        PlayState::Lost {
            retry_in_secs: 2.0,
            attempt: 1,
            max_attempts: 5,
        },
    ] {
        assert_eq!(face(play), dark, "{play:?} should turn the meters off");
    }
}

/// A paused deck says PAUSED on the track line, also for a station that
/// sends no titles or junk.
#[test]
fn pause_says_paused() {
    let demo = Demo::new();
    let tracks = [
        Track::Title {
            artist: Some("Khruangbin"),
            title: "Maria También",
        },
        Track::NoTitles,
        Track::Junk {
            raw: "nocturnedrone.example",
        },
    ];
    for track in tracks {
        let mut frame = demo.frame(Mode::Playing, Look::default());
        frame.play = PlayState::Paused;
        frame.track = track;
        let deck = warmed(&frame, &frame);
        let text = shot(100, 30, |a, b| deck.render(&frame, a, b));
        assert!(text.contains("PAUSED · "), "{track:?}:\n{text}");
    }
}

/// Named cells and their colours, for the finish and depth snapshots.
fn probes(buf: &Buffer, cells: &[(&str, u16, u16)]) -> String {
    let mut out = String::new();
    for (name, x, y) in cells {
        let c = &buf[(*x, *y)];
        writeln!(
            out,
            "{name:<10} ({x:>2},{y:>2}) {:?} fg={:?} bg={:?} {:?}",
            c.symbol(),
            c.fg,
            c.bg,
            c.modifier
        )
        .unwrap();
    }
    out
}

#[test]
fn finishes_and_depths() {
    let demo = Demo::new();
    let deck_cells = [
        ("outside", 0, 0),
        ("fascia", 50, 25),
        ("silk", 6, 2),
        ("walnut", 2, 12),
        ("bezel", 30, 3),
        ("label", 32, 4),
        ("window", 40, 8),
        ("meter", 16, 7),
        ("glass", 6, 15),
        ("readout", 76, 15),
        ("key", 31, 21),
        ("key lit", 37, 21),
        ("counter", 7, 22),
        ("hint", 24, 28),
        ("hint dim", 31, 28),
    ];
    let sheet_cells = [
        ("plate", 10, 7),
        ("plate ink", 9, 4),
        ("plate band", 30, 4),
        ("shadow", 12, 24),
    ];
    for finish in [Finish::Black, Finish::Silver] {
        for depth in [ColorDepth::TrueColor, ColorDepth::Ansi256] {
            let frame = demo.frame(Mode::Playing, look(finish, depth));
            let deck = warmed(&frame, &frame);
            let area = Rect::new(0, 0, 100, 30);
            let mut buf = Buffer::empty(area);
            deck.render(&frame, area, &mut buf);
            let mut s = probes(&buf, &deck_cells);
            let mut buf = Buffer::empty(area);
            deck.render_sheet(&frame, &demo.sheet(), area, &mut buf);
            s.push_str(&probes(&buf, &sheet_cells));
            insta::assert_snapshot!(format!("colours_{finish:?}_{depth:?}").to_lowercase(), s);
        }
    }
}

/// From 162 by 30 find and the sheet open beside the deck. 184 by 35, where
/// the large deck stays up, is in the tier snapshots above.
#[test]
fn beside_the_deck() {
    use crate::{Tier, face_tier, find_page_rows};
    let demo = Demo::new();
    let frame = demo.frame(Mode::Playing, Look::default());
    let deck = warmed(&frame, &frame);
    let picks = demo.find_rows(true);
    let view = demo.find_view(&picks, true, 3);
    let sheet = demo.sheet();
    insta::assert_snapshot!(
        "find_beside_162x30",
        shot(162, 30, |a, b| deck.render_find(&frame, &view, a, b))
    );
    insta::assert_snapshot!(
        "sheet_beside_162x30",
        shot(162, 30, |a, b| deck.render_sheet(&frame, &sheet, a, b))
    );
    let at = |w, h| Rect::new(0, 0, w, h);
    // one column short and find takes the deck's place again
    assert_eq!(face_tier(at(161, 30)), Tier::Full);
    assert_eq!(find_page_rows(at(161, 30)), crate::screens::find::ROWS_L);
    for (w, h) in [(162, 30), (181, 40), (182, 34), (182, 35), (184, 35), (300, 80)] {
        assert_eq!(face_tier(at(w, h)), Tier::Pane, "{w}x{h}");
        assert_eq!(find_page_rows(at(w, h)), crate::screens::find::ROWS_S, "{w}x{h}");
    }
}

/// With the ASCII look nothing but ASCII reaches the terminal, apart from
/// letters in the stations' own text.
#[test]
fn ascii_look_draws_only_ascii() {
    let demo = Demo::new();
    let look = Look {
        unicode: false,
        ..Look::default()
    };
    let picks = demo.find_rows(true);
    let jazz = demo.find_rows(false);
    let sheet = demo.sheet();
    for mode in [
        Mode::Playing,
        Mode::Lost,
        Mode::Junk,
        Mode::Buffering,
        Mode::Rewinding,
        Mode::Failed,
    ] {
        let frame = demo.frame(mode, look);
        let deck = warmed(&frame, &frame);
        for (w, h) in SIZES.into_iter().chain([(162, 30)]) {
            let screens = [
                shot(w, h, |a, b| deck.render(&frame, a, b)),
                shot(w, h, |a, b| {
                    deck.render_find(&frame, &demo.find_view(&picks, true, 3), a, b)
                }),
                shot(w, h, |a, b| {
                    deck.render_find(&frame, &demo.find_view(&jazz, false, 2), a, b)
                }),
                shot(w, h, |a, b| deck.render_sheet(&frame, &sheet, a, b)),
                shot(w, h, |a, b| deck.render_keys(&frame, a, b)),
            ];
            for (k, text) in screens.iter().enumerate() {
                let odd: String = text.chars().filter(|c| !c.is_ascii() && !c.is_alphabetic()).collect();
                assert!(odd.is_empty(), "{mode:?} screen {k} at {w}x{h} drew {odd:?}");
            }
        }
    }
    let frame = demo.frame(Mode::Playing, look);
    let deck = warmed(&frame, &frame);
    insta::assert_snapshot!("deck_ascii_100x30", shot(100, 30, |a, b| deck.render(&frame, a, b)));
}

/// A symbol in station text that the ASCII look redraws loses the variation
/// selector that followed it.
#[test]
fn ascii_look_drops_marks_on_redrawn_symbols() {
    let demo = Demo::new();
    let look = Look {
        unicode: false,
        ..Look::default()
    };
    let mut station = demo.picks[0].clone();
    station.name = "\u{25b6}\u{fe0f} Play FM".into();
    let frame = Frame {
        station: &station,
        ..demo.frame(Mode::Playing, look)
    };
    let deck = warmed(&frame, &frame);
    let text = shot(100, 30, |a, b| deck.render(&frame, a, b));
    assert!(text.contains("> Play FM"), "{text}");
    assert!(!text.contains('\u{fe0f}'));
}

/// A mini area that hangs off the buffer is laid out in the part that's on it.
#[test]
fn mini_fits_the_clipped_area() {
    let demo = Demo::new();
    let frame = demo.frame(Mode::Playing, Look::default());
    let deck = warmed(&frame, &frame);
    let picks = demo.find_rows(true);
    let view = demo.find_view(&picks, true, 0);
    let mut buf = Buffer::empty(Rect::new(0, 0, 40, 2));
    deck.render_find(&frame, &view, Rect::new(0, 0, 50, 2), &mut buf);
    assert!(buffer_text(&buf).starts_with("SEEK"));
}
