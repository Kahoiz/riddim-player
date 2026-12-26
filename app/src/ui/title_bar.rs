//! Takes the place of the system's title bar, in the colors of the theme.

use eframe::egui::{
    Align2, Color32, Context, CursorIcon, FontId, Frame, Id, Panel, PointerButton, Pos2, Rect,
    ResizeDirection, Role, Sense, Ui, ViewportBuilder, ViewportCommand, WidgetInfo, pos2, vec2,
};

use crate::{
    icons::{self, Icon},
    widgets::accent,
};

pub(super) const HEIGHT: f32 = 32.0;
const BUTTON_WIDTH: f32 = 44.0;
const SIGN_SIZE: f32 = 10.0;
const LOGO_HEIGHT: f32 = 12.0;
const LEFT: f32 = 14.0;
/// How much of the accent is in its background.
const TINT: f32 = 0.07;
/// And behind a button under the pointer.
const HOVERED: f32 = 0.22;
/// How far from the edge of the window it can be resized.
const EDGE: f32 = 5.0;
const CORNER: f32 = 8.0;
/// What Windows has behind the x.
const CLOSE: Color32 = Color32::from_rgb(196, 43, 28);
/// macOS draws its three buttons over the window, and resizes it.
const SYSTEM_HAS_BUTTONS: bool = cfg!(target_os = "macos");

pub fn replace_title_bar(window: ViewportBuilder) -> ViewportBuilder {
    if SYSTEM_HAS_BUTTONS {
        window
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
    } else {
        window.with_decorations(false)
    }
}

/// To be shown before everything else in the window.
pub(super) fn show(ui: &mut Ui) {
    let is_fullscreen = ui.input(|input| input.viewport().fullscreen == Some(true));
    if SYSTEM_HAS_BUTTONS && is_fullscreen {
        return;
    }
    // The buttons of macOS do not grow with the window's text.
    let height = if SYSTEM_HAS_BUTTONS {
        HEIGHT / ui.ctx().zoom_factor()
    } else {
        HEIGHT
    };
    let visuals = ui.visuals();
    let background = visuals
        .panel_fill
        .lerp_to_gamma(visuals.extreme_bg_color, 0.5)
        .lerp_to_gamma(accent(ui), TINT);
    Panel::top("title bar")
        .exact_size(height)
        .frame(Frame::NONE.fill(background))
        .show_separator_line(false)
        .show(ui, |ui| {
            let bar = ui.max_rect();
            move_window(ui, bar);
            if SYSTEM_HAS_BUTTONS {
                name(ui, bar.center(), Align2::CENTER_CENTER);
            } else {
                let logo = Rect::from_min_size(
                    pos2(bar.left() + LEFT, bar.center().y - LOGO_HEIGHT / 2.0),
                    vec2(2.0 * LOGO_HEIGHT, LOGO_HEIGHT),
                );
                paint_logo(ui, logo, background);
                let beside = pos2(logo.right() + 9.0, bar.center().y);
                name(ui, beside, Align2::LEFT_CENTER);
                buttons(ui, bar);
            }
        });
}

fn is_focused(ui: &Ui) -> bool {
    ui.input(|input| input.viewport().focused != Some(false))
}

fn is_maximized(context: &Context) -> bool {
    context.input(|input| input.viewport().maximized == Some(true))
}

fn move_window(ui: &Ui, bar: Rect) {
    // Not `Sense::click_and_drag`, which the Tab key would stop at.
    let response = ui.interact(bar, Id::unique("title bar"), Sense::CLICK | Sense::DRAG);
    if response.double_clicked() {
        let is_maximized = is_maximized(ui.ctx());
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
    } else if response.drag_started_by(PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

fn color_of_text(ui: &Ui) -> Color32 {
    if is_focused(ui) {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    }
}

fn name(ui: &Ui, place: Pos2, align: Align2) {
    let font = FontId::proportional(13.0);
    ui.painter()
        .text(place, align, "Riddim", font, color_of_text(ui));
}

/// The cassette of the app's icon.
fn paint_logo(ui: &Ui, area: Rect, background: Color32) {
    let color = if is_focused(ui) {
        accent(ui)
    } else {
        ui.visuals().weak_text_color()
    };
    let painter = ui.painter();
    let radius = area.height() / 2.0;
    painter.rect_filled(area, radius, color);
    let reel = pos2(area.left() + radius, area.center().y);
    painter.circle_filled(reel, 0.6 * radius, background);
    painter.circle_filled(reel, 0.25 * radius, color);
    let play = Rect::from_center_size(
        pos2(area.right() - radius, area.center().y),
        vec2(radius, radius),
    );
    icons::paint(painter, Icon::Play, play, 1.1 * radius, background);
}

fn buttons(ui: &Ui, bar: Rect) {
    let is_maximized = is_maximized(ui.ctx());
    let size = if is_maximized { "Restore" } else { "Maximize" };
    let resized = ViewportCommand::Maximized(!is_maximized);
    let buttons = [
        (Icon::Remove, "Close", ViewportCommand::Close),
        (Icon::Window(is_maximized), size, resized),
        (Icon::Minimize, "Minimize", ViewportCommand::Minimized(true)),
    ];
    let mut area = bar.with_min_x(bar.right() - BUTTON_WIDTH);
    for (icon, name, command) in buttons {
        if button(ui, area, icon, name) {
            ui.ctx().send_viewport_cmd(command);
        }
        area = area.translate(vec2(-BUTTON_WIDTH, 0.0));
    }
}

fn button(ui: &Ui, area: Rect, icon: Icon, name: &str) -> bool {
    let response = ui.interact(area, Id::unique(("title bar", name)), Sense::CLICK);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let visuals = ui.visuals();
    let color = if !response.hovered() {
        color_of_text(ui)
    } else if matches!(icon, Icon::Remove) {
        ui.painter().rect_filled(area, 0.0, CLOSE);
        Color32::WHITE
    } else {
        let behind = accent(ui).gamma_multiply(HOVERED);
        ui.painter().rect_filled(area, 0.0, behind);
        visuals.strong_text_color()
    };
    icons::paint(ui.painter(), icon, area, SIGN_SIZE, color);
    response.on_hover_text(name).clicked()
}

/// To be shown after everything else, as the edges lie over it.
pub(super) fn resize_edges(ui: &Ui) {
    let is_fixed = ui.input(|input| {
        let window = input.viewport();
        window.maximized == Some(true) || window.fullscreen == Some(true)
    });
    if SYSTEM_HAS_BUTTONS || is_fixed {
        return;
    }
    for (direction, area) in edges(ui.ctx().content_rect()) {
        let id = Id::unique(("edge of the window", direction as u8));
        // Without the clicks, what is below would get them.
        let response = ui
            .interact(area, id, Sense::CLICK | Sense::DRAG)
            .on_hover_and_drag_cursor(cursor(direction));
        let is_pressed = ui.input(|input| input.pointer.primary_pressed());
        if is_pressed && response.is_pointer_button_down_on() {
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
}

/// The corners come last, to lie over the sides.
fn edges(window: Rect) -> [(ResizeDirection, Rect); 8] {
    let corner = |corner: Pos2| {
        let square = Rect::from_center_size(corner, vec2(2.0 * CORNER, 2.0 * CORNER));
        square.intersect(window)
    };
    [
        (
            ResizeDirection::North,
            window.with_max_y(window.top() + EDGE),
        ),
        (
            ResizeDirection::South,
            window.with_min_y(window.bottom() - EDGE),
        ),
        (
            ResizeDirection::West,
            window.with_max_x(window.left() + EDGE),
        ),
        (
            ResizeDirection::East,
            window.with_min_x(window.right() - EDGE),
        ),
        (ResizeDirection::NorthWest, corner(window.left_top())),
        (ResizeDirection::NorthEast, corner(window.right_top())),
        (ResizeDirection::SouthWest, corner(window.left_bottom())),
        (ResizeDirection::SouthEast, corner(window.right_bottom())),
    ]
}

fn cursor(direction: ResizeDirection) -> CursorIcon {
    match direction {
        ResizeDirection::North | ResizeDirection::South => CursorIcon::ResizeVertical,
        ResizeDirection::West | ResizeDirection::East => CursorIcon::ResizeHorizontal,
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::ResizeNwSe,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::ResizeNeSw,
    }
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use eframe::egui::{Event, Modifiers, RawInput, Vec2, ViewportId};

    use super::*;

    const SIZE: Vec2 = vec2(900.0, 600.0);

    struct Window {
        context: Context,
        is_maximized: bool,
    }

    impl Window {
        fn new(is_maximized: bool) -> Self {
            let window = Self {
                context: Context::default(),
                is_maximized,
            };
            window.after(Vec::new());
            window
        }

        fn after(&self, events: Vec<Event>) -> Vec<ViewportCommand> {
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SIZE)),
                events,
                ..RawInput::default()
            };
            let window = input.viewports.entry(ViewportId::ROOT).or_default();
            window.maximized = Some(self.is_maximized);
            let mut output = self.context.run_ui(input, |ui| {
                show(ui);
                resize_edges(ui);
            });
            output.textures_delta.clear();
            let window = output.viewport_output.remove(&ViewportId::ROOT);
            window.unwrap().commands
        }

        fn press(&self, place: Pos2, pressed: bool) -> Vec<ViewportCommand> {
            let mut commands = self.after(vec![Event::PointerMoved(place)]);
            commands.extend(self.after(vec![Event::PointerButton {
                pos: place,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]));
            commands
        }

        fn click(&self, place: Pos2) -> Vec<ViewportCommand> {
            [self.press(place, true), self.press(place, false)].concat()
        }
    }

    /// Counted from the right.
    fn button(number: f32) -> Pos2 {
        pos2(SIZE.x - (number + 0.5) * BUTTON_WIDTH, HEIGHT / 2.0)
    }

    #[test]
    fn the_buttons_do_what_those_of_the_system_did() {
        let window = Window::new(false);
        assert_eq!(window.click(button(0.0)), [ViewportCommand::Close]);
        assert_eq!(
            window.click(button(1.0)),
            [ViewportCommand::Maximized(true)]
        );
        assert_eq!(
            window.click(button(2.0)),
            [ViewportCommand::Minimized(true)]
        );
        let large = Window::new(true);
        assert_eq!(
            large.click(button(1.0)),
            [ViewportCommand::Maximized(false)]
        );
    }

    #[test]
    fn the_bar_moves_the_window_and_two_clicks_maximize_it() {
        let window = Window::new(false);
        let bar = pos2(300.0, HEIGHT / 2.0);
        assert_eq!(window.click(bar), []);
        assert_eq!(window.click(bar), [ViewportCommand::Maximized(true)]);

        let window = Window::new(false);
        assert_eq!(window.press(bar, true), []);
        let moved = window.after(vec![Event::PointerMoved(bar + vec2(30.0, 5.0))]);
        assert_eq!(moved, [ViewportCommand::StartDrag]);
    }

    #[test]
    fn the_edges_resize_the_window_and_click_nothing_below_them() {
        for (place, direction) in [
            (pos2(300.0, 1.0), ResizeDirection::North),
            (pos2(1.0, 300.0), ResizeDirection::West),
            (pos2(SIZE.x - 1.0, 300.0), ResizeDirection::East),
            (pos2(300.0, SIZE.y - 1.0), ResizeDirection::South),
            (pos2(SIZE.x - 2.0, 2.0), ResizeDirection::NorthEast),
            (pos2(2.0, SIZE.y - 2.0), ResizeDirection::SouthWest),
        ] {
            let commands = Window::new(false).click(place);
            assert_eq!(commands, [ViewportCommand::BeginResize(direction)]);
        }
    }

    #[test]
    fn a_maximized_window_can_be_closed_in_its_corner() {
        let window = Window::new(true);
        let corner = pos2(SIZE.x - 1.0, 1.0);
        assert_eq!(window.click(corner), [ViewportCommand::Close]);
    }
}
