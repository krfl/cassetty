//! The hint lines the page shows under each screen, for the app to pass in
//! [`Frame::hints`](crate::Frame::hints). They're suggestions: the app knows
//! which keys it has bound.

use crate::model::Hint;

const fn h(key: &'static str, label: &'static str) -> Hint<'static> {
    Hint::new(key, label)
}

/// The deck while playing.
pub const DECK_PLAYING: &[Hint<'static>] = &[
    h("space", "pause"),
    h("n p", "station"),
    h("/", "find"),
    h("i", "info"),
    h("?", "keys"),
];
/// The deck while paused, stopped or buffering.
pub const DECK_IDLE: &[Hint<'static>] = &[
    h("space", "play"),
    h("n p", "station"),
    h("/", "find"),
    h("i", "info"),
    h("?", "keys"),
];
/// The deck with the link lost.
pub const DECK_LOST: &[Hint<'static>] = &[
    h("r", "retry now"),
    h("n", "next station"),
    h("s", "stop"),
    h("?", "keys"),
];
/// The 80 by 24 deck.
pub const DECK_STANDARD: &[Hint<'static>] = &[h("space", "pause"), h("n p", "station"), h("/", "find"), h("?", "keys")];
/// The 60 by 18 deck.
pub const DECK_PANE: &[Hint<'static>] = &[h("space", "pause"), h("n p", "station"), h("/", "find"), h("?", "keys")];
/// Find with search results.
pub const FIND_SEARCH: &[Hint<'static>] = &[
    h("↑ ↓", "move"),
    h("enter", "play"),
    h("tab", "band"),
    h("o", "sort"),
    h("i", "info"),
    h("esc", "deck"),
];
/// Find with the starter picks.
pub const FIND_PICKS: &[Hint<'static>] = &[
    h("↑ ↓", "move"),
    h("enter", "play"),
    h("tab", "band"),
    h("i", "info"),
    h("esc", "deck"),
];
/// Find at 60 by 18.
pub const FIND_PANE: &[Hint<'static>] = &[h("↑ ↓", "move"), h("enter", "play"), h("tab", "band"), h("esc", "deck")];
/// The station sheet.
pub const SHEET: &[Hint<'static>] = &[
    h("h", "homepage"),
    h("y", "copy stream URL"),
    h("/", "find"),
    h("esc", "deck"),
];
/// The hint line after the first few launches.
pub const SHORT: &[Hint<'static>] = &[h("?", "keys")];
