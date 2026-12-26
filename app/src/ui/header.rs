//! The top of every page: its name, and next to it the search and the buttons
//! that open the other pages.

use std::time::Instant;

use eframe::egui::{
    Align, Align2, Color32, FontId, Frame, Id, Key, KeyboardShortcut, Label, Layout, Modifiers,
    Rect, RichText, Sense, TextEdit, Ui, UiBuilder, lerp, vec2,
};

use super::{App, Page, TYPING_PAUSE, divider, is_search};
use crate::{
    icons::{self, Icon},
    sidebar::select_all,
};

pub(super) const HEIGHT: f32 = 34.0;
const GAP: f32 = 12.0;
const SEARCH_WIDTH: f32 = 320.0;
/// For the name or the cover, next to an open search in a small window.
const LEAST_NAME_WIDTH: f32 = 160.0;
const LONGEST_SEARCH: usize = 200;
const SHORTCUT_SIZE: f32 = 12.0;
pub(super) const SEARCH_SHORTCUT: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND, Key::F);

/// The page draws its name in the same row. Gives where that has to end.
pub(super) fn show(app: &mut App, ui: &mut Ui) -> f32 {
    buttons(ui, |ui| {
        buttons_of_drawer(app, ui);
        app.lyrics_button(ui);
        app.search_button(ui);
    })
}

/// Only what can be shown there, in the same place as on the page.
pub(super) fn show_in_drawer(app: &mut App, ui: &mut Ui) -> f32 {
    buttons(ui, |ui| buttons_of_drawer(app, ui))
}

fn buttons_of_drawer(app: &mut App, ui: &mut Ui) {
    app.options_button(ui);
    divider(ui);
    app.queue_button(ui);
}

/// From the right, on top of what comes next. Gives where they end.
fn buttons(ui: &mut Ui, add: impl FnOnce(&mut Ui)) -> f32 {
    let area = ui.available_rect_before_wrap();
    let row = area.with_max_y(area.top() + HEIGHT);
    let from_the_right = Layout::right_to_left(Align::Center);
    let place = UiBuilder::new().max_rect(row).layout(from_the_right);
    let mut buttons = ui.new_child(place.id_salt("header"));
    add(&mut buttons);
    buttons.min_rect().left() - GAP
}

/// The row with the name of the page.
pub(super) fn name_row<Answer>(
    ui: &mut Ui,
    ends_at: f32,
    add: impl FnOnce(&mut Ui) -> Answer,
) -> Answer {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    let from_the_left = Layout::left_to_right(Align::Center);
    let place = UiBuilder::new()
        .max_rect(row.with_max_x(ends_at))
        .layout(from_the_left);
    add(&mut ui.new_child(place))
}

pub(super) fn name(ui: &mut Ui, name: &str) {
    ui.add(Label::new(RichText::new(name).heading()).truncate());
}

impl App {
    /// It becomes a text field, which stays while its results are shown.
    fn search_button(&mut self, ui: &mut Ui) {
        let field = Id::unique("search");
        let is_focused = ui.memory(|memory| memory.has_focus(field));
        let has_results = matches!(&self.page, Page::Songs(list) if is_search(&list.uri));
        let was_open = is_focused || has_results || self.search.due.is_some();

        let opened = ui
            .ctx()
            .animate_bool_responsive(Id::unique("search opens"), was_open);
        let shortcut = ui.painter().layout_no_wrap(
            ui.ctx().format_shortcut(&SEARCH_SHORTCUT),
            FontId::proportional(SHORTCUT_SIZE),
            ui.visuals().weak_text_color(),
        );
        let closed_width = HEIGHT + shortcut.size().x;
        let room = ui.available_width() - LEAST_NAME_WIDTH;
        let width = lerp(
            closed_width..=SEARCH_WIDTH.min(room).max(closed_width),
            opened,
        );
        let (area, _) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::hover());
        let background = ui.visuals().text_edit_bg_color().gamma_multiply(opened);
        let corners = ui.visuals().widgets.inactive.corner_radius;
        ui.painter().rect_filled(area, corners, background);

        let (button, text) = area.split_left_right_at_x(area.left() + HEIGHT);
        let mut button = ui.new_child(UiBuilder::new().max_rect(button));
        let button = icons::toggle_response(&mut button, Icon::Search, 16.0, "Search", was_open);
        // Not when it goes down: a click ends with the text field losing the focus.
        let mut is_clicked = button.clicked();
        if !was_open {
            let place = Align2::LEFT_CENTER.anchor_size(text.left_center(), shortcut.size());
            let color = ui.visuals().weak_text_color();
            ui.painter().galley(place.min, shortcut, color);
            is_clicked |= ui
                .interact(text, field.with("shortcut"), Sense::click())
                .clicked();
        }
        let is_called = ui.input_mut(|input| input.consume_shortcut(&SEARCH_SHORTCUT));
        let is_closed = is_clicked && was_open;
        let is_opened = is_called || (is_clicked && !was_open);
        if is_opened {
            self.drawer.close();
        }
        if is_opened || was_open {
            self.search_field(ui, field, text, is_opened, is_closed);
        }
        if let Some(due) = self.search.due {
            let wait = due.saturating_duration_since(Instant::now());
            if wait.is_zero() {
                self.search();
            } else {
                ui.ctx().request_repaint_after(wait);
            }
        }
    }

    fn search_field(&mut self, ui: &mut Ui, id: Id, area: Rect, is_opened: bool, is_closed: bool) {
        let place = UiBuilder::new()
            .max_rect(area.with_max_x(area.right() - GAP))
            .layout(Layout::left_to_right(Align::Center));
        let mut place = ui.new_child(place);
        place.shrink_clip_rect(area);
        let width = place.available_width();
        let field = place.add(
            TextEdit::singleline(&mut self.search.text)
                .id(id)
                .hint_text("Search")
                .char_limit(LONGEST_SEARCH)
                .frame(Frame::NONE)
                .background_color(Color32::TRANSPARENT)
                .desired_width(width),
        );
        if is_opened {
            field.request_focus();
            select_all(ui, &field, &self.search.text);
        }
        if field.changed() {
            self.search.due = Some(Instant::now() + TYPING_PAUSE);
        }
        let (enter, escape) = ui.input(|input| {
            (
                input.key_pressed(Key::Enter),
                input.key_pressed(Key::Escape),
            )
        });
        let is_ended = is_closed || (field.lost_focus() && escape);
        if is_ended {
            field.surrender_focus();
            self.search.text.clear();
        }
        if is_ended || (field.lost_focus() && enter) {
            self.search.due = Some(Instant::now());
        }
    }
}
