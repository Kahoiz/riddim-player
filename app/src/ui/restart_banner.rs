//! Offers to restart, for a newer Riddim or for options that need it.

use std::{env, path::PathBuf, process::Command};

use eframe::egui::{
    Align, Align2, Area, Button, Color32, Context, Frame, Id, Layout, Margin, Order, RichText, Ui,
    ViewportCommand, emath::easing, vec2,
};

use super::{App, title_bar};
use crate::{
    icons::{self, Icon},
    song_cache::SongCache,
    updates::Installed,
    widgets::{accent, pressed},
};

/// Of the button with the x, the tallest in it.
const HEIGHT: f32 = 28.0;
const BELOW_TOP: f32 = title_bar::HEIGHT + 10.0;
/// Puts it out of sight, with its shadow.
const SLIDE: f32 = title_bar::HEIGHT + 80.0;
/// How much of the accent is in the color of the theme.
const TINT: f32 = 0.18;

pub(super) struct Restart {
    pub(super) installed: Option<Installed>,
    /// What Soloist was started with.
    pub(super) song_cache_in_use: SongCache,
    pub(super) is_put_off: bool,
    is_wanted: bool,
    /// Still told while the banner slides away.
    reason: String,
}

impl Restart {
    pub(super) fn new(song_cache_in_use: SongCache) -> Self {
        Self {
            installed: None,
            song_cache_in_use,
            is_put_off: false,
            is_wanted: false,
            reason: String::new(),
        }
    }
}

impl Restart {
    pub(super) fn is_wanted(&self) -> bool {
        self.is_wanted
    }
}

impl App {
    /// Slides in over the top of the page, and moves nothing.
    pub(super) fn restart_banner(&mut self, context: &Context) {
        let reason = self.reason_to_restart();
        let id = Id::unique("restart banner");
        let openness = context.animate_bool(id, reason.is_some());
        if let Some(reason) = reason {
            self.restart.reason = reason;
        }
        if openness == 0.0 {
            return;
        }
        let above = SLIDE * (1.0 - easing::cubic_out(openness));
        Area::new(id)
            .order(Order::Foreground)
            .constrain(false)
            .anchor(Align2::CENTER_TOP, vec2(0.0, BELOW_TOP - above))
            .fade_in(false)
            .show(context, |ui| {
                let accent = accent(ui);
                let background = ui.visuals().panel_fill.lerp_to_gamma(accent, TINT);
                Frame::popup(ui.style())
                    .fill(background)
                    .inner_margin(Margin::symmetric(14, 6))
                    .show(ui, |ui| {
                        let size = vec2(ui.available_width(), HEIGHT);
                        let in_line = Layout::left_to_right(Align::Center);
                        ui.allocate_ui_with_layout(size, in_line, |ui| {
                            self.offer_restart(ui, accent);
                        });
                    });
            });
    }

    fn offer_restart(&mut self, ui: &mut Ui, accent: Color32) {
        ui.label(RichText::new(&self.restart.reason).strong());
        ui.add_space(8.0);
        let name = RichText::new("Restart").color(readable_on(accent));
        let restart = ui.add(Button::new(name).fill(accent));
        if pressed(ui, &restart) {
            self.restart.is_wanted = true;
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
        if icons::button(ui, Icon::Remove, 10.0, "Later") {
            self.restart.is_put_off = true;
        }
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
        let started = self.program().and_then(|it| {
            let mut program = Command::new(it);
            // This one is still there when the next one starts.
            #[cfg(windows)]
            program.env(crate::instance::TAKES_OVER, "1");
            program.spawn()
        });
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

pub(super) fn readable_on(color: Color32) -> Color32 {
    if color.intensity() > 0.5 {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}
