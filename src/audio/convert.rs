//! Converting decoder output to what the sound card wants: stereo at the
//! device rate.

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};

const CHUNK: usize = 1024;

/// Collects decoded audio of any rate and channel count and hands back
/// interleaved stereo at `out_rate`.
pub struct Converter {
    out_rate: u32,
    in_rate: u32,
    resampler: Option<Fft<f32>>,
    pending: Vec<f32>,
}

impl Converter {
    pub fn new(out_rate: u32) -> Self {
        Converter {
            out_rate,
            in_rate: 0,
            resampler: None,
            pending: Vec::new(),
        }
    }

    /// Feed one decoded block, get back whatever stereo output is ready.
    pub fn push(&mut self, rate: u32, channels: u16, samples: &[f32], out: &mut Vec<f32>) {
        if rate != self.in_rate {
            self.in_rate = rate;
            self.pending.clear();
            self.resampler = if rate == self.out_rate || rate == 0 {
                None
            } else {
                Fft::<f32>::new(rate as usize, self.out_rate as usize, CHUNK, 2, FixedSync::Input).ok()
            };
        }
        let stereo = to_stereo(channels, samples);
        let Some(rs) = self.resampler.as_mut() else {
            out.extend_from_slice(&stereo);
            return;
        };
        self.pending.extend_from_slice(&stereo);
        let need = rs.input_frames_next();
        while self.pending.len() >= need * 2 {
            let Ok(input) = InterleavedSlice::new(&self.pending[..need * 2], 2, need) else {
                break;
            };
            match rs.process(&input, None) {
                Ok(o) => out.extend_from_slice(&o.take_data()),
                Err(_) => {
                    self.pending.clear();
                    return;
                }
            }
            self.pending.drain(..need * 2);
        }
    }
}

/// Mono becomes both channels; more than two channels fold down to the front pair.
fn to_stereo(channels: u16, samples: &[f32]) -> Vec<f32> {
    match channels {
        2 => samples.to_vec(),
        1 => samples.iter().flat_map(|&s| [s, s]).collect(),
        0 => Vec::new(),
        n => {
            let n = n as usize;
            samples.chunks_exact(n).flat_map(|f| [f[0], f[1]]).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passes_through_at_device_rate() {
        let mut c = Converter::new(48_000);
        let mut out = Vec::new();
        c.push(48_000, 1, &[0.5, -0.5], &mut out);
        assert_eq!(out, vec![0.5, 0.5, -0.5, -0.5]);
    }

    #[test]
    fn resamples_to_device_rate() {
        let mut c = Converter::new(48_000);
        let mut out = Vec::new();
        // one second of a quiet tone at 44.1 kHz
        let input: Vec<f32> = (0..44_100)
            .flat_map(|i| {
                let s = (i as f32 * 440.0 * std::f32::consts::TAU / 44_100.0).sin() * 0.2;
                [s, s]
            })
            .collect();
        for chunk in input.chunks(2 * 1152) {
            c.push(44_100, 2, chunk, &mut out);
        }
        let frames = out.len() / 2;
        // everything but the last partial chunk comes out, at the new rate
        assert!((46_000..=48_000).contains(&frames), "got {frames} frames");
        assert!(out.iter().all(|s| s.abs() < 0.3));
    }
}
