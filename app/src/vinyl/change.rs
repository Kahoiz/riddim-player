//! The record between two songs: it is flipped, or swapped for another one.

use std::{
    f32::consts::{FRAC_PI_2, PI, TAU},
    sync::Arc,
};

use eframe::egui::{
    Color32, Mesh, Painter, Pos2, Shape, Stroke, Vec2,
    emath::{Rot2, easing},
    epaint::EllipseShape,
    lerp, vec2,
};

use super::{CORNERS, HOLE};

// In seconds.
/// The pickup leaves and the record comes to a stop.
const STOPS: f32 = 0.7;
const MOVES: f32 = 2.4;
/// Later than this it is not begun.
const LATEST_START: f32 = STOPS + MOVES - 0.4;

/// How far on the way it is at a time, both as shares, and how it got there.
type Beat = (f32, f32, fn(f32) -> f32);

// A hand does not move evenly: it lifts, waits, turns with a snap that goes a
// little too far, waits again and lets go.
const HEIGHT_IN_FLIP: [Beat; 6] = [
    (0.18, 0.95, easing::cubic_out),
    (0.4, 1.35, easing::sin_in_out),
    (0.62, 0.9, easing::sin_in_out),
    (0.8, 0.0, easing::quadratic_in),
    (0.88, 0.1, easing::quadratic_out),
    (0.97, 0.0, easing::quadratic_in),
];
/// Of half a turn. One edge is lifted first, and one lies down last.
const TURN_IN_FLIP: [Beat; 6] = [
    (0.09, 0.07, easing::quadratic_out),
    (0.21, -0.08, easing::sin_in_out),
    (0.55, 1.12, easing::quadratic_in_out),
    (0.65, 0.98, easing::sin_in_out),
    (0.74, 1.05, easing::sin_in_out),
    (0.86, 1.0, easing::quadratic_in),
];
const ASIDE_IN_FLIP: [Beat; 3] = [
    (0.2, 1.0, easing::quadratic_out),
    (0.6, 1.0, easing::linear),
    (0.82, 0.0, easing::quadratic_in_out),
];
/// Of the record, from upright, in radians. The wrist turns too.
const AXIS_IN_FLIP: [Beat; 4] = [
    (0.0, 0.15, easing::linear),
    (0.21, 0.1, easing::sin_in_out),
    (0.55, 0.6, easing::quadratic_in_out),
    (1.0, 0.45, easing::sin_in_out),
];
const HEIGHT_IN_SWAP: [Beat; 5] = [
    (0.18, 1.0, easing::cubic_out),
    (0.76, 0.9, easing::sin_in_out),
    (0.88, 0.0, easing::quadratic_in),
    (0.93, 0.08, easing::quadratic_out),
    (1.0, 0.0, easing::quadratic_in),
];
const AWAY_IN_SWAP: [Beat; 4] = [
    (0.12, 0.0, easing::linear),
    (0.48, 1.0, easing::cubic_in),
    (0.52, 1.0, easing::linear),
    (0.8, 0.0, easing::cubic_out),
];
/// Until all that is below the record can be seen, and at the end again.
const APPEARS: f32 = 0.05;

// In radians.
const SWAP_AXIS: f32 = 0.4;
/// Of a record that is carried.
const TILT: f32 = 0.24;
/// Of the record's radius, away from the pickup to have room.
const ASIDE: Vec2 = vec2(-0.3, 0.02);

/// How much larger a lifted record looks.
const GROWTH: f32 = 0.06;
const SHADOW: Vec2 = vec2(-0.06, 0.1);
/// Of the record's radius, thicker than a real one.
const THICKNESS: f32 = 0.035;
/// How far away the eye is, in radiuses. Closer by, the near side looks larger.
const EYE: f32 = 3.6;
/// In radians. It is never drawn as thin as a line.
const UPRIGHT: f32 = 0.49 * PI;
/// Wider lines are drawn as areas.
const WIDEST_LINE: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// To another song on the same record.
    Flip,
    Swap,
}

/// Where the record is on the way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// From 0 in its place to 1 out of sight.
    pub away: f32,
    /// In radians. Below 0 the left side is lifted, above 0 the right one.
    pub turn: f32,
    /// What it turns around, in radians from upright.
    pub axis: f32,
    /// From 0 on the platter to about 1.
    pub height: f32,
    /// From 0 to 1, to have room.
    aside: f32,
    /// Of the platter. The record hides all of it but what is in its hole.
    pub opacity_below: f32,
    /// The side, or the record, that comes after the change.
    pub is_next: bool,
}

impl Change {
    /// Whether there is just the time for all of it.
    pub fn begins(until_landed: f32) -> bool {
        until_landed >= LATEST_START && !Self::is_early(until_landed)
    }

    /// The next song is too far away, as it is once the one waited for plays.
    pub fn is_early(until_landed: f32) -> bool {
        until_landed > STOPS + MOVES
    }

    /// Lies in its place once `until_landed`, in seconds, is not above 0.
    pub fn pose(self, until_landed: f32) -> Pose {
        let share = (1.0 - until_landed / MOVES).clamp(0.0, 1.0);
        let opacity_below = (share.min(1.0 - share) / APPEARS).min(1.0);
        match self {
            Self::Flip => {
                let turned = PI * at(&TURN_IN_FLIP, share);
                let is_next = turned >= FRAC_PI_2;
                let turn = if is_next { PI - turned } else { -turned };
                Pose {
                    away: 0.0,
                    turn: turn.clamp(-UPRIGHT, UPRIGHT),
                    axis: at(&AXIS_IN_FLIP, share),
                    height: at(&HEIGHT_IN_FLIP, share),
                    aside: at(&ASIDE_IN_FLIP, share),
                    opacity_below,
                    is_next,
                }
            }
            Self::Swap => {
                let is_next = share >= 0.5;
                let height = at(&HEIGHT_IN_SWAP, share);
                let tilt = if is_next { TILT } else { -TILT };
                Pose {
                    away: at(&AWAY_IN_SWAP, share),
                    turn: tilt * height,
                    axis: SWAP_AXIS,
                    height,
                    aside: height,
                    opacity_below,
                    is_next,
                }
            }
        }
    }
}

/// Begins at 0.
fn at(beats: &[Beat], share: f32) -> f32 {
    let mut from = (0.0, 0.0);
    for &(time, value, easing) in beats {
        if share < time {
            let progress = (share - from.0) / (time - from.0);
            return lerp(from.1..=value, easing(progress));
        }
        from = (time, value);
    }
    from.1
}

impl Pose {
    /// Of a record of this size that belongs at `place`. `way` is how far it has
    /// to go to be out of sight.
    pub fn center(self, place: Pos2, radius: f32, way: f32) -> Pos2 {
        place + self.aside * radius * ASIDE - vec2(self.away * way, 0.0)
    }

    pub fn growth(self) -> f32 {
        1.0 + GROWTH * self.height
    }

    /// Below a record that is lifted.
    pub fn paint_shadow(self, painter: &Painter, center: Pos2, radius: f32) {
        const LAYERS: u8 = 5;
        let center = center + radius * self.height * SHADOW;
        let shadow = Color32::from_black_alpha(26).gamma_multiply(self.opacity_below);
        // Wide around narrow, for an edge that is softer from higher up.
        for layer in 0..LAYERS {
            let wider = 0.03 * f32::from(layer) * self.height * radius;
            let radius = vec2(self.turn.cos() * radius, radius) + Vec2::splat(wider);
            painter.add(EllipseShape {
                angle: self.axis,
                ..EllipseShape::filled(center, radius, shadow)
            });
        }
    }

    /// The `shapes` of a record that lies flat, turned around its axis.
    pub fn turned(self, shapes: Vec<Shape>, disc: Disc) -> Vec<Shape> {
        if self.turn == 0.0 {
            return shapes;
        }
        let mut turned = self.rim(disc);
        turned.extend(
            shapes
                .into_iter()
                .map(|shape| self.turned_shape(shape, disc)),
        );
        turned.push(self.shade(disc));
        turned
    }

    /// Where a point of the flat record is seen.
    fn seen(self, point: Pos2, disc: Disc) -> Pos2 {
        let axis = Rot2::from_angle(self.axis);
        let from_axis = axis.inverse() * (point - disc.center);
        let eye = EYE * disc.radius;
        let nearer = eye / (eye - from_axis.x * self.turn.sin());
        disc.center + axis * (nearer * vec2(from_axis.x * self.turn.cos(), from_axis.y))
    }

    fn outline(self, radius: f32, disc: Disc) -> Vec<Pos2> {
        let corners = (0..CORNERS).map(|corner| TAU * corner as f32 / CORNERS as f32);
        corners
            .map(|direction| self.seen(disc.center + radius * Vec2::angled(direction), disc))
            .collect()
    }

    /// The side of the record, from its lower face up to the upper one.
    fn rim(self, disc: Disc) -> Vec<Shape> {
        const LAYERS: u8 = 5;
        let edges = self.edges(disc);
        let thickness = THICKNESS * disc.radius * self.turn.sin();
        let step = thickness / f32::from(LAYERS - 1);
        // Only lines, as some records can be seen through.
        let line = Stroke::new(1.0 + step.abs(), disc.edge);
        let layers = (1..LAYERS).rev();
        layers
            .flat_map(|layer| {
                let below = step * f32::from(layer) * Vec2::angled(self.axis);
                edges.each_ref().map(|edge| {
                    let edge = edge.iter().map(|&point| point + below).collect();
                    Shape::closed_line(edge, line)
                })
            })
            .collect()
    }

    /// Whatever color it has, a record that is tilted gets a little less light.
    fn shade(self, disc: Disc) -> Shape {
        let shade = Color32::from_black_alpha((36.0 * self.turn.sin().abs()) as u8);
        let [hole, outline] = self.edges(disc);
        band(&hole, &outline, shade)
    }

    /// Of the hole and of the whole record.
    fn edges(self, disc: Disc) -> [Vec<Pos2>; 2] {
        [HOLE * disc.radius, disc.radius - 1.0].map(|radius| self.outline(radius, disc))
    }

    fn turned_shape(self, shape: Shape, disc: Disc) -> Shape {
        match shape {
            Shape::Circle(circle) if circle.stroke.width > WIDEST_LINE => {
                let edges = [circle.radius, circle.radius + circle.stroke.width];
                let [inner, outer] = edges.map(|radius| self.outline(radius, disc));
                band(&inner, &outer, circle.stroke.color)
            }
            Shape::Circle(circle) => {
                let radius = circle.radius + circle.stroke.width / 2.0;
                // Lines that come closer together would change the color.
                let color = circle.stroke.color.gamma_multiply(self.turn.cos());
                let line = Stroke::new(circle.stroke.width, color);
                Shape::closed_line(self.outline(radius, disc), line)
            }
            Shape::Mesh(mut mesh) => {
                for vertex in &mut Arc::make_mut(&mut mesh).vertices {
                    vertex.pos = self.seen(vertex.pos, disc);
                }
                Shape::Mesh(mesh)
            }
            shape => shape,
        }
    }
}

/// A record, for what is the same all over it.
#[derive(Clone, Copy)]
pub struct Disc {
    pub center: Pos2,
    pub radius: f32,
    /// Of its side.
    pub edge: Color32,
}

fn band(inner: &[Pos2], outer: &[Pos2], color: Color32) -> Shape {
    let mut mesh = Mesh::default();
    for (&inner, &outer) in inner.iter().zip(outer) {
        mesh.colored_vertex(inner, color);
        mesh.colored_vertex(outer, color);
    }
    for corner in 0..CORNERS {
        let (here, next) = (2 * corner, 2 * ((corner + 1) % CORNERS));
        mesh.add_triangle(here, here + 1, next);
        mesh.add_triangle(here + 1, next, next + 1);
    }
    Shape::mesh(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn poses(change: Change) -> Vec<Pose> {
        let steps = (0..=400).rev();
        steps.map(|step| change.pose(step as f32 / 100.0)).collect()
    }

    #[test]
    fn it_starts_and_ends_with_the_record_in_its_place() {
        for change in [Change::Flip, Change::Swap] {
            let poses = poses(change);
            let overdue = change.pose(-1.0);
            for (pose, is_next) in [(poses[0], false), (poses[400], true), (overdue, true)] {
                assert_eq!(pose.is_next, is_next);
                assert!(pose.away < 0.01 && pose.turn.abs() < 0.01, "{pose:?}");
                assert!(pose.height < 0.1, "{pose:?}");
            }
        }
    }

    #[test]
    fn it_only_begins_when_all_of_it_can_be_seen() {
        let begins = [4.0, 3.0, 2.0, 0.0].map(Change::begins);
        assert_eq!(begins, [false, true, false, false]);
    }

    #[test]
    fn the_next_one_is_first_shown_where_it_cannot_be_seen() {
        let turn = |change| {
            let poses = poses(change);
            let first = poses.iter().position(|pose| pose.is_next).unwrap();
            [poses[first - 1], poses[first]]
        };
        assert!(turn(Change::Flip).iter().all(|pose| pose.turn.cos() < 0.15));
        assert!(turn(Change::Swap).iter().all(|pose| pose.away > 0.9));
    }

    #[test]
    fn it_only_turns_or_moves_away_while_it_is_lifted() {
        for change in [Change::Flip, Change::Swap] {
            for pose in poses(change) {
                let moves = pose.away > 0.02 || pose.turn.abs() > 0.3;
                assert!(!moves || pose.height > 0.1, "{pose:?}");
            }
        }
    }

    #[test]
    fn the_side_that_is_nearer_looks_larger() {
        let disc = Disc {
            center: Pos2::ZERO,
            radius: 100.0,
            edge: Color32::BLACK,
        };
        let pose = Pose {
            away: 0.0,
            turn: 1.0,
            axis: 0.0,
            height: 1.0,
            aside: 0.0,
            opacity_below: 1.0,
            is_next: false,
        };
        let [near, far] = [50.0, -50.0].map(|x| pose.seen(Pos2::new(x, 50.0), disc));
        assert!(near.y > 50.0 && far.y < 50.0);
        assert!(near.x > 0.0 && near.x < 50.0);
        assert!(far.x < 0.0 && far.x > -50.0);
        let middle = pose.seen(Pos2::new(0.0, 100.0), disc);
        assert_eq!(middle, Pos2::new(0.0, 100.0), "it turns around this");
    }

    #[test]
    fn the_record_stays_clear_of_the_pickup() {
        // Where its base ends, and the head of the parked arm.
        let base = (vec2(0.84, -0.82), 0.13);
        let head = (vec2(1.015, 0.2), 0.0);
        for change in [Change::Flip, Change::Swap] {
            for pose in poses(change) {
                let radius = pose.growth();
                let disc = Disc {
                    center: pose.center(Pos2::ZERO, 1.0, 3.0),
                    radius,
                    edge: Color32::BLACK,
                };
                for point in pose.outline(radius, disc) {
                    assert!(point.x < 1.01, "{point:?} {pose:?}");
                    for (part, size) in [base, head] {
                        let gap = (point.to_vec2() - part).length() - size;
                        assert!(gap > 0.0, "{point:?} {pose:?}");
                    }
                }
            }
        }
    }
}
