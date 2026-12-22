//! The cursor and the selection: where each key takes them, by characters, words, rows and
//! paragraphs.

use std::ops::Range;

use gpui::{Context, Pixels, Point, Window, point, px};
use unicode_segmentation::UnicodeSegmentation;

use super::layout::FieldLayout;
use super::{
    DocEnd, DocStart, Down, Left, LineEnd, LineStart, ParagraphEnd, ParagraphStart, Right,
    SelectAll, SelectDocEnd, SelectDocStart, SelectDown, SelectLeft, SelectLineEnd,
    SelectLineStart, SelectRight, SelectUp, SelectWordLeft, SelectWordRight, TextField,
    TextFieldEvent, Up, WordLeft, WordRight,
};
use crate::rich::Paragraph;

impl TextField {
    pub(super) fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    pub(super) fn move_to(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        self.selection_changed(window, cx);
    }

    /// Moves the cursor to a place found from a position on screen (see `cursor_upstream`).
    pub(super) fn move_to_place(
        &mut self,
        (offset, upstream): (usize, bool),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_to(offset, window, cx);
        self.cursor_upstream = upstream;
    }

    pub(super) fn select_to_place(
        &mut self,
        (offset, upstream): (usize, bool),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(offset, window, cx);
        self.cursor_upstream = upstream;
    }

    /// Where the cursor shows, relative to the text origin.
    pub(super) fn cursor_position(&self, layout: &FieldLayout) -> Point<Pixels> {
        layout.position(self.cursor_offset(), self.cursor_upstream)
    }

    pub(super) fn select_to(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        self.selection_changed(window, cx);
    }

    pub(super) fn selection_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cursor_upstream = false;
        self.last_edit = None;
        // A menu belongs to the word it opened on; moving away closes it.
        self.context_menu = None;
        self.revision += 1;
        if self.typing_offset != Some(self.cursor_offset()) || !self.selected_range.is_empty() {
            self.typing_offset = None;
        }
        self.typing_styles = None;
        self.autoscroll = true;
        self.restart_blink(window, cx);
        self.refresh_spelling(cx);
        window.notify_text_selection_changed(&self.focus_handle);
        self.follow_link_popup(window, cx);
        cx.notify();
    }

    pub(super) fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(index, _)| (index < offset).then_some(index))
            .unwrap_or(0)
    }

    pub(super) fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(index, _)| (index > offset).then_some(index))
            .unwrap_or(self.content.len())
    }

    pub(super) fn previous_word_start(&self, offset: usize) -> usize {
        self.content[..offset]
            .unicode_word_indices()
            .next_back()
            .map_or(0, |(index, _)| index)
    }

    fn next_word_end(&self, offset: usize) -> usize {
        self.content[offset..]
            .unicode_word_indices()
            .next()
            .map_or(self.content.len(), |(index, word)| {
                offset + index + word.len()
            })
    }

    pub(super) fn word_range_at(&self, offset: usize) -> Range<usize> {
        self.content
            .split_word_bound_indices()
            .map(|(start, segment)| start..start + segment.len())
            .find(|range| range.start <= offset && offset < range.end)
            .unwrap_or(offset..offset)
    }

    /// Start or end of the visual (wrapped) row the cursor is on.
    pub(super) fn row_boundary(&self, end: bool) -> (usize, bool) {
        let Some(layout) = &self.layout else {
            return (if end { self.content.len() } else { 0 }, false);
        };
        let position = self.cursor_position(layout);
        // Far left: before a heading's marker too, which hangs left of the text.
        let x = if end { px(1_000_000.) } else { px(-1_000_000.) };
        let row_height = layout.row_height_at(self.cursor_offset());
        layout.place_for_position(point(x, position.y + row_height / 2.))
    }

    /// Where ↑ (`rows` -1) or ↓ (1) goes: the row above or below, as close to the x the cursor
    /// started from as it gets.
    fn vertical_target(&mut self, rows: f32) -> (usize, bool) {
        let Some(layout) = &self.layout else {
            return (self.cursor_offset(), self.cursor_upstream);
        };
        let position = self.cursor_position(layout);
        // Just past the edge of the row: rows differ in height (headings are taller).
        let y = if rows < 0. {
            position.y - px(1.)
        } else {
            position.y + layout.row_height_at(self.cursor_offset()) + px(1.)
        };
        if y < px(0.) {
            (0, false)
        } else if y >= layout.total_height {
            (self.content.len(), false)
        } else {
            let x = *self.goal_x.get_or_insert(position.x);
            layout.place_for_position(point(x, y))
        }
    }

    pub(super) fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        let target = if self.selected_range.is_empty() {
            self.previous_boundary(self.cursor_offset())
        } else {
            self.selected_range.start
        };
        self.move_to(target, window, cx)
    }

    pub(super) fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        let target = if self.selected_range.is_empty() {
            self.next_boundary(self.selected_range.end)
        } else {
            self.selected_range.end
        };
        self.move_to(target, window, cx)
    }

    fn on_first_row(&self) -> bool {
        self.layout
            .as_ref()
            .is_none_or(|layout| self.cursor_position(layout).y < px(1.))
    }

    fn on_last_row(&self) -> bool {
        self.layout.as_ref().is_none_or(|layout| {
            self.cursor_position(layout).y + layout.row_height_at(self.cursor_offset())
                >= layout.total_height - px(1.)
        })
    }

    pub(super) fn up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) {
        if self.on_first_row() {
            cx.emit(TextFieldEvent::ExitUp);
        }
        let target = self.vertical_target(-1.);
        let goal = self.goal_x;
        self.move_to_place(target, window, cx);
        self.goal_x = goal;
    }

    pub(super) fn down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Self>) {
        if self.on_last_row() {
            cx.emit(TextFieldEvent::ExitDown);
        }
        let target = self.vertical_target(1.);
        let goal = self.goal_x;
        self.move_to_place(target, window, cx);
        self.goal_x = goal;
    }

    pub(super) fn select_left(
        &mut self,
        _: &SelectLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.goal_x = None;
        self.select_to(self.previous_boundary(self.cursor_offset()), window, cx);
    }

    pub(super) fn select_right(
        &mut self,
        _: &SelectRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.goal_x = None;
        self.select_to(self.next_boundary(self.cursor_offset()), window, cx);
    }

    pub(super) fn select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical_target(-1.);
        let goal = self.goal_x;
        self.select_to_place(target, window, cx);
        self.goal_x = goal;
    }

    pub(super) fn select_down(
        &mut self,
        _: &SelectDown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = self.vertical_target(1.);
        let goal = self.goal_x;
        self.select_to_place(target, window, cx);
        self.goal_x = goal;
    }

    pub(super) fn word_left(&mut self, _: &WordLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(self.previous_word_start(self.cursor_offset()), window, cx);
    }

    pub(super) fn word_right(
        &mut self,
        _: &WordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.goal_x = None;
        self.move_to(self.next_word_end(self.cursor_offset()), window, cx);
    }

    pub(super) fn select_word_left(
        &mut self,
        _: &SelectWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.goal_x = None;
        self.select_to(self.previous_word_start(self.cursor_offset()), window, cx);
    }

    pub(super) fn select_word_right(
        &mut self,
        _: &SelectWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.goal_x = None;
        self.select_to(self.next_word_end(self.cursor_offset()), window, cx);
    }

    pub(super) fn line_start(
        &mut self,
        _: &LineStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.goal_x = None;
        self.move_to_place(self.row_boundary(false), window, cx);
    }

    pub(super) fn line_end(&mut self, _: &LineEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to_place(self.row_boundary(true), window, cx);
    }

    pub(super) fn select_line_start(
        &mut self,
        _: &SelectLineStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.goal_x = None;
        self.select_to_place(self.row_boundary(false), window, cx);
    }

    pub(super) fn select_line_end(
        &mut self,
        _: &SelectLineEnd,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.goal_x = None;
        self.select_to_place(self.row_boundary(true), window, cx);
    }

    /// ⌃A: the start of the paragraph, or of the one before if already there.
    pub(super) fn paragraph_start(
        &mut self,
        _: &ParagraphStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.goal_x = None;
        self.move_to(
            previous_paragraph_start(&self.content, self.cursor_offset()),
            window,
            cx,
        );
    }

    /// ⌃E: the end of the paragraph, or of the one after if already there.
    pub(super) fn paragraph_end(
        &mut self,
        _: &ParagraphEnd,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.goal_x = None;
        self.move_to(
            next_paragraph_end(&self.content, self.cursor_offset()),
            window,
            cx,
        );
    }

    pub(super) fn doc_start(&mut self, _: &DocStart, window: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(0, window, cx);
    }

    pub(super) fn doc_end(&mut self, _: &DocEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(self.content.len(), window, cx);
    }

    pub(super) fn select_doc_start(
        &mut self,
        _: &SelectDocStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(0, window, cx);
    }

    pub(super) fn select_doc_end(
        &mut self,
        _: &SelectDocEnd,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(self.content.len(), window, cx);
    }

    pub(super) fn select_all(
        &mut self,
        _: &SelectAll,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_to(0, window, cx);
        self.select_to(self.content.len(), window, cx)
    }
}

/// Start of the paragraph (the text between line breaks) that `offset` is in.
pub(super) fn paragraph_start(text: &str, offset: usize) -> usize {
    text[..offset].rfind('\n').map_or(0, |index| index + 1)
}

/// End of the paragraph that `offset` is in, before its line break.
pub(super) fn paragraph_end(text: &str, offset: usize) -> usize {
    text[offset..]
        .find('\n')
        .map_or(text.len(), |index| offset + index)
}

/// Which paragraph `offset` is in, counted from 0.
pub(super) fn paragraph_at(text: &str, offset: usize) -> usize {
    text[..offset].matches('\n').count()
}

/// Makes `paragraphs` as many as `text` has lines: any that were missing are plain.
pub(super) fn one_for_each_line(paragraphs: &mut Vec<Paragraph>, text: &str) {
    paragraphs.resize(text.split('\n').count(), Paragraph::default());
}

/// Where ⌃A goes: the start of the paragraph, or of the previous one when already at a start.
fn previous_paragraph_start(text: &str, offset: usize) -> usize {
    match paragraph_start(text, offset) {
        start if start == offset && offset > 0 => paragraph_start(text, offset - 1),
        start => start,
    }
}

/// Where ⌃E goes: the end of the paragraph, or of the next one when already at an end.
fn next_paragraph_end(text: &str, offset: usize) -> usize {
    match paragraph_end(text, offset) {
        end if end == offset && offset < text.len() => paragraph_end(text, offset + 1),
        end => end,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_a_and_ctrl_e_go_on_to_the_next_paragraph() {
        let text = "one two\n\nthree\nfour";
        // Through "one two", the empty paragraph, "three" and "four".
        let ends: Vec<usize> = std::iter::successors(Some(2), |&offset| {
            let next = next_paragraph_end(text, offset);
            (next != offset).then_some(next)
        })
        .collect();
        assert_eq!(ends, [2, 7, 8, 14, 19]);
        let starts: Vec<usize> = std::iter::successors(Some(17), |&offset| {
            let next = previous_paragraph_start(text, offset);
            (next != offset).then_some(next)
        })
        .collect();
        assert_eq!(starts, [17, 15, 9, 8, 0]);
        assert_eq!(next_paragraph_end("", 0), 0);
        assert_eq!(previous_paragraph_start("", 0), 0);
        assert_eq!(paragraph_start("ab\nčd", 5), 3);
        assert_eq!(paragraph_end("ab\nčd", 3), 6);
    }
}
