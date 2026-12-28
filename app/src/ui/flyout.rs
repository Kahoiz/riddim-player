//! A small panel above the icon in the tray, opened with a click on it: what
//! plays, with large buttons, without the window of Riddim.

use eframe::egui::{
    Align, Button, Color32, Context, CornerRadius, Frame, Key, Label, Layout, Margin, Pos2, Rect,
    RichText, Sense, Stroke, TextureHandle, Ui, Vec2, ViewportBuilder, ViewportCommand, ViewportId,
    pos2, vec2,
};

use super::{App, restart_banner::readable_on};
use crate::{
    icons::{self, Icon},
    player::Command,
    widgets::{accent, paint_cover, pressed},
};

/// In points.
const SIZE: Vec2 = vec2(292.0, 520.0);
const MARGIN: f32 = 16.0;
/// Between the panel and the icon, and the edge of the screen.
const GAP: f32 = 12.0;
const BUTTON_HEIGHT: f32 = 40.0;
const ICON_SIZE: f32 = 18.0;

/// Where the icon in the tray is on the screen, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct IconPlace {
    pub(super) left: f32,
    pub(super) top: f32,
    pub(super) right: f32,
    pub(super) bottom: f32,
}

pub(super) struct Flyout {
    /// Its top left corner on the screen, in points.
    at: Pos2,
    /// The window of Riddim may be hidden, and then draws nothing unasked.
    is_shown: bool,
    /// It closes once another window is clicked.
    has_had_focus: bool,
}

/// What a click in the panel asks for, besides playing.
enum Asked {
    OpenRiddim,
    Quit,
}

impl App {
    /// A click on the icon opens the panel, and another one closes it. Called
    /// where Riddim also hears while its window is hidden.
    pub(super) fn follow_tray_icon(&mut self, context: &Context) {
        if let Some(icon) = self.take_tray_click() {
            self.flyout = match self.flyout {
                Some(_) => None,
                None => Some(Flyout {
                    at: place_above(icon, context),
                    is_shown: false,
                    has_had_focus: false,
                }),
            };
        }
        if self.flyout.as_ref().is_some_and(|flyout| !flyout.is_shown) {
            context.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        }
    }

    /// Out of the tray or from behind other windows.
    pub(super) fn show_window(&self, context: &Context) {
        let root = ViewportId::ROOT;
        context.send_viewport_cmd_to(root, ViewportCommand::Visible(true));
        context.send_viewport_cmd_to(root, ViewportCommand::Minimized(false));
        context.send_viewport_cmd_to(root, ViewportCommand::Focus);
    }

    pub(super) fn flyout(&mut self, context: &Context) {
        let Some(at) = self.flyout.as_mut().map(|flyout| {
            flyout.is_shown = true;
            flyout.at
        }) else {
            return;
        };
        let window = ViewportBuilder::default()
            .with_title("Riddim")
            .with_inner_size(SIZE)
            .with_position(at)
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_always_on_top();
        let mut asked = None;
        let mut is_left = false;
        context.show_viewport_immediate(ViewportId::from_hash_of("flyout"), window, |ui, _| {
            is_left = self.is_flyout_left(ui);
            asked = self.flyout_contents(ui);
        });
        if is_left || asked.is_some() {
            self.flyout = None;
        }
        match asked {
            Some(Asked::OpenRiddim) => self.show_window(context),
            Some(Asked::Quit) => self.quit(context),
            None => {}
        }
    }

    /// With Escape, or a click on another window once this one was in front.
    fn is_flyout_left(&mut self, ui: &Ui) -> bool {
        let is_focused = ui.input(|input| input.viewport().focused);
        let Some(flyout) = &mut self.flyout else {
            return true;
        };
        if is_focused == Some(true) {
            flyout.has_had_focus = true;
        }
        let is_behind = flyout.has_had_focus && is_focused == Some(false);
        is_behind || ui.input(|input| input.key_pressed(Key::Escape))
    }

    fn flyout_contents(&mut self, ui: &mut Ui) -> Option<Asked> {
        let edge = ui.visuals().widgets.noninteractive.bg_stroke;
        let panel = Frame::new()
            .fill(ui.visuals().panel_fill)
            .stroke(edge)
            .inner_margin(Margin::same(MARGIN as i8));
        let mut asked = None;
        panel.show(ui, |ui| {
            ui.set_min_size(SIZE - Vec2::splat(2.0 * MARGIN));
            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
            self.flyout_song(ui);
            ui.add_space(14.0);
            self.flyout_controls(ui);
            ui.add_space(14.0);
            let width = ui.available_width();
            let wide = vec2(width, BUTTON_HEIGHT);
            let open = ui.add_sized(wide, Button::new("Open Riddim"));
            if pressed(ui, &open) {
                asked = Some(Asked::OpenRiddim);
            }
            ui.add_space(8.0);
            let quit = RichText::new("Quit").color(ui.visuals().weak_text_color());
            let quit = ui.add_sized(wide, Button::new(quit).frame(false));
            if pressed(ui, &quit) {
                asked = Some(Asked::Quit);
            }
        });
        asked
    }

    /// Its cover, what it is called, and how far it has come.
    fn flyout_song(&mut self, ui: &mut Ui) {
        let playback = self.playback.clone();
        let width = ui.available_width();
        let (picture, _) = ui.allocate_exact_size(Vec2::splat(width), Sense::hover());
        let cover = self.cover_of(playback.as_ref(), true);
        paint_cover(ui, cover.as_ref().map(TextureHandle::id), picture);
        ui.add_space(12.0);
        let (title, artists) = match &playback {
            Some(playback) => (
                playback.track.title.as_str(),
                playback.track.artists.as_str(),
            ),
            None => ("Nothing plays", ""),
        };
        ui.add(Label::new(RichText::new(title).strong().size(17.0)).truncate());
        ui.add_space(2.0);
        ui.add(Label::new(RichText::new(artists).weak()).truncate());
        ui.add_space(10.0);
        let (line, _) = ui.allocate_exact_size(vec2(width, 3.0), Sense::hover());
        let played = line.with_max_x(line.left() + self.song_progress().clamp(0.0, 1.0) * width);
        let behind = ui.visuals().widgets.noninteractive.bg_stroke.color;
        ui.painter()
            .rect_filled(line, CornerRadius::same(2), behind);
        ui.painter()
            .rect_filled(played, CornerRadius::same(2), accent(ui));
    }

    fn flyout_controls(&mut self, ui: &mut Ui) {
        let is_playing = self.playback.as_ref().is_some_and(|it| it.clock.playing);
        let (toggle, name) = if is_playing {
            (Icon::Pause, "Pause")
        } else {
            (Icon::Play, "Play")
        };
        let accent = accent(ui);
        let width = (ui.available_width() - 2.0 * ui.spacing().item_spacing.x) / 4.0;
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            if large_button(ui, width, Icon::Previous, "Previous", None) {
                self.command(Command::Previous);
            }
            if large_button(ui, 2.0 * width, toggle, name, Some(accent)) {
                self.toggle();
            }
            if large_button(ui, width, Icon::Next, "Next", None) {
                self.command(Command::Next);
            }
        });
    }
}

/// With only a sign on it. The one in `fill` is the one to reach for.
fn large_button(ui: &mut Ui, width: f32, icon: Icon, name: &str, fill: Option<Color32>) -> bool {
    let mut button = Button::new("");
    let mut color = ui.visuals().strong_text_color();
    if let Some(fill) = fill {
        button = button.fill(fill).stroke(Stroke::NONE);
        color = readable_on(fill);
    }
    let response = ui.add_sized(vec2(width, BUTTON_HEIGHT), button);
    let sign = Rect::from_center_size(response.rect.center(), Vec2::splat(ICON_SIZE));
    icons::paint(ui.painter(), icon, sign, ICON_SIZE, color);
    let is_pressed = pressed(ui, &response);
    response.on_hover_text(name);
    is_pressed
}

/// Above the icon, or below it when the taskbar is at the top, and within the
/// screen as far as its size is known.
fn place_above(icon: IconPlace, context: &Context) -> Pos2 {
    let per_point = context.pixels_per_point();
    let screen = context.input(|input| input.viewport().monitor_size);
    let middle = (icon.left + icon.right) / 2.0 / per_point;
    let (top, bottom) = (icon.top / per_point, icon.bottom / per_point);
    place(middle, (top, bottom), screen)
}

fn place(middle: f32, (top, bottom): (f32, f32), screen: Option<Vec2>) -> Pos2 {
    let widest = screen.map_or(f32::INFINITY, |screen| screen.x - SIZE.x - GAP);
    let left = (middle - SIZE.x / 2.0).min(widest).max(GAP);
    let above = top - SIZE.y - GAP;
    if above >= 0.0 {
        pos2(left, above)
    } else {
        pos2(left, bottom + GAP)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_opens_above_the_icon_and_stays_on_the_screen() {
        let screen = Some(vec2(1920.0, 1080.0));
        let above = place(1800.0, (1040.0, 1080.0), screen);
        assert_eq!(above.y, 1040.0 - SIZE.y - GAP);
        assert_eq!(above.x, 1920.0 - SIZE.x - GAP, "not over the edge");
        let centred = place(900.0, (1040.0, 1080.0), screen);
        assert_eq!(centred.x, 900.0 - SIZE.x / 2.0);

        let below = place(900.0, (0.0, 40.0), screen);
        assert_eq!(below.y, 40.0 + GAP, "the taskbar is at the top");
        let at_the_left = place(10.0, (1040.0, 1080.0), screen);
        assert_eq!(at_the_left.x, GAP);
        let unknown = place(5000.0, (1040.0, 1080.0), None);
        assert_eq!(unknown.x, 5000.0 - SIZE.x / 2.0, "the screen is not known");
        let tiny = place(100.0, (300.0, 340.0), Some(vec2(200.0, 340.0)));
        assert_eq!(
            (tiny.x, tiny.y),
            (GAP, 340.0 + GAP),
            "it does not fit at all"
        );
    }
}
