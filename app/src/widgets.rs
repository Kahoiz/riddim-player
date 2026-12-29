//! Pieces shared by the sidebar and the song list.

use eframe::egui::{
    Align, Align2, Color32, CornerRadius, FontId, Id, Label, Layout, Pos2, Rect, Response,
    RichText, Sense, Stroke, StrokeKind, TextureId, Ui, UiBuilder, epaint::RectShape, pos2,
};

use crate::motion;

/// Of a picture.
const WHOLE: Rect = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));

/// Of what may be a long list in a menu.
pub const MENU_HEIGHT: f32 = 320.0;

/// For what is on, chosen or playing. egui has it as the colour of links.
pub fn accent(ui: &Ui) -> Color32 {
    ui.visuals().hyperlink_color
}

/// Reacts when the button goes down, a moment sooner than a full click.
pub fn pressed(ui: &Ui, response: &Response) -> bool {
    let is_pointed_at = response.enabled() && response.contains_pointer();
    let with_pointer = is_pointed_at && ui.input(|input| input.pointer.primary_pressed());
    with_pointer || pressed_with_keys(ui, response)
}

/// Space or Enter, once Tab has led there.
pub fn pressed_with_keys(ui: &Ui, response: &Response) -> bool {
    // A click with the pointer has been seen when the button went down.
    response.clicked() && !ui.input(|input| input.pointer.any_click())
}

/// Shows where Tab has led.
pub fn paint_focus(ui: &Ui, response: &Response) {
    if response.has_focus() {
        let stroke = Stroke::new(1.5, accent(ui));
        let area = response.rect.shrink(1.0);
        ui.painter()
            .rect_stroke(area, CornerRadius::same(4), stroke, StrokeKind::Inside);
    }
}

pub fn paint_row(ui: &Ui, area: Rect, selected: bool, hovered: bool) {
    let fill = if selected {
        ui.visuals().widgets.active.weak_bg_fill
    } else if hovered {
        ui.visuals().widgets.hovered.weak_bg_fill
    } else {
        return;
    };
    ui.painter().rect_filled(area, CornerRadius::same(4), fill);
}

/// Marks one of several picked at once.
pub fn paint_picked(ui: &Ui, area: Rect) {
    let fill = accent(ui).gamma_multiply(0.25);
    ui.painter().rect_filled(area, CornerRadius::same(4), fill);
}

/// The line below the one that is shown is up to the caller.
pub fn tab(ui: &Ui, id: Id, area: Rect, name: &str, is_shown: bool) -> Response {
    let response = ui.interact(area, id, Sense::click());
    let color = if is_shown || response.hovered() {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let font = FontId::proportional(14.0);
    ui.painter()
        .text(area.center(), Align2::CENTER_CENTER, name, font, color);
    response
}

pub fn paint_cover(ui: &Ui, cover: Option<TextureId>, area: Rect) {
    match cover {
        Some(texture) => {
            let shown = opacity(ui, texture);
            if shown < 1.0 {
                paint_no_cover(ui, area);
            }
            ui.painter()
                .image(texture, area, WHOLE, Color32::WHITE.gamma_multiply(shown));
        }
        None => paint_no_cover(ui, area),
    }
}

/// The corners of a portrait.
pub fn round(area: Rect) -> CornerRadius {
    CornerRadius::from(area.width() / 2.0)
}

/// For artists.
pub fn paint_portrait(ui: &Ui, portrait: Option<TextureId>, area: Rect) {
    let round = round(area);
    let shown = portrait.map_or(0.0, |portrait| opacity(ui, portrait));
    if shown < 1.0 {
        let fill = ui.visuals().faint_bg_color;
        ui.painter().rect_filled(area, round, fill);
    }
    if let Some(portrait) = portrait {
        let tint = Color32::WHITE.gamma_multiply(shown);
        let shape = RectShape::filled(area, round, tint).with_texture(portrait, WHOLE);
        ui.painter().add(shape);
    }
}

/// Four covers make a collage; with fewer, the first fills the picture.
pub fn paint_covers(
    ui: &Ui,
    covers: &[String],
    area: Rect,
    cover: &mut dyn FnMut(&str) -> Option<TextureId>,
) {
    let [_, _, _, _] = covers else {
        paint_cover(ui, covers.first().and_then(|id| cover(id)), area);
        return;
    };
    for (id, quarter) in covers.iter().zip(quarters(area)) {
        paint_cover(ui, cover(id), quarter);
    }
}

/// Where the covers of a collage lie, in the order they are read.
pub fn quarters(area: Rect) -> [Rect; 4] {
    let (top, bottom) = area.split_top_bottom_at_fraction(0.5);
    let (first, second) = top.split_left_right_at_fraction(0.5);
    let (third, fourth) = bottom.split_left_right_at_fraction(0.5);
    [first, second, third, fourth]
}

/// Covers fade in when they are first drawn.
fn opacity(ui: &Ui, cover: TextureId) -> f32 {
    motion::fade_in(ui.ctx(), Id::unique(("cover", cover)))
}

/// Nothing behind the cover can be seen.
pub fn is_fully_shown(ui: &Ui, cover: TextureId) -> bool {
    opacity(ui, cover) >= 1.0
}

fn paint_no_cover(ui: &Ui, area: Rect) {
    let fill = ui.visuals().faint_bg_color;
    ui.painter().rect_filled(area, CornerRadius::same(3), fill);
}

pub fn two_lines(ui: &mut Ui, area: Rect, title: &str, below: &str, highlighted: bool) {
    let (top, bottom) = area.split_top_bottom_at_fraction(0.5);
    title_line(ui, top, title, highlighted);
    one_line(ui, bottom, RichText::new(below).size(12.0).weak());
}

pub const TITLE_SIZE: f32 = 14.0;

pub fn title_line(ui: &mut Ui, area: Rect, title: &str, highlighted: bool) {
    let title = RichText::new(title).size(TITLE_SIZE);
    let title = if highlighted {
        title.color(accent(ui))
    } else {
        title.strong()
    };
    one_line(ui, area, title);
}

pub fn one_line(ui: &mut Ui, area: Rect, text: RichText) {
    let place = UiBuilder::new()
        .max_rect(area)
        .layout(Layout::left_to_right(Align::Center));
    ui.new_child(place)
        .add(Label::new(text).truncate().selectable(false));
}
