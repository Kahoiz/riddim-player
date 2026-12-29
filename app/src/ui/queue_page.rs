//! What plays now and after it.

use eframe::egui::{
    Align2, Context, FontId, Id, Key, Rect, ScrollArea, Sense, Ui, UiBuilder, Vec2, vec2,
};

use super::{
    App, RowLook, SongClick, SongRow, cover, drawer::Contents, header, pick_by, song_menu, song_row,
};
use crate::{
    collection::{DraggedSong, QUEUE, Side, held_beside, paint_drop_target, paint_empty_slot},
    icons::{self, Icon},
    landing,
    model::Track,
    motion,
    player::Command,
    queue::Queued,
    selection::Pick,
    sidebar::{is_song_dragged, scroll_towards_pointer},
    widgets::{accent, pressed},
};

const DIVIDER_HEIGHT: f32 = 17.0;
/// Sets the songs of the list apart from those the user has queued.
const IN_LIST_OPACITY: f32 = 0.55;
const BADGE_RADIUS: f32 = 7.5;
const MOST_ON_BADGE: usize = 99;
const REMOVE_WIDTH: f32 = 32.0;
const REMOVE_SIZE: f32 = 27.0;

/// Which of the songs on the page.
#[derive(Clone, Copy)]
enum Row {
    Playing,
    /// With its id.
    Queued(u64),
    /// With its place in the play order.
    InList(usize),
}

/// What the rows of a frame are drawn with, and what was done to them.
struct Rows<'a> {
    queued: &'a [Queued],
    /// Another device or app chose the music, which Soloist can only add to.
    follows: bool,
    /// The ids of those that are picked, in their order.
    picked: Vec<u64>,
    clicked: Option<(Track, Row, SongClick)>,
    picking: Option<(Row, Pick)>,
}

impl Rows<'_> {
    /// What a drag of `track` carries: everything picked when it is among
    /// several, as on a page of songs.
    fn dragged(&self, track: &Track, row: Row, is_among_several: bool) -> DraggedSong {
        let (queued, picked) = match row {
            Row::Queued(_) if is_among_several => (self.picked.clone(), self.picked_songs()),
            Row::Queued(id) => (vec![id], Vec::new()),
            Row::Playing | Row::InList(_) => (Vec::new(), Vec::new()),
        };
        DraggedSong {
            song: track.clone(),
            picked,
            queued,
        }
    }

    fn picked_songs(&self) -> Vec<Track> {
        let picked = self.queued.iter().filter(|it| self.picked.contains(&it.id));
        picked.map(|queued| queued.song.clone()).collect()
    }
}

/// What a queued song is picked by.
fn key(id: u64) -> String {
    id.to_string()
}

impl App {
    /// Opens the queue and closes it again. Takes songs dropped on it.
    pub(super) fn queue_button(&mut self, ui: &mut Ui) {
        let is_open = self.drawer.shows(Contents::Queue);
        let is_lit = is_open || is_song_dragged(ui);
        let response = icons::toggle_response(ui, Icon::Queue, 16.0, "Queue", is_lit);
        self.queue_badge(ui, response.rect);
        if response.dnd_hover_payload::<DraggedSong>().is_some() {
            paint_drop_target(ui, response.rect);
        }
        if let Some(dragged) = response.dnd_release_payload::<DraggedSong>() {
            landing::land(ui.ctx(), response.rect.center());
            self.move_or_queue(&dragged, None);
        }
        if !pressed(ui, &response) {
            return;
        }
        if is_open {
            self.drawer.close();
        } else {
            self.drawer.open(Contents::Queue);
        }
    }

    fn queue_badge(&self, ui: &Ui, button: Rect) {
        let count = self.up_next.queued.len();
        let grown = ui
            .ctx()
            .animate_bool_responsive(Id::unique("queue badge"), count > 0);
        let center = button.right_top() + vec2(-6.0, 7.0);
        let painter = ui.painter();
        painter.circle_filled(center, BADGE_RADIUS * grown, accent(ui));
        if count == 0 {
            return;
        }
        let text = if count > MOST_ON_BADGE {
            format!("{MOST_ON_BADGE}+")
        } else {
            count.to_string()
        };
        let font = FontId::proportional(9.0 * grown);
        painter.text(
            center,
            Align2::CENTER_CENTER,
            text,
            font,
            ui.visuals().panel_fill,
        );
    }

    pub(super) fn queue_page(&mut self, ui: &mut Ui, name_ends_at: f32) {
        header::name_row(ui, name_ends_at, |ui| {
            header::name(ui, "Queue");
            let can_clear = !self.up_next.queued.is_empty() && !self.up_next.follows;
            if can_clear && icons::button(ui, Icon::Bin, 13.0, "Clear") {
                self.command(Command::ClearQueue);
            }
        });
        self.problems(ui);
        self.drop_picked_in_queue(ui);
        let picked = self.picked_queued();
        if picked.len() > 1 {
            // The page behind has none picked by now.
            self.hearts_of_picked.clear();
        }
        // Rows that are clicked may change it.
        let up_next = std::mem::take(&mut self.up_next);
        let mut rows = Rows {
            queued: &up_next.queued,
            follows: up_next.follows,
            picked,
            clicked: None,
            picking: None,
        };
        ScrollArea::vertical()
            .id_salt(QUEUE)
            .auto_shrink(false)
            .show(ui, |ui| {
                if is_song_dragged(ui) {
                    scroll_towards_pointer(ui);
                }
                if let Some(playing) = self.playback.as_ref().map(|it| it.track.clone()) {
                    self.queue_row(ui, &playing, Row::Playing, &mut rows);
                }
                // What another device or app chose can be seen, but not changed.
                if up_next.queued.is_empty() && !up_next.follows {
                    self.empty_queue(ui);
                }
                for (index, queued) in up_next.queued.iter().enumerate() {
                    let row = Row::Queued(queued.id);
                    let area = self.queue_row(ui, &queued.song, row, &mut rows);
                    let next = up_next.queued.get(index + 1).map(|queued| queued.id);
                    self.accept_beside(ui, area, queued.id, next);
                }
                if !up_next.list.is_empty() && !up_next.follows {
                    divider(ui);
                }
                for upcoming in &up_next.list {
                    let row = Row::InList(upcoming.place);
                    self.queue_row(ui, &upcoming.song, row, &mut rows);
                }
            });
        let Rows {
            clicked, picking, ..
        } = rows;
        let follows = up_next.follows;
        self.up_next = up_next;
        if let Some((row, pick)) = picking.filter(|_| !follows) {
            self.pick_queued(row, pick);
        }
        let is_choice = |click: &SongClick| matches!(click, SongClick::Play | SongClick::Remove);
        let clicked = clicked.filter(|(_, _, click)| !(follows && is_choice(click)));
        if let Some((song, row, click)) = clicked {
            self.obey_in_queue(ui.ctx(), song, row, click);
        }
    }

    /// Nothing stays picked that cannot be changed, or while playlists are
    /// picked: only one kind is at a time. Escape drops it as on a page.
    fn drop_picked_in_queue(&mut self, ui: &Ui) {
        let is_escaped = ui.input(|input| input.key_pressed(Key::Escape));
        let is_other_kind_picked = self.collection.has_several_picked();
        if self.up_next.follows || is_other_kind_picked || is_escaped {
            self.picked_in_queue.clear();
        }
    }

    /// The ids of the queued songs that are picked, in their order. Those that
    /// have played or were removed since are left out.
    pub(super) fn picked_queued(&self) -> Vec<u64> {
        let ids = self.up_next.queued.iter().map(|queued| queued.id);
        ids.filter(|id| self.picked_in_queue.contains(&key(*id)))
            .collect()
    }

    /// Ctrl adds a queued song or takes it out, and Shift takes all up to it.
    /// Only songs the user queued are picked: the others cannot be moved or
    /// removed, and a plain click on one of them drops what is picked.
    fn pick_queued(&mut self, row: Row, pick: Pick) {
        let Row::Queued(id) = row else {
            if pick == Pick::Only {
                self.picked_in_queue.clear();
            }
            return;
        };
        let shown: Vec<String> = self.up_next.queued.iter().map(|it| key(it.id)).collect();
        self.picked_in_queue.pick(&key(id), pick, &shown);
        // Only one kind is picked at a time.
        self.picked.clear();
        self.collection.drop_picked();
    }

    fn empty_queue(&self, ui: &mut Ui) {
        let size = vec2(ui.available_width(), self.song_height());
        let (area, response) = ui.allocate_exact_size(size, Sense::hover());
        paint_empty_slot(ui, area);
        let response = response.on_hover_text("Drag songs here");
        if response.dnd_hover_payload::<DraggedSong>().is_some() {
            paint_drop_target(ui, area);
        }
        if let Some(dragged) = response.dnd_release_payload::<DraggedSong>() {
            landing::land_in(ui.ctx(), area);
            self.queue_all(&dragged, None);
        }
    }

    /// Lets songs be dropped above or below the queued one in `area`.
    fn accept_beside(&self, ui: &Ui, area: Rect, id: u64, next: Option<u64>) {
        let Some((dragged, side)) = held_beside::<DraggedSong>(ui, area) else {
            return;
        };
        if !ui.input(|input| input.pointer.any_released()) {
            return;
        }
        landing::land_beside(ui.ctx(), area, matches!(side, Side::Above));
        let before = match side {
            Side::Above => Some(id),
            Side::Below => next,
        };
        self.move_or_queue(&dragged, before);
    }

    /// Songs that are queued already go there, and are not added again.
    /// Several go together, so that they land as they were picked.
    fn move_or_queue(&self, dragged: &DraggedSong, before: Option<u64>) {
        match dragged.queued.as_slice() {
            [] => self.queue_all(dragged, before),
            [id] => self.command(Command::MoveQueued { id: *id, before }),
            ids => self.command(Command::MoveSeveralQueued {
                ids: ids.to_vec(),
                before,
            }),
        }
    }

    /// Every song that is dragged, in their order, before the same one.
    fn queue_all(&self, dragged: &DraggedSong, before: Option<u64>) {
        for song in dragged.songs() {
            self.command(Command::AddToQueue { song, before });
        }
    }

    fn queue_row(&mut self, ui: &mut Ui, track: &Track, row: Row, rows: &mut Rows) -> Rect {
        let size = vec2(ui.available_width(), self.song_height());
        let (_, area) = ui.allocate_space(size);
        // Named after the song, so a drag or menu stays with it when rows move.
        let id = match row {
            Row::Playing => Id::unique("playing now"),
            Row::Queued(id) => Id::unique(("queued", id)),
            Row::InList(place) => Id::unique(("in list", place)),
        };
        let place_on_page = area.top() - ui.min_rect().top();
        let offset = motion::glide(ui.ctx(), id.with("place"), place_on_page);
        let area = area.translate(vec2(0.0, offset));
        if !ui.is_rect_visible(area) {
            return area;
        }
        let (song_area, remove_area) = area.split_left_right_at_x(area.right() - REMOVE_WIDTH);
        let place = |area| UiBuilder::new().scope_id(id).max_rect(area);
        let is_picked = matches!(row, Row::Queued(id) if rows.picked.contains(&id));
        let is_among_several = is_picked && rows.picked.len() > 1;
        let look = RowLook {
            selected: is_picked,
            playing: matches!(row, Row::Playing),
            rating: self.ratings.get(&track.uri),
            is_liked: self.liked.contains(&track.uri),
            is_compact: self.settings.compact,
            can_be_played: !matches!(row, Row::Playing),
            is_among_picked: is_among_several,
        };
        let cover = if look.is_compact {
            None
        } else {
            cover(&mut self.covers, &self.worker, track.cover.as_deref())
        };
        let mut song_ui = ui.new_child(place(song_area));
        if matches!(row, Row::InList(_)) {
            song_ui.multiply_opacity(IN_LIST_OPACITY);
        }
        let song_row = song_row(&mut song_ui, track, cover, look, QUEUE);
        if let Some(pick) = pick_by(ui, &song_row, is_among_several) {
            rows.picking = Some((row, pick));
        }
        let SongRow {
            response,
            mut click,
            is_on_button,
            heart,
            ..
        } = song_row;
        if is_among_several {
            self.hearts_of_picked.insert(track.uri.clone(), heart);
        }
        if response.drag_started() {
            response.dnd_set_drag_payload(rows.dragged(track, row, is_among_several));
        }
        if response.double_clicked() && !is_on_button {
            click = Some(SongClick::Play);
        }
        response.context_menu(|ui| {
            let playlists = self.collection.editable_playlists();
            // What is up next is taken out of the window while its rows are drawn.
            click = song_menu(ui, track, &playlists, QUEUE, look.is_liked, rows.follows)
                .or(click.take());
        });
        if matches!(row, Row::Queued(_)) {
            let button = Rect::from_center_size(remove_area.center(), Vec2::splat(REMOVE_SIZE));
            let mut button = ui.new_child(place(button).scope_id(id.with("remove")));
            if icons::button(&mut button, Icon::Remove, 9.0, "Remove") {
                click = Some(SongClick::Remove);
            }
        }
        if let Some(click) = click {
            rows.clicked = Some((track.clone(), row, click));
        }
        area
    }

    /// What is chosen for one of several picked songs is done to all of them.
    fn obey_for_several_queued(&mut self, context: &Context, ids: Vec<u64>, click: SongClick) {
        if matches!(click, SongClick::Remove) {
            return self.command(Command::RemoveSeveralQueued(ids));
        }
        let picked = self.up_next.queued.iter().filter(|it| ids.contains(&it.id));
        let songs = picked.map(|queued| queued.song.clone()).collect();
        self.obey_about_several(context, songs, click);
    }

    fn obey_in_queue(&mut self, context: &Context, song: Track, row: Row, click: SongClick) {
        let is_for_one = matches!(click, SongClick::Play | SongClick::Open(_));
        let several = self.picked_queued();
        let is_among_them = matches!(row, Row::Queued(id) if several.contains(&id));
        if several.len() > 1 && is_among_them && !is_for_one {
            return self.obey_for_several_queued(context, several, click);
        }
        match (click, row) {
            (SongClick::Play, Row::Queued(id)) => {
                self.show_at_once(song, None);
                self.command(Command::PlayQueued(id));
            }
            (SongClick::Play, Row::InList(place)) => {
                let uri = song.uri.clone();
                let list = self.playback.as_ref().and_then(|it| it.list.clone());
                self.show_at_once(song, list);
                self.command(Command::PlayInList { place, uri });
            }
            (SongClick::Remove, Row::Queued(id)) => self.command(Command::RemoveQueued(id)),
            (SongClick::Play | SongClick::Remove, _) => {}
            (click, _) => self.obey_about(context, song, click),
        }
    }
}

fn divider(ui: &mut Ui) {
    let size = vec2(ui.available_width(), DIVIDER_HEIGHT);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let line = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter().hline(area.x_range(), area.center().y, line);
}
