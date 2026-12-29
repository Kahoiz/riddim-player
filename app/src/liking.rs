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
/// Between two hearts of several that are sent together, so that they do not
/// all leave in the same moment.
const BETWEEN_HEARTS: f64 = 0.03;
/// However many songs are liked together: more would be a cloud, and slow.
pub const MOST_HEARTS: usize = 30;
/// How much longer the slowest of several flies than the fastest.
const SLOWEST: f32 = 1.7;
/// How much smaller and larger than usual the hearts of several are.
const SIZES: (f32, f32) = (0.7, 1.4);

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
    /// How long it flies, and how large it is, compared to a single heart.
    slowness: f32,
    size: f32,
}

impl Heart {
    fn flight(&self) -> f32 {
        if self.from.is_some() {
            FLIGHT * self.slowness
        } else {
            0.0
        }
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
        let progress = self.age(now) / (FLIGHT * self.slowness);
        // One of several has not left yet.
        let from = self.from.filter(|_| (0.0..1.0).contains(&progress))?;
        let size = self.size * (HEART_SIZE + GROWTH * (progress * PI).sin());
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

/// One from each of the songs that are liked together, where their own hearts
/// are. Each has a speed and a size of its own, so that they do not fly as one.
pub fn send_hearts(context: &Context, to: Goal, from: &[Pos2]) {
    for (which, from) in from.iter().take(MOST_HEARTS).enumerate() {
        let heart = Heart {
            to,
            from: Some(*from),
            since: which as f64 * BETWEEN_HEARTS,
            slowness: 1.0 + (SLOWEST - 1.0) * share(which, 0.618),
            size: SIZES.0 + (SIZES.1 - SIZES.0) * share(which, 0.382),
        };
        add(context, heart);
    }
}

/// From 0 to 1, another for each of them and spread evenly, without chance:
/// the same songs fly the same way each time.
fn share(which: usize, step: f32) -> f32 {
    (which as f32 * step).fract()
}

/// For a song that was dropped on Liked Songs.
pub fn land_heart(context: &Context) {
    add_heart(context, None, Goal::LikedSongs);
}

fn add_heart(context: &Context, from: Option<Pos2>, to: Goal) {
    let heart = Heart {
        to,
        from,
        since: 0.0,
        slowness: 1.0,
        size: 1.0,
    };
    add(context, heart);
}

/// It leaves `since` seconds from now.
fn add(context: &Context, mut heart: Heart) {
    if !motion::is_animated(context) {
        return;
    }
    heart.since += context.input(|input| input.time);
    context.data_mut(|data| {
        let hearts: &mut Vec<Heart> = data.get_temp_mut_or_default(hearts_id());
        hearts.push(heart);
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
    // Those that have not left yet are only seen in a later frame.
    if hearts.iter().any(|heart| heart.age(now) < 0.0) {
        context.request_repaint();
    }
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
    fn each_of_several_songs_sends_a_heart_of_its_own_kind_from_where_it_is() {
        let hearts_of = |count: usize| {
            let context = Context::default();
            let from: Vec<Pos2> = (0..count)
                .map(|row| pos2(700.0, 40.0 * row as f32))
                .collect();
            send_hearts(&context, Goal::LikedSongs, &from);
            let hearts: Vec<Heart> = context.data_mut(|data| {
                data.get_temp_mut_or_default::<Vec<Heart>>(hearts_id())
                    .clone()
            });
            hearts
        };
        assert!(hearts_of(0).is_empty());
        let three = hearts_of(3);
        let from: Vec<Option<Pos2>> = three.iter().map(|heart| heart.from).collect();
        let rows = [0.0, 40.0, 80.0].map(|y| Some(pos2(700.0, y)));
        assert_eq!(from, rows, "each from its own song");
        let leaves: Vec<f64> = three.iter().map(|heart| heart.since).collect();
        assert_eq!(leaves, [0.0, BETWEEN_HEARTS, 2.0 * BETWEEN_HEARTS]);

        let most = hearts_of(5000);
        assert_eq!(most.len(), MOST_HEARTS, "no cloud of them");
        for (which, heart) in most.iter().enumerate() {
            assert!((1.0..=SLOWEST).contains(&heart.slowness), "{which}");
            assert!((SIZES.0..=SIZES.1).contains(&heart.size), "{which}");
            let is_like =
                |other: &&Heart| other.slowness == heart.slowness || other.size == heart.size;
            assert_eq!(
                most.iter().filter(is_like).count(),
                1,
                "{which} is like another"
            );
        }

        // One that has not left yet is nowhere, and brings no joy.
        let waiting = Heart {
            to: Goal::LikedSongs,
            from: Some(pos2(900.0, 400.0)),
            since: 2.0,
            slowness: 1.5,
            size: 1.0,
        };
        let to = pos2(120.0, 30.0);
        assert!(waiting.place(to, 1.9).is_none());
        assert!(waiting.joy(1.9).is_none());
        assert!(waiting.place(to, 2.1).is_some());
        // A slow one is still on its way when a usual one would be there.
        let later = 2.0 + f64::from(FLIGHT) * 1.2;
        assert!(waiting.place(to, later).is_some());
        assert!(waiting.joy(later).is_none());
    }

    #[test]
    fn a_heart_flies_in_a_bow_and_then_brings_joy() {
        let (from, to) = (pos2(900.0, 400.0), pos2(120.0, 30.0));
        let heart = Heart {
            to: Goal::Albums,
            from: Some(from),
            since: 1.0,
            slowness: 1.0,
            size: 1.0,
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
