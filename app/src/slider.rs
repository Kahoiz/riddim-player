//! A thin line that fills up, for the volume and the place in a song. It has a
//! handle only while it is pointed at.

use std::ops::RangeInclusive;

use eframe::egui::{
    CornerRadius, Response, Slider, Ui,
    emath::{Numeric, remap_clamp},
    pos2,
    style::HandleShape,
};

use crate::widgets::accent;

const THICKNESS: f32 = 4.0;
const HANDLE_RADIUS: f32 = 6.0;

pub fn show<Number: Numeric>(
    ui: &mut Ui,
    width: f32,
    value: &mut Number,
    range: RangeInclusive<Number>,
) -> Response {
    let ends = range.start().to_f64()..=range.end().to_f64();
    // egui does everything but the painting. Without a width of its own the
    // handle reaches both ends of the line.
    let slider = ui.scope(|ui| {
        ui.set_opacity(0.0);
        ui.spacing_mut().slider_width = width;
        let handle = HandleShape::Rect { aspect_ratio: 0.0 };
        let slider = Slider::new(value, range).show_value(false);
        ui.add(slider.handle_shape(handle))
    });
    let response = slider.inner;
    let filled = remap_clamp(value.to_f64(), ends, 0.0..=1.0) as f32;
    paint(ui, &response, filled);
    response
}

fn paint(ui: &Ui, response: &Response, filled: f32) {
    let is_wanted = response.contains_pointer() || response.dragged() || response.has_focus();
    let shown = ui.ctx().animate_bool_responsive(response.id, is_wanted);

    let area = response.rect;
    let middle = area.center().y;
    let line = area.with_min_y(middle - THICKNESS / 2.0);
    let line = line.with_max_y(middle + THICKNESS / 2.0);
    let end = pos2(area.left() + filled * area.width(), middle);
    let round = CornerRadius::same((THICKNESS / 2.0) as u8);
    let painter = ui.painter();
    painter.rect_filled(line, round, ui.visuals().widgets.inactive.bg_fill);
    painter.rect_filled(line.with_max_x(end.x), round, accent(ui));
    painter.circle_filled(end, HANDLE_RADIUS * shown, ui.visuals().strong_text_color());
}
