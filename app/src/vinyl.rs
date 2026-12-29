//! The playing song as a record, with its cover or that of its playlist as the
//! label.

mod change;
mod heart;
mod metal;
mod pattern;
mod pickup;
mod platter;
mod surface;

use std::{
    f32::consts::{PI, TAU},
    ops::{Range, RangeInclusive},
    sync::LazyLock,
    time::Duration,
};

use eframe::egui::{
    Color32, Context, Id, Mesh, Pos2, Rect, Shape, Stroke, TextureFilter, TextureHandle, TextureId,
    TextureOptions, Ui, Vec2, epaint::Vertex, lerp, pos2,
};

use serde::{Deserialize, Serialize};

use crate::{model::Track, widgets::accent};

pub use change::Change;
use change::Disc;
pub use pickup::{Held, Pickup};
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
/// On a record that is worn all the way.
const MOST_SCUFFS: u8 = 18;
/// Of 255. How much one darkens or lightens the record below it.
const SCUFF_STRENGTH: u8 = 46;
/// In points.
const SCUFF_WIDTH: f32 = 0.9;
/// How far around the record one goes, in radians.
const SCUFF_SWEEP: RangeInclusive<f32> = 0.12..=0.7;
/// Of the radius.
const SCUFF_DRIFT: f32 = 0.03;
/// The share of them that cross the grooves instead of following them.
const SCUFFS_ACROSS: f32 = 0.35;
/// The share of them that are on the label.
const SCUFFS_ON_LABEL: f32 = 0.2;
/// How far around the record one that crosses gets at most, in radians.
const SCUFF_TURN: f32 = 0.3;
const SCUFF_STEP: f32 = 0.07;
/// Of a scratch that crosses the grooves.
const STEPS_ACROSS: u32 = 4;
/// Of what is drawn as round.
const CORNERS: u32 = 96;
/// Where they point on a record that has not turned. The last is the first
/// again. They are the same on every frame.
static CORNER_DIRECTIONS: LazyLock<Vec<Vec2>> = LazyLock::new(|| {
    let corners = (0..=CORNERS).map(|corner| TAU * corner as f32 / CORNERS as f32);
    corners.map(Vec2::angled).collect()
});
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
    /// Of the record they were rolled for.
    scuffs: Option<((Look, Wear), Scuffs)>,
    /// In the colour it was made for.
    heart: Option<(Color32, TextureHandle)>,
    /// Of the last two records, as a change shows both. The latest is last.
    rolled: Vec<Rolled>,
    /// What was drawn last.
    shown: Option<Side>,
    changing: Option<Changing>,
    pub pickup: Pickup,
}

/// What many plays have done to a record.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wear {
    /// From 0 for a record that looks new to 1.
    pub amount: f32,
    /// Another one puts the scratches elsewhere.
    pub seed: u64,
}

/// Where a scratch lies.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Grooves,
    Label,
}

/// A thin band along `line`, in the color each of its points has.
fn streak(mesh: &mut Mesh, line: &[Pos2], colors: &[Color32]) {
    for (index, (point, color)) in line.iter().zip(colors).enumerate() {
        let before = line[index.saturating_sub(1)];
        let after = line[(index + 1).min(line.len() - 1)];
        let aside = (SCUFF_WIDTH / 2.0) * (after - before).normalized().rot90();
        let first = mesh.vertices.len() as u32;
        mesh.colored_vertex(*point - aside, *color);
        mesh.colored_vertex(*point + aside, *color);
        if index > 0 {
            mesh.add_triangle(first - 2, first - 1, first);
            mesh.add_triangle(first - 1, first, first + 1);
        }
    }
}

/// `color` for each point of a line, faint at both ends.
fn faded(color: Color32, points: usize) -> Vec<Color32> {
    let last = points.saturating_sub(1).max(1);
    let shares = (0..points).map(|index| index as f32 / last as f32);
    shares
        .map(|share| color.gamma_multiply((PI * share).sin().max(0.15)))
        .collect()
}

/// Fine scratches, more of them the more a record is worn: most follow the
/// grooves, some cross them, and some are on the label. All of this stays the
/// same while the record turns, so it is rolled once and not on every frame.
#[derive(Default)]
struct Scuffs {
    grooves: Vec<Scratch>,
    label: Vec<Scratch>,
}

struct Scratch {
    line: Line,
    /// Of each of its points.
    colors: Vec<Color32>,
}

/// On a record that has not turned. Distances from the middle are shares of
/// the radius, and directions are in radians.
enum Line {
    /// Around the middle, as the needle goes, but drifting a little towards the
    /// edge or away from it.
    Along {
        start: f32,
        /// How far from the middle each point is, and how far around from the
        /// first.
        points: Vec<(f32, f32)>,
    },
    /// Straight from one distance from the middle to another.
    Across {
        start: f32,
        turn: f32,
        ends: [f32; 2],
    },
}

impl Scuffs {
    /// Those in `kept` if they are of this record, as they are asked for on
    /// every frame.
    fn kept(kept: &mut Option<((Look, Wear), Self)>, look: Look, wear: Wear) -> &Self {
        let same = kept
            .take()
            .filter(|(made_for, _)| *made_for == (look, wear));
        let (_, scuffs) =
            kept.insert(same.unwrap_or_else(|| ((look, wear), Self::roll(look, wear))));
        scuffs
    }

    fn roll(look: Look, wear: Wear) -> Self {
        let count = (wear.amount.clamp(0.0, 1.0) * MOST_SCUFFS as f32).round() as u64;
        let mut scuffs = Self::default();
        for scuff in 0..count {
            let mut random = Noise(wear.seed ^ (scuff + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let part = if random.next() < SCUFFS_ON_LABEL {
                Part::Label
            } else {
                Part::Grooves
            };
            let crosses = random.next() < SCUFFS_ACROSS;
            let (within, color, on) = match part {
                Part::Grooves => (
                    FIRST_GROOVE..=LAST_GROOVE,
                    look.scratch(SCUFF_STRENGTH),
                    &mut scuffs.grooves,
                ),
                // Paper shows white where it is scratched.
                Part::Label => (
                    HOLE + 0.04..=LABEL - 0.03,
                    Color32::from_white_alpha(SCUFF_STRENGTH),
                    &mut scuffs.label,
                ),
            };
            let line = if crosses {
                Line::across(&mut random, within)
            } else {
                Line::along(&mut random, within)
            };
            let colors = faded(color, line.points());
            on.push(Scratch { line, colors });
        }
        scuffs
    }

    fn on(&self, part: Part) -> &[Scratch] {
        match part {
            Part::Grooves => &self.grooves,
            Part::Label => &self.label,
        }
    }
}

impl Line {
    fn along(random: &mut Noise, within: RangeInclusive<f32>) -> Self {
        let radius = lerp(within.clone(), random.next());
        let start = TAU * random.next();
        let sweep = lerp(SCUFF_SWEEP, random.next());
        let drift = lerp(-SCUFF_DRIFT..=SCUFF_DRIFT, random.next());
        let steps = (sweep / SCUFF_STEP).ceil().max(1.0) as u32;
        let points = (0..=steps).map(|step| {
            let share = step as f32 / steps as f32;
            let distance = (radius + share * drift).clamp(*within.start(), *within.end());
            (distance, share * sweep)
        });
        Self::Along {
            start,
            points: points.collect(),
        }
    }

    fn across(random: &mut Noise, within: RangeInclusive<f32>) -> Self {
        let start = TAU * random.next();
        let turn = lerp(-SCUFF_TURN..=SCUFF_TURN, random.next());
        let ends = [random.next(), random.next()].map(|share| lerp(within.clone(), share));
        Self::Across { start, turn, ends }
    }

    /// How many it is drawn through.
    fn points(&self) -> usize {
        match self {
            Self::Along { points, .. } => points.len(),
            Self::Across { .. } => STEPS_ACROSS as usize + 1,
        }
    }
}

/// Numbers from 0 to 1 that are always the same for the same start.
struct Noise(u64);

impl Noise {
    /// One step of SplitMix64.
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^= mixed >> 31;
        (mixed >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// Of a record, as it is seen from above.
#[derive(Clone)]
struct Side {
    look: Look,
    wear: Wear,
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

    pub fn show(
        &mut self,
        ui: &Ui,
        area: Rect,
        (look, wear): (Look, Wear),
        label: Label,
        playing: bool,
    ) {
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
        // Nobody sees a minimized window turn.
        let is_minimized = ui.input(|input| input.viewport().minimized == Some(true));
        if playing && !is_minimized {
            // A change is too fast to leave out frames.
            let wait = if is_in_place { FRAME } else { Duration::ZERO };
            ui.ctx().request_repaint_after(wait);
        }
        let side = Side {
            look,
            wear,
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
            let scuffs = Scuffs::kept(&mut self.scuffs, seen.look, seen.wear);
            let shapes = record.shapes_with(seen, scuffs);
            ui.painter().extend(pose.turned(shapes, disc));
        } else {
            let scuffs = Scuffs::kept(&mut self.scuffs, look, wear);
            ui.painter().extend(record.shapes_with(&side, scuffs));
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
    /// With its scratches rolled anew, which only a test can afford.
    #[cfg(test)]
    fn shapes(&self, side: &Side) -> Vec<Shape> {
        self.shapes_with(side, &Scuffs::roll(side.look, side.wear))
    }

    /// There is nothing in the hole, so the pin behind the record shows.
    fn shapes_with(&self, side: &Side, scuffs: &Scuffs) -> Vec<Shape> {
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
        shapes.extend(self.streaks(scuffs.on(Part::Grooves)));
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
        shapes.extend(self.streaks(scuffs.on(Part::Label)));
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

    /// Only those that lie `on` one of the two parts, rolled anew.
    #[cfg(test)]
    fn scuffs(&self, look: Look, wear: Wear, on: Part) -> Option<Shape> {
        self.streaks(Scuffs::roll(look, wear).on(on))
    }

    /// They are a mesh, as that is what a change of the record turns along
    /// with it.
    fn streaks(&self, scratches: &[Scratch]) -> Option<Shape> {
        let mut mesh = Mesh::default();
        let mut line = Vec::new();
        for scratch in scratches {
            self.place(&scratch.line, &mut line);
            streak(&mut mesh, &line, &scratch.colors);
        }
        (!mesh.vertices.is_empty()).then(|| Shape::mesh(mesh))
    }

    /// Where `line` is now that the record has turned. `placed` is used again
    /// for the next line.
    fn place(&self, line: &Line, placed: &mut Vec<Pos2>) {
        placed.clear();
        match line {
            Line::Along { start, points } => {
                let start = self.angle + start;
                placed.extend(points.iter().map(|(distance, around)| {
                    self.center + distance * self.radius * Vec2::angled(start + around)
                }));
            }
            Line::Across { start, turn, ends } => {
                let start = self.angle + start;
                let [from, to] =
                    [(ends[0], start), (ends[1], start + turn)].map(|(distance, direction)| {
                        self.center + distance * self.radius * Vec2::angled(direction)
                    });
                let shares = (0..=STEPS_ACROSS).map(|step| step as f32 / STEPS_ACROSS as f32);
                placed.extend(shares.map(|share| from.lerp(to, share)));
            }
        }
    }

    #[cfg(test)]
    fn line_along(&self, random: &mut Noise, within: RangeInclusive<f32>) -> Vec<Pos2> {
        let mut placed = Vec::new();
        self.place(&Line::along(random, within), &mut placed);
        placed
    }

    #[cfg(test)]
    fn line_across(&self, random: &mut Noise, within: RangeInclusive<f32>) -> Vec<Pos2> {
        let mut placed = Vec::new();
        self.place(&Line::across(random, within), &mut placed);
        placed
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
        let parts = (corners.end - corners.start) as usize;
        mesh.vertices.reserve_exact(2 * (parts + 1));
        mesh.indices.reserve_exact(6 * parts);
        let unturned = CORNER_DIRECTIONS.as_slice();
        for corner in corners.start..=corners.end {
            let direction = TAU * corner as f32 / CORNERS as f32;
            // The same for both edges, so each is worked out once.
            let turned = Vec2::angled(direction + self.angle);
            let unturned = unturned[corner as usize];
            for distance in [inner, outer] {
                mesh.vertices.push(Vertex {
                    pos: self.center + distance * turned,
                    uv: in_picture(distance * unturned),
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
    fn a_worn_record_has_scratches_on_its_grooves_and_its_label() {
        let record = Record {
            center: pos2(200.0, 200.0),
            radius: 100.0,
            angle: 1.0,
        };
        let scuffs = |amount: f32, seed: u64, on: Part| -> Vec<f32> {
            let wear = Wear { amount, seed };
            let Some(shape) = record.scuffs(Look::default(), wear, on) else {
                return Vec::new();
            };
            let Shape::Mesh(mesh) = shape else {
                panic!("a change of the record only turns meshes");
            };
            let from_middle = |vertex: &Vertex| (vertex.pos - record.center).length();
            mesh.vertices.iter().map(from_middle).collect()
        };
        for part in [Part::Grooves, Part::Label] {
            for like_new in [0.0, -1.0, f32::NAN, 0.02] {
                assert!(scuffs(like_new, 7, part).is_empty(), "{like_new}");
            }
        }
        let many = scuffs(1.0, 7, Part::Grooves);
        assert!(scuffs(0.3, 7, Part::Grooves).len() < many.len());
        assert_eq!(scuffs(9.0, 7, Part::Grooves), many, "no worse than worn");
        assert_eq!(scuffs(1.0, 7, Part::Grooves), many, "the same every frame");
        assert_ne!(scuffs(1.0, 8, Part::Grooves), many, "another record");

        let mut on_label = 0;
        for seed in 0..40 {
            let grooves = scuffs(1.0, seed, Part::Grooves);
            let label = scuffs(1.0, seed, Part::Label);
            let within = |places: &[f32], inner: f32, outer: f32| {
                let fits =
                    |place: &f32| (100.0 * inner - 1.0..=100.0 * outer + 1.0).contains(place);
                places.iter().all(fits)
            };
            assert!(within(&grooves, FIRST_GROOVE, LAST_GROOVE), "{seed}");
            assert!(within(&label, HOLE, LABEL), "{seed}");
            assert!(!grooves.is_empty(), "{seed}");
            on_label += usize::from(!label.is_empty());
        }
        assert!(on_label > 30, "most worn records have some: {on_label}");
    }

    /// Every number of a mesh, to tell apart even what compares as equal.
    fn bits(shape: Option<Shape>) -> Vec<u32> {
        let Some(Shape::Mesh(mesh)) = shape else {
            return Vec::new();
        };
        let of_vertex = |vertex: &Vertex| {
            let places = [vertex.pos.x, vertex.pos.y, vertex.uv.x, vertex.uv.y];
            let mut bits = places.map(f32::to_bits).to_vec();
            bits.push(u32::from_le_bytes(vertex.color.to_array()));
            bits
        };
        let vertices = mesh.vertices.iter().flat_map(of_vertex);
        vertices.chain(mesh.indices.iter().copied()).collect()
    }

    /// The scratches as they were drawn when all of it was worked out on
    /// every frame.
    fn scuffs_rolled_every_frame(
        record: &Record,
        look: Look,
        wear: Wear,
        on: Part,
    ) -> Option<Shape> {
        let line_along = |random: &mut Noise, within: RangeInclusive<f32>| -> Vec<Pos2> {
            let radius = lerp(within.clone(), random.next());
            let start = record.angle + TAU * random.next();
            let sweep = lerp(SCUFF_SWEEP, random.next());
            let drift = lerp(-SCUFF_DRIFT..=SCUFF_DRIFT, random.next());
            let steps = (sweep / SCUFF_STEP).ceil().max(1.0) as u32;
            let points = (0..=steps).map(|step| {
                let share = step as f32 / steps as f32;
                let distance = (radius + share * drift).clamp(*within.start(), *within.end());
                record.center + distance * record.radius * Vec2::angled(start + share * sweep)
            });
            points.collect()
        };
        let line_across = |random: &mut Noise, within: RangeInclusive<f32>| -> Vec<Pos2> {
            let start = record.angle + TAU * random.next();
            let turn = lerp(-SCUFF_TURN..=SCUFF_TURN, random.next());
            let ends = [(random.next(), start), (random.next(), start + turn)];
            let [from, to] = ends.map(|(share, direction)| {
                let distance = lerp(within.clone(), share) * record.radius;
                record.center + distance * Vec2::angled(direction)
            });
            let steps = 4;
            let points = (0..=steps).map(|step| from.lerp(to, step as f32 / steps as f32));
            points.collect()
        };
        let streak = |mesh: &mut Mesh, line: &[Pos2], color: Color32| {
            let last = line.len().saturating_sub(1).max(1);
            for (index, point) in line.iter().enumerate() {
                let before = line[index.saturating_sub(1)];
                let after = line[(index + 1).min(line.len() - 1)];
                let aside = (SCUFF_WIDTH / 2.0) * (after - before).normalized().rot90();
                let share = index as f32 / last as f32;
                let color = color.gamma_multiply((PI * share).sin().max(0.15));
                let first = mesh.vertices.len() as u32;
                mesh.colored_vertex(*point - aside, color);
                mesh.colored_vertex(*point + aside, color);
                if index > 0 {
                    mesh.add_triangle(first - 2, first - 1, first);
                    mesh.add_triangle(first - 1, first, first + 1);
                }
            }
        };
        let count = (wear.amount.clamp(0.0, 1.0) * MOST_SCUFFS as f32).round() as u64;
        let mut mesh = Mesh::default();
        for scuff in 0..count {
            let mut random = Noise(wear.seed ^ (scuff + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let part = if random.next() < SCUFFS_ON_LABEL {
                Part::Label
            } else {
                Part::Grooves
            };
            let crosses = random.next() < SCUFFS_ACROSS;
            if part != on {
                continue;
            }
            let (within, color) = match part {
                Part::Grooves => (FIRST_GROOVE..=LAST_GROOVE, look.scratch(SCUFF_STRENGTH)),
                Part::Label => (
                    HOLE + 0.04..=LABEL - 0.03,
                    Color32::from_white_alpha(SCUFF_STRENGTH),
                ),
            };
            let line = if crosses {
                line_across(&mut random, within)
            } else {
                line_along(&mut random, within)
            };
            streak(&mut mesh, &line, color);
        }
        (!mesh.vertices.is_empty()).then(|| Shape::mesh(mesh))
    }

    #[test]
    fn scratches_that_are_kept_are_those_that_were_rolled_on_every_frame() {
        let looks = VinylColor::ALL.map(|color| Look {
            color,
            ..Look::default()
        });
        let wears = [0.0, 0.02, 0.3, 1.0, 9.0, -1.0, f32::NAN, f32::INFINITY]
            .into_iter()
            .flat_map(|amount| [0, 7, u64::MAX].map(|seed| Wear { amount, seed }));
        let mut kept = None;
        let mut drawn = 0;
        for wear in wears {
            for look in looks {
                for radius in [0.0, 15.0, 100.0, 311.5] {
                    for angle in [0.0, 1.0, 3.7, TAU - 0.001] {
                        let record = Record {
                            center: pos2(200.0, 140.5),
                            radius,
                            angle,
                        };
                        // Asked for again and again, as a record that turns is.
                        let scuffs = Scuffs::kept(&mut kept, look, wear);
                        for part in [Part::Grooves, Part::Label] {
                            let before = scuffs_rolled_every_frame(&record, look, wear, part);
                            let now = bits(record.streaks(scuffs.on(part)));
                            assert_eq!(now, bits(before), "{wear:?} {radius} {angle}");
                            drawn += usize::from(!now.is_empty());
                        }
                    }
                }
            }
        }
        assert!(drawn > 500, "{drawn}");
    }

    #[test]
    fn scratches_are_only_rolled_anew_for_another_record() {
        let [look, other_look, ..] = VinylColor::ALL.map(|color| Look {
            color,
            ..Look::default()
        });
        let worn = Wear {
            amount: 1.0,
            seed: 7,
        };
        let other = Wear { seed: 8, ..worn };
        let record = Record {
            center: CENTER,
            radius: 100.0,
            angle: 1.0,
        };
        let mut kept = None;
        let mut grooves = |look: Look, wear: Wear| {
            let scuffs = Scuffs::kept(&mut kept, look, wear);
            let drawn = bits(record.streaks(scuffs.on(Part::Grooves)));
            let rolled = scuffs_rolled_every_frame(&record, look, wear, Part::Grooves);
            assert_eq!(drawn, bits(rolled));
            (scuffs.grooves.as_ptr(), drawn)
        };
        let first = grooves(look, worn);
        assert_eq!(grooves(look, worn), first, "they are kept");
        assert_ne!(grooves(look, other).1, first.1, "other scratches");
        assert_ne!(grooves(other_look, other).1, first.1, "in another color");
        assert_eq!(grooves(look, worn).1, first.1, "the first record again");
        assert!(grooves(look, Wear::default()).1.is_empty());
    }

    /// A ring as it was drawn when every direction was worked out for both of
    /// its edges.
    fn ring_worked_out_twice(
        record: &Record,
        (inner, outer): (f32, f32),
        corners: Range<u32>,
        in_picture: impl Fn(Vec2) -> Pos2,
    ) -> Option<Shape> {
        let mut mesh = Mesh::with_texture(TextureId::User(1));
        for corner in corners.start..=corners.end {
            let direction = TAU * corner as f32 / CORNERS as f32;
            for distance in [inner, outer] {
                mesh.vertices.push(Vertex {
                    pos: record.center + distance * Vec2::angled(direction + record.angle),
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
        Some(Shape::mesh(mesh))
    }

    #[test]
    fn a_ring_is_the_same_with_its_directions_worked_out_once() {
        let picture = TextureId::User(1);
        for radius in [0.0, 15.0, 100.0, 311.5] {
            for angle in [0.0, 1.0, 3.7, TAU - 0.001] {
                let record = Record {
                    center: pos2(200.0, 140.5),
                    radius,
                    angle,
                };
                let edges = (HOLE * radius, LABEL * radius);
                let whole = record.ring(edges, edges.1, picture);
                let in_picture = |place: Vec2| pos2(0.5, 0.5) + 0.5 * place / edges.1;
                let before = ring_worked_out_twice(&record, edges, 0..CORNERS, in_picture);
                assert_eq!(bits(Some(whole)), bits(before), "{radius} {angle}");
                for quarter in QUARTERS {
                    let part = record.quarter_ring(edges, quarter, picture);
                    let middle = Vec2::angled(TAU * (quarter as f32 + 0.5) / 4.0);
                    let first = pos2(
                        if middle.x > 0.0 { 0.0 } else { 1.0 },
                        if middle.y > 0.0 { 0.0 } else { 1.0 },
                    );
                    let corners = quarter * CORNERS / 4..(quarter + 1) * CORNERS / 4;
                    let in_picture = |place: Vec2| first + place / edges.1;
                    let before = ring_worked_out_twice(&record, edges, corners, in_picture);
                    assert_eq!(bits(Some(part)), bits(before), "{radius} {angle} {quarter}");
                }
            }
        }
    }

    #[test]
    fn some_scratches_cross_the_grooves_in_a_straight_line() {
        let record = Record {
            center: pos2(200.0, 200.0),
            radius: 100.0,
            angle: 0.0,
        };
        let from_middle = |place: &Pos2| (*place - record.center).length();
        let mut widest: f32 = 0.0;
        for seed in 0..40 {
            let across = record.line_across(&mut Noise(seed), FIRST_GROOVE..=LAST_GROOVE);
            let [first, .., last] = across.as_slice() else {
                panic!("it has two ends");
            };
            for place in &across {
                let off_the_line = (*place - *first).rot90().dot((*last - *first).normalized());
                assert!(off_the_line.abs() < 0.01, "{seed}: {off_the_line}");
            }
            widest = widest.max((from_middle(first) - from_middle(last)).abs());

            let along = record.line_along(&mut Noise(seed), FIRST_GROOVE..=LAST_GROOVE);
            let places: Vec<f32> = along.iter().map(from_middle).collect();
            let drifted = places[0] - places[places.len() - 1];
            assert!(
                drifted.abs() <= 100.0 * SCUFF_DRIFT + 0.01,
                "{seed}: {drifted}"
            );
        }
        assert!(widest > 15.0, "over many grooves: {widest}");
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
                vinyl.show(
                    ui,
                    area,
                    (Look::default(), Wear::default()),
                    label.clone(),
                    true,
                );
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
                            wear: Wear::default(),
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
                vinyl.show(
                    ui,
                    area,
                    (Look::default(), Wear::default()),
                    Label::Picture(None),
                    true,
                );
            })
        };
        assert!(is_seen(false), "while the record lies there");
        assert!(is_seen(true), "before the platter is seen");
    }
}
