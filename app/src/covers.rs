//! The covers on screen, as textures. Old ones are dropped, so memory stays
//! level however far the user scrolls.

use std::collections::HashMap;

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};

/// About 16 MB, or 40 large covers and a long list of small ones.
const MAX_PIXELS: usize = 4_000_000;

/// How the ids of the 64-pixel and the 300-pixel cover of an album start. The
/// rest of them is the same.
const SMALL: &str = "ab67616d00004851";
const LARGE: &str = "ab67616d00001e02";

/// The id of the same cover, but large. Not every picture has one.
pub fn large_version(small: &str) -> Option<String> {
    let rest = small.strip_prefix(SMALL)?;
    Some(format!("{LARGE}{rest}"))
}

/// The id of the blurred copy of a banner.
pub fn glow_of(banner: &str) -> String {
    format!("{banner} glow")
}

struct Entry {
    /// `None` while it loads.
    texture: Option<TextureHandle>,
    last_used: u64,
}

#[derive(Default)]
pub struct Covers {
    entries: HashMap<String, Entry>,
    frame: u64,
}

impl Covers {
    pub fn begin_frame(&mut self) {
        self.frame += 1;
    }

    /// The cover, if it is here. Calls `request` the first time it is asked for.
    pub fn get(&mut self, id: &str, request: impl FnOnce(&str)) -> Option<&TextureHandle> {
        if !self.entries.contains_key(id) {
            request(id);
            self.entries.insert(
                id.to_owned(),
                Entry {
                    texture: None,
                    last_used: self.frame,
                },
            );
        }
        let entry = self.entries.get_mut(id)?;
        entry.last_used = self.frame;
        entry.texture.as_ref()
    }

    pub fn loaded(&mut self, context: &Context, id: String, image: ColorImage) {
        let texture = context.load_texture(&id, image, TextureOptions::LINEAR);
        self.entries.insert(
            id,
            Entry {
                texture: Some(texture),
                last_used: self.frame,
            },
        );
        self.drop_oldest();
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
        while self.pixels() > MAX_PIXELS {
            let oldest = self
                .entries
                .iter()
                .filter(|(_, entry)| entry.last_used < self.frame)
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(id, _)| id.clone());
            let Some(oldest) = oldest else {
                return;
            };
            self.entries.remove(&oldest);
        }
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::Color32;

    use super::*;

    #[test]
    fn only_the_cover_of_an_album_has_a_large_version() {
        let large = large_version("ab67616d00004851387a29c90de3b2398c29c34f");
        let expected = "ab67616d00001e02387a29c90de3b2398c29c34f";
        assert_eq!(large.as_deref(), Some(expected));
        for other in ["", expected, "https://i.scdn.co/image/x", "blå"] {
            assert_eq!(large_version(other), None);
        }
    }

    #[test]
    fn a_cover_is_requested_once() {
        let mut covers = Covers::default();
        let mut requests = 0;
        for _ in 0..3 {
            covers.get("a", |_| requests += 1);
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
