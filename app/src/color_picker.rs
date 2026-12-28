//! A swatch that opens a square of shades, a strip of hues and a field for the
//! code of any colour.

use std::{f32::consts::TAU, ops::RangeInclusive};

use eframe::egui::{
    Color32, CursorIcon, EventFilter, Id, Key, Mesh, Painter, Popup, PopupCloseBehavior, Pos2,
    Rect, Response, Role, Sense, Shape, Stroke, StrokeKind, TextEdit, TextureId, Ui, Vec2,
    WidgetInfo, emath::remap_clamp, epaint::RectShape, pos2, vec2,
};

use crate::{
    rgb::{Hsv, Rgb},
    widgets::{paint_focus, pressed},
};

const SQUARE: Vec2 = vec2(200.0, 140.0);
const STRIP_HEIGHT: f32 = 14.0;
const GAP: f32 = 10.0;
const KNOB_RADIUS: f32 = 6.0;
/// Longer than a code, so that one pasted with spaces around it is not cut.
const LONGEST_TEXT: usize = 16;
/// Of the way across, with an arrow key.
const STEP: f32 = 0.02;
const HUES: usize = 6;
const WHEEL_STEPS: usize = 36;
const SWATCH_SIZE: f32 = 26.0;
const SWATCH_RADIUS: f32 = 8.0;
pub const SAMPLE_SIZE: f32 = 40.0;
const SAMPLE_RADIUS: f32 = 15.0;

/// Whether it was chosen just now.
pub fn swatch(ui: &mut Ui, name: &str, color: Color32, is_chosen: bool) -> bool {
    let response = swatch_area(ui, SWATCH_SIZE, name, is_chosen);
    let center = response.rect.center();
    ui.painter().circle_filled(center, SWATCH_RADIUS, color);
    paint_swatch_edge(ui, SWATCH_RADIUS, &response, is_chosen);
    let is_pressed = pressed(ui, &response);
    response.on_hover_text(name);
    is_pressed
}

/// The part of `picture` between two shares of its width, as a larger swatch.
pub fn sample(
    ui: &mut Ui,
    name: &str,
    picture: TextureId,
    part: RangeInclusive<f32>,
    is_chosen: bool,
) -> bool {
    let response = swatch_area(ui, SAMPLE_SIZE, name, is_chosen);
    let area = Rect::from_center_size(response.rect.center(), Vec2::splat(2.0 * SAMPLE_RADIUS));
    let part = Rect::from_x_y_ranges(part, 0.0..=1.0);
    let disc = RectShape::filled(area, SAMPLE_RADIUS, Color32::WHITE);
    ui.painter().add(disc.with_texture(picture, part));
    paint_swatch_edge(ui, SAMPLE_RADIUS, &response, is_chosen);
    let is_pressed = pressed(ui, &response);
    response.on_hover_text(name);
    is_pressed
}

/// Opens the picker, which starts at `shown`. `own` is what was picked in it
/// before, if that is the choice.
pub fn own_swatch(ui: &mut Ui, name: &str, own: Option<Rgb>, shown: Color32) -> Option<Rgb> {
    let response = custom_swatch(ui, own);
    let id = Id::unique(("color", name));
    let before = own.unwrap_or_else(|| shown.into());
    let mut picked = before;
    Popup::menu(&response)
        .id(id)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| show(ui, id, &mut picked));
    (picked != before).then_some(picked)
}

/// The swatch of a colour of one's own: that colour, or a wheel of all of them
/// while none is picked. For where the picker is shown by other means than a
/// menu of its own, as within a menu.
pub fn custom_swatch(ui: &mut Ui, own: Option<Rgb>) -> Response {
    let response = swatch_area(ui, SWATCH_SIZE, "Custom color", own.is_some());
    let center = response.rect.center();
    match own {
        Some(own) => {
            let painter = ui.painter();
            painter.circle_filled(center, SWATCH_RADIUS, own);
        }
        None => paint_wheel(ui.painter(), center),
    }
    paint_swatch_edge(ui, SWATCH_RADIUS, &response, own.is_some());
    response.on_hover_text("Custom color")
}

fn swatch_area(ui: &mut Ui, size: f32, name: &str, is_chosen: bool) -> Response {
    let (_, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, is_chosen, name));
    response
}

fn paint_swatch_edge(ui: &Ui, radius: f32, response: &Response, is_chosen: bool) {
    let center = response.rect.center();
    let painter = ui.painter();
    // Some are close to the color behind them.
    let outline = ui.visuals().widgets.noninteractive.bg_stroke;
    painter.circle_stroke(center, radius, outline);
    paint_focus(ui, response);
    if is_chosen || response.hovered() {
        let ring = if is_chosen {
            ui.visuals().strong_text_color()
        } else {
            ui.visuals().weak_text_color()
        };
        painter.circle_stroke(center, radius + 3.0, Stroke::new(1.5, ring));
    }
}

fn pure(hue: f32) -> Color32 {
    let hsv = Hsv {
        hue,
        saturation: 1.0,
        value: 1.0,
    };
    Rgb::from(hsv).into()
}

fn paint_wheel(painter: &Painter, center: Pos2) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, Color32::WHITE);
    for step in 0..=WHEEL_STEPS {
        let share = step as f32 / WHEEL_STEPS as f32;
        let edge = center + SWATCH_RADIUS * Vec2::angled(share * TAU);
        mesh.colored_vertex(edge, pure(share));
        if step > 0 {
            mesh.add_triangle(0, step as u32, step as u32 + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// The picker itself, with nothing around it.
pub fn show(ui: &mut Ui, id: Id, color: &mut Rgb) {
    ui.set_width(SQUARE.x);
    ui.spacing_mut().item_spacing.y = GAP;
    // Grey has no hue, and black no saturation either. They are not lost on the
    // way through.
    let remembered = ui.data(|data| data.get_temp::<Hsv>(id));
    let mut hsv = remembered
        .filter(|hsv| Rgb::from(*hsv) == *color)
        .unwrap_or_else(|| (*color).into());

    let before = hsv;
    shades(ui, id.with("shades"), &mut hsv);
    hues(ui, id.with("hues"), &mut hsv);
    if hsv != before {
        *color = hsv.into();
    }
    if let Some(typed) = code(ui, id.with("code"), *color) {
        *color = typed;
        hsv = typed.into();
    }
    ui.data_mut(|data| data.insert_temp(id, hsv));
}

/// Paler to the left and darker towards the bottom.
fn shades(ui: &mut Ui, id: Id, hsv: &mut Hsv) {
    let (_, area) = ui.allocate_space(SQUARE);
    let response = ui
        .interact(area, id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::Crosshair);
    if let Some(pointer) = held_at(&response) {
        hsv.saturation = remap_clamp(pointer.x, area.x_range(), 0.0..=1.0);
        hsv.value = remap_clamp(pointer.y, area.y_range(), 1.0..=0.0);
    }
    let steps = arrow_steps(ui, &response);
    hsv.saturation = (hsv.saturation + steps.x).clamp(0.0, 1.0);
    hsv.value = (hsv.value - steps.y).clamp(0.0, 1.0);
    response.widget_info(|| {
        let shade = f64::from(hsv.saturation);
        WidgetInfo::slider(ui.is_enabled(), shade, "Shade")
    });

    let hue = pure(hsv.hue);
    let painter = ui.painter();
    painter.add(gradient(area, [Color32::WHITE, hue, Color32::WHITE, hue]));
    let clear = Color32::TRANSPARENT;
    let down = [clear, clear, Color32::BLACK, Color32::BLACK];
    painter.add(gradient(area, down));
    paint_edge(ui, area, &response);
    let knob = pos2(
        area.left() + hsv.saturation * area.width(),
        area.bottom() - hsv.value * area.height(),
    );
    paint_knob(ui, knob, Rgb::from(*hsv).into());
}

fn hues(ui: &mut Ui, id: Id, hsv: &mut Hsv) {
    let (_, area) = ui.allocate_space(vec2(SQUARE.x, STRIP_HEIGHT));
    let response = ui
        .interact(area, id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::ResizeHorizontal);
    if let Some(pointer) = held_at(&response) {
        hsv.hue = remap_clamp(pointer.x, area.x_range(), 0.0..=1.0);
    }
    hsv.hue = (hsv.hue + arrow_steps(ui, &response).x).clamp(0.0, 1.0);
    response.widget_info(|| {
        let hue = f64::from(hsv.hue);
        WidgetInfo::slider(ui.is_enabled(), hue, "Hue")
    });

    let painter = ui.painter();
    let width = area.width() / HUES as f32;
    for part in 0..HUES {
        let left = area.left() + part as f32 * width;
        let part_area = Rect::from_min_size(pos2(left, area.top()), vec2(width, area.height()));
        let from = pure(part as f32 / HUES as f32);
        let to = pure((part + 1) as f32 / HUES as f32);
        painter.add(gradient(part_area, [from, to, from, to]));
    }
    paint_edge(ui, area, &response);
    let knob = pos2(area.left() + hsv.hue * area.width(), area.center().y);
    paint_knob(ui, knob, pure(hsv.hue));
}

/// What was typed just now, if it is a colour.
fn code(ui: &mut Ui, id: Id, color: Rgb) -> Option<Rgb> {
    let typed = ui.data(|data| data.get_temp::<String>(id));
    let mut text = typed.unwrap_or_else(|| color.hex());
    let field = ui.add(
        TextEdit::singleline(&mut text)
            .id(id)
            .char_limit(LONGEST_TEXT)
            .margin(vec2(10.0, 5.0))
            .desired_width(f32::INFINITY),
    );
    let read = Rgb::read(&text);
    if field.has_focus() {
        ui.data_mut(|data| data.insert_temp(id, text));
    } else {
        ui.data_mut(|data| data.remove_temp::<String>(id));
    }
    read.filter(|read| field.changed() && *read != color)
}

fn held_at(response: &Response) -> Option<Pos2> {
    let is_held = response.is_pointer_button_down_on();
    response.interact_pointer_pos().filter(|_| is_held)
}

/// Once Tab has led there.
fn arrow_steps(ui: &Ui, response: &Response) -> Vec2 {
    if !response.has_focus() {
        return Vec2::ZERO;
    }
    let arrows = EventFilter {
        horizontal_arrows: true,
        vertical_arrows: true,
        ..EventFilter::default()
    };
    ui.memory_mut(|memory| memory.set_focus_lock_filter(response.id, arrows));
    let presses = |key| ui.input(|input| input.num_presses(key)) as f32;
    STEP * vec2(
        presses(Key::ArrowRight) - presses(Key::ArrowLeft),
        presses(Key::ArrowDown) - presses(Key::ArrowUp),
    )
}

/// The colours are those of the corners, as they are read.
fn gradient(area: Rect, colors: [Color32; 4]) -> Shape {
    let mut mesh = Mesh::default();
    let corners = [
        area.left_top(),
        area.right_top(),
        area.left_bottom(),
        area.right_bottom(),
    ];
    for (corner, color) in corners.into_iter().zip(colors) {
        mesh.colored_vertex(corner, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    Shape::mesh(mesh)
}

fn paint_edge(ui: &Ui, area: Rect, response: &Response) {
    let line = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter().rect_stroke(area, 0, line, StrokeKind::Outside);
    paint_focus(ui, response);
}

fn paint_knob(ui: &Ui, center: Pos2, color: Color32) {
    let painter = ui.painter();
    // One of the two can be seen on any colour.
    painter.circle_filled(center, KNOB_RADIUS + 1.0, Color32::from_black_alpha(140));
    painter.circle(center, KNOB_RADIUS, color, Stroke::new(2.0, Color32::WHITE));
}
