//! Moves the record between the player, where it is small, and the sidebar,
//! where it is large.

use eframe::egui::{Id, Rect, Sense, Ui, UiBuilder, Vec2};

use super::App;
use crate::{
    icons::{self, Icon},
    vinyl::Place,
};

const RADIUS_IF_SMALL: f32 = 10.0;
const RADIUS_IF_LARGE: f32 = 15.0;

impl App {
    /// In the corner beside the record, while the pointer is over it. The other
    /// corners are for the tonearm.
    pub(super) fn record_size_button(&mut self, ui: &mut Ui, record: Rect) {
        let id = Id::unique("record size");
        let is_pointed_at = ui.interact(record, id, Sense::hover()).contains_pointer();
        if !is_pointed_at {
            return;
        }
        let is_large = self.record_place() == Place::Sidebar;
        let (radius, name) = if is_large {
            (RADIUS_IF_LARGE, "Shrink")
        } else {
            (RADIUS_IF_SMALL, "Enlarge")
        };
        let area = Rect::from_min_size(record.min, Vec2::splat(2.0 * radius));
        let fill = ui.visuals().widgets.inactive.weak_bg_fill;
        ui.painter().circle_filled(area.center(), radius, fill);
        let mut button = ui.new_child(UiBuilder::new().max_rect(area));
        if icons::small_button(&mut button, Icon::Resize(is_large), radius, name) {
            self.resize_record(!is_large);
        }
    }

    fn resize_record(&mut self, is_large: bool) {
        self.settings.record = if is_large {
            // There is no room for it in a folded one.
            self.settings.is_sidebar_folded = false;
            Place::Sidebar
        } else {
            Place::Player
        };
        self.save_settings();
    }
}
