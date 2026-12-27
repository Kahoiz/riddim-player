//! The playing song as a record, with its cover or that of its playlist as the
//! label.

mod change;
mod heart;
mod metal;
mod pattern;
mod pickup;
mod platter;
mod surface;

use std::{f32::consts::TAU, ops::Range, time::Duration};

use eframe::egui::{
    Color32, Context, Id, Mesh, Pos2, Rect, Shape, Stroke, TextureFilter, TextureHandle, TextureId,
    TextureOptions, Ui, Vec2, epaint::Vertex, pos2,
};

use serde::{Deserialize, Serialize};

use crate::{model::Track, widgets::accent};

pub use change::Change;
use change::Disc;
pub use pickup::Pickup;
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
/// Of what is drawn as round.
const CORNERS: u32 = 96;
/// Where the covers of a collage lie, counted as `Record::quarter_ring` does.
const QUARTERS: [u32; 4] = [2, 3, 1, 0];
const NO_COVER: Color32 = Color32::from_gray(38);
/// The small record would flicker as it turns without the mipmaps.
const SURFACE: TextureOptions = TextureOptions {
    mipmap_mode: Some(TextureFilter::Linear),
    ..TextureOptions::LINEAR
};

/// In pixels, each way.
const SAMPLE_SIZE: usize = 64;

/// Every finish in the colors of `look`, beside each other.
pub fn samples(context: &Context, look: Look) -> TextureHandle {
    type Samples = ((VinylColor, VinylColor), TextureHandle);
    let id = Id::unique("vinyl samples");
    let colors = (look.color, look.second);
    let kept: Option<Samples> = context.data(|data| data.get_temp(id));
    if let Some((_, samples)) = kept.filter(|(made_for, _)| *made_for == colors) {
        return samples;
    }
    let samples = context.load_texture("vinyl samples", look.samples(SAMPLE_SIZE), SURFACE);
    context.data_mut(|data| data.insert_temp::<Samples>(id, (colors, samples.clone())));
    samples
}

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

/// What is on the label.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum LabelPicture {
    #[default]
    Album,
    /// So that the record stays the same from song to song. Songs from no
    /// playlist have the cover of their album.
    Playlist,
}

/// `None` is for a picture that is missing. The others are kept as long as the
/// record is drawn.
#[derive(Clone)]
pub enum Label {
    Picture(Option<TextureHandle>),
    /// In the order they are read.
    Collage([Option<TextureHandle>; 4]),
}

#[derive(Default)]
pub struct Vinyl {
    /// How far the record has turned.
    angle: f32,
    surface: Option<(Look, TextureHandle)>,
    /// In the colour it was made for.
    heart: Option<(Color32, TextureHandle)>,
    /// Of the last two records, as a change shows both. The latest is last.
    rolled: Vec<Rolled>,
    /// What was drawn last.
    shown: Option<Side>,
    changing: Option<Changing>,
    pub pickup: Pickup,
}

/// Of a record, as it is seen from above.
#[derive(Clone)]
struct Side {
    look: Look,
    /// Kept as long as it is drawn.
    surface: TextureHandle,
    label: Label,
}

struct Changing {
    change: Change,
    from: Side,
    /// In seconds.
    until_landed: f32,
}

/// A random look, and what it was first for.
struct Rolled {
    song: Track,
    /// If its picture is on the label.
    playlist: Option<String>,
    look: Look,
}

impl Vinyl {
    /// From what is shown to what comes next. `false` if it is too early for
    /// that, or too late to begin with it.
    pub fn change(&mut self, change: Change, until_landed: f32) -> bool {
        if let Some(changing) = &mut self.changing
            && !Change::is_early(until_landed)
        {
            changing.until_landed = until_landed;
            return true;
        }
        let from = self.shown.clone().filter(|_| Change::begins(until_landed));
        self.changing = from.map(|from| Changing {
            change,
            from,
            until_landed,
        });
        self.changing.is_some()
    }

    #[cfg(test)]
    pub fn is_changing(&self) -> bool {
        self.changing.is_some()
    }

    pub fn end_change(&mut self) {
        self.changing = None;
    }

    pub fn show(&mut self, ui: &Ui, area: Rect, look: Look, label: Label, playing: bool) {
        let changing = self.changing.as_ref();
        let pose = changing.map(|changing| changing.change.pose(changing.until_landed));
        let is_in_place = changing.is_none_or(|changing| changing.until_landed <= 0.0);
        let turns = playing && is_in_place;
        let speed =
            ui.ctx()
                .animate_bool_with_time(Id::unique("vinyl"), turns, SECONDS_TO_FULL_SPEED);
        // A frame after a long wait must not make the record jump.
        let elapsed = ui.input(|input| input.stable_dt).min(0.1);
        self.angle = (self.angle + speed * elapsed * TAU / SECONDS_PER_TURN) % TAU;
        if playing {
            // A change is too fast to leave out frames.
            let wait = if is_in_place { FRAME } else { Duration::ZERO };
            ui.ctx().request_repaint_after(wait);
        }
        let side = Side {
            look,
            surface: self.surface(ui, look),
            label,
        };
        let mut record = Record {
            center: area.center(),
            radius: area.size().min_elem() / 2.0,
            angle: self.angle,
        };
        if let Some(pose) = pose {
            let opacity = pose.opacity_below;
            platter::paint(ui, record.center, record.radius, self.angle, opacity);
        }
        platter::paint_pin(ui, record.center, record.radius);
        if let Some(pose) = pose {
            // Out at the left edge of the window.
            let way = area.right() - ui.clip_rect().left() + 0.2 * record.radius;
            record.center = pose.center(record.center, record.radius, way);
            pose.paint_shadow(ui.painter(), record.center, record.radius);
            record.radius *= pose.growth();
            let from = self.changing.as_ref().map(|changing| &changing.from);
            let seen = from.filter(|_| !pose.is_next).unwrap_or(&side);
            let disc = Disc {
                center: record.center,
                radius: record.radius,
                edge: seen.look.color.color().blend(seen.look.groove(0.14)),
            };
            ui.painter().extend(pose.turned(record.shapes(seen), disc));
        } else {
            ui.painter().extend(record.shapes(&side));
        }
        self.shown = Some(side);
    }

    /// The same for every song on an album, until two others have played.
    /// Of a playlist when its picture is on the label.
    pub fn random_look(&mut self, song: &Track, playlist: Option<&str>) -> Look {
        let known = self.rolled.iter().position(|rolled| {
            rolled.playlist.as_deref() == playlist
                && (playlist.is_some() || song.is_on_album_of(&rolled.song))
        });
        let rolled = known.map(|index| self.rolled.remove(index));
        let rolled = rolled.unwrap_or_else(|| Rolled {
            song: song.clone(),
            playlist: playlist.map(str::to_owned),
            look: Look::random_other_than(self.rolled.last().map(|rolled| rolled.look)),
        });
        let look = rolled.look;
        self.rolled.push(rolled);
        if self.rolled.len() > 2 {
            self.rolled.remove(0);
        }
        look
    }

    /// For the label while Liked Songs plays.
    pub fn heart(&mut self, ui: &Ui) -> TextureHandle {
        let color = accent(ui);
        if let Some((made_for, texture)) = &self.heart
            && *made_for == color
        {
            return texture.clone();
        }
        let texture = ui
            .ctx()
            .load_texture("vinyl heart", heart::image(color), SURFACE);
        self.heart = Some((color, texture.clone()));
        texture
    }

    fn surface(&mut self, ui: &Ui, look: Look) -> TextureHandle {
        if let Some((made_for, texture)) = &self.surface
            && *made_for == look
        {
            return texture.clone();
        }
        let texture = ui.ctx().load_texture("vinyl", look.image(), SURFACE);
        self.surface = Some((look, texture.clone()));
        texture
    }
}

struct Record {
    center: Pos2,
    radius: f32,
    angle: f32,
}

impl Record {
    /// There is nothing in the hole, so the pin behind the record shows.
    fn shapes(&self, side: &Side) -> Vec<Shape> {
        let look = side.look;
        let mut shapes = Vec::new();
        // Its width is outside of its radius.
        let circle = |radius: f32, width: f32, color: Color32| {
            Shape::circle_stroke(self.center, radius, Stroke::new(width, color))
        };
        let edge = self.radius - 1.0;
        let label = LABEL * self.radius;
        let hole = HOLE * self.radius;

        shapes.push(self.ring((label, edge), edge, side.surface.id()));
        shapes.extend(self.grooves(look, circle));
        if look.shine() > 0 {
            for direction in [-0.8, -0.8 + TAU / 2.0] {
                shapes.push(self.shine(direction, look.shine()));
            }
        }
        let covers = match &side.label {
            Label::Picture(cover) => std::slice::from_ref(cover),
            Label::Collage(covers) => covers.as_slice(),
        };
        if covers.iter().any(Option::is_none) {
            shapes.push(circle(hole, label - hole, NO_COVER));
        }
        match &side.label {
            Label::Picture(Some(cover)) => {
                shapes.push(self.ring((hole, label), label, cover.id()));
            }
            Label::Picture(None) => {}
            Label::Collage(covers) => {
                for (quarter, cover) in QUARTERS.into_iter().zip(covers) {
                    if let Some(cover) = cover {
                        shapes.push(self.quarter_ring((hole, label), quarter, cover.id()));
                    }
                }
            }
        }
        // These hide the hard edges of the pictures.
        shapes.push(circle(edge - 0.5, 1.0, look.groove(0.25)));
        shapes.push(circle(label - 0.5, 1.5, look.groove(0.15)));
        shapes.push(circle(hole, 1.0, look.groove(0.25)));
        shapes
    }

    fn grooves(&self, look: Look, circle: impl Fn(f32, f32, Color32) -> Shape) -> Vec<Shape> {
        let mut shapes = Vec::new();
        let fine = look.groove(0.1).gamma_multiply(0.7);
        let mut groove = FIRST_GROOVE * self.radius;
        while groove < LAST_GROOVE * self.radius {
            shapes.push(circle(groove, 0.6, fine));
            groove += GROOVE_DISTANCE;
        }
        for gap in GAPS {
            shapes.push(circle(gap * self.radius, 1.2, look.groove(0.25)));
        }
        shapes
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
    fn ring(&self, edges: (f32, f32), picture_radius: f32, picture: TextureId) -> Shape {
        let in_picture = |place: Vec2| pos2(0.5, 0.5) + 0.5 * place / picture_radius;
        self.part_of_ring(edges, 0..CORNERS, picture, in_picture)
    }

    /// The same for a picture that fills one quarter, which are counted the way
    /// the record turns, from the right below.
    fn quarter_ring(&self, edges: (f32, f32), quarter: u32, picture: TextureId) -> Shape {
        let corners = CORNERS / 4;
        let middle = Vec2::angled(TAU * (quarter as f32 + 0.5) / 4.0);
        let first = pos2(
            if middle.x > 0.0 { 0.0 } else { 1.0 },
            if middle.y > 0.0 { 0.0 } else { 1.0 },
        );
        let corners = quarter * corners..(quarter + 1) * corners;
        self.part_of_ring(edges, corners, picture, |place| first + place / edges.1)
    }

    /// `in_picture` is for places from the middle of a record that has not turned.
    fn part_of_ring(
        &self,
        (inner, outer): (f32, f32),
        corners: Range<u32>,
        picture: TextureId,
        in_picture: impl Fn(Vec2) -> Pos2,
    ) -> Shape {
        let mut mesh = Mesh::with_texture(picture);
        for corner in corners.start..=corners.end {
            let direction = TAU * corner as f32 / CORNERS as f32;
            for distance in [inner, outer] {
                mesh.vertices.push(Vertex {
                    pos: self.center + distance * Vec2::angled(direction + self.angle),
                    uv: in_picture(distance * Vec2::angled(direction)),
                    color: Color32::WHITE,
                });
            }
        }
        for corner in 0..corners.end - corners.start {
            let (here, next) = (2 * corner, 2 * (corner + 1));
            mesh.add_triangle(here, here + 1, next);
            mesh.add_triangle(here + 1, next, next + 1);
        }
        Shape::mesh(mesh)
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{ColorImage, RawInput, epaint::Primitive, vec2};

    use super::*;
    use crate::model::{Links, List};

    fn is_painted(place: Pos2, mut paint: impl FnMut(&Ui)) -> bool {
        let context = Context::default();
        let mut output = context.run_ui(RawInput::default(), |ui| paint(ui));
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
            let first = vinyl.random_look(&song("a", "Hits", Some("one")), None);
            assert_eq!(
                vinyl.random_look(&song("b", "Hits", Some("one")), None),
                first
            );
            assert_eq!(vinyl.random_look(&song("b", "Hits", None), None), first);
            let second = vinyl.random_look(&song("c", "Hits", Some("two")), None);
            assert_ne!(second, first, "another album with the same name");
            let playlist = vinyl.random_look(&song("c", "Hits", Some("two")), Some("mix"));
            assert_ne!(playlist, second);
            let other_album = song("a", "Hits", Some("one"));
            assert_eq!(vinyl.random_look(&other_album, Some("mix")), playlist);
            assert_ne!(vinyl.random_look(&other_album, Some("new")), playlist);
        }
    }

    #[test]
    fn two_records_that_change_places_keep_their_random_looks() {
        let song = |album: &str| Track {
            album: album.into(),
            ..Track::default()
        };
        let mut vinyl = Vinyl::default();
        // Often, as a look that comes twice in a row is rare.
        for _ in 0..200 {
            let taken_off = vinyl.random_look(&song("Blue"), None);
            let put_on = vinyl.random_look(&song("Red"), None);
            assert_eq!(vinyl.random_look(&song("Blue"), None), taken_off);
            assert_eq!(vinyl.random_look(&song("Red"), None), put_on);
        }
    }

    #[test]
    fn a_record_that_is_taken_off_keeps_its_label() {
        let context = Context::default();
        let mut vinyl = Vinyl::default();
        let show = |vinyl: &mut Vinyl, label: Label| {
            let mut output = context.run_ui(RawInput::default(), |ui| {
                let area = Rect::from_center_size(CENTER, Vec2::splat(200.0));
                vinyl.show(ui, area, Look::default(), label.clone(), true);
            });
            output.textures_delta.clear();
        };
        let cover = context.load_texture("cover", ColorImage::example(), SURFACE);
        let id = cover.id();
        show(&mut vinyl, Label::Picture(Some(cover)));
        let is_there = || context.tex_manager().read().meta(id).is_some();
        assert!(vinyl.change(Change::Swap, 3.0));
        for _ in 0..3 {
            show(&mut vinyl, Label::Picture(None));
            assert!(is_there(), "although nothing else has it any more");
        }
        vinyl.end_change();
        show(&mut vinyl, Label::Picture(None));
        assert!(!is_there());
    }

    #[test]
    fn a_collage_has_each_cover_in_its_quarter() {
        let record = Record {
            center: CENTER,
            radius: 100.0,
            angle: 0.0,
        };
        let places = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)];
        for (quarter, (x, y)) in QUARTERS.into_iter().zip(places) {
            let ring = record.quarter_ring((7.0, 60.0), quarter, TextureId::User(1));
            let Shape::Mesh(mesh) = ring else {
                panic!("it has no picture");
            };
            for vertex in &mesh.vertices {
                let from_middle = vertex.pos - CENTER;
                assert!(from_middle.x * x > -0.01 && from_middle.y * y > -0.01);
                // The corner of the picture at the middle of the record.
                let corner = pos2(
                    if x > 0.0 { 0.0 } else { 1.0 },
                    if y > 0.0 { 0.0 } else { 1.0 },
                );
                assert!((corner + from_middle / 60.0 - vertex.uv).length() < 0.01);
            }
        }
    }

    #[test]
    fn the_hole_goes_all_the_way_through() {
        let context = Context::default();
        let cover = context.load_texture("cover", ColorImage::example(), SURFACE);
        let cover = || Some(cover.clone());
        for finish in Finish::ALL {
            let look = Look {
                finish,
                ..Look::default()
            };
            for label in [
                Label::Picture(None),
                Label::Picture(cover()),
                Label::Collage([None, cover(), cover(), cover()]),
            ] {
                let record = Record {
                    center: CENTER,
                    radius: 100.0,
                    angle: 0.0,
                };
                let is_covered = |from_center: Vec2| {
                    is_painted(CENTER + from_center, |ui| {
                        let side = Side {
                            look,
                            surface: Vinyl::default().surface(ui, look),
                            label: label.clone(),
                        };
                        ui.painter().extend(record.shapes(&side));
                    })
                };
                assert!(!is_covered(vec2(0.3, 0.2)));
                assert!(!is_covered(vec2(4.0, 1.0)));
                assert!(is_covered(vec2(-30.0, -1.0)));
                assert!(is_covered(vec2(80.0, 1.0)));
            }
        }
    }

    #[test]
    fn the_pin_is_seen_through_the_hole() {
        let mut vinyl = Vinyl::default();
        let mut is_seen = |begins_change: bool| {
            is_painted(CENTER + vec2(0.3, 0.2), |ui| {
                if begins_change {
                    assert!(vinyl.change(Change::Swap, 3.0));
                }
                let area = Rect::from_center_size(CENTER, Vec2::splat(200.0));
                vinyl.show(ui, area, Look::default(), Label::Picture(None), true);
            })
        };
        assert!(is_seen(false), "while the record lies there");
        assert!(is_seen(true), "before the platter is seen");
    }
}
