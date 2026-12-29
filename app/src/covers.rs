//! The covers on screen, as textures. Old ones are dropped, so memory stays
//! level however far the user scrolls.

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use eframe::egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};

/// About 16 MB, or 40 large covers and a long list of small ones.
const MAX_PIXELS: usize = 4_000_000;

/// How the ids of the small and the large cover start, of an album, of a podcast
/// and of an artist. The rest of them is the same.
const SIZES: [(&str, &str); 3] = [
    ("ab67616d00004851", "ab67616d00001e02"),
    ("ab6765630000f68d", "ab67656300005f1f"),
    ("ab6761610000f178", "ab67616100005174"),
];

/// The id of the same cover, but large. Not every picture has one.
pub fn large_version(small: &str) -> Option<String> {
    SIZES.iter().find_map(|(start, large)| {
        let rest = small.strip_prefix(start)?;
        Some(format!("{large}{rest}"))
    })
}

/// Of the largest portrait of an artist.
pub fn small_portrait(largest: &str) -> Option<String> {
    let rest = largest.strip_prefix("ab6761610000e5eb")?;
    Some(format!("ab6761610000f178{rest}"))
}

/// The id of the blurred copy of a banner.
pub fn glow_of(banner: &str) -> String {
    format!("{banner} glow")
}

/// Whether a cover is still drawn, for the worker: a long list that is
/// scrolled through asks for thousands that are gone before their turn comes.
#[derive(Clone)]
pub struct Seen {
    /// The frame it was last drawn in.
    last: Arc<AtomicU64>,
    /// The one that is drawn now.
    frame: Arc<AtomicU64>,
}

impl Seen {
    /// False once a whole frame was drawn without it. No frames come while
    /// nothing changes, so what was last on screen stays seen.
    pub fn is_still_seen(&self) -> bool {
        let last = self.last.load(Ordering::Relaxed);
        last.saturating_add(1) >= self.frame.load(Ordering::Relaxed)
    }
}

struct Entry {
    /// `None` while it loads.
    texture: Option<TextureHandle>,
    /// Shared with the worker while it loads.
    last_used: Arc<AtomicU64>,
    /// When it could not be loaded, to ask again later.
    failed_at: Option<Instant>,
}

/// A cover that could not be loaded is asked for again after this long, as
/// the computer may have been offline for a moment.
const ASKED_AGAIN_AFTER: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Covers {
    entries: HashMap<String, Entry>,
    /// Also of covers that were dropped.
    colors: HashMap<String, Color32>,
    frame: Arc<AtomicU64>,
}

impl Covers {
    pub fn begin_frame(&mut self) {
        self.frame.fetch_add(1, Ordering::Relaxed);
    }

    fn frame(&self) -> u64 {
        self.frame.load(Ordering::Relaxed)
    }

    /// The cover, if it is here. Calls `request` the first time it is asked
    /// for, with what tells the worker if it is still drawn.
    pub fn get(&mut self, id: &str, request: impl FnOnce(&str, Seen)) -> Option<&TextureHandle> {
        let frame = self.frame();
        let failed_at = self.entries.get(id).map(|entry| entry.failed_at);
        let is_due = match failed_at {
            None => true,
            Some(None) => false,
            Some(Some(failed_at)) => failed_at.elapsed() >= ASKED_AGAIN_AFTER,
        };
        if is_due {
            let last_used = Arc::new(AtomicU64::new(frame));
            let seen = Seen {
                last: last_used.clone(),
                frame: self.frame.clone(),
            };
            request(id, seen);
            self.entries.insert(
                id.to_owned(),
                Entry {
                    texture: None,
                    last_used,
                    failed_at: None,
                },
            );
        }
        let entry = self.entries.get(id)?;
        entry.last_used.store(frame, Ordering::Relaxed);
        entry.texture.as_ref()
    }

    pub fn loaded(&mut self, context: &Context, id: String, image: ColorImage) {
        self.colors.insert(id.clone(), main_color(&image));
        let texture = context.load_texture(&id, image, TextureOptions::LINEAR);
        self.entries.insert(
            id,
            Entry {
                texture: Some(texture),
                last_used: Arc::new(AtomicU64::new(self.frame())),
                failed_at: None,
            },
        );
        self.drop_oldest();
    }

    /// It could not be loaded at `failed_at`. One that is here stays.
    pub fn failed(&mut self, id: &str, failed_at: Instant) {
        if let Some(entry) = self.entries.get_mut(id)
            && entry.texture.is_none()
        {
            entry.failed_at = Some(failed_at);
        }
    }

    /// The worker left it out, as it was no longer drawn when its turn came.
    /// It is asked for again as soon as it is drawn again. One that is here
    /// stays.
    pub fn skipped(&mut self, id: &str) {
        let is_missing = |entry: &Entry| entry.texture.is_none();
        if self.entries.get(id).is_some_and(is_missing) {
            self.entries.remove(id);
        }
    }

    /// The one that stands out in it, once it was here.
    pub fn color(&self, id: &str) -> Option<Color32> {
        self.colors.get(id).copied()
    }

    fn pixels(&self) -> usize {
        let textures = self
            .entries
            .values()
            .filter_map(|entry| entry.texture.as_ref());
        textures
            .map(|texture| texture.resolution().iter().product::<usize>())
            .sum()
    }

    fn drop_oldest(&mut self) {
        let frame = self.frame();
        let last_used = |entry: &Entry| entry.last_used.load(Ordering::Relaxed);
        while self.pixels() > MAX_PIXELS {
            let oldest = self
                .entries
                .iter()
                .filter(|(_, entry)| last_used(entry) < frame)
                .min_by_key(|(_, entry)| last_used(entry))
                .map(|(id, _)| id.clone());
            let Some(oldest) = oldest else {
                return;
            };
            self.entries.remove(&oldest);
        }
    }
}

/// The average, in which vivid pixels count for more than grey ones.
fn main_color(image: &ColorImage) -> Color32 {
    const STEP: usize = 7;
    let mut sums = [0.0; 3];
    let mut weights = 0.0;
    for pixel in image.pixels().iter().step_by(STEP) {
        let channels = [pixel.r(), pixel.g(), pixel.b()];
        let most = channels.into_iter().max().unwrap_or(0);
        let least = channels.into_iter().min().unwrap_or(0);
        let weight = 1.0 + f32::from(most - least);
        for (sum, channel) in sums.iter_mut().zip(channels) {
            *sum += weight * f32::from(channel);
        }
        weights += weight;
    }
    let [red, green, blue] = sums.map(|sum| (sum / f32::max(weights, 1.0)).round() as u8);
    Color32::from_rgb(red, green, blue)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cover_that_could_not_be_loaded_is_asked_for_again_later() {
        let mut covers = Covers::default();
        let mut asked = 0;
        let mut get = |covers: &mut Covers| {
            covers.get("a", |_, _| asked += 1);
            asked
        };
        assert_eq!(get(&mut covers), 1);
        assert_eq!(get(&mut covers), 1, "it is on its way");
        covers.failed("a", Instant::now());
        assert_eq!(get(&mut covers), 1, "not at once");
        let long_ago = Instant::now().checked_sub(ASKED_AGAIN_AFTER).unwrap();
        covers.failed("a", long_ago);
        assert_eq!(get(&mut covers), 2);
        assert_eq!(get(&mut covers), 2, "and is on its way again");
        covers.failed("never asked for", long_ago);
        assert_eq!(covers.entries.len(), 1);
    }

    /// In a frame of its own. What it is asked with is the last of `asked`.
    fn draw(covers: &mut Covers, asked: &mut Vec<Seen>, id: &str) -> bool {
        covers.begin_frame();
        covers.get(id, |_, seen| asked.push(seen)).is_some()
    }

    #[test]
    fn a_cover_that_was_scrolled_past_is_left_out_and_asked_for_again_when_it_is_back() {
        let context = Context::default();
        let mut covers = Covers::default();
        let mut asked = Vec::new();
        for odd in ["a", "", "blå 🎵", "https://i.scdn.co/image/x"] {
            assert!(!draw(&mut covers, &mut asked, odd));
        }
        let seen = asked[0].clone();
        assert!(!seen.is_still_seen(), "others were drawn since");
        assert!(asked[3].is_still_seen() && asked[2].is_still_seen());
        assert!(!draw(&mut covers, &mut asked, "a"));
        assert_eq!(asked.len(), 4, "it is still on its way");
        assert!(seen.is_still_seen(), "it is back before its turn came");
        covers.begin_frame();
        assert!(seen.is_still_seen(), "the frame is not over yet");
        covers.begin_frame();
        assert!(!seen.is_still_seen());

        covers.skipped("a");
        covers.skipped("never asked for");
        assert!(!draw(&mut covers, &mut asked, "a"));
        assert_eq!(asked.len(), 5, "at once, and not as one that failed");
        assert!(asked[4].is_still_seen() && !seen.is_still_seen());

        let image = ColorImage::filled([2, 2], Color32::RED);
        covers.loaded(&context, "a".into(), image);
        covers.skipped("a");
        assert!(draw(&mut covers, &mut asked, "a"), "one that is here stays");
        assert_eq!(asked.len(), 5);
    }

    #[test]
    fn a_cover_stays_seen_while_no_frame_comes() {
        let mut covers = Covers::default();
        let mut asked = Vec::new();
        covers.get("before the first frame", |_, seen| asked.push(seen));
        draw(&mut covers, &mut asked, "a");
        assert!(asked.iter().all(Seen::is_still_seen));
        covers.failed("a", Instant::now());
        assert!(asked[1].is_still_seen(), "a window that is not drawn");
    }

    #[test]
    fn covers_of_albums_and_podcasts_have_a_large_version() {
        let large = large_version("ab67616d00004851387a29c90de3b2398c29c34f");
        let expected = "ab67616d00001e02387a29c90de3b2398c29c34f";
        assert_eq!(large.as_deref(), Some(expected));
        let podcast = large_version("ab6765630000f68dc6608ed650ee535e0b550515");
        let expected_podcast = "ab67656300005f1fc6608ed650ee535e0b550515";
        assert_eq!(podcast.as_deref(), Some(expected_podcast));
        let portrait = large_version("ab6761610000f1780123456789abcdef01234567");
        let expected_portrait = "ab676161000051740123456789abcdef01234567";
        assert_eq!(portrait.as_deref(), Some(expected_portrait));
        for other in ["", expected, "https://i.scdn.co/image/x", "blå"] {
            assert_eq!(large_version(other), None);
        }
    }

    #[test]
    fn the_color_of_a_cover_is_a_vivid_one() {
        let context = Context::default();
        let mut covers = Covers::default();
        let mut pixels = vec![Color32::from_gray(128); 300];
        pixels.extend(vec![Color32::from_rgb(250, 0, 0); 100]);
        let image = ColorImage::new([20, 20], pixels);
        assert_eq!(covers.color("a"), None);
        covers.loaded(&context, "a".into(), image);
        let color = covers.color("a").unwrap();
        assert!(color.r() > 220 && color.g() < 30, "{color:?}");
    }

    #[test]
    fn a_cover_is_requested_once() {
        let mut covers = Covers::default();
        let mut requests = 0;
        for _ in 0..3 {
            covers.get("a", |_, _| requests += 1);
        }
        assert_eq!(requests, 1);
    }

    #[test]
    fn covers_scrolled_past_are_dropped() {
        let context = Context::default();
        let mut covers = Covers::default();
        let size = [1000, 1000];
        let room = MAX_PIXELS / (size[0] * size[1]);
        for index in 0..room + 3 {
            covers.begin_frame();
            let image = ColorImage::filled(size, Color32::RED);
            covers.loaded(&context, index.to_string(), image);
        }
        assert_eq!(covers.entries.len(), room);
        assert!(!covers.entries.contains_key("2"));
        assert!(covers.entries.contains_key("3"));
    }
}
