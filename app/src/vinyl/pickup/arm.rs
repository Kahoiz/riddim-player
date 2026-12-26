//! What the pickup looks like from above.

use eframe::egui::{
    Color32, Painter, Pos2, Shape, Stroke, Ui, Vec2, epaint::CubicBezierShape, lerp, vec2,
};

use crate::widgets::accent;

// All of the record's radius, places from its middle.
/// In the corner that the record leaves free.
const PIVOT: Vec2 = vec2(0.84, -0.82);
/// From the pivot to the needle.
const REACH: f32 = 1.13;
const FIRST: f32 = 0.95;
const LAST: f32 = 0.69;
/// Between the head and the arm, so that the head lies along the grooves.
const HEAD_ANGLE: f32 = 0.3;
const HEAD_LENGTH: f32 = 0.2;
const HEAD_WIDTH: f32 = 0.085;
const NECK_WIDTH: f32 = 0.05;
const TUBE_WIDTH: f32 = 0.034;
const BASE: f32 = 0.13;
const WEIGHT_WIDTH: f32 = 0.125;
const WEIGHT: (f32, f32) = (-0.165, -0.06);
const SHADOW: f32 = 0.02;
const SHADOW_WHEN_LIFTED: f32 = 0.09;

/// In points. A smaller record has no room for the details.
const DETAILED: f32 = 60.0;
const THINNEST_TUBE: f32 = 1.6;
const SMALLEST_HEAD: f32 = 3.2;
/// The points of a round corner, as shares of the way around it.
const ROUNDING: [f32; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];

struct Colors {
    light: Color32,
    metal: Color32,
    dark: Color32,
    /// So that the arm stands out from a record of any color.
    rim: Stroke,
}

/// Where the parts are, from the middle of the record.
struct Parts {
    /// From the pivot to the needle.
    along: Vec2,
    /// From the neck to the needle.
    head: Vec2,
    neck: Vec2,
    needle: Vec2,
}

impl Parts {
    /// `place` is from 0 at the edge to 1 at the label.
    fn at(place: f32) -> Self {
        let distance = lerp(FIRST..=LAST, place);
        let to_middle = PIVOT.length();
        let cosine =
            (to_middle.powi(2) + REACH.powi(2) - distance.powi(2)) / (2.0 * to_middle * REACH);
        let angle = (-PIVOT).angle() - cosine.acos();
        let along = Vec2::angled(angle);
        let head = Vec2::angled(angle + HEAD_ANGLE);
        let needle = PIVOT + REACH * along;
        Self {
            along,
            head,
            neck: needle - HEAD_LENGTH * head,
            needle,
        }
    }

    /// The bent tube, as a Bézier curve.
    fn tube(&self) -> [Vec2; 4] {
        let bend = self.neck - 0.3 * self.head;
        [PIVOT, PIVOT + 0.5 * self.along, bend, self.neck]
    }
}

/// `height` is from 0 on the record to 1.
pub fn paint(ui: &Ui, middle: Pos2, radius: f32, place: f32, height: f32) {
    let painter = ui.painter();
    let colors = colors(ui, radius);
    let is_detailed = radius > DETAILED;
    let parts = Parts::at(place);
    let at = |place: Vec2| middle + radius * place;
    let tube = parts.tube().map(at);
    let tube_width = (TUBE_WIDTH * radius).max(THINNEST_TUBE);
    let head_width = (HEAD_WIDTH * radius).max(SMALLEST_HEAD);
    let head = Block {
        start: at(parts.neck),
        end: at(parts.needle),
        widths: (NECK_WIDTH * radius, head_width),
    };

    let pivot = at(PIVOT);
    let base = &ui.visuals().widgets;
    let base_edge = base.noninteractive.bg_stroke;
    painter.circle(pivot, BASE * radius, base.inactive.bg_fill, base_edge);
    if is_detailed {
        painter.circle_stroke(pivot, 0.105 * radius, base_edge);
    }

    let fall = radius * lerp(SHADOW..=SHADOW_WHEN_LIFTED, height);
    let fall = vec2(-fall, fall);
    // Wide and faint around narrow, for a soft edge.
    for wider in [0.03 * radius, 0.0] {
        let shadow = Color32::from_black_alpha(45);
        let stroke = Stroke::new(tube_width + wider, shadow);
        painter.add(curve(tube.map(|place| place + fall), stroke));
        head.moved(fall)
            .wider(wider)
            .paint(painter, shadow, Stroke::NONE);
    }

    let weight = Block {
        start: pivot + radius * WEIGHT.0 * parts.along,
        end: pivot + radius * WEIGHT.1 * parts.along,
        widths: (WEIGHT_WIDTH * radius, WEIGHT_WIDTH * radius),
    };
    painter.line_segment(
        [weight.end, pivot],
        Stroke::new(1.5 * tube_width, colors.dark),
    );
    weight.paint(painter, colors.metal, colors.rim);

    let rim = Stroke::new(tube_width + 2.0 * colors.rim.width, colors.rim.color);
    painter.add(curve(tube, rim));
    painter.add(curve(tube, Stroke::new(tube_width, colors.metal)));
    if is_detailed {
        let aside = 0.22 * tube_width * parts.along.rot90();
        let light = Stroke::new(0.3 * tube_width, colors.light);
        painter.add(curve(tube.map(|place| place + aside), light));
    }

    head.paint(painter, colors.metal, colors.rim);
    let cartridge = head.part(0.42, 0.94);
    cartridge
        .narrower(0.3)
        .paint(painter, accent(ui), Stroke::NONE);

    let yoke = Block {
        start: pivot - 0.045 * radius * parts.along,
        end: pivot + 0.045 * radius * parts.along,
        widths: (0.15 * radius, 0.15 * radius),
    };
    yoke.paint(painter, colors.dark, colors.rim);
    painter.circle(pivot, 0.045 * radius, colors.metal, colors.rim);

    if !is_detailed {
        return;
    }
    for share in [0.3, 0.5, 0.7] {
        let ridge = weight.across(share, 0.8);
        painter.line_segment(ridge, Stroke::new(0.008 * radius, colors.dark));
    }
    let collar = head.across(0.04, 1.0);
    painter.line_segment(collar, Stroke::new(0.025 * radius, colors.dark));
    for screw in head.across(0.27, 0.45) {
        painter.circle_filled(screw, 0.008 * radius, colors.dark);
    }
    painter.circle_filled(pivot, 0.018 * radius, colors.dark);

    // For a finger, on the side away from the label.
    let [side, _] = head.across(0.62, 1.0);
    let outwards = parts.head.rot90();
    let tip = side + radius * (0.05 * outwards + 0.035 * parts.head);
    let lift = [side, side + 0.03 * radius * outwards, tip, tip];
    let lift_width = 0.02 * radius;
    let rim = Stroke::new(lift_width + 2.0 * colors.rim.width, colors.rim.color);
    painter.add(curve(lift, rim));
    painter.add(curve(lift, Stroke::new(lift_width, colors.metal)));
    painter.circle_filled(tip, 0.5 * lift_width, colors.metal);
}

/// Metal with a little of the theme in it.
fn colors(ui: &Ui, radius: f32) -> Colors {
    let visuals = ui.visuals();
    let (bright, dim) = if visuals.dark_mode {
        (visuals.strong_text_color(), visuals.panel_fill)
    } else {
        (visuals.panel_fill, visuals.strong_text_color())
    };
    let tinted = |gray: u8, with: Color32| Color32::from_gray(gray).lerp_to_gamma(with, 0.35);
    Colors {
        light: tinted(255, bright),
        metal: tinted(178, bright),
        dark: tinted(72, dim),
        rim: Stroke::new(
            (0.01 * radius).clamp(0.5, 1.0),
            Color32::from_black_alpha(130),
        ),
    }
}

fn curve(points: [Pos2; 4], stroke: Stroke) -> Shape {
    CubicBezierShape::from_points_stroke(points, false, Color32::TRANSPARENT, stroke).into()
}

/// A part with round corners, which may widen towards its end.
#[derive(Clone, Copy)]
struct Block {
    start: Pos2,
    end: Pos2,
    widths: (f32, f32),
}

impl Block {
    fn moved(self, by: Vec2) -> Self {
        Self {
            start: self.start + by,
            end: self.end + by,
            ..self
        }
    }

    fn wider(self, by: f32) -> Self {
        let (start, end) = self.widths;
        Self {
            widths: (start + by, end + by),
            ..self
        }
    }

    fn narrower(self, share: f32) -> Self {
        let (start, end) = self.widths;
        Self {
            widths: (start * (1.0 - share), end * (1.0 - share)),
            ..self
        }
    }

    /// Between two shares of its length.
    fn part(self, from: f32, to: f32) -> Self {
        Self {
            start: self.start.lerp(self.end, from),
            end: self.start.lerp(self.end, to),
            widths: (self.width(from), self.width(to)),
        }
    }

    fn width(self, share: f32) -> f32 {
        lerp(self.widths.0..=self.widths.1, share)
    }

    /// The ends of a line from one side to the other, that long of its width.
    fn across(self, share: f32, length: f32) -> [Pos2; 2] {
        let center = self.start.lerp(self.end, share);
        let side = (self.end - self.start).normalized().rot90();
        let half = 0.5 * length * self.width(share) * side;
        [center + half, center - half]
    }

    fn paint(self, painter: &Painter, fill: Color32, edge: Stroke) {
        painter.add(Shape::convex_polygon(self.outline(), fill, edge));
    }

    fn outline(self) -> Vec<Pos2> {
        let [left, right] = self.across(0.0, 1.0);
        let [far_left, far_right] = self.across(1.0, 1.0);
        let corners = [left, right, far_right, far_left];
        let length = self.start.distance(self.end);
        // Corners that meet would be painted with spikes.
        let rounding = 0.3 * self.widths.0.min(self.widths.1).min(length);
        let mut outline = Vec::with_capacity(ROUNDING.len() * corners.len());
        for (index, corner) in corners.into_iter().enumerate() {
            let before = corners[(index + 3) % 4];
            let after = corners[(index + 1) % 4];
            let start = corner + rounding * (before - corner).normalized();
            let end = corner + rounding * (after - corner).normalized();
            outline.extend(ROUNDING.map(|share| {
                let (into, out) = (start.lerp(corner, share), corner.lerp(end, share));
                into.lerp(out, share)
            }));
        }
        outline
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_needle_goes_from_the_edge_to_the_label() {
        let mut last = 1.0;
        for step in 0..=20 {
            let place = step as f32 / 20.0;
            let parts = Parts::at(place);
            let distance = parts.needle.length();
            assert!((distance - lerp(FIRST..=LAST, place)).abs() < 0.001);
            assert!(distance < last, "ever further in");
            last = distance;
            let groove = parts.needle.normalized().rot90();
            assert!(parts.head.dot(groove).abs() > 0.97, "along the grooves");
        }
    }

    #[test]
    fn round_corners_never_meet() {
        for (length, widths) in [(9.0, (15.0, 15.0)), (15.0, (9.0, 9.0)), (6.0, (1.5, 3.0))] {
            let block = Block {
                start: Pos2::ZERO,
                end: Pos2::ZERO + length * Vec2::angled(1.8),
                widths,
            };
            let outline = block.outline();
            for (index, place) in outline.iter().enumerate() {
                let next = outline[(index + 1) % outline.len()];
                assert!(place.distance(next) > 0.05, "{length} by {widths:?}");
            }
        }
    }

    #[test]
    fn the_arm_stays_in_its_corner_and_off_the_cover() {
        for radius in [31.0, 125.0] {
            let head_width = HEAD_WIDTH.max(SMALLEST_HEAD / radius);
            for step in 0..=20 {
                let parts = Parts::at(step as f32 / 20.0);
                let tube = CubicBezierShape::from_points_stroke(
                    parts.tube().map(Vec2::to_pos2),
                    false,
                    Color32::TRANSPARENT,
                    Stroke::NONE,
                );
                let on_tube = (0..=20).map(|part| tube.sample(part as f32 / 20.0).to_vec2());
                let on_head =
                    (0..=20).map(|part| parts.neck + part as f32 / 20.0 * HEAD_LENGTH * parts.head);
                let tube_width = TUBE_WIDTH.max(THINNEST_TUBE / radius);
                let places = on_tube
                    .map(|place| (place, tube_width))
                    .chain(on_head.map(|place| (place, head_width)));
                for (place, width) in places {
                    assert!(place.length() - width / 2.0 > super::super::super::LABEL);
                    assert!(place.x + width / 2.0 < 1.0);
                }
            }
        }
        assert!(PIVOT.length() - BASE > 1.0, "the base is beside the record");
        assert!(PIVOT.x + BASE < 1.0 && PIVOT.y + WEIGHT.0 > -1.0);
    }
}
