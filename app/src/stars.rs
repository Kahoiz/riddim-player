//! A row of stars that shows a rating and takes a new one.

use eframe::egui::{Id, Rect, Role, Sense, Ui, Vec2, WidgetInfo, pos2, vec2};

use crate::{
    icons::{self, Icon},
    ratings::{Rating, STARS},
    widgets::accent,
};

const SPACE: f32 = 16.0;
const SIZE: f32 = 13.0;
pub const WIDTH: f32 = SPACE * STARS as f32;

pub enum Click {
    Rate(Rating),
    Remove,
}

/// Without a rating there is nothing to see until `inviting`. One of several
/// picked songs, `is_among_picked`, also shows the rating that the pointer is
/// on for another of them: a click gives it to all.
pub fn show(
    ui: &Ui,
    id: Id,
    area: Rect,
    rating: Option<Rating>,
    inviting: bool,
    is_among_picked: bool,
) -> Option<Click> {
    let response = ui.interact(area, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Slider, true, name(rating)));
    let pointed = response
        .hover_pos()
        .map(|pointer| rating_at(pointer.x - area.left()));
    let for_all = for_all_picked(ui, pointed, is_among_picked);
    let shown = pointed.or(for_all);
    if shown.is_some() || rating.is_some() || inviting {
        paint(ui, area, shown.or(rating));
    }
    let pointed = pointed?;
    let is_clicked = response.clicked();
    let (click, told) = if rating == Some(pointed) {
        (Click::Remove, "Remove rating".to_owned())
    } else {
        (Click::Rate(pointed), format!("Rate {}", pointed.stars()))
    };
    response.on_hover_text(told);
    is_clicked.then_some(click)
}

/// The rating the pointer is on for one of the picked songs, which each of
/// them shows. It is told from one frame to the next, as the song with the
/// pointer may be drawn after the others.
fn for_all_picked(ui: &Ui, pointed: Option<Rating>, is_among_picked: bool) -> Option<Rating> {
    if !is_among_picked {
        return None;
    }
    let context = ui.ctx();
    let id = Id::unique("stars for all picked");
    let now = context.cumulative_pass_nr();
    if let Some(pointed) = pointed {
        context.data_mut(|data| data.insert_temp(id, (now, pointed)));
        // The others are drawn again with it.
        context.request_repaint();
        return Some(pointed);
    }
    let told: Option<(u64, Rating)> = context.data(|data| data.get_temp(id));
    let (_, rating) = told.filter(|(at, _)| is_still_pointed_at(*at, now))?;
    // Until the pointer has left, which no later frame would tell.
    context.request_repaint();
    Some(rating)
}

/// Told in this frame or in the one before.
fn is_still_pointed_at(told_at: u64, now: u64) -> bool {
    now.saturating_sub(told_at) <= 1
}

/// The left half of a star is half a star.
fn rating_at(x: f32) -> Rating {
    let halves_before = (x / (SPACE / 2.0)).max(0.0) as u8;
    Rating::from_half_stars(halves_before.saturating_add(1))
}

fn paint(ui: &Ui, area: Rect, rating: Option<Rating>) {
    let empty = ui.visuals().weak_text_color().gamma_multiply(0.6);
    let stars = rating.map_or(0.0, Rating::stars);
    let row = Rect::from_center_size(area.center(), vec2(WIDTH, SIZE));
    // Half a star is a whole one with its right side cut off.
    let filled = Rect::from_min_max(
        row.min - Vec2::splat(1.0),
        pos2(row.left() + stars * SPACE, row.bottom() + 1.0),
    );
    let painter = ui.painter();
    let bright = painter.with_clip_rect(painter.clip_rect().intersect(filled));
    for star in 0..STARS {
        let left = row.left() + f32::from(star) * SPACE;
        let place = Rect::from_min_size(pos2(left, row.top()), vec2(SPACE, SIZE));
        icons::paint(painter, Icon::Star, place, SIZE, empty);
        if f32::from(star) < stars {
            icons::paint(&bright, Icon::Star, place, SIZE, accent(ui));
        }
    }
}

fn name(rating: Option<Rating>) -> String {
    match rating {
        Some(rating) => format!("Rating: {} of {STARS} stars", rating.stars()),
        None => "Not rated".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput};

    use super::*;

    /// Clicks at `x` in a row that can be clicked too, as in the song list.
    fn click(x: f32, rating: Option<Rating>) -> Option<Click> {
        let context = Context::default();
        let row = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 40.0));
        let area = Rect::from_min_size(pos2(100.0, 0.0), vec2(WIDTH, 40.0));
        let pointer = pos2(area.left() + x, area.center().y);
        let button = |pressed| Event::PointerButton {
            pos: pointer,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut clicked = None;
        let moved = Event::PointerMoved(pointer);
        for events in [vec![], vec![moved], vec![button(true)], vec![button(false)]] {
            let input = RawInput {
                screen_rect: Some(row),
                events,
                ..RawInput::default()
            };
            let mut output = context.run_ui(input, |ui| {
                ui.interact(row, Id::unique("row"), Sense::click());
                let click = show(ui, Id::unique("stars"), area, rating, true, false);
                clicked = clicked.take().or(click);
            });
            output.textures_delta.clear();
        }
        clicked
    }

    #[test]
    fn the_rating_pointed_at_is_told_to_the_other_picked_songs_until_the_pointer_leaves() {
        let context = Context::default();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 200.0));
        let stars = |row: f32| Rect::from_min_size(pos2(100.0, row), vec2(WIDTH, 40.0));
        // What the second and the third song show: one is picked, one is not.
        let frame = |events: Vec<Event>| {
            let input = RawInput {
                screen_rect: Some(screen),
                events,
                ..RawInput::default()
            };
            let mut told = (None, None);
            let mut output = context.run_ui(input, |ui| {
                show(ui, Id::unique("first"), stars(0.0), None, true, true);
                let pointed = ui.input(|input| input.pointer.hover_pos());
                let on_other = |area: Rect| pointed.filter(|at| area.contains(*at)).map(|_| ());
                assert_eq!(on_other(stars(50.0)).or(on_other(stars(100.0))), None);
                told = (
                    for_all_picked(ui, None, true),
                    for_all_picked(ui, None, false),
                );
            });
            output.textures_delta.clear();
            told
        };
        assert_eq!(frame(vec![]), (None, None));
        let on_fourth_star = pos2(100.0 + 3.75 * SPACE, 20.0);
        frame(vec![Event::PointerMoved(on_fourth_star)]);
        let four = Some(Rating::from_half_stars(8));
        assert_eq!(frame(vec![]), (four, None), "only to those that are picked");
        frame(vec![Event::PointerMoved(pos2(300.0, 150.0))]);
        assert_eq!(frame(vec![]), (None, None), "gone with the pointer");
        assert_eq!(frame(vec![]), (None, None));
    }

    #[test]
    fn a_rating_is_shown_to_the_others_for_one_frame_more() {
        assert!(is_still_pointed_at(7, 7));
        assert!(is_still_pointed_at(7, 8));
        assert!(!is_still_pointed_at(7, 9));
        assert!(is_still_pointed_at(9, 7), "never before it was told");
        assert!(!is_still_pointed_at(0, u64::MAX));
    }

    #[test]
    fn a_click_rates_and_the_same_click_again_removes() {
        let Some(Click::Rate(rating)) = click(3.25 * SPACE, None) else {
            panic!("nothing was rated");
        };
        assert_eq!(rating.stars(), 3.5);
        let again = click(3.25 * SPACE, Some(rating));
        assert!(matches!(again, Some(Click::Remove)));
        let other = click(0.75 * SPACE, Some(rating));
        assert!(matches!(other, Some(Click::Rate(rating)) if rating.stars() == 1.0));
        assert!(click(-20.0, Some(rating)).is_none());
    }

    #[test]
    fn each_half_of_a_star_is_its_own_rating() {
        let stars = |x| rating_at(x).stars();
        assert_eq!(stars(0.0), 0.5);
        assert_eq!(stars(0.75 * SPACE), 1.0);
        assert_eq!(stars(3.25 * SPACE), 3.5);
        assert_eq!(stars(WIDTH - 0.1), 5.0);
    }

    #[test]
    fn a_click_just_outside_still_counts() {
        assert_eq!(rating_at(-3.0).stars(), 0.5);
        assert_eq!(rating_at(WIDTH + 1.0).stars(), 5.0);
    }
}
