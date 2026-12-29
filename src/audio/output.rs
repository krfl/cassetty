//! The sound card side: a cpal stream that plays from the ring.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use anyhow::{Context, Result, anyhow};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, OutputCallbackInfo, SampleFormat, SizedSample, StreamConfig};

use super::{PREROLL_SECS, RING_SECS, Shared};

pub(crate) struct Output {
    _stream: cpal::Stream,
}

struct CallbackState {
    ring: rtrb::Consumer<f32>,
    tap: rtrb::Producer<f32>,
    shared: Arc<Shared>,
    seen_gen: u64,
    prerolling: bool,
    preroll_frames: usize,
}

impl CallbackState {
    /// Fill one callback's worth of output frames.
    fn render<T: SizedSample + FromSample<f32>>(&mut self, out: &mut [T], channels: usize) {
        self.shared.callbacks.fetch_add(1, Ordering::Relaxed);
        let flush = self.shared.flush_gen.load(Ordering::SeqCst);
        if flush != self.seen_gen {
            self.seen_gen = flush;
            let n = self.ring.slots();
            if let Ok(chunk) = self.ring.read_chunk(n) {
                chunk.commit_all();
            }
            self.prerolling = true;
        }
        let silence = T::from_sample(0.0f32);
        let frames = out.len() / channels.max(1);
        let available = self.ring.slots() / 2;
        self.shared.buffered.store(available as u32, Ordering::Relaxed);

        if self.shared.paused.load(Ordering::Relaxed) {
            out.fill(silence);
            self.shared.playing.store(false, Ordering::Relaxed);
            return;
        }
        if self.prerolling {
            if available < self.preroll_frames {
                out.fill(silence);
                self.shared.playing.store(false, Ordering::Relaxed);
                return;
            }
            self.prerolling = false;
        }

        let gain = self.shared.gain();
        let take = frames.min(available);
        let mut played = 0usize;
        if let Ok(chunk) = self.ring.read_chunk(take * 2) {
            let (a, b) = chunk.as_slices();
            let mut src = a.iter().chain(b.iter());
            for frame in out.chunks_mut(channels).take(take) {
                let l = *src.next().unwrap_or(&0.0);
                let r = *src.next().unwrap_or(&0.0);
                // the meters measure the stream, not the speakers
                let _ = self.tap.push(l);
                let _ = self.tap.push(r);
                match frame.len() {
                    1 => frame[0] = T::from_sample((l + r) * 0.5 * gain),
                    _ => {
                        frame[0] = T::from_sample(l * gain);
                        frame[1] = T::from_sample(r * gain);
                        for s in &mut frame[2..] {
                            *s = silence;
                        }
                    }
                }
                played += 1;
            }
            chunk.commit_all();
        }
        for s in &mut out[take * channels..] {
            *s = silence;
        }
        if take < frames {
            // ran dry mid-callback: wait for the buffer to fill again
            self.prerolling = true;
        }
        self.shared.played.fetch_add(played as u64, Ordering::Relaxed);
        self.shared.playing.store(played > 0, Ordering::Relaxed);
    }
}

impl Output {
    pub fn start(shared: Arc<Shared>) -> Result<(Output, u32, rtrb::Producer<f32>, rtrb::Consumer<f32>)> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| anyhow!("no audio output device"))?;
        let supported = device
            .default_output_config()
            .context("the audio device has no usable output format")?;
        let format = supported.sample_format();
        let config: StreamConfig = supported.into();
        let rate = config.sample_rate;
        let channels = config.channels as usize;

        let ring_len = (rate as f32 * RING_SECS) as usize * 2;
        let (producer, ring) = rtrb::RingBuffer::<f32>::new(ring_len);
        // a few frames' worth for the meters is plenty; they only want the newest window
        let (tap, tap_out) = rtrb::RingBuffer::<f32>::new(rate as usize);
        let errors = shared.clone();
        let state = CallbackState {
            ring,
            tap,
            shared,
            seen_gen: u64::MAX,
            prerolling: true,
            preroll_frames: (rate as f32 * PREROLL_SECS) as usize,
        };

        let stream = match format {
            SampleFormat::F32 => build::<f32>(&device, &config, channels, state, errors)?,
            SampleFormat::I16 => build::<i16>(&device, &config, channels, state, errors)?,
            SampleFormat::I32 => build::<i32>(&device, &config, channels, state, errors)?,
            SampleFormat::U16 => build::<u16>(&device, &config, channels, state, errors)?,
            SampleFormat::F64 => build::<f64>(&device, &config, channels, state, errors)?,
            other => return Err(anyhow!("audio sample format {other} isn't supported")),
        };
        stream.play().context("couldn't start audio output")?;
        Ok((Output { _stream: stream }, rate, producer, tap_out))
    }
}

fn build<T: SizedSample + FromSample<f32> + Send + 'static>(
    device: &cpal::Device,
    config: &StreamConfig,
    channels: usize,
    mut state: CallbackState,
    errors: Arc<Shared>,
) -> Result<cpal::Stream> {
    let stream = device.build_output_stream(
        *config,
        move |data: &mut [T], _: &OutputCallbackInfo| state.render(data, channels),
        move |err: cpal::Error| {
            // an xrun is a glitch and a route change is followed for us; anything
            // else means the device has gone and the player builds a new stream
            if !matches!(
                err.kind(),
                cpal::ErrorKind::Xrun | cpal::ErrorKind::DeviceChanged | cpal::ErrorKind::RealtimeDenied
            ) {
                errors.device_lost.store(true, Ordering::Relaxed);
            }
        },
        None,
    )?;
    Ok(stream)
}
