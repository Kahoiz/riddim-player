//! What to start an empty page from.

use eframe::egui::{
    Color32, CornerRadius, Id, Popup, Pos2, Rect, Response, RichText, Role, Sense, Ui, Vec2,
    WidgetInfo, pos2, vec2,
};

use super::{App, GAP, ROUNDING};
use crate::{
    collection::paint_empty_slot,
    home::{COLUMNS, Home, Layout, Look, Module, Preset},
    widgets::{one_line, paint_focus, paint_row, pressed},
};

const SKETCH: Vec2 = vec2(172.0, 116.0);
/// That the page in a sketch is high.
const ROWS: f32 = 12.0;
const PADDING: f32 = 8.0;
const NAME_HEIGHT: f32 = 26.0;
/// Of the strokes that stand for names, and between things.
const LINE: f32 = 2.0;
const SPACE: f32 = 3.0;

impl App {
    pub(super) fn presets(&mut self, ui: &mut Ui) {
        ui.weak("Start with");
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(GAP);
            for preset in Preset::ALL {
                let (response, picture) = card(ui, preset.name());
                let mut page = Home::default();
                preset.fill(&mut page, |_| Vec::new());
                sketch(ui, picture, &page.modules, self.settings.home.layout);
                if pressed(ui, &response) {
                    self.start_with(preset);
                }
            }
            let (response, picture) = card(ui, "Empty");
            paint_empty_slot(ui, picture);
            Popup::menu(&response).show(|ui| self.kinds(ui));
        });
    }

    fn start_with(&mut self, preset: Preset) {
        let mut home = self.home.as_ref().clone();
        preset.fill(&mut home, |kind| self.own_items(kind));
        self.change_home(|now| *now = home);
    }
}

/// Gives where its picture goes.
fn card(ui: &mut Ui, name: &str) -> (Response, Rect) {
    let size = SKETCH + vec2(2.0 * PADDING, PADDING + NAME_HEIGHT);
    let (_, area) = ui.allocate_space(size);
    let response = ui.interact(area, Id::unique(("preset", name)), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    paint_row(ui, area, false, response.hovered());
    paint_focus(ui, &response);
    let picture = Rect::from_min_size(area.min + Vec2::splat(PADDING), SKETCH);
    let below = Rect::from_min_max(
        pos2(picture.left(), picture.bottom()),
        pos2(picture.right(), area.bottom()),
    );
    one_line(ui, below, RichText::new(name).strong());
    (response, picture)
}

fn sketch(ui: &Ui, area: Rect, modules: &[Module], layout: Layout) {
    let visuals = ui.visuals();
    let shade = |share: f32| {
        visuals
            .panel_fill
            .lerp_to_gamma(visuals.strong_text_color(), share)
    };
    let painter = ui.painter().with_clip_rect(area);
    painter.rect_filled(area, CornerRadius::same(ROUNDING / 2), visuals.panel_fill);
    let step = vec2(area.width() / COLUMNS as f32, area.height() / ROWS);
    let mut top = 0;
    for module in modules {
        let block = module.block;
        let (column, row, width, height) = match layout {
            Layout::Board => (block.column, block.row, block.width, block.height),
            Layout::Shelves => (0, top, COLUMNS, block.shelf_height),
        };
        top += block.shelf_height;
        let corner = area.min + vec2(column as f32, row as f32) * step;
        let place = Rect::from_min_size(corner, vec2(width as f32, height as f32) * step);
        let place = place.shrink(1.0);
        if layout == Layout::Board {
            painter.rect_filled(place, CornerRadius::same(2), shade(0.1));
        }
        let bar = |corner: Pos2, size: Vec2, color: Color32| {
            let bar = Rect::from_min_size(corner, size).intersect(place);
            painter.rect_filled(bar, CornerRadius::ZERO, color);
        };
        let inside = place.shrink(SPACE);
        bar(inside.min, vec2(18.0, LINE), shade(0.5));
        let below = inside.with_min_y(inside.top() + LINE + SPACE);
        match module.look {
            Look::Rows => {
                let cover = 2.0 * SPACE;
                let mut corner = below.min;
                while corner.y + cover <= below.bottom() {
                    bar(corner, Vec2::splat(cover), shade(0.35));
                    let name = corner + vec2(cover + SPACE, (cover - LINE) / 2.0);
                    bar(name, vec2(below.width() * 0.45, LINE), shade(0.25));
                    corner.y += cover + SPACE;
                }
            }
            Look::Covers => {
                let cover = below.height() - LINE - SPACE;
                let mut corner = below.min;
                while corner.x + cover <= below.right() {
                    bar(corner, Vec2::splat(cover), shade(0.35));
                    let name = corner + vec2(0.0, cover + SPACE);
                    bar(name, vec2(cover * 0.7, LINE), shade(0.25));
                    corner.x += cover + SPACE;
                }
            }
        }
    }
}
