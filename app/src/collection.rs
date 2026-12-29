//! The user's albums, artists, podcasts, playlists and folders, and what can be done with them.
//! The sidebar and the folder page show it and report clicks back.

use std::{
    collections::{HashMap, HashSet},
    f32::consts::TAU,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::Result;
use eframe::egui::{
    self, DragAndDrop, PointerButton, Rect, Response, ScrollArea, Shape, Stroke, StrokeKind, Ui,
    Vec2, vec2,
};
use serde::{Deserialize, Serialize};

use crate::{
    add_to_home,
    folders::{Folder, Folders},
    home::{Item, Kind},
    icons::{self, Icon},
    landing,
    model::{Album, Artist, LibraryItem, List, Playlist, Show, Track},
    rootlist::{FolderChange, SpotifyFolder},
    selection::{Pick, Selection},
    spotify::{FOUND_OF_EACH, is_episode},
    store::Store,
    unfolding::Unfolding,
    widgets::{MENU_HEIGHT, accent, pressed},
    worker::{ALBUMS, ARTISTS, PLAYLISTS, SHOWS, with_saved},
};

const FOLDERS: &str = "folders";
const TAB: &str = "sidebar-tab";
/// Stands in for a list URI.
pub const QUEUE: &str = "queue";
const SHAKE: Duration = Duration::from_millis(450);
const SHAKES: f32 = 4.0;
const SHAKE_WIDTH: f32 = 7.0;

#[derive(Debug, PartialEq)]
pub enum Opened {
    Home,
    List(List),
    Folder(String),
    /// Not shown, but played from the top.
    Played(List),
}

impl Opened {
    /// What a click on `list` asks for. The keyboard always opens it.
    pub fn by_click(response: &Response, list: List, plays: bool) -> Self {
        if plays && response.clicked_by(PointerButton::Primary) {
            Self::Played(list)
        } else {
            Self::List(list)
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Tab {
    #[default]
    Playlists,
    Albums,
    Artists,
    Podcasts,
}

pub enum Click {
    Open(Opened),
    Show(Tab),
    Pick {
        uri: String,
        pick: Pick,
        shown: Vec<String>,
    },
    /// Into a folder, or out of every folder for `None`.
    Move {
        items: Vec<String>,
        folder: Option<String>,
    },
    CreateFolder {
        holding: Vec<String>,
    },
    Rename(String),
    Remove(String),
    OpenOrClose(String),
    /// Into a folder, in front of another item or last for `None`.
    Place {
        items: Vec<String>,
        folder: String,
        before: Option<String>,
    },
    /// In front of another folder, or last for `None`.
    PlaceFolder {
        folder: String,
        before: Option<String>,
    },
    CreatePlaylist,
    DeletePlaylists(Vec<String>),
}

/// A folder whose name is being typed.
pub struct Naming {
    pub folder: String,
    pub text: String,
    pub focused: bool,
}

/// A playlist whose name is being typed.
#[derive(Default)]
pub struct NewPlaylist {
    pub name: String,
    pub focused: bool,
    /// Songs to start it with.
    pub songs: Vec<String>,
}

/// A song on its way to a playlist, the liked songs or the queue.
pub struct DraggedSong {
    pub song: Track,
    /// Every song that is dragged, in the order they are shown, when several
    /// were picked.
    pub picked: Vec<Track>,
    /// The ids of every song that is dragged, when they are dragged out of
    /// the queue.
    pub queued: Vec<u64>,
}

impl DraggedSong {
    pub fn songs(&self) -> Vec<Track> {
        if self.picked.is_empty() {
            vec![self.song.clone()]
        } else {
            self.picked.clone()
        }
    }
}

/// A folder on its way to another place among the folders.
pub struct DraggedFolder {
    pub uri: String,
    pub name: String,
}

/// Playlists on their way to a folder.
pub struct Dragged {
    items: Vec<String>,
}

/// What is being dragged, to show it.
pub enum Load {
    /// Its name.
    Folder(String),
    Items(Vec<Item>),
}

pub struct Collection {
    store: Store,
    playlists: Vec<Playlist>,
    /// Where each of them is in `playlists`, by its URI. The sidebar looks up
    /// all that is in a folder on every frame.
    places: HashMap<String, usize>,
    albums: Vec<Album>,
    artists: Vec<Artist>,
    shows: Vec<Show>,
    folders: Folders,
    selection: Selection,
    tab: Tab,
    /// What the user looks for in the tab that is shown.
    pub filter: String,
    pub naming: Option<Naming>,
    pub new_playlist: Option<NewPlaylist>,
    /// The playlist that refused a song, and when.
    refused: Option<(String, Instant)>,
    pub unfolding: Unfolding,
    deleted: Vec<(usize, Playlist)>,
    /// For Spotify, which has not been told yet.
    folder_changes: Vec<FolderChange>,
    folder_changes_under_way: usize,
}

impl Collection {
    pub fn new(store: Store) -> Result<Self> {
        let mut collection = Self {
            playlists: store.read(PLAYLISTS).unwrap_or_default(),
            places: HashMap::new(),
            albums: store.read(ALBUMS).unwrap_or_default(),
            artists: store.read(ARTISTS).unwrap_or_default(),
            shows: store.read(SHOWS).unwrap_or_default(),
            folders: store.read_own(FOLDERS)?.unwrap_or_default(),
            selection: Selection::default(),
            tab: store.read(TAB).unwrap_or_default(),
            filter: String::new(),
            naming: None,
            new_playlist: None,
            refused: None,
            unfolding: Unfolding::default(),
            deleted: Vec::new(),
            folder_changes: Vec::new(),
            folder_changes_under_way: 0,
            store,
        };
        collection.find_places();
        Ok(collection)
    }

    pub fn set_playlists(&mut self, playlists: Vec<Playlist>) {
        self.playlists = playlists;
        self.find_places();
    }

    /// After every change of `playlists`. Of two with the same URI, the first
    /// is the one that is found.
    fn find_places(&mut self) {
        self.places.clear();
        for (place, playlist) in self.playlists.iter().enumerate() {
            self.places.entry(playlist.uri.clone()).or_insert(place);
        }
    }

    pub fn follow_folders(&mut self, folders: Vec<SpotifyFolder>) -> Result<()> {
        if self.folder_changes_under_way > 0 || !self.folder_changes.is_empty() {
            // They are from before those changes.
            return Ok(());
        }
        let before = self.folders.clone();
        self.folder_changes = self.folders.follow(folders);
        if self.folders != before {
            self.save()?;
        }
        Ok(())
    }

    /// What the user did to the folders since the last time.
    pub fn take_folder_changes(&mut self) -> Vec<FolderChange> {
        self.folder_changes_under_way += self.folder_changes.len();
        std::mem::take(&mut self.folder_changes)
    }

    /// True once none is under way, so that Spotify's folders can be followed again.
    pub fn folder_change_is_over(&mut self) -> bool {
        self.folder_changes_under_way = self.folder_changes_under_way.saturating_sub(1);
        self.folder_changes_under_way == 0
    }

    pub fn set_albums(&mut self, albums: Vec<Album>) {
        self.albums = albums;
    }

    pub fn set_artists(&mut self, artists: Vec<Artist>) {
        self.artists = artists;
    }

    pub fn set_shows(&mut self, shows: Vec<Show>) {
        self.shows = shows;
    }

    /// A folder or a new playlist.
    pub fn is_naming(&self) -> bool {
        self.naming.is_some() || self.new_playlist.is_some()
    }

    /// Their folders still know them, for when they are put back.
    fn delete(&mut self, uris: &[String]) {
        let all = std::mem::take(&mut self.playlists).into_iter().enumerate();
        let (deleted, kept): (Vec<_>, Vec<_>) =
            all.partition(|(_, playlist)| uris.contains(&playlist.uri));
        self.set_playlists(kept.into_iter().map(|(_, playlist)| playlist).collect());
        self.deleted = deleted;
        self.selection.clear();
    }

    /// The playlists the user has just deleted, with their places.
    pub fn take_deleted(&mut self) -> Vec<(usize, Playlist)> {
        std::mem::take(&mut self.deleted)
    }

    pub fn put_back(&mut self, deleted: Vec<(usize, Playlist)>) {
        for (index, playlist) in deleted {
            if self.playlist(&playlist.uri).is_none() {
                let index = index.min(self.playlists.len());
                self.playlists.insert(index, playlist);
                self.find_places();
            }
        }
    }

    pub fn stop_naming(&mut self) {
        self.naming = None;
        self.new_playlist = None;
    }

    /// Shown at once. The worker tells what Spotify made of it.
    pub fn save_item(&mut self, item: &LibraryItem, saved: bool) {
        match item {
            LibraryItem::Album(album) => {
                let albums = std::mem::take(&mut self.albums);
                self.albums = with_saved(albums, album, saved, |album| &album.uri);
            }
            LibraryItem::Artist(artist) => {
                let artists = std::mem::take(&mut self.artists);
                self.artists = with_saved(artists, artist, saved, |artist| &artist.uri);
            }
            LibraryItem::Show(show) => {
                let shows = std::mem::take(&mut self.shows);
                self.shows = with_saved(shows, show, saved, |show| &show.uri);
            }
        }
    }

    pub fn holds(&self, item: &LibraryItem) -> bool {
        match item {
            LibraryItem::Album(album) => self.album(&album.uri).is_some(),
            LibraryItem::Artist(artist) => self.artist(&artist.uri).is_some(),
            LibraryItem::Show(show) => self.show(&show.uri).is_some(),
        }
    }

    /// Those of `items` that have what the user looks for in one of their texts.
    pub fn filtered<'a, Item>(
        &self,
        items: &'a [Item],
        texts: impl Fn(&Item) -> [&str; 2],
    ) -> Vec<&'a Item> {
        let filter = self.filter.trim().to_lowercase();
        let fits = |item: &&Item| {
            let texts = texts(item);
            filter.is_empty()
                || texts
                    .iter()
                    .any(|text| text.to_lowercase().contains(&filter))
        };
        items.iter().filter(fits).collect()
    }

    pub fn tab(&self) -> Tab {
        self.tab
    }

    pub fn folders(&self) -> impl Iterator<Item = &Folder> {
        self.folders.iter()
    }

    pub fn folder(&self, uri: &str) -> Option<&Folder> {
        self.folders.get(uri)
    }

    /// Without those the user no longer has in Spotify.
    pub fn playlists_in(&self, folder: &Folder) -> Vec<&Playlist> {
        let playlist = |uri: &String| self.playlist(uri);
        folder.items.iter().filter_map(playlist).collect()
    }

    /// How many `playlists_in` would give, without gathering them.
    pub fn count_in(&self, folder: &Folder) -> usize {
        let is_known = |uri: &&String| self.places.contains_key(*uri);
        folder.items.iter().filter(is_known).count()
    }

    pub fn playlists(&self) -> &[Playlist] {
        &self.playlists
    }

    pub fn albums(&self) -> &[Album] {
        &self.albums
    }

    /// One of the user's.
    pub fn playlist(&self, uri: &str) -> Option<&Playlist> {
        self.playlists.get(*self.places.get(uri)?)
    }

    /// One the user has saved.
    pub fn album(&self, uri: &str) -> Option<&Album> {
        self.albums.iter().find(|album| album.uri == uri)
    }

    pub fn artists(&self) -> &[Artist] {
        &self.artists
    }

    /// One the user follows.
    pub fn artist(&self, uri: &str) -> Option<&Artist> {
        self.artists.iter().find(|artist| artist.uri == uri)
    }

    pub fn shows(&self) -> &[Show] {
        &self.shows
    }

    /// One the user follows.
    pub fn show(&self, uri: &str) -> Option<&Show> {
        self.shows.iter().find(|show| show.uri == uri)
    }

    /// The user has opened it, or holds a song over it.
    pub fn is_open(&self, folder: &Folder) -> bool {
        folder.open || self.unfolding.is_open(&folder.uri)
    }

    /// The playlists that are in no folder.
    pub fn loose(&self) -> Vec<&Playlist> {
        // Asked on every frame: each playlist is looked up once, and not in
        // every folder.
        let held: HashSet<&str> = self
            .folders
            .iter()
            .flat_map(|folder| folder.items.iter().map(String::as_str))
            .collect();
        self.playlists
            .iter()
            .filter(|playlist| !held.contains(playlist.uri.as_str()))
            .collect()
    }

    /// Several are picked, and this is one of them.
    pub fn is_among_picked(&self, uri: &str) -> bool {
        self.selection.len() > 1 && self.selection.contains(uri)
    }

    pub fn has_several_picked(&self) -> bool {
        self.selection.len() > 1
    }

    /// When songs are picked instead: only one kind is picked at a time.
    pub fn drop_picked(&mut self) {
        self.selection.clear();
    }

    pub fn obey(&mut self, click: Click) -> Result<Option<Opened>> {
        match click {
            Click::Open(opened) => {
                self.selection.clear();
                if let Opened::List(list) | Opened::Played(list) = &opened {
                    self.selection.pick(&list.uri, Pick::Only, &[]);
                }
                return Ok(Some(opened));
            }
            Click::Show(tab) => {
                self.show_tab(tab)?;
                return Ok(None);
            }
            Click::CreatePlaylist => {
                self.start_playlist(Vec::new())?;
                return Ok(None);
            }
            Click::Pick { uri, pick, shown } => {
                self.selection.pick(&uri, pick, &shown);
                return Ok(None);
            }
            Click::DeletePlaylists(playlists) => {
                self.delete(&playlists);
                return Ok(None);
            }
            Click::Rename(folder) => {
                self.name(folder);
                return Ok(None);
            }
            Click::Remove(folder) => {
                if let Some(id) = self.id_of(&folder) {
                    self.folder_changes.push(FolderChange::Remove { id });
                }
                self.folders.remove(&folder);
            }
            Click::OpenOrClose(folder) => self.folders.open_or_close(&folder),
            Click::Place {
                items,
                folder,
                before,
            } => {
                self.folders.place(&items, &folder, before.as_deref());
                if let Some(id) = self.id_of(&folder) {
                    self.folder_changes.push(FolderChange::Place {
                        playlists: items,
                        id,
                        before,
                    });
                }
                self.selection.clear();
            }
            Click::PlaceFolder { folder, before } => {
                self.folders.place_folder(&folder, before.as_deref());
                let before = before.map(|before| self.id_of(&before));
                if let Some(id) = self.id_of(&folder)
                    && before != Some(None)
                {
                    let before = before.flatten();
                    self.folder_changes
                        .push(FolderChange::PlaceFolder { id, before });
                }
            }
            Click::CreateFolder { holding } => {
                let folder = self.folders.create();
                if let Some(Folder {
                    id: Some(id), name, ..
                }) = self.folders.get(&folder)
                {
                    self.folder_changes.push(FolderChange::Create {
                        id: id.clone(),
                        name: name.clone(),
                        playlists: holding.clone(),
                    });
                }
                for item in &holding {
                    self.folders.put(item, Some(&folder));
                }
                self.selection.clear();
                self.name(folder);
            }
            Click::Move { items, folder } => self.put(items, folder.as_deref()),
        }
        self.save()?;
        Ok(None)
    }

    fn show_tab(&mut self, tab: Tab) -> Result<()> {
        self.selection.clear();
        self.tab = tab;
        self.filter.clear();
        self.store.write(TAB, &tab)
    }

    /// Lets the user type a name in the sidebar.
    pub fn start_playlist(&mut self, songs: Vec<String>) -> Result<()> {
        self.new_playlist = Some(NewPlaylist {
            songs,
            ..NewPlaylist::default()
        });
        self.show_tab(Tab::Playlists)
    }

    /// Shakes the playlist, or the folder that hides it.
    pub fn refuse(&mut self, playlist: String) {
        let shown = self.shown_for(playlist);
        let now = Instant::now();
        self.unfolding.linger(now);
        self.refused = Some((shown, now));
    }

    /// Lights up the playlist that took a song, or the folder that hides it.
    pub fn took_song(&mut self, context: &egui::Context, playlist: String) {
        self.unfolding.linger(Instant::now());
        landing::light_up(context, &self.shown_for(playlist), 0.0);
    }

    fn shown_for(&self, playlist: String) -> String {
        let folder = self.folders.holding(&playlist);
        let hiding = folder.filter(|folder| !self.is_open(folder));
        hiding.map(|folder| folder.uri.clone()).unwrap_or(playlist)
    }

    /// How far to the side to draw `uri` now.
    pub fn shake(&self, ui: &Ui, uri: &str) -> Vec2 {
        let refused = self.refused.as_ref().filter(|(refused, _)| refused == uri);
        let Some((_, since)) = refused else {
            return Vec2::ZERO;
        };
        let elapsed = since.elapsed();
        if elapsed < SHAKE {
            ui.ctx().request_repaint();
        }
        vec2(shake_after(elapsed), 0.0)
    }

    /// Playlists the user may add songs to.
    pub fn editable_playlists(&self) -> Vec<&Playlist> {
        self.playlists
            .iter()
            .filter(|playlist| playlist.editable)
            .collect()
    }

    /// The user's playlists with `text` in their name, before those of others.
    /// Each gets at least half of the places it can fill.
    pub fn with_own_playlists(&self, text: &str, mut others: Vec<Playlist>) -> Vec<Playlist> {
        others.retain(|other| !self.playlists.iter().any(|own| own.uri == other.uri));
        let left = FOUND_OF_EACH.saturating_sub(others.len());
        let text = text.to_lowercase();
        let own = self
            .playlists
            .iter()
            .filter(|playlist| playlist.name.to_lowercase().contains(&text))
            .take(left.max(FOUND_OF_EACH / 2))
            .cloned();
        own.chain(others).take(FOUND_OF_EACH).collect()
    }

    fn put(&mut self, mut items: Vec<String>, folder: Option<&str>) {
        self.selection.clear();
        // Those that are there already keep their places.
        items.retain(|item| self.folders.holding(item).map(|it| it.uri.as_str()) != folder);
        for item in &items {
            self.folders.put(item, folder);
        }
        if items.is_empty() {
            return;
        }
        let playlists = items;
        match folder {
            None => self
                .folder_changes
                .push(FolderChange::TakeOut { playlists }),
            Some(folder) => {
                if let Some(id) = self.id_of(folder) {
                    self.folder_changes.push(FolderChange::Place {
                        playlists,
                        id,
                        before: None,
                    });
                }
            }
        }
    }

    /// Without one, Spotify gets the folder as soon as its own are known.
    fn id_of(&self, folder: &str) -> Option<String> {
        self.folders.get(folder)?.id.clone()
    }

    fn name(&mut self, folder: String) {
        // It would hide the folder.
        self.filter.clear();
        let text = self.folders.get(&folder).map(|folder| folder.name.clone());
        self.naming = text.map(|text| Naming {
            folder,
            text,
            focused: false,
        });
    }

    pub fn finish_naming(&mut self) -> Result<()> {
        if let Some(naming) = self.naming.take() {
            let old = self.folders.get(&naming.folder).cloned();
            self.folders.rename(&naming.folder, &naming.text);
            if let (Some(old), Some(new)) = (old, self.folders.get(&naming.folder))
                && let Some(id) = &new.id
                && new.name != old.name
            {
                self.folder_changes.push(FolderChange::Rename {
                    id: id.clone(),
                    name: new.name.clone(),
                });
            }
            self.save()?;
        }
        Ok(())
    }

    fn save(&self) -> Result<()> {
        self.store.write(FOLDERS, &self.folders)
    }

    /// Picking, opening, dragging and the menu, the same wherever a playlist is
    /// shown. `shown` is everything around it, in order. `plays` is for the
    /// pointer on its play button.
    pub fn interact(
        &self,
        ui: &Ui,
        (response, plays): (&Response, bool),
        playlist: &Playlist,
        shown: &[&Playlist],
        click: &mut Option<Click>,
    ) {
        let uri = playlist.uri.as_str();
        let modifiers = ui.input(|input| input.modifiers);
        let pick = if modifiers.shift {
            Some(Pick::Range)
        } else if modifiers.command {
            Some(Pick::Toggle)
        } else if self.selection.contains(uri) {
            // It may be the start of a drag of everything picked.
            None
        } else {
            Some(Pick::Only)
        };
        if let Some(pick) = pick
            && (pressed(ui, response) || (pick == Pick::Only && response.secondary_clicked()))
        {
            *click = Some(Click::Pick {
                uri: uri.to_owned(),
                pick,
                shown: shown.iter().map(|it| it.uri.clone()).collect(),
            });
        }
        // Opens on release: a drag must not turn the page.
        if response.clicked() && !modifiers.shift && !modifiers.command {
            let list = List {
                uri: uri.to_owned(),
                name: playlist.name.clone(),
            };
            *click = Some(Click::Open(Opened::by_click(response, list, plays)));
        }
        if response.drag_started() {
            let items = self.selection.around(uri);
            response.dnd_set_drag_payload(Dragged { items });
        }
        response.context_menu(|ui| self.menu(ui, &self.selection.around(uri), click));
    }

    pub fn dragged(&self, context: &egui::Context) -> Option<Load> {
        if let Some(dragged) = DragAndDrop::payload::<Dragged>(context) {
            let playlists = dragged.items.iter().filter_map(|uri| self.playlist(uri));
            return Some(Load::Items(playlists.map(Item::from).collect()));
        }
        if let Some(dragged) = DragAndDrop::payload::<DraggedSong>(context) {
            let songs = dragged.songs().into_iter().map(Item::Song);
            return Some(Load::Items(songs.collect()));
        }
        let folder = DragAndDrop::payload::<DraggedFolder>(context)?;
        Some(Load::Folder(folder.name.clone()))
    }

    fn menu(&self, ui: &mut Ui, items: &[String], click: &mut Option<Click>) {
        let what = match items.len() {
            1 => "Move".to_owned(),
            count => format!("Move {count} playlists"),
        };
        ScrollArea::vertical()
            .max_height(MENU_HEIGHT)
            .show(ui, |ui| {
                for folder in self.folders.iter() {
                    let is_inside = items.iter().all(|item| folder.items.contains(item));
                    if !is_inside && ui.button(format!("{what} to {}", folder.name)).clicked() {
                        *click = Some(Click::Move {
                            items: items.to_vec(),
                            folder: Some(folder.uri.clone()),
                        });
                    }
                }
            });
        if ui.button(format!("{what} to a new folder")).clicked() {
            *click = Some(Click::CreateFolder {
                holding: items.to_vec(),
            });
        }
        self.add_to_home(ui, items);
        if self.any_in_a_folder(items) && ui.button(format!("{what} out of the folder")).clicked() {
            *click = Some(Click::Move {
                items: items.to_vec(),
                folder: None,
            });
        }
        ui.separator();
        let delete = match items.len() {
            1 => "Delete".to_owned(),
            count => format!("Delete {count} playlists"),
        };
        if ui.button(delete).clicked() {
            *click = Some(Click::DeletePlaylists(items.to_vec()));
        }
    }

    fn add_to_home(&self, ui: &mut Ui, playlists: &[String]) {
        add_to_home::menu(ui, Kind::Playlists, || {
            let known = playlists.iter().filter_map(|uri| self.playlist(uri));
            known.map(Item::from).collect()
        });
    }

    fn any_in_a_folder(&self, items: &[String]) -> bool {
        items
            .iter()
            .any(|item| self.folders.holding(item).is_some())
    }

    /// Lets things be dropped on `response`: into `folder`, or out of theirs.
    pub fn accept_drop(
        &self,
        ui: &Ui,
        response: &Response,
        folder: Option<&str>,
        click: &mut Option<Click>,
    ) {
        let Some(dragged) = response.dnd_hover_payload::<Dragged>() else {
            return;
        };
        let changes_nothing =
            |item: &String| self.folders.holding(item).map(|folder| folder.uri.as_str()) == folder;
        if dragged.items.iter().all(changes_nothing) {
            return;
        }
        paint_drop_target(ui, response.rect);
        if response.dnd_release_payload::<Dragged>().is_some() {
            landing::land_in(ui.ctx(), response.rect);
            if let Some(folder) = folder {
                landing::light_up(ui.ctx(), folder, landing::FALL);
            }
            *click = Some(Click::Move {
                items: dragged.items.clone(),
                folder: folder.map(str::to_owned),
            });
        }
    }
}

/// Lets playlists be dropped above or below the one in `area`,
/// which is number `index` of those `shown` in `folder`.
pub fn accept_among(
    ui: &Ui,
    area: Rect,
    folder: &Folder,
    shown: &[&Playlist],
    index: usize,
    click: &mut Option<Click>,
) {
    let Some((dragged, side)) = held_beside::<Dragged>(ui, area) else {
        return;
    };
    if !ui.input(|input| input.pointer.any_released()) {
        return;
    }
    landing::land_beside(ui.ctx(), area, matches!(side, Side::Above));
    let next = match side {
        Side::Above => shown.get(index),
        Side::Below => shown.get(index + 1),
    };
    *click = Some(Click::Place {
        items: dragged.items.clone(),
        folder: folder.uri.clone(),
        before: next.map(|playlist| playlist.uri.clone()),
    });
}

/// Lets a folder be dropped above or below `folder`, which with everything
/// shown in it fills `area`. `next` is the folder after it.
pub fn accept_folder(
    ui: &Ui,
    area: Rect,
    folder: &Folder,
    next: Option<&Folder>,
    click: &mut Option<Click>,
) {
    let Some((dragged, side)) = held_beside::<DraggedFolder>(ui, area) else {
        return;
    };
    if !ui.input(|input| input.pointer.any_released()) {
        return;
    }
    landing::land_beside(ui.ctx(), area, matches!(side, Side::Above));
    let before = match side {
        Side::Above => Some(folder),
        Side::Below => next,
    };
    *click = Some(Click::PlaceFolder {
        folder: dragged.uri.clone(),
        before: before.map(|folder| folder.uri.clone()),
    });
}

pub enum Side {
    Above,
    Below,
}

/// What is dragged over `area`, and the side of it that is nearest. A line
/// shows where it would go.
pub fn held_beside<T: Send + Sync + 'static>(ui: &Ui, area: Rect) -> Option<(Arc<T>, Side)> {
    let dragged = DragAndDrop::payload::<T>(ui.ctx())?;
    let pointer = ui.ctx().pointer_latest_pos()?;
    // Reaches halfway to the rows around it, so that there are no gaps.
    let half_gap = ui.spacing().item_spacing.y / 2.0;
    let reach = area.expand2(vec2(0.0, half_gap));
    let visible = ui.clip_rect();
    if !reach.contains(pointer) || !visible.contains(pointer) {
        return None;
    }
    let (side, y) = if pointer.y < area.center().y {
        (Side::Above, reach.top())
    } else {
        (Side::Below, reach.bottom())
    };
    // Above the first row it would be cut off.
    let y = y.max(visible.top() + 1.0).min(visible.bottom() - 1.0);
    let stroke = Stroke::new(2.0, accent(ui));
    ui.painter().hline(area.x_range(), y, stroke);
    Some((dragged, side))
}

/// The songs being dropped on `response`. Playlists take no episodes.
pub fn dropped_songs(ui: &Ui, response: &Response) -> Option<Vec<Track>> {
    let songs = |dragged: &DraggedSong| -> Vec<Track> {
        let mut songs = dragged.songs();
        songs.retain(|song| !is_episode(&song.uri));
        songs
    };
    let held = response.dnd_hover_payload::<DraggedSong>()?;
    if songs(&held).is_empty() {
        return None;
    }
    paint_drop_target(ui, response.rect);
    let dragged = response.dnd_release_payload::<DraggedSong>()?;
    Some(songs(&dragged))
}

pub fn paint_drop_target(ui: &Ui, area: Rect) {
    let stroke = Stroke::new(1.5, accent(ui));
    ui.painter()
        .rect_stroke(area, 4, stroke, StrokeKind::Inside);
}

/// Shows that something can be dropped where there is nothing yet.
pub fn paint_empty_slot(ui: &Ui, area: Rect) {
    let color = ui.visuals().weak_text_color();
    let area = area.shrink(1.0);
    let outline = [
        area.left_top(),
        area.right_top(),
        area.right_bottom(),
        area.left_bottom(),
        area.left_top(),
    ];
    let dashes = Shape::dashed_line(&outline, Stroke::new(1.0, color), 5.0, 5.0);
    ui.painter().extend(dashes);
    icons::paint(ui.painter(), Icon::Plus, area, 12.0, color);
}

/// Back and forth, and less each time.
fn shake_after(elapsed: Duration) -> f32 {
    let progress = elapsed.as_secs_f32() / SHAKE.as_secs_f32();
    if progress >= 1.0 {
        return 0.0;
    }
    SHAKE_WIDTH * (1.0 - progress) * (progress * SHAKES * TAU).sin()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn collection(name: &str) -> Collection {
        let root = std::env::temp_dir().join(format!("riddim-{name}-{}", std::process::id()));
        let mut collection = Collection::new(Store::open(root).unwrap()).unwrap();
        collection.set_playlists(
            ["one", "two", "three"]
                .map(|uri| Playlist {
                    uri: uri.into(),
                    ..Playlist::default()
                })
                .to_vec(),
        );
        collection.set_albums(vec![Album {
            uri: "album".into(),
            ..Album::default()
        }]);
        collection
    }

    fn uris(playlists: &[&Playlist]) -> Vec<String> {
        playlists.iter().map(|it| it.uri.clone()).collect()
    }

    fn in_folder(collection: &Collection, uri: &str) -> Vec<String> {
        uris(&collection.playlists_in(collection.folder(uri).unwrap()))
    }

    fn pick(collection: &mut Collection, uri: &str, pick: Pick) {
        let shown = uris(&collection.loose());
        let uri = uri.to_owned();
        collection.obey(Click::Pick { uri, pick, shown }).unwrap();
    }

    fn owned(uris: &[&str]) -> Vec<String> {
        uris.iter().map(|uri| (*uri).to_owned()).collect()
    }

    #[test]
    fn everything_picked_moves_together_and_leaves_the_list() {
        let mut collection = collection("together");
        pick(&mut collection, "one", Pick::Only);
        pick(&mut collection, "three", Pick::Toggle);
        assert!(collection.is_among_picked("one") && !collection.is_among_picked("two"));

        let holding = collection.selection.around("three");
        collection.obey(Click::CreateFolder { holding }).unwrap();
        assert_eq!(in_folder(&collection, "folder-1"), ["one", "three"]);
        assert_eq!(uris(&collection.loose()), ["two"]);
        assert_eq!(collection.selection.len(), 0);

        let items = owned(&["one", "three"]);
        let out = Click::Move {
            items,
            folder: None,
        };
        collection.obey(out).unwrap();
        assert_eq!(uris(&collection.loose()), ["one", "two", "three"]);
        fs::remove_dir_all(collection.store.root()).unwrap();
    }

    #[test]
    fn folders_and_the_tab_survive_a_restart() {
        let mut before = collection("restart");
        // Folders could hold albums once.
        let holding = owned(&["two", "album"]);
        before.obey(Click::CreateFolder { holding }).unwrap();
        before.naming.as_mut().unwrap().text = "Rock".into();
        before.finish_naming().unwrap();
        before.obey(Click::Show(Tab::Albums)).unwrap();
        before.obey(Click::OpenOrClose("folder-1".into())).unwrap();

        let mut after = Collection::new(before.store.clone()).unwrap();
        assert_eq!(after.tab(), Tab::Albums);
        assert_eq!(after.folder("folder-1").unwrap().name, "Rock");
        assert!(after.folder("folder-1").unwrap().open);
        assert!(in_folder(&after, "folder-1").is_empty(), "nothing is known");
        after.set_playlists(before.playlists.clone());
        after.set_albums(before.albums.clone());
        assert_eq!(in_folder(&after, "folder-1"), ["two"]);
        assert_eq!(after.albums().len(), 1, "it is with the albums");
        fs::remove_dir_all(before.store.root()).unwrap();
    }

    #[test]
    fn a_playlist_is_found_however_the_list_of_them_has_changed() {
        let mut collection = collection("places");
        let holding = owned(&["three", "gone", "one", "", "blå"]);
        collection.obey(Click::CreateFolder { holding }).unwrap();
        let count = |collection: &Collection| {
            let folder = collection.folder("folder-1").unwrap();
            assert_eq!(
                collection.playlists_in(folder).len(),
                collection.count_in(folder)
            );
            collection.count_in(folder)
        };
        let found = |collection: &Collection, uri: &str| {
            let playlist = collection.playlist(uri)?;
            assert_eq!(playlist.uri, uri);
            Some(playlist.name.clone())
        };
        assert_eq!(in_folder(&collection, "folder-1"), ["three", "one"]);
        assert_eq!(count(&collection), 2, "not what the user no longer has");
        for unknown in ["gone", "", "blå", "ONE", "one "] {
            assert_eq!(found(&collection, unknown), None, "{unknown}");
        }

        collection
            .obey(Click::DeletePlaylists(owned(&["one"])))
            .unwrap();
        assert_eq!(found(&collection, "one"), None);
        assert!(found(&collection, "two").is_some() && found(&collection, "three").is_some());
        assert_eq!(in_folder(&collection, "folder-1"), ["three"]);
        assert_eq!(count(&collection), 1);
        let deleted = collection.take_deleted();
        collection.put_back(deleted.clone());
        collection.put_back(deleted);
        let all: Vec<&Playlist> = collection.playlists().iter().collect();
        assert_eq!(uris(&all), ["one", "two", "three"]);
        for uri in ["one", "two", "three"] {
            assert!(found(&collection, uri).is_some(), "{uri}");
        }
        assert_eq!(in_folder(&collection, "folder-1"), ["three", "one"]);

        let named = |uri: &str, name: &str| Playlist {
            uri: uri.into(),
            name: name.into(),
            ..Playlist::default()
        };
        let twice = vec![named("same", "First"), named("same", "Second")];
        collection.set_playlists(twice.clone());
        assert_eq!(found(&collection, "same").as_deref(), Some("First"));
        assert_eq!(count(&collection), 0);

        collection.store.write(PLAYLISTS, &twice).unwrap();
        let restarted = Collection::new(collection.store.clone()).unwrap();
        assert_eq!(found(&restarted, "same").as_deref(), Some("First"));

        collection.set_playlists(Vec::new());
        assert_eq!(found(&collection, "same"), None);
        assert_eq!(count(&collection), 0);
        assert!(collection.loose().is_empty());
        fs::remove_dir_all(collection.store.root()).unwrap();
    }

    #[test]
    fn deleted_playlists_can_be_put_back_where_they_were() {
        let mut collection = collection("delete");
        let holding = owned(&["two"]);
        collection.obey(Click::CreateFolder { holding }).unwrap();
        let chosen = owned(&["three", "one"]);
        collection.obey(Click::DeletePlaylists(chosen)).unwrap();
        assert!(uris(&collection.loose()).is_empty());
        let deleted = collection.take_deleted();
        assert!(collection.take_deleted().is_empty());
        collection.put_back(deleted.clone());
        collection.put_back(deleted);
        assert_eq!(uris(&collection.loose()), ["one", "three"]);

        collection
            .obey(Click::DeletePlaylists(owned(&["two"])))
            .unwrap();
        assert!(in_folder(&collection, "folder-1").is_empty());
        let deleted = collection.take_deleted();
        collection.put_back(deleted);
        assert_eq!(in_folder(&collection, "folder-1"), ["two"]);
        let all: Vec<&Playlist> = collection.playlists.iter().collect();
        assert_eq!(uris(&all), ["one", "two", "three"]);
        fs::remove_dir_all(collection.store.root()).unwrap();
    }

    #[test]
    fn spotify_is_told_what_is_done_to_folders() {
        let root = std::env::temp_dir().join(format!("riddim-told-{}", std::process::id()));
        let mut collection = Collection::new(Store::open(root.clone()).unwrap()).unwrap();
        let folder = |id: &str, playlists: &[&str]| SpotifyFolder {
            id: id.into(),
            name: id.to_uppercase(),
            playlists: owned(playlists),
        };
        let found = || vec![folder("rock", &["a"]), folder("jazz", &["b"])];
        collection.follow_folders(found()).unwrap();
        assert!(collection.take_folder_changes().is_empty());
        let (rock, jazz) = ("folder-1".to_owned(), "folder-2".to_owned());

        let move_to = |folder: Option<&String>| Click::Move {
            items: owned(&["a", "c"]),
            folder: folder.cloned(),
        };
        collection.obey(move_to(Some(&rock))).unwrap();
        collection.obey(move_to(Some(&rock))).unwrap();
        collection.obey(move_to(None)).unwrap();
        collection.obey(move_to(None)).unwrap();
        collection
            .obey(Click::Place {
                items: owned(&["c"]),
                folder: jazz.clone(),
                before: Some("b".into()),
            })
            .unwrap();
        collection
            .obey(Click::PlaceFolder {
                folder: jazz.clone(),
                before: Some(rock.clone()),
            })
            .unwrap();
        for name in ["", "JAZZ", " Blue "] {
            collection.obey(Click::Rename(jazz.clone())).unwrap();
            collection.naming.as_mut().unwrap().text = name.into();
            collection.finish_naming().unwrap();
        }
        collection.obey(Click::OpenOrClose(jazz)).unwrap();
        collection.obey(Click::Remove(rock)).unwrap();
        let place = |playlists: &[&str], id: &str, before: Option<&str>| FolderChange::Place {
            playlists: owned(playlists),
            id: id.into(),
            before: before.map(str::to_owned),
        };
        let expected = [
            place(&["c"], "rock", None),
            FolderChange::TakeOut {
                playlists: owned(&["a", "c"]),
            },
            place(&["c"], "jazz", Some("b")),
            FolderChange::PlaceFolder {
                id: "jazz".into(),
                before: Some("rock".into()),
            },
            FolderChange::Rename {
                id: "jazz".into(),
                name: "Blue".into(),
            },
            FolderChange::Remove { id: "rock".into() },
        ];
        assert_eq!(collection.take_folder_changes(), expected);

        for left in (0..expected.len()).rev() {
            collection.follow_folders(found()).unwrap();
            assert_eq!(collection.folders().count(), 1, "that is from before");
            assert_eq!(collection.folder_change_is_over(), left == 0);
        }
        collection.follow_folders(found()).unwrap();
        assert_eq!(collection.folders().count(), 2, "Spotify did not take it");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_folder_shakes_for_a_playlist_it_hides() {
        let mut collection = collection("refuse");
        let shaken = |collection: &Collection| collection.refused.clone().unwrap().0;
        collection.refuse("one".into());
        assert_eq!(shaken(&collection), "one");

        let holding = owned(&["one"]);
        collection.obey(Click::CreateFolder { holding }).unwrap();
        collection.refuse("one".into());
        assert_eq!(shaken(&collection), "folder-1");

        let start = Instant::now();
        for now in [start, start + Duration::from_secs(1)] {
            collection.unfolding.update(true, Some("folder-1"), now);
        }
        collection.refuse("one".into());
        assert_eq!(shaken(&collection), "one", "the folder shows it");
        fs::remove_dir_all(collection.store.root()).unwrap();
    }

    #[test]
    fn a_shake_goes_both_ways_and_ends_where_it_began() {
        let offsets: Vec<f32> = (0..=SHAKE.as_millis() as u64)
            .map(|after| shake_after(Duration::from_millis(after)))
            .collect();
        assert!(offsets.iter().any(|offset| *offset > 3.0));
        assert!(offsets.iter().any(|offset| *offset < -3.0));
        assert_eq!(offsets.first(), Some(&0.0));
        assert_eq!(offsets.last(), Some(&0.0));
        assert_eq!(shake_after(Duration::from_secs(9)), 0.0);
    }

    #[test]
    fn a_search_finds_playlists_of_the_user_and_of_others() {
        let mut collection = collection("named");
        let named = |names: &[&str]| -> Vec<Playlist> {
            let playlist = |name: &&str| Playlist {
                uri: (*name).into(),
                name: (*name).into(),
                ..Playlist::default()
            };
            names.iter().map(playlist).collect()
        };
        collection.set_playlists(named(&["Rock", "Pop", "Hard rock", "rock on"]));
        let found = |others: &[&str]| {
            let found = collection.with_own_playlists("ROCK", named(others));
            let names: Vec<String> = found.into_iter().map(|found| found.name).collect();
            names.join(", ")
        };
        assert_eq!(found(&[]), "Rock, Hard rock, rock on");
        assert_eq!(found(&["a"]), "Rock, Hard rock, rock on, a");
        assert_eq!(found(&["a", "b", "c", "d"]), "Rock, Hard rock, a, b");
        assert_eq!(
            found(&["Pop", "a", "b"]),
            "Rock, Hard rock, a, b",
            "Pop is the user's"
        );
        fs::remove_dir_all(collection.store.root()).unwrap();
    }

    #[test]
    fn opening_picks_only_what_was_opened() {
        let mut collection = collection("opening");
        pick(&mut collection, "one", Pick::Only);
        pick(&mut collection, "two", Pick::Toggle);
        let list = List {
            uri: "two".into(),
            name: "Two".into(),
        };
        let opened = Opened::List(list);
        assert!(collection.obey(Click::Open(opened)).unwrap().is_some());
        assert_eq!(collection.selection.around("two"), ["two"]);
        fs::remove_dir_all(collection.store.root()).unwrap();
    }
}
