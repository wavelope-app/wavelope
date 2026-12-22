//! ⌘S while writing, as in the Mac app (`src/spelling_walk.rs`): the misspelled word behind the
//! cursor, then the one before, back through the fields and round; what's between two presses is
//! kept here, and `Compose` does the selecting.

use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Direction {
    /// Toward the start: ⌘S, and ⇧Tab in a spelling menu.
    Back,
    /// Toward the end: Tab in a spelling menu.
    Forward,
}

/// A word in one of the fields: the field's place, and the word's range in it.
pub type Word = (usize, Range<usize>);

/// A run of ⌘S presses, from the first until something else is done.
#[derive(Clone, Debug)]
pub struct Pass {
    /// Where the cursor was before the first press: it goes back there with no word left.
    pub origin: Word,
    pub at: Word,
    /// Which way fixing, learning or ignoring a word goes on: the way the last key went.
    pub direction: Direction,
    /// The fields' revisions as the pass left them. Any other change ends the pass.
    pub revisions: [u64; 2],
}

/// The misspelled word before `from` (one it's in or right after counts as before), or after
/// it, across the fields.
pub fn neighbor(words: &[Word], (field, range): &Word, direction: Direction) -> Option<Word> {
    match direction {
        Direction::Back => {
            (words.iter().rev()).find(|(index, word)| (*index, word.start) < (*field, range.start))
        }
        Direction::Forward => {
            (words.iter()).find(|(index, word)| (*index, word.start) >= (*field, range.end))
        }
    }
    .cloned()
}

/// The next one that way, or round from the other end.
pub fn next(words: &[Word], from: &Word, direction: Direction) -> Option<Word> {
    neighbor(words, from, direction).or_else(|| match direction {
        Direction::Back => words.last().cloned(),
        Direction::Forward => words.first().cloned(),
    })
}

/// Where `offset` ends up after the text at `range` is replaced with `new_len` bytes. Inside the
/// old word means the end of the new one.
pub fn shift_offset(offset: usize, range: &Range<usize>, new_len: usize) -> usize {
    if offset >= range.end {
        offset - range.len() + new_len
    } else if offset > range.start {
        range.start + new_len
    } else {
        offset
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cursor_shifts_with_a_fixed_word() {
        assert_eq!(shift_offset(7, &(0..3), 5), 9);
        assert_eq!(shift_offset(5, &(4..8), 2), 6);
        assert_eq!(shift_offset(4, &(4..8), 2), 4);
    }

    #[test]
    fn neighbors_go_back_and_forward_through_the_fields() {
        let words = [(0, 12..18), (1, 2..6), (1, 11..17)];
        let back = |from: Word| neighbor(&words, &from, Direction::Back);
        assert_eq!(back((1, 17..17)), Some((1, 11..17)));
        assert_eq!(back((1, 13..13)), Some((1, 11..17)));
        assert_eq!(back((1, 11..11)), Some((1, 2..6)));
        assert_eq!(back((1, 2..6)), Some((0, 12..18)));
        assert_eq!(back((0, 12..18)), None);
        assert_eq!(
            next(&words, &(0, 12..18), Direction::Back),
            Some((1, 11..17))
        );
        assert_eq!(
            neighbor(&words, &(0, 12..18), Direction::Forward),
            Some((1, 2..6))
        );
    }
}
