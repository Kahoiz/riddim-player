#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod add_to_home;
#[cfg_attr(unix, path = "autostart_unix.rs")]
mod autostart;
mod banner;
mod collection;
mod color_picker;
mod covers;
mod crossfade;
mod devices;
mod discord;
#[cfg_attr(
    not(any(windows, target_os = "macos")),
    path = "equalizer/elsewhere.rs"
)]
mod equalizer;
mod folder_page;
mod folders;
mod found;
mod home;
mod icons;
mod installation;
#[cfg(any(windows, target_os = "macos"))]
#[cfg_attr(target_os = "macos", path = "instance_mac.rs")]
mod instance;
mod landing;
mod liking;
mod links;
mod lyrics;
mod mark;
mod media_keys;
#[cfg(windows)]
mod memory;
mod model;
mod motion;
#[cfg(any(windows, test))]
mod pictures;
mod play_button;
mod playback_settings;
mod player;
mod plays;
#[cfg_attr(unix, path = "process_group_unix.rs")]
mod process_group;
mod quality;
mod queue;
mod ratings;
mod rgb;
mod rootlist;
mod search;
mod selection;
mod settings;
mod sidebar;
mod slider;
#[cfg(feature = "smoothness-test")]
mod smoothness;
mod soloist;
mod song_cache;
mod sound;
mod speed;
mod spotify;
mod stars;
mod store;
mod switch;
#[cfg(windows)]
mod taskbar;
mod themes;
mod tone;
mod tone_graph;
#[cfg(any(windows, target_os = "macos"))]
mod tray;
mod ui;
mod unfolding;
mod updates;
mod vinyl;
mod whats_new;
mod wheel;
mod widgets;
mod window_size;
mod worker;

use std::{env, fs::File, path::PathBuf, time::Instant};

use anyhow::{Context, Result};
use eframe::egui::{IconData, ViewportBuilder};
#[cfg(target_os = "macos")]
use winit::platform::macos::EventLoopBuilderExtMacOS;

use crate::{
    settings::Settings,
    store::Store,
    ui::{App, SMALLEST_WINDOW, replace_title_bar},
    window_size::WindowSize,
};

/// Given to the Riddim that the computer opens when the user signs in to it.
const AT_STARTUP: &str = "--at-startup";

fn main() -> Result<()> {
    let started = Instant::now();
    // Before anything of the Riddim that runs is touched, such as its log.
    #[cfg(windows)]
    let Some(first) = instance::claim()? else {
        return Ok(());
    };
    let store = Store::open(data_directory()?)?;
    let log = File::create(store.root().join("riddim.log")).context("creating the log")?;
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,riddim=info"))
        .target(env_logger::Target::Pipe(Box::new(log)))
        .init();

    #[cfg(feature = "smoothness-test")]
    if let Some(drawing) = env::args().nth(1) {
        return smoothness::run(&drawing, store);
    }

    #[cfg(windows)]
    memory::give_back_after_start();

    let is_at_startup = env::args_os().any(|argument| argument == AT_STARTUP);
    let starts_in_tray = is_at_startup && Settings::saved_in(&store).starts_in_tray;
    let window = WindowSize::saved_in(&store);
    // The Dock keeps the icon of the app only if it is given none here.
    let icon = if cfg!(target_os = "macos") {
        IconData::default()
    } else {
        mark::icon_of_program()
    };
    let options = eframe::NativeOptions {
        viewport: replace_title_bar(ViewportBuilder::default())
            .with_title("Riddim")
            .with_icon(icon)
            .with_inner_size(window.size())
            .with_maximized(window.is_maximized)
            .with_min_inner_size(SMALLEST_WINDOW),
        // The user is doing something else.
        #[cfg(target_os = "macos")]
        event_loop_builder: Some(Box::new(move |builder| {
            builder.with_activate_ignoring_other_apps(!starts_in_tray);
        })),
        ..Default::default()
    };
    eframe::run_native(
        "riddim",
        options,
        Box::new(move |creation| {
            #[cfg(windows)]
            {
                let woken = creation.egui_ctx.clone();
                first.listen(move || woken.request_repaint());
            }
            #[cfg(target_os = "macos")]
            {
                let woken = creation.egui_ctx.clone();
                instance::listen(move || woken.request_repaint());
            }
            Ok(Box::new(App::new(
                creation,
                store,
                started,
                starts_in_tray,
            )?))
        }),
    )
    .map_err(|error| anyhow::anyhow!("opening the window: {error}"))
}

fn data_directory() -> Result<PathBuf> {
    let (variable, inside) = if cfg!(windows) {
        ("LOCALAPPDATA", "riddim")
    } else if cfg!(target_os = "macos") {
        ("HOME", "Library/Application Support/riddim")
    } else {
        ("HOME", ".local/share/riddim")
    };
    let base = env::var_os(variable).with_context(|| format!("{variable} is not set"))?;
    Ok(PathBuf::from(base).join(inside))
}
