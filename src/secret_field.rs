//! A field for a secret, an API token in Settings' Account: what's typed or pasted shows as dots,
//! and nothing copies or cuts it out. It's a line of its own, written at its end: typing and
//! pasting there (line breaks and other control characters left out), Backspace, ⌘A selecting
//! all of it (which what's typed or pasted then replaces, and Backspace clears), ⌘Z and ⇧⌘Z. Its
//! key context is the text field's (`TextField`), so its keys are the same and the mail
//! shortcuts don't work in it; what it doesn't take (Return, Tab, Escape) goes on to the page.
//!
//! `TextField` shapes its text where it's typed, every offset in it; dots in its place would
//! need a map from one to the other through all of that. This shows dots and nothing else.

use std::ops::Range;
use std::time::Duration;

use gpui::{
    App, Bounds, Context, CursorStyle, ElementInputHandler, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, MouseButton, Pixels, Point, SharedString, Task, UTF16Selection, Window,
    canvas, div, prelude::*, px,
};

use crate::text_field::{
    Backspace, Copy, Cut, Delete, DeleteToLineStart, DeleteToParagraphEnd, DeleteToParagraphStart,
    DeleteWordLeft, Left, LineEnd, LineStart, Paste, Redo, Right, SelectAll, Undo,
};
use crate::theme::{theme, ui_px};

/// What's shown for each character.
const DOT: char = '•';

pub enum SecretFieldEvent {
    /// What's in it changed, by the user.
    Changed,
}

pub struct SecretField {
    focus_handle: FocusHandle,
    content: String,
    placeholder: SharedString,
    /// ⌘A: all of it is selected, which what's typed next replaces.
    all_selected: bool,
    /// Text being composed at its end (a dead key's accent), until it's done.
    marked: Option<Range<usize>>,
    undo: Vec<String>,
    redo: Vec<String>,
    cursor_visible: bool,
    blink_epoch: usize,
    _blink: Option<Task<()>>,
}

impl EventEmitter<SecretFieldEvent> for SecretField {}

impl SecretField {
    pub fn new(
        placeholder: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        cx.on_focus(&focus_handle, window, |this, window, cx| {
            this.restart_blink(window, cx)
        })
        .detach();
        Self {
            focus_handle,
            content: String::new(),
            placeholder: placeholder.into(),
            all_selected: false,
            marked: None,
            undo: Vec::new(),
            redo: Vec::new(),
            cursor_visible: true,
            blink_epoch: 0,
            _blink: None,
        }
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    /// Empties it, for good (not an edit to undo).
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.content.clear();
        self.all_selected = false;
        self.marked = None;
        self.undo.clear();
        self.redo.clear();
        cx.notify();
    }

    pub fn set_placeholder(
        &mut self,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    /// What typing replaces: all of it once it's selected, text being composed, or nothing at
    /// its end.
    fn selection(&self) -> Range<usize> {
        if self.all_selected {
            0..self.content.len()
        } else {
            self.marked
                .clone()
                .unwrap_or(self.content.len()..self.content.len())
        }
    }

    /// Replaces `range` with `text`, its control characters left out: a step to undo.
    fn edit(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        if range.is_empty() && text.is_empty() {
            return;
        }
        self.undo.push(self.content.clone());
        self.redo.clear();
        self.content.replace_range(range, &text);
        self.all_selected = false;
        self.marked = None;
        self.changed(cx);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.cursor_visible = true;
        cx.emit(SecretFieldEvent::Changed);
        cx.notify();
    }

    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<Self>) {
        let range = self.selection();
        if !range.is_empty() {
            return self.edit(range, "", cx);
        }
        if let Some((last, _)) = self.content.char_indices().next_back() {
            self.edit(last..self.content.len(), "", cx);
        }
    }

    /// Forward, there's nothing at the end; selected, it all goes.
    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        if self.all_selected {
            self.edit(self.selection(), "", cx);
        }
    }

    /// ⌥⌫, ⌘⌫, ⌃U: a secret has no words or lines to see; all of it goes.
    fn delete_all(&mut self, cx: &mut Context<Self>) {
        self.edit(0..self.content.len(), "", cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.all_selected = !self.content.is_empty();
        cx.notify();
    }

    /// ←, →, ⌘← and ⌘→: the selection goes, the cursor stays at the end.
    fn deselect(&mut self, cx: &mut Context<Self>) {
        self.all_selected = false;
        cx.notify();
    }

    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        // A token copied from a web page often brings a space or a line break with it.
        self.edit(self.selection(), text.trim(), cx);
    }

    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(before) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.content, before));
            self.all_selected = false;
            self.marked = None;
            self.changed(cx);
        }
    }

    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(after) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.content, after));
            self.all_selected = false;
            self.marked = None;
            self.changed(cx);
        }
    }

    fn restart_blink(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cursor_visible = true;
        self.blink_epoch += 1;
        let epoch = self.blink_epoch;
        self._blink = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(530))
                    .await;
                let blinking = this
                    .update_in(cx, |this, window, cx| {
                        if this.blink_epoch != epoch || !this.focus_handle.is_focused(window) {
                            this.cursor_visible = true;
                            return false;
                        }
                        this.cursor_visible = !this.cursor_visible;
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !blinking {
                    break;
                }
            }
        }));
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf16 = 0;
        for (index, c) in self.content.char_indices() {
            if utf16 >= offset {
                return index;
            }
            utf16 += c.len_utf16();
        }
        self.content.len()
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        self.content[..offset.min(self.content.len())]
            .encode_utf16()
            .count()
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range.start)..self.offset_from_utf16(range.end)
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }
}

impl EntityInputHandler for SecretField {
    /// Dots, never the secret: macOS asks for text around the cursor (to compose, to speak it).
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        let range = self.range_to_utf16(&range);
        let dots = DOT.to_string().repeat(range.len());
        actual_range.replace(range);
        Some(dots)
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selection()),
            reversed: false,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.range_from_utf16(&range_utf16);
        self.all_selected = !self.content.is_empty() && range == (0..self.content.len());
        cx.notify();
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .map(|range| self.range_from_utf16(&range))
            .unwrap_or_else(|| self.selection());
        self.edit(range, text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        _new_selected_range_utf16: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .map(|range| self.range_from_utf16(&range))
            .unwrap_or_else(|| self.selection());
        let start = range.start;
        self.edit(range, text, cx);
        if !text.is_empty() {
            self.marked = Some(start..self.content.len());
        }
    }

    /// The field's end, where it's written: where a composing window goes.
    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(element_bounds)
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.offset_to_utf16(self.content.len()))
    }
}

impl Focusable for SecretField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SecretField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let focused = self.focus_handle.is_focused(window);
        let dots: String = std::iter::repeat_n(DOT, self.content.chars().count()).collect();
        let shows_caret = focused && self.cursor_visible && !self.all_selected;
        let caret =
            || shows_caret.then(|| div().flex_none().w(px(2.)).h(ui_px(18.)).bg(theme.accent));
        let field = cx.entity();
        let focus_handle = self.focus_handle.clone();
        div()
            .id("secret-field")
            .key_context("TextField")
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(|this, _: &DeleteWordLeft, _, cx| this.delete_all(cx)))
            .on_action(cx.listener(|this, _: &DeleteToLineStart, _, cx| this.delete_all(cx)))
            .on_action(cx.listener(|this, _: &DeleteToParagraphStart, _, cx| this.delete_all(cx)))
            // Nothing after the end.
            .on_action(cx.listener(|_, _: &DeleteToParagraphEnd, _, _| {}))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(|this, _: &Left, _, cx| this.deselect(cx)))
            .on_action(cx.listener(|this, _: &Right, _, cx| this.deselect(cx)))
            .on_action(cx.listener(|this, _: &LineStart, _, cx| this.deselect(cx)))
            .on_action(cx.listener(|this, _: &LineEnd, _, cx| this.deselect(cx)))
            .on_action(cx.listener(Self::paste))
            // Taken, and nothing done: a secret isn't copied (and ⌘X isn't Spam here).
            .on_action(cx.listener(|_, _: &Copy, _, _| {}))
            .on_action(cx.listener(|_, _: &Cut, _, _| {}))
            // Its own: ⌘Z here never undoes what was done to mail.
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus_handle, cx);
                    this.all_selected = false;
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .relative()
            .w_full()
            .h(ui_px(20.))
            .flex()
            .items_center()
            .overflow_hidden()
            .text_size(ui_px(14.))
            .line_height(ui_px(20.))
            .when(self.content.is_empty(), |this| {
                this.children(caret()).child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(theme.placeholder)
                        .child(self.placeholder.clone()),
                )
            })
            .when(!self.content.is_empty(), |this| {
                this.child(
                    // A long one shows its end, where it's written.
                    div()
                        .min_w_0()
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis_start()
                        .when(self.all_selected && focused, |this| {
                            this.bg(theme.selection)
                        })
                        .child(dots),
                )
                .children(caret())
            })
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, cx| {
                        window.handle_input(
                            &focus_handle,
                            ElementInputHandler::new(bounds, field.clone()),
                            cx,
                        );
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
    }
}
