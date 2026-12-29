//! Riddim's icon in the tray of Windows and the menu bar of macOS, with a small
//! menu. Both work while the window is hidden: what is clicked is told at once,
//! where the system tells of it.

use std::sync::Arc;

use anyhow::{Context, Result};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

use crate::mark;

/// In pixels each way. The system scales it to what it shows.
const SIZE: usize = 64;
const TOGGLE: &str = "toggle";
const NEXT: &str = "next";
const PREVIOUS: &str = "previous";
const QUIT: &str = "quit";

/// What was clicked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Chosen {
    /// The icon itself, which is there on the screen, in pixels.
    Icon {
        left: f64,
        top: f64,
        right: f64,
        bottom: f64,
    },
    Toggle,
    Next,
    Previous,
    Quit,
}

pub struct Tray {
    icon: TrayIcon,
}

impl Tray {
    /// `choose` is called with what is clicked, also while the window is hidden.
    pub fn new(color: [u8; 3], choose: impl Fn(Chosen) + Send + Sync + 'static) -> Result<Self> {
        let menu = Menu::new();
        let separator = PredefinedMenuItem::separator();
        let item = |id: &str, name: &str| MenuItem::with_id(id, name, true, None);
        menu.append_items(&[
            &item(TOGGLE, "Play or pause"),
            &item(NEXT, "Next"),
            &item(PREVIOUS, "Previous"),
            &separator,
            &item(QUIT, "Quit"),
        ])
        .context("filling the menu of the tray icon")?;
        let icon = TrayIconBuilder::new()
            .with_tooltip("Riddim")
            .with_icon(picture(color)?)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .context("putting Riddim in the tray")?;

        let choose = Arc::new(choose);
        let from_menu = Arc::clone(&choose);
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let chosen = [
                (TOGGLE, Chosen::Toggle),
                (NEXT, Chosen::Next),
                (PREVIOUS, Chosen::Previous),
                (QUIT, Chosen::Quit),
            ];
            if let Some((_, chosen)) = chosen.into_iter().find(|(id, _)| event.id == *id) {
                from_menu(chosen);
            }
        })));
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } = event
            {
                let (left, top) = (rect.position.x, rect.position.y);
                choose(Chosen::Icon {
                    left,
                    top,
                    right: left + f64::from(rect.size.width),
                    bottom: top + f64::from(rect.size.height),
                });
            }
        }));
        Ok(Self { icon })
    }

    pub fn wear(&self, color: [u8; 3]) -> Result<()> {
        let picture = picture(color)?;
        self.icon
            .set_icon(Some(picture))
            .context("changing the icon in the tray")
    }
}

fn picture(color: [u8; 3]) -> Result<Icon> {
    let side = SIZE as u32;
    Icon::from_rgba(mark::image(SIZE, color), side, side).context("drawing the tray icon")
}
