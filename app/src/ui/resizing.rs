//! The edges of the panels, which can be dragged.

use eframe::egui::{CursorIcon, Id, Rangef, Rect, Response, Sense, Stroke, Ui};

use crate::widgets::accent;

/// To either side of the line.
const REACH: f32 = 4.0;
const THICKNESS: f32 = 2.0;

pub(super) fn edge(ui: &Ui, id: Id, x: f32, along: Rangef) -> Response {
    let area = Rect::from_x_y_ranges(x - REACH..=x + REACH, along);
    let response = ui
        .interact(area, id, Sense::drag())
        .on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal);
    if response.hovered() || response.dragged() {
        let line = Stroke::new(THICKNESS, accent(ui));
        ui.painter().vline(x, along, line);
    }
    response
}
