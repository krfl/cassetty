//! Palettes and the 256 colour path.
//!
//! Every painted colour is a plain RGB triple. On a truecolor terminal it goes
//! out as is. On a 256 colour terminal it snaps to an xterm index: a few warm
//! colours are fixed by hand, everything else takes the nearest index in Lab
//! so warm colours stay warm.

use std::sync::OnceLock;

/// An sRGB colour.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const fn hex(v: u32) -> Rgb {
        Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }

    /// Linear blend toward `other`, rounded the way the mockup rounds.
    pub fn mix(self, other: Rgb, t: f64) -> Rgb {
        let ch = |a: u8, b: u8| channel(a as f64 + (b as f64 - a as f64) * t);
        Rgb(ch(self.0, other.0), ch(self.1, other.1), ch(self.2, other.2))
    }

    pub(crate) fn from_f64(c: [f64; 3]) -> Rgb {
        Rgb(channel(c[0]), channel(c[1]), channel(c[2]))
    }

    pub(crate) fn to_f64(self) -> [f64; 3] {
        [self.0 as f64, self.1 as f64, self.2 as f64]
    }
}

/// JavaScript's `Math.round`, which rounds halves up rather than away from zero.
pub(crate) fn jround(v: f64) -> f64 {
    (v + 0.5).floor()
}

fn channel(v: f64) -> u8 {
    jround(v).clamp(0.0, 255.0) as u8
}

/// The deck's colours. Only the metalwork differs between finishes.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub fa: Rgb,
    pub fb: Rgb,
    pub fc: Rgb,
    pub silk: Rgb,
    pub silk_dim: Rgb,
    pub edge: Rgb,
    pub glass: Rgb,
    pub amber: Rgb,
    pub amber_mid: Rgb,
    pub amber_dim: Rgb,
    pub amber_ghost: Rgb,
    pub vfd_ghost: Rgb,
    pub red: Rgb,
    pub green: Rgb,
    pub lamp_off: Rgb,
    pub face: Rgb,
    pub face_edge: Rgb,
    pub ink: Rgb,
    pub ink_red: Rgb,
    pub needle: Rgb,
    pub face_off: Rgb,
    pub face_off_edge: Rgb,
    pub ink_off: Rgb,
    pub needle_off: Rgb,
    pub key: Rgb,
    pub key_lit: Rgb,
    pub key_lip: Rgb,
    pub key_text: Rgb,
    pub knob: Rgb,
    pub knob_rim: Rgb,
    pub well: Rgb,
    pub smoke: Rgb,
    pub spindle: Rgb,
    pub oxide: Rgb,
    pub sheen: Rgb,
    pub hub: Rgb,
    pub label: Rgb,
    pub label_ink: Rgb,
    pub recess: Rgb,
    pub wheel: Rgb,
    pub digit: Rgb,
    pub digit_dim: Rgb,
    pub key_lit_text: Rgb,
    pub knob_dot: Rgb,
    pub shadow: Rgb,
    pub wood: Rgb,
    pub wood2: Rgb,
    pub wood_grain: Rgb,
    pub plate: Rgb,
    pub plate_ink: Rgb,
    pub plate_dim: Rgb,
    /// The metal rings round the speaker drivers.
    pub trim: Rgb,
}

const fn h(v: u32) -> Rgb {
    Rgb::hex(v)
}

pub const BLACK: Palette = Palette {
    fa: h(0x1c1d20),
    fb: h(0x19191c),
    fc: h(0x222327),
    silk: h(0xc7cad0),
    silk_dim: h(0x7d828a),
    edge: h(0x3a3c41),
    glass: h(0x120d07),
    amber: h(0xffb547),
    amber_mid: h(0xc98a32),
    amber_dim: h(0x6e4b1a),
    amber_ghost: h(0x2e200d),
    vfd_ghost: h(0x1f160a),
    red: h(0xff4d3d),
    green: h(0x86e36f),
    lamp_off: h(0x3b3d42),
    face: h(0xf3d8a2),
    face_edge: h(0xa87a3e),
    ink: h(0x2a1b0b),
    ink_red: h(0xc9361f),
    needle: h(0x120c05),
    face_off: h(0x3a2d1d),
    face_off_edge: h(0x241b12),
    ink_off: h(0x5d4a34),
    needle_off: h(0x1f170e),
    key: h(0x34363b),
    key_lit: h(0x4b4e55),
    key_lip: h(0x0f1012),
    key_text: h(0xd4d7dc),
    knob: h(0x2a2b2f),
    knob_rim: h(0xaeb2b9),
    well: h(0x0c0c0d),
    smoke: h(0x2a2724),
    spindle: h(0x151311),
    oxide: h(0x6f4a32),
    sheen: h(0x8a6142),
    hub: h(0xe3ddd1),
    label: h(0xdccfb2),
    label_ink: h(0x3a2f1f),
    recess: h(0x060607),
    wheel: h(0x111113),
    digit: h(0xf1ece2),
    digit_dim: h(0xb9b3a7),
    key_lit_text: h(0xffb547),
    knob_dot: h(0xffb547),
    shadow: h(0x09090a),
    wood: h(0x5a3520),
    wood2: h(0x4f2e1b),
    wood_grain: h(0x6e4329),
    plate: h(0xd6d3c9),
    plate_ink: h(0x1f1d19),
    plate_dim: h(0x6b675e),
    trim: h(0x55585e),
};

/// Silver swaps only the metalwork: fascia, keys, knob and silkscreen.
pub const SILVER: Palette = Palette {
    fa: h(0xc9cbce),
    fb: h(0xc5c7ca),
    fc: h(0xcdcfd2),
    silk: h(0x1c1d20),
    silk_dim: h(0x55585e),
    edge: h(0x9a9da2),
    lamp_off: h(0x8f9297),
    key: h(0xdcdee1),
    key_lit: h(0xf1f2f4),
    key_lip: h(0x83868b),
    key_text: h(0x1c1d20),
    key_lit_text: h(0xa35f00),
    knob: h(0xd8dadd),
    knob_rim: h(0x686b71),
    knob_dot: h(0x1c1d20),
    well: h(0x1c1c1e),
    shadow: h(0x76787d),
    trim: h(0xb4b7bc),
    ..BLACK
};

/// Hand picked indexes for the amber steps, tape browns and walnut, where a
/// plain nearest match turns them olive or grey.
const FIX256: [(u32, u8); 14] = [
    (0xffb547, 214),
    (0xc98a32, 172),
    (0x6e4b1a, 94),
    (0x2e200d, 235),
    (0x120d07, 232),
    (0x1c1d20, 234),
    (0x6f4a32, 94),
    (0x8a6142, 137),
    (0x2a2724, 235),
    (0xdccfb2, 187),
    (0xf3d8a2, 223),
    (0xa87a3e, 137),
    (0x5a3520, 94),
    (0x4f2e1b, 52),
];

const CUBE: [u8; 6] = [0, 95, 135, 175, 215, 255];

/// xterm's default colours for indexes 0 to 15. Terminal themes change
/// these, which is why the deck never picks them.
const ANSI16: [Rgb; 16] = [
    Rgb(0, 0, 0),
    Rgb(205, 0, 0),
    Rgb(0, 205, 0),
    Rgb(205, 205, 0),
    Rgb(0, 0, 238),
    Rgb(205, 0, 205),
    Rgb(0, 205, 205),
    Rgb(229, 229, 229),
    Rgb(127, 127, 127),
    Rgb(255, 0, 0),
    Rgb(0, 255, 0),
    Rgb(255, 255, 0),
    Rgb(92, 92, 255),
    Rgb(255, 0, 255),
    Rgb(0, 255, 255),
    Rgb(255, 255, 255),
];

/// The colour of an xterm index. Indexes under 16 give xterm's defaults.
pub fn index_rgb(i: u8) -> Rgb {
    if i < 16 {
        return ANSI16[i as usize];
    }
    if i >= 232 {
        let v = 8 + (i - 232) * 10;
        return Rgb(v, v, v);
    }
    let n = (i - 16) as usize;
    Rgb(CUBE[n / 36], CUBE[(n / 6) % 6], CUBE[n % 6])
}

fn lab(c: Rgb) -> [f64; 3] {
    let f = |v: u8| {
        let v = v as f64 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (f(c.0), f(c.1), f(c.2));
    let x = (r * 0.4124 + g * 0.3576 + b * 0.1805) / 0.95047;
    let y = r * 0.2126 + g * 0.7152 + b * 0.0722;
    let z = (r * 0.0193 + g * 0.1192 + b * 0.9505) / 1.08883;
    let h = |v: f64| {
        if v > 0.008856 {
            v.cbrt()
        } else {
            7.787 * v + 16.0 / 116.0
        }
    };
    [116.0 * h(y) - 16.0, 500.0 * (h(x) - h(y)), 200.0 * (h(y) - h(z))]
}

fn lab_table() -> &'static [[f64; 3]; 240] {
    static TABLE: OnceLock<[[f64; 3]; 240]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = [[0.0; 3]; 240];
        for (k, slot) in t.iter_mut().enumerate() {
            *slot = lab(index_rgb(16 + k as u8));
        }
        t
    })
}

/// The xterm 256 index for a colour: the hand picked one if there is one,
/// otherwise the nearest of indexes 16 to 255 in Lab.
pub fn to256(c: Rgb) -> u8 {
    let key = (c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32;
    if let Some(&(_, i)) = FIX256.iter().find(|(k, _)| *k == key) {
        return i;
    }
    let l = lab(c);
    let mut best = 16u8;
    let mut bd = f64::INFINITY;
    for (k, e) in lab_table().iter().enumerate() {
        let d = (l[0] - e[0]).powi(2) + (l[1] - e[1]).powi(2) + (l[2] - e[2]).powi(2);
        if d < bd {
            bd = d;
            best = 16 + k as u8;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mix_rounds_like_the_mockup() {
        // mix('#f3d8a2', '#a87a3e', 0.5) in the mockup gives #cea970
        assert_eq!(BLACK.face.mix(BLACK.face_edge, 0.5), Rgb::hex(0xcea970));
    }

    #[test]
    fn fixed_indexes_win() {
        assert_eq!(to256(BLACK.amber), 214);
        assert_eq!(to256(BLACK.wood2), 52);
    }
}
