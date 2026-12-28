//! The user's own front page: modules with what they picked, and what was played
//! last.

mod board;
mod preset;
mod rated;
mod recents;
mod tiles;

use serde::{Deserialize, Serialize};

pub use board::{Block, COLUMNS, place, settle};
pub use preset::Preset;
pub use rated::{NEW_RELEASES, RATED, Rated};
pub use recents::Recents;
pub use tiles::{LINE_HEIGHT, ROW_HEIGHT, Tiles};

use crate::{
    model::{Album, Artist, LIKED_SONGS, List, Playlist, Show, Track},
    ratings::Rule,
    rgb::Rgb,
    spotify::{is_album, is_artist, is_show},
};

pub const HOME: &str = "home";

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    Albums,
    Artists,
    #[default]
    Songs,
    Playlists,
    Podcasts,
    /// Filled by what is played.
    Recents,
    /// Filled by the songs with the ratings of its rule.
    Rated,
    /// Filled by what the followed artists released last.
    NewReleases,
}

impl Kind {
    pub const ALL: [Self; 8] = [
        Self::Albums,
        Self::Artists,
        Self::Songs,
        Self::Playlists,
        Self::Podcasts,
        Self::Recents,
        Self::Rated,
        Self::NewReleases,
    ];

    /// Nothing can be put into it or taken out of it.
    pub fn fills_itself(self) -> bool {
        matches!(self, Self::Recents | Self::Rated | Self::NewReleases)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Albums => "Albums",
            Self::Artists => "Artists",
            Self::Songs => "Songs",
            Self::Playlists => "Playlists",
            Self::Podcasts => "Podcasts",
            Self::Recents => "Recents",
            Self::Rated => "Rated",
            Self::NewReleases => "New releases",
        }
    }

    fn look(self) -> Look {
        match self {
            Self::Songs | Self::Recents | Self::Rated => Look::Rows,
            _ => Look::Covers,
        }
    }

    /// Of a new module: covers lie next to each other, and rows below.
    fn size(self) -> (usize, usize) {
        match self.look() {
            Look::Covers => (7, 4),
            Look::Rows => (5, 8),
        }
    }
}

/// How modules lie on the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Layout {
    /// Below each other, and what is in them scrolls sideways.
    #[default]
    Shelves,
    /// Anywhere on the grid.
    Board,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Background {
    None,
    Panel,
    FromCovers,
    Own(Rgb),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HomeOptions {
    pub layout: Layout,
    shelf_background: Background,
    board_background: Background,
}

impl Default for HomeOptions {
    fn default() -> Self {
        Self {
            layout: Layout::default(),
            shelf_background: Background::None,
            board_background: Background::Panel,
        }
    }
}

impl HomeOptions {
    /// Of modules without one of their own. Each layout has its own.
    pub fn background(&mut self) -> &mut Background {
        match self.layout {
            Layout::Shelves => &mut self.shelf_background,
            Layout::Board => &mut self.board_background,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Look {
    #[default]
    Covers,
    Rows,
}

/// What it takes to show a list and to open it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shortcut {
    pub list: List,
    pub below: String,
    /// As a playlist has them.
    pub covers: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Item {
    List(Shortcut),
    Song(Track),
}

impl Item {
    pub fn liked_songs() -> Self {
        Self::List(Shortcut {
            list: List::liked_songs(),
            below: String::new(),
            covers: Vec::new(),
        })
    }

    pub fn uri(&self) -> &str {
        match self {
            Self::List(shortcut) => &shortcut.list.uri,
            Self::Song(song) => &song.uri,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::List(shortcut) => &shortcut.list.name,
            Self::Song(song) => &song.title,
        }
    }

    /// Nothing if there is no more to tell than the module does.
    pub fn below(&self) -> &str {
        match self {
            // Saved that way until 1.2.3.
            Self::List(shortcut) if matches!(shortcut.below.as_str(), "Artist" | "Playlist") => "",
            Self::List(shortcut) => &shortcut.below,
            Self::Song(song) => &song.artists,
        }
    }

    pub fn covers(&self) -> &[String] {
        match self {
            Self::List(shortcut) => &shortcut.covers,
            Self::Song(song) => song.cover.as_slice(),
        }
    }

    pub fn is_liked_songs(&self) -> bool {
        self.uri() == LIKED_SONGS
    }

    /// Of the modules it can be in.
    pub fn kind(&self) -> Kind {
        match self {
            Self::Song(_) => Kind::Songs,
            Self::List(Shortcut { list, .. }) if is_album(&list.uri) => Kind::Albums,
            Self::List(Shortcut { list, .. }) if is_artist(&list.uri) => Kind::Artists,
            Self::List(Shortcut { list, .. }) if is_show(&list.uri) => Kind::Podcasts,
            Self::List(_) => Kind::Playlists,
        }
    }
}

fn shortcut(uri: &str, name: &str, below: &str, covers: &[String]) -> Item {
    Item::List(Shortcut {
        list: List {
            uri: uri.to_owned(),
            name: name.to_owned(),
        },
        below: below.to_owned(),
        covers: covers.to_vec(),
    })
}

impl From<&Album> for Item {
    fn from(album: &Album) -> Self {
        shortcut(
            &album.uri,
            &album.name,
            &album.artists,
            album.cover.as_slice(),
        )
    }
}

impl From<&Artist> for Item {
    fn from(artist: &Artist) -> Self {
        shortcut(&artist.uri, &artist.name, "", artist.cover.as_slice())
    }
}

impl From<&Playlist> for Item {
    fn from(playlist: &Playlist) -> Self {
        let below = playlist.owner.as_deref().unwrap_or_default();
        shortcut(&playlist.uri, &playlist.name, below, &playlist.covers)
    }
}

impl From<&Show> for Item {
    fn from(show: &Show) -> Self {
        shortcut(
            &show.uri,
            &show.name,
            &show.publisher,
            show.cover.as_slice(),
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Module {
    pub id: u64,
    pub kind: Kind,
    /// What it shows, if it is one of recents.
    pub recent: Kind,
    /// Which songs it shows, if it is one of rated songs.
    pub rule: Rule,
    /// Without one, it has no heading.
    pub name: String,
    pub items: Vec<Item>,
    pub look: Look,
    /// `None` for the one chosen in the options.
    pub background: Option<Background>,
    pub block: Block,
}

impl Module {
    pub fn holds(&self, uri: &str) -> bool {
        self.items.iter().any(|item| item.uri() == uri)
    }

    /// The name and the look go along, unless the user chose others.
    pub fn show_recent(&mut self, kind: Kind) {
        let is_usual_name = self.name == self.usual_name() || self.name == self.kind.name();
        let is_usual_look = self.look == self.recent.look();
        self.recent = kind;
        if is_usual_name {
            self.name = self.usual_name();
        }
        if is_usual_look {
            self.look = kind.look();
        }
    }

    /// The name goes along, unless the user chose another.
    pub fn set_rule(&mut self, rule: Rule) {
        let is_usual_name = self.name == self.usual_name() || self.name == self.kind.name();
        self.rule = rule;
        if is_usual_name {
            self.name = self.usual_name();
        }
    }

    fn usual_name(&self) -> String {
        match self.kind {
            Kind::Recents => format!("Recent {}", self.recent.name().to_lowercase()),
            Kind::Rated => self.rule.name(),
            kind => kind.name().to_owned(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    /// From the top, where they are shelves.
    pub modules: Vec<Module>,
    last_id: u64,
}

impl Home {
    /// As it was saved, but with every block on the grid.
    pub fn tidied(mut self) -> Self {
        self.arrange(settle);
        self
    }

    pub fn module_mut(&mut self, id: u64) -> Option<&mut Module> {
        self.modules.iter_mut().find(|module| module.id == id)
    }

    /// Where there is room for it. Gives its id.
    pub fn create(&mut self, kind: Kind) -> u64 {
        self.last_id += 1;
        let blocks = self.blocks();
        let mut module = Module {
            id: self.last_id,
            kind,
            look: kind.look(),
            block: Block::among(&blocks, kind.size()),
            ..Module::default()
        };
        module.name = module.usual_name();
        self.modules.push(module);
        self.last_id
    }

    pub fn remove(&mut self, id: u64) -> Option<(usize, Module)> {
        let index = self.modules.iter().position(|module| module.id == id)?;
        let removed = self.modules.remove(index);
        self.arrange(settle);
        Some((index, removed))
    }

    pub fn put_back(&mut self, index: usize, module: Module) {
        let index = index.min(self.modules.len());
        let wanted = module.block;
        self.modules.insert(index, module);
        self.arrange(|blocks| place(blocks, index, wanted));
    }

    /// Those that are there already stay where they are.
    pub fn add(&mut self, id: u64, items: Vec<Item>) {
        let Some(module) = self.module_mut(id) else {
            return;
        };
        for item in items {
            if item.kind() == module.kind && !module.holds(item.uri()) {
                module.items.push(item);
            }
        }
    }

    pub fn take_out(&mut self, id: u64, uri: &str) {
        if let Some(module) = self.module_mut(id) {
            module.items.retain(|item| item.uri() != uri);
        }
    }

    /// To the place of another one.
    pub fn move_item(&mut self, id: u64, uri: &str, to: &str) {
        let Some(module) = self.module_mut(id) else {
            return;
        };
        let place = |uri: &str| module.items.iter().position(|item| item.uri() == uri);
        if let (Some(from), Some(to)) = (place(uri), place(to)) {
            let item = module.items.remove(from);
            module.items.insert(to, item);
        }
    }

    pub fn items_mut(&mut self) -> impl Iterator<Item = &mut Item> {
        self.modules.iter_mut().flat_map(|module| &mut module.items)
    }

    pub fn blocks(&self) -> Vec<Block> {
        self.modules.iter().map(|module| module.block).collect()
    }

    pub fn arrange(&mut self, change: impl FnOnce(&mut [Block])) {
        let mut blocks = self.blocks();
        change(&mut blocks);
        for (module, block) in self.modules.iter_mut().zip(blocks) {
            module.block = block;
        }
    }
}

/// Names and covers may have changed. Tells whether any has.
pub fn refresh<'a>(
    items: impl Iterator<Item = &'a mut Item>,
    now: impl Fn(&str) -> Option<Item>,
) -> bool {
    let mut is_changed = false;
    for item in items {
        if let Some(now) = now(item.uri()).filter(|now| now != item) {
            *item = now;
            is_changed = true;
        }
    }
    is_changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn album(name: &str) -> Item {
        Item::from(&Album {
            uri: format!("spotify:album:{name}"),
            name: name.into(),
            ..Album::default()
        })
    }

    fn names(items: &[Item]) -> String {
        items.iter().map(Item::name).collect()
    }

    #[test]
    fn a_module_takes_what_is_of_its_kind_once() {
        let mut home = Home::default();
        let albums = home.create(Kind::Albums);
        home.add(albums, vec![album("a"), album("b"), album("a")]);
        home.add(albums, vec![Item::Song(Track::default()), album("c")]);
        let shown = |home: &Home| names(&home.modules[0].items);
        assert_eq!(shown(&home), "abc");
        home.move_item(albums, "spotify:album:c", "spotify:album:a");
        assert_eq!(shown(&home), "cab");
        home.move_item(albums, "spotify:album:c", "spotify:album:b");
        assert_eq!(shown(&home), "abc");
        home.move_item(albums, "spotify:album:c", "gone");
        home.take_out(albums, "spotify:album:b");
        assert_eq!(shown(&home), "ac");
        home.add(99, vec![album("d")]);
        assert_eq!(shown(&home), "ac");
    }

    #[test]
    fn a_removed_module_comes_back_where_it_was() {
        let mut home = Home::default();
        for kind in Kind::ALL {
            home.create(kind);
        }
        let before = home.clone();
        let (index, removed) = home.remove(3).unwrap();
        assert_eq!(home.modules.len(), Kind::ALL.len() - 1);
        home.put_back(index, removed);
        assert_eq!(home, before);
        assert!(home.remove(99).is_none());
        let next = Kind::ALL.len() as u64 + 1;
        assert_eq!(home.create(Kind::Songs), next, "ids are not used again");
    }

    #[test]
    fn what_a_module_tells_is_not_said_again_below_its_items() {
        let artist = Item::from(&Artist {
            name: "Ella".into(),
            ..Artist::default()
        });
        let own = Playlist::default();
        let of_another = Playlist {
            owner: Some("Nina".into()),
            ..own.clone()
        };
        for item in [artist, Item::from(&own), Item::liked_songs()] {
            assert_eq!(item.below(), "");
        }
        assert_eq!(Item::from(&of_another).below(), "Nina");
        assert_eq!(
            shortcut("spotify:artist:a", "Ella", "Artist", &[]).below(),
            ""
        );
    }

    #[test]
    fn recents_are_named_after_what_they_show_until_the_user_names_them() {
        let mut home = Home::default();
        let id = home.create(Kind::Recents);
        let module = home.module_mut(id).unwrap();
        assert_eq!(
            (module.name.as_str(), module.look),
            ("Recent songs", Look::Rows)
        );
        module.show_recent(Kind::Albums);
        assert_eq!(
            (module.name.as_str(), module.look),
            ("Recent albums", Look::Covers)
        );
        module.name = "Mine".into();
        module.look = Look::Rows;
        module.show_recent(Kind::Podcasts);
        assert_eq!((module.name.as_str(), module.look), ("Mine", Look::Rows));
    }

    #[test]
    fn a_saved_page_that_makes_no_sense_ends_up_on_the_grid() {
        let saved = r#"{"modules": [
            {"id": 1, "block": {"column": 40, "row": 900, "width": 0, "height": 0}},
            {"id": 2, "block": {"column": 0, "row": 900, "width": 99, "height": 99}},
            {"id": 3}
        ]}"#;
        let home: Home = serde_json::from_str(saved).unwrap();
        for block in home.tidied().blocks() {
            assert!(block.width >= 1 && block.column + block.width <= COLUMNS);
            assert!(block.height >= 1 && block.row < 100);
        }
    }

    #[test]
    fn a_page_reads_back_as_it_was_saved() {
        let mut home = Home::default();
        let albums = home.create(Kind::Albums);
        home.add(albums, vec![album("æ"), album("東")]);
        let module = home.module_mut(albums).unwrap();
        module.background = Some(Background::Own(Rgb([1, 2, 3])));
        module.look = Look::Rows;
        let saved = serde_json::to_string(&home).unwrap();
        assert_eq!(serde_json::from_str::<Home>(&saved).unwrap(), home);
    }
}
