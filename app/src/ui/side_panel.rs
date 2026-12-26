//! The sidebar can be folded to its pictures, which leaves the page more room.

use eframe::egui::{Context, Id, Panel, Rect, Ui, UiBuilder, Vec2, lerp};

use super::{App, resizing};
use crate::{
    icons::{self, Icon},
    sidebar,
    vinyl::Place,
};

const FOLDED_WIDTH: f32 = 62.0;
const NARROWEST: f32 = 200.0;
const WIDEST: f32 = 420.0;
/// In the smallest window, beside a sidebar that was not resized.
const LEAST_PAGE: f32 = 550.0;
const BUTTON_SIZE: f32 = 34.0;

impl App {
    pub(super) fn side_panel(&mut self, ui: &mut Ui) {
        if self.collection.is_naming() {
            // The name is typed there.
            self.fold_side_panel(false);
        }
        let width = self.side_panel_width(ui.ctx());
        let openness = self.side_panel_openness(ui.ctx());
        Panel::left("playlists").exact_size(width).show(ui, |ui| {
            let center = sidebar::place_of_button(ui.max_rect(), openness);
            self.sidebar(ui, openness);
            let area = Rect::from_center_size(center, Vec2::splat(BUTTON_SIZE));
            self.side_panel_button(&mut ui.new_child(UiBuilder::new().max_rect(area)));
        });
    }

    pub(super) fn side_panel_width(&self, context: &Context) -> f32 {
        let widest = WIDEST.min(context.content_rect().width() - LEAST_PAGE);
        let open = self.settings.sidebar_width.min(widest).max(NARROWEST);
        lerp(FOLDED_WIDTH..=open, self.side_panel_openness(context))
    }

    /// After the page beside it.
    pub(super) fn resize_side_panel(&mut self, ui: &Ui, page: Rect) {
        if self.side_panel_openness(ui.ctx()) < 1.0 {
            return;
        }
        let id = Id::unique("side panel edge");
        let edge = resizing::edge(ui, id, page.left(), page.y_range());
        if let Some(pointer) = edge.interact_pointer_pos().filter(|_| edge.dragged()) {
            let left = ui.ctx().content_rect().left();
            self.settings.sidebar_width = (pointer.x - left).clamp(NARROWEST, WIDEST);
        }
        if edge.drag_stopped() {
            self.save_settings();
        }
    }

    /// From 0 when folded to 1.
    fn side_panel_openness(&self, context: &Context) -> f32 {
        let is_open = !self.settings.is_sidebar_folded;
        context.animate_bool_responsive(Id::unique("side panel"), is_open)
    }

    fn side_panel_button(&mut self, ui: &mut Ui) {
        let is_open = !self.settings.is_sidebar_folded;
        let name = if is_open { "Collapse" } else { "Expand" };
        // The icon tells which it is, as it would be lit nearly always.
        if icons::toggle(ui, Icon::Sidebar(is_open), 16.0, name, false) {
            self.collection.stop_naming();
            self.fold_side_panel(is_open);
        }
    }

    fn fold_side_panel(&mut self, is_folded: bool) {
        if self.settings.is_sidebar_folded != is_folded {
            self.settings.is_sidebar_folded = is_folded;
            self.save_settings();
        }
    }

    /// The record moves to the player while the sidebar is too narrow for it.
    pub(super) fn record_place(&self) -> Place {
        match self.settings.record {
            Place::Sidebar if self.settings.is_sidebar_folded => Place::Player,
            place => place,
        }
    }
}
