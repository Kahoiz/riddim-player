//! The sidebar can be folded away, so that the page gets the whole window.

use eframe::egui::{Context, Id, Panel, Ui, UiBuilder};

use super::{App, SIDEBAR_WIDTH};
use crate::{
    icons::{self, Icon},
    vinyl::Place,
};

impl App {
    pub(super) fn side_panel(&mut self, ui: &mut Ui) {
        let width = self.side_panel_width(ui.ctx());
        if width == 0.0 {
            return;
        }
        Panel::left("playlists").exact_size(width).show(ui, |ui| {
            // It slides out of the window as it is, instead of being squeezed.
            let shown = ui.max_rect();
            let whole = shown.with_min_x(shown.left() - (SIDEBAR_WIDTH - width));
            ui.set_clip_rect(ui.clip_rect().intersect(shown));
            self.sidebar(&mut ui.new_child(UiBuilder::new().max_rect(whole)));
        });
    }

    pub(super) fn side_panel_width(&self, context: &Context) -> f32 {
        let is_open = !self.settings.is_sidebar_folded;
        SIDEBAR_WIDTH * context.animate_bool_responsive(Id::unique("side panel"), is_open)
    }

    pub(super) fn side_panel_button(&mut self, ui: &mut Ui) {
        let is_open = !self.settings.is_sidebar_folded;
        let name = if is_open {
            "Hide the side panel"
        } else {
            "Show the side panel"
        };
        // The icon tells which it is, as it would be lit nearly always.
        if icons::toggle(ui, Icon::Sidebar(is_open), 16.0, name, false) {
            self.fold_side_panel(is_open);
        }
    }

    pub(super) fn fold_side_panel(&mut self, is_folded: bool) {
        if self.settings.is_sidebar_folded != is_folded {
            self.settings.is_sidebar_folded = is_folded;
            self.save_settings();
        }
    }

    /// The record moves to the player while the sidebar is folded away.
    pub(super) fn record_place(&self) -> Place {
        match self.settings.record {
            Place::Sidebar if self.settings.is_sidebar_folded => Place::Player,
            place => place,
        }
    }
}
