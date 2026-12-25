//! The picture of Liked Songs, as a texture that can turn with the record.

use eframe::egui::{Color32, ColorImage};

const SIZE: usize = 256;
/// How much of the label it takes.
const SHARE: f32 = 0.6;
/// In each direction, for smooth edges.
const SAMPLES: usize = 3;

pub fn image(color: Color32) -> ColorImage {
    let background = Color32::BLACK.lerp_to_gamma(color, 0.3);
    let pixels = (0..SIZE * SIZE).flat_map(|index| {
        let covered = coverage(index % SIZE, index / SIZE);
        let [red, green, blue, _] = background.lerp_to_gamma(color, covered).to_array();
        [red, green, blue]
    });
    ColorImage::from_rgb([SIZE, SIZE], &pixels.collect::<Vec<u8>>())
}

/// How much of a pixel lies in the heart, from 0 to 1.
fn coverage(column: usize, row: usize) -> f32 {
    let samples = SAMPLES * SAMPLES;
    let inside = (0..samples).filter(|sample| {
        let place = |pixel: usize, sample: usize| {
            let along = pixel as f32 + (sample as f32 + 0.5) / SAMPLES as f32;
            (2.0 * along / SIZE as f32 - 1.0) / SHARE
        };
        is_in_heart(
            place(column, sample % SAMPLES),
            place(row, sample / SAMPLES),
        )
    });
    inside.count() as f32 / samples as f32
}

/// The curve (x² + y² − 1)³ = x²y³, which is about as large as the unit circle.
fn is_in_heart(x: f32, y: f32) -> bool {
    let up = -1.2 * y;
    (x * x + up * up - 1.0).powi(3) < x * x * up.powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_has_a_dent_above_and_a_tip_below() {
        assert!(is_in_heart(0.0, 0.0));
        assert!(is_in_heart(0.5, -0.8) && is_in_heart(-0.5, -0.8));
        assert!(!is_in_heart(0.0, -0.9), "the dent");
        assert!(is_in_heart(0.0, 0.8), "the tip");
        assert!(!is_in_heart(0.5, 0.8));
        assert_eq!(image(Color32::RED).resolution(), [SIZE, SIZE]);
    }
}
