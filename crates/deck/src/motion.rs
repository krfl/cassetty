//! Everything that moves: needle ballistics, PEAK lamps, the lid meter's
//! peak, the reels, the rewind on a station
//! change, the speaker cones and the tuner pointer. The app reports levels
//! and seconds; this turns them into motion.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use crate::model::{Frame, PlayState, Track};
use crate::parts::{VU_MAX, seg};
use crate::window::{Geom, radii};

/// RMS level that reads 0 VU on the needles. Streams are mastered loud, well
/// above the broadcast -18 dBFS: at -14 a loud rock station sat pinned at +3
/// all the time. At -10 loud masters swing round 0 VU and quiet jazz and
/// talk still lift the needles off the stop.
pub const VU_REFERENCE_DBFS: f32 = -10.0;

/// Spectrum bands from this level and below leave the speaker cones still.
pub const SPECTRUM_FLOOR_DBFS: f32 = -72.0;
/// Spectrum bands at this level and above count as loud as it gets.
pub const SPECTRUM_CEILING_DBFS: f32 = -12.0;

const PEAK_LAMP_SECS: f64 = 0.8;
const LID_HOLD: f64 = 1.2;
const LID_PEAK_FALL: f64 = 0.5;

/// The station change rewind.
pub const REWIND_SECS: f64 = 0.6;
/// Reel frames run at 15 fps: a hub moves at most 17 degrees a frame.
const REEL_FRAME: f64 = 1.0 / 15.0;

/// The spectrum bands each speaker driver answers to: woofer, midrange and
/// tweeter, about 40 to 180 Hz, 260 Hz to 2.5 kHz and 3.5 to 16 kHz.
const CONE_BANDS: [std::ops::Range<usize>; 3] = [0..4, 5..11, 12..16];
/// How fast the running level a cone compares against follows the music, so
/// a kick drum pushes the woofer out and a held bass note lets it settle.
const CONE_AVG_SECS: f64 = 0.4;
/// How fast a cone falls back after a hit.
const CONE_FALL_SECS: f64 = 0.09;
/// A hit this far above the running level, on the 0 to 1 band scale, pushes
/// a cone all the way out.
const CONE_HIT: f64 = 0.25;
/// How far the steady level alone pushes a cone.
const CONE_REST: f64 = 0.2;
/// The cones are drawn at 15 fps in eight steps of excursion. Each step
/// relights most of both cabinets, so this keeps what goes to the terminal down.
const CONE_FRAME: f64 = 1.0 / 15.0;
const CONE_STEPS: f64 = 8.0;

/// Time constant of the tuner pointer's glide to a new station.
const DIAL_SECS: f64 = 0.08;

/// Seconds of buffer for a full left reel.
const BUFFER_FULL: f64 = 10.0;
/// Seconds listened for a full right reel.
const LISTEN_FULL: f64 = 3600.0;

/// The broad play state, with the rewind folded in by callers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum St {
    Play,
    Pause,
    Stop,
    Buffer,
    Lost,
    Failed,
}

impl St {
    pub fn of(p: &PlayState) -> St {
        match p {
            PlayState::Playing => St::Play,
            PlayState::Paused => St::Pause,
            PlayState::Stopped => St::Stop,
            PlayState::Buffering { .. } => St::Buffer,
            PlayState::Lost { .. } => St::Lost,
            PlayState::Failed { .. } => St::Failed,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Rewind {
    pub t: f64,
    from_buf: f64,
    from_listen: f64,
}

pub(crate) fn packs(buf: f64, listen: f64) -> [f64; 2] {
    [
        (buf / BUFFER_FULL).clamp(0.0, 1.0),
        (listen / LISTEN_FULL).clamp(0.0, 1.0),
    ]
}

#[derive(Clone, Debug)]
pub(crate) struct Motion {
    /// Needle positions, linear, 1.0 at 0 VU.
    pub needle: [f64; 2],
    pub needle_v: [f64; 2],
    /// Seconds left on each PEAK lamp.
    pub peak_lamp: [f64; 2],
    pub lid_peak: [f64; 2],
    pub lid_hold: [f64; 2],
    /// Speaker cone excursions, 0 to 1: woofer, midrange and tweeter.
    pub cone: [f64; 3],
    cone_avg: [f64; 3],
    /// The cones as of the last cone frame, in steps. The speakers are drawn
    /// from these.
    pub cone_q: [f64; 3],
    cone_acc: f64,
    /// Where the tuner pointer is along the dial, 0 to 1.
    pub dial: f64,
    pub rot: [f64; 2],
    /// Reel angles and pack sizes as of the last reel frame. The window is
    /// drawn from these so it only changes 15 times a second.
    pub rot_q: [f64; 2],
    pub pack_q: [f64; 2],
    pub reel_acc: f64,
    pub primed: bool,
    pub rewind: Option<Rewind>,
    was_rewinding: bool,
    /// Buffer and listened seconds as drawn, which run down during a rewind.
    pub buf: f64,
    pub listen: f64,
    name_key: u64,
    pub name_t: f64,
    track_key: u64,
    pub track_t: f64,
}

impl Default for Motion {
    fn default() -> Motion {
        let rot = [0.4, 1.3];
        Motion {
            needle: [0.0; 2],
            needle_v: [0.0; 2],
            peak_lamp: [0.0; 2],
            lid_peak: [0.0; 2],
            lid_hold: [0.0; 2],
            cone: [0.0; 3],
            cone_avg: [0.0; 3],
            cone_q: [0.0; 3],
            cone_acc: 0.0,
            dial: 0.5,
            rot,
            rot_q: rot,
            pack_q: [0.0; 2],
            reel_acc: 0.0,
            primed: false,
            rewind: None,
            was_rewinding: false,
            buf: 0.0,
            listen: 0.0,
            name_key: 0,
            name_t: 0.0,
            track_key: 0,
            track_t: 0.0,
        }
    }
}

fn key_of(h: impl Hash) -> u64 {
    let mut s = DefaultHasher::new();
    h.hash(&mut s);
    s.finish()
}

fn track_key(f: &Frame) -> u64 {
    let state = std::mem::discriminant(&f.play);
    match f.track {
        Track::Title { artist, title } => key_of((state, 0u8, artist, title)),
        Track::NoTitles => key_of((state, 1u8)),
        Track::Junk { raw } => key_of((state, 2u8, raw)),
    }
}

/// Needle target for an RMS level: linear, 1.0 at the reference.
fn vu_target(rms_dbfs: f32) -> f64 {
    if !rms_dbfs.is_finite() {
        return 0.0;
    }
    10f64.powf((rms_dbfs - VU_REFERENCE_DBFS) as f64 / 20.0)
}

/// The dial position of the station playing: its place in the list, or the
/// middle when there's no list.
fn dial_target(f: &Frame) -> f64 {
    match f.list {
        Some(l) if l.total > 1 => ((l.position.max(1) - 1) as f64 / (l.total - 1) as f64).clamp(0.0, 1.0),
        _ => 0.5,
    }
}

fn band_level(dbfs: f32) -> f64 {
    if dbfs.is_nan() {
        return 0.0;
    }
    ((dbfs - SPECTRUM_FLOOR_DBFS) as f64 / (SPECTRUM_CEILING_DBFS - SPECTRUM_FLOOR_DBFS) as f64).clamp(0.0, 1.0)
}

impl Motion {
    pub fn rewinding(&self) -> bool {
        self.rewind.is_some()
    }

    pub fn update(&mut self, f: &Frame, dt: f64, geom: &Geom) {
        // long stalls between frames shouldn't fling the needles
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.1) } else { 0.0 };
        let st = St::of(&f.play);

        // a new station while the flag is still held starts a fresh rewind too
        let renamed = key_of(&f.station.name) != self.name_key;
        if f.rewinding && (!self.was_rewinding || renamed) && self.primed {
            self.rewind = Some(Rewind {
                t: 0.0,
                from_buf: self.buf,
                from_listen: self.listen,
            });
        }
        self.was_rewinding = f.rewinding;
        match &mut self.rewind {
            Some(rw) => {
                rw.t += dt;
                let k = (rw.t / REWIND_SECS).min(1.0);
                let e = if k < 0.5 {
                    2.0 * k * k
                } else {
                    1.0 - (-2.0 * k + 2.0).powi(2) / 2.0
                };
                self.buf = rw.from_buf * (1.0 - e);
                self.listen = rw.from_listen * (1.0 - e);
                if k >= 1.0 {
                    self.rewind = None;
                    self.buf = 0.0;
                    self.listen = 0.0;
                }
            }
            None => {
                self.buf = (f.buffer_secs as f64).max(0.0);
                self.listen = f.listened_secs.max(0.0);
            }
        }
        let ff = self.rewind.is_some();

        // tape moves at constant speed, so the hub with less tape on it turns faster
        let w = if ff {
            -14.0
        } else {
            match st {
                St::Play => 1.0,
                // drags with a wobble, like a tape with a tired battery
                St::Buffer => 0.3 + 0.12 * (f.clock * 5.3).sin() + 0.06 * (f.clock * 13.0).sin(),
                _ => 0.0,
            }
        };
        let pk = packs(self.buf, self.listen);
        let r = radii(pk, geom);
        let v = 4.33 * geom.hub;
        self.rot[0] += w * v / r[0] * dt;
        self.rot[1] += w * v / r[1] * dt;
        self.reel_acc += dt;
        if self.reel_acc >= REEL_FRAME || !self.primed {
            self.reel_acc %= REEL_FRAME;
            self.rot_q = self.rot;
            self.pack_q = pk;
        }

        let active = st == St::Play && !ff;
        self.step_meters(f, dt, active);
        self.cone_acc += dt;
        if self.cone_acc >= CONE_FRAME || !self.primed {
            self.cone_acc %= CONE_FRAME;
            self.cone_q = self.cone.map(|c| (c * CONE_STEPS).round() / CONE_STEPS);
        }

        // the pointer glides to the new station; the first frame puts it there
        let target = dial_target(f);
        self.dial += (target - self.dial) * (1.0 - (-dt / DIAL_SECS).exp());
        if !self.primed || (self.dial - target).abs() < 1e-4 {
            self.dial = target;
        }

        let nk = key_of(&f.station.name);
        if nk != self.name_key {
            self.name_key = nk;
            self.name_t = 0.0;
        } else if active {
            self.name_t += dt;
        }
        let tk = track_key(f);
        if tk != self.track_key {
            self.track_key = tk;
            self.track_t = 0.0;
        } else if active {
            self.track_t += dt;
        }
        self.primed = true;
    }

    // the two channels index several paired arrays, so a range reads best
    #[allow(clippy::needless_range_loop)]
    fn step_meters(&mut self, f: &Frame, dt: f64, active: bool) {
        let lv = &f.levels;
        let target = if active {
            [vu_target(lv.rms_dbfs[0]), vu_target(lv.rms_dbfs[1])]
        } else {
            [0.0; 2]
        };
        // a damped spring tuned to VU ballistics: about 300 ms to settle with
        // a small overshoot, pinned at +3 and resting on the left stop
        let (sub, w, z) = (4, 13.0, 0.72);
        let h = dt / sub as f64;
        for _ in 0..sub {
            for ch in 0..2 {
                let acc = w * w * (target[ch] - self.needle[ch]) - 2.0 * z * w * self.needle_v[ch];
                self.needle_v[ch] += acc * h;
                self.needle[ch] += self.needle_v[ch] * h;
                if self.needle[ch] < 0.0 {
                    self.needle[ch] = 0.0;
                    self.needle_v[ch] = self.needle_v[ch].max(0.0) * 0.3;
                }
                if self.needle[ch] > VU_MAX {
                    self.needle[ch] = VU_MAX;
                    self.needle_v[ch] = 0.0;
                }
            }
        }
        for ch in 0..2 {
            self.peak_lamp[ch] = if active && lv.peak_over[ch] {
                PEAK_LAMP_SECS
            } else {
                (self.peak_lamp[ch] - dt).max(0.0)
            };
        }
        let avg_k = 1.0 - (-dt / CONE_AVG_SECS).exp();
        let fall = (-dt / CONE_FALL_SECS).exp();
        for (k, bands) in CONE_BANDS.iter().enumerate() {
            let level = if active {
                bands.clone().map(|b| band_level(lv.bands_dbfs[b])).fold(0.0, f64::max)
            } else {
                0.0
            };
            self.cone_avg[k] += (level - self.cone_avg[k]) * avg_k;
            let push = if active {
                ((level - self.cone_avg[k]) / CONE_HIT + level * CONE_REST).clamp(0.0, 1.0)
            } else {
                0.0
            };
            self.cone[k] = push.max(self.cone[k] * fall);
            if self.cone[k] < 1e-3 {
                self.cone[k] = 0.0;
            }
        }
        for ch in 0..2 {
            let l = seg(self.needle[ch]);
            if l >= self.lid_peak[ch] {
                self.lid_peak[ch] = l;
                self.lid_hold[ch] = LID_HOLD;
            } else {
                self.lid_hold[ch] -= dt;
                if self.lid_hold[ch] < 0.0 {
                    self.lid_peak[ch] = l.max(self.lid_peak[ch] - dt * LID_PEAK_FALL);
                }
            }
        }
    }

    /// Nothing on the deck would move on the next frame.
    pub fn is_still(&self, f: &Frame) -> bool {
        let st = St::of(&f.play);
        let settled = self.needle.iter().chain(&self.needle_v).all(|v| v.abs() < 1e-3);
        let quiet = self.peak_lamp.iter().all(|v| *v <= 0.0)
            && self.lid_peak.iter().all(|v| *v <= 0.0)
            && self.cone.iter().chain(&self.cone_q).all(|v| *v <= 0.0)
            && self.dial == dial_target(f);
        let blinking =
            f.lamps.link == crate::model::LinkLamp::BlinkRed || f.lamps.buffer == crate::model::BufferLamp::Blink;
        !self.rewinding() && !blinking && !matches!(st, St::Play | St::Buffer | St::Lost) && settled && quiet
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BANDS, Levels, ListContext, Station};
    use crate::window::GEOM_XL;

    fn run(m: &mut Motion, f: &Frame, frames: usize) {
        for _ in 0..frames {
            m.update(f, 1.0 / 30.0, &GEOM_XL);
        }
    }

    #[test]
    fn a_kick_pumps_the_woofer_and_a_held_note_lets_it_settle() {
        let st = Station::default();
        let mut f = Frame {
            play: PlayState::Playing,
            ..Frame::new(&st)
        };
        f.levels = Levels {
            bands_dbfs: [-60.0; BANDS],
            ..Levels::default()
        };
        let mut m = Motion::default();
        run(&mut m, &f, 60);
        let quiet = m.cone[0];
        f.levels.bands_dbfs[0] = -20.0;
        run(&mut m, &f, 1);
        let hit = m.cone[0];
        assert!(hit > 0.9 && quiet < 0.1, "quiet {quiet}, hit {hit}");
        // the same level held for two seconds is no longer a hit
        run(&mut m, &f, 60);
        assert!(m.cone[0] < 0.4, "held at {}", m.cone[0]);
        // only the woofer heard it
        assert!(m.cone[1] < 0.1 && m.cone[2] < 0.1, "{:?}", m.cone);
    }

    #[test]
    fn cones_rest_when_paused() {
        let st = Station::default();
        let mut f = Frame {
            play: PlayState::Playing,
            levels: Levels {
                bands_dbfs: [-20.0; BANDS],
                ..Levels::default()
            },
            ..Frame::new(&st)
        };
        let mut m = Motion::default();
        run(&mut m, &f, 30);
        f.play = PlayState::Paused;
        run(&mut m, &f, 30);
        assert_eq!(m.cone, [0.0; 3]);
    }

    #[test]
    fn the_pointer_glides_to_the_station_and_stops() {
        let st = Station::default();
        let list = |position| ListContext {
            name: "STARTER PICKS",
            position,
            total: 11,
            names: &[],
        };
        let mut f = Frame {
            list: Some(list(1)),
            ..Frame::new(&st)
        };
        let mut m = Motion::default();
        run(&mut m, &f, 1);
        assert_eq!(m.dial, 0.0, "the first frame puts it in place");
        f.list = Some(list(6));
        run(&mut m, &f, 3);
        assert!(m.dial > 0.2 && m.dial < 0.5, "part way at {}", m.dial);
        run(&mut m, &f, 30);
        assert_eq!(m.dial, 0.5);
        assert!(m.is_still(&f));
    }
}
