//! Blocks on a grid. None overlap, and none hang below a gap.

use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};

pub const COLUMNS: usize = 12;
const WIDTHS: RangeInclusive<usize> = 3..=COLUMNS;
const HEIGHTS: RangeInclusive<usize> = 2..=12;
/// A new block goes into a gap of this many columns, and gets as wide as that.
const SMALLEST_GAP: usize = 4;

/// Measured in columns and rows.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Block {
    pub column: usize,
    pub row: usize,
    pub width: usize,
    pub height: usize,
    /// How high it is as a shelf, where it has no other place or size.
    pub shelf_height: usize,
}

impl Default for Block {
    fn default() -> Self {
        Self {
            column: 0,
            row: 0,
            width: COLUMNS / 2,
            height: 4,
            shelf_height: 4,
        }
    }
}

impl Block {
    /// As high up as there is room next to or below the others.
    pub fn among(others: &[Self], (width, height): (usize, usize)) -> Self {
        let bottoms: [usize; COLUMNS] = std::array::from_fn(|column| {
            let above = others.iter().filter(|other| other.covers(column));
            above.map(Self::bottom).max().unwrap_or(0)
        });
        let mut rows = bottoms.to_vec();
        rows.sort_unstable();
        let gap = |row: usize| {
            let starts = (0..COLUMNS).filter(|column| *column == 0 || bottoms[column - 1] > row);
            let mut gaps = starts.map(|column| {
                let free = bottoms[column..]
                    .iter()
                    .take_while(|bottom| **bottom <= row);
                (column, free.count())
            });
            gaps.find(|(_, room)| *room >= SMALLEST_GAP)
        };
        let found = rows.into_iter().find_map(|row| Some((row, gap(row)?)));
        let (row, (column, room)) = found.expect("below the last one the whole row is free");
        Self {
            column,
            row,
            width: if room >= width + SMALLEST_GAP {
                width
            } else {
                room
            },
            height,
            ..Self::default()
        }
    }

    fn covers(&self, column: usize) -> bool {
        (self.column..self.column + self.width).contains(&column)
    }

    pub fn bottom(&self) -> usize {
        self.row + self.height
    }

    fn is_in_line_with(&self, other: &Self) -> bool {
        self.column < other.column + other.width && other.column < self.column + self.width
    }

    fn on_the_grid(self) -> Self {
        let width = self.width.clamp(*WIDTHS.start(), *WIDTHS.end());
        Self {
            column: self.column.min(COLUMNS - width),
            row: self.row,
            width,
            height: self.height.clamp(*HEIGHTS.start(), *HEIGHTS.end()),
            shelf_height: self.shelf_height.clamp(*HEIGHTS.start(), *HEIGHTS.end()),
        }
    }
}

/// Moves every block up as far as it can go.
pub fn settle(blocks: &mut [Block]) {
    for block in blocks.iter_mut() {
        *block = block.on_the_grid();
    }
    let order = from_the_top(blocks, 0..blocks.len());
    stack(blocks, &order);
}

/// Puts one block at `wanted`, or as near below it as possible. It goes in front
/// of a block when it is above the middle of it. The others make room.
pub fn place(blocks: &mut [Block], held: usize, wanted: Block) {
    let wanted = wanted.on_the_grid();
    let others = (0..blocks.len()).filter(|index| *index != held);
    let mut order = from_the_top(blocks, others);
    // Where they are without it.
    stack(blocks, &order);
    let is_behind = |other: &usize| {
        let other = &blocks[*other];
        wanted.is_in_line_with(other) && 2 * other.row + other.height > 2 * wanted.row
    };
    let position = order.iter().position(is_behind).unwrap_or(order.len());
    order.insert(position, held);
    blocks[held] = wanted;
    stack(blocks, &order);
}

fn from_the_top(blocks: &[Block], which: impl Iterator<Item = usize>) -> Vec<usize> {
    let mut order: Vec<usize> = which.collect();
    order.sort_by_key(|index| (blocks[*index].row, blocks[*index].column));
    order
}

fn stack(blocks: &mut [Block], order: &[usize]) {
    for (done, index) in order.iter().enumerate() {
        let above = order[..done].iter().map(|other| blocks[*other]);
        let above = above.filter(|other| other.is_in_line_with(&blocks[*index]));
        blocks[*index].row = above.map(|other| other.bottom()).max().unwrap_or(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(column: usize, row: usize, width: usize, height: usize) -> Block {
        Block {
            column,
            row,
            width,
            height,
            ..Block::default()
        }
    }

    fn at(column: usize, row: usize) -> impl Fn(Block) -> Block {
        move |block| Block {
            column,
            row,
            ..block
        }
    }

    #[test]
    fn blocks_make_room_for_the_one_that_is_moved() {
        let blocks = [block(0, 0, 6, 4), block(6, 0, 6, 4), block(0, 4, 12, 4)];
        let moved = |held: usize, to: &dyn Fn(Block) -> Block| {
            let mut blocks = blocks;
            let wanted = to(blocks[held]);
            place(&mut blocks, held, wanted);
            blocks.map(|block| (block.column, block.row))
        };
        assert_eq!(moved(0, &at(0, 0)), [(0, 0), (6, 0), (0, 4)]);
        assert_eq!(moved(2, &at(0, 0)), [(0, 4), (6, 4), (0, 0)]);
        assert_eq!(moved(2, &at(0, 1)), [(0, 4), (6, 4), (0, 0)]);
        assert_eq!(moved(2, &at(0, 50)), [(0, 0), (6, 0), (0, 4)]);
        assert_eq!(moved(0, &at(6, 0)), [(6, 0), (6, 4), (0, 8)]);
        assert_eq!(moved(0, &at(6, 2)), [(6, 4), (6, 0), (0, 8)]);
        assert_eq!(moved(0, &at(99, 0)), [(6, 0), (6, 4), (0, 8)]);
    }

    #[test]
    fn blocks_make_room_for_the_one_that_grows() {
        let mut blocks = [block(0, 0, 6, 4), block(6, 0, 6, 4), block(0, 4, 6, 4)];
        place(&mut blocks, 0, block(0, 0, 8, 5));
        assert_eq!(
            blocks,
            [block(0, 0, 8, 5), block(6, 5, 6, 4), block(0, 5, 6, 4)]
        );
        place(&mut blocks, 0, block(0, 0, 1, 1));
        assert_eq!(blocks[0], block(0, 0, 3, 2), "it does not get smaller");
    }

    #[test]
    fn a_new_block_goes_into_the_first_gap_and_fills_it() {
        let (covers, rows) = ((7, 4), (5, 8));
        let mut blocks = Vec::new();
        for (size, expected) in [
            (covers, block(0, 0, 7, 4)),
            (rows, block(7, 0, 5, 8)),
            (covers, block(0, 4, 7, 4)),
            (covers, block(0, 8, 7, 4)),
            (covers, block(7, 8, 5, 4)),
        ] {
            let next = Block::among(&blocks, size);
            assert_eq!(next, expected);
            blocks.push(next);
        }
        let narrow = [block(0, 0, 10, 4)];
        assert_eq!(Block::among(&narrow, rows), block(0, 4, 5, 8));
    }

    #[test]
    fn blocks_never_overlap_or_hang() {
        let mut random = fastrand::Rng::with_seed(7);
        let mut any = move || {
            block(
                random.usize(0..20),
                random.usize(0..20),
                random.usize(0..20),
                random.usize(0..20),
            )
        };
        let mut blocks = [(); 9].map(|()| any());
        settle(&mut blocks);
        for step in 0..500 {
            place(&mut blocks, step % 9, any());
            for (index, one) in blocks.iter().enumerate() {
                assert!(one.column + one.width <= COLUMNS);
                let others = blocks.iter().enumerate().filter(|(i, _)| *i != index);
                let others: Vec<_> = others.map(|(_, other)| other).collect();
                let in_line = || others.iter().filter(|other| one.is_in_line_with(other));
                assert!(
                    in_line().all(|other| other.bottom() <= one.row || one.bottom() <= other.row)
                );
                let rests = in_line().any(|other| other.bottom() == one.row);
                assert!(one.row == 0 || rests, "{blocks:?}");
            }
        }
    }
}
