//! Where the icon in the menu bar of macOS was clicked.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSEvent, NSScreen};

use super::flyout::Screen;

/// The one with the pointer. Each screen has a menu bar of its own.
pub(super) fn screen_with_pointer() -> Option<Screen> {
    let on_main_thread = MainThreadMarker::new()?;
    let pointer = NSEvent::mouseLocation();
    NSScreen::screens(on_main_thread)
        .iter()
        .find(|screen| {
            let frame = screen.frame();
            let across = frame.origin.x..frame.origin.x + frame.size.width;
            // The top row of pixels counts as above the screen.
            let up = frame.origin.y..=frame.origin.y + frame.size.height;
            across.contains(&pointer.x) && up.contains(&pointer.y)
        })
        .map(|screen| {
            let frame = screen.frame();
            Screen {
                left: frame.origin.x as f32,
                right: (frame.origin.x + frame.size.width) as f32,
                scale: screen.backingScaleFactor() as f32,
            }
        })
}
