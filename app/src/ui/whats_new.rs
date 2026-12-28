//! Tells what is new after an update, over everything else, until it is closed.

use eframe::egui::{
    Align, Button, Color32, Context, Frame, Id, Label, Layout, Margin, Modal, RichText, ScrollArea,
    Ui, vec2,
};

use super::{App, restart_banner::readable_on};
use crate::{
    updates::Notes,
    whats_new::{self, AtStart, Line},
    widgets::{accent, pressed},
    worker::{PLAYLISTS, Request},
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Of the width of the window, within what reads well.
const WIDTH_SHARE: f32 = 0.34;
const NARROWEST: f32 = 300.0;
const WIDEST: f32 = 520.0;
/// Of the height of the window, for the notes alone. The rest of the box and
/// some of the window around it fit in what is left, also in the smallest one.
const HEIGHT_SHARE: f32 = 0.55;
const MARGIN: i8 = 24;
/// From the mark of a point to its words.
const INDENT: f32 = 16.0;

impl App {
    /// When Riddim opens. The saved playlists tell that it was used before.
    pub(super) fn ask_whats_new(&mut self) {
        let was_used = self.store.has(PLAYLISTS);
        if let AtStart::NotesAfter(after) = whats_new::at_start(&self.store, VERSION, was_used) {
            self.request(Request::WhatsNew {
                after,
                is_asked_for: false,
            });
        }
    }

    pub(super) fn hear_whats_new(&mut self, notes: Vec<Notes>) {
        if notes.is_empty() {
            whats_new::remember(&self.store, VERSION);
            return;
        }
        self.whats_new = Some(notes);
    }

    pub(super) fn whats_new(&mut self, context: &Context) {
        let Some(notes) = &self.whats_new else {
            return;
        };
        let window = context.content_rect().size();
        let width = (WIDTH_SHARE * window.x).clamp(NARROWEST, WIDEST);
        let tallest = HEIGHT_SHARE * window.y;
        let frame = Frame::popup(&context.global_style()).inner_margin(Margin::same(MARGIN));
        let modal = Modal::new(Id::unique("what is new")).frame(frame);
        let shown = modal.show(context, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            let accent = accent(ui);
            ui.label(RichText::new("What's new").strong().size(22.0));
            ui.add_space(4.0);
            let listed = ScrollArea::vertical().max_height(tallest);
            listed.show(ui, |ui| {
                ui.set_width(ui.available_width());
                for (index, notes) in notes.iter().enumerate() {
                    if index > 0 {
                        ui.add_space(10.0);
                        ui.separator();
                    }
                    version(ui, notes, accent);
                }
            });
            ui.add_space(12.0);
            let at_the_right = Layout::right_to_left(Align::Center);
            let close = ui.with_layout(at_the_right, |ui| {
                let name = RichText::new("Close").color(readable_on(accent));
                ui.add(Button::new(name).fill(accent))
            });
            pressed(ui, &close.inner)
        });
        if shown.inner || shown.should_close() {
            self.whats_new = None;
            whats_new::remember(&self.store, VERSION);
        }
    }
}

fn version(ui: &mut Ui, notes: &Notes, accent: Color32) {
    let name = format!("Riddim {}", notes.version);
    ui.label(RichText::new(name).weak());
    for line in whats_new::lines(&notes.text) {
        match line {
            Line::Heading(heading) => {
                ui.add_space(8.0);
                ui.label(RichText::new(heading).strong().size(15.0).color(accent));
            }
            Line::Point(point) => {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let mark = ui.label(RichText::new("•").color(accent));
                    ui.add_space(INDENT - mark.rect.width());
                    ui.add(Label::new(plain(point)).wrap());
                });
            }
            Line::Text(text) => {
                ui.add(Label::new(plain(text)).wrap());
            }
        }
    }
}

/// Without the marks of Markdown for bold words.
fn plain(text: &str) -> String {
    text.replace("**", "")
}
