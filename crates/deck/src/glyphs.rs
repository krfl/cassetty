//! The deck's symbols, with the page's ASCII set beside them for fonts that
//! draw them badly and for East Asian locales where they come out double
//! wide.
//!
//! TODO: the ASCII set covers the symbols below. The block elements, the
//! braille needles and knob, the dot-matrix name, the lid meter's rules and
//! the `·` and `…` inside text still draw as Unicode. Those need their own
//! ASCII design (the page suggests the lid meter in place of the needles).

pub(crate) struct Glyphs {
    pub rewind: &'static str,
    pub play: &'static str,
    pub pause: &'static str,
    pub stop: &'static str,
    pub forward: &'static str,
    pub lamp_on: char,
    pub lamp_off: char,
    pub chip: [char; 4],
    pub chip_tape: &'static str,
    /// The jewel and state glyphs, by state.
    pub playing: char,
    pub paused: char,
    pub stopped: char,
    pub waiting: char,
    pub lost: char,
    pub winding: char,
    /// Find rows.
    pub selected: &'static str,
    pub on_air: &'static str,
    pub titles: char,
    pub no_titles: char,
    pub unknown: char,
    pub failed: char,
    pub check_ok: char,
}

pub(crate) const UNICODE: Glyphs = Glyphs {
    rewind: "◀◀",
    play: "▶",
    pause: "▌▌",
    stop: "■",
    forward: "▶▶",
    lamp_on: '●',
    lamp_off: '●',
    chip: ['◐', '◓', '◑', '◒'],
    chip_tape: "══",
    playing: '▶',
    paused: '‖',
    stopped: '■',
    waiting: '…',
    lost: '×',
    winding: '«',
    selected: "▸",
    on_air: "▶",
    titles: '●',
    no_titles: '○',
    unknown: '·',
    failed: '×',
    check_ok: '●',
};

pub(crate) const ASCII: Glyphs = Glyphs {
    rewind: "<<",
    play: ">",
    pause: "||",
    stop: "[]",
    forward: ">>",
    lamp_on: '*',
    lamp_off: '.',
    chip: ['|', '/', '-', '\\'],
    chip_tape: "==",
    playing: '>',
    paused: '|',
    stopped: '#',
    waiting: '.',
    lost: 'x',
    winding: '<',
    selected: ">",
    on_air: "*",
    titles: '@',
    no_titles: 'o',
    unknown: '.',
    failed: 'x',
    check_ok: '*',
};

pub(crate) fn for_unicode(unicode: bool) -> &'static Glyphs {
    if unicode { &UNICODE } else { &ASCII }
}
