//! The terminal: setup and teardown, the frame loop and drawing.

use std::io::{self, Write};
use std::time::{Duration, Instant};

use anyhow::Result;
use crossterm::event::{self, DisableFocusChange, EnableFocusChange, Event, KeyEventKind};
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::{cursor, execute};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::Rect;
use ratatui::{Terminal, TerminalOptions, Viewport};

use crate::app::App;

/// Needles and reels run at 30 fps, and drop to 10 when the terminal
/// loses focus. Paused, only blinking lamps change, so 4 fps is plenty.
const FPS_PLAYING: f32 = 30.0;
const FPS_UNFOCUSED: f32 = 10.0;
const FPS_IDLE: f32 = 4.0;

fn restore() {
    let _ = terminal::disable_raw_mode();
    let _ = execute!(
        io::stdout(),
        terminal::EndSynchronizedUpdate,
        DisableFocusChange,
        LeaveAlternateScreen,
        cursor::Show
    );
}

pub fn run(mut app: App, mut draw: impl FnMut(&mut ratatui::Frame, &mut App, f32)) -> Result<()> {
    terminal::enable_raw_mode()?;
    execute!(io::stdout(), EnterAlternateScreen, EnableFocusChange, cursor::Hide)?;
    let hook = std::panic::take_hook();
    let main = std::thread::current().id();
    std::panic::set_hook(Box::new(move |info| {
        // a worker thread's panic is caught and reported where it happened;
        // printing it here would scribble over the deck, and restoring the
        // terminal would leave the UI drawing into a cooked screen
        if std::thread::current().id() == main {
            restore();
            hook(info);
        }
    }));
    let result = frame_loop(&mut app, &mut draw);
    restore();
    app.save();
    result
}

fn frame_loop(app: &mut App, draw: &mut impl FnMut(&mut ratatui::Frame, &mut App, f32)) -> Result<()> {
    // a fixed viewport we resize ourselves on resize events; the default asks
    // the terminal for its size on every frame
    let (w, h) = terminal::size()?;
    let mut term = Terminal::with_options(
        CrosstermBackend::new(io::stdout()),
        TerminalOptions {
            viewport: Viewport::Fixed(Rect::new(0, 0, w, h)),
        },
    )?;
    let mut focused = true;
    let mut last = Instant::now();
    while !app.quit {
        let fps = if app.snapshot.playing || app.snapshot.buffered_secs > 0.0 && !app.snapshot.paused {
            if focused { FPS_PLAYING } else { FPS_UNFOCUSED }
        } else {
            FPS_IDLE
        };
        let frame = Duration::from_secs_f32(1.0 / fps);
        let deadline = last + frame;
        // handle input until it's time for the next frame
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if !event::poll(left)? {
                break;
            }
            match event::read()? {
                Event::Key(k) if k.kind != KeyEventKind::Release => {
                    app.on_key(k);
                    if app.quit {
                        return Ok(());
                    }
                    // show what the key did now, not at the next idle tick
                    break;
                }
                Event::FocusGained => focused = true,
                Event::FocusLost => focused = false,
                // a resize redraws at once too
                Event::Resize(w, h) => {
                    term.resize(Rect::new(0, 0, w, h))?;
                    break;
                }
                _ => {}
            }
        }
        let now = Instant::now();
        let dt = (now - last).as_secs_f32().min(0.25);
        last = now;
        app.tick();
        // synchronized output keeps terminals from showing half-drawn frames
        let mut out = io::stdout();
        let _ = execute!(out, terminal::BeginSynchronizedUpdate);
        term.draw(|f| draw(f, app, dt))?;
        let _ = execute!(out, terminal::EndSynchronizedUpdate);
        let _ = out.flush();
    }
    Ok(())
}
