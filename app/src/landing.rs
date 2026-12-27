//! What tells that something dragged has come to its new place: its copy falls
//! into it, and a row that took it lights up. A row that refuses it shakes.

use eframe::egui::{Context, CornerRadius, Id, Pos2, Rect, Ui, pos2};

use crate::{motion, widgets::accent};

/// How long the copy falls, in seconds.
pub const FALL: f32 = 0.22;
const LIGHT: f32 = 0.4;
/// From the left end of a row to the middle of its picture.
const TO_PICTURE: f32 = 23.0;
/// Anything higher is no row.
const HIGHEST_ROW: f32 = 70.0;

/// Lets what is dragged fall to `place`. Only for what is really moved.
pub fn land(context: &Context, place: Pos2) {
    if motion::is_animated(context) {
        context.data_mut(|data| data.insert_temp(landing_id(), place));
    }
}

/// On the picture of a row, or where the pointer is in a larger area.
pub fn land_in(context: &Context, area: Rect) {
    let pointer = context.pointer_latest_pos();
    let place = pointer.filter(|_| area.height() > HIGHEST_ROW);
    land(context, place.unwrap_or(on_picture(area, area.center().y)));
}

/// Between two rows.
pub fn land_beside(context: &Context, row: Rect, is_above: bool) {
    let y = if is_above { row.top() } else { row.bottom() };
    land(context, on_picture(row, y));
}

fn on_picture(row: Rect, y: f32) -> Pos2 {
    pos2(row.left() + TO_PICTURE, y)
}

/// Where to fall to, once.
pub fn take(context: &Context) -> Option<Pos2> {
    context.data_mut(|data| data.remove_temp(landing_id()))
}

fn landing_id() -> Id {
    Id::unique("landing")
}

/// Lights up the row of `uri` in `wait` seconds.
pub fn light_up(context: &Context, uri: &str, wait: f32) {
    motion::start_beat_in(context, light_id(uri), wait);
}

/// From 0 to 1 and back.
pub fn light(context: &Context, uri: &str) -> f32 {
    motion::long_beat(context, light_id(uri), LIGHT)
}

pub fn paint_light(ui: &Ui, row: Rect, uri: &str) {
    let light = light(ui.ctx(), uri);
    if light > 0.0 {
        let color = accent(ui).gamma_multiply(0.4 * light);
        ui.painter().rect_filled(row, CornerRadius::same(4), color);
    }
}

fn light_id(uri: &str) -> Id {
    Id::unique(("light", uri))
}
