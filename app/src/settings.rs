//! What the user chooses on the options page.

use eframe::egui::Context;
use serde::{Deserialize, Deserializer, Serialize};

use crate::{
    home::HomeOptions,
    motion,
    song_cache::SongCache,
    sound::Sound,
    store::Store,
    themes::{Accent, Theme},
    tone::Tone,
    vinyl::{LabelPicture, Look, Place},
};

pub const NAME: &str = "settings";
/// Where versions without other settings kept the theme.
const THEME: &str = "theme";
pub const SIDEBAR_WIDTH: f32 = 270.0;
const DRAWER_WIDTH: f32 = 520.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub accent: Accent,
    /// Of everything in the window. 1 is as designed.
    pub size: f32,
    pub animations: bool,
    /// Songs on one line each, without covers.
    pub compact: bool,
    #[serde(alias = "record_in_sidebar", deserialize_with = "place_or_switch")]
    pub record: Place,
    pub vinyl: Look,
    pub label: LabelPicture,
    /// Another look for each album or playlist, instead of the one above.
    pub random_vinyl: bool,
    /// On the record, following the song.
    pub shows_pickup: bool,
    /// While songs overlap for long enough.
    pub changes_record: bool,
    /// Closing the window hides it, and Riddim plays on in the tray.
    pub closes_to_tray: bool,
    /// Without a window, when the computer opens Riddim.
    pub starts_in_tray: bool,
    /// Scratches on the records of songs that were played a lot.
    pub shows_wear: bool,
    /// Playlists, albums and artists, which then open only after a wait for the
    /// second click.
    pub double_click_plays_lists: bool,
    /// Beside the timeline, instead of the length of the song.
    pub shows_time_left: bool,
    pub is_sidebar_folded: bool,
    pub sidebar_width: f32,
    /// Of the panel with the queue or the options.
    pub drawer_width: f32,
    /// What plays, to others.
    pub shows_in_discord: bool,
    /// When the user signs in to the computer.
    pub opens_at_startup: bool,
    pub home: HomeOptions,
    pub sound: Sound,
    pub tone: Tone,
    /// Under another name than when it was one of a few sizes.
    #[serde(rename = "song_cache_size")]
    pub song_cache: SongCache,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            accent: Accent::default(),
            size: 1.0,
            animations: true,
            compact: false,
            record: Place::default(),
            vinyl: Look::default(),
            label: LabelPicture::default(),
            random_vinyl: false,
            shows_pickup: false,
            changes_record: false,
            shows_wear: false,
            closes_to_tray: false,
            starts_in_tray: false,
            double_click_plays_lists: false,
            shows_time_left: false,
            is_sidebar_folded: false,
            sidebar_width: SIDEBAR_WIDTH,
            drawer_width: DRAWER_WIDTH,
            shows_in_discord: false,
            opens_at_startup: false,
            home: HomeOptions::default(),
            sound: Sound::default(),
            tone: Tone::default(),
            song_cache: SongCache::default(),
        }
    }
}

/// It could only be in the sidebar or not before it could be off.
fn place_or_switch<'de, D: Deserializer<'de>>(saved: D) -> Result<Place, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Saved {
        Place(Place),
        IsInSidebar(bool),
    }
    Ok(match Saved::deserialize(saved)? {
        Saved::Place(place) => place,
        Saved::IsInSidebar(true) => Place::Sidebar,
        Saved::IsInSidebar(false) => Place::Player,
    })
}

impl Settings {
    pub fn saved_in(store: &Store) -> Self {
        // A file that cannot be read is set aside, and not overwritten by
        // the next choice.
        let saved = store.read_own(NAME).unwrap_or_else(|error| {
            log::error!("settings: {error:#}");
            None
        });
        saved.unwrap_or_else(|| Self {
            theme: store.read(THEME).unwrap_or_default(),
            ..Self::default()
        })
    }

    pub fn apply(&self, context: &Context) {
        self.theme.apply(self.accent, context);
        motion::set_pace(context, self.animations);
        context.set_zoom_factor(self.size);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::vinyl::VinylColor;

    #[test]
    fn settings_that_cannot_be_read_are_set_aside_and_not_overwritten() {
        let root = std::env::temp_dir().join(format!("riddim-damaged-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        for damaged in ["", "{\"theme\": 12", "[1, 2]", "{\"size\": \"large\"}"] {
            let file = root.join("lists").join(format!("{NAME}.json"));
            fs::write(&file, damaged).unwrap();
            assert_eq!(Settings::saved_in(&store), Settings::default(), "{damaged}");
            assert!(!file.exists(), "{damaged}");
            let aside = fs::read_to_string(file.with_extension("damaged")).unwrap();
            assert_eq!(aside, damaged);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_theme_chosen_before_there_were_other_settings_is_kept() {
        let root = std::env::temp_dir().join(format!("riddim-settings-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        assert_eq!(Settings::saved_in(&store), Settings::default());
        store.write(THEME, &Theme::Catppuccin).unwrap();
        assert_eq!(Settings::saved_in(&store).theme, Theme::Catppuccin);

        let mut settings = Settings::saved_in(&store);
        settings.theme = Theme::Light;
        store.write(NAME, &settings).unwrap();
        assert_eq!(Settings::saved_in(&store), settings);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn colors_chosen_before_there_was_a_picker_are_kept() {
        let saved = r#"{"accent": "Pink", "vinyl": {"color": "Green", "finish": "Marble"}}"#;
        let settings: Settings = serde_json::from_str(saved).unwrap();
        assert_eq!(settings.accent, Accent::Pink);
        assert_eq!(settings.vinyl.color, VinylColor::Green);
    }

    #[test]
    fn the_record_stays_where_it_was_before_it_could_be_off() {
        for (saved, place) in [
            (r#"{"record_in_sidebar": true}"#, Place::Sidebar),
            (r#"{"record_in_sidebar": false}"#, Place::Player),
            (r#"{"record": "Off"}"#, Place::Off),
            ("{}", Place::Player),
        ] {
            let settings: Settings = serde_json::from_str(saved).unwrap();
            assert_eq!(settings.record, place, "{saved}");
        }
    }
}
