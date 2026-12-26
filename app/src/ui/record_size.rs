//! Moves the record between the player, where it is small, and the sidebar,
//! where it is large.

use eframe::egui::{
    Context, Id, LayerId, Order, Rect, Sense, Ui, UiBuilder, Vec2, emath::easing, pos2,
};

use super::{App, VINYL_SIZE};
use crate::{
    icons::{self, Icon},
    motion,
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

    /// From 0 in the player to 1 in the sidebar.
    pub(super) fn record_way(&self, context: &Context) -> f32 {
        let place = self.record_place();
        let is_large = place == Place::Sidebar;
        let id = Id::unique("record way");
        let seconds = if motion::is_animated(context) && place != Place::Off {
            motion::SWING
        } else {
            0.0
        };
        context.animate_bool_with_time_and_easing(id, is_large, seconds, easing::cubic_in_out)
    }

    /// In the player, which closes the gap as the record leaves.
    pub(super) fn leave_room_for_record(&mut self, ui: &mut Ui, way: f32) {
        let center = pos2(
            ui.cursor().left() + VINYL_SIZE / 2.0,
            ui.max_rect().center().y,
        );
        self.small_record = Rect::from_center_size(center, Vec2::splat(VINYL_SIZE));
        ui.add_space((1.0 - way) * (VINYL_SIZE + ui.spacing().item_spacing.x));
    }

    /// Above everything on its way to or from its `large` place.
    pub(super) fn moving_record(&mut self, ui: &mut Ui, large: Rect, way: f32) {
        let area = self.small_record.lerp_towards(&large, way);
        let layer = LayerId::new(Order::Middle, Id::unique("moving record"));
        let mut above = ui.new_child(UiBuilder::new().layer_id(layer).max_rect(area));
        above.set_clip_rect(ui.ctx().content_rect());
        self.record(&above, area);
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
