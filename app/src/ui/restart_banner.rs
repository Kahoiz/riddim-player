//! Offers to restart, for a newer Riddim or for options that need it.

use std::{env, path::PathBuf, process::Command};

use eframe::egui::{
    Align, Button, Color32, Frame, Layout, Margin, Panel, RichText, Ui, ViewportCommand,
};

use super::App;
use crate::{
    icons::{self, Icon},
    song_cache::SongCache,
    updates::Installed,
    widgets::{accent, pressed},
};

const HEIGHT: f32 = 40.0;
/// How much of the accent is in the color of the theme.
const TINT: f32 = 0.18;

pub(super) struct Restart {
    pub(super) installed: Option<Installed>,
    /// What Soloist was started with.
    pub(super) song_cache_in_use: SongCache,
    pub(super) is_put_off: bool,
    is_wanted: bool,
}

impl Restart {
    pub(super) fn new(song_cache_in_use: SongCache) -> Self {
        Self {
            installed: None,
            song_cache_in_use,
            is_put_off: false,
            is_wanted: false,
        }
    }
}

impl App {
    pub(super) fn restart_banner(&mut self, ui: &mut Ui) {
        let Some(reason) = self.reason_to_restart() else {
            return;
        };
        let accent = accent(ui);
        let background = ui.visuals().panel_fill.lerp_to_gamma(accent, TINT);
        let look = Frame::new()
            .fill(background)
            .inner_margin(Margin::symmetric(16, 0));
        let panel = Panel::top("restart").exact_size(HEIGHT).frame(look);
        panel.show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(RichText::new(reason).strong());
                ui.add_space(8.0);
                let name = RichText::new("Restart").color(readable_on(accent));
                let restart = ui.add(Button::new(name).fill(accent));
                if pressed(ui, &restart) {
                    self.restart.is_wanted = true;
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icons::button(ui, Icon::Remove, 10.0, "Later") {
                        self.restart.is_put_off = true;
                    }
                });
            });
        });
    }

    fn reason_to_restart(&self) -> Option<String> {
        if self.restart.is_put_off {
            return None;
        }
        if self.settings.song_cache != self.restart.song_cache_in_use {
            return Some("Settings require a restart".to_owned());
        }
        let installed = self.restart.installed.as_ref()?;
        Some(format!("Riddim {} is ready", installed.version))
    }

    /// Once this one has let go of Soloist and its files.
    pub(super) fn start_again(&self) {
        if !self.restart.is_wanted {
            return;
        }
        let started = self.program().and_then(|it| Command::new(it).spawn());
        if let Err(error) = started {
            log::error!("starting Riddim again: {error}");
        }
    }

    fn program(&self) -> std::io::Result<PathBuf> {
        match &self.restart.installed {
            Some(installed) => Ok(installed.program.clone()),
            None => env::current_exe(),
        }
    }
}

fn readable_on(color: Color32) -> Color32 {
    if color.intensity() > 0.5 {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}
