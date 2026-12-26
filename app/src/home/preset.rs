//! Whole pages to start from.

use super::{Block, Home, Item, Kind};

/// Enough to look through. More can be added by hand.
const MOST_OF_LIBRARY: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Preset {
    Mix,
    Recent,
    Library,
}

enum Part {
    Recent(Kind),
    /// What the user has saved.
    Own(Kind),
}

impl Preset {
    pub const ALL: [Self; 3] = [Self::Mix, Self::Recent, Self::Library];

    pub fn name(self) -> &'static str {
        match self {
            Self::Mix => "Mix",
            Self::Recent => "Recent",
            Self::Library => "Library",
        }
    }

    /// With the column, row, width and height of each.
    fn parts(self) -> Vec<(Part, [usize; 4])> {
        match self {
            Self::Mix => vec![
                (Part::Recent(Kind::Songs), [0, 0, 5, 8]),
                (Part::Own(Kind::Playlists), [5, 0, 7, 4]),
                (Part::Own(Kind::Albums), [5, 4, 7, 4]),
            ],
            Self::Recent => vec![
                (Part::Recent(Kind::Songs), [0, 0, 5, 8]),
                (Part::Recent(Kind::Albums), [5, 0, 7, 4]),
                (Part::Recent(Kind::Artists), [5, 4, 7, 4]),
                (Part::Recent(Kind::Playlists), [0, 8, 12, 4]),
            ],
            Self::Library => vec![
                (Part::Own(Kind::Playlists), [0, 0, 12, 4]),
                (Part::Own(Kind::Albums), [0, 4, 7, 4]),
                (Part::Own(Kind::Podcasts), [7, 4, 5, 4]),
            ],
        }
    }

    /// Puts its modules on an empty page.
    pub fn fill(self, home: &mut Home, own: impl Fn(Kind) -> Vec<Item>) {
        for (part, [column, row, width, height]) in self.parts() {
            let id = match part {
                Part::Recent(kind) => {
                    let id = home.create(Kind::Recents);
                    if let Some(module) = home.module_mut(id) {
                        module.show_recent(kind);
                    }
                    id
                }
                Part::Own(kind) => {
                    let id = home.create(kind);
                    let items = own(kind).into_iter().take(MOST_OF_LIBRARY);
                    home.add(id, items.collect());
                    id
                }
            };
            if let Some(module) = home.module_mut(id) {
                module.block = Block {
                    column,
                    row,
                    width,
                    height,
                    ..Block::default()
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{home::settle, model::Playlist};

    #[test]
    fn presets_lie_on_the_grid_as_they_are_drawn() {
        for preset in Preset::ALL {
            let mut home = Home::default();
            preset.fill(&mut home, |_| Vec::new());
            let blocks = home.blocks();
            home.arrange(settle);
            assert_eq!(home.blocks(), blocks, "{preset:?}");
            let area: usize = blocks.iter().map(|block| block.width * block.height).sum();
            let bottom = blocks.iter().map(Block::bottom).max().unwrap();
            assert_eq!(area, 12 * bottom, "{preset:?} has a hole or an overlap");
        }
    }

    #[test]
    fn a_library_of_any_size_fills_a_preset() {
        let own = |count: usize| {
            move |kind: Kind| -> Vec<Item> {
                let playlist = |number: usize| Playlist {
                    uri: format!("spotify:playlist:{number}"),
                    ..Playlist::default()
                };
                let numbers = (0..count).filter(|_| kind == Kind::Playlists);
                numbers
                    .map(|number| Item::from(&playlist(number)))
                    .collect()
            }
        };
        for (count, expected) in [(0, 0), (3, 3), (5000, MOST_OF_LIBRARY)] {
            let mut home = Home::default();
            Preset::Library.fill(&mut home, own(count));
            assert_eq!(home.modules[0].items.len(), expected);
        }
    }
}
