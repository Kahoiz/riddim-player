//! What there is to see when something is liked or saved: a heart flies to where
//! it is from now on, which hops for joy.

use std::f32::consts::{PI, TAU};

use eframe::egui::{
    Context, CornerRadius, Id, LayerId, Order, Pos2, Rect, Ui, Vec2, emath::easing, pos2, vec2,
};

use crate::{
    icons::{self, Icon},
    motion,
    widgets::accent,
};

const FLIGHT: f32 = 0.55;
const JOY: f32 = 0.65;
/// How far above the higher end of its way a heart is steered.
const RISE: f32 = 70.0;
const HEART_SIZE: f32 = 13.0;
/// What it grows by halfway, and at every beat once it is there.
const GROWTH: f32 = 10.0;
const HOP_HEIGHT: f32 = 6.0;
const HOPS: f32 = 2.0;
const GLOW: f32 = 0.35;

/// Where a heart flies to.
#[derive(Clone, Copy, PartialEq)]
pub enum Goal {
    LikedSongs,
    Albums,
    Artists,
    Podcasts,
}

#[derive(Clone, Copy)]
struct Heart {
    to: Goal,
    /// `None` when the song was dropped where it belongs.
    from: Option<Pos2>,
    since: f64,
}

impl Heart {
    fn flight(&self) -> f32 {
        if self.from.is_some() { FLIGHT } else { 0.0 }
    }

    fn age(&self, now: f64) -> f32 {
        (now - self.since) as f32
    }

    /// From 0 to 1, once it is there.
    fn joy(&self, now: f64) -> Option<f32> {
        let joy = (self.age(now) - self.flight()) / JOY;
        (0.0..1.0).contains(&joy).then_some(joy)
    }

    /// While it is on its way to `to`.
    fn place(&self, to: Pos2, now: f64) -> Option<(Pos2, f32)> {
        let progress = self.age(now) / FLIGHT;
        let from = self.from.filter(|_| progress < 1.0)?;
        let size = HEART_SIZE + GROWTH * (progress * PI).sin();
        Some((along(from, to, easing::cubic_in_out(progress)), size))
    }
}

/// From where the pointer has clicked. With keys it is there at once.
pub fn send_heart(context: &Context, to: Goal) {
    let from = context.input(|input| {
        let pointer = &input.pointer;
        pointer.latest_pos().filter(|_| pointer.any_click())
    });
    add_heart(context, from, to);
}

/// For a song that was dropped on Liked Songs.
pub fn land_heart(context: &Context) {
    add_heart(context, None, Goal::LikedSongs);
}

fn add_heart(context: &Context, from: Option<Pos2>, to: Goal) {
    if !motion::is_animated(context) {
        return;
    }
    let since = context.input(|input| input.time);
    context.data_mut(|data| {
        let hearts: &mut Vec<Heart> = data.get_temp_mut_or_default(hearts_id());
        hearts.push(Heart { to, from, since });
    });
    context.request_repaint();
}

fn hearts_id() -> Id {
    Id::unique("hearts")
}

/// What a heart that lands does to the place it lands on.
#[derive(Default)]
pub struct Joy {
    /// How far to draw what is there from where it belongs.
    pub offset: Vec2,
    /// How much larger a heart is at this moment of a beat.
    pub growth: f32,
    /// From 1 to 0.
    left: f32,
}

impl Joy {
    /// Where there is no heart otherwise. It shrinks rather than fades, which
    /// would show the pieces it is made of.
    pub fn paint_heart(&self, ui: &Ui, place: Pos2) {
        if self.left <= 0.0 {
            return;
        }
        let size = self.left * (HEART_SIZE + self.growth);
        let area = Rect::from_center_size(place + self.offset, Vec2::splat(size));
        icons::paint(ui.painter(), Icon::Heart(true), area, size, accent(ui));
    }
}

/// Hearts for `goal` end at `place` in `row`.
pub fn show(ui: &Ui, goal: Goal, row: Rect, place: Pos2) -> Joy {
    let context = ui.ctx();
    let now = context.input(|input| input.time);
    let hearts: Vec<Heart> = context.data_mut(|data| {
        let hearts: &mut Vec<Heart> = data.get_temp_mut_or_default(hearts_id());
        hearts.retain(|heart| heart.age(now) < heart.flight() + JOY);
        let coming = hearts.iter().filter(|heart| heart.to == goal);
        coming.copied().collect()
    });
    let Some(newest_joy) = joy_of(&hearts, now) else {
        paint_flying(ui, &hearts, place, now);
        return Joy::default();
    };
    let glow = accent(ui).gamma_multiply(GLOW * (1.0 - newest_joy));
    ui.painter().rect_filled(row, CornerRadius::same(4), glow);
    paint_flying(ui, &hearts, place, now);
    context.request_repaint();
    let hop = height_of_hop(newest_joy);
    Joy {
        offset: vec2(0.0, -HOP_HEIGHT * hop),
        growth: GROWTH * hop,
        left: 1.0 - easing::cubic_in(newest_joy),
    }
}

/// Every heart that lands starts it again.
fn joy_of(hearts: &[Heart], now: f64) -> Option<f32> {
    hearts
        .iter()
        .filter_map(|heart| heart.joy(now))
        .reduce(f32::min)
}

/// Above everything else in the window.
fn paint_flying(ui: &Ui, hearts: &[Heart], to: Pos2, now: f64) {
    let layer = LayerId::new(Order::Tooltip, hearts_id());
    let painter = ui.ctx().layer_painter(layer);
    for (center, size) in hearts.iter().filter_map(|heart| heart.place(to, now)) {
        let area = Rect::from_center_size(center, Vec2::splat(size));
        icons::paint(&painter, Icon::Heart(true), area, size, accent(ui));
        ui.ctx().request_repaint();
    }
}

/// In a bow, first up and then down.
fn along(from: Pos2, to: Pos2, progress: f32) -> Pos2 {
    let top = pos2((from.x + to.x) / 2.0, from.y.min(to.y) - RISE);
    from.lerp(top, progress)
        .lerp(top.lerp(to, progress), progress)
}

/// From 0 to 1, and lower each time.
fn height_of_hop(joy: f32) -> f32 {
    (1.0 - joy) * (joy * HOPS * TAU / 2.0).sin().abs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heart_flies_in_a_bow_and_then_brings_joy() {
        let (from, to) = (pos2(900.0, 400.0), pos2(120.0, 30.0));
        let heart = Heart {
            to: Goal::Albums,
            from: Some(from),
            since: 1.0,
        };
        let (start, _) = heart.place(to, 1.0).unwrap();
        assert!(start.distance(from) < 0.1);
        let (halfway, _) = heart.place(to, 1.0 + f64::from(FLIGHT) / 2.0).unwrap();
        assert!(to.x < halfway.x && halfway.x < from.x);
        assert!(halfway.y < from.lerp(to, 0.5).y, "above the straight line");
        assert_eq!(heart.joy(1.1), None, "not before it is there");

        let there = 1.0 + f64::from(FLIGHT) + 0.01;
        assert!(heart.place(to, there).is_none());
        assert!(heart.joy(there).is_some());
        assert_eq!(heart.joy(there + f64::from(JOY)), None);

        let dropped = Heart {
            from: None,
            ..heart
        };
        assert_eq!(dropped.joy(1.0), Some(0.0));
        assert!(dropped.place(to, 1.0).is_none());
    }

    #[test]
    fn it_only_hops_up_and_ends_where_it_began() {
        let heights: Vec<f32> = (0..=100)
            .map(|joy| height_of_hop(joy as f32 / 100.0))
            .collect();
        assert!(heights.iter().all(|height| *height >= 0.0));
        assert!(heights.iter().any(|height| *height > 0.6));
        assert_eq!((heights[0], heights[100]), (0.0, 0.0));
    }
}
