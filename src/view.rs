//! Turning the app's state into what the deck draws: one `Frame` per
//! frame, plus the find, sheet and keys views.

use std::time::Instant;

use cassetty_deck as deck;
use ratatui::Frame as TermFrame;

use crate::app::{App, Band, Finish, View};
use crate::audio::{BUFFER_TARGET_SECS, Codec, Link, PREROLL_SECS};
use crate::directory::Station;
use crate::term::Depth;
use crate::titles::Track;

/// How many reconnects the pipeline makes before giving up; the track line counts them.
const MAX_ATTEMPTS: u32 = 5;
/// After this many launches the deck's hint line shrinks to "? keys".
const FULL_HINT_LAUNCHES: u32 = 5;

pub struct Screen {
    deck: deck::Deck,
    depth: Depth,
    ascii: bool,
    started: Instant,
    /// The deck's copy of the playing station, rebuilt when it changes.
    station: (String, deck::Station),
    /// Find rows in the deck's shape, rebuilt when the results change.
    rows: (u64, Vec<deck::Station>),
    seen_tuned: u64,
    scroll: usize,
}

impl Screen {
    pub fn new(depth: Depth, ascii: bool) -> Screen {
        Screen {
            deck: deck::Deck::new(),
            depth,
            ascii,
            started: Instant::now(),
            station: (String::new(), deck::Station::default()),
            rows: (u64::MAX, Vec::new()),
            seen_tuned: 0,
            scroll: 0,
        }
    }

    pub fn draw(&mut self, f: &mut TermFrame, app: &mut App, dt: f32) {
        let area = f.area();
        let tier = deck::tier_for(area);
        app.page_rows = deck::find_page_rows(area).max(1);

        let key = app.station.as_ref().map_or(String::new(), |s| {
            let info = &app.snapshot.info;
            format!("{} {:?} {:?} {}", s.url, info.codec, info.bitrate, app.station_rev)
        });
        if self.station.0 != key {
            self.station = (
                key,
                app.station
                    .as_ref()
                    .map_or_else(deck::Station::default, |s| to_deck(s, Some(app))),
            );
        }
        let rewinding = app.tuned != self.seen_tuned;
        self.seen_tuned = app.tuned;

        let track_owned = app.track();
        let track = match &track_owned {
            Track::Title { artist, title } => deck::Track::Title {
                artist: artist.as_deref(),
                title,
            },
            Track::None => deck::Track::NoTitles,
            Track::Junk(raw) => deck::Track::Junk { raw },
        };
        let list_name = app.nav.label.clone();
        let list_names: Vec<&str> = app.nav.stations.iter().map(|s| s.name.as_str()).collect();
        let list = app
            .station
            .as_ref()
            .filter(|s| app.nav.stations.get(app.nav.index).is_some_and(|n| n.url == s.url))
            .map(|_| deck::ListContext {
                name: &list_name,
                position: app.nav.index + 1,
                total: app.nav.stations.len(),
                names: &list_names,
            });

        let snap = &app.snapshot;
        let reason = match &snap.info.link {
            Link::Failed(r) => r.clone(),
            _ => String::new(),
        };
        let play = if app.stopped || app.station.is_none() {
            deck::PlayState::Stopped
        } else if snap.paused {
            deck::PlayState::Paused
        } else if !reason.is_empty() && snap.buffered_secs < 0.05 {
            deck::PlayState::Failed { reason: &reason }
        } else if app.is_lost() {
            let (attempt, next_try) = match snap.info.link {
                Link::Retrying { attempt, next_try } => (attempt, next_try),
                _ => (1, Instant::now()),
            };
            deck::PlayState::Lost {
                retry_in_secs: next_try.saturating_duration_since(Instant::now()).as_secs_f32(),
                attempt,
                max_attempts: MAX_ATTEMPTS,
            }
        } else if snap.playing {
            deck::PlayState::Playing
        } else {
            deck::PlayState::Buffering {
                held_secs: snap.buffered_secs,
                preroll_secs: PREROLL_SECS,
            }
        };
        let playing = matches!(play, deck::PlayState::Playing);
        let lamps = deck::Lamps {
            icy: match &track_owned {
                Track::Title { title, .. } if !title.is_empty() => deck::IcyLamp::Green,
                Track::Junk(_) => deck::IcyLamp::Amber,
                _ => deck::IcyLamp::Off,
            },
            link: match snap.info.link {
                _ if app.stopped => deck::LinkLamp::Off,
                Link::Streaming => deck::LinkLamp::On,
                Link::Retrying { .. } => deck::LinkLamp::BlinkRed,
                // dark until the stream actually answers with audio
                Link::Connecting => deck::LinkLamp::Off,
                Link::Idle | Link::Failed(_) => deck::LinkLamp::Off,
            },
            buffer: match play {
                deck::PlayState::Buffering { .. } => deck::BufferLamp::Blink,
                deck::PlayState::Playing if snap.buffered_secs < 2.0 => deck::BufferLamp::Steady,
                _ => deck::BufferLamp::Off,
            },
        };
        let levels = deck::Levels {
            rms_dbfs: app.levels.rms_db,
            peak_over: app.levels.peak,
            bands_dbfs: app.levels.bands_db,
        };
        let look = deck::Look {
            finish: match app.finish {
                Finish::Black => deck::Finish::Black,
                Finish::Silver => deck::Finish::Silver,
            },
            depth: match self.depth {
                Depth::TrueColor => deck::ColorDepth::TrueColor,
                Depth::Ansi256 => deck::ColorDepth::Ansi256,
            },
            unicode: !self.ascii,
        };
        let hints = match (&app.view, tier) {
            (View::Find, _) if deck::face_tier(area) <= deck::Tier::Pane => deck::hints::FIND_PANE,
            (View::Find, _) if app.find.band == Band::Picks => deck::hints::FIND_PICKS,
            (View::Find, _) => deck::hints::FIND_SEARCH,
            (View::Sheet(_), _) => deck::hints::SHEET,
            (_, _) if matches!(play, deck::PlayState::Lost { .. } | deck::PlayState::Failed { .. }) => {
                deck::hints::DECK_LOST
            }
            (View::Deck, _) if app.launches > FULL_HINT_LAUNCHES => deck::hints::SHORT,
            (_, deck::Tier::Standard) => deck::hints::DECK_STANDARD,
            (_, deck::Tier::Pane | deck::Tier::Mini) => deck::hints::DECK_PANE,
            _ if playing => deck::hints::DECK_PLAYING,
            _ => deck::hints::DECK_IDLE,
        };
        let frame = deck::Frame {
            station: &self.station.1,
            list,
            play,
            rewinding,
            stalled: playing && matches!(snap.info.link, Link::Retrying { .. } | Link::Connecting),
            track,
            stereo: snap.info.channels == 2,
            lamps,
            buffer_secs: snap.buffered_secs,
            listened_secs: snap.listened_secs,
            levels,
            volume_db: app.volume_db,
            muted: app.muted,
            look,
            message: app.message(),
            hints,
            clock: self.started.elapsed().as_secs_f64(),
        };
        self.deck.update(&frame, dt);
        let buf = f.buffer_mut();

        match &app.view {
            View::Deck => self.deck.render(&frame, area, buf),
            View::Help => self.deck.render_keys(&frame, area, buf),
            View::Sheet(station) => {
                let is_playing = app.station.as_ref().is_some_and(|s| s.url == station.url);
                let sheet_station = if is_playing {
                    self.station.1.clone()
                } else {
                    to_deck(station, None)
                };
                let view = deck::SheetView {
                    station: &sheet_station,
                    is_playing,
                    title_age_secs: snap
                        .info
                        .title_changed
                        .map(|t| t.elapsed().as_secs_f64())
                        .filter(|_| is_playing),
                    icy_name: snap.info.icy_name.as_deref().filter(|_| is_playing),
                    sample_rate_hz: Some(snap.info.rate).filter(|&r| r > 0 && is_playing),
                    buffer_target_secs: BUFFER_TARGET_SECS,
                    dropouts: snap.info.reconnects,
                };
                self.deck.render_sheet(&frame, &view, area, buf);
            }
            View::Find => {
                if self.rows.0 != app.find.version() {
                    self.rows = (
                        app.find.version(),
                        app.find_rows().iter().map(|s| to_deck(s, None)).collect(),
                    );
                }
                let source = app.find_rows();
                let current = app.station.as_ref().filter(|_| !app.stopped).map(|s| s.url.as_str());
                let rows: Vec<deck::FindRow> = self
                    .rows
                    .1
                    .iter()
                    .zip(source)
                    .map(|(d, s)| deck::FindRow {
                        station: d,
                        playing: current == Some(s.url.as_str()),
                        note: s.note.as_deref(),
                        icy: match s.sends_titles {
                            Some(true) => deck::IcyTitles::Yes,
                            Some(false) => deck::IcyTitles::No,
                            None => deck::IcyTitles::Unknown,
                        },
                    })
                    .collect();
                // keep the selection on screen, moving the window as little as possible
                let page = deck::find_page_rows(area).max(1);
                let sel = app.find.selected.min(rows.len().saturating_sub(1));
                if sel < self.scroll {
                    self.scroll = sel;
                } else if sel >= self.scroll + page {
                    self.scroll = sel + 1 - page;
                }
                let error = app.find.error.clone().unwrap_or_default();
                let view = deck::FindView {
                    band: match app.find.band {
                        Band::Picks => deck::Band::Picks,
                        Band::Name => deck::Band::Name,
                        Band::Tag => deck::Band::Tag,
                        Band::Country => deck::Band::Country,
                    },
                    query: &app.find.query,
                    cursor: app.find.query.chars().count(),
                    editing: app.find.in_field,
                    sort: if app.find.band == Band::Picks {
                        "OUR ORDER"
                    } else {
                        app.find.sort.label()
                    },
                    rows: &rows,
                    selected: if app.find.in_field || rows.is_empty() {
                        None
                    } else {
                        Some(sel)
                    },
                    scroll: self.scroll,
                    total: rows.len(),
                    status: if app.find.loading {
                        deck::FindStatus::Loading
                    } else if !error.is_empty() {
                        deck::FindStatus::Error(&error)
                    } else {
                        deck::FindStatus::Ready
                    },
                };
                self.deck.render_find(&frame, &view, area, buf);
            }
        }
    }
}

/// The deck's view of a station. For the playing station, what the stream
/// itself says (format, bitrate) wins over the directory.
fn to_deck(s: &Station, live: Option<&App>) -> deck::Station {
    let info = live.map(|a| &a.snapshot.info);
    let codec = info
        .and_then(|i| i.codec)
        .map(codec_of)
        .unwrap_or_else(|| directory_codec(&s.codec));
    let bitrate = info.and_then(|i| i.bitrate).filter(|&b| b > 0).unwrap_or(s.bitrate);
    deck::Station {
        name: s.name.clone(),
        place: s.place.clone(),
        country: s.country_code.clone(),
        language: s.language.clone(),
        codec,
        bitrate_kbps: bitrate,
        tags: s.tags.clone(),
        homepage: s.homepage.clone(),
        stream_url: s.url.clone(),
        votes: u64::from(s.votes),
        clicks: u64::from(s.clicks),
        last_check_ok: s.last_check_ok,
        last_check_age_secs: None,
        has_favicon: s.favicon,
    }
}

fn codec_of(c: Codec) -> deck::Codec {
    match c {
        Codec::Mp3 => deck::Codec::Mp3,
        Codec::AacLc => deck::Codec::Aac,
        Codec::HeAac => deck::Codec::HeAac,
        Codec::HeAacV2 => deck::Codec::HeAacV2,
        Codec::Vorbis => deck::Codec::Vorbis,
        Codec::Flac => deck::Codec::Flac,
        Codec::Opus => deck::Codec::Opus,
        Codec::Other => deck::Codec::Unknown,
    }
}

/// Radio Browser's codec labels, which follow the server's content type.
fn directory_codec(label: &str) -> deck::Codec {
    match label.to_ascii_uppercase().as_str() {
        "MP3" => deck::Codec::Mp3,
        "AAC" => deck::Codec::Aac,
        "AAC+" | "HE-AAC" => deck::Codec::HeAac,
        "OGG" | "VORBIS" => deck::Codec::Vorbis,
        "OPUS" => deck::Codec::Opus,
        "FLAC" => deck::Codec::Flac,
        _ => deck::Codec::Unknown,
    }
}
