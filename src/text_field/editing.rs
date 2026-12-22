//! Edits: everything that changes the text, what ⌘Z takes back, and the clipboard.

use std::ops::Range;

use gpui::{App, ClipboardEntry, ClipboardItem, Context, Window};

use super::movement::{paragraph_at, paragraph_end, paragraph_start};
use super::{
    Backspace, Copy, Cut, Delete, DeleteToLineStart, DeleteToParagraphEnd, DeleteToParagraphStart,
    DeleteWordLeft, Newline, Paste, Redo, TextField, Undo,
};
use crate::pasteboard;
use crate::rich::{self, Kind, Paragraph, Rich, Span};

impl TextField {
    /// Every edit goes through here: undo bookkeeping, spelling state, notifications.
    pub(super) fn edit(
        &mut self,
        range: Range<usize>,
        new_text: &str,
        kind: EditKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Line breaks as they're kept, each one character, whatever wrote them.
        let mut new_text = new_text.replace("\r\n", "\n").replace('\r', "\n");
        if !self.newlines {
            new_text = new_text.replace('\n', " ");
        }
        if kind == EditKind::Other || self.last_edit != Some(kind) {
            self.push_undo();
        }
        self.last_edit = Some(kind);
        self.redo_stack.clear();
        // Typing goes on in the styles picked for it (⌘B, then a word).
        let typing_styles = self.typing_styles.take();

        if self.rich {
            let styles = typing_styles.clone();
            self.with_rich(|rich| {
                let styles = styles.unwrap_or_else(|| rich.typing_styles(range.start));
                rich.replace(range.clone(), &new_text, &styles);
                // A URL typed, ended by a space or a line break, is a link.
                if new_text.chars().next().is_some_and(char::is_whitespace) {
                    rich.link_url_before(range.start);
                }
            });
        } else {
            self.content.replace_range(range.clone(), &new_text);
        }
        let cursor = range.start + new_text.len();
        self.text_changed(cursor..cursor);
        self.typing_styles = typing_styles;
        self.typing_offset = (kind == EditKind::Typing
            && new_text.chars().last().is_some_and(char::is_alphanumeric))
        .then_some(cursor);
        self.edited(window, cx);
        if self.rich && kind == EditKind::Typing && new_text == " " {
            self.autoformat(cursor, window, cx);
        }
        self.follow_link_popup(window, cx);
    }

    /// `- ` (or `* `) at the start of a paragraph of text makes it a bulleted list's item, `1. `
    /// a numbered one's, `> ` a quote, as Notes and Pages do. ⌘Z puts the characters back.
    fn autoformat(&mut self, cursor: usize, window: &mut Window, cx: &mut Context<Self>) {
        let start = paragraph_start(&self.content, cursor);
        let line = paragraph_at(&self.content, cursor);
        let Some(paragraph) = self.paragraphs.get(line).cloned() else {
            return;
        };
        let kind = match &self.content[start..cursor] {
            "- " | "* " | "• " => Some(Kind::Item {
                depth: 0,
                numbered: false,
                continued: false,
            }),
            "> " => None,
            // Not another number: `24. ` starts a date as often as a list, which would be 1.
            "1. " => Some(Kind::Item {
                depth: 0,
                numbered: true,
                continued: false,
            }),
            _ => return,
        };
        if kind.is_some() && !paragraph.kind.is_text() {
            return;
        }
        self.edit(start..cursor, "", EditKind::Other, window, cx);
        if let Some(paragraph) = self.paragraphs.get_mut(line) {
            match kind {
                Some(kind) => paragraph.kind = kind,
                None => paragraph.quote = paragraph.quote.saturating_add(1),
            }
        }
        self.last_edit = None;
        cx.notify();
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            content: self.content.clone(),
            selection: self.selected_range.clone(),
            paragraphs: self.paragraphs.clone(),
            spans: self.spans.clone(),
        }
    }

    fn push_undo(&mut self) {
        self.undo_stack.push(self.snapshot());
        if self.undo_stack.len() > 500 {
            self.undo_stack.remove(0);
        }
    }

    /// What's next is an edit of its own to undo, whatever came before it.
    pub(super) fn start_undo_step(&mut self) {
        self.push_undo();
        self.redo_stack.clear();
        self.last_edit = None;
    }

    fn restore(&mut self, snapshot: Snapshot, window: &mut Window, cx: &mut Context<Self>) {
        self.content = snapshot.content;
        self.paragraphs = snapshot.paragraphs;
        self.spans = snapshot.spans;
        self.text_changed(snapshot.selection);
        self.last_edit = None;
        self.edited(window, cx);
        self.follow_link_popup(window, cx);
    }

    pub(super) fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(snapshot) = self.undo_stack.pop() {
            self.redo_stack.push(self.snapshot());
            self.restore(snapshot, window, cx);
        }
    }

    pub(super) fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(snapshot) = self.redo_stack.pop() {
            self.undo_stack.push(self.snapshot());
            self.restore(snapshot, window, cx);
        }
    }

    fn delete_selection_or(&mut self, target: usize, window: &mut Window, cx: &mut Context<Self>) {
        let range = if self.selected_range.is_empty() {
            let cursor = self.cursor_offset();
            cursor.min(target)..cursor.max(target)
        } else {
            self.selected_range.clone()
        };
        if range.is_empty() {
            return;
        }
        self.edit(range, "", EditKind::Deleting, window, cx);
    }

    pub(super) fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        // At the start of a list's item, a heading or a quote, ⌫ makes it text first.
        let cursor = self.cursor_offset();
        if self.rich
            && self.selected_range.is_empty()
            && paragraph_start(&self.content, cursor) == cursor
            && self.unformat_paragraph(cursor, window, cx)
        {
            return;
        }
        self.delete_selection_or(self.previous_boundary(cursor), window, cx)
    }

    pub(super) fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        self.delete_selection_or(self.next_boundary(self.cursor_offset()), window, cx)
    }

    pub(super) fn delete_word_left(
        &mut self,
        _: &DeleteWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.delete_selection_or(self.previous_word_start(self.cursor_offset()), window, cx)
    }

    pub(super) fn delete_to_line_start(
        &mut self,
        _: &DeleteToLineStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.delete_selection_or(self.row_boundary(false).0, window, cx)
    }

    pub(super) fn delete_to_paragraph_start(
        &mut self,
        _: &DeleteToParagraphStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cursor = self.cursor_offset();
        self.delete_selection_or(paragraph_start(&self.content, cursor), window, cx)
    }

    pub(super) fn delete_to_paragraph_end(
        &mut self,
        _: &DeleteToParagraphEnd,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cursor = self.cursor_offset();
        let mut end = paragraph_end(&self.content, cursor);
        // At the end of a paragraph, ⌃K joins it with the next one (as in Emacs and macOS).
        if end == cursor && self.content[cursor..].starts_with('\n') {
            end = cursor + 1;
        }
        self.delete_selection_or(end, window, cx)
    }

    pub(super) fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
        // Return on an empty item ends the list; in an empty quoted paragraph, the quote.
        let cursor = self.cursor_offset();
        if self.rich
            && self.selected_range.is_empty()
            && paragraph_start(&self.content, cursor) == cursor
            && paragraph_end(&self.content, cursor) == cursor
            && self.unformat_paragraph(cursor, window, cx)
        {
            return;
        }
        // Return finishes the word before it, as a space does (see `ends_word`).
        let finished = self
            .selected_range
            .is_empty()
            .then(|| self.word_finished_at(cursor))
            .flatten();
        self.edit(
            self.selected_range.clone(),
            "\n",
            EditKind::Other,
            window,
            cx,
        );
        if let Some(word) = finished {
            self.add_diacritics(word, window, cx);
        }
    }

    pub(super) fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        // Rich text from a browser or a message: through our subset of HTML, without its
        // decoration (images with no alt text, which would show as nothing but chips).
        if self.rich
            && let Some(html) = pasteboard::html()
        {
            let fragment = rich::from_html(&html).without_decoration();
            if fragment.has_text() {
                return self.paste_rich(&fragment, window, cx);
            }
        }
        if let Some(text) = clipboard_text(cx) {
            let start = self.selected_range.start;
            self.edit(
                self.selected_range.clone(),
                &text,
                EditKind::Other,
                window,
                cx,
            );
            // Its URLs are links.
            if self.rich {
                let end = self.cursor_offset();
                self.with_rich(|rich| rich.link_urls(start..end));
                cx.notify();
            }
        }
    }

    /// Puts `fragment` where the selection is, its formatting and its paragraphs' kinds too.
    fn paste_rich(&mut self, fragment: &Rich, window: &mut Window, cx: &mut Context<Self>) {
        let range = self.selected_range.clone();
        self.start_undo_step();
        self.with_rich(|rich| rich.replace_with(range.clone(), fragment, true));
        let cursor = range.start + fragment.text.len();
        self.text_changed(cursor..cursor);
        self.edited(window, cx);
        self.follow_link_popup(window, cx);
    }

    pub(super) fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        // Nothing selected in a message's text: ⌘C does what it does elsewhere (copies the
        // sender's address).
        if self.read_only && self.selected_range.is_empty() {
            cx.propagate();
            return;
        }
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.copy_html();
        }
    }

    /// What's copied as HTML too, beside its text, so it's pasted with its formatting.
    fn copy_html(&self) {
        if self.paragraphs.is_empty() {
            return;
        }
        let rich = self.rich_text().fragment(self.selected_range.clone());
        let formatted = !rich.spans.is_empty()
            || rich
                .paragraphs
                .iter()
                .any(|paragraph| *paragraph != Paragraph::default());
        if formatted {
            pasteboard::add_html(&rich.to_html());
        }
    }

    pub(super) fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.copy_html();
            self.edit(self.selected_range.clone(), "", EditKind::Other, window, cx)
        }
    }
}

/// The text on the clipboard. Not a file's path, which `ClipboardItem::text` gives where files
/// were copied: nobody pastes that, least of all into a message.
pub(super) fn clipboard_text(cx: &App) -> Option<String> {
    let item = cx.read_from_clipboard()?;
    let text: Vec<&str> = (item.entries().iter())
        .filter_map(|entry| match entry {
            ClipboardEntry::String(string) => Some(string.text().as_str()),
            _ => None,
        })
        .collect();
    (!text.is_empty()).then(|| text.concat())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum EditKind {
    Typing,
    Deleting,
    Other,
}

pub(super) struct Snapshot {
    pub(super) content: String,
    pub(super) selection: Range<usize>,
    /// Rich text's (`TextField::rich`): what it's styled with.
    pub(super) paragraphs: Vec<Paragraph>,
    pub(super) spans: Vec<Span>,
}
