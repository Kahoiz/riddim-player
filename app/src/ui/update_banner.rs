//! Tells that a newer Riddim is in place, and starts it.

use std::process::Command;

use eframe::egui::{Align, Frame, Layout, Margin, Panel, RichText, Ui, ViewportCommand};

use super::App;
use crate::{
    icons::{self, Icon},
    updates::Installed,
    widgets::{accent, pressed},
};

const HEIGHT: f32 = 40.0;

#[derive(Default)]
pub(super) struct Update {
    pub(super) installed: Option<Installed>,
    is_hidden: bool,
    is_wanted: bool,
}

impl App {
    pub(super) fn update_banner(&mut self, ui: &mut Ui) {
        let Some(installed) = &self.update.installed else {
            return;
        };
        if self.update.is_hidden {
            return;
        }
        let told = format!("Riddim {} is ready", installed.version);
        let look = Frame::new()
            .fill(accent(ui).gamma_multiply(0.2))
            .inner_margin(Margin::symmetric(16, 0));
        let panel = Panel::top("update").exact_size(HEIGHT).frame(look);
        panel.show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(told);
                let restart = ui.button(RichText::new("Restart").color(accent(ui)));
                if pressed(ui, &restart) {
                    self.update.is_wanted = true;
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icons::button(ui, Icon::Remove, 10.0, "Later") {
                        self.update.is_hidden = true;
                    }
                });
            });
        });
    }

    /// Once this one has let go of Soloist and its files.
    pub(super) fn start_newer(&self) {
        let Some(installed) = &self.update.installed else {
            return;
        };
        if !self.update.is_wanted {
            return;
        }
        if let Err(error) = Command::new(&installed.program).spawn() {
            log::error!("starting {}: {error}", installed.program.display());
        }
    }
}
