//! What the app hands the deck each frame. Plain data, nothing visual.

/// The audio format as radio-browser lists it, or as decoded once the stream
/// says otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Codec {
    Mp3,
    Aac,
    HeAac,
    HeAacV2,
    Vorbis,
    Opus,
    Flac,
    #[default]
    Unknown,
}

impl Codec {
    /// The label on the readouts, empty when unknown.
    pub fn label(self) -> &'static str {
        match self {
            Codec::Mp3 => "MP3",
            Codec::Aac => "AAC",
            Codec::HeAac => "HE-AAC",
            Codec::HeAacV2 => "HE-AACv2",
            Codec::Vorbis => "VORBIS",
            Codec::Opus => "OPUS",
            Codec::Flac => "FLAC",
            Codec::Unknown => "",
        }
    }
}

/// A station from the directory.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Station {
    pub name: String,
    /// City or region, may be empty.
    pub place: String,
    /// ISO country code like "US", may be empty.
    pub country: String,
    pub language: String,
    pub codec: Codec,
    /// 0 when unknown.
    pub bitrate_kbps: u32,
    pub tags: Vec<String>,
    pub homepage: String,
    pub stream_url: String,
    pub votes: u64,
    /// Plays in the last day, radio-browser's click count.
    pub clicks: u64,
    pub last_check_ok: bool,
    /// How long ago radio-browser last checked the stream, when known.
    pub last_check_age_secs: Option<u64>,
    pub has_favicon: bool,
}

/// The list `n` and `p` step through, printed on the cassette label.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListContext<'a> {
    /// "STARTER PICKS", `SEARCH "jazz"`, "TAG ambient".
    pub name: &'a str,
    /// 1 based position of the playing station.
    pub position: usize,
    pub total: usize,
    /// Every station's name in list order, for the tuner dial on the wide
    /// deck. Leave it empty and the dial shows only the station playing.
    pub names: &'a [&'a str],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlayState<'a> {
    Playing,
    Paused,
    Stopped,
    /// Filling the preroll before playback starts.
    Buffering {
        held_secs: f32,
        preroll_secs: f32,
    },
    /// Reconnecting.
    Lost {
        retry_in_secs: f32,
        attempt: u32,
        max_attempts: u32,
    },
    /// Gave up, with a short reason like "server said 404".
    Failed {
        reason: &'a str,
    },
}

/// The stream title, as the app judged it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Track<'a> {
    /// A real title. `artist` is set when it had the "Artist - Title" shape.
    Title { artist: Option<&'a str>, title: &'a str },
    /// The stream sends no titles (or none yet).
    NoTitles,
    /// The stream sends a title that isn't one: the station name, a URL or the
    /// same text for 20 minutes. `raw` is what it sent.
    Junk { raw: &'a str },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum IcyLamp {
    /// Real titles.
    Green,
    /// Titles, but junk.
    Amber,
    #[default]
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LinkLamp {
    On,
    /// Reconnecting.
    BlinkRed,
    #[default]
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BufferLamp {
    /// Filling before playback.
    Blink,
    /// Less than 2 s held.
    Steady,
    #[default]
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Lamps {
    pub icy: IcyLamp,
    pub link: LinkLamp,
    pub buffer: BufferLamp,
}

/// Number of spectrum bands, log spaced from 40 Hz to 16 kHz.
pub const BANDS: usize = 16;

/// One frame of measured audio, before the volume control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Levels {
    /// RMS per channel in dBFS. Use `f32::NEG_INFINITY` for silence.
    pub rms_dbfs: [f32; 2],
    /// A sample peak above -1 dBFS on that channel during this frame.
    pub peak_over: [bool; 2],
    /// Band levels in dBFS, low to high.
    pub bands_dbfs: [f32; BANDS],
}

impl Default for Levels {
    fn default() -> Levels {
        Levels {
            rms_dbfs: [f32::NEG_INFINITY; 2],
            peak_over: [false; 2],
            bands_dbfs: [f32::NEG_INFINITY; BANDS],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Finish {
    #[default]
    Black,
    Silver,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ColorDepth {
    #[default]
    TrueColor,
    /// xterm 256: colours snap to the nearest index, the brushed and walnut
    /// grain go flat, the VFD ghost dots go and the reels are hard edged.
    Ansi256,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub finish: Finish,
    pub depth: ColorDepth,
    /// The terminal draws the deck's symbols well and at single width. When
    /// false everything is drawn with ASCII: pictures lose half their rows,
    /// the needles turn to dots and the name and counter become plain text.
    pub unicode: bool,
}

impl Default for Look {
    fn default() -> Look {
        Look {
            finish: Finish::Black,
            depth: ColorDepth::TrueColor,
            unicode: true,
        }
    }
}

/// One key hint under the deck, like `space` `pause`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hint<'a> {
    pub key: &'a str,
    pub label: &'a str,
}

impl<'a> Hint<'a> {
    pub const fn new(key: &'a str, label: &'a str) -> Hint<'a> {
        Hint { key, label }
    }
}

/// Everything true about this moment. Build one per frame; it only borrows.
#[derive(Clone, Copy, Debug)]
pub struct Frame<'a> {
    /// The station the deck is set to, also when stopped.
    pub station: &'a Station,
    pub list: Option<ListContext<'a>>,
    pub play: PlayState<'a>,
    /// Set when the app has just changed station. The deck starts its 0.6 s
    /// rewind on the first frame this turns true; holding it longer is fine.
    pub rewinding: bool,
    /// Playing from the buffer while the network has stopped delivering.
    pub stalled: bool,
    pub track: Track<'a>,
    /// The stream decodes to two channels. Lights STEREO while playing.
    pub stereo: bool,
    pub lamps: Lamps,
    /// Seconds of audio held. Drives the left reel, full at 10 s.
    pub buffer_secs: f32,
    /// Seconds of audio actually played on this station. Drives the counter
    /// and the right reel, which is full at an hour.
    pub listened_secs: f64,
    pub levels: Levels,
    /// Output volume, -60 to 0.
    pub volume_db: f32,
    pub muted: bool,
    pub look: Look,
    /// A short note that replaces the hint line while it's set.
    pub message: Option<&'a str>,
    pub hints: &'a [Hint<'a>],
    /// Monotonic seconds. Blinks, the chip and the cursor take their phase
    /// from it.
    pub clock: f64,
}

impl<'a> Frame<'a> {
    /// A stopped deck on `station` with nothing measured, to fill in with
    /// struct update syntax.
    pub fn new(station: &'a Station) -> Frame<'a> {
        Frame {
            station,
            list: None,
            play: PlayState::Stopped,
            rewinding: false,
            stalled: false,
            track: Track::NoTitles,
            stereo: false,
            lamps: Lamps::default(),
            buffer_secs: 0.0,
            listened_secs: 0.0,
            levels: Levels::default(),
            volume_db: -18.0,
            muted: false,
            look: Look::default(),
            message: None,
            hints: &[],
            clock: 0.0,
        }
    }
}

/// The find bands, one radio-browser field each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Band {
    #[default]
    Picks,
    Name,
    Tag,
    Country,
}

/// Whether a station sends ICY titles, as far as we know.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum IcyTitles {
    Yes,
    No,
    #[default]
    Unknown,
}

#[derive(Clone, Copy, Debug)]
pub struct FindRow<'a> {
    pub station: &'a Station,
    /// The station on the deck right now.
    pub playing: bool,
    /// The one line note, for starter picks.
    pub note: Option<&'a str>,
    pub icy: IcyTitles,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FindStatus<'a> {
    #[default]
    Ready,
    Loading,
    Error(&'a str),
}

/// The find screen. Rows are everything loaded so far; the deck shows the
/// ones that fit around `selected`.
#[derive(Clone, Copy, Debug)]
pub struct FindView<'a> {
    pub band: Band,
    pub query: &'a str,
    /// Cursor position in the query, in characters.
    pub cursor: usize,
    /// Typing goes to the field, so the cursor blinks.
    pub editing: bool,
    /// "MOST PLAYED", "OUR ORDER" and so on.
    pub sort: &'a str,
    pub rows: &'a [FindRow<'a>],
    pub selected: Option<usize>,
    /// First row the app would like on screen. The deck moves it as little as
    /// it can to keep the selection visible.
    pub scroll: usize,
    /// Results the directory has in all, which can be more than `rows`.
    pub total: usize,
    pub status: FindStatus<'a>,
}

/// The station sheet. Live values (title, buffer, time listened) come from
/// the frame when `is_playing` is set.
#[derive(Clone, Copy, Debug)]
pub struct SheetView<'a> {
    pub station: &'a Station,
    /// This is the station on the deck, not one picked in find.
    pub is_playing: bool,
    /// Seconds since the ICY title last changed.
    pub title_age_secs: Option<f64>,
    /// The icy-name header, if the stream sent one.
    pub icy_name: Option<&'a str>,
    pub sample_rate_hz: Option<u32>,
    /// The buffer the player aims to hold.
    pub buffer_target_secs: f32,
    pub dropouts: u32,
}
