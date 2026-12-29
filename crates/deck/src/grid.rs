//! A fixed grid of terminal cells, one character and two colours each.
//!
//! Every screen is drawn into a grid the size of its tier and then copied
//! into the Ratatui buffer. Drawing in tier coordinates keeps the code next to
//! the mockup it came from, and the brushed grain stays put relative to the
//! deck wherever the deck is centred.

use std::collections::HashMap;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};
use unicode_normalization::UnicodeNormalization;
use unicode_width::UnicodeWidthChar;

use crate::text::clusters;

use crate::color::{Rgb, to256};

/// A cell colour. `Fg`, `Dim` and `Tb` are the terminal's own foreground, dim
/// text and background, used for everything outside the deck.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Col {
    Fg,
    Dim,
    Tb,
    C(Rgb),
}

impl Col {
    /// Blends two painted colours. Terminal colours can't be blended, so they
    /// come back unchanged, as in the mockup.
    pub fn mix(self, other: Col, t: f64) -> Col {
        match (self, other) {
            (Col::C(a), Col::C(b)) => Col::C(a.mix(b, t)),
            _ => self,
        }
    }
}

impl From<Rgb> for Col {
    fn from(c: Rgb) -> Col {
        Col::C(c)
    }
}

/// A colour to write, or `KEEP` to leave the cell's colour as it is.
#[derive(Clone, Copy)]
pub(crate) struct Paint(Option<Col>);

pub(crate) const KEEP: Paint = Paint(None);

impl From<Rgb> for Paint {
    fn from(c: Rgb) -> Paint {
        Paint(Some(Col::C(c)))
    }
}

impl From<Col> for Paint {
    fn from(c: Col) -> Paint {
        Paint(Some(c))
    }
}

pub(crate) const BOLD: u8 = 1;
pub(crate) const ITALIC: u8 = 2;

/// Marks the right half of a double width character.
const WIDE_TAIL: char = '\0';

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Cell {
    pub ch: char,
    pub fg: Col,
    pub bg: Col,
    pub at: u8,
}

const BLANK: Cell = Cell {
    ch: ' ',
    fg: Col::Fg,
    bg: Col::Tb,
    at: 0,
};

pub(crate) struct Grid {
    pub w: i32,
    pub h: i32,
    pub cells: Vec<Cell>,
    /// What follows a cell's character in the same cluster: combining marks
    /// and joined emoji. Rare, so kept apart from the cells.
    extra: Vec<(usize, String)>,
}

impl Grid {
    pub fn new(w: u16, h: u16) -> Grid {
        Grid {
            w: w as i32,
            h: h as i32,
            cells: vec![BLANK; w as usize * h as usize],
            extra: Vec::new(),
        }
    }

    pub fn ok(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.w && y < self.h
    }

    fn idx(&self, x: i32, y: i32) -> usize {
        (y * self.w + x) as usize
    }

    pub fn at(&self, x: i32, y: i32) -> &Cell {
        &self.cells[self.idx(x, y)]
    }

    pub fn at_mut(&mut self, x: i32, y: i32) -> &mut Cell {
        let i = self.idx(x, y);
        self.clear_extra(i);
        &mut self.cells[i]
    }

    fn clear_extra(&mut self, i: usize) {
        if !self.extra.is_empty() {
            self.extra.retain(|(at, _)| *at != i);
        }
    }

    /// The whole cluster drawn at a cell, when it's more than one character.
    fn symbol(&self, i: usize) -> Option<String> {
        let (_, rest) = self.extra.iter().find(|(at, _)| *at == i)?;
        Some(format!("{}{rest}", self.cells[i].ch))
    }

    /// Writes one character, keeping half of a wide character from being
    /// left behind on either side.
    fn set(&mut self, x: i32, y: i32, ch: char, fg: Paint, bg: Paint, at: u8) {
        let i = self.idx(x, y);
        self.clear_extra(i);
        let old = self.cells[i].ch;
        if old == WIDE_TAIL && x > 0 {
            self.cells[i - 1].ch = ' ';
        }
        if old.width() == Some(2) && x + 1 < self.w && self.cells[i + 1].ch == WIDE_TAIL {
            self.cells[i + 1].ch = ' ';
        }
        let c = &mut self.cells[i];
        c.ch = ch;
        if let Paint(Some(f)) = fg {
            c.fg = f;
        }
        if let Paint(Some(b)) = bg {
            c.bg = b;
        }
        c.at = at;
    }

    /// Writes a string from `x` and returns the column after it. Columns off
    /// the grid are skipped, like the mockup's `put`.
    pub fn put(&mut self, x: i32, y: i32, s: &str, fg: impl Into<Paint>, bg: impl Into<Paint>, at: u8) -> i32 {
        let (fg, bg) = (fg.into(), bg.into());
        if s.is_ascii() {
            for (k, b) in s.bytes().enumerate() {
                let xx = x + k as i32;
                if self.ok(xx, y) {
                    let ch = if b.is_ascii_control() { ' ' } else { b as char };
                    self.set(xx, y, ch, fg, bg, at);
                }
            }
            return x + s.len() as i32;
        }
        let owned: String;
        let s = if s.chars().any(|c| c.width() == Some(0)) {
            owned = s.nfc().collect();
            owned.as_str()
        } else {
            s
        };
        let mut xx = x;
        let mut last: Option<i32> = None;
        for (piece, w) in clusters(s) {
            let mut chars = piece.chars();
            let ch = chars.next().unwrap_or(' ');
            let rest = chars.as_str();
            if w == 0 {
                // a mark with no letter before it in this string joins whatever
                // was drawn just before, if that was ours
                if let Some(px) = last {
                    self.attach(px, y, piece);
                }
                continue;
            }
            match w {
                2 => {
                    if self.ok(xx, y) && self.ok(xx + 1, y) {
                        self.set(xx, y, ch, fg, bg, at);
                        self.set(xx + 1, y, WIDE_TAIL, fg, bg, at);
                        self.attach(xx, y, rest);
                        last = Some(xx);
                    } else if self.ok(xx, y) {
                        self.set(xx, y, ' ', fg, bg, at);
                        last = None;
                    }
                    xx += 2;
                }
                _ => {
                    if self.ok(xx, y) {
                        let printable = !ch.is_control();
                        self.set(xx, y, if printable { ch } else { ' ' }, fg, bg, at);
                        if printable {
                            self.attach(xx, y, rest);
                        }
                        last = Some(xx);
                    } else {
                        last = None;
                    }
                    xx += 1;
                }
            }
        }
        xx
    }

    /// Adds marks or joined characters to the cell at `(x, y)`.
    fn attach(&mut self, x: i32, y: i32, more: &str) {
        let more: String = more.chars().filter(|c| !c.is_control()).collect();
        if more.is_empty() || !self.ok(x, y) {
            return;
        }
        let i = self.idx(x, y);
        match self.extra.iter_mut().find(|(at, _)| *at == i) {
            Some((_, rest)) => rest.push_str(&more),
            None => self.extra.push((i, more)),
        }
    }

    /// Writes one character.
    pub fn put_ch(&mut self, x: i32, y: i32, ch: char, fg: impl Into<Paint>, bg: impl Into<Paint>, at: u8) {
        if self.ok(x, y) {
            self.set(x, y, ch, fg.into(), bg.into(), at);
        }
    }

    /// Fills a block with `bg`, resetting the text in it.
    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, bg: impl Into<Paint>) {
        let bg = bg.into();
        for r in 0..h {
            for c in 0..w {
                if self.ok(x + c, y + r) {
                    self.set(x + c, y + r, ' ', Paint(Some(Col::Fg)), bg, 0);
                }
            }
        }
    }

    /// Copies the top `rows` rows of `src` in with its corner at `(ox, oy)`.
    pub fn paste(&mut self, src: &Grid, ox: i32, oy: i32, rows: i32) {
        for y in 0..rows.min(src.h) {
            for x in 0..src.w {
                if self.ok(ox + x, oy + y) {
                    *self.at_mut(ox + x, oy + y) = *src.at(x, y);
                }
            }
        }
        for (i, more) in &src.extra {
            let (x, y) = (*i as i32 % src.w, *i as i32 / src.w);
            if y < rows && self.ok(ox + x, oy + y) {
                let at = self.idx(ox + x, oy + y);
                self.extra.push((at, more.clone()));
            }
        }
    }

    /// Redraws every symbol with ASCII, for fonts that lack the blocks and
    /// braille and for terminals that draw them double wide. Each pair of
    /// pixels becomes a space coloured with the blend of the two, so pictures
    /// lose half their rows but keep their shape. Letters in station text are left
    /// alone; its dashes, dots and symbols are redrawn like the deck's own.
    pub fn flatten_to_ascii(&mut self) {
        let mut redrawn = Vec::new();
        for (i, c) in self.cells.iter_mut().enumerate() {
            if c.ch.is_ascii() || c.ch == WIDE_TAIL {
                continue;
            }
            let was = c.ch;
            // how much of the cell the foreground covers, for the block elements
            let cover = match c.ch {
                '█' => Some(1.0),
                '▀' | '▄' => Some(0.5),
                '▘' | '▝' | '▖' | '▗' => Some(0.25),
                _ => None,
            };
            if let Some(k) = cover {
                c.bg = match (c.fg, c.bg) {
                    (Col::C(f), Col::C(b)) => Col::C(b.mix(f, k)),
                    // on the terminal's own background only a mostly covered cell shows
                    (f @ Col::C(_), _) if k >= 0.5 => f,
                    (_, b) => b,
                };
                c.ch = ' ';
                redrawn.push(i);
                continue;
            }
            c.ch = match c.ch {
                '\u{2800}'..='\u{28ff}' => {
                    let dots = c.ch as u32 - 0x2800;
                    // dots 1 2 4 5 are the top half of the cell, 3 6 7 8 the bottom
                    match (dots & 0x1b != 0, dots & 0xe4 != 0) {
                        (true, true) => ':',
                        (true, false) => '\'',
                        (false, true) => '.',
                        (false, false) => ' ',
                    }
                }
                '─' | '━' | '═' | '╼' | '╾' | '╌' | '╍' | '–' | '—' => '-',
                // half columns are bar segments and bezel edges, which read as strokes
                '│' | '┃' | '║' | '╎' | '╏' | '▌' | '▐' => '|',
                '\u{2500}'..='\u{257f}' => '+',
                '·' | '…' => '.',
                '↑' => '^',
                '↓' => 'v',
                '●' => '*',
                '○' => 'o',
                '×' => 'x',
                '▶' | '▸' => '>',
                '◀' | '«' => '<',
                '■' => '#',
                '‖' => '|',
                other => other,
            };
            if c.ch != was {
                redrawn.push(i);
            }
        }
        // a variation selector or mark that followed a redrawn symbol goes with it
        if !self.extra.is_empty() {
            self.extra.retain(|(at, _)| !redrawn.contains(at));
        }
    }

    /// Darkens everything already drawn, for the keys overlay.
    pub fn dim_all(&mut self, k: f64) {
        let black = Col::C(Rgb(0, 0, 0));
        for c in &mut self.cells {
            c.fg = match c.fg {
                Col::Fg => Col::Dim,
                f @ Col::C(_) => f.mix(black, k),
                f => f,
            };
            if let Col::C(_) = c.bg {
                c.bg = c.bg.mix(black, k);
            }
            c.at = 0;
        }
    }

    /// The characters of one row, for tests.
    #[cfg(test)]
    pub fn row_text(&self, y: i32) -> String {
        (0..self.w)
            .map(|x| match self.at(x, y).ch {
                WIDE_TAIL => String::new(),
                c => self.symbol(self.idx(x, y)).unwrap_or_else(|| c.to_string()),
            })
            .collect()
    }

    /// Copies the grid into `buf` with its top left corner at `(ox, oy)`,
    /// skipping anything outside `clip`.
    pub fn blit(&self, buf: &mut Buffer, ox: i32, oy: i32, clip: Rect, quant: bool, cache: &mut Quantizer) {
        let clip = clip.intersection(buf.area);
        for y in 0..self.h {
            let by = oy + y;
            if by < clip.top() as i32 || by >= clip.bottom() as i32 {
                continue;
            }
            for x in 0..self.w {
                let bx = ox + x;
                if bx < clip.left() as i32 || bx >= clip.right() as i32 {
                    continue;
                }
                let c = self.at(x, y);
                let cell = &mut buf[(bx as u16, by as u16)];
                cell.reset();
                let mut modifier = Modifier::empty();
                if c.ch == WIDE_TAIL {
                    cell.bg = cache.color(c.bg, quant);
                    continue;
                }
                // a wide character that would hang off the clip edge becomes a space
                if c.ch.width() == Some(2) && bx + 1 >= clip.right() as i32 {
                    cell.set_char(' ');
                } else if let Some(sym) = self.symbol(self.idx(x, y)) {
                    cell.set_symbol(&sym);
                } else {
                    cell.set_char(c.ch);
                }
                cell.fg = cache.color(c.fg, quant);
                cell.bg = cache.color(c.bg, quant);
                if c.fg == Col::Dim {
                    modifier |= Modifier::DIM;
                }
                if c.at & BOLD != 0 {
                    modifier |= Modifier::BOLD;
                }
                if c.at & ITALIC != 0 {
                    modifier |= Modifier::ITALIC;
                }
                cell.modifier = modifier;
            }
        }
    }
}

/// Maps painted colours to Ratatui colours, remembering 256 colour lookups
/// since the Lab search is the slow part.
#[derive(Default)]
pub(crate) struct Quantizer {
    seen: HashMap<Rgb, u8>,
}

impl Quantizer {
    pub fn color(&mut self, c: Col, quant: bool) -> Color {
        match c {
            Col::Fg | Col::Dim | Col::Tb => Color::Reset,
            Col::C(rgb) if quant => Color::Indexed(self.index(rgb)),
            Col::C(Rgb(r, g, b)) => Color::Rgb(r, g, b),
        }
    }

    pub fn index(&mut self, c: Rgb) -> u8 {
        if self.seen.len() > 4096 {
            // a long session can see many blended shades; start over rather than grow
            self.seen.clear();
        }
        *self.seen.entry(c).or_insert_with(|| to256(c))
    }
}
