//! ⌘S while writing, as in Self: the closest misspelled word behind the cursor, selected, with
//! its suggestions open under it. Pressed again, the one before, back through the fields and
//! round from the first to the last. While a spelling menu is open, Tab goes to the next one and
//! ⇧Tab to the one before. Picking a suggestion (1–9), learning the word (L) or ignoring it (I)
//! goes on to the next the way the last key went; with none left that way, the cursor goes back
//! to where it was before the first ⌘S, and the next ⌘S carries on from that word.
//!
//! The fields are a writer's, in their order (To, Cc, Bcc, Subject, the text): those not
//! spellchecked have no misspelled words.

use std::ops::Range;

use gpui::{App, Entity, Focusable, Window};

use crate::debug_log;
use crate::spelling::Spelling;
use crate::text_field::TextField;

/// Which way through the misspelled words.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Direction {
    /// Toward the start: ⌘S, and ⇧Tab in a spelling menu.
    Back,
    /// Toward the end: Tab in a spelling menu.
    Forward,
}

/// A word in one of the fields: the field's place, and the word's range in it.
type Word = (usize, Range<usize>);

/// A run of ⌘S presses (and Tab, ⇧Tab in their menus), from the first until the user does
/// something else.
struct Pass {
    /// Where the cursor was before the first press: a field and its selection. Dealing with
    /// the last misspelled word from the menu takes it back there.
    origin: Option<Word>,
    /// The word the pass is at, or its replacement once it's fixed. The next press goes on from
    /// here.
    at: Word,
    /// Which way fixing, learning or ignoring a word goes on: the way the last key went.
    direction: Direction,
    /// Every field's revision as the pass left them. Any other change ends the pass.
    revisions: Vec<usize>,
}

/// The walk through the misspelled words, kept between presses.
#[derive(Default)]
pub struct SpellingWalk {
    pass: Option<Pass>,
}

impl SpellingWalk {
    /// Whether the field with the keyboard has a spelling menu open, where Tab and ⇧Tab go from
    /// one misspelled word to the next.
    pub fn menu_open(fields: &[Entity<TextField>], window: &Window, cx: &App) -> bool {
        fields.iter().any(|field| {
            field.focus_handle(cx).is_focused(window)
                && field.read(cx).spelling_menu_word().is_some()
        })
    }

    /// Selects the misspelled word next to the one whose menu is open (or the one the pass is
    /// at, or the cursor) going `direction`, and opens its suggestions. Past the last one that
    /// way, it comes round to the other end.
    pub fn go(
        &mut self,
        fields: &[Entity<TextField>],
        direction: Direction,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focused = fields
            .iter()
            .position(|field| field.focus_handle(cx).is_focused(window));
        let revisions = revisions(fields, cx);
        let pass = self.pass.take().filter(|pass| pass.revisions == revisions);
        // A right-click menu's word, or the pass's.
        let menu_word =
            focused.and_then(|index| Some((index, fields[index].read(cx).spelling_menu_word()?)));
        let from = menu_word
            .or_else(|| pass.as_ref().map(|pass| pass.at.clone()))
            .or_else(|| {
                focused.map(|index| {
                    let cursor = fields[index].read(cx).selection().end;
                    (index, cursor..cursor)
                })
            });
        let origin = match pass {
            Some(pass) => pass.origin,
            None => focused.map(|index| (index, fields[index].read(cx).selection())),
        };
        let misspellings = misspellings(fields, cx);
        let next = from
            .and_then(|from| neighbor(&misspellings, &from, direction))
            .or_else(|| match direction {
                Direction::Back => misspellings.last().cloned(),
                Direction::Forward => misspellings.first().cloned(),
            });
        let Some(next) = next else {
            debug_log(format_args!("next misspelling: none"));
            let notice = if cx.has_global::<Spelling>() {
                "No misspelled words"
            } else {
                "The dictionaries are still loading"
            };
            let field = focused.unwrap_or(fields.len() - 1);
            fields[field].update(cx, |field, cx| field.show_notice(notice, cx));
            return;
        };
        self.open(fields, next, origin, direction, window, cx);
    }

    /// Selects a misspelled word and opens its suggestions, with the pass at it.
    fn open(
        &mut self,
        fields: &[Entity<TextField>],
        (index, range): Word,
        origin: Option<Word>,
        direction: Direction,
        window: &mut Window,
        cx: &mut App,
    ) {
        let field = &fields[index];
        debug_log(format_args!(
            "next misspelling: {}",
            &field.read(cx).text()[range.clone()]
        ));
        for (other, entity) in fields.iter().enumerate() {
            if other != index {
                entity.update(cx, |other, cx| other.close_menu(cx));
            }
        }
        window.focus(&field.focus_handle(cx), cx);
        field.update(cx, |field, cx| {
            field.open_spelling_menu(range.clone(), window, cx)
        });
        self.pass = Some(Pass {
            origin,
            at: (index, range),
            direction,
            revisions: revisions(fields, cx),
        });
    }

    /// A word the pass went to was fixed, learned or ignored from its menu: on to the next
    /// misspelled word the way the pass is going, if there's one. Otherwise the cursor goes back
    /// to where it was before the first ⌘S, and the pass stays at the word.
    pub fn resolved(
        &mut self,
        fields: &[Entity<TextField>],
        index: usize,
        range: &Range<usize>,
        new_len: usize,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(mut pass) = self.pass.take() else {
            return;
        };
        pass.at = (index, range.start..range.start + new_len);
        if let Some((origin_index, selection)) = &mut pass.origin
            && *origin_index == index
        {
            *selection = shift_offset(selection.start, range, new_len)
                ..shift_offset(selection.end, range, new_len);
        }
        if let Some(next) = neighbor(&misspellings(fields, cx), &pass.at, pass.direction) {
            self.open(fields, next, pass.origin, pass.direction, window, cx);
            return;
        }
        if let Some((origin_index, selection)) = &pass.origin {
            let field = fields[*origin_index].clone();
            window.focus(&field.focus_handle(cx), cx);
            let selection = selection.clone();
            field.update(cx, |field, cx| field.set_selection(selection, window, cx));
        }
        pass.revisions = revisions(fields, cx);
        self.pass = Some(pass);
    }
}

fn revisions(fields: &[Entity<TextField>], cx: &App) -> Vec<usize> {
    fields
        .iter()
        .map(|field| field.read(cx).revision())
        .collect()
}

/// Every misspelled word, field by field.
fn misspellings(fields: &[Entity<TextField>], cx: &App) -> Vec<Word> {
    fields
        .iter()
        .enumerate()
        .flat_map(|(index, field)| {
            field
                .read(cx)
                .misspellings(cx)
                .into_iter()
                .map(move |range| (index, range))
        })
        .collect()
}

/// The misspelled word before `from` (one it's in or right after counts as before), or after
/// it, across the fields.
fn neighbor(misspellings: &[Word], (field, range): &Word, direction: Direction) -> Option<Word> {
    match direction {
        Direction::Back => misspellings
            .iter()
            .rev()
            .find(|(index, word)| (*index, word.start) < (*field, range.start)),
        Direction::Forward => misspellings
            .iter()
            .find(|(index, word)| (*index, word.start) >= (*field, range.end)),
    }
    .cloned()
}

/// Where `offset` ends up after the text at `range` is replaced with `new_len` bytes. Inside the
/// old word (e.g. at its end, still typing it) means the end of the new one.
fn shift_offset(offset: usize, range: &Range<usize>, new_len: usize) -> usize {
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
        // "teh cat|" with "teh" (0..3) replaced by "the": the cursor after it stays put.
        assert_eq!(shift_offset(7, &(0..3), 3), 7);
        // A longer or shorter replacement before the cursor moves it along.
        assert_eq!(shift_offset(7, &(0..3), 5), 9);
        assert_eq!(shift_offset(8, &(4..8), 3), 7);
        // At the end of the word (still typing it): the end of the replacement.
        assert_eq!(shift_offset(6, &(4..6), 4), 8);
        // Inside it: also the end of the replacement.
        assert_eq!(shift_offset(5, &(4..8), 2), 6);
        // At its start or before it: unchanged.
        assert_eq!(shift_offset(4, &(4..8), 2), 4);
        assert_eq!(shift_offset(1, &(4..8), 2), 1);
    }

    #[test]
    fn neighbors_go_back_and_forward_through_the_fields() {
        // "Silvester na chatee" in the subject (2); "a wrod and anothr" in the text (3). The
        // addresses (0, 1) have none.
        let misspellings = [(2, 12..18), (3, 2..6), (3, 11..17)];
        let back = |from: Word| neighbor(&misspellings, &from, Direction::Back);
        let forward = |from: Word| neighbor(&misspellings, &from, Direction::Forward);
        // From the cursor at the end of the text: the closest word behind it.
        assert_eq!(back((3, 17..17)), Some((3, 11..17)));
        // In a word, or right after it, the word counts as behind the cursor.
        assert_eq!(back((3, 13..13)), Some((3, 11..17)));
        assert_eq!(back((3, 6..6)), Some((3, 2..6)));
        // Right before a word it doesn't.
        assert_eq!(back((3, 11..11)), Some((3, 2..6)));
        // From a word: the one before it, in the subject once the text has none.
        assert_eq!(back((3, 11..17)), Some((3, 2..6)));
        assert_eq!(back((3, 2..6)), Some((2, 12..18)));
        assert_eq!(back((2, 12..18)), None);
        // From the recipients, there's nothing before.
        assert_eq!(back((0, 5..5)), None);
        // Forward from a word: the one after it, from the subject into the text.
        assert_eq!(forward((0, 5..5)), Some((2, 12..18)));
        assert_eq!(forward((2, 12..18)), Some((3, 2..6)));
        assert_eq!(forward((3, 2..6)), Some((3, 11..17)));
        assert_eq!(forward((3, 11..17)), None);
    }
}
