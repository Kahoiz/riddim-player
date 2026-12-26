//! The page with the lyrics of the song that plays. They move along with it.

use std::time::{Duration, Instant};

use anyhow::Result;
use eframe::egui::{
    Align, Color32, CursorIcon, FontId, Id, Label, Mesh, Pos2, Rect, RichText, Role, ScrollArea,
    Sense, Ui, WidgetInfo, emath::TSTransform, epaint::TextShape, lerp, pos2,
    style::ScrollAnimation, vec2,
};

use super::{App, Page, header};
use crate::{
    icons::{self, Icon},
    lyrics::{Line, Lyrics},
    motion::{self, Entrance, Way},
    player::Clock,
    widgets::{accent, paint_focus, pressed},
    worker::Request,
};

const LINE_SIZE: f32 = 22.0;
/// Of the line that is sung.
const SUNG_SIZE: f32 = 30.0;
/// Every line has the room of a sung one, so that nothing moves as they grow.
const LINE_GAP: f32 = 8.0;
/// How well the lines can be seen, by how far they are from the sung one.
const FADED: [f32; 4] = [1.0, 0.95, 0.8, 0.65];
/// How much of the cover's color is at the top of the page.
const COVER_SHARE: f32 = 0.35;
const MARGIN: f32 = 6.0;
/// How long the page stays where the user has scrolled to.
const LEFT_ALONE_FOR: Duration = Duration::from_secs(4);

#[derive(Default)]
pub(super) struct LyricsPage {
    /// The song they are of, or are awaited for.
    song: String,
    words: Words,
    /// The line the page has moved to.
    followed: Option<usize>,
    /// When the user last scrolled away from it.
    moved_by_user: Option<Instant>,
}

#[derive(Default)]
enum Words {
    #[default]
    Awaited,
    Missing,
    Failed,
    Here(Lyrics, Entrance),
}

impl App {
    /// Opens the lyrics and closes them again.
    pub(super) fn lyrics_button(&mut self, ui: &mut Ui) {
        let is_open = matches!(self.page, Page::Lyrics);
        if !icons::toggle(ui, Icon::Microphone, 16.0, "Lyrics", is_open) {
            return;
        }
        if is_open {
            self.go_back();
            return;
        }
        if matches!(self.lyrics.words, Words::Failed) {
            self.lyrics = LyricsPage::default();
        }
        self.open_from_here(Page::Lyrics);
    }

    pub(super) fn lyrics_page(&mut self, ui: &mut Ui) {
        let Some(playback) = &self.playback else {
            header::name_row(ui, self.name_ends_at, |ui| header::name(ui, "Lyrics"));
            self.problems(ui);
            ui.weak("Nothing is playing");
            return;
        };
        let (song, clock) = (playback.track.uri.clone(), playback.clock);
        header::name_row(ui, self.name_ends_at, |ui| {
            header::name(ui, &playback.track.title);
            let artists = RichText::new(&playback.track.artists).weak();
            ui.add(Label::new(artists).truncate());
        });
        self.problems(ui);
        if self.lyrics.song != song {
            self.lyrics = LyricsPage {
                song: song.clone(),
                ..LyricsPage::default()
            };
            self.request(Request::Lyrics(song));
        }
        if let Some(start) = self.lyrics.show(ui, clock) {
            self.seek(start);
        }
    }

    /// Behind the whole page, where it fades out towards the bottom.
    pub(super) fn color_from_cover(&self, ui: &Ui) {
        let cover = self
            .playback
            .as_ref()
            .and_then(|playback| playback.track.cover.as_ref());
        let Some((cover, color)) = cover.and_then(|id| Some((id, self.covers.color(id)?))) else {
            return;
        };
        let shown = motion::fade_in(ui.ctx(), Id::unique(("behind lyrics", cover)));
        let color = color.gamma_multiply(COVER_SHARE * shown);
        let page = ui.clip_rect();
        let mut mesh = Mesh::default();
        mesh.colored_vertex(page.left_top(), color);
        mesh.colored_vertex(page.right_top(), color);
        mesh.colored_vertex(page.left_bottom(), Color32::TRANSPARENT);
        mesh.colored_vertex(page.right_bottom(), Color32::TRANSPARENT);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 2, 3);
        ui.painter().add(mesh);
    }
}

impl LyricsPage {
    pub(super) fn learn(&mut self, song: &str, lyrics: Result<Option<Lyrics>>) {
        // Another song may play by now.
        if self.song != song {
            return;
        }
        self.words = match lyrics {
            Ok(Some(lyrics)) => Words::Here(lyrics, Entrance::new(Way::AtOnce)),
            Ok(None) => Words::Missing,
            Err(error) => {
                log::warn!("the lyrics of {song}: {error:#}");
                Words::Failed
            }
        };
    }

    /// Returns when a line starts that was clicked.
    fn show(&mut self, ui: &mut Ui, clock: Clock) -> Option<Duration> {
        let (lyrics, entrance) = match &mut self.words {
            Words::Here(lyrics, entrance) => (lyrics, entrance),
            Words::Awaited => {
                ui.weak("Looking for the lyrics…");
                return None;
            }
            Words::Missing => {
                ui.weak("Spotify has no lyrics for this song");
                return None;
            }
            Words::Failed => {
                ui.weak("The lyrics could not be loaded");
                return None;
            }
        };
        entrance.advance(ui.ctx());
        ui.multiply_opacity(entrance.progress());

        let position = clock.now();
        if clock.playing
            && let Some(next) = lyrics.next_start(position)
        {
            ui.ctx().request_repaint_after(next - position);
        }
        let page = ui.available_rect_before_wrap();
        if is_moved_by_user(ui, page) {
            self.moved_by_user = Some(Instant::now());
        }
        let may_follow = self
            .moved_by_user
            .is_none_or(|at| clock.playing && at.elapsed() > LEFT_ALONE_FOR);
        let current = lyrics.line_at(position);
        let target = current.unwrap_or_default();
        let is_read_ahead = !may_follow;
        let sung = Id::unique(("sung line", &self.song));
        let pace = ui.style().animation_time;
        let sung = ui.ctx().animate_value_with_time(sung, target as f32, pace);
        let mut clicked = None;
        // It would hide the color of the cover.
        ui.spacing_mut().scroll.fade.strength = 0.0;
        ScrollArea::vertical()
            .id_salt(("lyrics", &self.song))
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = LINE_GAP;
                for (index, line) in lyrics.lines.iter().enumerate() {
                    let id = Id::unique(("lyrics", &self.song, index));
                    let look = Look {
                        is_timed: lyrics.is_timed,
                        is_current: current == Some(index),
                        strength: if is_read_ahead {
                            1.0
                        } else {
                            strength((index as f32 - sung).abs())
                        },
                    };
                    let (area, is_clicked) = show_line(ui, id, line, look);
                    if is_clicked {
                        clicked = Some(line.start);
                    }
                    let is_due = self.followed != Some(index) || self.moved_by_user.is_some();
                    if lyrics.is_timed && index == target && may_follow && is_due {
                        // When the page opens, it is there already.
                        let animation = if self.followed.is_some() {
                            motion::scroll(ui.ctx())
                        } else {
                            ScrollAnimation::none()
                        };
                        ui.scroll_to_rect_animation(area, Some(Align::Center), animation);
                        self.followed = Some(index);
                        self.moved_by_user = None;
                    }
                }
                if !lyrics.provider.is_empty() {
                    let credit = format!("Lyrics from {}", lyrics.provider);
                    ui.label(RichText::new(credit).size(12.0).weak());
                }
                if lyrics.is_timed {
                    // The last lines get to the middle, too.
                    ui.add_space(page.height() / 2.0);
                }
            });
        if clicked.is_some() {
            self.moved_by_user = None;
        }
        clicked
    }
}

fn is_moved_by_user(ui: &Ui, page: Rect) -> bool {
    ui.rect_contains_pointer(page)
        && ui.input(|input| input.smooth_scroll_delta().y != 0.0 || input.pointer.any_down())
}

#[derive(Clone, Copy)]
struct Look {
    is_timed: bool,
    is_current: bool,
    strength: f32,
}

/// `distance` is in lines.
fn strength(distance: f32) -> f32 {
    let nearer = (distance as usize).min(FADED.len() - 1);
    let farther = (nearer + 1).min(FADED.len() - 1);
    lerp(FADED[nearer]..=FADED[farther], distance.fract())
}

/// Returns where it is, and whether it was clicked.
fn show_line(ui: &mut Ui, id: Id, line: &Line, look: Look) -> (Rect, bool) {
    let lit = ui.ctx().animate_bool_responsive(id, look.is_current);
    let width = ui.available_width() - 2.0 * MARGIN;
    let lay_out = |size: f32| {
        let (words, font) = (line.words.clone(), FontId::proportional(size));
        // Broken at the same words in both sizes.
        let width = width * size / SUNG_SIZE;
        ui.fonts_mut(|fonts| fonts.layout_delayed_color(words, font, width))
    };
    let is_idle = lit == 0.0;
    let galley = lay_out(if is_idle { LINE_SIZE } else { SUNG_SIZE });
    let height = if is_idle {
        galley.size().y * SUNG_SIZE / LINE_SIZE
    } else {
        galley.size().y
    };
    let size = vec2(ui.available_width(), height);
    let (_, area) = ui.allocate_space(size);
    if !ui.is_rect_visible(area) {
        return (area, false);
    }
    // Between both sizes the large words are drawn smaller, as letters in every
    // size on the way would fill the memory.
    let scale = if is_idle {
        1.0
    } else {
        lerp(LINE_SIZE / SUNG_SIZE..=1.0, lit)
    };
    let top = area.center().y - scale * galley.size().y / 2.0;
    let place = pos2(area.left() + MARGIN, top);
    if !look.is_timed {
        let color = ui.visuals().text_color();
        ui.painter().galley(place, galley, color);
        return (area, false);
    }
    let response = ui.interact(area, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &line.words));
    paint_focus(ui, &response);
    let idle = if response.hovered() {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().text_color().gamma_multiply(look.strength)
    };
    let color = idle.lerp_to_gamma(accent(ui), lit);
    let mut words = TextShape::new(Pos2::ZERO, galley, color);
    words.transform(TSTransform::new(place.to_vec2(), scale));
    ui.painter().add(words);
    let is_clicked = pressed(ui, &response);
    response.on_hover_cursor(CursorIcon::PointingHand);
    (area, is_clicked)
}
