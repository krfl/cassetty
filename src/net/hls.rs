//! HLS: a playlist of short segments the client keeps re-fetching. This
//! turns a live HLS stream into one continuous byte stream of audio frames,
//! so the same decoders that play Icecast streams can play it.

use std::collections::VecDeque;
use std::io::{self, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use m3u8_rs::{MediaPlaylist, Playlist};

use super::http::Url;
use super::ts::{self, AudioKind};
use crate::USER_AGENT;

/// Start this many segments back from the live edge, so the buffer can fill.
const LIVE_OFFSET: usize = 3;
/// Most radio streams top out here; anything above is usually a video rung.
const MAX_AUDIO_BANDWIDTH: u64 = 400_000;

pub fn is_hls(content_type: &str, head: &[u8]) -> bool {
    let text = String::from_utf8_lossy(&head[..head.len().min(512)]).to_ascii_lowercase();
    let text = text.trim_start_matches('\u{feff}').trim_start();
    (content_type.contains("mpegurl") || text.starts_with("#extm3u")) && text.contains("#ext-x-")
}

fn unsupported(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, msg.to_string())
}

pub struct HlsReader {
    agent: ureq::Agent,
    playlist_url: Url,
    stop: Arc<AtomicBool>,
    queue: VecDeque<(u64, String)>,
    last_seq: Option<u64>,
    target: Duration,
    refreshed: Instant,
    /// When a new segment last turned up. A live playlist that stops growing
    /// is a dead stream, and the pipeline should reconnect.
    fresh: Instant,
    ended: bool,
    buf: Vec<u8>,
    pos: usize,
}

impl HlsReader {
    /// `url` is where `text` came from, after redirects.
    pub fn new(url: Url, text: &[u8], stop: Arc<AtomicBool>) -> io::Result<HlsReader> {
        let agent = ureq::Agent::config_builder()
            .user_agent(USER_AGENT)
            .timeout_global(Some(Duration::from_secs(15)))
            .build()
            .new_agent();
        let mut reader = HlsReader {
            agent,
            playlist_url: url.clone(),
            stop,
            queue: VecDeque::new(),
            last_seq: None,
            target: Duration::from_secs(6),
            refreshed: Instant::now(),
            fresh: Instant::now(),
            ended: false,
            buf: Vec::new(),
            pos: 0,
        };
        let media = match m3u8_rs::parse_playlist_res(text).map_err(|_| unsupported("unreadable HLS playlist"))? {
            Playlist::MediaPlaylist(m) => m,
            Playlist::MasterPlaylist(master) => {
                let variant = pick_variant(&master).ok_or_else(|| unsupported("HLS playlist has no audio"))?;
                reader.playlist_url = url.join(&variant).map_err(|e| unsupported(&e.to_string()))?;
                reader.fetch_playlist()?
            }
        };
        reader.take_segments(media, true)?;
        Ok(reader)
    }

    fn get(&self, url: &str) -> io::Result<Vec<u8>> {
        let resp = self
            .agent
            .get(url)
            .call()
            .map_err(|e| io::Error::other(e.to_string()))?;
        let mut body = Vec::new();
        resp.into_body()
            .into_with_config()
            .limit(16 * 1024 * 1024)
            .reader()
            .read_to_end(&mut body)?;
        Ok(body)
    }

    fn fetch_playlist(&mut self) -> io::Result<MediaPlaylist> {
        let text = self.get(&self.playlist_url.to_string())?;
        self.refreshed = Instant::now();
        match m3u8_rs::parse_playlist_res(&text) {
            Ok(Playlist::MediaPlaylist(m)) => Ok(m),
            _ => Err(io::Error::other("unreadable HLS media playlist")),
        }
    }

    fn take_segments(&mut self, media: MediaPlaylist, first: bool) -> io::Result<()> {
        self.target = Duration::from_secs(media.target_duration.max(1));
        self.ended = media.end_list;
        if media.segments.iter().any(|s| {
            s.key
                .as_ref()
                .is_some_and(|k| !matches!(k.method, m3u8_rs::KeyMethod::None))
        }) {
            return Err(unsupported("encrypted HLS"));
        }
        if media.segments.iter().any(|s| s.map.is_some()) {
            return Err(unsupported("fragmented MP4 HLS"));
        }
        let total = media.segments.len();
        // a packager restart sends the sequence numbers back down; start over
        // from the live edge rather than waiting for numbers we've passed
        let newest = (media.media_sequence + total as u64).checked_sub(1);
        let restart = !first && newest.is_some_and(|n| self.last_seq.is_some_and(|last| n < last));
        if restart {
            self.last_seq = None;
        }
        let first = first || restart;
        let skip = if first && !media.end_list {
            total.saturating_sub(LIVE_OFFSET)
        } else {
            0
        };
        for (i, seg) in media.segments.into_iter().enumerate().skip(skip) {
            let seq = media.media_sequence + i as u64;
            if self.last_seq.is_some_and(|last| seq <= last) {
                continue;
            }
            let uri = self
                .playlist_url
                .join(&seg.uri)
                .map_err(|e| io::Error::other(e.to_string()))?
                .to_string();
            self.queue.push_back((seq, uri));
            self.last_seq = Some(seq);
            self.fresh = Instant::now();
        }
        Ok(())
    }

    fn next_segment(&mut self) -> io::Result<bool> {
        while self.queue.is_empty() {
            if self.ended {
                return Ok(false);
            }
            // refresh about twice per target duration, as the spec suggests
            let wait = (self.target / 2).saturating_sub(self.refreshed.elapsed());
            let until = Instant::now() + wait;
            while Instant::now() < until {
                if self.stop.load(Ordering::SeqCst) {
                    return Err(crate::audio::stopped());
                }
                thread::sleep(Duration::from_millis(50));
            }
            let media = self.fetch_playlist()?;
            self.take_segments(media, false)?;
            if self.queue.is_empty() && self.fresh.elapsed() > self.target * 3 {
                return Err(io::Error::other("the HLS playlist stopped updating"));
            }
        }
        let (_, uri) = self.queue.pop_front().expect("queue isn't empty");
        let data = self.get(&uri)?;
        self.buf = if data.first() == Some(&0x47) {
            match ts::demux_audio(&data) {
                Some((AudioKind::Adts | AudioKind::Mpeg, es)) => es,
                None => return Err(unsupported("HLS segment without audio")),
            }
        } else {
            ts::skip_id3(&data).to_vec()
        };
        self.pos = 0;
        Ok(true)
    }
}

impl Read for HlsReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while self.pos >= self.buf.len() {
            if self.stop.load(Ordering::SeqCst) {
                return Err(crate::audio::stopped());
            }
            if !self.next_segment()? {
                return Ok(0);
            }
        }
        let n = out.len().min(self.buf.len() - self.pos);
        out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

/// Pick the variant to play: the best one that still looks like audio.
fn pick_variant(master: &m3u8_rs::MasterPlaylist) -> Option<String> {
    let mut variants: Vec<_> = master.variants.iter().filter(|v| !v.is_i_frame).collect();
    variants.sort_by_key(|v| v.bandwidth);
    let audio_only = |v: &&m3u8_rs::VariantStream| v.resolution.is_none() && v.video.is_none();
    variants
        .iter()
        .rev()
        .find(|v| audio_only(v) && v.bandwidth <= MAX_AUDIO_BANDWIDTH)
        .or_else(|| variants.iter().find(|v| audio_only(v)))
        .or_else(|| variants.first())
        .map(|v| v.uri.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reader() -> HlsReader {
        let agent = ureq::Agent::config_builder().build().new_agent();
        HlsReader {
            agent,
            playlist_url: Url::parse("https://cdn.example/live/index.m3u8").unwrap(),
            stop: Arc::new(AtomicBool::new(false)),
            queue: VecDeque::new(),
            last_seq: None,
            target: Duration::from_secs(6),
            refreshed: Instant::now(),
            fresh: Instant::now(),
            ended: false,
            buf: Vec::new(),
            pos: 0,
        }
    }

    fn media(first_seq: u64, count: u64) -> MediaPlaylist {
        let mut text = format!("#EXTM3U\n#EXT-X-TARGETDURATION:6\n#EXT-X-MEDIA-SEQUENCE:{first_seq}\n");
        for i in 0..count {
            text.push_str(&format!("#EXTINF:6.0,\nseg{}.ts\n", first_seq + i));
        }
        match m3u8_rs::parse_playlist_res(text.as_bytes()) {
            Ok(Playlist::MediaPlaylist(m)) => m,
            _ => panic!("bad test playlist"),
        }
    }

    #[test]
    fn follows_the_live_edge() {
        let mut r = reader();
        r.take_segments(media(100, 6), true).unwrap();
        let seqs: Vec<u64> = r.queue.iter().map(|(s, _)| *s).collect();
        assert_eq!(seqs, vec![103, 104, 105]);
        // the next refresh adds only what's new
        r.queue.clear();
        r.take_segments(media(102, 6), false).unwrap();
        assert_eq!(r.queue.iter().map(|(s, _)| *s).collect::<Vec<_>>(), vec![106, 107]);
    }

    #[test]
    fn starts_over_when_the_sequence_resets() {
        let mut r = reader();
        r.take_segments(media(5000, 6), true).unwrap();
        r.queue.clear();
        r.take_segments(media(1, 6), false).unwrap();
        assert_eq!(r.queue.iter().map(|(s, _)| *s).collect::<Vec<_>>(), vec![4, 5, 6]);
    }

    #[test]
    fn spots_hls() {
        assert!(is_hls("application/vnd.apple.mpegurl", b"#EXTM3U\n#EXT-X-VERSION:3\n"));
        assert!(is_hls("text/plain", b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1"));
        assert!(!is_hls("audio/x-mpegurl", b"#EXTM3U\n#EXTINF:-1,Radio\nhttp://a/b\n"));
    }

    #[test]
    fn picks_audio_variants() {
        let text = b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=64000,CODECS=\"mp4a.40.5\"\nlow.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=128000,CODECS=\"mp4a.40.2\"\nmid.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=2000000,RESOLUTION=1280x720\nvideo.m3u8\n";
        let Ok(Playlist::MasterPlaylist(m)) = m3u8_rs::parse_playlist_res(text) else {
            panic!()
        };
        assert_eq!(pick_variant(&m).as_deref(), Some("mid.m3u8"));
    }
}
