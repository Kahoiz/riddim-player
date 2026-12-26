//! The colours of the window. Another theme only takes another set of them.

mod palettes;

use eframe::egui::{
    self, Color32, Context, Stroke, ThemePreference, Visuals, style::WidgetVisuals,
};
use serde::{Deserialize, Serialize};

use crate::rgb::{Rgb, legible};
use palettes::{
    BLACK, CATPPUCCIN, CATPPUCCIN_LATTE, Colors, DARK, DRACULA, GRUVBOX, LIGHT, NORD, ROSE_PINE,
    TOKYO_NIGHT,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    Dark,
    Light,
    Black,
    Catppuccin,
    CatppuccinLatte,
    Dracula,
    Gruvbox,
    Nord,
    RosePine,
    TokyoNight,
    /// Dark or light, whichever the system is.
    System,
}

/// Instead of the accent colour of the theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Accent {
    #[default]
    OfTheme,
    Blue,
    Purple,
    Pink,
    Orange,
    Green,
    Own(Rgb),
}

impl Accent {
    pub const ALL: [Self; 6] = [
        Self::OfTheme,
        Self::Blue,
        Self::Purple,
        Self::Pink,
        Self::Orange,
        Self::Green,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::OfTheme => "From theme",
            Self::Blue => "Blue",
            Self::Purple => "Purple",
            Self::Pink => "Pink",
            Self::Orange => "Orange",
            Self::Green => "Green",
            Self::Own(_) => "Custom color",
        }
    }

    /// Bright on a dark background and deep on a light one. `None` leaves it
    /// to the theme.
    pub fn color(self, is_dark: bool) -> Option<Color32> {
        let (on_dark, on_light) = match self {
            Self::OfTheme => return None,
            Self::Own(color) => (color.into(), color.into()),
            Self::Blue => (DARK.accent, LIGHT.accent),
            Self::Purple => (
                Color32::from_rgb(190, 140, 255),
                Color32::from_rgb(120, 60, 200),
            ),
            Self::Pink => (
                Color32::from_rgb(255, 120, 190),
                Color32::from_rgb(190, 25, 110),
            ),
            Self::Orange => (
                Color32::from_rgb(255, 150, 70),
                Color32::from_rgb(176, 80, 0),
            ),
            Self::Green => (
                Color32::from_rgb(80, 200, 120),
                Color32::from_rgb(15, 115, 60),
            ),
        };
        Some(if is_dark { on_dark } else { on_light })
    }
}

impl Theme {
    pub const ALL: [Self; 11] = [
        Self::System,
        Self::Dark,
        Self::Light,
        Self::Black,
        Self::Catppuccin,
        Self::CatppuccinLatte,
        Self::Dracula,
        Self::Gruvbox,
        Self::Nord,
        Self::RosePine,
        Self::TokyoNight,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::Black => "Black",
            Self::Catppuccin => "Catppuccin",
            Self::CatppuccinLatte => "Catppuccin Latte",
            Self::Dracula => "Dracula",
            Self::Gruvbox => "Gruvbox",
            Self::Nord => "Nord",
            Self::RosePine => "Rosé Pine",
            Self::TokyoNight => "Tokyo Night",
            Self::System => "Match system",
        }
    }

    /// For a dark system and for a light one, if that matters.
    fn colors(self) -> &'static [&'static Colors] {
        match self {
            Self::Dark => &[&DARK],
            Self::Light => &[&LIGHT],
            Self::Black => &[&BLACK],
            Self::Catppuccin => &[&CATPPUCCIN],
            Self::CatppuccinLatte => &[&CATPPUCCIN_LATTE],
            Self::Dracula => &[&DRACULA],
            Self::Gruvbox => &[&GRUVBOX],
            Self::Nord => &[&NORD],
            Self::RosePine => &[&ROSE_PINE],
            Self::TokyoNight => &[&TOKYO_NIGHT],
            Self::System => &[&DARK, &LIGHT],
        }
    }

    pub fn apply(self, accent: Accent, context: &Context) {
        let sets = self.colors();
        let preference = match sets {
            [only] if only.is_dark => ThemePreference::Dark,
            [_] => ThemePreference::Light,
            _ => ThemePreference::System,
        };
        for colors in sets {
            let kind = if colors.is_dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            };
            context.set_visuals_of(kind, visuals(colors, accent));
        }
        context.set_theme(preference);
    }
}

/// How much of a chosen accent is behind the choice that is made.
const CHOSEN_SHARE: f32 = 0.3;
/// How far things are from the background towards the strongest text.
const WEAK_SHARE: f32 = 0.62;
const TEXT_SHARE: f32 = 0.75;
const HOVERED_SHARE: f32 = 0.1;

fn visuals(colors: &Colors, accent: Accent) -> Visuals {
    let mut visuals = if colors.is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    let paint = |widget: &mut WidgetVisuals, fill, line, text| {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke.color = line;
        widget.fg_stroke.color = text;
    };
    let widgets = &mut visuals.widgets;
    paint(
        &mut widgets.noninteractive,
        colors.background,
        colors.line,
        colors.text,
    );
    paint(
        &mut widgets.inactive,
        colors.button,
        colors.line,
        colors.button_text,
    );
    paint(
        &mut widgets.hovered,
        colors.hovered,
        colors.text,
        colors.strong,
    );
    paint(
        &mut widgets.active,
        colors.selected,
        colors.strong,
        colors.strong,
    );
    paint(
        &mut widgets.open,
        colors.selected,
        colors.line,
        colors.strong,
    );
    visuals.widgets.inactive.bg_fill = colors.slider;
    visuals.selection.bg_fill = colors.chosen;
    visuals.selection.stroke.color = colors.chosen_text;
    visuals.hyperlink_color = colors.accent;
    if let Some(accent) = accent.color(colors.is_dark) {
        let accent = legible(accent, colors.background);
        let chosen = colors.background.lerp_to_gamma(accent, CHOSEN_SHARE);
        visuals.hyperlink_color = accent;
        visuals.selection.bg_fill = chosen;
        visuals.selection.stroke.color = legible(colors.strong, chosen);
    }
    visuals.weak_text_color = Some(colors.weak);
    visuals.warn_fg_color = colors.problem;
    visuals.faint_bg_color = colors.placeholder;
    visuals.extreme_bg_color = colors.field;
    visuals.panel_fill = colors.background;
    visuals.window_fill = colors.background;
    visuals.window_stroke = Stroke::new(1.0, colors.line);
    visuals.text_cursor.stroke.color = colors.chosen_text;
    visuals
}

/// For what lies on another colour than that of the page.
pub fn adapt(visuals: &mut Visuals, background: Color32) {
    let strong = legible(visuals.strong_text_color(), background);
    let between = |share: f32| background.lerp_to_gamma(strong, share);
    visuals.weak_text_color = Some(legible(between(WEAK_SHARE), background));
    visuals.hyperlink_color = legible(visuals.hyperlink_color, background);
    visuals.widgets.noninteractive.fg_stroke.color = legible(between(TEXT_SHARE), background);
    visuals.widgets.hovered.fg_stroke.color = strong;
    visuals.widgets.active.fg_stroke.color = strong;
    visuals.widgets.hovered.weak_bg_fill = between(HOVERED_SHARE);
    visuals.widgets.active.weak_bg_fill = between(HOVERED_SHARE);
    visuals.faint_bg_color = between(HOVERED_SHARE);
    // What is on an accent has the colour behind it.
    visuals.panel_fill = background;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rgb::contrast;

    #[test]
    fn everything_can_be_read_in_every_theme() {
        let sets = Theme::ALL.into_iter().flat_map(|theme| {
            let sets = theme.colors().iter();
            sets.map(move |colors| (theme.name(), *colors))
        });
        let own = [[0, 0, 0], [255, 255, 255], [255, 255, 0], [0, 0, 255]];
        let own = own.map(|color| Accent::Own(Rgb(color)));
        let accents: Vec<Accent> = Accent::ALL.into_iter().chain(own).collect();
        let looks = sets.flat_map(|set| accents.iter().map(move |accent| (set.0, set.1, *accent)));
        for (theme, colors, accent) in looks {
            let visuals = visuals(colors, accent);
            let behind = visuals.panel_fill;
            let weak = visuals.weak_text_color();
            for (what, front, behind, enough) in [
                ("titles", visuals.strong_text_color(), behind, 7.0),
                ("text", visuals.text_color(), behind, 4.5),
                ("weak text", weak, behind, 4.5),
                (
                    "weak text under the pointer",
                    weak,
                    visuals.widgets.hovered.weak_bg_fill,
                    3.0,
                ),
                (
                    "weak text in a chosen row",
                    weak,
                    visuals.widgets.active.weak_bg_fill,
                    3.0,
                ),
                ("accent", visuals.hyperlink_color, behind, 4.5),
                ("problems", visuals.warn_fg_color, behind, 4.5),
                (
                    "the choice made",
                    visuals.selection.stroke.color,
                    visuals.selection.bg_fill,
                    4.5,
                ),
                (
                    "titles in a chosen row",
                    visuals.strong_text_color(),
                    visuals.widgets.active.weak_bg_fill,
                    7.0,
                ),
            ] {
                let contrast = contrast(front, behind);
                assert!(
                    contrast >= enough,
                    "{what}, {accent:?} in {theme}: {contrast}"
                );
            }
        }
    }

    #[test]
    fn everything_can_be_read_on_any_color() {
        for background in [
            Color32::BLACK,
            Color32::WHITE,
            Color32::from_gray(118),
            Color32::from_rgb(255, 255, 0),
            Color32::from_rgb(0, 0, 255),
            Color32::from_rgb(200, 60, 60),
        ] {
            for colors in Theme::ALL.iter().flat_map(|theme| theme.colors()) {
                let mut visuals = visuals(colors, Accent::OfTheme);
                adapt(&mut visuals, background);
                for front in [
                    visuals.strong_text_color(),
                    visuals.text_color(),
                    visuals.weak_text_color(),
                    visuals.hyperlink_color,
                ] {
                    let contrast = contrast(front, background);
                    assert!(contrast >= 4.5, "{front:?} on {background:?}: {contrast}");
                }
            }
        }
    }

    #[test]
    fn the_system_decides_when_it_is_asked_to() {
        let context = Context::default();
        Theme::System.apply(Accent::Green, &context);
        for system in [egui::Theme::Light, egui::Theme::Dark] {
            let input = egui::RawInput {
                system_theme: Some(system),
                ..egui::RawInput::default()
            };
            let mut shown = None;
            let mut output = context.run_ui(input, |ui| shown = Some(ui.visuals().clone()));
            output.textures_delta.clear();
            let shown = shown.unwrap();
            let is_dark = system == egui::Theme::Dark;
            let background = if is_dark { &DARK } else { &LIGHT }.background;
            assert_eq!(shown.panel_fill, background);
            assert_eq!(Some(shown.hyperlink_color), Accent::Green.color(is_dark));
        }
    }
}
