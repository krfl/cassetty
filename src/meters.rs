//! What the needles and the speaker cones get fed: levels measured from the
//! samples the sound card just played. The deck crate owns the ballistics;
//! this only measures.

use std::sync::Arc;

use realfft::{RealFftPlanner, RealToComplex};

pub const BANDS: usize = 16;
const FFT: usize = 2048;
/// RMS is taken over this many of the newest frames, about 23 ms at 44.1 kHz.
const RMS_FRAMES: usize = 1024;
const SILENT_DB: f32 = -120.0;
/// −1 dBFS: a sample above this lights PEAK.
const PEAK_LINEAR: f32 = 0.891;

#[derive(Debug, Clone, Copy)]
pub struct Levels {
    pub rms_db: [f32; 2],
    pub peak: [bool; 2],
    /// RMS level in each band, in dBFS, on the same scale as `rms_db`.
    pub bands_db: [f32; BANDS],
}

impl Default for Levels {
    fn default() -> Self {
        Levels {
            rms_db: [SILENT_DB; 2],
            peak: [false; 2],
            bands_db: [SILENT_DB; BANDS],
        }
    }
}

pub struct Meter {
    rate: u32,
    /// The newest FFT frames of stereo audio, oldest first.
    history: Vec<[f32; 2]>,
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    input: Vec<f32>,
    spectrum: Vec<realfft::num_complex::Complex<f32>>,
    edges: [usize; BANDS + 1],
}

impl Meter {
    pub fn new(rate: u32) -> Meter {
        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(FFT);
        let spectrum = fft.make_output_vec();
        let window = (0..FFT)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT as f32).cos())
            .collect();
        Meter {
            rate,
            history: vec![[0.0; 2]; FFT],
            fft,
            window,
            input: vec![0.0; FFT],
            spectrum,
            edges: band_edges(rate),
        }
    }

    /// Take everything new from the tap and measure the newest window.
    pub fn measure(&mut self, tap: &mut rtrb::Consumer<f32>) -> Levels {
        let n = tap.slots() & !1;
        if n == 0 {
            return Levels::default();
        }
        let mut peak = [false; 2];
        let mut fresh = Vec::with_capacity(n / 2);
        if let Ok(chunk) = tap.read_chunk(n) {
            let (a, b) = chunk.as_slices();
            let mut it = a.iter().chain(b.iter());
            while let (Some(&l), Some(&r)) = (it.next(), it.next()) {
                peak[0] |= l.abs() > PEAK_LINEAR;
                peak[1] |= r.abs() > PEAK_LINEAR;
                fresh.push([l, r]);
            }
            chunk.commit_all();
        }
        self.push_history(&fresh);

        let rms_db = {
            let recent = &self.history[FFT - RMS_FRAMES..];
            let mut sum = [0f32; 2];
            for f in recent {
                sum[0] += f[0] * f[0];
                sum[1] += f[1] * f[1];
            }
            sum.map(|s| to_db((s / RMS_FRAMES as f32).sqrt()))
        };
        Levels {
            rms_db,
            peak,
            bands_db: self.bands(),
        }
    }

    /// The device rate the band edges were worked out for.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    fn push_history(&mut self, fresh: &[[f32; 2]]) {
        if fresh.len() >= FFT {
            self.history.copy_from_slice(&fresh[fresh.len() - FFT..]);
        } else {
            self.history.rotate_left(fresh.len());
            let start = FFT - fresh.len();
            self.history[start..].copy_from_slice(fresh);
        }
    }

    fn bands(&mut self) -> [f32; BANDS] {
        for (i, f) in self.history.iter().enumerate() {
            self.input[i] = (f[0] + f[1]) * 0.5 * self.window[i];
        }
        if self.fft.process(&mut self.input, &mut self.spectrum).is_err() {
            return [SILENT_DB; BANDS];
        }
        // a full-scale sine through a Hann window peaks at N/4
        let scale = 4.0 / FFT as f32;
        let mut out = [SILENT_DB; BANDS];
        for (b, o) in out.iter_mut().enumerate() {
            let (lo, hi) = (self.edges[b], self.edges[b + 1].max(self.edges[b] + 1));
            let power: f32 = self.spectrum[lo..hi.min(self.spectrum.len())]
                .iter()
                .map(|c| (c.norm() * scale).powi(2))
                .sum();
            // summing bins counts the window's leakage too (Hann's noise bandwidth
            // is 1.5 bins), and halving the power gives RMS, the same scale as rms_db
            *o = to_db((power / 1.5 / 2.0).sqrt());
        }
        out
    }
}

/// FFT bin edges for 16 log-spaced bands from 40 Hz to 16 kHz.
fn band_edges(rate: u32) -> [usize; BANDS + 1] {
    let bin_hz = rate as f32 / FFT as f32;
    let mut edges = [0usize; BANDS + 1];
    for (i, e) in edges.iter_mut().enumerate() {
        let hz = 40.0 * (16_000.0f32 / 40.0).powf(i as f32 / BANDS as f32);
        *e = ((hz / bin_hz).round() as usize).clamp(1, FFT / 2);
    }
    // every band gets at least one bin of its own
    for i in 1..=BANDS {
        if edges[i] <= edges[i - 1] {
            edges[i] = (edges[i - 1] + 1).min(FFT / 2);
        }
    }
    edges
}

fn to_db(linear: f32) -> f32 {
    if linear <= 1e-6 {
        SILENT_DB
    } else {
        20.0 * linear.log10()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tap_with(samples: &[f32]) -> rtrb::Consumer<f32> {
        let (mut p, c) = rtrb::RingBuffer::new(samples.len().max(2));
        for &s in samples {
            p.push(s).unwrap();
        }
        c
    }

    #[test]
    fn measures_a_sine() {
        let rate = 44_100;
        let mut m = Meter::new(rate);
        // a 1 kHz sine at half scale: RMS is −9 dBFS
        let samples: Vec<f32> = (0..4096)
            .flat_map(|i| {
                let s = 0.5 * (std::f32::consts::TAU * 1000.0 * i as f32 / rate as f32).sin();
                [s, s]
            })
            .collect();
        let lv = m.measure(&mut tap_with(&samples));
        assert!((lv.rms_db[0] + 9.03).abs() < 0.3, "rms {}", lv.rms_db[0]);
        assert!(!lv.peak[0]);
        // the band holding 1 kHz is the loudest, at the sine's RMS like the needles
        let loudest = lv
            .bands_db
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap();
        let edges = band_edges(rate);
        let bin = (1000.0 / (rate as f32 / FFT as f32)) as usize;
        assert!(edges[loudest.0] <= bin && bin < edges[loudest.0 + 1]);
        assert!((loudest.1 + 9.03).abs() < 1.5, "band {}", loudest.1);
    }

    #[test]
    fn flags_peaks_and_silence() {
        let mut m = Meter::new(48_000);
        let lv = m.measure(&mut tap_with(&[0.95, 0.1, 0.0, 0.0]));
        assert_eq!(lv.peak, [true, false]);
        let lv = m.measure(&mut tap_with(&[]));
        assert_eq!(lv.rms_db, [SILENT_DB; 2]);
    }

    #[test]
    fn bands_are_ordered() {
        let e = band_edges(44_100);
        assert!(e.windows(2).all(|w| w[0] < w[1]));
        assert!(e[BANDS] <= FFT / 2);
    }
}
