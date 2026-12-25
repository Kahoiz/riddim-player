//! What the equalizer does to the sound, as a curve with a point to drag for
//! each band.

use eframe::egui::{
    Align2, CursorIcon, EventFilter, FontId, Id, Key, Rect, Response, Sense, Shape, Stroke, Ui,
    WidgetInfo, emath::remap_clamp, pos2, vec2,
};

use crate::{
    tone::{BANDS, Curve, MOST, Tone},
    widgets::accent,
};

pub const HEIGHT: f32 = 222.0;
const WIDEST: f32 = 520.0;
/// Beside the graph and below it, for the numbers, also that of a point at the
/// bottom.
const DECIBELS_WIDTH: f32 = 46.0;
const HERTZ_HEIGHT: f32 = 38.0;
/// Above it, for the number of a point at the top.
const ROOM_ABOVE: f32 = 24.0;
const NUMBER_SIZE: f32 = 11.0;
/// Between two lines.
const DECIBELS_PER_LINE: usize = 6;
const POINT_RADIUS: f32 = 5.0;
/// Of the curve, for each band.
const STEPS: usize = 16;
/// Of most sound devices. The curve hardly depends on it.
const RATE: f64 = 48_000.0;

pub fn show(ui: &mut Ui, tone: &mut Tone) {
    let width = ui.available_width().min(WIDEST);
    let (area, _) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::hover());
    let graph = Graph(Rect::from_min_max(
        area.min + vec2(DECIBELS_WIDTH, ROOM_ABOVE),
        area.max - vec2(0.0, HERTZ_HEIGHT),
    ));
    graph.paint_lines(ui);
    let bands: [Response; BANDS.len()] =
        std::array::from_fn(|band| graph.band(ui, band, &mut tone.bands[band]));
    let shown = std::array::from_fn(|band| gliding(ui, &bands[band], tone.bands[band]));
    graph.paint_curve(ui, shown);
    for (band, response) in bands.iter().enumerate() {
        graph.paint_point(ui, band, response, tone.bands[band], shown[band]);
    }
}

/// The decibels to draw while a preset takes over. A point that is dragged stays
/// at the pointer.
fn gliding(ui: &Ui, response: &Response, decibels: i8) -> f32 {
    let pace = if response.is_pointer_button_down_on() {
        0.0
    } else {
        ui.style().animation_time
    };
    ui.ctx()
        .animate_value_with_time(response.id.with("glide"), f32::from(decibels), pace)
}

/// Where the curve is drawn. All bands are equally wide.
struct Graph(Rect);

impl Graph {
    fn band_width(&self) -> f32 {
        self.0.width() / BANDS.len() as f32
    }

    /// The middle of the first band is 0, and that of the next is 1.
    fn x(&self, band: f32) -> f32 {
        self.0.left() + (band + 0.5) * self.band_width()
    }

    fn y(&self, decibels: f32) -> f32 {
        let most = f32::from(MOST);
        remap_clamp(decibels, -most..=most, self.0.bottom()..=self.0.top())
    }

    fn decibels(&self, y: f32) -> i8 {
        let most = f32::from(MOST);
        remap_clamp(y, self.0.top()..=self.0.bottom(), most..=-most).round() as i8
    }

    /// Goes to the pointer, or a step with an arrow key once Tab has led there.
    fn band(&self, ui: &Ui, band: usize, decibels: &mut i8) -> Response {
        let size = vec2(self.band_width(), self.0.height() + 2.0 * POINT_RADIUS);
        let area = Rect::from_center_size(pos2(self.x(band as f32), self.0.center().y), size);
        let id = Id::unique(("equalizer", band));
        let response = ui
            .interact(area, id, Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::ResizeVertical);
        if response.is_pointer_button_down_on()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            *decibels = self.decibels(pointer.y);
        }
        if response.has_focus() {
            let arrows = EventFilter {
                vertical_arrows: true,
                ..EventFilter::default()
            };
            ui.memory_mut(|memory| memory.set_focus_lock_filter(id, arrows));
            let presses = |key| ui.input(|input| input.num_presses(key)) as i8;
            let steps = presses(Key::ArrowUp) - presses(Key::ArrowDown);
            *decibels = (*decibels + steps).clamp(-MOST, MOST);
        }
        response.widget_info(|| {
            let name = format!("{} Hz", hertz(band));
            WidgetInfo::slider(ui.is_enabled(), f64::from(*decibels), name)
        });
        response
    }

    fn paint_lines(&self, ui: &Ui) {
        let painter = ui.painter();
        let font = FontId::proportional(NUMBER_SIZE);
        let color = ui.visuals().weak_text_color();
        let line = ui.visuals().widgets.noninteractive.bg_stroke;
        for decibels in (-MOST..=MOST).step_by(DECIBELS_PER_LINE) {
            let y = self.y(f32::from(decibels));
            // Flat is the one to come back to.
            let share = if decibels == 0 { 1.0 } else { 0.5 };
            let line = Stroke::new(line.width, line.color.gamma_multiply(share));
            painter.hline(self.0.x_range(), y, line);
            let place = pos2(self.0.left() - DECIBELS_WIDTH, y);
            let number = if decibels == MOST {
                with_unit(decibels)
            } else {
                signed(decibels)
            };
            painter.text(place, Align2::LEFT_CENTER, number, font.clone(), color);
        }
        let below = self.0.bottom() + HERTZ_HEIGHT;
        let unit = pos2(self.0.left() - DECIBELS_WIDTH, below);
        painter.text(unit, Align2::LEFT_BOTTOM, "Hz", font.clone(), color);
        for band in 0..BANDS.len() {
            let place = pos2(self.x(band as f32), below);
            let number = hertz(band);
            painter.text(place, Align2::CENTER_BOTTOM, number, font.clone(), color);
        }
    }

    fn paint_curve(&self, ui: &Ui, decibels: [f32; BANDS.len()]) {
        let curve = Curve::through(decibels.map(f64::from), RATE);
        let points = (0..=BANDS.len() * STEPS).map(|step| {
            let band = step as f32 / STEPS as f32 - 0.5;
            let frequency = BANDS[0] * f64::from(band).exp2();
            pos2(self.x(band), self.y(curve.decibels_at(frequency) as f32))
        });
        let line = Stroke::new(2.0, accent(ui));
        ui.painter().add(Shape::line(points.collect(), line));
    }

    fn paint_point(&self, ui: &Ui, band: usize, response: &Response, decibels: i8, shown: f32) {
        let is_wanted =
            response.hovered() || response.is_pointer_button_down_on() || response.has_focus();
        let grown = ui.ctx().animate_bool_responsive(response.id, is_wanted);
        let center = pos2(self.x(band as f32), self.y(shown));
        // Otherwise the curve can be seen through a point that cannot be used.
        let mut behind = ui.painter().clone();
        behind.set_opacity(1.0);
        behind.circle_filled(center, POINT_RADIUS, ui.visuals().panel_fill);
        let ring = Stroke::new(2.0, accent(ui));
        let fill = if is_wanted {
            ui.visuals().strong_text_color()
        } else {
            ui.visuals().panel_fill
        };
        ui.painter()
            .circle(center, POINT_RADIUS + grown, fill, ring);
        if is_wanted {
            // Away from the curve, which is above the point in a valley.
            let (side, align) = if decibels < 0 {
                (1.0, Align2::CENTER_TOP)
            } else {
                (-1.0, Align2::CENTER_BOTTOM)
            };
            let beside = center + vec2(0.0, side * (POINT_RADIUS + 5.0));
            let font = FontId::proportional(NUMBER_SIZE);
            let color = ui.visuals().strong_text_color();
            let number = with_unit(decibels);
            ui.painter().text(beside, align, number, font, color);
        }
    }
}

fn with_unit(decibels: i8) -> String {
    format!("{} dB", signed(decibels))
}

/// With a minus as wide as the plus.
fn signed(decibels: i8) -> String {
    let sign = match decibels {
        ..0 => "−",
        0 => "",
        1.. => "+",
    };
    format!("{sign}{}", decibels.unsigned_abs())
}

fn hertz(band: usize) -> String {
    let frequency = BANDS[band];
    if frequency < 1_000.0 {
        format!("{frequency:.0}")
    } else {
        format!("{:.0}k", frequency / 1_000.0)
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput};

    use super::*;
    use crate::motion;

    struct Window {
        context: Context,
        tone: Tone,
        is_enabled: bool,
        /// Where the point of each band is drawn, once for its fill and once for
        /// its ring.
        points: Vec<Pos2>,
    }

    impl Window {
        fn new() -> Self {
            let mut window = Self {
                context: Context::default(),
                tone: Tone::default(),
                is_enabled: true,
                points: Vec::new(),
            };
            window.draw(Vec::new());
            window
        }

        fn draw(&mut self, events: Vec<Event>) {
            let input = RawInput {
                events,
                ..RawInput::default()
            };
            let mut output = self.context.run_ui(input, |ui| {
                ui.add_enabled_ui(self.is_enabled, |ui| show(ui, &mut self.tone));
            });
            output.textures_delta.clear();
            let circles = output.shapes.iter().filter_map(|shape| match &shape.shape {
                Shape::Circle(circle) => Some(circle.center),
                _ => None,
            });
            self.points = circles.collect();
        }

        fn is_drawn_at(&self, band: usize, decibels: i8) -> bool {
            let place = self.place(band, decibels);
            self.points.iter().any(|point| point.distance(place) < 0.1)
        }

        /// Where this many decibels are in a band.
        fn place(&self, band: usize, decibels: i8) -> Pos2 {
            let area = self
                .context
                .read_response(Id::unique(("equalizer", band)))
                .unwrap()
                .rect
                .shrink2(vec2(0.0, POINT_RADIUS));
            let share = f32::from(MOST - decibels) / f32::from(2 * MOST);
            pos2(area.center().x, area.top() + share * area.height())
        }

        fn button(&mut self, pos: Pos2, pressed: bool) {
            self.draw(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }

        fn key(&mut self, key: Key) {
            let event = |pressed| Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            self.draw(vec![event(true), event(false)]);
        }
    }

    #[test]
    fn a_point_follows_the_pointer_and_stays_in_its_band() {
        let mut window = Window::new();
        window.button(window.place(2, 0), true);
        assert_eq!(window.tone, Tone::default());
        window.draw(vec![Event::PointerMoved(window.place(2, 7))]);
        assert_eq!(window.tone.bands[2], 7, "before it is let go");
        let beside = window.place(6, -5);
        window.draw(vec![Event::PointerMoved(beside)]);
        let far = beside + vec2(0.0, 900.0);
        window.draw(vec![Event::PointerMoved(far)]);
        window.button(far, false);
        window.draw(vec![Event::PointerMoved(window.place(2, 3))]);
        assert_eq!(window.tone.bands, [0, 0, -MOST, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn points_glide_to_a_preset_but_stay_at_the_pointer() {
        for is_animated in [true, false] {
            let mut window = Window::new();
            motion::set_pace(&window.context, is_animated);
            window.draw(Vec::new());
            window.tone.bands[2] = 8;
            window.draw(Vec::new());
            assert_eq!(window.is_drawn_at(2, 8), !is_animated);
            for _ in 0..60 {
                window.draw(Vec::new());
            }
            assert!(window.is_drawn_at(2, 8));

            window.button(window.place(2, 3), true);
            assert!(window.is_drawn_at(2, 3));
            window.draw(vec![Event::PointerMoved(window.place(2, -9))]);
            assert!(window.is_drawn_at(2, -9));
        }
    }

    #[test]
    fn the_arrow_keys_move_a_point() {
        let mut window = Window::new();
        window.key(Key::Tab);
        window.draw(Vec::new());
        for key in [Key::ArrowUp, Key::ArrowUp, Key::ArrowDown, Key::ArrowUp] {
            window.key(key);
        }
        assert_eq!(window.tone.bands[0], 2);
        assert_eq!(window.tone.bands[1..], [0; 9]);
    }

    #[test]
    fn nothing_moves_while_it_cannot_be_used() {
        let mut window = Window::new();
        window.is_enabled = false;
        window.draw(Vec::new());
        window.button(window.place(4, 9), true);
        window.button(window.place(4, 9), false);
        assert_eq!(window.tone, Tone::default());
    }

    #[test]
    fn the_bands_are_named_as_usual() {
        let names: Vec<String> = (0..BANDS.len()).map(hertz).collect();
        let usual = "31 62 125 250 500 1k 2k 4k 8k 16k";
        assert_eq!(names.join(" "), usual);
    }
}
