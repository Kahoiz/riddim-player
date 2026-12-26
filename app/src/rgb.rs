//! A colour of the user's own, and what can be read on it.

use eframe::egui::{Color32, Rgba};
use serde::{Deserialize, Serialize};

/// How much text has to stand out, as in
/// <https://www.w3.org/TR/WCAG21/#contrast-minimum>.
const ENOUGH_CONTRAST: f32 = 4.5;
/// Between black and white, for the eye.
const MIDDLE_BRIGHTNESS: f32 = 0.18;
const STEPS: u8 = 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgb(pub [u8; 3]);

/// Everything from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hsv {
    pub hue: f32,
    pub saturation: f32,
    pub value: f32,
}

impl From<Color32> for Rgb {
    fn from(color: Color32) -> Self {
        Self([color.r(), color.g(), color.b()])
    }
}

impl From<Rgb> for Color32 {
    fn from(Rgb([red, green, blue]): Rgb) -> Self {
        Self::from_rgb(red, green, blue)
    }
}

impl From<Hsv> for Rgb {
    fn from(hsv: Hsv) -> Self {
        let channel = |offset: f32| {
            let place = (offset + hsv.hue * 6.0).rem_euclid(6.0);
            let share = place.min(4.0 - place).clamp(0.0, 1.0);
            (255.0 * hsv.value * (1.0 - hsv.saturation * share)).round() as u8
        };
        Self([channel(5.0), channel(3.0), channel(1.0)])
    }
}

impl From<Rgb> for Hsv {
    fn from(Rgb(channels): Rgb) -> Self {
        let [red, green, blue] = channels.map(|channel| f32::from(channel) / 255.0);
        let most = red.max(green).max(blue);
        let range = most - red.min(green).min(blue);
        if range == 0.0 {
            return Self {
                value: most,
                ..Self::default()
            };
        }
        let sixths = if most == red {
            (green - blue) / range
        } else if most == green {
            (blue - red) / range + 2.0
        } else {
            (red - green) / range + 4.0
        };
        Self {
            hue: (sixths / 6.0).rem_euclid(1.0),
            saturation: range / most,
            value: most,
        }
    }
}

impl Rgb {
    pub fn hex(self) -> String {
        let [red, green, blue] = self.0;
        format!("#{red:02X}{green:02X}{blue:02X}")
    }

    /// Six digits, with or without the sign in front.
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        let digits = text.strip_prefix('#').unwrap_or(text);
        if digits.len() != 6 || !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return None;
        }
        let [_, red, green, blue] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
        Some(Self([red, green, blue]))
    }
}

/// From 0 to 1, as the eye sees it.
pub fn brightness(color: Color32) -> f32 {
    let [red, green, blue, _] = Rgba::from(color).to_array();
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

/// From 1 to 21, as in <https://www.w3.org/TR/WCAG21/#dfn-contrast-ratio>.
pub fn contrast(one: Color32, other: Color32) -> f32 {
    let (one, other) = (brightness(one) + 0.05, brightness(other) + 0.05);
    one.max(other) / one.min(other)
}

/// The colour itself, or as little lighter or darker as it takes to read it.
pub fn legible(color: Color32, background: Color32) -> Color32 {
    let end = if brightness(background) < MIDDLE_BRIGHTNESS {
        Color32::WHITE
    } else {
        Color32::BLACK
    };
    (0..STEPS)
        .map(|step| color.lerp_to_gamma(end, f32::from(step) / f32::from(STEPS)))
        .find(|color| contrast(*color, background) >= ENOUGH_CONTRAST)
        .unwrap_or(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOME: [u8; 6] = [0, 1, 64, 128, 200, 255];

    fn colors() -> impl Iterator<Item = Rgb> {
        SOME.into_iter().flat_map(|red| {
            SOME.into_iter()
                .flat_map(move |green| SOME.map(|blue| Rgb([red, green, blue])))
        })
    }

    #[test]
    fn a_color_stays_the_same_as_hue_and_as_text() {
        for color in colors() {
            assert_eq!(Rgb::from(Hsv::from(color)), color);
            assert_eq!(Rgb::read(&color.hex()), Some(color));
        }
    }

    #[test]
    fn only_six_digits_are_a_color() {
        for text in ["40a0ff", "#40A0FF", "  #40a0ff\n"] {
            assert_eq!(Rgb::read(text), Some(Rgb([64, 160, 255])), "{text}");
        }
        for text in [
            "", "#", "#fff", "##40a0ff", "#40a0f", "#40a0ff0", "+0a0ff", "40a0fg", "東東", "red",
            "#40 0ff",
        ] {
            assert_eq!(Rgb::read(text), None, "{text}");
        }
    }

    #[test]
    fn every_color_can_be_read_on_every_background() {
        for background in colors().map(Color32::from) {
            for color in colors().map(Color32::from) {
                let shown = legible(color, background);
                assert!(contrast(shown, background) >= ENOUGH_CONTRAST);
                if contrast(color, background) >= ENOUGH_CONTRAST {
                    assert_eq!(shown, color, "it is not changed without need");
                }
            }
        }
    }
}
