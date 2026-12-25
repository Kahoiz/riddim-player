//! The button on a song that puts it among the liked songs, or takes it away.

use eframe::egui::{CursorIcon, Id, Rect, Role, Sense, Ui, WidgetInfo};

use crate::{
    icons::{self, Icon},
    widgets::{accent, paint_focus},
};

const SIZE: f32 = 14.0;

/// What a click does.
pub(super) fn name(is_liked: bool) -> &'static str {
    if is_liked {
        "Remove from Liked Songs"
    } else {
        "Add to Liked Songs"
    }
}

/// There is nothing to see until `inviting`. True when clicked.
pub(super) fn show(ui: &Ui, id: Id, area: Rect, is_liked: bool, inviting: bool) -> bool {
    let response = ui
        .interact(area, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let name = name(is_liked);
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, is_liked, name));
    if inviting || response.has_focus() {
        let color = if is_liked {
            accent(ui)
        } else if response.hovered() {
            ui.visuals().strong_text_color()
        } else {
            ui.visuals().weak_text_color()
        };
        icons::paint(ui.painter(), Icon::Heart(is_liked), area, SIZE, color);
    }
    paint_focus(ui, &response);
    let response = response.on_hover_text(name);
    // Taking a song away moves the next one under the pointer, which the second
    // half of a double click must not take away too.
    response.clicked() && !response.double_clicked() && !response.triple_clicked()
}
