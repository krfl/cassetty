mod app;
mod audio;
mod config;
mod directory;
mod meters;
mod net;
mod term;
mod titles;
mod ui;
mod view;

use std::time::Duration;

use anyhow::Result;
use clap::{Parser, Subcommand};

pub const USER_AGENT: &str = concat!(
    "cassetty/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/krfl/cassetty)"
);

#[derive(Parser)]
#[command(version, about = "An internet radio player that looks like a portable cassette deck")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Play a stream url without the deck, printing what happens. Handy for testing a station.
    Play {
        url: String,
        /// Stop after this many seconds
        #[arg(long, default_value_t = 30)]
        secs: u64,
        /// Volume in dB, 0 is full and -60 is silent
        #[arg(long, default_value_t = -18.0, allow_negative_numbers = true)]
        volume: f32,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Some(Command::Play { url, secs, volume }) => play_headless(&url, secs, volume),
        None => run_deck(),
    }
}

fn run_deck() -> Result<()> {
    let cfg = config::load_config();
    // ask the terminal what it looks like before anything reads input
    let light = match cfg.finish {
        config::FinishSetting::Auto => term::background_is_light(),
        _ => None,
    };
    let player = audio::Player::new()?;
    let app = app::App::new(player, cfg.finish, light);
    let ascii = cfg.ascii || env_on(std::env::var("CASSETTY_ASCII").ok().as_deref());
    let mut screen = view::Screen::new(term::colour_depth(), ascii);
    ui::run(app, |f, app, dt| screen.draw(f, app, dt))
}

/// An environment switch is on when it's set to anything but nothing, 0,
/// false, no or off.
fn env_on(value: Option<&str>) -> bool {
    value.is_some_and(|v| {
        !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "" | "0" | "false" | "no" | "off"
        )
    })
}

fn play_headless(url: &str, secs: u64, volume: f32) -> Result<()> {
    let mut player = audio::Player::new()?;
    player.set_volume_db(volume, false);
    println!("device rate {} Hz", player.device_rate());
    player.play(url);
    let mut last = String::new();
    for _ in 0..secs * 4 {
        std::thread::sleep(Duration::from_millis(250));
        player.tick();
        // drain the tap so it doesn't fill up
        let n = player.tap().slots();
        if let Ok(c) = player.tap().read_chunk(n) {
            c.commit_all();
        }
        let s = player.snapshot();
        let line = format!(
            "{:?} | {} {} Hz {}ch {} kbps | buffer {:.1} s | {} | listened {:.0} s | {:.1} kB/s | {}",
            s.info.link,
            s.info.codec.map(|c| c.label()).unwrap_or("-"),
            s.info.rate,
            s.info.channels,
            s.info.bitrate.map(|b| b.to_string()).unwrap_or("-".into()),
            s.buffered_secs,
            if s.playing { "playing" } else { "waiting" },
            s.listened_secs,
            s.info.throughput / 1000.0,
            s.info.title.as_deref().unwrap_or("(no title)"),
        );
        if line != last {
            println!("{line}");
            last = line;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::env_on;

    #[test]
    fn reads_environment_switches() {
        for on in ["1", "true", "yes", "anything"] {
            assert!(env_on(Some(on)), "{on}");
        }
        for off in ["", "0", "false", "No", " off "] {
            assert!(!env_on(Some(off)), "{off:?}");
        }
        assert!(!env_on(None));
    }
}
