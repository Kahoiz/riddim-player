//! What a record is made of.

use std::f32::consts::PI;

use eframe::egui::{Color32, ColorImage};
use serde::{Deserialize, Serialize};

use crate::rgb::{Rgb, brightness};

/// In pixels, each way. Sharp enough for the largest record.
const SIZE: usize = 256;
/// Lines on a record darker than this are light, and veins on one brighter than
/// this are dark.
const DARK: f32 = 0.03;
const BRIGHT: f32 = 0.5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub color: VinylColor,
    pub finish: Finish,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum VinylColor {
    #[default]
    Black,
    White,
    Red,
    Orange,
    Green,
    Blue,
    Purple,
    Pink,
    Own(Rgb),
}

impl VinylColor {
    pub const ALL: [Self; 8] = [
        Self::Black,
        Self::White,
        Self::Red,
        Self::Orange,
        Self::Green,
        Self::Blue,
        Self::Purple,
        Self::Pink,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Black => "Black",
            Self::White => "White",
            Self::Red => "Red",
            Self::Orange => "Orange",
            Self::Green => "Green",
            Self::Blue => "Blue",
            Self::Purple => "Purple",
            Self::Pink => "Pink",
            Self::Own(_) => "Any color",
        }
    }

    pub fn color(self) -> Color32 {
        match self {
            Self::Black => Color32::from_gray(10),
            Self::White => Color32::from_rgb(228, 224, 214),
            Self::Red => Color32::from_rgb(178, 24, 34),
            Self::Orange => Color32::from_rgb(226, 104, 22),
            Self::Green => Color32::from_rgb(20, 124, 64),
            Self::Blue => Color32::from_rgb(26, 84, 190),
            Self::Purple => Color32::from_rgb(108, 46, 168),
            Self::Pink => Color32::from_rgb(226, 94, 150),
            Self::Own(color) => color.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Finish {
    #[default]
    Glossy,
    /// Can be seen through.
    Clear,
    Chalk,
    Marble,
}

impl Finish {
    pub const ALL: [Self; 4] = [Self::Glossy, Self::Clear, Self::Chalk, Self::Marble];

    pub fn name(self) -> &'static str {
        match self {
            Self::Glossy => "Glossy",
            Self::Clear => "Clear",
            Self::Chalk => "Chalk",
            Self::Marble => "Marble",
        }
    }
}

impl Look {
    pub fn random_other_than(last: Option<Self>) -> Self {
        let looks = VinylColor::ALL
            .into_iter()
            .flat_map(|color| Finish::ALL.map(|finish| Self { color, finish }));
        let others: Vec<Self> = looks.filter(|look| Some(*look) != last).collect();
        fastrand::choice(others).unwrap_or_default()
    }

    /// Grooves and edges have to stand out from the rest.
    pub fn groove(self, strength: f32) -> Color32 {
        let color = self.color.color();
        let line = if brightness(color) < DARK {
            Color32::WHITE
        } else {
            Color32::BLACK
        };
        color.lerp_to_gamma(line, strength)
    }

    /// How brightly it mirrors a light, up to 255.
    pub fn shine(self) -> u8 {
        match self.finish {
            Finish::Glossy => 50,
            Finish::Clear => 80,
            Finish::Chalk => 0,
            Finish::Marble => 35,
        }
    }

    pub fn image(self) -> ColorImage {
        let at = |pixel: usize| pixel as f32 / SIZE as f32;
        let pixels = (0..SIZE * SIZE)
            .map(|pixel| self.pixel(at(pixel % SIZE), at(pixel / SIZE)))
            .collect();
        ColorImage::new([SIZE, SIZE], pixels)
    }

    /// `x` and `y` are from 0 to 1.
    fn pixel(self, x: f32, y: f32) -> Color32 {
        let color = self.color.color();
        match self.finish {
            Finish::Glossy => color,
            Finish::Clear => color.gamma_multiply(0.45),
            Finish::Chalk => {
                let smudge = clouds(x * 5.0, y * 5.0);
                let grain = noise(x * 128.0, y * 128.0);
                let dust = 0.08 + 0.16 * smudge + 0.12 * grain;
                color.lerp_to_gamma(Color32::WHITE, dust)
            }
            Finish::Marble => {
                let vein_color = if brightness(color) > BRIGHT {
                    Color32::from_gray(95)
                } else {
                    Color32::from_gray(240)
                };
                let bend = 2.4 * noise(x * 3.0, y * 3.0 + 5.0) + 0.5 * clouds(x * 7.0, y * 7.0);
                let wave = (PI * (1.6 * x + y + bend)).sin().abs();
                let depth = 0.4 * clouds(x * 4.0 + 9.0, y * 4.0);
                let swirl = 0.55 * (1.0 - wave).powi(2);
                let vein = 0.35 * (1.0 - wave).powi(12);
                color
                    .lerp_to_gamma(Color32::BLACK, depth)
                    .lerp_to_gamma(vein_color, swirl + vein)
            }
        }
    }
}

/// Noise at several sizes on top of each other, from 0 to 1.
fn clouds(x: f32, y: f32) -> f32 {
    let layers = [(1.0, 0.5), (2.0, 0.25), (4.0, 0.15), (8.0, 0.1)];
    layers
        .iter()
        .map(|(scale, share)| share * noise(x * scale, y * scale))
        .sum()
}

/// Random at whole numbers and smooth between them, from 0 to 1. Always the
/// same at the same place.
fn noise(x: f32, y: f32) -> f32 {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rgb::contrast;

    fn pixels(finish: Finish, color: VinylColor) -> Vec<Color32> {
        Look { color, finish }.image().pixels().to_vec()
    }

    #[test]
    fn lines_can_be_seen_on_every_record() {
        let own = [[0, 0, 0], [30, 0, 0], [128, 128, 128], [255, 255, 255]];
        let own = own.map(|color| VinylColor::Own(Rgb(color)));
        for color in VinylColor::ALL.into_iter().chain(own) {
            let look = Look {
                color,
                finish: Finish::Marble,
            };
            let difference = contrast(look.groove(0.25), color.color());
            assert!(difference > 1.2, "{color:?}: {difference}");
            let shades = pixels(Finish::Marble, color);
            let mut shades: Vec<f32> = shades.into_iter().map(brightness).collect();
            shades.sort_by(f32::total_cmp);
            assert!(shades[shades.len() - 1] - shades[0] > 0.2, "{color:?}");
        }
    }

    #[test]
    fn only_a_clear_record_can_be_seen_through() {
        for color in VinylColor::ALL {
            for finish in [Finish::Glossy, Finish::Chalk, Finish::Marble] {
                assert!(pixels(finish, color).iter().all(Color32::is_opaque));
            }
            let clear = pixels(Finish::Clear, color);
            assert!(clear.iter().all(|pixel| (1..200).contains(&pixel.a())));
        }
    }

    #[test]
    fn chalk_and_marble_have_a_texture() {
        for color in VinylColor::ALL {
            let is_even = |finish| {
                let pixels = pixels(finish, color);
                pixels.iter().all(|pixel| *pixel == pixels[0])
            };
            assert!(is_even(Finish::Glossy) && is_even(Finish::Clear));
            assert!(!is_even(Finish::Chalk) && !is_even(Finish::Marble));
        }
    }
}
