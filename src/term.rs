//! What the terminal can do and what it looks like: colour depth, and
//! whether its background is light or dark, which picks the deck's finish.

use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    TrueColor,
    Ansi256,
}

/// Truecolor only when the terminal says so; everything else gets 256,
/// which covers macOS Terminal.app.
pub fn colour_depth() -> Depth {
    let colorterm = std::env::var("COLORTERM").unwrap_or_default().to_ascii_lowercase();
    if colorterm == "truecolor" || colorterm == "24bit" {
        Depth::TrueColor
    } else {
        Depth::Ansi256
    }
}

/// Is the terminal background light? `None` when we can't tell.
///
/// Asks with OSC 11 first and falls back to COLORFGBG. Must run before the
/// event loop starts reading input, since the answer arrives on the tty.
pub fn background_is_light() -> Option<bool> {
    query_osc11(Duration::from_millis(100)).or_else(colorfgbg)
}

fn colorfgbg() -> Option<bool> {
    let v = std::env::var("COLORFGBG").ok()?;
    let bg: u8 = v.rsplit(';').next()?.parse().ok()?;
    Some(matches!(bg, 7 | 9..=15))
}

/// Parse an OSC 11 reply like `ESC ] 11 ; rgb:ffff/fefe/f0f0 BEL`.
fn parse_osc11(reply: &[u8]) -> Option<bool> {
    let text = String::from_utf8_lossy(reply);
    // most terminals say rgb:, a few send rgba: with an alpha we can ignore
    let start = match text.find("rgba:") {
        Some(i) => i + 5,
        None => text.find("rgb:")? + 4,
    };
    let body: String = text[start..]
        .chars()
        .take_while(|c| c.is_ascii_hexdigit() || *c == '/')
        .collect();
    let parts: Vec<f32> = body
        .split('/')
        .take(3)
        .map(|h| {
            let max = (1u32 << (4 * h.len().clamp(1, 4))) - 1;
            u32::from_str_radix(h, 16).map(|v| v as f32 / max as f32)
        })
        .collect::<Result<_, _>>()
        .ok()?;
    if parts.len() != 3 {
        return None;
    }
    let lum = 0.2126 * parts[0] + 0.7152 * parts[1] + 0.0722 * parts[2];
    Some(lum > 0.5)
}

#[cfg(unix)]
fn query_osc11(timeout: Duration) -> Option<bool> {
    use std::fs::OpenOptions;
    use std::io::{Read, Write};
    use std::os::fd::AsRawFd;
    use std::time::Instant;

    let mut tty = OpenOptions::new().read(true).write(true).open("/dev/tty").ok()?;
    let was_raw = crossterm::terminal::is_raw_mode_enabled().unwrap_or(false);
    if !was_raw {
        crossterm::terminal::enable_raw_mode().ok()?;
    }
    // DA1 after the question: every terminal answers it, so a terminal that
    // ignores OSC 11 still tells us it's done and we don't sit out the timeout
    let ok = tty
        .write_all(b"\x1b]11;?\x1b\\\x1b[c")
        .and_then(|_| tty.flush())
        .is_ok();
    // anything typed before the reply arrives is read here too and lost;
    // there's no portable way to give it back, and it's 100 ms at startup
    let mut reply = Vec::new();
    let deadline = Instant::now() + timeout;
    while ok && reply.len() < 4096 {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        let mut pfd = libc::pollfd {
            fd: tty.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one valid pollfd for an fd we own, for the duration of the call
        let ready = unsafe { libc::poll(&mut pfd, 1, left.as_millis().max(1) as libc::c_int) };
        if ready <= 0 {
            break;
        }
        let mut buf = [0u8; 256];
        match tty.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => reply.extend_from_slice(&buf[..n]),
        }
        // the DA1 answer ends with 'c'
        if reply.windows(2).any(|w| w[0] == b'[' && w[1] == b'?') && reply.ends_with(b"c") {
            break;
        }
    }
    if !was_raw {
        let _ = crossterm::terminal::disable_raw_mode();
    }
    parse_osc11(&reply)
}

#[cfg(not(unix))]
fn query_osc11(_timeout: Duration) -> Option<bool> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_replies() {
        assert_eq!(parse_osc11(b"\x1b]11;rgb:ffff/ffff/ffff\x07\x1b[?62;22c"), Some(true));
        assert_eq!(parse_osc11(b"\x1b]11;rgb:1212/1313/1414\x1b\\"), Some(false));
        assert_eq!(parse_osc11(b"\x1b]11;rgb:f4/f3/ef\x07"), Some(true));
        assert_eq!(parse_osc11(b"\x1b[?62;22c"), None);
        assert_eq!(parse_osc11(b"\x1b]11;rgba:ffff/ffff/ffff/ffff\x07"), Some(true));
    }
}
