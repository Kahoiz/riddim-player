//! What a record is made of.

use std::f32::consts::PI;

use eframe::egui::{Color32, ColorImage};
use serde::{Deserialize, Serialize};

use super::pattern::{Spot, bend, clouds, noise, smooth};
use crate::rgb::{Rgb, brightness};

/// In pixels, each way. Sharp enough for the largest record.
const SIZE: usize = 256;
/// Lines on a record darker than this are light, and veins on one brighter than
/// this are dark.
const DARK: f32 = 0.03;
const BRIGHT: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub color: VinylColor,
    /// Of finishes with two colors.
    pub second: VinylColor,
    pub finish: Finish,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            color: VinylColor::Black,
            second: VinylColor::White,
            finish: Finish::Glossy,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum VinylColor {
    Black,
    White,
    Red,
    Orange,
    Green,
    Blue,
    Purple,
    Pink,
    Gold,
    Silver,
    Neon,
    Own(Rgb),
}

impl VinylColor {
    pub const ALL: [Self; 11] = [
        Self::Black,
        Self::White,
        Self::Red,
        Self::Orange,
        Self::Green,
        Self::Blue,
        Self::Purple,
        Self::Pink,
        Self::Gold,
        Self::Silver,
        Self::Neon,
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
            Self::Gold => "Gold",
            Self::Silver => "Silver",
            Self::Neon => "Neon",
            Self::Own(_) => "Custom color",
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
            Self::Gold => Color32::from_rgb(206, 160, 52),
            Self::Silver => Color32::from_rgb(178, 182, 190),
            Self::Neon => Color32::from_rgb(186, 255, 36),
            Self::Own(color) => color.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Finish {
    Glossy,
    /// Can be seen through.
    Clear,
    /// Cloudy, and can be seen through a little.
    Milky,
    Chalk,
    Metallic,
    Marble,
    /// Trails in a clear record.
    Smoke,
    Galaxy,
    Swirl,
    Splatter,
    Sunburst,
    /// The second color within the first.
    Core,
    Split,
    Blend,
    Stripes,
    Pinwheel,
}

impl Finish {
    pub const ALL: [Self; 16] = [
        Self::Glossy,
        Self::Clear,
        Self::Milky,
        Self::Chalk,
        Self::Metallic,
        Self::Marble,
        Self::Smoke,
        Self::Galaxy,
        Self::Swirl,
        Self::Splatter,
        Self::Sunburst,
        Self::Core,
        Self::Split,
        Self::Blend,
        Self::Stripes,
        Self::Pinwheel,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Glossy => "Glossy",
            Self::Clear => "Clear",
            Self::Milky => "Milky",
            Self::Chalk => "Chalk",
            Self::Metallic => "Metallic",
            Self::Marble => "Marble",
            Self::Smoke => "Smoke",
            Self::Galaxy => "Galaxy",
            Self::Swirl => "Swirl",
            Self::Splatter => "Splatter",
            Self::Sunburst => "Sunburst",
            Self::Core => "Core",
            Self::Split => "Split",
            Self::Blend => "Blend",
            Self::Stripes => "Stripes",
            Self::Pinwheel => "Pinwheel",
        }
    }

    pub fn has_two_colors(self) -> bool {
        match self {
            Self::Glossy
            | Self::Clear
            | Self::Milky
            | Self::Chalk
            | Self::Metallic
            | Self::Marble
            | Self::Smoke => false,
            Self::Galaxy
            | Self::Swirl
            | Self::Splatter
            | Self::Sunburst
            | Self::Core
            | Self::Split
            | Self::Blend
            | Self::Stripes
            | Self::Pinwheel => true,
        }
    }
}

impl Look {
    pub fn random_other_than(last: Option<Self>) -> Self {
        loop {
            let look = Self::random();
            if Some(look) != last {
                return look;
            }
        }
    }

    /// The finish first, so that those with two colors are not nearly always it.
    fn random() -> Self {
        let mut colors = VinylColor::ALL;
        fastrand::shuffle(&mut colors);
        let finish = Finish::ALL[fastrand::usize(..Finish::ALL.len())];
        Self {
            color: colors[0],
            second: if finish.has_two_colors() {
                colors[1]
            } else {
                Self::default().second
            },
            finish,
        }
    }

    /// For a fine line across the record. It only darkens what is below it, or
    /// lightens it on a dark record, as a colour of its own would look like a
    /// hole in a record with a pattern.
    pub fn scratch(self, strength: u8) -> Color32 {
        if brightness(self.color.color()) < DARK {
            Color32::from_white_alpha(strength)
        } else {
            Color32::from_black_alpha(strength)
        }
    }

    /// Grooves and edges have to stand out from the rest.
    pub fn groove(self, strength: f32) -> Color32 {
        let color = self.color.color();
        let is_dark = brightness(color) < DARK;
        if self.finish == Finish::Smoke || self.finish.has_two_colors() {
            // Whatever is below has to shine through.
            let is_dark = is_dark && brightness(self.second.color()) < DARK;
            let is_dark = is_dark || self.finish == Finish::Galaxy;
            let line = if is_dark {
                Color32::WHITE
            } else {
                Color32::BLACK
            };
            return line.gamma_multiply(strength);
        }
        let line = if is_dark {
            Color32::WHITE
        } else {
            Color32::BLACK
        };
        color.lerp_to_gamma(line, strength)
    }

    /// How brightly it mirrors a light, up to 255.
    pub fn shine(self) -> u8 {
        match self.finish {
            Finish::Chalk => 0,
            Finish::Marble | Finish::Milky => 35,
            Finish::Clear | Finish::Smoke => 80,
            Finish::Metallic => 150,
            _ => 50,
        }
    }

    pub fn image(self) -> ColorImage {
        ColorImage::new([SIZE, SIZE], self.pixels(SIZE))
    }

    /// Each finish in these colors, beside each other.
    pub fn samples(self, size: usize) -> ColorImage {
        let finishes = Finish::ALL.map(|finish| Self { finish, ..self }.pixels(size));
        let rows = (0..size).flat_map(|row| {
            let in_row = move |pixels: &Vec<Color32>| pixels[row * size..(row + 1) * size].to_vec();
            finishes.iter().flat_map(in_row)
        });
        ColorImage::new([size * finishes.len(), size], rows.collect())
    }

    fn pixels(self, size: usize) -> Vec<Color32> {
        let at = |pixel: usize| (pixel as f32 + 0.5) / size as f32;
        (0..size * size)
            .map(|pixel| self.pixel(&Spot::new(at(pixel % size), at(pixel / size), size)))
            .collect()
    }

    fn pixel(self, spot: &Spot) -> Color32 {
        let (x, y) = (spot.x, spot.y);
        let color = self.color.color();
        let second = self.second.color();
        let mixed = |share: f32| color.lerp_to_gamma(second, share);
        match self.finish {
            Finish::Glossy => color,
            Finish::Clear => color.gamma_multiply(0.45),
            Finish::Milky => {
                let haze = 0.55 + 0.4 * clouds(x * 3.0, y * 3.0);
                color
                    .lerp_to_gamma(Color32::WHITE, 0.4)
                    .gamma_multiply(haze)
            }
            Finish::Metallic => color.lerp_to_gamma(Color32::WHITE, 0.35 * spot.brushed()),
            Finish::Smoke => {
                let trail = spot.trails();
                let dark = color.lerp_to_gamma(Color32::BLACK, 0.4 * trail);
                dark.gamma_multiply(0.14 + 0.76 * trail)
            }
            Finish::Galaxy => {
                let mist = |offset: f32| {
                    let cloud = clouds(x * 3.0 + offset, y * 3.0 + bend(x, y));
                    ((cloud - 0.42) / 0.3).clamp(0.0, 1.0)
                };
                Color32::from_rgb(8, 8, 16)
                    .lerp_to_gamma(color, 0.8 * mist(2.0))
                    .lerp_to_gamma(second, 0.7 * mist(11.0))
                    .lerp_to_gamma(Color32::WHITE, spot.stars())
            }
            Finish::Swirl => mixed(spot.swirl()),
            Finish::Splatter => mixed(spot.splatter()),
            Finish::Sunburst => mixed(spot.rays()),
            Finish::Core => mixed(spot.core()),
            Finish::Split => mixed(spot.past(0.0, spot.across)),
            Finish::Blend => {
                let place = spot.across + 0.9 * (clouds(x * 3.0, y * 3.0) - 0.5);
                mixed(smooth(-0.4, 0.4, place))
            }
            Finish::Stripes => mixed(1.0 - spot.past(0.4, spot.across.abs())),
            Finish::Pinwheel => mixed(spot.wedges()),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rgb::contrast;

    fn pixels(finish: Finish, color: VinylColor) -> Vec<Color32> {
        let second = VinylColor::Own(Rgb([90, 160, 170]));
        let look = Look {
            color,
            second,
            finish,
        };
        look.image().pixels().to_vec()
    }

    #[test]
    fn lines_can_be_seen_on_every_record() {
        let own = [[0, 0, 0], [30, 0, 0], [128, 128, 128], [255, 255, 255]];
        let own = own.map(|color| VinylColor::Own(Rgb(color)));
        for color in VinylColor::ALL.into_iter().chain(own) {
            let look = Look {
                color,
                finish: Finish::Marble,
                ..Look::default()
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
    fn only_clear_milky_and_smoky_records_can_be_seen_through() {
        for color in VinylColor::ALL {
            for finish in Finish::ALL {
                let pixels = pixels(finish, color);
                if matches!(finish, Finish::Clear | Finish::Milky | Finish::Smoke) {
                    assert!(pixels.iter().all(|pixel| (1..250).contains(&pixel.a())));
                } else {
                    assert!(pixels.iter().all(Color32::is_opaque), "{finish:?}");
                }
            }
        }
    }

    #[test]
    fn all_but_glossy_and_clear_records_have_a_texture() {
        for color in VinylColor::ALL {
            let is_even = |finish| {
                let pixels = pixels(finish, color);
                pixels.iter().all(|pixel| *pixel == pixels[0])
            };
            for finish in Finish::ALL {
                let should_be = matches!(finish, Finish::Glossy | Finish::Clear);
                assert_eq!(is_even(finish), should_be, "{finish:?}");
            }
        }
    }

    /// The label hides the rest.
    #[test]
    fn both_colors_show_around_the_label() {
        let (color, second) = (VinylColor::Black, VinylColor::Neon);
        for finish in Finish::ALL.into_iter().filter(|it| it.has_two_colors()) {
            let look = Look {
                color,
                second,
                finish,
            };
            let mut shares = [0, 0];
            let pixels = look.pixels(SIZE);
            for (index, pixel) in pixels.iter().enumerate() {
                let place = |pixel: usize| 2.0 * (pixel as f32 + 0.5) / SIZE as f32 - 1.0;
                let radius = place(index % SIZE).hypot(place(index / SIZE));
                if (0.64..0.97).contains(&radius) {
                    shares[usize::from(brightness(*pixel) > 0.2)] += 1;
                }
            }
            let all: usize = shares.iter().sum();
            assert!(
                shares.iter().all(|share| share * 25 > all),
                "{finish:?}: {shares:?}"
            );
        }
    }

    #[test]
    fn samples_lie_beside_each_other() {
        let look = Look {
            color: VinylColor::Red,
            ..Look::default()
        };
        let samples = look.samples(8);
        assert_eq!(samples.resolution(), [8 * Finish::ALL.len(), 8]);
        let marble = Finish::ALL.iter().position(|it| *it == Finish::Marble);
        let finish = Finish::Marble;
        let expected = Look { finish, ..look }.pixels(8);
        let start = 8 * marble.unwrap();
        assert_eq!(samples.pixels()[start..start + 8], expected[..8]);
    }
}
