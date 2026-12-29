//! The 3 by 5 dot-matrix font, shared by the station name and the counter.

use unicode_normalization::UnicodeNormalization;

use crate::grid::{Col, Grid, KEEP};

pub(crate) type Glyph = [&'static str; 5];

pub(crate) const SPACE: Glyph = ["...", "...", "...", "...", "..."];

pub(crate) fn glyph(c: char) -> Option<Glyph> {
    Some(match c {
        ' ' => SPACE,
        '0' => ["###", "#.#", "#.#", "#.#", "###"],
        '1' => [".#.", "##.", ".#.", ".#.", "###"],
        '2' => ["###", "..#", "###", "#..", "###"],
        '3' => ["###", "..#", ".##", "..#", "###"],
        '4' => ["#.#", "#.#", "###", "..#", "..#"],
        '5' => ["###", "#..", "###", "..#", "###"],
        '6' => ["###", "#..", "###", "#.#", "###"],
        '7' => ["###", "..#", "..#", ".#.", ".#."],
        '8' => ["###", "#.#", "###", "#.#", "###"],
        '9' => ["###", "#.#", "###", "..#", "###"],
        'A' => [".#.", "#.#", "###", "#.#", "#.#"],
        'B' => ["##.", "#.#", "##.", "#.#", "##."],
        'C' => [".##", "#..", "#..", "#..", ".##"],
        'D' => ["##.", "#.#", "#.#", "#.#", "##."],
        'E' => ["###", "#..", "##.", "#..", "###"],
        'F' => ["###", "#..", "##.", "#..", "#.."],
        'G' => [".##", "#..", "#.#", "#.#", ".##"],
        'H' => ["#.#", "#.#", "###", "#.#", "#.#"],
        'I' => ["###", ".#.", ".#.", ".#.", "###"],
        'J' => ["..#", "..#", "..#", "#.#", ".#."],
        'K' => ["#.#", "#.#", "##.", "#.#", "#.#"],
        'L' => ["#..", "#..", "#..", "#..", "###"],
        'M' => ["#.#", "###", "###", "#.#", "#.#"],
        'N' => ["##.", "#.#", "#.#", "#.#", "#.#"],
        'O' => [".#.", "#.#", "#.#", "#.#", ".#."],
        'P' => ["##.", "#.#", "##.", "#..", "#.."],
        'Q' => [".#.", "#.#", "#.#", "##.", ".##"],
        'R' => ["##.", "#.#", "##.", "#.#", "#.#"],
        'S' => [".##", "#..", ".#.", "..#", "##."],
        'T' => ["###", ".#.", ".#.", ".#.", ".#."],
        'U' => ["#.#", "#.#", "#.#", "#.#", "###"],
        'V' => ["#.#", "#.#", "#.#", "#.#", ".#."],
        'W' => ["#.#", "#.#", "###", "###", "#.#"],
        'X' => ["#.#", "#.#", ".#.", "#.#", "#.#"],
        'Y' => ["#.#", "#.#", ".#.", ".#.", ".#."],
        'Z' => ["###", "..#", ".#.", "#..", "###"],
        '-' => ["...", "...", "###", "...", "..."],
        '.' => ["...", "...", "...", "...", ".#."],
        ':' => ["...", ".#.", "...", ".#.", "..."],
        '/' => ["..#", "..#", ".#.", "#..", "#.."],
        '+' => ["...", ".#.", "###", ".#.", "..."],
        '\'' => [".#.", ".#.", "...", "...", "..."],
        '&' => [".#.", "#.#", ".#.", "#.#", ".##"],
        '!' => [".#.", ".#.", ".#.", "...", ".#."],
        _ => return None,
    })
}

pub(crate) fn digit(d: u32) -> Glyph {
    glyph(char::from_digit(d % 10, 10).unwrap_or('0')).unwrap_or(SPACE)
}

/// Accents are stripped for this display only: there's no room for them.
fn big_norm(s: &str) -> String {
    s.nfd()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .flat_map(char::to_uppercase)
        .collect()
}

/// A name the font can't spell, like one in Cyrillic or Japanese, which falls
/// back to a plain bold line.
pub(crate) fn needs_fallback(s: &str) -> bool {
    big_norm(s).chars().any(|c| glyph(c).is_none() && c.is_alphabetic())
}

/// Columns of dots, five tall, with `None` for the gap after each character.
pub(crate) type Columns = Vec<Option<[bool; 5]>>;

pub(crate) fn big_cols(text: &str) -> Columns {
    let mut cols = Vec::new();
    for c in big_norm(text).chars() {
        let gl = glyph(c).unwrap_or(SPACE);
        for x in 0..3 {
            let mut col = [false; 5];
            for (r, row) in gl.iter().enumerate() {
                col[r] = row.as_bytes()[x] == b'#';
            }
            cols.push(Some(col));
        }
        cols.push(None);
    }
    cols.pop();
    cols
}

/// Draws dot-matrix text three rows tall, two dots a cell. Unlit dots show in
/// `ghost` so every character cell reads, like a real VFD.
#[allow(clippy::too_many_arguments)]
pub(crate) fn big_text(
    g: &mut Grid,
    x: i32,
    y: i32,
    w: i32,
    cols: &Columns,
    fg: Col,
    ghost: Col,
    glass: Col,
    off: usize,
) {
    const BLANK: [bool; 5] = [false; 5];
    for c in 0..w.max(0) {
        let k = c as usize + off;
        let col = if k < cols.len() {
            cols[k]
        } else if k % 4 == 3 {
            None
        } else {
            Some(BLANK)
        };
        for r in 0..3 {
            let Some(col) = col else {
                g.put(x + c, y + r, " ", KEEP, glass, 0);
                continue;
            };
            let tc = if col[r as usize * 2] { fg } else { ghost };
            let bc = if r == 2 {
                glass
            } else if col[r as usize * 2 + 1] {
                fg
            } else {
                ghost
            };
            if tc == bc {
                g.put(x + c, y + r, " ", KEEP, tc, 0);
            } else {
                g.put(x + c, y + r, "▀", tc, bc, 0);
            }
        }
    }
}

/// The widest run of whole characters that fits in `w` columns.
pub(crate) fn big_fit(w: i32) -> i32 {
    ((w + 1) / 4) * 4 - 1
}

/// Scroll offset in columns: a whole character at a time, 3 a second, with a
/// 2.5 s hold at each end.
pub(crate) fn big_scroll(total: usize, w: i32, t: f64) -> usize {
    let w = w.max(0) as usize;
    if total <= w {
        return 0;
    }
    let chars = (total - w).div_ceil(4) as f64;
    let (speed, pause) = (3.0, 2.5);
    let cyc = chars / speed + pause * 2.0;
    (((t % cyc) - pause) * speed).clamp(0.0, chars).floor() as usize * 4
}
