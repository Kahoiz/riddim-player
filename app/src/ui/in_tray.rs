//! Riddim in the tray of Windows and the menu bar of macOS: its icon there wears
//! the accent and opens a small panel, its menu plays and quits, and the window
//! can go there instead of closing.

use std::{
    mem,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use eframe::egui::{Context, ViewportCommand};

use super::{App, flyout::IconPlace};
#[cfg(any(windows, target_os = "macos"))]
use crate::{
    player::Command,
    tray::{Chosen, Tray},
};

/// There is a tray to go to.
pub const IS_OFFERED: bool = cfg!(any(windows, target_os = "macos"));

/// What the tray needs of the app.
pub(super) struct InTray {
    #[cfg(any(windows, target_os = "macos"))]
    tray: Option<Tray>,
    /// Where the icon was clicked, until the app has seen it.
    clicked: Arc<Mutex<Option<IconPlace>>>,
    /// Chosen in the menu of the icon or in its panel, which closes the window
    /// for good.
    quits: Arc<AtomicBool>,
    /// The window has yet to be hidden, as Riddim starts without one.
    starts_hidden: bool,
}

impl InTray {
    pub(super) fn nowhere() -> Self {
        Self {
            #[cfg(any(windows, target_os = "macos"))]
            tray: None,
            clicked: Arc::new(Mutex::new(None)),
            quits: Arc::new(AtomicBool::new(false)),
            starts_hidden: false,
        }
    }

    fn is_there(&self) -> bool {
        #[cfg(any(windows, target_os = "macos"))]
        return self.tray.is_some();
        #[cfg(not(any(windows, target_os = "macos")))]
        false
    }
}

impl App {
    /// The menu plays through the worker, which does not wait for the window
    /// to be drawn. A click on the icon wakes the app, which then opens the panel.
    #[cfg(any(windows, target_os = "macos"))]
    pub(super) fn go_to_tray(&mut self, context: &Context) {
        let Some(worker) = &self.worker else {
            return;
        };
        // Only a weak hold: the system keeps what the tray calls for as long as
        // Riddim runs, and the worker stops when nothing can command it any more.
        let player = worker.player.downgrade();
        let quits = Arc::clone(&self.in_tray.quits);
        let clicked = Arc::clone(&self.in_tray.clicked);
        let woken = context.clone();
        let [red, green, blue, _] = context.global_style().visuals.hyperlink_color.to_array();
        let tray = Tray::new([red, green, blue], move |chosen| {
            let command = match chosen {
                Chosen::Toggle => Command::Toggle,
                Chosen::Next => Command::Next,
                Chosen::Previous => Command::Previous,
                Chosen::Quit => {
                    quits.store(true, Ordering::Relaxed);
                    woken.send_viewport_cmd(ViewportCommand::Close);
                    return;
                }
                Chosen::Icon {
                    left,
                    top,
                    right,
                    bottom,
                } => {
                    let place = [left, top, right, bottom].map(|pixels| pixels as f32);
                    let [left, top, right, bottom] = place;
                    if let Ok(mut clicked) = clicked.lock() {
                        *clicked = Some(IconPlace {
                            left,
                            top,
                            right,
                            bottom,
                            #[cfg(target_os = "macos")]
                            screen: super::menu_bar::screen_with_pointer(),
                            #[cfg(windows)]
                            screen: None,
                        });
                    }
                    woken.request_repaint();
                    return;
                }
            };
            // The worker is gone when Riddim closes.
            if let Some(player) = player.upgrade() {
                let _ = player.send(command);
            }
        });
        match tray {
            Ok(tray) => self.in_tray.tray = Some(tray),
            Err(error) => log::warn!("{error:#}"),
        }
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    pub(super) fn go_to_tray(&mut self, _: &Context) {}

    /// As a click on the icon in the tray tells.
    #[cfg(test)]
    pub(super) fn click_tray_icon(&self, place: IconPlace) {
        *self.in_tray.clicked.lock().unwrap() = Some(place);
    }

    /// Where the icon was clicked since this was last asked.
    pub(super) fn take_tray_click(&self) -> Option<IconPlace> {
        self.in_tray.clicked.lock().ok()?.take()
    }

    pub(super) fn tray_wears(&self, color: [u8; 3]) {
        #[cfg(any(windows, target_os = "macos"))]
        if let Some(tray) = &self.in_tray.tray
            && let Err(error) = tray.wear(color)
        {
            log::warn!("{error:#}");
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        let _ = color;
    }

    /// For good, also when closing only hides the window.
    pub(super) fn quit(&self, context: &Context) {
        self.in_tray.quits.store(true, Ordering::Relaxed);
        context.send_viewport_cmd_to(eframe::egui::ViewportId::ROOT, ViewportCommand::Close);
    }

    /// Once the window has been drawn. eframe shows it then, and cannot leave
    /// that out.
    pub(super) fn start_in_tray(&mut self) {
        self.in_tray.starts_hidden = self.in_tray.is_there();
    }

    /// The window is hidden instead of closed, if that is chosen. Not when
    /// Riddim is to quit or to start again.
    pub(super) fn stay_in_tray(&mut self, context: &Context) {
        if mem::take(&mut self.in_tray.starts_hidden) {
            context.send_viewport_cmd(ViewportCommand::Visible(false));
        }
        let is_closing = context.input(|input| input.viewport().close_requested());
        let is_meant = self.in_tray.quits.load(Ordering::Relaxed) || self.restart.is_wanted();
        let stays = self.settings.closes_to_tray && self.in_tray.is_there();
        if !is_closing || is_meant || !stays {
            return;
        }
        context.send_viewport_cmd(ViewportCommand::CancelClose);
        context.send_viewport_cmd(ViewportCommand::Visible(false));
    }
}
