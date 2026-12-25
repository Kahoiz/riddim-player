//! The playing song as a record, with its cover as the label.

mod surface;

use std::{f32::consts::TAU, time::Duration};

use eframe::egui::{
    Color32, Id, Mesh, Painter, Pos2, Rect, Shape, Stroke, TextureFilter, TextureHandle, TextureId,
    TextureOptions, Ui, Vec2, epaint::Vertex, pos2,
};

use serde::{Deserialize, Serialize};

use crate::model::Track;

pub use surface::{Finish, Look, VinylColor};

/// Slower than a real one, so the cover can still be seen.
const SECONDS_PER_TURN: f32 = 4.0;
const SECONDS_TO_FULL_SPEED: f32 = 0.7;
/// Every other frame of a 144 Hz screen.
const FRAME: Duration = Duration::from_millis(13);

// All of the record's radius.
const HOLE: f32 = 0.07;
const LABEL: f32 = 0.62;
/// Between the label and these the record is smooth.
const FIRST_GROOVE: f32 = 0.67;
const LAST_GROOVE: f32 = 0.97;
/// Where one song ends and the next begins.
const GAPS: [f32; 3] = [0.75, 0.83, 0.91];

/// In points, however large the record is.
const GROOVE_DISTANCE: f32 = 2.4;
const NO_COVER: Color32 = Color32::from_gray(38);
/// The small record would flicker as it turns without the mipmaps.
const SURFACE: TextureOptions = TextureOptions {
    mipmap_mode: Some(TextureFilter::Linear),
    ..TextureOptions::LINEAR
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Place {
    /// Small, beside the name of the song.
    #[default]
    Player,
    /// Large, below the lists.
    Sidebar,
    /// There is no record, only the cover in the player.
    Off,
}

#[derive(Default)]
pub struct Vinyl {
    /// How far the record has turned.
    angle: f32,
    surface: Option<(Look, TextureHandle)>,
    /// A random look, and the song it was first for.
    rolled: Option<(Track, Look)>,
}

impl Vinyl {
    pub fn show(
        &mut self,
        ui: &Ui,
        area: Rect,
        look: Look,
        cover: Option<TextureId>,
        playing: bool,
    ) {
        let speed =
            ui.ctx()
                .animate_bool_with_time(Id::unique("vinyl"), playing, SECONDS_TO_FULL_SPEED);
        // A frame after a long wait must not make the record jump.
        let elapsed = ui.input(|input| input.stable_dt).min(0.1);
        self.angle = (self.angle + speed * elapsed * TAU / SECONDS_PER_TURN) % TAU;
        if playing {
            ui.ctx().request_repaint_after(FRAME);
        }
        let surface = self.surface(ui, look);
        let record = Record {
            center: area.center(),
            radius: area.size().min_elem() / 2.0,
            angle: self.angle,
        };
        record.paint(ui.painter(), look, surface, cover);
    }

    /// The same for every song on an album, until one from another album plays.
    pub fn random_look(&mut self, song: &Track) -> Look {
        let last = self.rolled.as_ref();
        if let Some((rolled_for, look)) = last
            && song.is_on_album_of(rolled_for)
        {
            return *look;
        }
        let look = Look::random_other_than(last.map(|(_, look)| *look));
        self.rolled = Some((song.clone(), look));
        look
    }

    fn surface(&mut self, ui: &Ui, look: Look) -> TextureId {
        if let Some((made_for, texture)) = &self.surface
            && *made_for == look
        {
            return texture.id();
        }
        let texture = ui.ctx().load_texture("vinyl", look.image(), SURFACE);
        let id = texture.id();
        self.surface = Some((look, texture));
        id
    }
}

struct Record {
    center: Pos2,
    radius: f32,
    angle: f32,
}

impl Record {
    /// Nothing is painted in the hole, so what is behind the record shows.
    fn paint(&self, painter: &Painter, look: Look, surface: TextureId, cover: Option<TextureId>) {
        // Its width is outside of its radius.
        let circle = |radius: f32, width: f32, color: Color32| {
            painter.circle_stroke(self.center, radius, Stroke::new(width, color));
        };
        let edge = self.radius - 1.0;
        let label = LABEL * self.radius;
        let hole = HOLE * self.radius;

        painter.add(self.ring((label, edge), edge, surface));
        self.grooves(look, circle);
        if look.shine() > 0 {
            for direction in [-0.8, -0.8 + TAU / 2.0] {
                painter.add(self.shine(direction, look.shine()));
            }
        }
        match cover {
            Some(cover) => {
                painter.add(self.ring((hole, label), label, cover));
            }
            None => circle(hole, label - hole, NO_COVER),
        }
        // These hide the hard edges of the pictures.
        circle(edge - 0.5, 1.0, look.groove(0.25));
        circle(label - 0.5, 1.5, look.groove(0.15));
        circle(hole, 1.0, look.groove(0.25));
    }

    fn grooves(&self, look: Look, circle: impl Fn(f32, f32, Color32)) {
        let fine = look.groove(0.1).gamma_multiply(0.7);
        let mut groove = FIRST_GROOVE * self.radius;
        while groove < LAST_GROOVE * self.radius {
            circle(groove, 0.6, fine);
            groove += GROOVE_DISTANCE;
        }
        for gap in GAPS {
            circle(gap * self.radius, 1.2, look.groove(0.25));
        }
    }

    /// Light on the grooves. It stays put while the record turns.
    fn shine(&self, direction: f32, strength: u8) -> Shape {
        const HALF_WIDTH: f32 = 0.35;
        let mut mesh = Mesh::default();
        for (turn, strength) in [(-HALF_WIDTH, 0), (0.0, strength), (HALF_WIDTH, 0)] {
            let outwards = Vec2::angled(direction + turn);
            let light = Color32::from_white_alpha(strength);
            let inner = self.center + LABEL * self.radius * outwards;
            mesh.colored_vertex(inner, light.gamma_multiply(LABEL));
            mesh.colored_vertex(self.center + (self.radius - 1.0) * outwards, light);
        }
        for corner in [0, 2] {
            mesh.add_triangle(corner, corner + 1, corner + 2);
            mesh.add_triangle(corner + 1, corner + 2, corner + 3);
        }
        Shape::mesh(mesh)
    }

    /// The part of a round picture between two distances from its middle.
    fn ring(&self, (inner, outer): (f32, f32), picture_radius: f32, picture: TextureId) -> Shape {
        const CORNERS: u32 = 96;
        let mut mesh = Mesh::with_texture(picture);
        for corner in 0..CORNERS {
            let direction = TAU * corner as f32 / CORNERS as f32;
            for distance in [inner, outer] {
                let in_picture = 0.5 * distance / picture_radius * Vec2::angled(direction);
                mesh.vertices.push(Vertex {
                    pos: self.center + distance * Vec2::angled(direction + self.angle),
                    uv: pos2(0.5, 0.5) + in_picture,
                    color: Color32::WHITE,
                });
            }
        }
        for corner in 0..CORNERS {
            let (here, next) = (2 * corner, 2 * ((corner + 1) % CORNERS));
            mesh.add_triangle(here, here + 1, next);
            mesh.add_triangle(here + 1, next, next + 1);
        }
        Shape::mesh(mesh)
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Context, RawInput, epaint::Primitive, vec2};

    use super::*;
    use crate::model::{Links, List};

    /// Whether anything is painted at `place` when a record 200 points wide is
    /// around `CENTER`.
    fn is_painted(place: Pos2, look: Look, cover: Option<TextureId>) -> bool {
        let context = Context::default();
        let mut vinyl = Vinyl::default();
        let mut output = context.run_ui(RawInput::default(), |ui| {
            let area = Rect::from_center_size(CENTER, Vec2::splat(200.0));
            vinyl.show(ui, area, look, cover, false);
        });
        output.textures_delta.clear();
        let shapes = context.tessellate(output.shapes, 1.0);
        shapes.iter().any(|shape| {
            let Primitive::Mesh(mesh) = &shape.primitive else {
                return false;
            };
            mesh.indices.chunks(3).any(|corners| {
                let corners = [0, 1, 2].map(|corner| mesh.vertices[corners[corner] as usize].pos);
                contains(corners, place)
            })
        })
    }

    const CENTER: Pos2 = pos2(150.0, 150.0);

    fn contains(corners: [Pos2; 3], place: Pos2) -> bool {
        let side = |from: usize, to: usize| {
            let along = corners[to] - corners[from];
            let towards = place - corners[from];
            along.x * towards.y - along.y * towards.x
        };
        let sides = [side(0, 1), side(1, 2), side(2, 0)];
        sides.iter().all(|side| *side > 0.0) || sides.iter().all(|side| *side < 0.0)
    }

    #[test]
    fn a_random_look_stays_for_the_whole_album() {
        let song = |uri: &str, album: &str, album_uri: Option<&str>| Track {
            uri: uri.into(),
            album: album.into(),
            links: album_uri.map(|uri| Links {
                album: List {
                    uri: uri.into(),
                    name: album.into(),
                },
                ..Links::default()
            }),
            ..Track::default()
        };
        let mut vinyl = Vinyl::default();
        // Often, as a look that comes twice in a row is rare.
        for _ in 0..200 {
            let first = vinyl.random_look(&song("a", "Hits", Some("one")));
            assert_eq!(vinyl.random_look(&song("b", "Hits", Some("one"))), first);
            assert_eq!(vinyl.random_look(&song("b", "Hits", None)), first);
            let second = vinyl.random_look(&song("c", "Hits", Some("two")));
            assert_ne!(second, first, "another album with the same name");
        }
    }

    #[test]
    fn the_hole_goes_all_the_way_through() {
        for finish in Finish::ALL {
            let look = Look {
                finish,
                ..Look::default()
            };
            for cover in [None, Some(TextureId::User(1))] {
                assert!(!is_painted(CENTER + vec2(0.3, 0.2), look, cover));
                assert!(!is_painted(CENTER + vec2(4.0, 1.0), look, cover));
                assert!(is_painted(CENTER + vec2(30.0, 1.0), look, cover));
                assert!(is_painted(CENTER + vec2(80.0, 1.0), look, cover));
            }
        }
    }
}
