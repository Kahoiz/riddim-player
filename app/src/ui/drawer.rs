//! Slides in from the right, over the page, with the queue or the options.

use std::time::Instant;

use eframe::egui::{
    Area, Color32, Context, CornerRadius, DragAndDrop, Frame, Id, Key, LayerId, Order, Popup, Rect,
    Sense, Ui, UiBuilder, emath::easing, vec2,
};

use super::{App, header, resizing};
use crate::motion::{Entrance, Way};

const NARROWEST: f32 = 480.0;
const WIDEST: f32 = 800.0;
/// Of the window, beside it.
const LEAST_BESIDE: f32 = 260.0;
/// How dark the page becomes behind it.
const DIMMED: f32 = 0.4;
/// The same as above a page, so that the buttons stay in place.
const ABOVE: f32 = 6.0;

/// In the order of their buttons.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub(super) enum Contents {
    Queue,
    Options,
}

pub(super) struct Drawer {
    is_open: bool,
    /// Still shown while it slides away.
    contents: Contents,
    /// Of the contents, when they take the place of others.
    entrance: Entrance,
    /// Something was typed, dragged or picked, which Escape ends first.
    was_busy: bool,
}

impl Default for Drawer {
    fn default() -> Self {
        Self {
            is_open: false,
            contents: Contents::Queue,
            entrance: Entrance::new(Way::AtOnce),
            was_busy: false,
        }
    }
}

impl Drawer {
    pub(super) fn is_open(&self) -> bool {
        self.is_open
    }

    pub(super) fn shows(&self, contents: Contents) -> bool {
        self.is_open && self.contents == contents
    }

    pub(super) fn open(&mut self, contents: Contents) {
        self.entrance = Entrance::new(if !self.is_open || contents == self.contents {
            Way::AtOnce
        } else if contents > self.contents {
            Way::FromRight
        } else {
            Way::FromLeft
        });
        self.is_open = true;
        self.contents = contents;
    }

    pub(super) fn close(&mut self) {
        self.is_open = false;
    }
}

impl App {
    /// After the page and the side panel, which it covers.
    pub(super) fn drawer(&mut self, ui: &Ui, page: Rect) {
        let context = ui.ctx();
        if !self.drawer.shows(Contents::Queue) {
            // What cannot be seen is not left picked.
            self.picked_in_queue.clear();
        }
        let id = Id::unique("drawer");
        let openness = easing::cubic_out(context.animate_bool(id, self.drawer.is_open));
        if openness == 0.0 {
            return;
        }
        let window = page.with_min_x(context.content_rect().left());
        let widest = WIDEST.min(window.width() - LEAST_BESIDE);
        let width = self.settings.drawer_width.min(widest).max(NARROWEST);
        let hidden = vec2((1.0 - openness) * width, 0.0);
        let area = page.with_min_x(page.right() - width).translate(hidden);

        let shade = Color32::BLACK.gamma_multiply(DIMMED * openness);
        ui.painter().rect_filled(window, CornerRadius::ZERO, shade);
        if self.drawer.is_open && self.is_drawer_left(context, window) {
            self.drawer.close();
            // A second click right after this one is not meant for the page.
            self.page_turned = Instant::now();
            context.request_repaint();
        }

        // A click that only closes a menu is not meant for what is picked.
        let is_menu_open = Popup::is_any_open(context);
        let shown = Area::new(id)
            .order(Order::Middle)
            .fixed_pos(area.min)
            .constrain(false)
            .fade_in(false)
            .show(context, |ui| {
                ui.set_clip_rect(page);
                paint_background(ui, area);
                ui.allocate_rect(area, Sense::hover());
                ui.set_clip_rect(area.intersect(page));
                self.drawer_contents(ui, area);
                ui.set_clip_rect(page);
                self.resize_drawer(ui, area);
            });
        // Nothing in the drawer took it: it is beside the songs.
        if shown.response.clicked() && !is_menu_open {
            self.picked_in_queue.clear();
        }
        // What moves over the page stays behind it.
        context.move_to_top(LayerId::new(Order::Middle, id));
        self.drawer.was_busy = is_busy(context) || !self.picked_queued().is_empty();
    }

    fn drawer_contents(&mut self, ui: &mut Ui, area: Rect) {
        let inside = area - Frame::central_panel(ui.style()).inner_margin;
        let ui = &mut ui.new_child(UiBuilder::new().max_rect(inside));
        ui.add_space(ABOVE);
        let name_ends_at = header::show_in_drawer(self, ui);

        let contents = self.drawer.contents;
        self.drawer.entrance.advance(ui.ctx());
        let offset = vec2(self.drawer.entrance.page_offset(), 0.0);
        let place = UiBuilder::new()
            .scope_id(Id::unique(("drawer", contents as u8)))
            .max_rect(ui.available_rect_before_wrap().translate(offset));
        let ui = &mut ui.new_child(place);
        ui.multiply_opacity(self.drawer.entrance.page_opacity());
        match contents {
            Contents::Queue => self.queue_page(ui, name_ends_at),
            Contents::Options => self.options_page(ui, name_ends_at),
        }
    }

    fn resize_drawer(&mut self, ui: &Ui, area: Rect) {
        let id = Id::unique("drawer edge");
        let edge = resizing::edge(ui, id, area.left(), area.y_range());
        if let Some(pointer) = edge.interact_pointer_pos().filter(|_| edge.dragged()) {
            self.settings.drawer_width = (area.right() - pointer.x).clamp(NARROWEST, WIDEST);
        }
        if edge.drag_stopped() {
            self.save_settings();
        }
    }

    /// With a click beside it, or Escape. Nothing else beside it can be pointed
    /// at, but songs can be dragged from there.
    fn is_drawer_left(&self, context: &Context, window: Rect) -> bool {
        // What is dragged can be dropped there.
        let is_clicked = !DragAndDrop::has_any_payload(context) && {
            let cover = Area::new(cover_id().with("area"))
                .order(Order::Background)
                .fixed_pos(window.min)
                .constrain(false)
                .fade_in(false)
                .show(context, |ui| {
                    ui.allocate_rect(window, Sense::hover());
                    ui.interact(window, cover_id(), Sense::click_and_drag())
                });
            cover.inner.clicked() || cover.inner.secondary_clicked()
        };
        let is_escaped =
            context.input(|input| input.key_pressed(Key::Escape)) && !self.drawer.was_busy;
        // Those only close a menu that is open.
        (is_clicked || is_escaped) && !Popup::is_any_open(context) && self.whats_new.is_none()
    }

    /// Before the page is drawn: what is dragged from under the cover is what
    /// lies there.
    pub(super) fn drag_from_beside_drawer(&self, context: &Context) {
        let cover = context.read_response(cover_id());
        if !self.drawer.is_open || !cover.is_some_and(|cover| cover.drag_started()) {
            return;
        }
        let Some(from) = context.input(|input| input.pointer.press_origin()) else {
            return;
        };
        let dragged = context.viewport(|viewport| {
            let page = viewport.prev_pass.widgets.get_layer(LayerId::background());
            let there = page.filter(|widget| {
                widget.enabled && widget.sense.senses_drag() && widget.interact_rect.contains(from)
            });
            there.last().map(|widget| widget.id)
        });
        if let Some(dragged) = dragged {
            context.set_dragged_id(dragged);
        }
    }
}

/// Over everything beside the drawer.
fn cover_id() -> Id {
    Id::unique("beside the drawer")
}

fn is_busy(context: &Context) -> bool {
    context.text_edit_focused() || DragAndDrop::has_any_payload(context)
}

fn paint_background(ui: &Ui, area: Rect) {
    let visuals = ui.visuals();
    let painter = ui.painter();
    painter.add(visuals.window_shadow.as_shape(area, CornerRadius::ZERO));
    painter.rect_filled(area, CornerRadius::ZERO, visuals.panel_fill);
    let edge = visuals.widgets.noninteractive.bg_stroke;
    painter.vline(area.left(), area.y_range(), edge);
}
