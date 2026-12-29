//! Riddim's mark, a pill with a reel and a play sign, as the title bar shows
//! it. Drawn here in any size: in three colours for the icon of the program,
//! which cannot change, and in the accent for the window and the tray while
//! Riddim runs.

use eframe::egui::IconData;

/// What the icon of the program has, from the reel to the play sign.
const COLORS: [[u8; 3]; 3] = [[255, 79, 129], [56, 200, 240], [255, 165, 58]];
/// Where one colour ends and the next begins, at the height of the middle.
const BANDS: [f32; 2] = [104.0, 164.0];
/// How far a band leans to the right from its bottom to its top, for each
/// point of height.
const LEAN: f32 = 0.55;

// All in a square of 256.
const WHOLE: f32 = 256.0;
/// The middles of the two round ends of the pill.
const ENDS: [(f32, f32); 2] = [(79.0, 128.0), (177.0, 128.0)];
const PILL_RADIUS: f32 = 75.0;
/// The reel is a hole with a dot in its middle.
const REEL: (f32, f32) = ENDS[0];
const REEL_RADIUS: f32 = 45.0;
const DOT_RADIUS: f32 = 16.0;
/// The play sign is a hole too.
const PLAY: [(f32, f32); 3] = [(157.0, 93.0), (212.0, 128.0), (157.0, 163.0)];
/// How far its corners are rounded.
const PLAY_ROUNDING: f32 = 5.0;
/// Each way, within a pixel.
const SAMPLES: usize = 4;

/// In points each way. Windows and macOS scale it down for what they show.
const ICON_SIZE: usize = 128;

/// For the window, in one colour.
pub fn icon(color: [u8; 3]) -> IconData {
    IconData {
        rgba: image(ICON_SIZE, color),
        width: ICON_SIZE as u32,
        height: ICON_SIZE as u32,
    }
}

/// For the window until it has taken the accent, as the program has it.
pub fn icon_of_program() -> IconData {
    IconData {
        rgba: image_of_program(ICON_SIZE),
        width: ICON_SIZE as u32,
        height: ICON_SIZE as u32,
    }
}

/// The mark in `color` on nothing, as the red, green, blue and opacity of each
/// pixel of a square.
pub fn image(size: usize, color: [u8; 3]) -> Vec<u8> {
    draw(size, |_| color)
}

/// The mark in its three colours, in bands that lean to the right.
pub fn image_of_program(size: usize) -> Vec<u8> {
    draw(size, |(x, y)| {
        let at_middle = x + LEAN * (y - WHOLE / 2.0);
        let band = BANDS.iter().filter(|end| at_middle >= **end).count();
        COLORS[band]
    })
}

/// Every pixel has the colour that most of what the mark covers of it has, and
/// is as see-through as the mark leaves it.
fn draw(size: usize, color_at: impl Fn((f32, f32)) -> [u8; 3]) -> Vec<u8> {
    let scale = WHOLE / size as f32;
    let within = |sample: usize| (sample as f32 + 0.5) / SAMPLES as f32;
    let mut pixels = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let mut covered = 0;
            let mut sums = [0usize; 3];
            for row in 0..SAMPLES {
                for column in 0..SAMPLES {
                    let place = (
                        (x as f32 + within(column)) * scale,
                        (y as f32 + within(row)) * scale,
                    );
                    if is_on_mark(place) {
                        covered += 1;
                        let color = color_at(place);
                        for (sum, part) in sums.iter_mut().zip(color) {
                            *sum += usize::from(part);
                        }
                    }
                }
            }
            // Where the mark is not, the colour of the middle keeps the edge clean.
            let middle = color_at(((x as f32 + 0.5) * scale, (y as f32 + 0.5) * scale));
            let color = match covered {
                0 => middle,
                covered => sums.map(|sum| (sum / covered) as u8),
            };
            let opacity = (covered * 255 / (SAMPLES * SAMPLES)) as u8;
            pixels.extend(color);
            pixels.push(opacity);
        }
    }
    pixels
}

fn is_on_mark(place: (f32, f32)) -> bool {
    let from_reel = distance(place, REEL);
    let is_on_pill = distance_to_line(place, ENDS[0], ENDS[1]) <= PILL_RADIUS;
    let is_in_reel = from_reel <= REEL_RADIUS && from_reel > DOT_RADIUS;
    is_on_pill && !is_in_reel && !is_in_play_sign(place)
}

fn is_in_play_sign(place: (f32, f32)) -> bool {
    let sides = [(PLAY[0], PLAY[1]), (PLAY[1], PLAY[2]), (PLAY[2], PLAY[0])];
    // On the same side of all three.
    let turns = sides.map(|(from, to)| {
        (to.0 - from.0) * (place.1 - from.1) - (to.1 - from.1) * (place.0 - from.0)
    });
    let is_inside = turns.iter().all(|turn| *turn >= 0.0) || turns.iter().all(|turn| *turn <= 0.0);
    let is_near = sides
        .iter()
        .any(|(from, to)| distance_to_line(place, *from, *to) <= PLAY_ROUNDING);
    is_inside || is_near
}

fn distance(one: (f32, f32), other: (f32, f32)) -> f32 {
    (one.0 - other.0).hypot(one.1 - other.1)
}

/// To the nearest point between `from` and `to`.
fn distance_to_line(place: (f32, f32), from: (f32, f32), to: (f32, f32)) -> f32 {
    let along = (to.0 - from.0, to.1 - from.1);
    let length_squared = along.0 * along.0 + along.1 * along.1;
    let share = ((place.0 - from.0) * along.0 + (place.1 - from.1) * along.1) / length_squared;
    let share = share.clamp(0.0, 1.0);
    distance(place, (from.0 + share * along.0, from.1 + share * along.1))
}

#[cfg(test)]
mod tests {
    use std::{fs, io::Cursor, path::Path};

    use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};

    use super::*;

    const RED: [u8; 3] = [200, 30, 40];

    fn opacity_at(pixels: &[u8], size: usize, place: (f32, f32)) -> u8 {
        let at = |share: f32| ((share / WHOLE) * size as f32) as usize;
        pixels[(at(place.1) * size + at(place.0)) * 4 + 3]
    }

    #[test]
    fn the_mark_is_a_pill_with_a_reel_and_a_play_sign_cut_out() {
        for size in [32, 64, 256] {
            let pixels = image(size, RED);
            assert_eq!(pixels.len(), size * size * 4);
            let at = |place| opacity_at(&pixels, size, place);
            assert_eq!(at((128.0, 80.0)), 255, "the pill, at {size}");
            assert_eq!(at((79.0, 128.0)), 255, "the dot in the reel");
            assert_eq!(at((79.0, 100.0)), 0, "the reel is a hole");
            assert_eq!(at((180.0, 128.0)), 0, "and so is the play sign");
            assert_eq!(at((4.0, 4.0)), 0, "nothing around it");
            assert_eq!(at((128.0, 20.0)), 0, "nor above it");
            assert_eq!(at((128.0, 236.0)), 0, "nor below it");
            assert_eq!(at((12.0, 128.0)), 255, "it is as wide as its square");
            assert_eq!(at((244.0, 128.0)), 255);
            assert!(pixels.chunks(4).all(|pixel| pixel[..3] == RED));
        }
    }

    #[test]
    fn its_edges_are_soft_and_its_halves_alike() {
        let size = 64;
        let pixels = image(size, RED);
        let partly = pixels
            .chunks(4)
            .filter(|pixel| (1..255).contains(&pixel[3]));
        assert!(partly.count() > 50, "smoothed where it ends");
        for y in 0..size / 2 {
            for x in 0..size {
                let above = pixels[(y * size + x) * 4 + 3];
                let below = pixels[((size - 1 - y) * size + x) * 4 + 3];
                assert_eq!(above, below, "{x} {y}");
            }
        }
        assert!(image(0, RED).is_empty());
        assert_eq!(image(1, RED).len(), 4);
    }

    #[test]
    fn the_icon_of_the_program_has_three_colours_from_the_reel_to_the_play_sign() {
        let size = 256;
        let pixels = image_of_program(size);
        let color_at = |x: usize, y: usize| -> [u8; 3] {
            let pixel = &pixels[(y * size + x) * 4..][..4];
            assert_eq!(pixel[3], 255, "{x} {y} is on the mark");
            [pixel[0], pixel[1], pixel[2]]
        };
        assert_eq!(color_at(30, 128), COLORS[0], "around the reel");
        assert_eq!(color_at(134, 128), COLORS[1], "between them");
        assert_eq!(color_at(235, 128), COLORS[2], "around the play sign");
        // The bands lean: further right at the top than at the bottom.
        assert_eq!(color_at(134, 62), COLORS[0]);
        assert_eq!(color_at(134, 194), COLORS[2]);
        let shapes =
            |pixels: &[u8]| -> Vec<u8> { pixels.chunks(4).map(|pixel| pixel[3]).collect() };
        assert_eq!(shapes(&pixels), shapes(&image(size, RED)), "the same mark");
    }

    fn png(size: usize, pixels: &[u8]) -> Vec<u8> {
        let mut file = Vec::new();
        let side = size as u32;
        PngEncoder::new(Cursor::new(&mut file))
            .write_image(pixels, side, side, ExtendedColorType::Rgba8)
            .unwrap();
        file
    }

    /// The mark on a dark tile, in the shape and size that macOS wants. It puts
    /// an icon without one on a grey tile of its own. 1024 pixels each way.
    fn image_for_mac() -> Vec<u8> {
        const SIZE: usize = 1024;
        const TILE: [u8; 3] = [24, 29, 38];
        const TILE_REACH: f32 = 412.0;
        const TILE_ROUNDING: f32 = 185.0;
        const MARK_SIZE: usize = 660;
        const MARK_STARTS: usize = (SIZE - MARK_SIZE) / 2;

        let mark = image_of_program(MARK_SIZE);
        let mut pixels = Vec::with_capacity(SIZE * SIZE * 4);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let from_middle = |at: usize| (at as f32 + 0.5 - SIZE as f32 / 2.0).abs();
                let into_corner =
                    |at: usize| (from_middle(at) - (TILE_REACH - TILE_ROUNDING)).max(0.0);
                let beyond = into_corner(x).hypot(into_corner(y)) - TILE_ROUNDING;
                let opacity = (0.5 - beyond).clamp(0.0, 1.0) * 255.0;

                let is_on_square = |at: usize| (MARK_STARTS..MARK_STARTS + MARK_SIZE).contains(&at);
                let mut color = TILE;
                if is_on_square(x) && is_on_square(y) {
                    let at = ((y - MARK_STARTS) * MARK_SIZE + x - MARK_STARTS) * 4;
                    let share = f32::from(mark[at + 3]) / 255.0;
                    for (part, on_mark) in color.iter_mut().zip(&mark[at..]) {
                        let mixed = f32::from(*part) * (1.0 - share) + f32::from(*on_mark) * share;
                        *part = mixed.round() as u8;
                    }
                }
                pixels.extend(color);
                pixels.push(opacity.round() as u8);
            }
        }
        pixels
    }

    /// Run after the mark has changed: `cargo test icon_files -- --ignored`.
    #[test]
    #[ignore = "writes the icon files in assets"]
    fn icon_files() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        fs::write(
            assets.join("riddim.png"),
            png(1024, &image_of_program(1024)),
        )
        .unwrap();
        fs::write(assets.join("riddim-mac.png"), png(1024, &image_for_mac())).unwrap();

        // Each picture is a PNG, which Windows takes in an icon file.
        let pictures: Vec<(usize, Vec<u8>)> = [16, 20, 24, 32, 40, 48, 64, 128, 256]
            .into_iter()
            .map(|size| (size, png(size, &image_of_program(size))))
            .collect();
        let mut icon = Vec::new();
        icon.extend(
            [0u16, 1, pictures.len() as u16]
                .map(u16::to_le_bytes)
                .concat(),
        );
        let mut starts_at = 6 + 16 * pictures.len();
        for (size, picture) in &pictures {
            // 0 stands for 256.
            let side = (*size % 256) as u8;
            icon.extend([side, side, 0, 0]);
            icon.extend([1u16, 32].map(u16::to_le_bytes).concat());
            icon.extend((picture.len() as u32).to_le_bytes());
            icon.extend((starts_at as u32).to_le_bytes());
            starts_at += picture.len();
        }
        for (_, picture) in pictures {
            icon.extend(picture);
        }
        fs::write(assets.join("riddim.ico"), icon).unwrap();
    }
}
