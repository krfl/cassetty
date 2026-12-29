//! One thread per station: connect, find out what the stream is, decode it
//! and keep the ring topped up. Reconnects quietly when the stream drops,
//! which on a healthy buffer the listener never notices.

use std::io::{self, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::convert::Converter;
use super::decode::{self, DecodeError};
use super::{BUFFER_TARGET_SECS, Link, Shared};
use crate::net::hls::{self, HlsReader};
use crate::net::http::{self, HttpError};
use crate::net::icy::IcyReader;
use crate::net::playlist;

/// Waits between reconnect attempts. The first retry is immediate: some
/// stations drop every listener every few hours on purpose.
const BACKOFF: [u64; 5] = [0, 2, 4, 8, 16];
/// A connection that played this long counts as healthy again.
const HEALTHY: Duration = Duration::from_secs(30);
/// How many bytes we look at to work out what a stream is.
const HEAD: usize = 4096;

enum Failure {
    /// Worth trying again.
    Retry(String),
    /// Trying again won't help.
    Fatal(String),
    /// We were told to stop.
    Stopped,
}

pub(super) fn spawn(
    url: String,
    rate: u32,
    shared: Arc<Shared>,
    producer: Arc<Mutex<rtrb::Producer<f32>>>,
    stop: Arc<AtomicBool>,
) -> thread::JoinHandle<()> {
    thread::Builder::new()
        .name("cassetty-stream".into())
        .spawn(move || {
            // a decoder bug on one odd stream shouldn't take the app with it
            let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run(&url, rate, &shared, &producer, &stop)
            }));
            if ok.is_err() {
                set_link(
                    &shared,
                    &stop,
                    Link::Failed("cassetty hit a bug playing this stream".into()),
                );
            }
        })
        .expect("spawning a thread")
}

/// Update the stream info, unless this pipeline has been stopped. The flag
/// is checked under the lock: the player sets it before the next station
/// resets the info, so a stopped thread can never write over the new one.
fn with_info(shared: &Shared, stop: &AtomicBool, f: impl FnOnce(&mut super::StreamInfo)) {
    let mut info = shared.info.lock().unwrap_or_else(|e| e.into_inner());
    if !stop.load(Ordering::SeqCst) {
        f(&mut info);
    }
}

fn set_link(shared: &Shared, stop: &AtomicBool, link: Link) {
    with_info(shared, stop, |info| info.link = link);
}

fn run(url: &str, rate: u32, shared: &Arc<Shared>, producer: &Mutex<rtrb::Producer<f32>>, stop: &Arc<AtomicBool>) {
    let mut attempt = 0u32;
    loop {
        let started = Instant::now();
        let reason = match play_once(url, rate, shared, producer, stop, 0) {
            Ok(()) | Err(Failure::Stopped) => return,
            Err(Failure::Fatal(msg)) => {
                set_link(shared, stop, Link::Failed(msg));
                return;
            }
            Err(Failure::Retry(msg)) => msg,
        };
        if stop.load(Ordering::SeqCst) {
            return;
        }
        if started.elapsed() >= HEALTHY {
            attempt = 0;
        }
        attempt += 1;
        if attempt as usize > BACKOFF.len() {
            set_link(shared, stop, Link::Failed(reason));
            return;
        }
        with_info(shared, stop, |info| info.reconnects += 1);
        let next_try = Instant::now() + Duration::from_secs(BACKOFF[attempt as usize - 1]);
        set_link(shared, stop, Link::Retrying { attempt, next_try });
        while Instant::now() < next_try {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
}

fn http_failure(e: HttpError) -> Failure {
    match e {
        HttpError::BadUrl(u) => Failure::Fatal(format!("bad stream address {u}")),
        HttpError::Status(s) if (400..500).contains(&s) && s != 408 && s != 429 => {
            Failure::Fatal(format!("the station's server said {s}"))
        }
        other => Failure::Retry(other.to_string()),
    }
}

fn decode_failure(e: DecodeError, stop: &AtomicBool) -> Failure {
    if stop.load(Ordering::SeqCst) {
        return Failure::Stopped;
    }
    match e {
        DecodeError::Unsupported(msg) => Failure::Fatal(format!("can't play this stream ({msg})")),
        DecodeError::Io(e) if e.kind() == io::ErrorKind::Unsupported => {
            Failure::Fatal(format!("can't play this stream ({e})"))
        }
        DecodeError::Io(e) => Failure::Retry(e.to_string()),
        DecodeError::Ended => Failure::Retry("the stream ended".into()),
    }
}

/// Counts bytes for the readouts and stops reading as soon as we're told to.
struct Counting {
    inner: Box<dyn Read + Send + Sync>,
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
    window_start: Instant,
    window_bytes: u64,
}

impl Counting {
    fn new(inner: Box<dyn Read + Send + Sync>, shared: &Arc<Shared>, stop: &Arc<AtomicBool>) -> Counting {
        Counting {
            inner,
            shared: shared.clone(),
            stop: stop.clone(),
            window_start: Instant::now(),
            window_bytes: 0,
        }
    }
}

impl Read for Counting {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.stop.load(Ordering::SeqCst) {
            return Err(stopped());
        }
        let n = self.inner.read(buf)?;
        // a read can block for seconds, so look again before handing anything on
        if self.stop.load(Ordering::SeqCst) {
            return Err(stopped());
        }
        self.window_bytes += n as u64;
        let elapsed = self.window_start.elapsed();
        let window = self.window_bytes;
        with_info(&self.shared, &self.stop, |info| {
            info.bytes += n as u64;
            if elapsed >= Duration::from_secs(2) {
                info.throughput = window as f32 / elapsed.as_secs_f32();
            }
        });
        if elapsed >= Duration::from_secs(2) {
            self.window_start = Instant::now();
            self.window_bytes = 0;
        }
        Ok(n)
    }
}

/// The error a stopped pipeline's reads return. Not `Interrupted`: std's
/// `read_exact` and `read_to_end`, and Symphonia, retry that forever.
pub(crate) fn stopped() -> io::Error {
    io::Error::new(io::ErrorKind::ConnectionAborted, "stopped")
}

/// Read up to `n` bytes, fewer if the stream ends first.
fn read_head(r: &mut dyn Read, n: usize) -> io::Result<Vec<u8>> {
    let mut head = vec![0u8; n];
    let mut got = 0;
    while got < n {
        match r.read(&mut head[got..])? {
            0 => break,
            k => got += k,
        }
    }
    head.truncate(got);
    Ok(head)
}

fn play_once(
    url: &str,
    rate: u32,
    shared: &Arc<Shared>,
    producer: &Mutex<rtrb::Producer<f32>>,
    stop: &Arc<AtomicBool>,
    depth: u8,
) -> Result<(), Failure> {
    let resp = http::get(url, &[("Icy-MetaData", "1")]).map_err(http_failure)?;
    if stop.load(Ordering::SeqCst) {
        return Err(Failure::Stopped);
    }
    let content_type = resp.content_type();
    let metaint = resp.icy_metaint();
    let final_url = resp.url.clone();
    with_info(shared, stop, |info| {
        info.icy_name = resp
            .header("icy-name")
            .map(str::to_string)
            .filter(|s| !s.trim().is_empty());
        info.bitrate = resp
            .header("icy-br")
            .and_then(|v| v.split(',').next())
            .and_then(|v| v.trim().parse().ok());
    });

    let counting = Counting::new(resp.body, shared, stop);
    let mut reader: Box<dyn Read + Send + Sync> = match metaint {
        Some(n) => {
            let (shared, stop) = (shared.clone(), stop.clone());
            Box::new(IcyReader::new(counting, n, move |title| {
                with_info(&shared, &stop, |info| {
                    // an empty title between songs doesn't count; NTS only ever sends empty ones
                    if !title.trim().is_empty() {
                        info.sends_titles = true;
                    }
                    if info.title.as_deref() != Some(title.as_str()) {
                        info.title = Some(title);
                        info.title_changed = Some(Instant::now());
                    }
                });
            }))
        }
        None => Box::new(counting),
    };

    let head = read_head(&mut reader, HEAD).map_err(|e| decode_failure(e.into(), stop))?;
    if head.is_empty() {
        return Err(Failure::Retry("the stream sent nothing".into()));
    }
    if hls::is_hls(&content_type, &head) {
        let mut text = head;
        reader
            .take(1 << 20)
            .read_to_end(&mut text)
            .map_err(|e| decode_failure(e.into(), stop))?;
        let hls = HlsReader::new(final_url, &text, stop.clone()).map_err(|e| decode_failure(e.into(), stop))?;
        let mut reader: Box<dyn Read + Send + Sync> = Box::new(Counting::new(Box::new(hls), shared, stop));
        let head = read_head(&mut reader, HEAD).map_err(|e| decode_failure(e.into(), stop))?;
        return decode_loop("", head, reader, rate, shared, producer, stop);
    }
    if playlist::looks_like_playlist(&content_type, &head) {
        if depth >= 3 {
            return Err(Failure::Fatal("the playlist only points at other playlists".into()));
        }
        let mut text = head;
        reader
            .take(64 * 1024)
            .read_to_end(&mut text)
            .map_err(|e| decode_failure(e.into(), stop))?;
        let urls = playlist::parse(&String::from_utf8_lossy(&text));
        let Some(next) = urls.into_iter().next() else {
            return Err(Failure::Fatal("the playlist has no streams in it".into()));
        };
        return play_once(&next, rate, shared, producer, stop, depth + 1);
    }
    decode_loop(&content_type, head, reader, rate, shared, producer, stop)
}

fn decode_loop(
    content_type: &str,
    head: Vec<u8>,
    reader: Box<dyn Read + Send + Sync>,
    rate: u32,
    shared: &Arc<Shared>,
    producer: &Mutex<rtrb::Producer<f32>>,
    stop: &Arc<AtomicBool>,
) -> Result<(), Failure> {
    let mut decoder = decode::open(content_type, head, reader).map_err(|e| decode_failure(e, stop))?;
    let mut converter = Converter::new(rate);
    let mut out = Vec::with_capacity(16 * 1024);
    let target = (rate as f32 * BUFFER_TARGET_SECS) as usize * 2;
    let mut announced: Option<decode::Codec> = None;
    loop {
        let pcm = decoder.next_pcm().map_err(|e| decode_failure(e, stop))?;
        // HE-AAC only shows itself once frames decode, so keep the codec current
        if announced != Some(decoder.codec()) {
            let first = announced.is_none();
            announced = Some(decoder.codec());
            with_info(shared, stop, |info| {
                info.codec = announced;
                info.rate = pcm.rate;
                info.channels = pcm.channels;
                if first {
                    info.link = Link::Streaming;
                }
            });
        }
        out.clear();
        converter.push(pcm.rate, pcm.channels, &pcm.samples, &mut out);
        push_all(&out, producer, stop, target)?;
    }
}

/// Push samples into the ring, waiting while it's at the buffer target.
/// Waiting here stops us reading the socket, which is how a paused or
/// far-ahead stream slows the server down.
fn push_all(
    samples: &[f32],
    producer: &Mutex<rtrb::Producer<f32>>,
    stop: &AtomicBool,
    target: usize,
) -> Result<(), Failure> {
    let mut rest = samples;
    while !rest.is_empty() {
        {
            let mut p = producer.lock().unwrap_or_else(|e| e.into_inner());
            // checked under the lock: once a new station flushes, an old thread must not push
            if stop.load(Ordering::SeqCst) {
                return Err(Failure::Stopped);
            }
            let used = p.buffer().capacity() - p.slots();
            let room = target.saturating_sub(used).min(p.slots());
            // keep frames whole
            let n = (room.min(rest.len())) & !1;
            if n > 0 {
                if let Ok(mut chunk) = p.write_chunk_uninit(n) {
                    let (a, b) = chunk.as_mut_slices();
                    let (ra, rb) = rest[..n].split_at(a.len());
                    for (d, s) in a.iter_mut().zip(ra) {
                        d.write(*s);
                    }
                    for (d, s) in b.iter_mut().zip(rb) {
                        d.write(*s);
                    }
                    // SAFETY: every slot in both slices was written just above
                    unsafe { chunk.commit_all() };
                }
                rest = &rest[n..];
                continue;
            }
        }
        thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::icy::IcyReader;

    /// A source that has a few bytes and then blocks until it's told to stop.
    struct Slow(usize);

    impl Read for Slow {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.0 == 0 {
                return Ok(0);
            }
            let n = buf.len().min(self.0).min(4);
            self.0 -= n;
            buf[..n].fill(0);
            Ok(n)
        }
    }

    #[test]
    fn a_stopped_read_ends_icy_reads_instead_of_spinning() {
        let shared = Arc::new(Shared {
            gain: Default::default(),
            paused: Default::default(),
            flush_gen: Default::default(),
            buffered: Default::default(),
            playing: Default::default(),
            played: Default::default(),
            info: Mutex::new(Default::default()),
            device_lost: Default::default(),
            callbacks: Default::default(),
        });
        let stop = Arc::new(AtomicBool::new(false));
        let counting = Counting::new(Box::new(Slow(1 << 20)), &shared, &stop);
        // stop right at a metadata boundary: the next read is the ICY length byte,
        // which IcyReader reads with read_exact
        let mut icy = IcyReader::new(counting, 4, |_| {});
        let mut buf = [0u8; 4];
        assert_eq!(icy.read(&mut buf).unwrap(), 4);
        stop.store(true, Ordering::SeqCst);
        let err = icy.read(&mut buf).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::ConnectionAborted);
    }
}
