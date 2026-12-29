//! Every tier at its exact size, odd sizes from 1 by 1 up and areas that
//! don't start at the origin: nothing may be written outside the area and
//! nothing may panic.

use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use ratatui::style::Color;

use super::*;
use crate::Tier;

fn sentinel() -> Cell {
    let mut c = Cell::new("Z");
    c.fg = Color::Indexed(9);
    c.bg = Color::Indexed(10);
    c
}

/// Renders all four screens into `area` inside a larger buffer and checks
/// every cell outside the area is untouched.
fn check_bounds(demo: &Demo, deck: &crate::Deck, frame: &Frame, area: Rect) {
    let outer = Rect::new(0, 0, area.right() + 3, area.bottom() + 2);
    let picks = demo.find_rows(true);
    let view = demo.find_view(&picks, true, 5);
    let sheet = demo.sheet();
    for screen in 0..4 {
        let mut buf = Buffer::filled(outer, sentinel());
        match screen {
            0 => deck.render(frame, area, &mut buf),
            1 => deck.render_find(frame, &view, area, &mut buf),
            2 => deck.render_sheet(frame, &sheet, area, &mut buf),
            _ => deck.render_keys(frame, area, &mut buf),
        }
        for y in outer.top()..outer.bottom() {
            for x in outer.left()..outer.right() {
                let inside = area.contains((x, y).into());
                let untouched = buf[(x, y)] == sentinel();
                assert!(
                    inside != untouched,
                    "screen {screen} at {area:?}: cell ({x},{y}) inside={inside} untouched={untouched}"
                );
            }
        }
    }
}

#[test]
fn tiers_at_their_exact_size() {
    let demo = Demo::new();
    let frame = demo.frame(Mode::Playing, Look::default());
    let deck = warmed(&frame, &frame);
    for (tier, w, h) in [
        (Tier::Wide, 184, 35),
        (Tier::Large, 183, 35),
        (Tier::Full, 184, 34),
        (Tier::Large, 120, 35),
        (Tier::Full, 120, 34),
        (Tier::Full, 100, 30),
        (Tier::Standard, 80, 24),
        (Tier::Pane, 60, 18),
        (Tier::Mini, 59, 18),
        (Tier::Mini, 100, 17),
    ] {
        assert_eq!(Tier::for_size(w, h), tier);
        check_bounds(&demo, &deck, &frame, Rect::new(2, 1, w, h));
    }
}

/// Renders the deck alone, for the long sweeps.
fn check_deck(deck: &crate::Deck, frame: &Frame, area: Rect) {
    let outer = Rect::new(0, 0, area.right() + 2, area.bottom() + 1);
    let mut buf = Buffer::filled(outer, sentinel());
    deck.render(frame, area, &mut buf);
    for y in outer.top()..outer.bottom() {
        for x in outer.left()..outer.right() {
            let inside = area.contains((x, y).into());
            assert!(
                inside != (buf[(x, y)] == sentinel()),
                "deck at {area:?}: cell ({x},{y})"
            );
        }
    }
}

#[test]
fn odd_sizes_do_not_panic_or_spill() {
    let demo = Demo::new();
    let frames: Vec<Frame> = [Mode::Playing, Mode::Lost, Mode::Rewinding]
        .into_iter()
        .map(|m| demo.frame(m, Look::default()))
        .collect();
    let deck = warmed(&frames[0], &frames[2]);
    // the deck at every width and every height, near each tier's edges
    for w in 1..=300u16 {
        for h in [1, 2, 3, 18, 30, 34, 35, 40] {
            check_deck(&deck, &frames[0], Rect::new(1, 1, w, h));
        }
    }
    for h in 1..=100u16 {
        for w in [1, 47, 60, 80, 100, 120, 184, 300] {
            check_deck(&deck, &frames[0], Rect::new(1, 1, w, h));
        }
    }
    // all four screens on a coarser grid, in a few states
    let widths = [1, 2, 3, 9, 47, 59, 60, 61, 79, 80, 99, 100, 119, 120, 183, 184, 300];
    let heights = [1, 2, 3, 4, 17, 18, 24, 29, 30, 34, 35, 40, 100];
    for frame in &frames {
        for &w in &widths {
            for &h in &heights {
                check_bounds(&demo, &deck, frame, Rect::new(1, 1, w, h));
            }
        }
    }
}

#[test]
fn area_partly_off_the_buffer() {
    let demo = Demo::new();
    let frame = demo.frame(Mode::Playing, Look::default());
    let deck = crate::Deck::new();
    let mut buf = Buffer::empty(Rect::new(0, 0, 50, 20));
    deck.render(&frame, Rect::new(30, 10, 100, 30), &mut buf);
    deck.render_keys(&frame, Rect::new(0, 0, 0, 0), &mut buf);
}

#[test]
fn long_and_wide_text_stays_in_its_cells() {
    let demo = Demo::new();
    let mut st = demo.picks[0].clone();
    st.name = "東京ジャズ ラジオ 24時間 ".repeat(4);
    st.tags = vec!["ジャズ".into(); 20];
    st.homepage = format!("https://{}.example", "x".repeat(200));
    let title = "Ünïcödé 🎷 ".repeat(20);
    let mut frame = demo.frame(Mode::Playing, Look::default());
    frame.station = &st;
    frame.track = Track::Title {
        artist: Some("A\u{301}rtist\twith\ncontrols"),
        title: &title,
    };
    frame.message = Some("a very long message that goes on and on and on past the edge of the deck and further still");
    let deck = warmed(&frame, &frame);
    for (w, h) in [(184, 35), (120, 35), (100, 30), (80, 24), (60, 18), (48, 3), (13, 1)] {
        check_bounds(&demo, &deck, &frame, Rect::new(1, 1, w, h));
    }
}

/// Thai and Devanagari keep their vowel marks, and joined emoji stay one
/// glyph, all the way into the terminal buffer.
#[test]
fn combining_marks_reach_the_buffer() {
    let demo = Demo::new();
    let mut st = demo.picks[0].clone();
    st.name = "วิทยุไทย สถานี".into();
    let mut frame = demo.frame(Mode::Playing, Look::default());
    frame.station = &st;
    frame.track = Track::Title {
        artist: Some("\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}"),
        title: "नमस्ते",
    };
    let deck = warmed(&frame, &frame);
    let area = Rect::new(0, 0, 60, 18);
    let mut buf = Buffer::empty(area);
    deck.render(&frame, area, &mut buf);
    let text: String = (0..area.height)
        .flat_map(|y| (0..area.width).map(move |x| (x, y)))
        .map(|(x, y)| buf[(x, y)].symbol().to_string())
        .collect();
    assert!(text.contains("วิทยุไทย"), "station name lost its marks");
    assert!(text.contains("नमस्ते"), "track lost its marks");
    assert!(
        text.contains("\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}"),
        "family emoji was split"
    );
}

/// A long query in wide characters keeps the cursor inside the field
/// instead of drawing it over the text to its right.
#[test]
fn find_cursor_stays_in_the_field_with_wide_characters() {
    let demo = Demo::new();
    let rows = demo.find_rows(false);
    let query = "東京ジャズラジオ".repeat(5);
    let mut view = demo.find_view(&rows, false, 0);
    view.query = &query;
    view.cursor = query.chars().count();
    let deck = crate::Deck::new();
    for (w, h, row) in [(100u16, 30u16, 6u16), (60, 18, 4)] {
        let area = Rect::new(0, 0, w, h);
        // the cursor blinks, so look at a moment when it's showing
        let shown = (0..40).find_map(|i| {
            let mut frame = demo.frame(Mode::Playing, Look::default());
            frame.clock = i as f64 * 0.13;
            let mut buf = Buffer::empty(area);
            deck.render_find(&frame, &view, area, &mut buf);
            let line: Vec<String> = (0..w).map(|x| buf[(x, row)].symbol().to_string()).collect();
            line.iter().position(|c| c == "█").map(|x| (x, line))
        });
        let (cursor, line) = shown.expect("the cursor shows at some point");
        let joined: String = line.concat();
        // nothing but blanks between the cursor and the right-hand text
        let after: String = line[cursor + 1..].concat();
        let meta_at = after.find(|c: char| c.is_ascii_alphanumeric()).unwrap_or(after.len());
        assert!(
            after[..meta_at].chars().all(|c| c == ' '),
            "{w}x{h}: cursor drawn over text: {joined}"
        );
        assert!(meta_at >= 1, "{w}x{h}: cursor touches the text after it: {joined}");
    }
}

/// The window is only worked out on 15 fps reel frames, not every frame.
#[test]
fn window_recomputes_on_reel_frames_only() {
    let demo = Demo::new();
    let mut frame = demo.frame(Mode::Playing, Look::default());
    let mut deck = crate::Deck::new();
    let area = Rect::new(0, 0, 100, 30);
    let mut buf = Buffer::empty(area);
    for k in 0..60 {
        frame.clock = k as f64 / 30.0;
        deck.update(&frame, 1.0 / 30.0);
        deck.render(&frame, area, &mut buf);
        deck.render(&frame, area, &mut buf);
    }
    let n = deck.window.borrow().computes;
    assert!((29..=32).contains(&n), "{n} window computes in two seconds");
    // paused, nothing turns and nothing is worked out again
    frame.play = PlayState::Paused;
    deck.update(&frame, 1.0 / 30.0);
    deck.render(&frame, area, &mut buf);
    let before = deck.window.borrow().computes;
    for _ in 0..30 {
        deck.update(&frame, 1.0 / 30.0);
        deck.render(&frame, area, &mut buf);
    }
    assert_eq!(deck.window.borrow().computes, before);
}

/// The speakers are worked out at most on 15 fps cone frames, even when the
/// music hits on every frame, and not at all once the cones settle.
#[test]
fn speakers_recompute_on_cone_frames_only() {
    let demo = Demo::new();
    let mut frame = demo.frame(Mode::Playing, Look::default());
    let mut deck = crate::Deck::new();
    let area = Rect::new(0, 0, 184, 35);
    let mut buf = Buffer::empty(area);
    for k in 0..60 {
        frame.clock = k as f64 / 30.0;
        // busy music, different on every frame
        let level = -40.0 + 25.0 * (k as f32 * 0.7).sin();
        frame.levels.bands_dbfs = std::array::from_fn(|_| level);
        deck.update(&frame, 1.0 / 30.0);
        deck.render(&frame, area, &mut buf);
    }
    let n = deck.speakers.borrow().computes;
    assert!((10..=31).contains(&n), "{n} speaker computes in two seconds");
    // paused, the cones fall back and then nothing is worked out again
    frame.play = PlayState::Paused;
    for _ in 0..30 {
        deck.update(&frame, 1.0 / 30.0);
        deck.render(&frame, area, &mut buf);
    }
    let before = deck.speakers.borrow().computes;
    for _ in 0..30 {
        deck.update(&frame, 1.0 / 30.0);
        deck.render(&frame, area, &mut buf);
    }
    assert_eq!(deck.speakers.borrow().computes, before);
}

/// Changing station again while the app still holds `rewinding` starts a
/// new rewind rather than letting the second station arrive mid-wind.
#[test]
fn a_second_station_change_rewinds_again() {
    let demo = Demo::new();
    let first = demo.picks[0].clone();
    let second = demo.picks[1].clone();
    let mut frame = demo.frame(Mode::Playing, Look::default());
    frame.station = &first;
    let mut deck = warmed(&frame, &frame);
    frame.rewinding = true;
    for _ in 0..12 {
        deck.update(&frame, 1.0 / 30.0);
    }
    assert!(deck.is_rewinding());
    frame.station = &second;
    for _ in 0..12 {
        deck.update(&frame, 1.0 / 30.0);
    }
    // 0.8 s after the first change, past one rewind, so this one is the second
    assert!(deck.is_rewinding(), "the second change should rewind too");
}

#[test]
fn the_sixteen_ansi_colours_have_values() {
    for i in 0..16u8 {
        let _ = crate::index_rgb(i);
    }
    assert_eq!(crate::index_rgb(16), crate::Rgb(0, 0, 0));
    assert_eq!(crate::index_rgb(15), crate::Rgb(255, 255, 255));
}
