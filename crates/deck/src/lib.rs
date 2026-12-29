//! The portable deck renderer for cassetty.
//!
//! The app owns everything true: what's playing, the levels, the buffer. This
//! crate owns everything you see. Each frame the app builds a [`Frame`],
//! calls [`Deck::update`] with the time since the last one and then one of
//! the render methods with the area to draw in.
//!
//! ```
//! use cassetty_deck::{hints, Deck, Frame, Lamps, LinkLamp, Levels, ListContext, PlayState, Station, Track};
//! use ratatui::{buffer::Buffer, layout::Rect};
//!
//! let station = Station { name: "KEXP 90.3 FM".into(), ..Default::default() };
//! let mut deck = Deck::new();
//!
//! // once a frame, at about 30 fps
//! let frame = Frame {
//!     list: Some(ListContext { name: "STARTER PICKS", position: 1, total: 14, names: &[] }),
//!     play: PlayState::Playing,
//!     track: Track::Title { artist: Some("Khruangbin"), title: "Maria También" },
//!     stereo: true,
//!     lamps: Lamps { link: LinkLamp::On, ..Lamps::default() },
//!     buffer_secs: 6.2,
//!     listened_secs: 2537.0,
//!     levels: Levels { rms_dbfs: [-15.0, -14.0], ..Levels::default() },
//!     hints: hints::DECK_PLAYING,
//!     clock: 12.5,
//!     ..Frame::new(&station)
//! };
//! deck.update(&frame, 1.0 / 30.0);
//! let area = Rect::new(0, 0, 100, 30);
//! let mut buf = Buffer::empty(area);
//! deck.render(&frame, area, &mut buf);
//! assert_eq!(cassetty_deck::tier_for(area), cassetty_deck::Tier::Full);
//! ```
//!
//! On calibration: the needles read 0 VU at
//! [`VU_REFERENCE_DBFS`] RMS and pin at +3 VU. The speaker cones on the wide
//! deck treat spectrum bands at [`SPECTRUM_FLOOR_DBFS`] as silent and at
//! [`SPECTRUM_CEILING_DBFS`] as full.

mod color;
mod dots;
mod font;
mod glyphs;
mod grid;
pub mod hints;
mod model;
mod motion;
mod parts;
mod scene;
mod screens;
mod speaker;
mod text;
mod window;

#[cfg(test)]
mod tests;

use std::cell::{Cell, RefCell};

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

pub use color::{BLACK, Palette, Rgb, SILVER, index_rgb, to256};
pub use model::{
    BANDS, Band, BufferLamp, Codec, ColorDepth, FindRow, FindStatus, FindView, Finish, Frame, Hint, IcyLamp, IcyTitles,
    Lamps, Levels, LinkLamp, ListContext, Look, PlayState, SheetView, Station, Track,
};
pub use motion::{REWIND_SECS, SPECTRUM_CEILING_DBFS, SPECTRUM_FLOOR_DBFS, VU_REFERENCE_DBFS};

use grid::{Grid, Quantizer};
use motion::Motion;
use scene::Scene;
use speaker::SpeakerCache;
use window::{GEOM_L, GEOM_M, GEOM_S, GEOM_XL, Geom, WindowCache};

/// The fixed layouts. The deck picks the largest that fits and centres it;
/// it never stretches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tier {
    /// Under 60 by 18: just the display, three rows or one.
    Mini,
    /// 60 by 18, the tmux pane: lid meter, three line display.
    Pane,
    /// 80 by 24: needles at 17 by 6, no cheeks.
    Standard,
    /// 100 by 30: the full deck between walnut cheeks.
    Full,
    /// 120 by 35: bigger meters and window, name and spectrum at once.
    Large,
    /// 184 by 35: the large deck with a tuner dial, between two speakers.
    Wide,
}

impl Tier {
    /// The largest tier that fits in `width` by `height`.
    pub fn for_size(width: u16, height: u16) -> Tier {
        if width >= 184 && height >= 35 {
            Tier::Wide
        } else if width >= 120 && height >= 35 {
            Tier::Large
        } else if width >= 100 && height >= 30 {
            Tier::Full
        } else if width >= 80 && height >= 24 {
            Tier::Standard
        } else if width >= 60 && height >= 18 {
            Tier::Pane
        } else {
            Tier::Mini
        }
    }

    /// The cells the tier's layout covers, for an area of `width` by `height`.
    /// Fixed for every tier but mini, which takes up to 60 columns and three
    /// rows of what it's given.
    pub fn size(self, width: u16, height: u16) -> (u16, u16) {
        match self {
            Tier::Wide => (184, 35),
            Tier::Large => (120, 35),
            Tier::Full => (100, 30),
            Tier::Standard => (80, 24),
            Tier::Pane => (60, 18),
            Tier::Mini => (width.min(60), height.min(3)),
        }
    }

    fn geom(self) -> &'static Geom {
        match self {
            Tier::Wide | Tier::Large => &GEOM_XL,
            Tier::Full | Tier::Mini => &GEOM_L,
            Tier::Standard => &GEOM_M,
            Tier::Pane => &GEOM_S,
        }
    }
}

/// The largest tier that fits in `area`.
pub fn tier_for(area: Rect) -> Tier {
    Tier::for_size(area.width, area.height)
}

/// Columns the small find or sheet takes beside the deck, gap included.
const SIDE_W: u16 = 62;

/// The deck that stays up with find or the sheet open beside it, when `area`
/// has room for both.
fn beside(area: Rect) -> Option<Tier> {
    if area.width >= 120 + SIDE_W && area.height >= 35 {
        Some(Tier::Large)
    } else if area.width >= 100 + SIDE_W && area.height >= 30 {
        Some(Tier::Full)
    } else {
        None
    }
}

/// The layout find and the sheet use in `area`. They only come at 100 by 30,
/// 60 by 18 and mini. From 162 by 30 the small one opens beside the deck,
/// and below that they take the deck's place.
pub fn face_tier(area: Rect) -> Tier {
    if beside(area).is_some() {
        return Tier::Pane;
    }
    match tier_for(area) {
        Tier::Wide | Tier::Large | Tier::Full => Tier::Full,
        Tier::Standard | Tier::Pane => Tier::Pane,
        Tier::Mini => Tier::Mini,
    }
}

/// Rows of results find shows at once in `area`, for paging.
pub fn find_page_rows(area: Rect) -> usize {
    match face_tier(area) {
        Tier::Mini => (area.height.min(3) as usize).saturating_sub(1).max(1),
        Tier::Pane => screens::find::ROWS_S,
        _ => screens::find::ROWS_L,
    }
}

/// Holds what the deck needs between frames: needle and meter physics, reel
/// angles, the rewind and the cached window and speaker pixels.
pub struct Deck {
    motion: Motion,
    // the tier last drawn, since reel speed depends on the window's geometry
    tier: Cell<Tier>,
    window: RefCell<WindowCache>,
    speakers: RefCell<SpeakerCache>,
    colors: RefCell<Quantizer>,
}

impl Default for Deck {
    fn default() -> Deck {
        Deck::new()
    }
}

impl Deck {
    pub fn new() -> Deck {
        Deck {
            motion: Motion::default(),
            tier: Cell::new(Tier::Full),
            window: RefCell::new(WindowCache::default()),
            speakers: RefCell::new(SpeakerCache::default()),
            colors: RefCell::new(Quantizer::default()),
        }
    }

    /// Advances the motion by `dt` seconds. Call once per frame before
    /// rendering. Steps longer than 0.1 s are clamped.
    pub fn update(&mut self, frame: &Frame, dt: f32) {
        let geom = self.tier.get().geom();
        self.motion.update(frame, dt as f64, geom);
    }

    /// The deck is winding back after a station change.
    pub fn is_rewinding(&self) -> bool {
        self.motion.rewinding()
    }

    /// Nothing would change on screen if the frame stayed the same, so the
    /// app can stop redrawing until something does. This covers the deck
    /// only: find's cursor blinks on the clock, so keep drawing while find
    /// is open with the field in use.
    pub fn is_still(&self, frame: &Frame) -> bool {
        self.motion.is_still(frame)
    }

    /// Draws the deck.
    pub fn render(&self, frame: &Frame, area: Rect, buf: &mut Buffer) {
        self.draw(frame, area, buf, |g, sc, tier| match tier {
            Tier::Wide => screens::deck::main_wide(g, sc),
            Tier::Large => screens::deck::main_xl(g, sc),
            Tier::Full => screens::deck::main_l(g, sc),
            Tier::Standard => screens::deck::main_m(g, sc),
            Tier::Pane => screens::deck::main_s(g, sc),
            Tier::Mini => screens::deck::mini(g, sc),
        });
    }

    /// Draws find in place of the deck's face.
    pub fn render_find(&self, frame: &Frame, view: &FindView, area: Rect, buf: &mut Buffer) {
        self.draw_face(frame, area, buf, |g, sc, tier| match tier {
            Tier::Full => screens::find::find_l(g, sc, view),
            Tier::Pane => screens::find::find_s(g, sc, view),
            _ => screens::find::find_mini(g, sc, view),
        });
    }

    /// Draws the station sheet in place of the deck's face.
    pub fn render_sheet(&self, frame: &Frame, view: &SheetView, area: Rect, buf: &mut Buffer) {
        self.draw_face(frame, area, buf, |g, sc, tier| match tier {
            Tier::Full => screens::sheet::sheet_l(g, sc, view),
            Tier::Pane => screens::sheet::sheet_s(g, sc, view),
            _ => screens::sheet::sheet_mini(g, sc, view),
        });
    }

    /// Draws the keys over the dimmed deck.
    pub fn render_keys(&self, frame: &Frame, area: Rect, buf: &mut Buffer) {
        use screens::keys;
        self.draw(frame, area, buf, |g, sc, tier| match tier {
            Tier::Wide => {
                screens::deck::main_wide(g, sc);
                g.dim_all(keys::DIM);
                keys::keys_box(g, sc, 59, 6);
            }
            Tier::Large => {
                screens::deck::main_xl(g, sc);
                g.dim_all(keys::DIM);
                keys::keys_box(g, sc, 27, 6);
            }
            Tier::Full => {
                screens::deck::main_l(g, sc);
                g.dim_all(keys::DIM);
                keys::keys_box(g, sc, 17, 3);
            }
            Tier::Standard => {
                screens::deck::main_m(g, sc);
                g.dim_all(keys::DIM);
                keys::keys_box(g, sc, 7, 0);
            }
            Tier::Pane => {
                screens::deck::main_s(g, sc);
                g.dim_all(keys::DIM);
                keys::keys_box_s(g, sc);
            }
            Tier::Mini => keys::keys_mini(g, sc),
        });
    }

    /// Find and the sheet with the deck: beside it when there's room,
    /// otherwise in place of its face.
    fn draw_face(&self, frame: &Frame, area: Rect, buf: &mut Buffer, draw: impl FnOnce(&mut Grid, &Scene, Tier)) {
        let Some(deck) = beside(area) else {
            return self.draw_as(frame, area, buf, face_tier(area), draw);
        };
        self.present(frame, area, buf, deck, |sc, area| {
            let (dw, dh) = deck.size(area.width, area.height);
            let mut g = Grid::new(dw + SIDE_W, dh);
            match deck {
                Tier::Large => screens::deck::deck_xl(&mut g, sc, 0, false),
                _ => screens::deck::front_l(&mut g, sc),
            }
            // the small layout without its hint row, level with the middle of the deck
            let mut side = Grid::new(60, 18);
            draw(&mut side, sc, Tier::Pane);
            let body_rows = dh as i32 - 4;
            g.paste(&side, dw as i32 + 2, 1 + (body_rows - 17) / 2, 17);
            scene::footer(&mut g, sc, dh as i32 - 2);
            g
        });
    }

    fn draw(&self, frame: &Frame, area: Rect, buf: &mut Buffer, draw: impl FnOnce(&mut Grid, &Scene, Tier)) {
        self.draw_as(frame, area, buf, tier_for(area), draw);
    }

    fn draw_as(
        &self,
        frame: &Frame,
        area: Rect,
        buf: &mut Buffer,
        tier: Tier,
        draw: impl FnOnce(&mut Grid, &Scene, Tier),
    ) {
        self.present(frame, area, buf, tier, |sc, area| {
            let (w, h) = tier.size(area.width, area.height);
            let mut g = Grid::new(w, h);
            draw(&mut g, sc, tier);
            g
        });
    }

    /// Clears `area`, builds the grid and copies it in, centred. `tier` is
    /// the deck being drawn, which sets the reel speed.
    fn present(
        &self,
        frame: &Frame,
        area: Rect,
        buf: &mut Buffer,
        tier: Tier,
        build: impl FnOnce(&Scene, Rect) -> Grid,
    ) {
        let area = area.intersection(buf.area);
        // the terminal's own colours around the deck
        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                buf[(x, y)].reset();
            }
        }
        if area.is_empty() {
            return;
        }
        if tier != Tier::Mini {
            self.tier.set(tier);
        }
        let sc = Scene::new(frame, &self.motion, &self.window, &self.speakers);
        // sized from the part of the area that's on the buffer
        let mut g = build(&sc, area);
        if !frame.look.unicode {
            g.flatten_to_ascii();
        }
        let ox = area.x as i32 + (area.width as i32 - g.w) / 2;
        let oy = area.y as i32 + (area.height as i32 - g.h) / 2;
        g.blit(buf, ox, oy, area, sc.quant, &mut self.colors.borrow_mut());
    }
}
