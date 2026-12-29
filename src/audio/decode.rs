//! Turning stream bytes into PCM.
//!
//! AAC goes to rusty_aac, which handles HE-AAC (SBR) and HE-AACv2 (parametric
//! stereo). Symphonia only does AAC-LC and plays HE-AAC at half rate without
//! complaint, so it never sees AAC. Everything else goes to Symphonia.

use std::io::{self, Cursor, Read};

use symphonia::core::codecs::audio::{AudioCodecId, AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::{MediaSourceStream, ReadOnlySource};
use symphonia::core::meta::MetadataOptions;
use thiserror::Error;

/// One block of decoded audio, interleaved, in [-1, 1].
pub struct Pcm {
    pub rate: u32,
    pub channels: u16,
    pub samples: Vec<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    Mp3,
    AacLc,
    HeAac,
    HeAacV2,
    Vorbis,
    Flac,
    Opus,
    Other,
}

impl Codec {
    /// The name the lamps and readouts use.
    pub fn label(self) -> &'static str {
        match self {
            Codec::Mp3 => "MP3",
            Codec::AacLc => "AAC",
            Codec::HeAac => "HE-AAC",
            Codec::HeAacV2 => "HE-AACv2",
            Codec::Vorbis => "VORBIS",
            Codec::Flac => "FLAC",
            Codec::Opus => "OPUS",
            Codec::Other => "AUDIO",
        }
    }
}

#[derive(Debug, Error)]
pub enum DecodeError {
    #[error("network: {0}")]
    Io(#[from] io::Error),
    #[error("can't play this stream: {0}")]
    Unsupported(String),
    #[error("stream ended")]
    Ended,
}

pub trait Decoder: Send {
    /// The next block of audio, or `Ended` when the stream stops.
    fn next_pcm(&mut self) -> Result<Pcm, DecodeError>;
    fn codec(&self) -> Codec;
}

/// What a stream's headers and first bytes say it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Adts,
    Mpeg,
    Ogg,
    Flac,
    Unknown,
}

pub fn sniff(content_type: &str, head: &[u8]) -> Kind {
    if head.starts_with(b"OggS") {
        return Kind::Ogg;
    }
    if head.starts_with(b"fLaC") {
        return Kind::Flac;
    }
    let by_bytes = first_sync(head);
    let by_type = match content_type {
        t if t.contains("aac") || t == "audio/x-hx-aac-adts" => Some(Kind::Adts),
        "audio/mpeg" | "audio/mp3" | "audio/x-mpeg" | "audio/mpeg3" => Some(Kind::Mpeg),
        t if t.contains("ogg") || t.contains("opus") || t.contains("vorbis") => Some(Kind::Ogg),
        t if t.contains("flac") => Some(Kind::Flac),
        _ => None,
    };
    // two frames in a row beat the content type; servers do mislabel streams
    match (by_bytes, by_type) {
        (Some(k), _) => k,
        (None, Some(k)) => k,
        (None, None) => Kind::Unknown,
    }
}

/// Find the first place two audio frames sit back to back and say whether
/// they're ADTS or MPEG audio. One sync word alone proves nothing: a head
/// can start mid-frame, and 0xFFF turns up inside both kinds of frame data.
fn first_sync(head: &[u8]) -> Option<Kind> {
    let mut start = 0;
    if head.len() >= 10 && head.starts_with(b"ID3") {
        let size = head[6..10]
            .iter()
            .fold(0usize, |acc, &b| (acc << 7) | (b & 0x7F) as usize);
        start = (10 + size).min(head.len());
    }
    let h = &head[start..];
    for i in 0..h.len().saturating_sub(4) {
        if h[i] != 0xFF || (h[i + 1] & 0xE0) != 0xE0 {
            continue;
        }
        if let Some(len) = adts_frame_len(&h[i..])
            && adts_frame_len(h.get(i + len..).unwrap_or(&[])).is_some()
        {
            return Some(Kind::Adts);
        }
        if let Some(hdr) = MpegHeader::parse(&h[i..])
            && let Some(next) = h.get(i + hdr.len..).and_then(MpegHeader::parse)
            && next.same_stream(&hdr)
        {
            return Some(Kind::Mpeg);
        }
    }
    None
}

fn adts_frame_len(data: &[u8]) -> Option<usize> {
    let hdr = rusty_aac::parse_adts(data).ok()?;
    (hdr.frame_length > hdr.header_len && hdr.frame_length <= 8192).then_some(hdr.frame_length)
}

/// An MPEG audio frame header, checked well enough to tell a real frame from
/// a stray sync word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MpegHeader {
    version: u8,
    layer: u8,
    rate: u32,
    len: usize,
}

impl MpegHeader {
    fn parse(d: &[u8]) -> Option<MpegHeader> {
        if d.len() < 4 || d[0] != 0xFF || (d[1] & 0xE0) != 0xE0 {
            return None;
        }
        let version = (d[1] >> 3) & 0x03; // 3 = MPEG-1, 2 = MPEG-2, 0 = MPEG-2.5, 1 reserved
        let layer = (d[1] >> 1) & 0x03; // 3 = I, 2 = II, 1 = III, 0 reserved
        let bitrate_index = (d[2] >> 4) as usize;
        let rate_index = ((d[2] >> 2) & 0x03) as usize;
        let padding = ((d[2] >> 1) & 0x01) as usize;
        let emphasis = d[3] & 0x03;
        // free format (0) has no length to check, 15 and the rest are invalid
        if version == 1 || layer == 0 || bitrate_index == 0 || bitrate_index == 15 || rate_index == 3 || emphasis == 2 {
            return None;
        }
        const RATES: [[u32; 3]; 3] = [
            [11_025, 12_000, 8_000],
            [22_050, 24_000, 16_000],
            [44_100, 48_000, 32_000],
        ];
        const KBPS_V1: [[u32; 15]; 3] = [
            [0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448],
            [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384],
            [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320],
        ];
        const KBPS_V2: [[u32; 15]; 2] = [
            [0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256],
            [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
        ];
        let mpeg1 = version == 3;
        let rate = RATES[match version {
            3 => 2,
            2 => 1,
            _ => 0,
        }][rate_index];
        let kbps = match (mpeg1, layer) {
            (true, 3) => KBPS_V1[0][bitrate_index],
            (true, 2) => KBPS_V1[1][bitrate_index],
            (true, _) => KBPS_V1[2][bitrate_index],
            (false, 3) => KBPS_V2[0][bitrate_index],
            (false, _) => KBPS_V2[1][bitrate_index],
        } as usize;
        let bps = kbps * 1000;
        let rate_us = rate as usize;
        let len = match layer {
            3 => (12 * bps / rate_us + padding) * 4,
            1 if !mpeg1 => 72 * bps / rate_us + padding,
            _ => 144 * bps / rate_us + padding,
        };
        (len > 4).then_some(MpegHeader {
            version,
            layer,
            rate,
            len,
        })
    }

    fn same_stream(&self, other: &MpegHeader) -> bool {
        self.version == other.version && self.layer == other.layer && self.rate == other.rate
    }
}

/// Build a decoder for a stream whose first bytes are `head`.
pub fn open(
    content_type: &str,
    head: Vec<u8>,
    rest: Box<dyn Read + Send + Sync>,
) -> Result<Box<dyn Decoder>, DecodeError> {
    let kind = sniff(content_type, &head);
    let reader: Box<dyn Read + Send + Sync> = Box::new(Cursor::new(head).chain(rest));
    match kind {
        Kind::Adts => Ok(Box::new(AdtsDecoder::new(reader))),
        Kind::Mpeg => SymphoniaDecoder::open(reader, Some("mp3")),
        Kind::Ogg => SymphoniaDecoder::open(reader, Some("ogg")),
        Kind::Flac => SymphoniaDecoder::open(reader, Some("flac")),
        Kind::Unknown => Err(DecodeError::Unsupported(if content_type.is_empty() {
            "unknown format".to_string()
        } else {
            content_type.to_string()
        })),
    }
}

// ---------------------------------------------------------------------------
// ADTS AAC
// ---------------------------------------------------------------------------

pub struct AdtsDecoder {
    reader: Box<dyn Read + Send + Sync>,
    buf: Vec<u8>,
    pos: usize,
    dec: rusty_aac::AacDecoder,
    codec: Codec,
    failures: u32,
    /// Bytes skipped looking for sync since the last good frame.
    skipped: usize,
}

/// Skipping this much without finding a frame means it isn't AAC after all.
const MAX_SKIP: usize = 256 * 1024;

impl AdtsDecoder {
    pub fn new(reader: Box<dyn Read + Send + Sync>) -> Self {
        AdtsDecoder {
            reader,
            buf: Vec::with_capacity(64 * 1024),
            pos: 0,
            dec: rusty_aac::AacDecoder::new(),
            codec: Codec::AacLc,
            failures: 0,
            skipped: 0,
        }
    }

    fn skip(&mut self, n: usize) -> Result<(), DecodeError> {
        self.pos += n;
        self.skipped += n;
        if self.skipped > MAX_SKIP {
            return Err(DecodeError::Unsupported("no AAC frames in the stream".into()));
        }
        Ok(())
    }

    /// Make sure at least `n` unread bytes are buffered.
    fn fill(&mut self, n: usize) -> Result<(), DecodeError> {
        if self.pos > 32 * 1024 {
            self.buf.drain(..self.pos);
            self.pos = 0;
        }
        let mut chunk = [0u8; 8192];
        while self.buf.len() - self.pos < n {
            let got = self.reader.read(&mut chunk)?;
            if got == 0 {
                return Err(DecodeError::Ended);
            }
            self.buf.extend_from_slice(&chunk[..got]);
        }
        Ok(())
    }
}

impl Decoder for AdtsDecoder {
    fn next_pcm(&mut self) -> Result<Pcm, DecodeError> {
        loop {
            self.fill(9)?;
            let data = &self.buf[self.pos..];
            if !rusty_aac::is_adts(data) {
                // lost sync: slide forward to the next 0xFFF
                let skip = data[1..].iter().position(|&b| b == 0xFF).map_or(data.len(), |i| i + 1);
                self.skip(skip)?;
                continue;
            }
            let hdr = match rusty_aac::parse_adts(data) {
                Ok(h) if h.frame_length >= h.header_len && h.frame_length <= 8192 => h,
                _ => {
                    self.skip(1)?;
                    continue;
                }
            };
            self.fill(hdr.frame_length)?;
            let frame = &self.buf[self.pos..self.pos + hdr.frame_length];
            let result = self.dec.decode(frame, None);
            self.pos += hdr.frame_length;
            match result {
                Ok(out) if !out.samples.is_empty() => {
                    self.failures = 0;
                    self.skipped = 0;
                    self.codec = if out.channels == 2 && hdr.channels == 1 {
                        Codec::HeAacV2
                    } else if out.sample_rate >= hdr.sample_rate * 2 {
                        Codec::HeAac
                    } else {
                        Codec::AacLc
                    };
                    return Ok(Pcm {
                        rate: out.sample_rate,
                        channels: out.channels,
                        samples: out.samples,
                    });
                }
                Ok(_) | Err(rusty_aac::Error::Again) => continue,
                Err(e) => {
                    // one bad frame is normal on a live stream; a long run isn't
                    self.failures += 1;
                    if self.failures > 50 {
                        return Err(DecodeError::Unsupported(e.to_string()));
                    }
                }
            }
        }
    }

    fn codec(&self) -> Codec {
        self.codec
    }
}

// ---------------------------------------------------------------------------
// Symphonia: MP3, Ogg Vorbis, FLAC
// ---------------------------------------------------------------------------

/// Symphonia reads every container; it decodes everything but Opus, which
/// goes to opus-decoder.
enum Inner {
    Symphonia(Box<dyn AudioDecoder>),
    Opus {
        dec: Box<opus_decoder::OpusDecoder>,
        channels: usize,
        scratch: Vec<f32>,
    },
}

pub struct SymphoniaDecoder {
    format: Box<dyn FormatReader>,
    inner: Inner,
    track: u32,
    codec: Codec,
    failures: u32,
}

impl SymphoniaDecoder {
    pub fn open(reader: Box<dyn Read + Send + Sync>, ext: Option<&str>) -> Result<Box<dyn Decoder>, DecodeError> {
        let mss = MediaSourceStream::new(Box::new(ReadOnlySource::new(reader)), Default::default());
        let mut hint = Hint::new();
        if let Some(ext) = ext {
            hint.with_extension(ext);
        }
        let format = symphonia::default::get_probe()
            .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
            .map_err(sym_err)?;
        let (track, codec, inner) = Self::make_inner(&*format)?;
        Ok(Box::new(SymphoniaDecoder {
            format,
            inner,
            track,
            codec,
            failures: 0,
        }))
    }

    /// A decoder for the format's current audio track. Chained Ogg streams
    /// start a new logical stream at every track change, so this runs again then.
    fn make_inner(format: &dyn FormatReader) -> Result<(u32, Codec, Inner), DecodeError> {
        let track = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| DecodeError::Unsupported("no audio track".into()))?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or_else(|| DecodeError::Unsupported("no audio parameters".into()))?;
        let codec = codec_of(params.codec);
        let inner = if codec == Codec::Opus {
            // Opus always decodes at 48 kHz; stereo unless the header says mono
            let channels = params.channels.as_ref().map_or(2, |c| c.count()).clamp(1, 2);
            let dec = opus_decoder::OpusDecoder::new(48_000, channels)
                .map_err(|e| DecodeError::Unsupported(format!("Opus: {e:?}")))?;
            Inner::Opus {
                dec: Box::new(dec),
                channels,
                scratch: vec![0.0; 5760 * channels],
            }
        } else {
            Inner::Symphonia(
                symphonia::default::get_codecs()
                    .make_audio_decoder(params, &AudioDecoderOptions::default())
                    .map_err(sym_err)?,
            )
        };
        Ok((track.id, codec, inner))
    }
}

fn codec_of(id: AudioCodecId) -> Codec {
    use symphonia::core::codecs::audio::well_known::*;
    match id {
        CODEC_ID_MP3 | CODEC_ID_MP2 | CODEC_ID_MP1 => Codec::Mp3,
        CODEC_ID_VORBIS => Codec::Vorbis,
        CODEC_ID_FLAC => Codec::Flac,
        CODEC_ID_OPUS => Codec::Opus,
        _ => Codec::Other,
    }
}

fn sym_err(e: SymError) -> DecodeError {
    match e {
        SymError::IoError(e) if e.kind() == io::ErrorKind::UnexpectedEof => DecodeError::Ended,
        SymError::IoError(e) => DecodeError::Io(e),
        other => DecodeError::Unsupported(other.to_string()),
    }
}

impl Decoder for SymphoniaDecoder {
    fn next_pcm(&mut self) -> Result<Pcm, DecodeError> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => return Err(DecodeError::Ended),
                Err(SymError::ResetRequired) => {
                    let (track, codec, inner) = Self::make_inner(&*self.format)?;
                    (self.track, self.codec, self.inner) = (track, codec, inner);
                    continue;
                }
                Err(e) => return Err(sym_err(e)),
            };
            if packet.track_id != self.track {
                continue;
            }
            let decoder = match &mut self.inner {
                Inner::Opus { dec, channels, scratch } => match dec.decode_float(&packet.data, scratch, false) {
                    Ok(frames) if frames > 0 => {
                        self.failures = 0;
                        let samples = scratch[..frames * *channels].to_vec();
                        return Ok(Pcm {
                            rate: 48_000,
                            channels: *channels as u16,
                            samples,
                        });
                    }
                    Ok(_) => continue,
                    Err(e) => {
                        self.failures += 1;
                        if self.failures > 50 {
                            return Err(DecodeError::Unsupported(format!("Opus: {e:?}")));
                        }
                        continue;
                    }
                },
                Inner::Symphonia(d) => d,
            };
            match decoder.decode(&packet) {
                Ok(buf) => {
                    self.failures = 0;
                    let spec = buf.spec();
                    let rate = spec.rate();
                    let channels = spec.channels().count() as u16;
                    let mut samples = vec![0f32; buf.samples_interleaved()];
                    buf.copy_to_slice_interleaved(&mut samples);
                    if samples.is_empty() {
                        continue;
                    }
                    return Ok(Pcm {
                        rate,
                        channels,
                        samples,
                    });
                }
                Err(SymError::DecodeError(e)) => {
                    self.failures += 1;
                    if self.failures > 50 {
                        return Err(DecodeError::Unsupported(e.to_string()));
                    }
                }
                Err(e) => return Err(sym_err(e)),
            }
        }
    }

    fn codec(&self) -> Codec {
        self.codec
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_formats() {
        let mp3 = two_mp3_frames();
        assert_eq!(sniff("audio/mpeg", &mp3), Kind::Mpeg);
        assert_eq!(sniff("", &mp3), Kind::Mpeg);
        // servers that send MP3 labelled as AAC exist; two frames in a row win
        assert_eq!(sniff("audio/aac", &mp3), Kind::Mpeg);
        assert_eq!(sniff("application/ogg", b"OggS\0\x02"), Kind::Ogg);
        assert_eq!(sniff("audio/aacp", &[]), Kind::Adts);
        assert_eq!(sniff("text/html", b"<html>"), Kind::Unknown);
        // a lone sync word decides nothing; the content type does
        assert_eq!(sniff("audio/aac", &[0xFF, 0xFB, 0x90, 0x64, 0, 0]), Kind::Adts);
        assert_eq!(sniff("", &[0xFF, 0xFB, 0x90, 0x64, 0, 0]), Kind::Unknown);
    }

    /// Two MPEG-1 layer III frames, 128 kbps at 44.1 kHz: 417 bytes each.
    fn two_mp3_frames() -> Vec<u8> {
        let mut d = vec![0u8; 417 * 2 + 4];
        for at in [0, 417, 834] {
            d[at..at + 4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0x64]);
        }
        d
    }

    #[test]
    fn mpeg_headers() {
        let h = MpegHeader::parse(&[0xFF, 0xFB, 0x90, 0x64]).unwrap();
        assert_eq!((h.rate, h.len), (44_100, 417));
        // MPEG-2 layer III, 64 kbps at 24 kHz
        assert_eq!(MpegHeader::parse(&[0xFF, 0xF3, 0x84, 0x00]).unwrap().len, 192);
        // bitrate index 15 and sample rate index 3 aren't real frames
        assert!(MpegHeader::parse(&[0xFF, 0xFB, 0xF0, 0x00]).is_none());
        assert!(MpegHeader::parse(&[0xFF, 0xFB, 0x9C, 0x00]).is_none());
    }
}
