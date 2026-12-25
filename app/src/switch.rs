//! A pill with a knob that slides, for what is on or off.

use eframe::egui::{
    Color32, CornerRadius, Id, Rect, Response, Role, Sense, Ui, Vec2, WidgetInfo, pos2, vec2,
};

use crate::widgets::{accent, paint_focus, pressed};

const PILL: Vec2 = vec2(34.0, 18.0);
/// Between the knob and the edge of the pill.
const KNOB_GAP: f32 = 3.0;
/// Reacts to clicks, also around the pill.
pub const HEIGHT: f32 = 26.0;

/// Every `name` has a switch of its own, wherever it is on the page.
pub fn show(ui: &mut Ui, name: &str, is_on: &mut bool) -> Response {
    // In line with the text of the other choices.
    let size = vec2(PILL.x + 2.0 * ui.spacing().button_padding.x, HEIGHT);
    let (_, area) = ui.allocate_space(size);
    let response = ui.interact(area, Id::unique(("switch", name)), Sense::click());
    if pressed(ui, &response) {
        *is_on = !*is_on;
    }
    response.widget_info(|| WidgetInfo::selected(Role::Switch, ui.is_enabled(), *is_on, name));
    let share_on = ui.ctx().animate_bool_responsive(response.id, *is_on);
    paint(ui, &response, share_on);
    response
}

fn paint(ui: &Ui, response: &Response, share_on: f32) {
    let visuals = ui.visuals();
    let pill = Rect::from_center_size(response.rect.center(), PILL);
    let mix = |off: Color32, on: Color32| off.lerp_to_gamma(on, share_on);
    let fill = mix(visuals.widgets.inactive.bg_fill, accent(ui));
    let round = CornerRadius::same((PILL.y / 2.0) as u8);
    ui.painter().rect_filled(pill, round, fill);

    let knob_off = if response.hovered() {
        visuals.strong_text_color()
    } else {
        visuals.text_color()
    };
    let reach = pill.x_range().shrink(PILL.y / 2.0);
    let center = pos2(reach.min + share_on * reach.span(), pill.center().y);
    // The colour of the page can always be seen on the accent colour.
    let knob = mix(knob_off, visuals.panel_fill);
    ui.painter()
        .circle_filled(center, PILL.y / 2.0 - KNOB_GAP, knob);
    paint_focus(ui, response);
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Context, Event, Key, Modifiers, RawInput, Shape};

    use super::*;
    use crate::motion;

    /// Where the middle of the knob is drawn.
    fn knob(context: &Context, time: f64, events: Vec<Event>, is_on: &mut bool) -> f32 {
        let input = RawInput {
            time: Some(time),
            events,
            ..RawInput::default()
        };
        let mut output = context.run_ui(input, |ui| {
            show(ui, "Cat", is_on);
        });
        output.textures_delta.clear();
        let mut knobs = output.shapes.iter().filter_map(|shape| match &shape.shape {
            Shape::Circle(circle) => Some(circle.center.x),
            _ => None,
        });
        knobs.next_back().unwrap()
    }

    fn key(key: Key) -> Vec<Event> {
        let event = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        vec![event(true), event(false)]
    }

    #[test]
    fn the_knob_slides_or_jumps_when_nothing_is_animated() {
        for is_animated in [true, false] {
            let context = Context::default();
            motion::set_pace(&context, is_animated);
            let off = knob(&context, 0.0, Vec::new(), &mut false);
            let mut at = |frame: u32| {
                let time = f64::from(frame) / 60.0;
                knob(&context, time, Vec::new(), &mut true)
            };
            let soon = at(1);
            let on = (2..60).map(&mut at).last().unwrap();
            assert_eq!(on - off, PILL.x - PILL.y);
            assert_eq!(soon < on, is_animated, "{off} {soon} {on}");
            assert!(off < soon, "it starts at once");
        }
    }

    #[test]
    fn it_is_switched_with_the_keyboard() {
        let context = Context::default();
        let mut is_on = false;
        knob(&context, 0.0, Vec::new(), &mut is_on);
        knob(&context, 0.1, key(Key::Tab), &mut is_on);
        knob(&context, 0.2, key(Key::Space), &mut is_on);
        assert!(is_on);
        knob(&context, 0.3, key(Key::Enter), &mut is_on);
        assert!(!is_on);
    }
}
