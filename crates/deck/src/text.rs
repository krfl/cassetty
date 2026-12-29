//! Text fitting, measured in terminal columns.

use std::borrow::Cow;

use unicode_width::UnicodeWidthChar;

use crate::color::jround;

fn char_width(c: char) -> usize {
    c.width().unwrap_or(1)
}

const ZWJ: char = '\u{200d}';

/// Emoji skin tone modifiers ride on the emoji before them.
fn is_skin_tone(c: char) -> bool {
    ('\u{1f3fb}'..='\u{1f3ff}').contains(&c)
}

/// Splits text into what a terminal draws in one place: a character plus
/// the combining marks after it (Thai vowels, Devanagari matras), and emoji
/// joined with zero-width joiners. Yields each piece with its width in
/// columns, which is the width of the character it starts with. A mark with
/// nothing before it comes out on its own with width 0.
pub(crate) fn clusters(s: &str) -> impl Iterator<Item = (&str, usize)> {
    let mut rest = s;
    std::iter::from_fn(move || {
        let mut chars = rest.char_indices();
        let (_, first) = chars.next()?;
        let mut end = first.len_utf8();
        let mut joined = first == ZWJ;
        for (i, c) in chars {
            if joined || c.width() == Some(0) || is_skin_tone(c) {
                joined = c == ZWJ;
                end = i + c.len_utf8();
            } else {
                break;
            }
        }
        let (piece, tail) = rest.split_at(end);
        rest = tail;
        let w = if first.width() == Some(0) { 0 } else { char_width(first) };
        Some((piece, w))
    })
}

/// Display width in columns.
pub(crate) fn width(s: &str) -> usize {
    if s.is_ascii() {
        return s.len();
    }
    clusters(s).map(|(_, w)| w).sum()
}

/// Shortens `s` to `n` columns, ending in an ellipsis when it had to cut.
pub(crate) fn cut(s: &str, n: usize) -> Cow<'_, str> {
    if width(s) <= n {
        return Cow::Borrowed(s);
    }
    let room = n.saturating_sub(1);
    let mut out = String::new();
    let mut w = 0;
    for (piece, cw) in clusters(s) {
        if w + cw > room {
            break;
        }
        w += cw;
        out.push_str(piece);
    }
    out.push('…');
    Cow::Owned(out)
}

/// `cut` with a signed width, since layout sums can go negative on odd sizes.
pub(crate) fn cut_i(s: &str, n: i32) -> Cow<'_, str> {
    cut(s, n.max(0) as usize)
}

pub(crate) fn pad_r(s: &str, n: usize) -> String {
    let s = cut(s, n);
    let fill = n.saturating_sub(width(&s));
    format!("{s}{}", " ".repeat(fill))
}

pub(crate) fn pad_l(s: &str, n: usize) -> String {
    let s = cut(s, n);
    let fill = n.saturating_sub(width(&s));
    format!("{}{s}", " ".repeat(fill))
}

pub(crate) fn center(s: &str, n: usize) -> String {
    let s = cut(s, n);
    let w = width(&s);
    let l = n.saturating_sub(w) / 2;
    let r = n.saturating_sub(w + l);
    format!("{}{s}{}", " ".repeat(l), " ".repeat(r))
}

/// The window of `s` to show in `n` columns at time `t`: hold, scroll at
/// `speed` columns a second, hold again and start over.
pub(crate) fn marquee(s: &str, n: usize, t: f64, speed: f64, pause: f64) -> String {
    let total = width(s);
    if total <= n {
        return pad_r(s, n);
    }
    let span = (total - n) as f64;
    let cyc = span / speed + pause * 2.0;
    let off = (((t % cyc) - pause) * speed).clamp(0.0, span).floor() as usize;
    // walk to column `off`, then take `n` columns
    let mut col = 0;
    let mut out = String::new();
    let mut w = 0;
    for (piece, cw) in clusters(s) {
        if col < off {
            col += cw;
            continue;
        }
        if w + cw > n {
            break;
        }
        w += cw;
        out.push_str(piece);
    }
    out.push_str(&" ".repeat(n - w));
    out
}

/// 1204 as "1,204".
pub(crate) fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Seconds as h:mm:ss, wrapping at 9:59:59 like the counter.
pub(crate) fn hms(s: f64) -> String {
    let s = s.max(0.0).floor() as u64;
    format!("{}:{:02}:{:02}", (s / 3600) % 10, (s / 60) % 60, s % 60)
}

/// Seconds held, for the five-cell buffer readouts: one decimal, or none
/// once there are ten seconds or more so "10 s" still fits.
pub(crate) fn buffer_secs(v: f64) -> String {
    if v >= 9.95 {
        format!("{:.0} s", v)
    } else {
        format!("{} s", fixed1(v))
    }
}

/// One decimal, rounding halves up like JavaScript's `toFixed`.
pub(crate) fn fixed1(v: f64) -> String {
    let tenths = jround(v * 10.0);
    let tenths = if tenths == 0.0 { 0.0 } else { tenths };
    let neg = tenths < 0.0;
    let a = tenths.abs() as u64;
    format!("{}{}.{}", if neg { "-" } else { "" }, a / 10, a % 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_marks_and_joined_emoji_together() {
        let thai = "วิทยุ";
        let pieces: Vec<_> = clusters(thai).collect();
        assert_eq!(pieces, vec![("วิ", 1), ("ท", 1), ("ยุ", 1)]);
        assert_eq!(width(thai), 3);
        let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} FM";
        assert_eq!(width(family), 5);
        assert_eq!(clusters(family).next().unwrap().1, 2);
        // cutting never strands a mark without its letter
        assert_eq!(cut("วิทยุไทย", 3), "วิท…");
        assert_eq!(width("नमस्ते"), 4);
    }

    #[test]
    fn cut_and_pad() {
        assert_eq!(cut("KEXP 90.3 FM", 6), "KEXP …");
        assert_eq!(cut("KEXP", 6), "KEXP");
        assert_eq!(pad_l("6.2 s", 7), "  6.2 s");
        assert_eq!(center("ab", 5), " ab  ");
        assert_eq!(cut("日本語", 4), "日…");
    }

    #[test]
    fn numbers() {
        assert_eq!(thousands(1204), "1,204");
        assert_eq!(thousands(412), "412");
        assert_eq!(thousands(1234567), "1,234,567");
        assert_eq!(hms(2537.4), "0:42:17");
        assert_eq!(fixed1(6.25), "6.3");
        assert_eq!(buffer_secs(6.25), "6.3 s");
        assert_eq!(buffer_secs(10.0), "10 s");
        assert_eq!(fixed1(0.04), "0.0");
        assert_eq!(fixed1(-0.04), "0.0");
    }

    #[test]
    fn marquee_holds_then_scrolls() {
        assert_eq!(marquee("abcdef", 4, 0.0, 4.0, 2.0), "abcd");
        assert_eq!(marquee("abcdef", 4, 2.5, 4.0, 2.0), "cdef");
    }
}
