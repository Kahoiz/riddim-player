//! Icons drawn as shapes, so they are sharp at every screen scale.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};

use eframe::egui::{
    Color32, CornerRadius, Painter, Pos2, Rect, Response, Role, Sense, Shape, Stroke, Ui, Vec2,
    WidgetInfo, lerp, vec2,
};

use crate::widgets::{accent, paint_focus, pressed};

#[derive(Clone, Copy)]
pub enum Icon {
    Play,
    Pause,
    Previous,
    Next,
    Shuffle,
    Repeat,
    RepeatOne,
    /// How loud, from 0 to 100.
    Volume(u8),
    Folder,
    Back,
    /// Points right at 0 and down at 1.
    Arrow(f32),
    Plus,
    Remove,
    Queue,
    Playlists,
    Albums,
    Artists,
    Podcasts,
    Bin,
    Star,
    Gear,
    Microphone,
    Search,
    Home,
    Shelves,
    Board,
    /// Can be dragged by it.
    Grip,
    /// What else can be done.
    More,
    /// Open, or folded away.
    Sidebar(bool),
    /// Filled, or only its outline.
    Heart(bool),
    Minimize,
    /// To make the window as large as the screen, or as it was before.
    Window(bool),
    /// To make a thing smaller, or larger.
    Resize(bool),
    /// A screen and a speaker: where the music plays.
    Devices,
    Computer,
    Phone,
    Speaker,
    Television,
    /// Riddim's own mark, a pill with a reel and a play sign.
    Mark,
    /// A device of no kind that has a picture.
    Device,
}

/// Draws `icon` in the middle of `area`, `size` points high.
pub fn paint(painter: &Painter, icon: Icon, area: Rect, size: f32, color: Color32) {
    let canvas = Canvas {
        painter,
        center: area.center(),
        half: size / 2.0,
        color,
    };
    match icon {
        Icon::Play => canvas.polygon(&[(-0.65, -0.95), (0.95, 0.0), (-0.65, 0.95)], 0.22),
        Icon::Pause => {
            canvas.block((-0.75, -0.9), (-0.2, 0.9), 0.15);
            canvas.block((0.2, -0.9), (0.75, 0.9), 0.15);
        }
        Icon::Previous => {
            canvas.polygon(&[(0.85, -0.85), (0.85, 0.85), (-0.55, 0.0)], 0.2);
            canvas.block((-0.85, -0.85), (-0.55, 0.85), 0.1);
        }
        Icon::Next => {
            canvas.polygon(&[(-0.85, -0.85), (0.55, 0.0), (-0.85, 0.85)], 0.2);
            canvas.block((0.55, -0.85), (0.85, 0.85), 0.1);
        }
        Icon::Shuffle => {
            for side in [1.0, -1.0] {
                let path = [(-0.95, 0.5), (-0.5, 0.5), (0.25, -0.5), (0.6, -0.5)];
                canvas.line(&path.map(|(x, y)| (x, side * y)));
                canvas.arrow((1.0, side * -0.5), 1.0);
            }
        }
        Icon::Repeat => canvas.loop_around(),
        Icon::RepeatOne => {
            canvas.loop_around();
            canvas.line(&[(-0.18, -0.15), (0.05, -0.3), (0.05, 0.35)]);
        }
        Icon::Volume(volume) => {
            canvas.block((-1.0, -0.35), (-0.4, 0.35), 0.1);
            canvas.polygon(
                &[(-0.65, -0.3), (0.0, -0.85), (0.0, 0.85), (-0.65, 0.3)],
                0.1,
            );
            if volume == 0 {
                canvas.line(&[(0.35, -0.3), (0.95, 0.3)]);
                canvas.line(&[(0.35, 0.3), (0.95, -0.3)]);
            } else {
                canvas.wave(0.45);
                if volume > 50 {
                    canvas.wave(0.9);
                }
            }
        }
        Icon::Folder => {
            canvas.block((-0.95, -0.75), (-0.05, 0.0), 0.15);
            canvas.block((-0.95, -0.5), (0.95, 0.75), 0.15);
        }
        Icon::Back => canvas.line(&[(0.35, -0.8), (-0.45, 0.0), (0.35, 0.8)]),
        Icon::Arrow(openness) => {
            let (sin, cos) = (openness * FRAC_PI_2).sin_cos();
            let path = [(-0.35, -0.7), (0.35, 0.0), (-0.35, 0.7)];
            canvas.line(&path.map(|(x, y)| (x * cos - y * sin, x * sin + y * cos)));
        }
        Icon::Queue => {
            canvas.polygon(&[(-0.95, -1.0), (-0.3, -0.6), (-0.95, -0.2)], 0.05);
            canvas.line(&[(0.0, -0.6), (0.95, -0.6)]);
            canvas.line(&[(-0.95, 0.1), (0.95, 0.1)]);
            canvas.line(&[(-0.95, 0.8), (0.95, 0.8)]);
        }
        Icon::Bin => {
            canvas.line(&[(-0.85, -0.6), (0.85, -0.6)]);
            canvas.line(&[(-0.3, -0.6), (-0.3, -0.95), (0.3, -0.95), (0.3, -0.6)]);
            canvas.line(&[(-0.65, -0.6), (-0.5, 0.95), (0.5, 0.95), (0.65, -0.6)]);
        }
        Icon::Plus => {
            canvas.line(&[(-0.8, 0.0), (0.8, 0.0)]);
            canvas.line(&[(0.0, -0.8), (0.0, 0.8)]);
        }
        Icon::Remove => {
            canvas.line(&[(-0.75, -0.75), (0.75, 0.75)]);
            canvas.line(&[(-0.75, 0.75), (0.75, -0.75)]);
        }
        Icon::Resize(is_large) => canvas.arrows_across(is_large),
        Icon::Minimize => canvas.line(&[(-0.85, 0.0), (0.85, 0.0)]),
        Icon::Window(is_maximized) => {
            let (left, top) = if is_maximized {
                (-0.85, -0.45)
            } else {
                (-0.8, -0.8)
            };
            let (right, bottom) = if is_maximized {
                (0.45, 0.85)
            } else {
                (0.8, 0.8)
            };
            canvas.line(&[
                (left, top),
                (right, top),
                (right, bottom),
                (left, bottom),
                (left, top - 0.1),
            ]);
            if is_maximized {
                canvas.line(&[(-0.45, -0.85), (0.85, -0.85), (0.85, 0.45)]);
            }
        }
        Icon::Star => canvas.star(),
        Icon::Gear => canvas.gear(),
        Icon::Microphone => canvas.microphone(),
        Icon::Search => canvas.magnifier(),
        Icon::Home => {
            canvas.line(&[(-0.95, -0.05), (0.0, -0.9), (0.95, -0.05)]);
            canvas.line(&[(-0.68, -0.25), (-0.68, 0.85), (0.68, 0.85), (0.68, -0.25)]);
            canvas.line(&[(-0.2, 0.85), (-0.2, 0.25), (0.2, 0.25), (0.2, 0.85)]);
        }
        Icon::Grip => {
            for (x, y) in [-0.3, 0.3]
                .into_iter()
                .flat_map(|x| [-0.7, 0.0, 0.7].map(|y| (x, y)))
            {
                canvas.dot((x, y), 0.17);
            }
        }
        Icon::More => {
            for x in [-0.75, 0.0, 0.75] {
                canvas.dot((x, 0.0), 0.2);
            }
        }
        Icon::Shelves => {
            canvas.block((-0.95, -0.85), (0.95, -0.12), 0.15);
            canvas.block((-0.95, 0.12), (0.95, 0.85), 0.15);
        }
        Icon::Computer => {
            canvas.line(&[
                (-0.95, -0.8),
                (0.95, -0.8),
                (0.95, 0.4),
                (-0.95, 0.4),
                (-0.95, -0.8),
            ]);
            canvas.line(&[(0.0, 0.4), (0.0, 0.85)]);
            canvas.line(&[(-0.5, 0.85), (0.5, 0.85)]);
        }
        Icon::Phone => {
            canvas.line(&[
                (-0.55, -0.95),
                (0.55, -0.95),
                (0.55, 0.95),
                (-0.55, 0.95),
                (-0.55, -0.95),
            ]);
            canvas.dot((0.0, 0.62), 0.12);
        }
        Icon::Speaker => {
            canvas.line(&[
                (-0.6, -0.95),
                (0.6, -0.95),
                (0.6, 0.95),
                (-0.6, 0.95),
                (-0.6, -0.95),
            ]);
            canvas.arc((0.0, 0.3), 0.34, 0.0, TAU);
            canvas.dot((0.0, -0.5), 0.12);
        }
        Icon::Television => {
            canvas.line(&[
                (-0.95, -0.7),
                (0.95, -0.7),
                (0.95, 0.5),
                (-0.95, 0.5),
                (-0.95, -0.7),
            ]);
            canvas.line(&[(-0.55, 0.9), (-0.4, 0.5)]);
            canvas.line(&[(0.55, 0.9), (0.4, 0.5)]);
        }
        Icon::Mark => {
            canvas.arc((-0.4, 0.0), 0.55, PI / 2.0, PI * 1.5);
            canvas.arc((0.4, 0.0), 0.55, -PI / 2.0, PI / 2.0);
            canvas.line(&[(-0.4, -0.55), (0.4, -0.55)]);
            canvas.line(&[(-0.4, 0.55), (0.4, 0.55)]);
            canvas.dot((-0.4, 0.0), 0.17);
            canvas.polygon(&[(0.25, -0.25), (0.62, 0.0), (0.25, 0.25)], 0.04);
        }
        Icon::Device => {
            canvas.arc((0.0, 0.0), 0.9, 0.0, TAU);
            canvas.dot((0.0, 0.0), 0.2);
        }
        Icon::Devices => {
            canvas.line(&[
                (0.1, 0.35),
                (-0.95, 0.35),
                (-0.95, -0.85),
                (0.6, -0.85),
                (0.6, -0.5),
            ]);
            canvas.line(&[(-0.75, 0.85), (0.1, 0.85)]);
            canvas.line(&[
                (0.35, -0.25),
                (0.95, -0.25),
                (0.95, 0.9),
                (0.35, 0.9),
                (0.35, -0.25),
            ]);
            canvas.dot((0.65, 0.45), 0.14);
        }
        Icon::Board => {
            canvas.block((-0.95, -0.85), (-0.05, 0.85), 0.15);
            canvas.block((0.19, -0.85), (0.95, -0.25), 0.15);
            canvas.block((0.19, -0.01), (0.95, 0.85), 0.15);
        }
        Icon::Playlists => canvas.note_beside_lines(),
        Icon::Albums => {
            canvas.arc((0.0, 0.0), 0.95, 0.0, TAU);
            canvas.dot((0.0, 0.0), 0.3);
        }
        Icon::Artists => {
            canvas.arc((0.0, -0.45), 0.42, 0.0, TAU);
            canvas.arc((0.0, 0.9), 0.8, PI, TAU);
            canvas.line(&[(-0.8, 0.9), (0.8, 0.9)]);
        }
        Icon::Podcasts => canvas.antenna(),
        Icon::Sidebar(is_open) => {
            canvas.line(&[
                (-0.95, -0.75),
                (0.95, -0.75),
                (0.95, 0.75),
                (-0.95, 0.75),
                (-0.95, -0.85),
            ]);
            canvas.line(&[(-0.25, -0.75), (-0.25, 0.75)]);
            if is_open {
                canvas.block((-0.95, -0.75), (-0.25, 0.75), 0.0);
            }
        }
        Icon::Heart(is_filled) => canvas.heart(is_filled),
    }
}

pub const TILE_CORNERS: CornerRadius = CornerRadius::same(3);

/// Stands for the liked songs, which have no cover.
pub fn paint_heart_tile(ui: &Ui, area: Rect, size: f32) {
    let tile = accent(ui).gamma_multiply(0.2);
    ui.painter().rect_filled(area, TILE_CORNERS, tile);
    paint(ui.painter(), Icon::Heart(true), area, size, accent(ui));
}

/// Coordinates run from -1 to 1 in both directions.
struct Canvas<'a> {
    painter: &'a Painter,
    center: Pos2,
    half: f32,
    color: Color32,
}

impl Canvas<'_> {
    fn point(&self, (x, y): (f32, f32)) -> Pos2 {
        self.center + self.half * vec2(x, y)
    }

    fn polygon(&self, corners: &[(f32, f32)], rounding: f32) {
        let corners: Vec<Pos2> = corners.iter().map(|corner| self.point(*corner)).collect();
        let outline = if rounding > 0.0 {
            rounded(&corners, rounding * self.half)
        } else {
            corners
        };
        self.painter
            .add(Shape::convex_polygon(outline, self.color, Stroke::NONE));
    }

    fn block(&self, top_left: (f32, f32), bottom_right: (f32, f32), rounding: f32) {
        self.painter.rect_filled(
            Rect::from_min_max(self.point(top_left), self.point(bottom_right)),
            CornerRadius::from(rounding * self.half),
            self.color,
        );
    }

    fn line(&self, points: &[(f32, f32)]) {
        let points = points.iter().map(|point| self.point(*point)).collect();
        self.stroke(points);
    }

    /// A head with its tip at `tip`, pointing right for 1 and left for -1.
    fn arrow(&self, (x, y): (f32, f32), direction: f32) {
        let back = x - 0.45 * direction;
        self.polygon(&[(x, y), (back, y + 0.35), (back, y - 0.35)], 0.05);
    }

    /// Two of them, to the corners or to the middle.
    fn arrows_across(&self, is_inwards: bool) {
        const OUTER: f32 = 0.85;
        const INNER: f32 = 0.15;
        const HEAD: f32 = 0.55;
        let (tip, end, head) = if is_inwards {
            (INNER, OUTER, HEAD)
        } else {
            (OUTER, INNER, -HEAD)
        };
        for side in [1.0, -1.0] {
            let at = |across: f32, up: f32| (side * across, -side * up);
            self.line(&[at(end, end), at(tip, tip)]);
            self.line(&[at(tip + head, tip), at(tip, tip), at(tip, tip + head)]);
        }
    }

    fn loop_around(&self) {
        for side in [1.0, -1.0] {
            let path = [(-0.9, 0.05), (-0.9, -0.4), (-0.65, -0.65), (0.5, -0.65)];
            self.line(&path.map(|(x, y)| (side * x, side * y)));
            self.arrow((side * 0.9, side * -0.65), side);
        }
    }

    /// In pieces, because only shapes without dents can be filled.
    fn star(&self) {
        const POINTS: u8 = 5;
        const DENT: f32 = 0.45;
        // Its lowest points sit above the bottom, so it is moved down a little.
        let corner = |step: u8, radius: f32| {
            let angle = TAU * f32::from(step) / f32::from(2 * POINTS);
            (radius * angle.sin(), 0.1 - radius * angle.cos())
        };
        let dents: Vec<_> = (0..POINTS).map(|i| corner(2 * i + 1, DENT)).collect();
        // Covers the seams between the points.
        self.polygon(&dents, 0.0);
        for point in 0..POINTS {
            let step = 2 * point;
            let before = corner(step + 2 * POINTS - 1, DENT);
            self.polygon(
                &[
                    (0.0, 0.1),
                    before,
                    corner(step, 1.05),
                    corner(step + 1, DENT),
                ],
                0.0,
            );
        }
    }

    fn heart(&self, is_filled: bool) {
        const STEPS: u8 = 14;
        const DENT: (f32, f32) = (0.0, -0.35);
        const TIP: (f32, f32) = (0.0, 0.92);
        // Around the right side, to where a straight line leads to the tip.
        let mut right: Vec<_> = (0..=STEPS)
            .map(|step| {
                let turned = 180.0 + 223.0 * f32::from(step) / f32::from(STEPS);
                let (sin, cos) = turned.to_radians().sin_cos();
                (0.5 + 0.5 * cos, DENT.1 + 0.5 * sin)
            })
            .collect();
        right.push(TIP);
        let left = right.iter().map(|(x, y)| (-x, *y));
        if is_filled {
            // In halves, because only shapes without dents can be filled.
            self.polygon(&left.collect::<Vec<_>>(), 0.0);
            self.polygon(&right, 0.0);
            // Covers the seam between them.
            self.polygon(&[DENT, (0.3, 0.1), TIP, (-0.3, 0.1)], 0.0);
        } else {
            let outline: Vec<_> = right.iter().copied().chain(left.rev()).collect();
            self.line(&outline);
        }
    }

    fn gear(&self) {
        const TEETH: u8 = 8;
        const HOLE_STEPS: u8 = 24;
        let at = |turn: f32, radius: f32| {
            let (sin, cos) = (TAU * turn).sin_cos();
            (radius * cos, radius * sin)
        };
        // Up a tooth, along its top, and down again.
        let tooth = [(-0.3, 0.68), (-0.18, 0.98), (0.18, 0.98), (0.3, 0.68)];
        let outline: Vec<_> = (0..=TEETH)
            .flat_map(|index| {
                tooth.map(|(along, radius)| {
                    at((f32::from(index) + along) / f32::from(TEETH), radius)
                })
            })
            .collect();
        self.line(&outline);
        let hole: Vec<_> = (0..=HOLE_STEPS)
            .map(|step| at(f32::from(step) / f32::from(HOLE_STEPS), 0.3))
            .collect();
        self.line(&hole);
    }

    fn microphone(&self) {
        const STEPS: u8 = 12;
        self.block((-0.36, -1.0), (0.36, 0.3), 0.36);
        let holder: Vec<_> = (0..=STEPS)
            .map(|step| {
                let (sin, cos) = (PI * f32::from(step) / f32::from(STEPS)).sin_cos();
                (0.7 * cos, 0.7 * sin - 0.1)
            })
            .collect();
        self.line(&holder);
        self.line(&[(0.0, 0.6), (0.0, 0.95)]);
        self.line(&[(-0.4, 0.95), (0.4, 0.95)]);
    }

    fn magnifier(&self) {
        const STEPS: u8 = 24;
        let lens: Vec<_> = (0..=STEPS)
            .map(|step| {
                let (sin, cos) = (2.0 * PI * f32::from(step) / f32::from(STEPS)).sin_cos();
                (0.65 * cos - 0.25, 0.65 * sin - 0.25)
            })
            .collect();
        self.line(&lens);
        self.line(&[(0.23, 0.23), (0.9, 0.9)]);
    }

    fn note_beside_lines(&self) {
        self.line(&[(-0.95, -0.75), (0.2, -0.75)]);
        self.line(&[(-0.95, -0.1), (0.2, -0.1)]);
        self.line(&[(-0.95, 0.55), (-0.25, 0.55)]);
        self.dot((0.32, 0.65), 0.28);
        self.line(&[(0.53, 0.65), (0.53, -0.8), (0.95, -0.55)]);
    }

    /// Sends from the top of a mast.
    fn antenna(&self) {
        let top = (0.0, -0.15);
        self.dot(top, 0.24);
        self.block((-0.17, 0.25), (0.17, 1.0), 0.17);
        for radius in [0.53, 0.88] {
            self.arc(top, radius, 0.8 * PI, 2.2 * PI);
        }
    }

    fn dot(&self, center: (f32, f32), radius: f32) {
        let radius = radius * self.half;
        self.painter
            .circle_filled(self.point(center), radius, self.color);
    }

    /// Clockwise, from the right.
    fn arc(&self, (x, y): (f32, f32), radius: f32, from: f32, to: f32) {
        const STEPS: u8 = 24;
        let points: Vec<_> = (0..=STEPS)
            .map(|step| {
                let angle = lerp(from..=to, f32::from(step) / f32::from(STEPS));
                (x + radius * angle.cos(), y + radius * angle.sin())
            })
            .collect();
        self.line(&points);
    }

    fn wave(&self, radius: f32) {
        const STEPS: i8 = 6;
        let points = (-STEPS..=STEPS)
            .map(|step| {
                let angle = FRAC_PI_4 * f32::from(step) / f32::from(STEPS);
                self.point((0.1 + radius * angle.cos(), radius * angle.sin()))
            })
            .collect();
        self.stroke(points);
    }

    fn stroke(&self, points: Vec<Pos2>) {
        let stroke = Stroke::new((self.half * 0.2).max(1.2), self.color);
        self.painter.add(Shape::line(points, stroke));
    }
}

/// Swaps each corner for a small curve that starts `radius` away from it.
fn rounded(corners: &[Pos2], radius: f32) -> Vec<Pos2> {
    const STEPS: u8 = 5;
    let count = corners.len();
    let mut outline = Vec::with_capacity(count * usize::from(STEPS + 1));
    for (index, corner) in corners.iter().enumerate() {
        let before = corners[(index + count - 1) % count];
        let after = corners[(index + 1) % count];
        let start = *corner + radius * (before - *corner).normalized();
        let end = *corner + radius * (after - *corner).normalized();
        for step in 0..=STEPS {
            let along = f32::from(step) / f32::from(STEPS);
            outline.push(
                start
                    .lerp(*corner, along)
                    .lerp(corner.lerp(end, along), along),
            );
        }
    }
    outline
}

/// A bare icon that lights up under the pointer. True when pressed.
pub fn button(ui: &mut Ui, icon: Icon, size: f32, name: &str) -> bool {
    let color = ui.visuals().text_color();
    let response = colored_button(ui, icon, size, name, color);
    pressed(ui, &response)
}

/// A button for something that is on or off. True when pressed.
pub fn toggle(ui: &mut Ui, icon: Icon, size: f32, name: &str, on: bool) -> bool {
    let response = toggle_response(ui, icon, size, name, on);
    pressed(ui, &response)
}

/// The same, for buttons that do more than being pressed.
pub fn toggle_response(ui: &mut Ui, icon: Icon, size: f32, name: &str, on: bool) -> Response {
    let color = if on {
        accent(ui)
    } else {
        ui.visuals().weak_text_color()
    };
    colored_button(ui, icon, size, name, color)
}

fn colored_button(ui: &mut Ui, icon: Icon, size: f32, name: &str, color: Color32) -> Response {
    let response = target(ui, Vec2::splat(size + 18.0), name);
    let color = if response.hovered() {
        color.lerp_to_gamma(ui.visuals().strong_text_color(), 0.5)
    } else {
        color
    };
    paint(ui.painter(), icon, response.rect, size, color);
    response
}

/// Without room around it, for the corner of a picture.
pub fn small_button(ui: &mut Ui, icon: Icon, size: f32, name: &str) -> bool {
    let response = target(ui, ui.available_size(), name);
    let color = if response.hovered() {
        accent(ui)
    } else {
        ui.visuals().strong_text_color()
    };
    paint(ui.painter(), icon, response.rect, size, color);
    pressed(ui, &response)
}

/// The one button that stands out: a disc in the colour of titles. True when pressed.
pub fn main_button(ui: &mut Ui, icon: Icon, name: &str) -> bool {
    const RADIUS: f32 = 19.0;
    let response = target(ui, Vec2::splat(2.0 * RADIUS + 4.0), name);
    let area = response.rect;
    let grown = if response.hovered() { 1.5 } else { 0.0 };
    let disc = ui.visuals().strong_text_color();
    ui.painter()
        .circle_filled(area.center(), RADIUS + grown, disc);
    // A triangle's weight sits left of its middle.
    let nudge = if matches!(icon, Icon::Play) { 1.0 } else { 0.0 };
    let area = area.translate(vec2(nudge, 0.0));
    paint(ui.painter(), icon, area, 16.0, ui.visuals().panel_fill);
    pressed(ui, &response)
}

fn target(ui: &mut Ui, size: Vec2, name: &str) -> Response {
    let (_, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    paint_focus(ui, &response);
    response.on_hover_text(name)
}

#[cfg(test)]
mod tests {
    use eframe::egui::pos2;

    use super::*;

    #[test]
    fn rounding_stays_inside_the_corners() {
        let square = [
            pos2(0.0, 0.0),
            pos2(10.0, 0.0),
            pos2(10.0, 10.0),
            pos2(0.0, 10.0),
        ];
        let outline = rounded(&square, 2.0);
        let bounds = Rect::from_min_max(square[0], square[2]);
        assert!(outline.iter().all(|point| bounds.contains(*point)));
        assert!(square.iter().all(|corner| !outline.contains(corner)));
    }
}
