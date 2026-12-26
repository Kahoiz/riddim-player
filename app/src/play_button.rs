//! Shown over what can be played, while the pointer is there. A click on it plays
//! the whole from the top, instead of opening it.
//!
//! These are not widgets of their own, so that dragging and the menu still work
//! there. They tell whether the pointer is on them.

use eframe::egui::{Color32, CornerRadius, CursorIcon, Rect, Response, Ui, Vec2, vec2};

use crate::{
    icons::{self, Icon},
    widgets::accent,
};

const RADIUS: f32 = 20.0;
const MARGIN: f32 = 8.0;
const SHADE: Color32 = Color32::from_black_alpha(150);

/// The whole of a small cover, whose corners are as round as `corners`.
pub fn over_cover(ui: &Ui, response: &Response, cover: Rect, corners: CornerRadius) -> bool {
    if !is_pointed_at(ui, response, cover) {
        return false;
    }
    let painter = ui.painter();
    painter.rect_filled(cover, corners, SHADE);
    paint_sign(ui, cover, cover.width() * 0.42, Color32::WHITE);
    true
}

/// A part of a large cover, as the rest of it opens the page.
pub fn in_corner(ui: &Ui, response: &Response, cover: Rect) -> bool {
    if !is_over(response, response.rect) {
        return false;
    }
    let center = cover.max - Vec2::splat(RADIUS + MARGIN);
    let area = Rect::from_center_size(center, Vec2::splat(2.0 * RADIUS));
    let is_on_it = is_pointed_at(ui, response, area);
    let grown = if is_on_it { 2.0 } else { 0.0 };
    ui.painter()
        .circle_filled(center, RADIUS + grown, accent(ui));
    paint_sign(ui, area, 15.0, ui.visuals().panel_fill);
    is_on_it
}

fn is_over(response: &Response, area: Rect) -> bool {
    let pointer = response.hover_pos().or(response.interact_pointer_pos());
    let is_dragged = response.dragged();
    !is_dragged && response.hovered() && pointer.is_some_and(|pointer| area.contains(pointer))
}

fn is_pointed_at(ui: &Ui, response: &Response, area: Rect) -> bool {
    let is_over = is_over(response, area);
    if is_over {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    is_over
}

fn paint_sign(ui: &Ui, area: Rect, size: f32, color: Color32) {
    // A triangle's weight sits left of its middle.
    let area = area.translate(vec2(size / 16.0, 0.0));
    icons::paint(ui.painter(), Icon::Play, area, size, color);
}
