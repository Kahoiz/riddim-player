//! What the record lies on. While it lies there only the pin is seen, through
//! its hole.

use std::f32::consts::TAU;

use eframe::egui::{Color32, Mesh, Painter, Pos2, Shape, Stroke, Ui, Vec2, vec2};

use super::{CORNERS, metal::Metal};
use crate::widgets::accent;

// All of the record's radius.
const EDGE: f32 = 0.975;
const MAT: f32 = 0.9;
const DOTS: f32 = 0.938;
const DOT: f32 = 0.0095;
/// For the label.
const HOLLOW: f32 = 0.6;
const FIRST_RIB: f32 = 0.66;
const RIB_DISTANCE: f32 = 0.055;
const COLLAR: f32 = 0.085;
const PIN: f32 = 0.045;

/// Around the edge, as those that show whether it turns at the right speed.
const DOT_COUNT: u32 = 72;
/// Where the light comes from, as on the record.
const LIGHT: f32 = -0.8;
/// In points. A smaller one has no room for the details.
const DETAILED: f32 = 60.0;

/// `opacity` is from 0 to 1.
pub fn paint(ui: &Ui, center: Pos2, radius: f32, angle: f32, opacity: f32) {
    let mut painter = ui.painter().clone();
    painter.multiply_opacity(opacity);
    let is_detailed = radius > DETAILED;
    let metal = Metal::of(ui, radius);
    let line = metal.rim;

    let brushed = |light: f32| metal.dark.lerp_to_gamma(metal.light, 0.15 + 0.6 * light);
    painter.add(shining_ring(center, (MAT * radius, EDGE * radius), brushed));
    painter.circle_stroke(center, EDGE * radius, line);
    if is_detailed {
        for dot in 0..DOT_COUNT {
            let direction = angle + TAU * dot as f32 / DOT_COUNT as f32;
            let place = center + DOTS * radius * Vec2::angled(direction);
            painter.circle_filled(place, DOT * radius, metal.dark);
        }
    }

    let visuals = ui.visuals();
    let mat = visuals
        .extreme_bg_color
        .lerp_to_gamma(visuals.strong_text_color(), 0.07);
    painter.circle(center, MAT * radius, mat, line);
    let sheen = |light: f32| Color32::from_white_alpha((16.0 * light) as u8);
    painter.add(shining_ring(center, (HOLLOW * radius, MAT * radius), sheen));
    if is_detailed {
        ribs(&painter, center, radius);
    }

    let hollow = mat.lerp_to_gamma(Color32::BLACK, 0.18);
    let trim = Stroke::new((0.012 * radius).max(0.7), accent(ui).gamma_multiply(0.6));
    painter.circle(center, HOLLOW * radius, hollow, trim);
}

pub fn paint_pin(ui: &Ui, center: Pos2, radius: f32) {
    let painter = ui.painter();
    let metal = Metal::of(ui, radius);
    let line = metal.rim;
    painter.circle(center, COLLAR * radius, metal.dark, line);
    painter.circle(center, PIN * radius, metal.metal, line);
    let glint = center + 0.3 * PIN * radius * vec2(1.0, -1.0);
    painter.circle_filled(glint, 0.4 * PIN * radius, metal.light);
}

fn ribs(painter: &Painter, center: Pos2, radius: f32) {
    let mut rib = FIRST_RIB;
    while rib < MAT - 0.02 {
        let below = Stroke::new(1.0, Color32::from_black_alpha(70));
        let above = Stroke::new(1.0, Color32::from_white_alpha(9));
        painter.circle_stroke(center, rib * radius, below);
        painter.circle_stroke(center, rib * radius + 1.2, above);
        rib += RIB_DISTANCE;
    }
}

/// `color` is for how much light falls on a part of it, from 0 to 1.
fn shining_ring(center: Pos2, edges: (f32, f32), color: impl Fn(f32) -> Color32) -> Shape {
    let mut mesh = Mesh::default();
    for corner in 0..=CORNERS {
        let direction = TAU * corner as f32 / CORNERS as f32;
        let color = color((direction - LIGHT).cos().powi(6));
        for distance in [edges.0, edges.1] {
            mesh.colored_vertex(center + distance * Vec2::angled(direction), color);
        }
    }
    for corner in 0..CORNERS {
        let (here, next) = (2 * corner, 2 * (corner + 1));
        mesh.add_triangle(here, here + 1, next);
        mesh.add_triangle(here + 1, next, next + 1);
    }
    Shape::mesh(mesh)
}
