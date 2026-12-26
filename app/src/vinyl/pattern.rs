//! The shapes in a record of several colors.

use std::f32::consts::TAU;

const DROPS_AROUND: u32 = 34;
const DROPS_OUTWARDS: f32 = 11.0;
const MISSING_DROPS: f32 = 0.4;
/// How much longer a drop is than it is wide.
const DROP_LENGTH: f32 = 2.4;
const STARS_ACROSS: f32 = 44.0;

/// One pixel of a record. All shares are from 0 to 1.
pub struct Spot {
    /// From 0 to 1.
    pub x: f32,
    pub y: f32,
    /// From the middle, where the edge is at 1.
    pub across: f32,
    radius: f32,
    angle: f32,
    /// How wide a pixel is, for smooth edges.
    pixel: f32,
}

impl Spot {
    pub fn new(x: f32, y: f32, size: usize) -> Self {
        let (across, down) = (2.0 * x - 1.0, 2.0 * y - 1.0);
        Self {
            x,
            y,
            across,
            radius: across.hypot(down),
            angle: down.atan2(across),
            pixel: 2.0 / size as f32,
        }
    }

    /// Whether `place` lies past `edge`, and in part on it.
    pub fn past(&self, edge: f32, place: f32) -> f32 {
        smooth(edge - self.pixel, edge + self.pixel, place)
    }

    pub fn brushed(&self) -> f32 {
        0.6 * noise(self.radius * 60.0, 3.0) + 0.4 * noise(self.radius * 140.0, 9.0)
    }

    pub fn trails(&self) -> f32 {
        let cloud = clouds(self.x * 3.5 + bend(self.x, self.y), self.y * 3.5);
        (1.0 - 6.0 * (cloud - 0.5).abs()).max(0.0).powi(2)
    }

    pub fn stars(&self) -> f32 {
        let (x, y) = (self.x * STARS_ACROSS, self.y * STARS_ACROSS);
        let (column, row) = (x as u32, y as u32);
        if random(column + 70, row) < 0.9 {
            return 0.0;
        }
        let size = 0.12 + 0.2 * random(column, row + 90);
        let distance = (x.fract() - 0.5).hypot(y.fract() - 0.5);
        1.0 - smooth(size * 0.5, size * 1.5, distance)
    }

    pub fn swirl(&self) -> f32 {
        let bend = 5.0 * clouds(self.x * 2.5, self.y * 2.5);
        let wave = (2.0 * self.angle + 6.0 * self.radius + bend).sin();
        smooth(-0.2, 0.2, wave)
    }

    /// Drops that flew outwards.
    pub fn splatter(&self) -> f32 {
        let around = (self.angle / TAU).rem_euclid(1.0) * DROPS_AROUND as f32;
        let outwards = self.radius * DROPS_OUTWARDS;
        let mut share: f32 = 0.0;
        for (column, ring) in (0..9).map(|cell| (cell % 3, cell / 3)) {
            // One more than there is, so that none is below 0.
            let column = around as u32 + column + DROPS_AROUND - 1;
            let ring = outwards as u32 + ring;
            let seed = column % DROPS_AROUND;
            let place = |other: u32| random(seed + other, ring);
            if place(400) < MISSING_DROPS {
                continue;
            }
            let size = 0.006 + 0.045 * place(100).powi(3);
            let from_drop = around + DROPS_AROUND as f32 - column as f32 - place(200);
            let aside = from_drop * TAU / DROPS_AROUND as f32 * self.radius;
            let along = (outwards + 1.0 - ring as f32 - place(300)) / DROPS_OUTWARDS;
            let distance = aside.hypot(along / DROP_LENGTH);
            share = share.max(1.0 - self.past(size, distance));
        }
        share
    }

    pub fn rays(&self) -> f32 {
        let reach = 0.6 + 0.42 * self.noise_around(9.0);
        1.0 - smooth(reach - 0.05, reach + 0.05, self.radius)
    }

    pub fn core(&self) -> f32 {
        let edge = 0.74 + 0.14 * self.noise_around(1.6);
        1.0 - self.past(edge, self.radius)
    }

    pub fn wedges(&self) -> f32 {
        self.past(0.0, (4.0 * self.angle).sin() * self.radius / 4.0)
    }

    /// The same all the way outwards.
    fn noise_around(&self, detail: f32) -> f32 {
        let (down, across) = self.angle.sin_cos();
        noise(detail * (1.0 + across), detail * (1.0 + down))
    }
}

/// From 0 below `from` to 1 above `to`.
pub fn smooth(from: f32, to: f32, value: f32) -> f32 {
    let share = ((value - from) / (to - from)).clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

pub fn bend(x: f32, y: f32) -> f32 {
    2.0 * noise(x * 3.0, y * 3.0 + 5.0)
}

/// Noise at several sizes on top of each other, from 0 to 1.
pub fn clouds(x: f32, y: f32) -> f32 {
    let layers = [(1.0, 0.5), (2.0, 0.25), (4.0, 0.15), (8.0, 0.1)];
    layers
        .iter()
        .map(|(scale, share)| share * noise(x * scale, y * scale))
        .sum()
}

/// Random at whole numbers and smooth between them, from 0 to 1. Always the
/// same at the same place.
pub fn noise(x: f32, y: f32) -> f32 {
    let (left, top) = (x.floor(), y.floor());
    let smooth = |share: f32| share * share * (3.0 - 2.0 * share);
    let (across, down) = (smooth(x - left), smooth(y - top));
    let (left, top) = (left as u32, top as u32);
    let mix = |from: f32, to: f32, share: f32| from + (to - from) * share;
    mix(
        mix(random(left, top), random(left + 1, top), across),
        mix(random(left, top + 1), random(left + 1, top + 1), across),
        down,
    )
}

fn random(x: u32, y: u32) -> f32 {
    let mut bits = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77);
    bits = (bits ^ (bits >> 15)).wrapping_mul(0xC2B2_AE3D);
    bits ^= bits >> 13;
    (bits & 0xFFFF) as f32 / 65535.0
}
