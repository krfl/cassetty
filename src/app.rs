//! The app: what's playing, what's on screen and what the keys do. Drawing
//! lives in `ui`, playback in `audio`; this is the glue between them.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::audio::{Link, Player, Snapshot};
use crate::config::{self, FinishSetting, SavedList, State};
use crate::directory::radio_browser::{Field, Query, RadioBrowser, Results, Sort};
use crate::directory::{Station, starter_picks};
use crate::meters::{Levels, Meter};
use crate::titles::{self, Track};

/// Wait this long after the last keystroke before searching, so we don't
/// send Radio Browser a request per letter.
const SEARCH_DEBOUNCE: Duration = Duration::from_millis(300);
const MESSAGE_FOR: Duration = Duration::from_secs(4);
/// Before giving up on a stream that has ICY metadata but hasn't sent a title.
const TITLE_GRACE: Duration = Duration::from_secs(20);
const VOLUME_STEP: f32 = 2.0;
/// State is written this long after the last change, so a closed terminal
/// window loses at most a second of it.
const SAVE_AFTER: Duration = Duration::from_secs(1);
/// The most stations of a list we keep in the state file.
const SAVED_LIST_MAX: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finish {
    Black,
    Silver,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Band {
    Picks,
    Name,
    Tag,
    Country,
}

impl Band {
    fn next(self, back: bool) -> Band {
        const ORDER: [Band; 4] = [Band::Picks, Band::Name, Band::Tag, Band::Country];
        let i = ORDER.iter().position(|b| *b == self).unwrap_or(0);
        ORDER[if back { (i + 3) % 4 } else { (i + 1) % 4 }]
    }

    fn field(self) -> Option<Field> {
        match self {
            Band::Picks => None,
            Band::Name => Some(Field::Name),
            Band::Tag => Some(Field::Tag),
            Band::Country => Some(Field::Country),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum View {
    Deck,
    Find,
    Sheet(Box<Station>),
    Help,
}

/// The list n and p step through: the starter picks, or the results you last played from.
#[derive(Debug, Clone)]
pub struct Nav {
    pub label: String,
    pub stations: Vec<Station>,
    pub index: usize,
}

pub struct FindState {
    pub band: Band,
    pub query: String,
    /// Typing goes to the field; otherwise keys move through the list.
    pub in_field: bool,
    pub sort: Sort,
    pub results: Vec<Station>,
    pub more: bool,
    pub page: usize,
    pub selected: usize,
    pub loading: bool,
    pub error: Option<String>,
    edited: Option<Instant>,
    searched: Option<Query>,
    /// A search has been sent and its reply hasn't come back.
    in_flight: bool,
    /// The query the rows on screen came from.
    results_for: Option<Query>,
    /// Bumped whenever the rows change, so the screen knows to rebuild its copy.
    changes: u64,
}

impl FindState {
    fn new() -> FindState {
        FindState {
            band: Band::Picks,
            query: String::new(),
            in_field: true,
            sort: Sort::MostPlayed,
            results: Vec::new(),
            more: false,
            page: 0,
            selected: 0,
            loading: false,
            error: None,
            edited: None,
            searched: None,
            in_flight: false,
            results_for: None,
            changes: 0,
        }
    }

    fn clear_results(&mut self) {
        self.results.clear();
        self.results_for = None;
        self.selected = 0;
        self.changes += 1;
    }

    /// Changes whenever the rows on screen do: new results or another band.
    pub fn version(&self) -> u64 {
        self.changes * 4 + self.band as u64
    }

    /// The label for the rows on screen: the query that produced them,
    /// which can lag behind what's typed while a new search is out.
    pub fn label(&self) -> String {
        if self.band == Band::Picks {
            return "STARTER PICKS".into();
        }
        let Some(q) = &self.results_for else {
            return String::new();
        };
        let text = q.text.trim();
        match q.field {
            Field::Name => format!("SEARCH \"{text}\""),
            Field::Tag => format!("TAG {text}"),
            Field::Country => format!("COUNTRY {}", text.to_uppercase()),
        }
    }
}

type SearchReply = (u64, Query, anyhow::Result<Results>);

pub struct App {
    pub player: Player,
    meter: Meter,
    pub picks: Vec<Station>,
    pub station: Option<Station>,
    pub nav: Nav,
    pub view: View,
    pub find: FindState,
    /// Rows find shows at once, set by the view when it draws, so PgUp and
    /// PgDn move by what's on screen.
    pub page_rows: usize,
    pub volume_db: f32,
    pub muted: bool,
    pub finish: Finish,
    pub stopped: bool,
    /// Bumped on every station change, so the deck knows to rewind.
    pub tuned: u64,
    pub levels: Levels,
    pub snapshot: Snapshot,
    message: Option<(String, Instant)>,
    search_tx: Sender<(u64, Query)>,
    search_rx: Receiver<SearchReply>,
    search_gen: u64,
    /// Clicks and lookups for the directory worker.
    directory_tx: Sender<DirectoryJob>,
    /// Fresh directory numbers for the playing station, looked up after tuning in.
    lookup_rx: Receiver<Station>,
    /// Bumped when the playing station's details change after tuning in,
    /// so the screen rebuilds its copy.
    pub station_rev: u64,
    /// Something worth keeping changed at this moment and isn't saved yet.
    unsaved: Option<Instant>,
    /// Launches so far, counting this one.
    pub launches: u32,
    pub quit: bool,
}

impl App {
    pub fn new(player: Player, finish_setting: FinishSetting, light_terminal: Option<bool>) -> App {
        let state = config::load_state();
        let picks = starter_picks();
        let meter = Meter::new(player.device_rate());
        let rb = Arc::new(RadioBrowser::new());
        let (search_tx, search_rx) = spawn_searcher(rb.clone());
        let finish = match finish_setting {
            FinishSetting::Black => Finish::Black,
            FinishSetting::Silver => Finish::Silver,
            FinishSetting::Auto if light_terminal == Some(true) => Finish::Silver,
            FinishSetting::Auto => Finish::Black,
        };
        let snapshot = player.snapshot();
        let (directory_tx, lookup_rx) = spawn_directory_worker(rb.clone());
        let mut app = App {
            player,
            meter,
            nav: Nav {
                label: "STARTER PICKS".into(),
                stations: picks.clone(),
                index: 0,
            },
            picks,
            station: None,
            view: View::Deck,
            find: FindState::new(),
            page_rows: 10,
            volume_db: state.volume_db.clamp(-60.0, 0.0),
            muted: false,
            finish,
            stopped: true,
            tuned: 0,
            levels: Levels::default(),
            snapshot,
            message: None,
            search_tx,
            search_rx,
            search_gen: 0,
            directory_tx,
            lookup_rx,
            station_rev: 0,
            unsaved: None,
            launches: state.launches.saturating_add(1),
            quit: false,
        };
        app.apply_volume();
        match state.station {
            Some(station) => {
                match state
                    .list
                    .filter(|l| l.stations.get(l.index).is_some_and(|s| s.url == station.url))
                {
                    Some(l) => {
                        app.nav = Nav {
                            label: l.label,
                            stations: l.stations,
                            index: l.index,
                        }
                    }
                    None => {
                        if let Some(i) = state
                            .pick
                            .filter(|&i| i < app.picks.len() && app.picks[i].url == station.url)
                        {
                            app.nav.index = i;
                        }
                    }
                }
                let name = station.name.clone();
                app.tune(station, false);
                app.say(format!("Resumed {name} from last time"));
            }
            None => {
                // first launch: open on the starter picks
                app.view = View::Find;
                app.find.in_field = false;
            }
        }
        app
    }

    pub fn message(&self) -> Option<&str> {
        self.message
            .as_ref()
            .filter(|(_, at)| at.elapsed() < MESSAGE_FOR)
            .map(|(m, _)| m.as_str())
    }

    fn say(&mut self, msg: impl Into<String>) {
        self.message = Some((msg.into(), Instant::now()));
    }

    fn apply_volume(&self) {
        self.player.set_volume_db(self.volume_db, self.muted);
    }

    /// Start playing a station. `click` reports the play to Radio Browser.
    fn tune(&mut self, station: Station, click: bool) {
        self.player.play(&station.url);
        self.changed();
        if !station.uuid.is_empty() {
            // the starter picks ship without live numbers, so fetch them
            let lookup = station.note.is_some();
            let _ = self.directory_tx.send(DirectoryJob {
                uuid: station.uuid.clone(),
                click,
                lookup,
            });
        }
        self.station = Some(station);
        self.stopped = false;
        self.tuned += 1;
    }

    fn step(&mut self, forward: bool) {
        let n = self.nav.stations.len();
        if n == 0 {
            return;
        }
        self.nav.index = if forward {
            (self.nav.index + 1) % n
        } else {
            (self.nav.index + n - 1) % n
        };
        let s = self.nav.stations[self.nav.index].clone();
        let msg = format!("Tuned to {}, {} of {}", s.name, self.nav.index + 1, n);
        // an open sheet follows the station, rather than showing the one we left
        if matches!(self.view, View::Sheet(_)) {
            self.view = View::Sheet(Box::new(s.clone()));
        }
        self.tune(s, true);
        self.say(msg);
    }

    fn toggle_pause(&mut self) {
        if self.stopped {
            if let Some(s) = self.station.clone() {
                self.tune(s, false);
            }
        } else if self.player.is_paused() {
            self.player.resume();
        } else {
            self.player.pause();
            self.say("Paused. The link is held for 30 s");
        }
    }

    fn change_volume(&mut self, delta: f32) {
        self.volume_db = (self.volume_db + delta).clamp(-60.0, 0.0);
        self.muted = false;
        self.apply_volume();
        self.changed();
        self.say(format!("Volume {:.0} dB", self.volume_db));
    }

    fn changed(&mut self) {
        self.unsaved = Some(Instant::now());
    }

    /// Once per frame: read the player and the meters, run due searches.
    pub fn tick(&mut self) {
        if self.unsaved.is_some_and(|at| at.elapsed() >= SAVE_AFTER) {
            self.save();
        }
        self.player.tick();
        if self.meter.rate() != self.player.device_rate() {
            self.meter = Meter::new(self.player.device_rate());
        }
        self.levels = self.meter.measure(self.player.tap());
        self.snapshot = self.player.snapshot();
        while let Ok(fresh) = self.lookup_rx.try_recv() {
            // keep our own name, url and note; take the directory's live numbers
            for s in self
                .station
                .iter_mut()
                .chain(self.picks.iter_mut())
                .chain(self.nav.stations.iter_mut())
            {
                if s.uuid == fresh.uuid {
                    s.votes = fresh.votes;
                    s.clicks = fresh.clicks;
                    s.last_check_ok = fresh.last_check_ok;
                    s.favicon = fresh.favicon;
                }
            }
            self.station_rev += 1;
            self.find.changes += 1;
        }
        if let Some(at) = self.find.edited
            && at.elapsed() >= SEARCH_DEBOUNCE
        {
            self.find.edited = None;
            self.search(0);
        }
        while let Ok((generation, query, result)) = self.search_rx.try_recv() {
            if generation != self.search_gen {
                continue;
            }
            self.find.loading = false;
            self.find.in_flight = false;
            match result {
                Ok(r) => {
                    if query.page == 0 {
                        self.find.results = r.stations;
                        self.find.selected = 0;
                        self.find.results_for = Some(Query {
                            page: 0,
                            ..query.clone()
                        });
                    } else {
                        self.find.results.extend(r.stations);
                    }
                    self.find.more = r.more;
                    self.find.page = query.page;
                    self.find.changes += 1;
                    self.find.error = None;
                }
                Err(e) => {
                    self.find.error = Some(format!("Couldn't reach Radio Browser: {e}"));
                    // forget it was asked, so Enter can try the same query again
                    self.find.searched = None;
                }
            }
        }
    }

    /// Search once typing pauses. Until then the meta line says it's
    /// searching, not "0 stations".
    fn schedule_search(&mut self) {
        self.find.edited = Some(Instant::now());
        self.find.loading = !self.find.query.trim().is_empty();
    }

    fn search(&mut self, page: usize) {
        let Some(field) = self.find.band.field() else { return };
        let text = self.find.query.trim().to_string();
        if text.is_empty() {
            self.find.clear_results();
            self.find.loading = false;
            return;
        }
        let query = Query {
            field,
            text,
            sort: self.find.sort,
            page,
        };
        // already showing this query, or already asked for it
        let showing = self.find.results_for.as_ref() == Some(&query) && !self.find.results.is_empty();
        let asking = self.find.in_flight && self.find.searched.as_ref() == Some(&query);
        if page == 0 && (showing || asking) {
            self.find.loading = self.find.in_flight;
            return;
        }
        self.find.searched = Some(query.clone());
        self.find.loading = true;
        self.find.in_flight = true;
        self.search_gen += 1;
        let _ = self.search_tx.send((self.search_gen, query));
    }

    /// The rows find shows: the picks, or search results.
    pub fn find_rows(&self) -> &[Station] {
        if self.find.band == Band::Picks {
            &self.picks
        } else {
            &self.find.results
        }
    }

    /// What the track line should say.
    pub fn track(&self) -> Track {
        let info = &self.snapshot.info;
        let mut names: Vec<&str> = Vec::new();
        if let Some(s) = &self.station {
            names.push(&s.name);
        }
        if let Some(n) = &info.icy_name {
            names.push(n);
        }
        let unchanged = info.title_changed.map_or(Duration::ZERO, |t| t.elapsed());
        match titles::classify(info.title.as_deref(), &names, unchanged) {
            // a station that sends titles can go blank between songs, and one that
            // might still send a title gets a moment before we say it doesn't
            Track::None if info.sends_titles || self.snapshot.listened_secs < TITLE_GRACE.as_secs_f64() => {
                Track::Title {
                    artist: None,
                    title: String::new(),
                }
            }
            t => t,
        }
    }

    pub fn is_lost(&self) -> bool {
        matches!(self.snapshot.info.link, Link::Retrying { .. }) && self.snapshot.buffered_secs < 0.05
    }

    // -------------------------------------------------------------------
    // keys
    // -------------------------------------------------------------------

    pub fn on_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && matches!(key.code, KeyCode::Char('c')) {
            self.quit = true;
            return;
        }
        let view = self.view.clone();
        match view {
            View::Help => match key.code {
                KeyCode::Char('?') | KeyCode::Esc | KeyCode::Char('q') => self.view = View::Deck,
                _ => {}
            },
            View::Find if self.find.in_field => self.find_field_key(key),
            View::Find => {
                if !self.find_list_key(key) {
                    self.global_key(key);
                }
            }
            View::Sheet(station) => {
                if !self.sheet_key(key, &station) {
                    self.global_key(key);
                }
            }
            View::Deck => self.global_key(key),
        }
    }

    fn global_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char(' ') => self.toggle_pause(),
            KeyCode::Char('s') => {
                self.player.stop();
                self.stopped = true;
                self.say("Stopped. Space plays it again");
            }
            KeyCode::Char('n') => self.step(true),
            KeyCode::Char('p') => self.step(false),
            KeyCode::Char('+') | KeyCode::Char('=') | KeyCode::Right
                if self.view == View::Deck || key.code != KeyCode::Right =>
            {
                self.change_volume(VOLUME_STEP)
            }
            KeyCode::Char('-') | KeyCode::Left if self.view == View::Deck || key.code != KeyCode::Left => {
                self.change_volume(-VOLUME_STEP)
            }
            KeyCode::Char('m') => {
                self.muted = !self.muted;
                self.apply_volume();
                self.say(if self.muted {
                    "Muted. The needles still show the stream"
                } else {
                    "Sound back on"
                });
            }
            KeyCode::Char('F') => {
                self.finish = match self.finish {
                    Finish::Black => Finish::Silver,
                    Finish::Silver => Finish::Black,
                };
            }
            KeyCode::Char('r') if self.is_lost() || matches!(self.snapshot.info.link, Link::Failed(_)) => {
                self.player.retry();
            }
            KeyCode::Char('/') => {
                self.view = View::Find;
                self.find.in_field = true;
                if self.find.band == Band::Picks && !self.find.query.is_empty() {
                    self.find.band = Band::Name;
                }
            }
            KeyCode::Char('i') => {
                if let Some(s) = self.station.clone() {
                    self.view = View::Sheet(Box::new(s));
                }
            }
            KeyCode::Char('?') => self.view = View::Help,
            KeyCode::Esc => self.view = View::Deck,
            KeyCode::Char('q') => self.quit = true,
            _ => {}
        }
    }

    fn find_field_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                if self.find.query.is_empty() {
                    self.view = View::Deck;
                } else {
                    self.find.query.clear();
                    self.find.band = Band::Picks;
                    self.find.clear_results();
                }
            }
            KeyCode::Tab | KeyCode::BackTab => {
                self.find.band = self.find.band.next(key.code == KeyCode::BackTab);
                self.find.selected = 0;
                self.find.edited = Some(Instant::now() - SEARCH_DEBOUNCE);
            }
            KeyCode::Down | KeyCode::Enter => {
                self.find.in_field = false;
                if key.code == KeyCode::Enter {
                    self.find.edited = None;
                    self.search(0);
                }
            }
            KeyCode::Backspace => {
                self.find.query.pop();
                self.schedule_search();
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                if self.find.band == Band::Picks {
                    // typing anything searches the whole directory instead
                    self.find.band = Band::Name;
                }
                self.find.query.push(c);
                self.schedule_search();
            }
            _ => {}
        }
    }

    /// Keys in the find list. Returns false for keys it leaves to the deck.
    fn find_list_key(&mut self, key: KeyEvent) -> bool {
        let n = self.find_rows().len();
        let last = n.saturating_sub(1);
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                if self.find.selected == 0 {
                    self.find.in_field = true;
                } else {
                    self.find.selected -= 1;
                }
            }
            KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
            KeyCode::PageDown => self.move_selection(self.page_rows.max(1)),
            KeyCode::PageUp => self.find.selected = self.find.selected.saturating_sub(self.page_rows.max(1)),
            KeyCode::Char('g') => self.find.selected = 0,
            KeyCode::Char('G') => self.find.selected = last,
            KeyCode::Tab | KeyCode::BackTab => {
                self.find.band = self.find.band.next(key.code == KeyCode::BackTab);
                self.find.selected = 0;
                self.find.edited = Some(Instant::now() - SEARCH_DEBOUNCE);
            }
            KeyCode::Char('o') if self.find.band != Band::Picks => {
                self.find.sort = self.find.sort.next();
                self.search(0);
            }
            KeyCode::Char('/') => self.find.in_field = true,
            KeyCode::Char('i') => {
                if let Some(s) = self.find_rows().get(self.find.selected).cloned() {
                    self.view = View::Sheet(Box::new(s));
                }
            }
            KeyCode::Enter => {
                let Some(s) = self.find_rows().get(self.find.selected).cloned() else {
                    return true;
                };
                self.nav = Nav {
                    label: self.find.label(),
                    stations: self.find_rows().to_vec(),
                    index: self.find.selected,
                };
                let playing = self.station.as_ref().is_some_and(|c| c.url == s.url) && !self.stopped;
                if !playing {
                    self.tune(s, true);
                }
                self.view = View::Deck;
            }
            KeyCode::Esc => self.view = View::Deck,
            _ => return false,
        }
        true
    }

    fn move_selection(&mut self, by: usize) {
        let n = self.find_rows().len();
        self.find.selected = (self.find.selected + by).min(n.saturating_sub(1));
        // load the next page as the list nears its end
        if self.find.more && !self.find.loading && self.find.selected + 5 >= n {
            let page = self.find.page + 1;
            self.search(page);
        }
    }

    fn sheet_key(&mut self, key: KeyEvent, station: &Station) -> bool {
        match key.code {
            KeyCode::Char('h') if !station.homepage.is_empty() => {
                open_in_browser(&station.homepage);
                self.say("Opening the homepage in your browser");
            }
            KeyCode::Char('y') => {
                copy_to_clipboard(&station.url);
                self.say("Copied the stream URL");
            }
            KeyCode::Enter => {
                let playing = self.station.as_ref().is_some_and(|c| c.url == station.url) && !self.stopped;
                if !playing {
                    // a sheet opened from find plays from that list, like Enter in find does
                    if let Some(i) = self.find_rows().iter().position(|s| s.url == station.url) {
                        self.nav = Nav {
                            label: self.find.label(),
                            stations: self.find_rows().to_vec(),
                            index: i,
                        };
                    }
                    self.tune(station.clone(), true);
                }
                self.view = View::Deck;
            }
            KeyCode::Esc | KeyCode::Char('i') => self.view = View::Deck,
            _ => return false,
        }
        true
    }

    /// Remember the station and volume for next time.
    pub fn save(&mut self) {
        self.unsaved = None;
        let pick = self
            .station
            .as_ref()
            .and_then(|s| self.picks.iter().position(|p| p.url == s.url));
        // a long list is cut around the playing station so the file stays small
        let start = self.nav.index.saturating_sub(SAVED_LIST_MAX / 2);
        let stations: Vec<Station> = self
            .nav
            .stations
            .iter()
            .skip(start)
            .take(SAVED_LIST_MAX)
            .cloned()
            .collect();
        let list = (self.nav.label != "STARTER PICKS" && !stations.is_empty()).then(|| SavedList {
            label: self.nav.label.clone(),
            stations,
            index: self.nav.index - start,
        });
        let state = State {
            station: self.station.clone(),
            pick,
            volume_db: self.volume_db,
            launches: self.launches,
            list,
        };
        let _ = config::save_state(&state);
    }
}

/// Telling Radio Browser about a play, and fetching live numbers for a pick.
struct DirectoryJob {
    uuid: String,
    click: bool,
    lookup: bool,
}

/// One thread for clicks and lookups, so stepping through stations quickly
/// queues requests instead of starting a thread for each.
fn spawn_directory_worker(rb: Arc<RadioBrowser>) -> (Sender<DirectoryJob>, Receiver<Station>) {
    let (tx, rx) = channel::<DirectoryJob>();
    let (fresh_tx, fresh_rx) = channel();
    thread::Builder::new()
        .name("cassetty-directory".into())
        .spawn(move || {
            while let Ok(job) = rx.recv() {
                if job.click {
                    rb.click(&job.uuid);
                }
                if job.lookup
                    && let Some(fresh) = rb.by_uuid(&job.uuid)
                    && fresh_tx.send(fresh).is_err()
                {
                    break;
                }
            }
        })
        .expect("spawning a thread");
    (tx, fresh_rx)
}

fn spawn_searcher(rb: Arc<RadioBrowser>) -> (Sender<(u64, Query)>, Receiver<SearchReply>) {
    let (tx, rx) = channel::<(u64, Query)>();
    let (reply_tx, reply_rx) = channel();
    thread::Builder::new()
        .name("cassetty-search".into())
        .spawn(move || {
            while let Ok(mut job) = rx.recv() {
                // only the newest query matters
                while let Ok(newer) = rx.try_recv() {
                    job = newer;
                }
                let (generation, query) = job;
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| rb.search(&query)))
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("the search hit a bug")));
                if reply_tx.send((generation, query, result)).is_err() {
                    break;
                }
            }
        })
        .expect("spawning a thread");
    (tx, reply_rx)
}

fn open_in_browser(url: &str) {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return;
    }
    let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let _ = std::process::Command::new(opener)
        .arg(url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// OSC 52 puts text on the clipboard through the terminal, which also works over ssh.
fn copy_to_clipboard(text: &str) {
    use std::io::Write;
    let mut out = std::io::stdout();
    let _ = write!(out, "\x1b]52;c;{}\x07", base64(text.as_bytes()));
    let _ = out.flush();
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_rows_by_the_query_that_found_them() {
        let mut f = FindState::new();
        assert_eq!(f.label(), "STARTER PICKS");
        f.band = Band::Name;
        f.query = "jazzy".into();
        // rows still from the last search while "jazzy" is out
        f.results_for = Some(Query {
            field: Field::Name,
            text: "jazz".into(),
            sort: Sort::MostPlayed,
            page: 0,
        });
        assert_eq!(f.label(), "SEARCH \"jazz\"");
        f.results_for = Some(Query {
            field: Field::Country,
            text: "fr".into(),
            sort: Sort::MostPlayed,
            page: 0,
        });
        assert_eq!(f.label(), "COUNTRY FR");
    }

    #[test]
    fn encodes_base64() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"https://kexp.org"), "aHR0cHM6Ly9rZXhwLm9yZw==");
    }
}
