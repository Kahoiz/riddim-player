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

/// Without a rating there is nothing to see until `inviting`.
pub fn show(ui: &Ui, id: Id, area: Rect, rating: Option<Rating>, inviting: bool) -> Option<Click> {
    let response = ui.interact(area, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Slider, true, name(rating)));
    let pointed = response
        .hover_pos()
        .map(|pointer| rating_at(pointer.x - area.left()));
    if pointed.is_some() || rating.is_some() || inviting {
        paint(ui, area, pointed.or(rating));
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
                let click = show(ui, Id::unique("stars"), area, rating, true);
                clicked = clicked.take().or(click);
            });
            output.textures_delta.clear();
        }
        clicked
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
