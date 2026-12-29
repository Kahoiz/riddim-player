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

/// Whether the pointer is on the heart of one of the picked songs. It is told
/// from one frame to the next, as that song may be drawn after the others.
fn is_pointed_at_for_all(ui: &Ui, is_pointed_at: bool, is_among_picked: bool) -> bool {
    if !is_among_picked {
        return false;
    }
    let context = ui.ctx();
    let id = Id::unique("heart for all picked");
    let now = context.cumulative_pass_nr();
    if is_pointed_at {
        context.data_mut(|data| data.insert_temp(id, now));
        // The others are drawn again with it.
        context.request_repaint();
        return true;
    }
    let told: Option<u64> = context.data(|data| data.get_temp(id));
    let is_told = told.is_some_and(|told| now.saturating_sub(told) <= 1);
    if is_told {
        // Until the pointer has left, which no later frame would tell.
        context.request_repaint();
    }
    is_told
}

/// What a click does to a song.
pub(super) fn name(is_liked: bool) -> &'static str {
    if is_liked {
        "Remove from Liked Songs"
    } else {
        "Add to Liked Songs"
    }
}

/// There is nothing to see until `inviting`. True when clicked, which does what
/// `name` says. One of several picked songs, `is_among_picked`, also shows its
/// heart while the pointer is on that of another: a click is for all of them.
pub(super) fn show(
    ui: &Ui,
    id: Id,
    area: Rect,
    is_liked: bool,
    name: &str,
    inviting: bool,
    is_among_picked: bool,
) -> bool {
    let response = ui
        .interact(area, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, is_liked, name));
    let is_for_all = is_pointed_at_for_all(ui, response.hovered(), is_among_picked);
    if inviting || response.has_focus() || is_for_all {
        let color = if is_liked {
            accent(ui)
        } else if response.hovered() || is_for_all {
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
