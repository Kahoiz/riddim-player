//! The window opens as large as it was. eframe can do that too, but keeps the
//! size of a minimized window, which is nothing.

use std::time::Duration;

use anyhow::Result;
use eframe::egui::{Context, Vec2, vec2};
use serde::{Deserialize, Serialize};

use crate::{store::Store, ui::SMALLEST_WINDOW};

const NAME: &str = "window";
const FIRST: Vec2 = vec2(1280.0, 780.0);
/// Without a change, so that it is not saved all the time while it is dragged.
const SETTLED: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowSize {
    width: f32,
    height: f32,
    /// The size is then the one to go back to.
    pub is_maximized: bool,
}

impl WindowSize {
    pub fn saved_in(store: &Store) -> Self {
        let saved = store.read::<Self>(NAME);
        saved.map_or_else(|| Self::new(FIRST), Self::usable)
    }

    fn new(size: Vec2) -> Self {
        Self {
            width: size.x,
            height: size.y,
            is_maximized: false,
        }
    }

    fn usable(self) -> Self {
        Self {
            width: self.width.max(SMALLEST_WINDOW.x),
            height: self.height.max(SMALLEST_WINDOW.y),
            ..self
        }
    }

    /// As it is before the size of the text is applied.
    pub fn size(self) -> Vec2 {
        vec2(self.width, self.height)
    }

    /// `self` was the last one. It stays while the window is minimized or fills
    /// the whole screen.
    fn next(self, context: &Context) -> Self {
        let (area, is_maximized, is_fullscreen) = context.input(|input| {
            let window = input.viewport();
            (window.inner_rect, window.maximized, window.fullscreen)
        });
        // egui only looks at the start whether a window on macOS is maximized.
        let is_maximized = !cfg!(target_os = "macos") && is_maximized == Some(true);
        match area {
            Some(_) if is_fullscreen == Some(true) => self,
            Some(_) if is_maximized => Self {
                is_maximized,
                ..self
            },
            Some(area) => Self::new(area.size() * context.zoom_factor()),
            None => self,
        }
    }
}

pub struct SizeKeeper {
    saved: WindowSize,
    seen: WindowSize,
    since: f64,
}

impl SizeKeeper {
    pub fn new(store: &Store) -> Self {
        let saved = WindowSize::saved_in(store);
        Self {
            saved,
            seen: saved,
            since: 0.0,
        }
    }

    /// Every frame.
    pub fn follow(&mut self, context: &Context, store: &Store) -> Result<()> {
        let now = context.input(|input| input.time);
        let size = self.seen.next(context);
        if size != self.seen {
            self.seen = size;
            self.since = now;
        }
        if self.seen == self.saved {
            return Ok(());
        }
        let left = self.since + SETTLED - now;
        if left > 0.0 {
            context.request_repaint_after(Duration::from_secs_f64(left));
            return Ok(());
        }
        // Tried only once, as the next change tries again.
        self.saved = self.seen;
        store.write(NAME, &self.saved)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use eframe::egui::{Pos2, RawInput, Rect, ViewportId, ViewportInfo};

    use super::*;

    struct Window {
        context: Context,
        keeper: SizeKeeper,
        store: Store,
        time: f64,
    }

    impl Window {
        fn open(name: &str) -> Self {
            let name = format!("riddim-window-{name}-{}", std::process::id());
            let store = Store::open(std::env::temp_dir().join(name)).unwrap();
            Self {
                context: Context::default(),
                keeper: SizeKeeper::new(&store),
                store,
                time: 0.0,
            }
        }

        fn draw(&mut self, window: ViewportInfo, seconds: f64) {
            self.time += seconds;
            let input = RawInput {
                time: Some(self.time),
                viewports: [(ViewportId::ROOT, window)].into_iter().collect(),
                ..RawInput::default()
            };
            let (keeper, store) = (&mut self.keeper, &self.store);
            let mut output = self.context.run_ui(input, |ui| {
                keeper.follow(ui.ctx(), store).unwrap();
            });
            output.textures_delta.clear();
        }

        /// For long enough to be saved.
        fn stay(&mut self, window: &ViewportInfo) {
            self.draw(window.clone(), 1.0);
            self.draw(window.clone(), 1.0);
        }

        fn saved(&self) -> WindowSize {
            WindowSize::saved_in(&self.store)
        }

        fn close(self) {
            fs::remove_dir_all(self.store.root()).unwrap();
        }
    }

    fn sized(width: f32, height: f32) -> ViewportInfo {
        ViewportInfo {
            inner_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, height))),
            ..ViewportInfo::default()
        }
    }

    #[test]
    fn a_new_size_is_saved_once_it_has_settled() {
        let mut window = Window::open("settled");
        assert_eq!(window.saved(), WindowSize::new(FIRST));
        window.draw(sized(1300.0, 800.0), 0.1);
        window.draw(sized(1400.0, 900.0), 0.4);
        window.draw(sized(1400.0, 900.0), 0.4);
        assert_eq!(window.saved().size(), FIRST, "it was still dragged");
        window.draw(sized(1400.0, 900.0), 0.2);
        assert_eq!(window.saved().size(), vec2(1400.0, 900.0));
        window.close();
    }

    #[test]
    fn a_minimized_or_full_screen_window_keeps_its_size() {
        let mut window = Window::open("minimized");
        window.stay(&sized(1400.0, 900.0));
        window.stay(&ViewportInfo {
            minimized: Some(true),
            ..ViewportInfo::default()
        });
        assert_eq!(window.saved().size(), vec2(1400.0, 900.0));
        window.stay(&ViewportInfo {
            fullscreen: Some(true),
            ..sized(2560.0, 1440.0)
        });
        assert_eq!(window.saved().size(), vec2(1400.0, 900.0));
        window.close();
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_maximized_window_also_keeps_the_size_to_go_back_to() {
        let mut window = Window::open("maximized");
        window.stay(&sized(1400.0, 900.0));
        window.stay(&ViewportInfo {
            maximized: Some(true),
            ..sized(2560.0, 1392.0)
        });
        assert!(window.saved().is_maximized);
        assert_eq!(window.saved().size(), vec2(1400.0, 900.0));
        window.stay(&sized(1400.0, 900.0));
        assert!(!window.saved().is_maximized);
        window.close();
    }

    #[test]
    fn larger_text_does_not_change_the_size() {
        let mut window = Window::open("text");
        window.context.set_zoom_factor(1.25);
        window.stay(&sized(1120.0, 720.0));
        assert_eq!(window.saved().size(), vec2(1400.0, 900.0));
        window.close();
    }

    #[test]
    fn a_damaged_or_tiny_size_is_not_used() {
        let window = Window::open("damaged");
        window
            .store
            .write(NAME, &WindowSize::new(Vec2::ZERO))
            .unwrap();
        assert_eq!(window.saved().size(), SMALLEST_WINDOW);
        window.store.write(NAME, &"large").unwrap();
        assert_eq!(window.saved().size(), FIRST);
        window.close();
    }
}
