//! Playback: one pipeline thread per station pulls bytes off the network,
//! decodes them and fills a ring of stereo samples, and the sound card's
//! callback plays from that ring. The ring is the buffer the left reel shows.

pub mod convert;
pub mod decode;
mod output;
mod pipeline;

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;

pub use decode::Codec;
pub(crate) use pipeline::stopped;

/// How much audio we hold before playback starts.
pub const PREROLL_SECS: f32 = 4.0;
/// The ring holds this much; the buffer reel is full at 10 seconds.
pub const RING_SECS: f32 = 12.0;
pub const BUFFER_TARGET_SECS: f32 = 10.0;
/// Pause holds the connection this long, then lets it go.
pub const PAUSE_HOLD: Duration = Duration::from_secs(30);
/// The sound card calls back every few milliseconds; this long without a call means it's gone.
const DEVICE_QUIET: Duration = Duration::from_secs(3);
/// Don't try to open a new device more often than this.
const REBUILD_EVERY: Duration = Duration::from_secs(2);

/// The state of the network side, as the lamps and the track line see it.
#[derive(Debug, Clone, PartialEq)]
pub enum Link {
    Idle,
    Connecting,
    Streaming,
    /// Lost the stream, trying again. `attempt` counts from 1.
    Retrying {
        attempt: u32,
        next_try: Instant,
    },
    /// Gave up, or the stream can't be played at all.
    Failed(String),
}

/// Everything about the current stream that isn't a per-sample number.
#[derive(Debug, Clone)]
pub struct StreamInfo {
    pub link: Link,
    pub codec: Option<Codec>,
    pub rate: u32,
    pub channels: u16,
    /// The bitrate the server claims, in kbps.
    pub bitrate: Option<u32>,
    pub icy_name: Option<String>,
    /// The raw StreamTitle, exactly as sent.
    pub title: Option<String>,
    pub title_changed: Option<Instant>,
    /// True once the stream has sent a title that isn't empty.
    pub sends_titles: bool,
    pub bytes: u64,
    pub reconnects: u32,
    /// Bytes per second over the last few seconds.
    pub throughput: f32,
}

impl Default for StreamInfo {
    fn default() -> Self {
        StreamInfo {
            link: Link::Idle,
            codec: None,
            rate: 0,
            channels: 0,
            bitrate: None,
            icy_name: None,
            title: None,
            title_changed: None,
            sends_titles: false,
            bytes: 0,
            reconnects: 0,
            throughput: 0.0,
        }
    }
}

/// State shared between the UI, the pipeline thread and the audio callback.
pub(crate) struct Shared {
    pub gain: AtomicU32,
    pub paused: AtomicBool,
    /// Bumped on every station change; the callback empties the ring when it sees a new value.
    pub flush_gen: AtomicU64,
    /// Frames waiting in the ring, published by the callback.
    pub buffered: AtomicU32,
    /// The callback is playing audio rather than waiting for the preroll.
    pub playing: AtomicBool,
    /// Frames actually played since the station started.
    pub played: AtomicU64,
    pub info: Mutex<StreamInfo>,
    /// Set by the stream's error callback when the device goes away.
    pub device_lost: AtomicBool,
    /// Counts audio callbacks, so the player can tell when they stop coming.
    pub callbacks: AtomicU64,
}

impl Shared {
    fn gain(&self) -> f32 {
        f32::from_bits(self.gain.load(Ordering::Relaxed))
    }
}

/// What the UI reads each frame.
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub info: StreamInfo,
    pub buffered_secs: f32,
    pub playing: bool,
    pub paused: bool,
    pub listened_secs: f64,
}

struct Running {
    stop: Arc<AtomicBool>,
    handle: std::thread::JoinHandle<()>,
}

pub struct Player {
    shared: Arc<Shared>,
    rate: u32,
    producer: Arc<Mutex<rtrb::Producer<f32>>>,
    tap: rtrb::Consumer<f32>,
    running: Option<Running>,
    url: Option<String>,
    paused_at: Option<Instant>,
    /// Pause outlasted PAUSE_HOLD and the connection was dropped.
    released: bool,
    output: Option<output::Output>,
    /// Watching the callback heartbeat: the count last seen and when it moved.
    heartbeat: (u64, Instant),
    last_rebuild: Instant,
}

impl Player {
    pub fn new() -> Result<Player> {
        let shared = Arc::new(Shared {
            gain: AtomicU32::new(db_to_gain(-18.0).to_bits()),
            paused: AtomicBool::new(false),
            flush_gen: AtomicU64::new(0),
            buffered: AtomicU32::new(0),
            playing: AtomicBool::new(false),
            played: AtomicU64::new(0),
            info: Mutex::new(StreamInfo::default()),
            device_lost: AtomicBool::new(false),
            callbacks: AtomicU64::new(0),
        });
        let (out, rate, producer, tap) = output::Output::start(shared.clone())?;
        Ok(Player {
            shared,
            rate,
            producer: Arc::new(Mutex::new(producer)),
            tap,
            running: None,
            url: None,
            paused_at: None,
            released: false,
            output: Some(out),
            heartbeat: (0, Instant::now()),
            last_rebuild: Instant::now() - REBUILD_EVERY,
        })
    }

    /// Replace the sound card stream, after the device went away or stopped
    /// calling back. The ring is sized for the device's rate, so the
    /// pipeline restarts too, keeping the listening counter.
    fn rebuild_output(&mut self) {
        self.last_rebuild = Instant::now();
        let was_playing = self.running.is_some();
        self.halt();
        // drop the old stream first; some backends won't open a second one
        self.output = None;
        self.shared.device_lost.store(false, Ordering::Relaxed);
        match output::Output::start(self.shared.clone()) {
            Ok((out, rate, producer, tap)) => {
                *self.producer.lock().unwrap_or_else(|e| e.into_inner()) = producer;
                self.tap = tap;
                self.rate = rate;
                self.output = Some(out);
                self.heartbeat = (self.shared.callbacks.load(Ordering::Relaxed), Instant::now());
                if was_playing && !self.released {
                    self.start_pipeline(false);
                }
            }
            // no device at all right now; try again on a later tick
            Err(_) => self.shared.device_lost.store(true, Ordering::Relaxed),
        }
    }

    pub fn device_rate(&self) -> u32 {
        self.rate
    }

    /// Start playing a stream url, dropping whatever was playing.
    pub fn play(&mut self, url: &str) {
        self.halt();
        self.url = Some(url.to_string());
        self.paused_at = None;
        self.released = false;
        self.shared.paused.store(false, Ordering::Relaxed);
        self.start_pipeline(true);
    }

    fn start_pipeline(&mut self, reset_clock: bool) {
        let Some(url) = self.url.clone() else { return };
        {
            // hold the producer while flushing so nothing old slips in after the flush
            let _guard = self.producer.lock().unwrap_or_else(|e| e.into_inner());
            self.shared.flush_gen.fetch_add(1, Ordering::SeqCst);
            if reset_clock {
                self.shared.played.store(0, Ordering::Relaxed);
            }
            let mut info = self.shared.info.lock().unwrap_or_else(|e| e.into_inner());
            let reconnects = if reset_clock { 0 } else { info.reconnects };
            *info = StreamInfo {
                link: Link::Connecting,
                reconnects,
                ..StreamInfo::default()
            };
        }
        let stop = Arc::new(AtomicBool::new(false));
        let handle = pipeline::spawn(url, self.rate, self.shared.clone(), self.producer.clone(), stop.clone());
        self.running = Some(Running { stop, handle });
    }

    /// Stop the pipeline thread and wait for it to let go of the ring.
    fn halt(&mut self) {
        if let Some(r) = self.running.take() {
            r.stop.store(true, Ordering::SeqCst);
            // the thread checks the flag between reads; a stalled read can take a
            // while, so don't block the UI on it. It can't push once stopped.
            drop(r.handle);
        }
    }

    pub fn stop(&mut self) {
        self.halt();
        let _guard = self.producer.lock().unwrap_or_else(|e| e.into_inner());
        self.shared.flush_gen.fetch_add(1, Ordering::SeqCst);
        self.shared.paused.store(false, Ordering::Relaxed);
        self.paused_at = None;
        self.released = false;
        let mut info = self.shared.info.lock().unwrap_or_else(|e| e.into_inner());
        info.link = Link::Idle;
    }

    pub fn pause(&mut self) {
        if self.running.is_some() {
            self.shared.paused.store(true, Ordering::Relaxed);
            self.paused_at = Some(Instant::now());
        }
    }

    pub fn resume(&mut self) {
        if self.released {
            self.released = false;
            self.paused_at = None;
            self.shared.paused.store(false, Ordering::Relaxed);
            self.start_pipeline(false);
        } else if self.paused_at.take().is_some() {
            self.shared.paused.store(false, Ordering::Relaxed);
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused_at.is_some() || self.released
    }

    /// Retry now after a lost link.
    pub fn retry(&mut self) {
        if self.url.is_some() {
            self.halt();
            self.start_pipeline(false);
        }
    }

    pub fn set_volume_db(&self, db: f32, muted: bool) {
        let g = if muted { 0.0 } else { db_to_gain(db) };
        self.shared.gain.store(g.to_bits(), Ordering::Relaxed);
    }

    /// Call once per UI frame: lets go of a long pause and replaces the
    /// sound card stream if it has stopped working.
    pub fn tick(&mut self) {
        let calls = self.shared.callbacks.load(Ordering::Relaxed);
        if calls != self.heartbeat.0 {
            self.heartbeat = (calls, Instant::now());
        }
        let silent = self.heartbeat.1.elapsed() >= DEVICE_QUIET;
        if (self.shared.device_lost.load(Ordering::Relaxed) || silent) && self.last_rebuild.elapsed() >= REBUILD_EVERY {
            self.rebuild_output();
        }
        if let Some(at) = self.paused_at
            && !self.released
            && at.elapsed() >= PAUSE_HOLD
        {
            self.halt();
            self.released = true;
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let info = self.shared.info.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let buffered = self.shared.buffered.load(Ordering::Relaxed) as f32 / self.rate as f32;
        Snapshot {
            info,
            buffered_secs: if self.released { 0.0 } else { buffered },
            playing: self.shared.playing.load(Ordering::Relaxed) && !self.is_paused(),
            paused: self.is_paused(),
            listened_secs: self.shared.played.load(Ordering::Relaxed) as f64 / self.rate as f64,
        }
    }

    /// Samples the callback has just played, interleaved stereo, before the
    /// volume control. The meters read from here.
    pub fn tap(&mut self) -> &mut rtrb::Consumer<f32> {
        &mut self.tap
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.halt();
    }
}

pub fn db_to_gain(db: f32) -> f32 {
    if db <= -60.0 { 0.0 } else { 10f32.powf(db / 20.0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebuilds_output_when_the_device_goes_away() {
        // CI runners have no sound card; there's nothing to test there
        let Ok(mut player) = Player::new() else { return };
        player.set_volume_db(-60.0, true);
        std::thread::sleep(Duration::from_millis(200));
        player.shared.device_lost.store(true, Ordering::Relaxed);
        player.tick();
        assert!(!player.shared.device_lost.load(Ordering::Relaxed));
        assert!(player.output.is_some());
        let before = player.shared.callbacks.load(Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(300));
        assert!(
            player.shared.callbacks.load(Ordering::Relaxed) > before,
            "the new stream should be calling back"
        );
    }
}
