//! Icons as pixels, for the places where Windows draws them.

use eframe::egui::{
    Color32, Context, FontDefinitions, Pos2, RawInput, Rect, Rgba, Vec2,
    epaint::{ClippedPrimitive, Mesh, Primitive, Vertex},
    pos2,
};

use crate::icons::{self, Icon};

/// So many points in each direction tell the colour of one pixel.
const SMOOTHNESS: usize = 4;
/// Of the disc.
const ICON_SHARE: f32 = 0.55;

/// Of the buttons.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    pub disc: Color32,
    pub icon: Color32,
}

/// `icon` on a disc that is `size` pixels wide, row by row.
pub fn on_disc(icon: Icon, colors: Colors, size: usize) -> Vec<Color32> {
    let width = size * SMOOTHNESS;
    let mut fine = vec![Rgba::TRANSPARENT; width * width];
    for primitive in shapes(icon, colors, width as f32) {
        if let Primitive::Mesh(mesh) = primitive.primitive {
            fill(&mesh, &mut fine, width);
        }
    }
    let pixel = |index: usize| {
        let (left, top) = (index % size * SMOOTHNESS, index / size * SMOOTHNESS);
        let sum = (0..SMOOTHNESS * SMOOTHNESS)
            .map(|point| {
                let (x, y) = (left + point % SMOOTHNESS, top + point / SMOOTHNESS);
                fine[y * width + x]
            })
            .fold(Rgba::TRANSPARENT, |sum, point| sum + point);
        Color32::from(sum * (1.0 / (SMOOTHNESS * SMOOTHNESS) as f32))
    };
    (0..size * size).map(pixel).collect()
}

fn shapes(icon: Icon, colors: Colors, width: f32) -> Vec<ClippedPrimitive> {
    let context = Context::default();
    context.set_fonts(FontDefinitions::empty());
    context.tessellation_options_mut(|options| {
        options.feathering = false;
        options.prerasterized_discs = false;
    });
    let area = Rect::from_min_size(pos2(0.0, 0.0), Vec2::splat(width));
    let input = RawInput {
        screen_rect: Some(area),
        ..RawInput::default()
    };
    let mut output = context.run_ui(input, |ui| {
        let painter = ui.ctx().layer_painter(ui.layer_id());
        painter.circle_filled(area.center(), width / 2.0, colors.disc);
        icons::paint(&painter, icon, area, width * ICON_SHARE, colors.icon);
    });
    output.textures_delta.clear();
    context.tessellate(output.shapes, 1.0)
}

/// Nothing here is see-through, so what comes later covers what was there.
fn fill(mesh: &Mesh, points: &mut [Rgba], width: usize) {
    for corners in mesh.indices.as_chunks::<3>().0 {
        let [a, b, c] = corners.map(|index| &mesh.vertices[index as usize]);
        let area = Rect::from_points(&[a.pos, b.pos, c.pos]);
        let side = |from: &Vertex, to: &Vertex, at: Pos2| {
            let (along, there) = (to.pos - from.pos, at - from.pos);
            along.x * there.y - along.y * there.x
        };
        let within = |from: f32, to: f32| from as usize..(to.ceil() as usize).min(width);
        for y in within(area.top(), area.bottom()) {
            for x in within(area.left(), area.right()) {
                let at = pos2(x as f32 + 0.5, y as f32 + 0.5);
                let sides = [side(a, b, at), side(b, c, at), side(c, a, at)];
                if sides.iter().all(|side| *side >= 0.0) || sides.iter().all(|side| *side <= 0.0) {
                    points[y * width + x] = a.color.into();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: usize = 32;
    const COLORS: Colors = Colors {
        disc: Color32::from_rgb(64, 160, 255),
        icon: Color32::from_rgb(27, 27, 27),
    };

    #[test]
    fn an_icon_is_on_a_disc_with_nothing_around_it() {
        let picture = on_disc(Icon::Pause, COLORS, SIZE);
        let at = |x: usize, y: usize| picture[y * SIZE + x];
        assert_eq!(picture.len(), SIZE * SIZE);
        for (x, y) in [(0, 0), (SIZE - 1, 0), (0, SIZE - 1), (SIZE - 1, SIZE - 1)] {
            assert_eq!(at(x, y), Color32::TRANSPARENT);
        }
        let middle = SIZE / 2;
        assert_eq!(at(middle, 2), COLORS.disc);
        assert_eq!(at(middle, middle), COLORS.disc, "between the bars");
        for x in [middle - 4, middle + 3] {
            assert_eq!(at(x, middle), COLORS.icon);
        }
        assert!(picture.iter().any(|pixel| (1..255).contains(&pixel.a())));
    }

    #[test]
    fn every_icon_has_a_picture_of_its_own() {
        let icons = [Icon::Previous, Icon::Play, Icon::Pause, Icon::Next];
        let pictures = icons.map(|icon| on_disc(icon, COLORS, SIZE));
        for (index, picture) in pictures.iter().enumerate() {
            assert!(!pictures[index + 1..].contains(picture));
        }
    }
}
