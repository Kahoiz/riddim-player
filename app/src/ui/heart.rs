//! The button that puts a song among the liked songs, or an album, an artist or a
//! podcast in the library, and takes it away.

use eframe::egui::{CursorIcon, Id, Rect, Role, Sense, Ui, WidgetInfo};

use crate::{
    icons::{self, Icon},
    motion,
    widgets::{accent, paint_focus},
};

pub(super) const SIZE: f32 = 14.0;
/// What it grows by halfway through a beat, and shrinks by when taken away.
const BEAT: f32 = 7.0;

/// What a click does to a song.
pub(super) fn name(is_liked: bool) -> &'static str {
    if is_liked {
        "Remove from Liked Songs"
    } else {
        "Add to Liked Songs"
    }
}

/// There is nothing to see until `inviting`. True when clicked, which does what
/// `name` says.
pub(super) fn show(
    ui: &Ui,
    id: Id,
    area: Rect,
    is_liked: bool,
    name: &str,
    inviting: bool,
) -> bool {
    let response = ui
        .interact(area, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, is_liked, name));
    if inviting || response.has_focus() {
        let color = if is_liked {
            accent(ui)
        } else if response.hovered() {
            ui.visuals().strong_text_color()
        } else {
            ui.visuals().weak_text_color()
        };
        let beat = BEAT * motion::beat(ui.ctx(), id);
        let size = if is_liked { SIZE + beat } else { SIZE - beat };
        icons::paint(ui.painter(), Icon::Heart(is_liked), area, size, color);
    }
    paint_focus(ui, &response);
    let response = response.on_hover_text(name);
    // Taking a song away moves the next one under the pointer, which the second
    // half of a double click must not take away too.
    let is_pressed = response.clicked() && !response.double_clicked() && !response.triple_clicked();
    if is_pressed {
        motion::start_beat(ui.ctx(), id);
    }
    is_pressed
}
