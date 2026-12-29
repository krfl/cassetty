//! Frame cost, for a release build:
//! `cargo test -p cassetty-deck --release perf -- --ignored --nocapture`

use std::time::Instant;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use super::*;

#[test]
#[ignore]
fn perf() {
    let demo = Demo::new();
    for depth in [ColorDepth::TrueColor, ColorDepth::Ansi256] {
        let look = Look {
            depth,
            ..Look::default()
        };
        let mut frame = demo.frame(Mode::Playing, look);
        for (w, h) in [(184, 35), (120, 35), (100, 30), (60, 18)] {
            let mut deck = crate::Deck::new();
            let area = Rect::new(0, 0, w, h);
            let mut buf = Buffer::empty(area);
            let n = 900;
            let start = Instant::now();
            for k in 0..n {
                frame.clock = k as f64 / 30.0;
                frame.listened_secs = 2537.0 + frame.clock;
                deck.update(&frame, 1.0 / 30.0);
                deck.render(&frame, area, &mut buf);
            }
            let per = start.elapsed() / n;
            eprintln!("{depth:?} {w}x{h}: {per:?} a frame");
        }
    }
}
