//! How far a notch of the mouse wheel scrolls. egui moves the page 40 points for
//! each, which is less than one song, whatever is chosen in the mouse settings
//! of Windows. There it is three lines unless the user changed it.

use eframe::egui::{Event, MouseWheelUnit, RawInput};

/// What one notch scrolls.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Notch {
    /// Each is as far as egui scrolls for a notch.
    Lines(f32),
    #[cfg_attr(
        not(any(windows, test)),
        expect(dead_code, reason = "only Windows has this choice")
    )]
    Page,
}

pub struct Wheel {
    notch: Notch,
}

impl Wheel {
    pub fn new() -> Self {
        Self {
            notch: chosen_notch(),
        }
    }

    /// Before egui sees what the mouse did.
    pub fn follow_settings(&mut self, input: &mut RawInput) {
        // The settings are changed in another window.
        let is_back = |event: &Event| matches!(event, Event::WindowFocused(true));
        if input.events.iter().any(is_back) {
            self.notch = chosen_notch();
        }
        for event in &mut input.events {
            scale(event, self.notch);
        }
    }
}

/// Only whole notches: a touchpad sends parts of one, and scrolls as far as it
/// did before.
fn scale(event: &mut Event, notch: Notch) {
    let Event::MouseWheel { unit, delta, .. } = event else {
        return;
    };
    let is_whole = delta.x.fract() == 0.0 && delta.y.fract() == 0.0;
    if *unit != MouseWheelUnit::Line || !is_whole {
        return;
    }
    match notch {
        Notch::Lines(lines) => *delta *= lines,
        Notch::Page => *unit = MouseWheelUnit::Page,
    }
}

#[cfg(windows)]
fn chosen_notch() -> Notch {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETWHEELSCROLLLINES, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };

    /// What Windows starts with.
    const USUAL_LINES: f32 = 3.0;
    /// `WHEEL_PAGESCROLL`, which stands for "one screen at a time".
    const WHOLE_PAGE: u32 = u32::MAX;

    let mut lines = 0_u32;
    let nothing_saved = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
    // SAFETY: for this question Windows writes one number of this size.
    let asked = unsafe {
        SystemParametersInfoW(
            SPI_GETWHEELSCROLLLINES,
            0,
            Some((&raw mut lines).cast()),
            nothing_saved,
        )
    };
    match asked {
        Ok(()) if lines == WHOLE_PAGE => Notch::Page,
        Ok(()) => Notch::Lines(lines as f32),
        Err(error) => {
            log::warn!("reading how far the wheel scrolls: {error}");
            Notch::Lines(USUAL_LINES)
        }
    }
}

/// Elsewhere the system has already decided how far it is.
#[cfg(not(windows))]
fn chosen_notch() -> Notch {
    Notch::Lines(1.0)
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Modifiers, MouseWheelSource, TouchPhase, Vec2, vec2};

    use super::*;

    fn scrolled(unit: MouseWheelUnit, delta: Vec2, notch: Notch) -> (MouseWheelUnit, Vec2) {
        let mut event = Event::MouseWheel {
            unit,
            delta,
            phase: TouchPhase::Move,
            modifiers: Modifiers::NONE,
            source: MouseWheelSource::Unknown,
        };
        scale(&mut event, notch);
        match event {
            Event::MouseWheel { unit, delta, .. } => (unit, delta),
            _ => unreachable!(),
        }
    }

    #[test]
    fn a_notch_scrolls_as_many_lines_as_chosen() {
        let line = MouseWheelUnit::Line;
        let three = Notch::Lines(3.0);
        assert_eq!(
            scrolled(line, vec2(0.0, -1.0), three),
            (line, vec2(0.0, -3.0))
        );
        assert_eq!(
            scrolled(line, vec2(0.0, 4.0), three),
            (line, vec2(0.0, 12.0)),
            "notches that Windows tells of together"
        );
        assert_eq!(
            scrolled(line, vec2(-1.0, 0.0), three),
            (line, vec2(-3.0, 0.0))
        );
        assert_eq!(
            scrolled(line, vec2(0.0, -1.0), Notch::Lines(7.0)).1,
            vec2(0.0, -7.0)
        );
        assert_eq!(
            scrolled(line, vec2(0.0, -1.0), Notch::Lines(0.0)).1,
            Vec2::ZERO,
            "the wheel is switched off"
        );
        assert_eq!(
            scrolled(line, vec2(0.0, -2.0), Notch::Page),
            (MouseWheelUnit::Page, vec2(0.0, -2.0))
        );
    }

    #[test]
    fn a_touchpad_scrolls_as_far_as_before() {
        let part = vec2(0.0, -0.125);
        let point = vec2(0.0, -14.0);
        for notch in [Notch::Lines(3.0), Notch::Page] {
            let line = MouseWheelUnit::Line;
            assert_eq!(scrolled(line, part, notch), (line, part));
            let points = MouseWheelUnit::Point;
            assert_eq!(scrolled(points, point, notch), (points, point));
        }
    }

    #[test]
    fn what_is_not_the_wheel_is_left_alone() {
        let mut input = RawInput {
            events: vec![Event::PointerGone, Event::WindowFocused(true)],
            ..RawInput::default()
        };
        let mut wheel = Wheel {
            notch: Notch::Lines(3.0),
        };
        wheel.follow_settings(&mut input);
        assert_eq!(
            input.events,
            [Event::PointerGone, Event::WindowFocused(true)]
        );
    }
}
