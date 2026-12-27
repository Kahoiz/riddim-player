//! A see-through copy of what is dragged. It follows the pointer, and falls into
//! the place it is dropped on.

use std::sync::Arc;

use eframe::egui::{
    Color32, Context, CursorIcon, FontId, Galley, Id, LayerId, Order, Pos2, Rect, StrokeKind, Ui,
    UiBuilder, Vec2,
    emath::{TSTransform, easing},
    lerp, pos2,
    text::{LayoutJob, TextWrapping},
    vec2,
};

use super::App;
use crate::{
    collection::Load,
    home::Item,
    icons::{self, Icon},
    landing, motion,
    widgets::{TITLE_SIZE, accent},
};

const PICTURE: f32 = 36.0;
const PADDING: f32 = 6.0;
const TEXT_GAP: f32 = 10.0;
const MOST_TEXT: f32 = 180.0;
const BELOW_SIZE: f32 = 12.0;
const FOLDER_SIZE: f32 = 18.0;
const ROUNDING: u8 = 6;
const OPACITY: f32 = 0.93;
/// Leaves free what the pointer is on.
const FROM_POINTER: Vec2 = vec2(14.0, 10.0);
/// Several lie on a pile, but no more than this can be told apart.
const MOST_ON_PILE: usize = 3;
const PILE_STEP: f32 = 4.0;
/// How long it takes to be lifted, in seconds.
const LIFT: f32 = 0.12;
const SIZE_WHEN_LIFTED: f32 = 0.8;
const SIZE_WHEN_LANDED: f32 = 0.2;

#[derive(Default)]
pub(super) struct Phantom {
    held: Option<Held>,
    falling: Option<Falling>,
}

struct Held {
    load: Load,
    pointer: Pos2,
    since: f64,
}

struct Falling {
    held: Held,
    to: Pos2,
    since: f64,
}

impl App {
    pub(super) fn paint_dragged(&mut self, context: &Context) {
        let now = context.input(|input| input.time);
        let before = self.phantom.held.take();
        if let Some(to) = landing::take(context) {
            self.phantom.falling = before.map(|held| Falling {
                held,
                to,
                since: now,
            });
        } else if let Some(load) = self.dragged(context)
            && let Some(pointer) = context.pointer_latest_pos()
        {
            let since = before.map_or(now, |held| held.since);
            let lifted = share_of(now - since, LIFT);
            let lifted = if motion::is_animated(context) {
                easing::cubic_out(lifted)
            } else {
                1.0
            };
            if lifted < 1.0 {
                context.request_repaint();
            }
            context.set_cursor_icon(CursorIcon::Grabbing);
            let size = lerp(SIZE_WHEN_LIFTED..=1.0, lifted);
            let grown = |_: Pos2| scaled_about(pointer, pointer, size);
            self.paint_copy(context, &load, pointer, lifted, grown);
            self.phantom.held = Some(Held {
                load,
                pointer,
                since,
            });
            return;
        }
        if let Some(falling) = self.phantom.falling.take() {
            self.fall(context, falling, now);
        }
    }

    fn fall(&mut self, context: &Context, falling: Falling, now: f64) {
        let fallen = share_of(now - falling.since, landing::FALL);
        if fallen >= 1.0 {
            return;
        }
        context.request_repaint();
        let way = easing::cubic_in_out(fallen);
        let size = lerp(1.0..=SIZE_WHEN_LANDED, way);
        let to = falling.to;
        let shrunk = |picture: Pos2| scaled_about(picture, picture.lerp(to, way), size);
        let Held { load, pointer, .. } = &falling.held;
        self.paint_copy(context, load, *pointer, 1.0 - fallen.powi(3), shrunk);
        self.phantom.falling = Some(falling);
    }

    fn dragged(&self, context: &Context) -> Option<Load> {
        let load = self.collection.dragged(context);
        load.or_else(|| self.held_on_home().map(|item| Load::Items(vec![item])))
    }

    /// `moved` is given the middle of its picture.
    fn paint_copy(
        &mut self,
        context: &Context,
        load: &Load,
        pointer: Pos2,
        opacity: f32,
        moved: impl Fn(Pos2) -> TSTransform,
    ) {
        let (name, below, count) = match load {
            Load::Folder(name) => (name.clone(), "", 1),
            Load::Items(items) => match items.as_slice() {
                [] => return,
                [item] => (item.name().to_owned(), item.below(), 1),
                items => (format!("{} playlists", items.len()), "", items.len()),
            },
        };
        let window = context.content_rect();
        let layer = LayerId::new(Order::Tooltip, Id::unique("dragged"));
        let place = UiBuilder::new().layer_id(layer).max_rect(window);
        let mut ui = Ui::new(context.clone(), Id::unique("dragged"), place);
        ui.multiply_opacity(OPACITY * opacity);

        let name = lay_out(&ui, name, TITLE_SIZE, ui.visuals().strong_text_color());
        let below = (!below.is_empty()).then(|| {
            let color = ui.visuals().weak_text_color();
            lay_out(&ui, below.to_owned(), BELOW_SIZE, color)
        });
        let lines = [Some(name), below];
        let lines = lines.iter().flatten();
        let text = lines.clone().fold(Vec2::ZERO, |all, line| {
            vec2(all.x.max(line.size().x), all.y + line.size().y)
        });
        let width = PADDING + PICTURE + TEXT_GAP + text.x + TEXT_GAP;
        let area = beside(pointer, vec2(width, PICTURE + 2.0 * PADDING), window);

        for depth in (0..count.min(MOST_ON_PILE)).rev() {
            paint_card(&ui, area.translate(Vec2::splat(PILE_STEP * depth as f32)));
        }
        let corner = area.min + Vec2::splat(PADDING);
        let picture = Rect::from_min_size(corner, Vec2::splat(PICTURE));
        match load {
            Load::Folder(_) => {
                let color = accent(&ui);
                icons::paint(ui.painter(), Icon::Folder, picture, FOLDER_SIZE, color);
            }
            Load::Items(items) => self.item_picture(&ui, &items[0], picture),
        }
        let mut line_top = pos2(picture.right() + TEXT_GAP, area.center().y - text.y / 2.0);
        for line in lines {
            ui.painter()
                .galley(line_top, line.clone(), Color32::PLACEHOLDER);
            line_top.y += line.size().y;
        }
        context.transform_layer_shapes(layer, moved(picture.center()));
    }

    /// Songs can be taken elsewhere too, and are known to the collection.
    fn held_on_home(&self) -> Option<Item> {
        let held = self.home_page.held_uri()?;
        let mut items = self.home.modules.iter().flat_map(|module| &module.items);
        items.find(|item| item.uri() == held).cloned()
    }
}

/// From 0 to 1.
fn share_of(age: f64, seconds: f32) -> f32 {
    (age as f32 / seconds).clamp(0.0, 1.0)
}

/// Puts what is at `from` at `to`, with everything around it in this `size`.
fn scaled_about(from: Pos2, to: Pos2, size: f32) -> TSTransform {
    TSTransform::new(to.to_vec2() - size * from.to_vec2(), size)
}

fn paint_card(ui: &Ui, area: Rect) {
    let visuals = ui.visuals();
    let shadow = visuals.popup_shadow.as_shape(area, ROUNDING);
    ui.painter().add(shadow);
    ui.painter().rect(
        area,
        ROUNDING,
        visuals.window_fill,
        visuals.window_stroke,
        StrokeKind::Inside,
    );
}

fn lay_out(ui: &Ui, text: String, size: f32, color: Color32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text, FontId::proportional(size), color);
    job.wrap = TextWrapping::truncate_at_width(MOST_TEXT);
    ui.painter().layout_job(job)
}

/// Below the pointer on its right, unless that is outside the `window`.
fn beside(pointer: Pos2, size: Vec2, window: Rect) -> Rect {
    let mut corner = pointer + FROM_POINTER;
    corner.x = corner.x.min(window.right() - size.x);
    if corner.y + size.y > window.bottom() {
        corner.y = pointer.y - FROM_POINTER.y - size.y;
    }
    Rect::from_min_size(corner, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stays_in_the_window_and_off_the_pointer() {
        let window = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        for pointer in [
            (100.0, 100.0),
            (790.0, 300.0),
            (300.0, 590.0),
            (799.0, 599.0),
        ] {
            let pointer = Pos2::from(pointer);
            let area = beside(pointer, vec2(200.0, 48.0), window);
            assert!(window.contains_rect(area), "{pointer:?}");
            assert!(!area.contains(pointer), "{pointer:?}");
        }
    }
}
