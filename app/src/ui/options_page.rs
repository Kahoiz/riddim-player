//! The page with what the user can choose, and what there is to know about the
//! app and the account.

use eframe::egui::{
    Align, Align2, ComboBox, Context, FontId, Id, Key, Label, Layout, Rect, RichText, ScrollArea,
    Sense, TextEdit, Ui, UiBuilder, ViewportCommand, vec2,
};

use super::{App, SMALLEST_WINDOW, drawer::Contents, header};
use crate::{
    color_picker::{self, own_swatch, swatch},
    crossfade::Crossfade,
    home::{self, Background, HomeOptions},
    icons::{self, Icon},
    quality::Quality,
    settings::{self, Settings},
    soloist::{ApiKey, LONGEST_KEY},
    song_cache::{CacheLimit, SongCache},
    sound::{Device, Normalization, Sound},
    speed, switch,
    themes::{Accent, Theme},
    tone::{self, Tone},
    tone_graph,
    vinyl::{self, Finish, LabelPicture, Look, Place, VinylColor},
    widgets::{accent, pressed},
    worker::Request,
};

const NAME_WIDTH: f32 = 160.0;
const OPTION_HEIGHT: f32 = 34.0;
/// A switch with its name, where two of them are on one line.
const SWITCH_WIDTH: f32 = 250.0;
const SECTION_HEIGHT: f32 = 26.0;
const SECTION_GAP: f32 = 18.0;
const FACT_HEIGHT: f32 = 24.0;
const DEVICE_WIDTH: f32 = 300.0;
const PRESET_WIDTH: f32 = 160.0;
/// All of them, without scrolling.
const THEMES_HEIGHT: f32 = 400.0;
const CROSSFADES_HEIGHT: f32 = 400.0;
/// Two rows of them, if there is room.
const SAMPLES_IN_ROW: usize = 8;
pub(super) const RECORDING_SETTINGS: &str =
    "System Settings > Privacy & Security > Screen & System Audio Recording.";
/// Between the equalizer and the next option.
const GRAPH_GAP: f32 = 12.0;
const KEY_WIDTH: f32 = 240.0;
/// The button beside it, and the room around them.
const SAVE_WIDTH: f32 = 80.0;
/// All colors of a vinyl fit in one row.
const SWATCH_GAP: f32 = 1.0;
/// Stands for the key, which Riddim does not know.
const SAVED_KEY: &str = "••••••••••••••••";
const KEY_PAGE: &str = "https://developer.spotify.com/dashboard/soloist";
const SYSTEM_DEVICE: &str = "System default";
const CACHE_WIDTH: f32 = 52.0;
const SIZES: [(f32, &str); 6] = [
    (0.8, "80%"),
    (0.9, "90%"),
    (1.0, "100%"),
    (1.1, "110%"),
    (1.25, "125%"),
    (1.5, "150%"),
];
/// A Mac has no tray, but a menu bar with icons at the top.
pub(super) const CLOSE_TO_TRAY: &str = if cfg!(target_os = "macos") {
    "Close to menu bar"
} else {
    "Close to tray"
};
pub(super) const START_IN_TRAY: &str = if cfg!(target_os = "macos") {
    "Start in menu bar"
} else {
    "Start in tray"
};
/// What a name does not tell, for the pointer on it.
pub(super) const EXPLAINED: [(&str, &str); 23] = [
    ("Accent color", "Marks what is selected or playing"),
    ("Song list", "Compact fits more songs, without covers"),
    ("Label", "The picture in the middle of the record"),
    ("Tonearm", "Moves across the record as the song plays"),
    ("Wear", "Scratches on records you have played a lot"),
    (
        "Flip and swap",
        "Flips the record between songs, or swaps it for another album",
    ),
    (
        "Random per album",
        "Each album gets its own color and finish",
    ),
    (
        "Random per playlist",
        "Each playlist gets its own color and finish",
    ),
    ("Zoom", "The size of everything in the window"),
    (
        "Double-click plays",
        "What starts playing when you double-click it",
    ),
    (
        "Discord status",
        "Shows the song you play on your Discord profile",
    ),
    (
        "Open at startup",
        "Starts Riddim when you sign in to your computer",
    ),
    (
        CLOSE_TO_TRAY,
        "Closing the window keeps Riddim playing there",
    ),
    (
        START_IN_TRAY,
        "Opens without a window when you sign in to your computer",
    ),
    (
        "Layout",
        "Shelves are rows that scroll sideways. A board is a grid you arrange yourself.",
    ),
    ("Background", "What is behind the modules on Home"),
    ("Crossfade", "How long songs overlap"),
    ("Quality", "The highest quality songs stream in"),
    ("Podcast speed", "Songs are not affected"),
    (
        "Volume leveling",
        "Plays every song at about the same volume",
    ),
    (
        "Exclusive mode",
        "Keeps other apps from using the output device",
    ),
    (
        "Cache size",
        "Space for songs kept on your computer after you play them",
    ),
    ("Unlimited cache", "Keeps every song you play"),
];

/// The API key of Soloist, until it is saved.
#[derive(Default)]
pub(super) struct TypedKey {
    text: String,
    state: KeyState,
    /// Soloist has one already.
    is_saved: bool,
}

#[derive(Default)]
enum KeyState {
    #[default]
    Typed,
    /// Soloist would not take it.
    Odd,
    Saving,
}

impl App {
    /// Opens the options and closes them again.
    pub(super) fn options_button(&mut self, ui: &mut Ui) {
        let is_open = self.drawer.shows(Contents::Options);
        if !icons::toggle(ui, Icon::Gear, 16.0, "Options", is_open) {
            return;
        }
        if is_open {
            self.drawer.close();
            return;
        }
        if self.account.is_none() || self.soloist_version.is_none() {
            self.request(Request::About);
        }
        self.request(Request::SoundDevices);
        self.request(Request::Crossfade);
        self.request(Request::Quality);
        self.request(Request::Speed);
        self.drawer.open(Contents::Options);
    }

    pub(super) fn options_page(&mut self, ui: &mut Ui, name_ends_at: f32) {
        header::name_row(ui, name_ends_at, |ui| header::name(ui, "Options"));
        self.problems(ui);
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            self.options(ui);
            section(ui, "About");
            self.about(ui);
        });
    }

    fn options(&mut self, ui: &mut Ui) {
        let mut chosen = self.settings.clone();
        section(ui, "Appearance");
        visuals(ui, &mut chosen);
        section(ui, "Vinyl");
        let overlaps_long = self.crossfade.is_some_and(Crossfade::is_long);
        vinyl(ui, &mut chosen, overlaps_long);
        section(ui, "General");
        usability(ui, &mut chosen);
        section(ui, "Home");
        home(ui, &mut chosen.home);
        section(ui, "Playback");
        self.crossfade_choice(ui);
        self.quality_choice(ui);
        self.speed_choice(ui);
        section(ui, "Sound");
        if crate::equalizer::is_offered() {
            let is_exclusive = self.sound_in_use.exclusive;
            equalizer(ui, &mut chosen.tone, is_exclusive, self.equalizer_is_deaf);
        }
        self.sound_options(ui, &mut chosen.sound);
        section(ui, "Soloist");
        self.api_key(ui);
        self.song_cache(ui, &mut chosen.song_cache);
        if chosen.tone != self.settings.tone
            && let Some(worker) = &self.worker
        {
            worker.tone.send_replace(chosen.tone);
        }
        if chosen.opens_at_startup != self.settings.opens_at_startup {
            self.request(Request::OpenAtStartup(chosen.opens_at_startup));
        }
        if chosen != self.settings {
            self.settings = chosen;
            self.settings.apply(ui.ctx());
            self.tell_discord();
            self.settings_are_unsaved = true;
        }
        // Once, and not all along a drag.
        if self.settings_are_unsaved && !ui.input(|input| input.pointer.any_down()) {
            self.save_settings();
        }
    }

    fn crossfade_choice(&mut self, ui: &mut Ui) {
        let shown = self.crossfade;
        let name = shown.map_or("Unknown".to_owned(), Crossfade::name);
        let mut chosen = shown;
        ui.add_enabled_ui(shown.is_some(), |ui| {
            row(ui, OPTION_HEIGHT, "Crossfade", |ui| {
                ComboBox::from_id_salt("crossfade")
                    .selected_text(name)
                    .width(PRESET_WIDTH)
                    .height(CROSSFADES_HEIGHT)
                    .show_ui(ui, |ui| {
                        for crossfade in Crossfade::all() {
                            let name = crossfade.name();
                            ui.selectable_value(&mut chosen, Some(crossfade), name);
                        }
                    });
            });
        });
        if chosen != shown
            && let Some(crossfade) = chosen
            && let Some(before) = shown
        {
            self.crossfade = chosen;
            self.request(Request::SetCrossfade { crossfade, before });
        }
    }

    fn quality_choice(&mut self, ui: &mut Ui) {
        let shown = self.quality;
        let name = shown.map_or("Unknown", Quality::name);
        let mut chosen = shown;
        ui.add_enabled_ui(shown.is_some(), |ui| {
            row(ui, OPTION_HEIGHT, "Quality", |ui| {
                ComboBox::from_id_salt("quality")
                    .selected_text(name)
                    .width(PRESET_WIDTH)
                    .show_ui(ui, |ui| {
                        for quality in Quality::ALL {
                            ui.selectable_value(&mut chosen, Some(quality), quality.name());
                        }
                    });
            });
        });
        if chosen != shown
            && let Some(quality) = chosen
            && let Some(before) = shown
        {
            self.quality = chosen;
            self.request(Request::SetQuality { quality, before });
        }
    }

    fn speed_choice(&mut self, ui: &mut Ui) {
        let shown = self.speed;
        let name = shown.map_or("Unknown".to_owned(), speed::name);
        let mut chosen = shown;
        ui.add_enabled_ui(shown.is_some(), |ui| {
            row(ui, OPTION_HEIGHT, "Podcast speed", |ui| {
                ComboBox::from_id_salt("speed")
                    .selected_text(name)
                    .width(PRESET_WIDTH)
                    .show_ui(ui, |ui| {
                        for choice in speed::CHOICES {
                            ui.selectable_value(&mut chosen, Some(choice), speed::name(choice));
                        }
                    });
            });
        });
        if chosen != shown
            && let Some(speed) = chosen
            && let Some(before) = shown
        {
            self.choose_speed(speed, before);
        }
    }

    fn sound_options(&mut self, ui: &mut Ui, chosen: &mut Sound) {
        let levels = [
            (Some(Normalization::Off), "Off"),
            (Some(Normalization::Quiet), "Quiet"),
            (Some(Normalization::Normal), "Normal"),
            (Some(Normalization::Loud), "Loud"),
        ];
        choice(ui, "Volume leveling", &mut chosen.normalization, &levels);
        device_choice(ui, &mut chosen.device, &self.sound_devices);
        on_or_off(ui, "Exclusive mode", &mut chosen.exclusive);
        if chosen.exclusive {
            hint(ui, "Other apps may be silent while Riddim plays.");
        }
        if *chosen == self.sound_in_use {
            return;
        }
        row(ui, OPTION_HEIGHT, "", |ui| {
            ui.add_space(ui.spacing().button_padding.x);
            let apply = ui.button("Apply");
            if pressed(ui, &apply) {
                self.sound_in_use = chosen.clone();
                self.restart.song_cache_in_use = self.settings.song_cache;
                if let Some(worker) = &self.worker {
                    let sound = chosen.clone();
                    worker.soloist.send_modify(|wanted| wanted.sound = sound);
                }
            }
        });
    }

    fn song_cache(&mut self, ui: &mut Ui, chosen: &mut SongCache) {
        ui.add_enabled_ui(!chosen.is_unlimited, |ui| {
            self.song_cache_limit(ui, &mut chosen.limit);
        });
        on_or_off(ui, "Unlimited cache", &mut chosen.is_unlimited);
        if *chosen == self.settings.song_cache {
            return;
        }
        self.restart.is_put_off = false;
        if let Some(worker) = &self.worker {
            // Not announced, as that would stop the music.
            worker.soloist.send_if_modified(|wanted| {
                wanted.song_cache = *chosen;
                false
            });
        }
    }

    fn song_cache_limit(&mut self, ui: &mut Ui, chosen: &mut CacheLimit) {
        let mut text = if self.song_cache_is_emptied {
            String::new()
        } else {
            chosen.gigabytes().to_string()
        };
        let field = row(ui, OPTION_HEIGHT, "Cache size", |ui| {
            let field = ui.add(
                TextEdit::singleline(&mut text)
                    .margin(vec2(10.0, 5.0))
                    .desired_width(CACHE_WIDTH),
            );
            ui.label("GB");
            field
        });
        let limit = CacheLimit::read(&text);
        self.song_cache_is_emptied = field.has_focus() && limit.is_none();
        if let Some(limit) = limit {
            *chosen = limit;
        }
    }

    fn api_key(&mut self, ui: &mut Ui) {
        let hint_text = if self.typed_key.is_saved {
            SAVED_KEY
        } else {
            "Paste your key"
        };
        let is_entered = row(ui, OPTION_HEIGHT, "API key", |ui| {
            let field = ui.add(
                TextEdit::singleline(&mut self.typed_key.text)
                    .password(true)
                    .hint_text(hint_text)
                    // One more, so that a key that is too long is not cut short.
                    .char_limit(LONGEST_KEY + 1)
                    .margin(vec2(10.0, 5.0))
                    .desired_width(KEY_WIDTH.min(ui.available_width() - SAVE_WIDTH)),
            );
            if field.changed() {
                self.typed_key.state = KeyState::Typed;
            }
            let enter = ui.input(|input| input.key_pressed(Key::Enter));
            let save = ui.button("Save");
            pressed(ui, &save) || (field.lost_focus() && enter)
        });
        if is_entered && !self.typed_key.text.is_empty() {
            self.save_key();
        }
        let state = match self.typed_key.state {
            KeyState::Typed if self.typed_key.is_saved => RichText::new("Saved").color(accent(ui)),
            KeyState::Typed => {
                row(ui, FACT_HEIGHT, "", |ui| {
                    ui.add_space(ui.spacing().button_padding.x);
                    ui.hyperlink_to("Get one from Spotify", KEY_PAGE);
                    ui.weak("Keep it to yourself.");
                });
                return;
            }
            KeyState::Odd => {
                "This does not look like a key. Check that you copied all of it.".into()
            }
            KeyState::Saving => "Saving…".into(),
        };
        hint(ui, state);
    }

    fn save_key(&mut self) {
        let Some(key) = ApiKey::read(&self.typed_key.text) else {
            self.typed_key.state = KeyState::Odd;
            return;
        };
        self.typed_key.text.clear();
        self.typed_key.state = KeyState::Saving;
        self.restart.song_cache_in_use = self.settings.song_cache;
        if let Some(worker) = &self.worker {
            worker
                .soloist
                .send_modify(|wanted| wanted.new_key = Some(key));
        }
    }

    pub(super) fn key_is_saved(&mut self, is_saved: bool) {
        self.typed_key.is_saved = is_saved;
        if is_saved && matches!(self.typed_key.state, KeyState::Saving) {
            self.typed_key.state = KeyState::Typed;
        }
    }

    /// Every frame, as egui also changes the size, with the keyboard.
    pub(super) fn follow_size(&mut self, context: &Context) {
        let size = context.zoom_factor();
        if size != self.size_of_window {
            self.size_of_window = size;
            // It is measured in what has just changed size.
            context.send_viewport_cmd(ViewportCommand::MinInnerSize(SMALLEST_WINDOW));
        }
        if size != self.settings.size {
            self.settings.size = size;
            self.save_settings();
        }
    }

    pub(super) fn save_settings(&mut self) {
        self.settings_are_unsaved = false;
        if let Err(error) = self.store.write(settings::NAME, &self.settings) {
            log::error!("settings: {error:#}");
            self.tell_problem(
                "The options were not saved. Check that the disk is not full.".into(),
            );
        }
    }

    fn about(&mut self, ui: &mut Ui) {
        fact(ui, "Riddim", env!("CARGO_PKG_VERSION"));
        let is_asked = row(ui, FACT_HEIGHT, "What's new", |ui| {
            let show = ui.button("Show");
            pressed(ui, &show)
        });
        if is_asked {
            self.request(Request::WhatsNew {
                after: None,
                is_asked_for: true,
            });
        }
        fact(ui, "Data folder", &self.store.root().display().to_string());
        // The rest comes later, and must not move what is there.
        if let Some(version) = &self.soloist_version {
            fact(ui, "Soloist", version);
        }
        if let Some(account) = &self.account {
            ui.add_space(12.0);
            fact(ui, "Signed in as", &account.name);
            if account.username != account.name {
                fact(ui, "Username", &account.username);
            }
            if let Some(plan) = &account.plan {
                fact(ui, "Plan", plan);
            }
            if let Some(country) = &account.country {
                fact(ui, "Country", country);
            }
        }
    }
}

/// Its name, with a line under it.
fn section(ui: &mut Ui, name: &str) {
    ui.add_space(SECTION_GAP);
    let size = vec2(ui.available_width(), SECTION_HEIGHT);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let color = ui.visuals().strong_text_color();
    let font = FontId::proportional(15.0);
    ui.painter()
        .text(area.left_top(), Align2::LEFT_TOP, name, font, color);
    let line = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter().hline(area.x_range(), area.bottom(), line);
    ui.add_space(4.0);
}

fn visuals(ui: &mut Ui, chosen: &mut Settings) {
    row(ui, OPTION_HEIGHT, "Theme", |ui| {
        ComboBox::from_id_salt("theme")
            .selected_text(chosen.theme.name())
            .width(PRESET_WIDTH)
            .height(THEMES_HEIGHT)
            .show_ui(ui, |ui| {
                for theme in Theme::ALL {
                    ui.selectable_value(&mut chosen.theme, theme, theme.name());
                }
            });
    });
    row(ui, OPTION_HEIGHT, "Accent color", |ui| {
        accents(ui, &mut chosen.accent);
    });
    let songs = [(false, "Normal"), (true, "Compact")];
    choice(ui, "Song list", &mut chosen.compact, &songs);
    on_or_off(ui, "Animations", &mut chosen.animations);
}

fn home(ui: &mut Ui, chosen: &mut HomeOptions) {
    let layouts = [
        (home::Layout::Shelves, "Shelves"),
        (home::Layout::Board, "Board"),
    ];
    choice(ui, "Layout", &mut chosen.layout, &layouts);
    row(ui, OPTION_HEIGHT, "Background", |ui| {
        for (background, name) in [
            (Background::None, "None"),
            (Background::Panel, "Panel"),
            (Background::FromCovers, "From covers"),
        ] {
            let response = ui.selectable_label(*chosen.background() == background, name);
            if pressed(ui, &response) {
                *chosen.background() = background;
            }
        }
        let own = match *chosen.background() {
            Background::Own(own) => Some(own),
            _ => None,
        };
        if let Some(own) = own_swatch(ui, "home", own, ui.visuals().panel_fill) {
            *chosen.background() = Background::Own(own);
        }
    });
}

fn vinyl(ui: &mut Ui, chosen: &mut Settings, overlaps_long: bool) {
    let places = [
        (Place::Player, "Player"),
        (Place::Sidebar, "Sidebar"),
        (Place::Off, "Off"),
    ];
    choice(ui, "Position", &mut chosen.record, &places);
    if chosen.record == Place::Off {
        return;
    }
    let pictures = [
        (LabelPicture::Album, "Album cover"),
        (LabelPicture::Playlist, "Playlist cover"),
    ];
    choice(ui, "Label", &mut chosen.label, &pictures);
    let (shows_pickup, shows_wear) = (&mut chosen.shows_pickup, &mut chosen.shows_wear);
    beside(
        ui,
        "Tonearm",
        |ui| on_or_off(ui, "Tonearm", shows_pickup),
        |ui| on_or_off(ui, "Wear", shows_wear),
    );
    let random = match chosen.label {
        LabelPicture::Album => "Random per album",
        LabelPicture::Playlist => "Random per playlist",
    };
    let (changes_record, random_vinyl) = (&mut chosen.changes_record, &mut chosen.random_vinyl);
    beside(
        ui,
        "Flip and swap",
        |ui| {
            row(ui, OPTION_HEIGHT, "Flip and swap", |ui| {
                ui.add_enabled_ui(overlaps_long, |ui| {
                    switch::show(ui, "Flip and swap", changes_record);
                });
            });
        },
        |ui| on_or_off(ui, random, random_vinyl),
    );
    if !overlaps_long {
        hint(ui, "Flip and swap needs a crossfade of 5 seconds or more.");
    }
    if chosen.random_vinyl {
        return;
    }
    finishes(ui, &mut chosen.vinyl);
    vinyl_color(ui, "Color", &mut chosen.vinyl.color);
    if chosen.vinyl.finish.has_two_colors() {
        vinyl_color(ui, "Second color", &mut chosen.vinyl.second);
    }
}

fn finishes(ui: &mut Ui, look: &mut Look) {
    let samples = vinyl::samples(ui.ctx(), *look).id();
    let room = ui.available_width() - NAME_WIDTH;
    let in_row = ((room / color_picker::SAMPLE_SIZE) as usize).clamp(1, SAMPLES_IN_ROW);
    let share = |index: usize| index as f32 / Finish::ALL.len() as f32;
    let all: Vec<(usize, Finish)> = Finish::ALL.into_iter().enumerate().collect();
    for (number, finishes) in all.chunks(in_row).enumerate() {
        let name = if number == 0 { "Finish" } else { "" };
        row(ui, color_picker::SAMPLE_SIZE, name, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (index, finish) in finishes {
                let part = share(*index)..=share(index + 1);
                let is_chosen = look.finish == *finish;
                if color_picker::sample(ui, finish.name(), samples, part, is_chosen) {
                    look.finish = *finish;
                }
            }
        });
    }
}

fn vinyl_color(ui: &mut Ui, name: &str, chosen: &mut VinylColor) {
    row(ui, OPTION_HEIGHT, name, |ui| {
        ui.add_space(ui.spacing().button_padding.x);
        ui.spacing_mut().item_spacing.x = SWATCH_GAP;
        for color in VinylColor::ALL {
            if swatch(ui, color.name(), color.color(), *chosen == color) {
                *chosen = color;
            }
        }
        let own = match *chosen {
            VinylColor::Own(own) => Some(own),
            _ => None,
        };
        if let Some(own) = own_swatch(ui, name, own, chosen.color()) {
            *chosen = VinylColor::Own(own);
        }
    });
}

fn usability(ui: &mut Ui, chosen: &mut Settings) {
    // The keyboard has more sizes than there are here.
    let size = format!("{:.0}%", chosen.size * 100.0);
    let mut sizes = SIZES.to_vec();
    if !sizes.iter().any(|(listed, _)| *listed == chosen.size) {
        sizes.push((chosen.size, &size));
        sizes.sort_by(|one, other| one.0.total_cmp(&other.0));
    }
    choice(ui, "Zoom", &mut chosen.size, &sizes);
    let played = [(false, "Songs"), (true, "Songs, albums and playlists")];
    let plays_lists = &mut chosen.double_click_plays_lists;
    choice(ui, "Double-click plays", plays_lists, &played);
    if chosen.double_click_plays_lists {
        hint(
            ui,
            "Opening one takes a moment longer, as Riddim waits for a second click.",
        );
    }
    let (in_discord, at_startup) = (&mut chosen.shows_in_discord, &mut chosen.opens_at_startup);
    beside(
        ui,
        "Discord status",
        |ui| on_or_off(ui, "Discord status", in_discord),
        |ui| on_or_off(ui, "Open at startup", at_startup),
    );
    if super::in_tray::IS_OFFERED {
        let (closes, starts) = (&mut chosen.closes_to_tray, &mut chosen.starts_in_tray);
        if chosen.opens_at_startup {
            beside(
                ui,
                CLOSE_TO_TRAY,
                |ui| on_or_off(ui, CLOSE_TO_TRAY, closes),
                |ui| on_or_off(ui, START_IN_TRAY, starts),
            );
        } else {
            on_or_off(ui, CLOSE_TO_TRAY, closes);
        }
    }
}

/// Heard at once, unlike the other choices about the sound.
fn equalizer(ui: &mut Ui, chosen: &mut Tone, is_exclusive: bool, is_deaf: bool) {
    ui.add_enabled_ui(!is_exclusive, |ui| {
        preset_choice(ui, chosen);
        row(ui, tone_graph::HEIGHT, "", |ui| {
            below_names(ui, |ui| tone_graph::show(ui, chosen));
        });
    });
    if is_exclusive {
        hint(ui, "Not available in exclusive mode.");
    } else if is_deaf && !chosen.is_flat() {
        hint(
            ui,
            "Riddim needs your permission to change the sound. Allow it under",
        );
        hint(ui, RECORDING_SETTINGS);
    }
    ui.add_space(GRAPH_GAP);
}

fn preset_choice(ui: &mut Ui, chosen: &mut Tone) {
    row(ui, OPTION_HEIGHT, "Equalizer", |ui| {
        let preset = tone::PRESETS.iter().find(|(tone, _)| tone == chosen);
        ComboBox::from_id_salt("equalizer")
            .selected_text(preset.map_or("Custom", |(_, name)| *name))
            .width(PRESET_WIDTH)
            .show_ui(ui, |ui| {
                for (tone, name) in tone::PRESETS {
                    ui.selectable_value(chosen, tone, name);
                }
            });
    });
}

fn choice<T: Copy + PartialEq>(ui: &mut Ui, name: &str, chosen: &mut T, all: &[(T, &str)]) {
    row(ui, OPTION_HEIGHT, name, |ui| {
        for (value, name) in all {
            let response = ui.selectable_label(*chosen == *value, *name);
            if pressed(ui, &response) {
                *chosen = *value;
            }
        }
    });
}

fn on_or_off(ui: &mut Ui, name: &str, chosen: &mut bool) {
    row(ui, OPTION_HEIGHT, name, |ui| switch::show(ui, name, chosen));
}

/// Two switches on one line where there is room for both, as their names
/// and they are short. In a narrow drawer the second is below the first, and
/// glides there as the drawer gets narrower. `name` tells the pairs apart.
fn beside(ui: &mut Ui, name: &str, first: impl FnOnce(&mut Ui), second: impl FnOnce(&mut Ui)) {
    let has_room = ui.available_width() >= 2.0 * SWITCH_WIDTH;
    let id = Id::unique(("beside", name));
    let share_beside = ui.ctx().animate_bool_responsive(id, has_room);
    let down = (1.0 - share_beside) * (OPTION_HEIGHT + ui.spacing().item_spacing.y);
    let size = vec2(ui.available_width(), OPTION_HEIGHT + down);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let width = if has_room { SWITCH_WIDTH } else { area.width() };
    let second_at = area.min + vec2(share_beside * SWITCH_WIDTH, down);
    let options = [
        (area.min, Box::new(first) as Box<dyn FnOnce(&mut Ui)>),
        (second_at, Box::new(second)),
    ];
    for (place, option) in options {
        let room = Rect::from_min_size(place, vec2(width, OPTION_HEIGHT));
        let layout = Layout::top_down(Align::Min);
        let mut ui = ui.new_child(UiBuilder::new().max_rect(room).layout(layout));
        option(&mut ui);
    }
}

fn device_choice(ui: &mut Ui, chosen: &mut Option<Device>, devices: &[Device]) {
    row(ui, OPTION_HEIGHT, "Output device", |ui| {
        let name = chosen.as_ref().map(|device| device.name.clone());
        ComboBox::from_id_salt("sound device")
            .selected_text(name.unwrap_or_else(|| SYSTEM_DEVICE.to_owned()))
            .width(DEVICE_WIDTH.min(ui.available_width()))
            .truncate()
            .show_ui(ui, |ui| {
                ui.selectable_value(chosen, None, SYSTEM_DEVICE);
                for device in devices {
                    ui.selectable_value(chosen, Some(device.clone()), &device.name);
                }
            });
    });
}

fn hint(ui: &mut Ui, text: impl Into<RichText>) {
    row(ui, FACT_HEIGHT, "", |ui| {
        below_names(ui, |ui| {
            ui.add(Label::new(text.into().weak()).wrap());
        });
    });
}

/// All of it starts below the names on the buttons, also when it wraps.
fn below_names(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    let space = ui.available_rect_before_wrap();
    let inside = space.with_min_x(space.left() + ui.spacing().button_padding.x);
    let layout = Layout::top_down(Align::Min);
    ui.scope_builder(UiBuilder::new().max_rect(inside).layout(layout), content);
}

fn accents(ui: &mut Ui, chosen: &mut Accent) {
    let own = ui.selectable_label(*chosen == Accent::OfTheme, "From theme");
    if pressed(ui, &own) {
        *chosen = Accent::OfTheme;
    }
    ui.spacing_mut().item_spacing.x = SWATCH_GAP;
    for accent in Accent::ALL {
        let Some(color) = accent.color(ui.visuals().dark_mode) else {
            continue;
        };
        if swatch(ui, accent.name(), color, *chosen == accent) {
            *chosen = accent;
        }
    }
    let own = match *chosen {
        Accent::Own(own) => Some(own),
        _ => None,
    };
    if let Some(own) = own_swatch(ui, "accent", own, accent(ui)) {
        *chosen = Accent::Own(own);
    }
}

fn fact(ui: &mut Ui, name: &str, value: &str) {
    row(ui, FACT_HEIGHT, name, |ui| {
        // In line with the names of the choices above.
        ui.add_space(ui.spacing().button_padding.x);
        ui.add(Label::new(RichText::new(value).strong()).truncate());
    });
}

fn row<Answer>(
    ui: &mut Ui,
    height: f32,
    name: &str,
    content: impl FnOnce(&mut Ui) -> Answer,
) -> Answer {
    let size = vec2(ui.available_width(), height);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        let name_size = vec2(NAME_WIDTH, height);
        ui.allocate_ui_with_layout(name_size, Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(NAME_WIDTH);
            let label = ui.label(name);
            if let Some((_, explanation)) = EXPLAINED.iter().find(|(known, _)| *known == name) {
                label.on_hover_text(*explanation);
            }
        });
        // In a narrow drawer.
        let wrapped = Layout::left_to_right(Align::Center).with_main_wrap(true);
        let size = vec2(ui.available_width(), height);
        ui.allocate_ui_with_layout(size, wrapped, content).inner
    })
    .inner
}
