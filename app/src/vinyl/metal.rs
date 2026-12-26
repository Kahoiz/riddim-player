//! What the tonearm and the platter are made of.

use eframe::egui::{Color32, Stroke, Ui};

/// With a little of the theme in it.
pub struct Metal {
    pub light: Color32,
    pub metal: Color32,
    pub dark: Color32,
    /// So that a part stands out from a record of any color.
    pub rim: Stroke,
}

impl Metal {
    /// `radius` is that of the record.
    pub fn of(ui: &Ui, radius: f32) -> Self {
        let visuals = ui.visuals();
        let (bright, dim) = if visuals.dark_mode {
            (visuals.strong_text_color(), visuals.panel_fill)
        } else {
            (visuals.panel_fill, visuals.strong_text_color())
        };
        let tinted = |gray: u8, with: Color32| Color32::from_gray(gray).lerp_to_gamma(with, 0.35);
        Self {
            light: tinted(255, bright),
            metal: tinted(178, bright),
            dark: tinted(72, dim),
            rim: Stroke::new(
                (0.01 * radius).clamp(0.5, 1.0),
                Color32::from_black_alpha(130),
            ),
        }
    }
}
