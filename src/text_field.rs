//! A text field for gpui: single-line, soft-wrapping, or multi-line, with selection, IME,
//! undo, and spellchecking with wavy underlines plus a right-click menu of suggestions.
//!
//! gpui ships no text input widget (Zed's editor is its own large crate), so this grows the
//! `input.rs` example from gpui's repository into something usable for writing. It started
//! as the compose window's field in hey-client.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, Bounds, Context, CursorStyle, EventEmitter, FocusHandle, Focusable, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollEvent, ScrollHandle,
    SharedString, Task, Window, actions, div, point, prelude::*, px,
};

use crate::images::{self, ImageRequest};
use crate::rich::{self, Paragraph, Rich, Span};
use crate::spelling::{Language, Spelling};

mod editing;
mod element;
mod formatting;
mod input;
mod keys;
mod layout;
mod links;
mod menu;
mod movement;
mod pictures;
mod words;

use editing::{EditKind, Snapshot};
use element::TextFieldElement;
use layout::FieldLayout;
use links::{LinkPopup, LinkTip};
use menu::ContextMenu;
use pictures::PictureState;
use words::SpellKey;

pub use formatting::{Format, Formats};
#[cfg(feature = "ui-tests")]
pub use input::ComposeText;
pub use keys::bind_keys;
#[cfg(feature = "ui-tests")]
pub use links::LINK_TIP_AFTER;
pub use menu::ImageChoice;

actions!(
    text_field,
    [
        Backspace,
        Delete,
        DeleteWordLeft,
        DeleteToLineStart,
        DeleteToParagraphStart,
        DeleteToParagraphEnd,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        LineStart,
        LineEnd,
        SelectLineStart,
        SelectLineEnd,
        ParagraphStart,
        ParagraphEnd,
        DocStart,
        DocEnd,
        SelectDocStart,
        SelectDocEnd,
        SelectAll,
        Newline,
        Copy,
        Cut,
        Paste,
        Undo,
        Redo,
        DismissMenu,
        ToggleBold,
        ToggleItalic,
        ToggleCode,
        ToggleStrikethrough,
        ToggleLink,
        Indent,
        Outdent,
    ]
);

pub enum TextFieldEvent {
    /// The user changed the text (not emitted for `set_text`).
    Changed,
    /// Up was pressed on the first row: the field above may take focus.
    ExitUp,
    /// Down was pressed on the last row: the field below may take focus.
    ExitDown,
    /// The word a ⌘S menu opened on was dealt with from the menu: replaced, learned or
    /// ignored. `range` is where it was; it now holds `new_len` bytes.
    SpellingResolved { range: Range<usize>, new_len: usize },
    /// A link (or an image) in read-only rich text was clicked: its URL.
    OpenLink(String),
    /// An image drawn in read-only rich text was double-clicked: its source.
    OpenPicture(String),
    /// An image of read-only rich text couldn't be decoded (it's a chip): its source.
    PictureFailed(String),
    /// An item picked in the menu a right-click on an image drawn in read-only rich text opens:
    /// the image's source, what it's loaded from, the item, and how big it is if it's square
    /// (its longer side, in pixels: `ImageChoice::IgnoreSize`).
    ImageChosen {
        source: String,
        request: ImageRequest,
        choice: ImageChoice,
        square: Option<u32>,
    },
}

pub struct TextField {
    focus_handle: FocusHandle,
    content: String,
    placeholder: SharedString,
    /// Soft-wrap to the field's width and grow with the text.
    wrap: bool,
    /// Enter inserts a line break (otherwise it bubbles up as `Newline`).
    newlines: bool,
    spellcheck: bool,
    /// Sits on the toolbar's green: caret, selection and placeholder in the toolbar's colors.
    on_toolbar: bool,
    /// Text to select and copy, not to edit (see `read_only`).
    read_only: bool,
    /// Read-only: parts shown in the secondary text color (a note about a message).
    muted: Vec<Range<usize>>,
    /// Read-only: parts shown fainter still, in the signature's color (a message's signature:
    /// `set_faint`).
    faint: Vec<Range<usize>>,
    /// Rich text: each line's kind and how many quotes it's in (`rich::Paragraph`), and the
    /// spans over the text (bold, a link…). None: plain text.
    paragraphs: Vec<Paragraph>,
    spans: Vec<Span>,
    /// Written as rich text (`rich`): edits keep `paragraphs` and `spans` in step, and the
    /// formatting keys work.
    rich: bool,
    /// ⌘B and the rest with nothing selected: what's typed next is styled so (until the cursor
    /// moves). None: as the text before the cursor is (`Rich::typing_styles`).
    typing_styles: Option<Vec<rich::Style>>,
    /// Read-only: a link pressed, where (a click on it opens it, a drag selects).
    link_press: Option<usize>,
    /// Read-only: the mouse is over a link.
    over_link: bool,
    /// Read-only: the URL of the link the mouse is on, in a little popup under it (`LinkTip`).
    link_tip: Option<LinkTip>,
    /// Rich text: the link being made or changed (`LinkPopup`).
    link_popup: Option<LinkPopup>,
    /// Read-only: each row in the middle of the field (a heading), wrapped or not.
    centered: bool,
    /// Read-only rich text's images that load here (an approved sender's mail), by source: what
    /// to load (`set_pictures`). The others are chips.
    pictures: HashMap<String, ImageRequest>,
    /// Where loading each of them has got to, as of the last render.
    picture_states: HashMap<String, PictureState>,
    /// The images drawn so far, by source: each is logged the first time (`drew image …`).
    drawn: HashSet<String>,
    /// The tiny ones not drawn (`pictures::is_tiny`), and the small squares
    /// (`pictures::is_small_square`), logged once too (`skipped image …`).
    skipped: HashSet<String>,
    /// Up to how big square images aren't drawn (`set_small_squares`): 0 for none.
    small_squares: u32,
    /// Those that couldn't be decoded, each said once (`TextFieldEvent::PictureFailed`).
    failed: HashSet<String>,
    language: Language,

    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    is_selecting: bool,
    /// x to aim for when moving up/down through lines of different length.
    goal_x: Option<Pixels>,
    /// The cursor is where a row wraps, and shows at the end of the row above rather than at
    /// the start of its own: it got there from that row (⌘→, or a click or ↑/↓ past its end).
    cursor_upstream: bool,

    layout: Option<FieldLayout>,
    scroll_x: Pixels,
    /// The scroll container around a wrapping field, so it can keep the cursor visible.
    scroll_handle: Option<ScrollHandle>,
    autoscroll: bool,
    /// How much of the scroll container's bottom something covers (compose's band, stuck
    /// there): the cursor's kept above it.
    bottom_room: Pixels,
    /// Room left between its lines, above a line (its index; past the last, at the end): for
    /// what's drawn there (`set_gap`).
    gap: Option<(usize, Pixels)>,
    /// Where the gap's top left corner was drawn, in the window, this frame: set as the field is
    /// laid out, before what's drawn after it, which goes there (`gap_at`).
    gap_at: Rc<Cell<Option<Point<Pixels>>>>,

    content_version: usize,
    misspelled: Vec<Range<usize>>,
    /// Words found in it (a thread's find, `find.rs`), marked behind the text; the one gone to
    /// (`found_current`, an index into them) more strongly, its text darker.
    found: Vec<Range<usize>>,
    found_current: Option<usize>,
    /// The text `layout` was laid out for (its `content_version`).
    laid_out: usize,
    spell_key: Option<SpellKey>,
    /// The words looked up for it, and whether each is right: an edit looks up only its own.
    checked_words: HashMap<String, bool>,
    /// Where the user is typing. The word ending here isn't flagged until they move on,
    /// like native spellchecking, so half-typed words don't flash red.
    typing_offset: Option<usize>,
    context_menu: Option<ContextMenu>,
    /// Goes up whenever the text or the selection changes, so the editor can tell when the
    /// user has done something since its last ⌘S.
    revision: usize,

    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
    last_edit: Option<EditKind>,

    cursor_visible: bool,
    blink_epoch: usize,
    _blink_task: Option<Task<()>>,
}

impl TextField {
    pub fn new(
        placeholder: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe_global::<Spelling>(|_, cx| cx.notify()).detach();
        let focus_handle = cx.focus_handle();
        cx.on_focus(&focus_handle, window, |this, window, cx| {
            this.restart_blink(window, cx)
        })
        .detach();
        // Leaving the field (Tab to the next one, say) finishes the word being typed: it's
        // checked now, as it would be after a space.
        cx.on_blur(&focus_handle, window, |this, window, cx| {
            // A link popup goes with the keyboard, but into its field.
            let to_popup = (this.link_popup.as_ref())
                .is_some_and(|popup| popup.input.focus_handle(cx).is_focused(window));
            if !to_popup {
                this.close_link_popup(window, cx);
            }
            if this.typing_offset.take().is_some() {
                this.refresh_spelling(cx);
                cx.notify();
            }
            if this.spellcheck {
                crate::debug_log(format_args!(
                    "left a spellchecked field: {} misspelled",
                    this.misspelled.len()
                ));
            }
        })
        .detach();
        Self::blank(focus_handle, placeholder.into())
    }

    /// Text to select and copy, not to edit: a message's subject, addresses and body. Drag,
    /// double-click (a word) and triple-click (a paragraph) select; ⌘C copies, or passes on
    /// with nothing selected. Its key context is `SelectableText`, not `TextField`, so the
    /// one-letter shortcuts still work while it has the keyboard, and the keys of a text field
    /// (arrows, typing) go past it.
    ///
    /// It wraps, and is as wide as its longest line, up to the room it has. Blank lines take
    /// half a line: the space between paragraphs.
    pub fn read_only(text: &str, cx: &mut Context<Self>) -> Self {
        cx.on_release(|field, cx| images::release(field.pictures.values(), cx))
            .detach();
        let mut this = Self::blank(cx.focus_handle(), SharedString::default());
        this.read_only = true;
        this.wrap = true;
        this.content = text.to_owned();
        this
    }

    /// Shows new text in a read-only field (see `read_only`). The selection stays if the text
    /// is the same.
    pub fn set_read_only_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.set_rich_text(&Rich::plain(text), Vec::new(), cx);
        self.paragraphs.clear();
    }

    /// Shows rich text in a read-only field, with the parts to mute (a note): its headings,
    /// list items, quotes (muted, with a bar), links (a click opens one: `OpenLink`; a
    /// right-click's menu copies its URL), bold and the rest. The selection stays if the text is
    /// the same.
    pub fn set_rich_text(&mut self, rich: &Rich, muted: Vec<Range<usize>>, cx: &mut Context<Self>) {
        if self.content != rich.text {
            self.content = rich.text.clone();
            self.close_read_only_menu(cx);
            self.text_changed(0..0);
            self.found.clear();
            self.found_current = None;
        }
        self.paragraphs = rich.paragraphs.clone();
        self.spans = rich.spans.clone();
        self.muted = muted;
        self.faint.clear();
        cx.notify();
    }

    /// The parts of its rich text (as `set_rich_text` last gave it) to show in the signature's
    /// color (`Theme::signature`), fainter than what's muted, quotes in them too; links stay
    /// links.
    pub fn set_faint(&mut self, faint: Vec<Range<usize>>, cx: &mut Context<Self>) {
        if self.faint != faint {
            self.faint = faint;
            cx.notify();
        }
    }

    /// Leaves `height` of room above the line `line` (past the last: under it), for something
    /// drawn there (a read message's quote's button, `email_view::InGap`); or none.
    pub fn set_gap(&mut self, gap: Option<(usize, f32)>, cx: &mut Context<Self>) {
        let gap = gap.map(|(line, height)| (line, px(height)));
        if self.gap != gap {
            self.gap = gap;
            cx.notify();
        }
    }

    /// Where its gap (`set_gap`) is in the window as it's drawn: known once the field is laid
    /// out in a frame, so to what's drawn after it, in the same frame.
    pub fn gap_at(&self) -> Rc<Cell<Option<Point<Pixels>>>> {
        self.gap_at.clone()
    }

    /// Where the first link is on screen (in the window, a little into its text), as it was
    /// drawn last: for the e2e test to click. None before it's drawn (`has_link` says if it will
    /// be anything else).
    pub fn first_link_position(&self) -> Option<Point<Pixels>> {
        let layout = self.layout.as_ref()?;
        let link = self.first_link()?;
        if let Some(image) = layout.figure_image_at(link.range.start) {
            return Some(layout.text_origin + image.center());
        }
        let at = layout.position_for_offset(link.range.start);
        let height = layout.row_height_at(link.range.start);
        Some(layout.text_origin + at + point(px(4.), height / 2.))
    }

    /// Marks `found` (byte ranges of its text, in order), `current` (an index into them) more
    /// strongly than the rest.
    pub fn set_found(
        &mut self,
        found: Vec<Range<usize>>,
        current: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let len = self.content.len();
        let found: Vec<_> = (found.into_iter())
            .filter(|range| range.start < range.end && range.end <= len)
            .collect();
        let current = current.filter(|index| *index < found.len());
        if (&found, current) != (&self.found, self.found_current) {
            self.found = found;
            self.found_current = current;
            cx.notify();
        }
    }

    /// Where `range` of its text is (in the window), as it was drawn last: from the top of its
    /// first row to the bottom of its last, as wide as its widest. None before it's drawn, or
    /// while the text drawn last isn't its text now.
    pub fn range_bounds(&self, range: Range<usize>) -> Option<Bounds<Pixels>> {
        let layout = self.layout.as_ref()?;
        if self.laid_out != self.content_version {
            return None;
        }
        let rects = layout.selection_rects(range.start..range.end.min(self.content.len()));
        let first = rects.first()?;
        let bounds = rects.iter().fold(*first, |all, rect| all.union(rect));
        Some(bounds + layout.text_origin)
    }

    /// Whether it has a link.
    pub fn has_link(&self) -> bool {
        self.first_link().is_some()
    }

    fn first_link(&self) -> Option<&rich::Span> {
        self.spans
            .iter()
            .find(|span| matches!(span.style, rich::Style::Link(_)))
    }

    /// The link or image at `offset`: what a click there opens. An image drawn opens only a link
    /// over it, its HTML's: not the image.
    fn link_at(&self, offset: usize) -> Option<String> {
        let at = |range: &Range<usize>| range.start <= offset && offset < range.end;
        let drawn = !self.pictures.is_empty()
            && (self.shown_images().iter()).any(|(range, _, shown)| at(range) && !shown.is_chip());
        if drawn {
            return (self.spans.iter())
                .filter(|span| at(&span.range))
                .find_map(|span| match &span.style {
                    rich::Style::Link(url) => Some(url.clone()),
                    _ => None,
                });
        }
        rich::link_at(&self.spans, offset).map(str::to_string)
    }

    fn blank(focus_handle: FocusHandle, placeholder: SharedString) -> Self {
        Self {
            focus_handle,
            content: String::new(),
            placeholder,
            wrap: false,
            newlines: false,
            spellcheck: false,
            on_toolbar: false,
            read_only: false,
            centered: false,
            pictures: HashMap::new(),
            picture_states: HashMap::new(),
            drawn: HashSet::new(),
            skipped: HashSet::new(),
            small_squares: 0,
            failed: HashSet::new(),
            muted: Vec::new(),
            faint: Vec::new(),
            paragraphs: Vec::new(),
            spans: Vec::new(),
            rich: false,
            typing_styles: None,
            link_press: None,
            over_link: false,
            link_tip: None,
            link_popup: None,
            language: Language::EnglishUs,
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            is_selecting: false,
            goal_x: None,
            cursor_upstream: false,
            layout: None,
            scroll_x: px(0.),
            scroll_handle: None,
            autoscroll: false,
            bottom_room: px(0.),
            gap: None,
            gap_at: Rc::default(),
            content_version: 0,
            misspelled: Vec::new(),
            found: Vec::new(),
            found_current: None,
            laid_out: 0,
            spell_key: None,
            checked_words: HashMap::new(),
            typing_offset: None,
            context_menu: None,
            revision: 0,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_edit: None,
            cursor_visible: true,
            blink_epoch: 0,
            _blink_task: None,
        }
    }

    /// Shows the cursor and blinks it while the field has focus, like a native text view.
    fn restart_blink(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cursor_visible = true;
        self.blink_epoch += 1;
        let epoch = self.blink_epoch;
        self._blink_task = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(530))
                    .await;
                let keep_blinking = this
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
                if !keep_blinking {
                    break;
                }
            }
        }));
    }

    /// For a field on the toolbar (the search): its caret, selection and placeholder in the
    /// toolbar's colors. The text takes the color of the element around it.
    pub fn on_toolbar(mut self) -> Self {
        self.on_toolbar = true;
        self
    }

    /// Read-only, each row in the middle of the field: a heading. As wide as the room it has
    /// once it wraps, so every row, the last one too, is centered in it.
    pub fn centered(mut self) -> Self {
        self.centered = true;
        self
    }

    /// Soft-wraps and grows with its text; Enter still bubbles up (for a title).
    pub fn wrapping(mut self, scroll_handle: ScrollHandle) -> Self {
        self.wrap = true;
        self.scroll_handle = Some(scroll_handle);
        self
    }

    /// Keeps the cursor `room` above the scroll container's bottom as it scrolls to it.
    pub fn keep_above(mut self, room: f32) -> Self {
        self.bottom_room = px(room);
        self
    }

    /// Soft-wraps, grows with its text, and takes line breaks (for a body).
    pub fn multiline(self, scroll_handle: ScrollHandle) -> Self {
        let mut this = self.wrapping(scroll_handle);
        this.newlines = true;
        this
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    /// What it says while it's empty.
    pub fn set_placeholder(&mut self, placeholder: &'static str, cx: &mut Context<Self>) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    /// Written as rich text: bold, italics, headings, lists, quotes and links, with no markers
    /// (⌘B, ⌘I, ⌘⇧X, ⌘E, ⌘⌥1–3 and ⌘⌥0, ⌘⇧7 and ⌘⇧8, ⌘K; `- `, `1. ` and `> ` at a paragraph's
    /// start; Tab and ⇧Tab in a list).
    pub fn rich(mut self) -> Self {
        self.rich = true;
        self.paragraphs = vec![Paragraph::default(); self.content.split('\n').count()];
        self
    }

    /// What's written, as rich text.
    pub fn rich_text(&self) -> Rich {
        let mut rich = Rich {
            text: self.content.clone(),
            paragraphs: self.paragraphs.clone(),
            spans: self.spans.clone(),
        };
        let lines = rich.text.split('\n').count();
        rich.paragraphs.resize(lines, Paragraph::default());
        rich
    }

    /// Starts over with `rich` (as `set_text`).
    pub fn set_rich(&mut self, rich: &Rich, cursor: usize, cx: &mut Context<Self>) {
        self.set_text(&rich.text, cursor, cx);
        self.paragraphs = rich.paragraphs.clone();
        self.paragraphs
            .resize(rich.text.split('\n').count(), Paragraph::default());
        self.spans = rich.spans.clone();
    }

    /// Runs `change` on the text as rich text, then takes it back.
    fn with_rich<R>(&mut self, change: impl FnOnce(&mut Rich) -> R) -> R {
        let mut rich = Rich {
            text: std::mem::take(&mut self.content),
            paragraphs: std::mem::take(&mut self.paragraphs),
            spans: std::mem::take(&mut self.spans),
        };
        let lines = rich.text.split('\n').count();
        rich.paragraphs.resize(lines, Paragraph::default());
        let result = change(&mut rich);
        self.content = rich.text;
        self.paragraphs = rich.paragraphs;
        self.spans = rich.spans;
        result
    }

    /// The text changed, and `selection` is what's selected in it now: nothing known of the text
    /// before (the characters being composed, the styles for what's typed next, the word being
    /// typed, a menu's word) holds any more. Every change to the text comes through here.
    fn text_changed(&mut self, selection: Range<usize>) {
        self.selected_range = selection;
        self.selection_reversed = false;
        self.marked_range = None;
        self.goal_x = None;
        self.cursor_upstream = false;
        self.typing_offset = None;
        self.typing_styles = None;
        self.context_menu = None;
        self.content_version += 1;
        self.revision += 1;
    }

    /// After an edit of the text (`text_changed`): the cursor shown, and it's said.
    fn edited(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.autoscroll = true;
        self.restart_blink(window, cx);
        self.refresh_spelling(cx);
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextFieldEvent::Changed);
        cx.notify();
    }

    pub fn selection(&self) -> Range<usize> {
        self.selected_range.clone()
    }

    /// `offset`, kept within the text and off the middle of a character.
    fn within_text(&self, offset: usize) -> usize {
        self.content.floor_char_boundary(offset)
    }

    /// Selects `range` (kept within the text) and scrolls it into view.
    pub fn set_selection(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let end = self.within_text(range.end);
        self.goal_x = None;
        self.selected_range = self.within_text(range.start).min(end)..end;
        self.selection_reversed = false;
        self.selection_changed(window, cx);
    }

    /// Puts the cursor at the start or end of the text and scrolls it into view.
    pub fn move_cursor_to(&mut self, end: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        let offset = if end { self.content.len() } else { 0 };
        self.move_to(offset, window, cx);
    }

    pub fn select_all_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.select_all(&SelectAll, window, cx);
    }

    /// Empties the field, as an edit (⌘Z brings the text back).
    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.content.is_empty() {
            self.edit(0..self.content.len(), "", EditKind::Other, window, cx);
        }
    }

    pub fn spellchecked(mut self, language: Language) -> Self {
        self.spellcheck = true;
        self.language = language;
        self
    }

    pub fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.language = language;
        self.refresh_spelling(cx);
        cx.notify();
    }

    pub fn set_text(&mut self, text: &str, cursor: usize, cx: &mut Context<Self>) {
        self.content = text.to_owned();
        if self.rich {
            self.paragraphs = vec![Paragraph::default(); text.split('\n').count()];
            self.spans.clear();
        }
        let cursor = self.within_text(cursor);
        self.text_changed(cursor..cursor);
        self.last_edit = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.refresh_spelling(cx);
        cx.notify();
    }

    /// The place in the text under the mouse (see `cursor_upstream`): in the text as it is now,
    /// which a click can be ahead of (it isn't drawn again first, as it is for a key).
    fn place_for_mouse_position(&self, position: Point<Pixels>) -> (usize, bool) {
        match &self.layout {
            Some(layout) => {
                let (offset, upstream) = layout.place_for_position(position - layout.text_origin);
                (self.within_text(offset), upstream)
            }
            None => (0, false),
        }
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The click is the field's: containers (the editor's margins, the draggable toolbar)
        // shouldn't act on it too.
        window.focus(&self.focus_handle, cx);
        cx.stop_propagation();
        self.hide_link_tip(cx);
        self.context_menu = None;
        self.goal_x = None;
        // What was being composed (`´` before its letter) stays as it is: macOS isn't told.
        self.marked_range = None;
        let place = self.place_for_mouse_position(event.position);
        let offset = place.0;
        match event.click_count {
            2 if let Some(source) = self.drawn_picture_at(offset) => {
                cx.emit(TextFieldEvent::OpenPicture(source));
            }
            2 => {
                let word = self.word_range_at(offset);
                self.move_to(word.start, window, cx);
                self.select_to(word.end, window, cx);
            }
            3 => {
                let start = self.content[..offset].rfind('\n').map_or(0, |i| i + 1);
                let end = self.content[offset..]
                    .find('\n')
                    .map_or(self.content.len(), |i| offset + i);
                self.move_to(start, window, cx);
                self.select_to(end, window, cx);
            }
            _ => {
                self.is_selecting = true;
                self.link_press = ((self.read_only || self.rich) && !event.modifiers.shift)
                    .then(|| self.link_at(offset).map(|_| offset))
                    .flatten();
                if event.modifiers.shift {
                    self.select_to_place(place, window, cx);
                } else {
                    self.move_to_place(place, window, cx)
                }
            }
        }
    }

    fn on_mouse_up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.is_selecting = false;
        // A click on a link (not a drag from it) opens it; being written, its popup.
        if let Some(pressed) = self.link_press.take() {
            let (offset, _) = self.place_for_mouse_position(event.position);
            if let Some(link) = self.link_at(pressed)
                && self.selected_range.is_empty()
                && self.link_at(offset).as_ref() == Some(&link)
            {
                if self.read_only {
                    cx.emit(TextFieldEvent::OpenLink(link));
                } else {
                    self.open_link_popup(false, window, cx);
                }
            }
        }
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            self.select_to_place(self.place_for_mouse_position(event.position), window, cx);
        }
        if self.read_only && !self.spans.is_empty() {
            let spot = self.link_spot(event.position);
            let over = spot.is_some();
            if over != self.over_link {
                self.over_link = over;
                cx.notify();
            }
            let spot = spot.filter(|(url, _)| rich::external_link(url));
            self.hover_link(spot, window, cx);
        }
    }

    pub fn revision(&self) -> usize {
        self.revision
    }
}

impl EventEmitter<TextFieldEvent> for TextField {}

impl Focusable for TextField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for TextField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.read_only {
            // Its images, loaded or not yet: it's drawn again when one is.
            for (source, request) in &self.pictures {
                let state = match images::state(request, window, cx) {
                    None => PictureState::Loading,
                    Some(Ok(image)) => {
                        let natural = image.natural;
                        let small_square = (self.spans.iter()).any(|span| match &span.style {
                            rich::Style::Image(picture) if picture.source == *source => {
                                pictures::is_small_square(picture, natural, self.small_squares)
                            }
                            _ => false,
                        });
                        let why = match (pictures::is_tiny(natural), small_square) {
                            (true, _) => Some("too small to show"),
                            (false, true) => Some("a small square"),
                            (false, false) => None,
                        };
                        if let Some(why) = why
                            && self.skipped.insert(source.clone())
                        {
                            let width = natural.width.as_f32() as u32;
                            let height = natural.height.as_f32() as u32;
                            let source = images::short(source);
                            crate::debug_log(format_args!(
                                "skipped image {source}: {width}×{height}, {why}"
                            ));
                        }
                        PictureState::Loaded(image)
                    }
                    Some(Err(_)) => {
                        if self.failed.insert(source.clone()) {
                            cx.emit(TextFieldEvent::PictureFailed(source.clone()));
                        }
                        PictureState::Failed
                    }
                };
                self.picture_states.insert(source.clone(), state);
            }
            // A link's URL goes with its window behind another.
            if !crate::hover_card::in_front(window) {
                self.hide_link_tip(cx);
            }
            return div()
                .id(("selectable text", cx.entity_id().as_u64()))
                .key_context("SelectableText")
                .track_focus(&self.focus_handle)
                .cursor(if self.over_link {
                    CursorStyle::PointingHand
                } else {
                    CursorStyle::IBeam
                })
                .on_action(cx.listener(Self::copy))
                .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
                // An image's menu, or a link's (`open_read_only_menu`).
                .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_mouse_down))
                .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
                .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
                .on_mouse_move(cx.listener(Self::on_mouse_move))
                // A link's URL goes as the mouse leaves the text (onto what's over it too), and
                // as the page scrolls from under the mouse.
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    if !hovered {
                        this.hide_link_tip(cx);
                    }
                }))
                .on_scroll(cx.listener(|this, _: &ScrollEvent, _, cx| {
                    this.hide_link_tip(cx);
                }))
                .child(TextFieldElement { field: cx.entity() })
                .children(self.render_context_menu(cx))
                .children(self.render_link_tip(cx))
                .into_any_element();
        }
        self.refresh_spelling(cx);
        let field = div()
            .key_context("TextField")
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .w_full()
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_word_left))
            .on_action(cx.listener(Self::delete_to_line_start))
            .on_action(cx.listener(Self::delete_to_paragraph_start))
            .on_action(cx.listener(Self::delete_to_paragraph_end))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::line_start))
            .on_action(cx.listener(Self::line_end))
            .on_action(cx.listener(Self::paragraph_start))
            .on_action(cx.listener(Self::paragraph_end))
            .on_action(cx.listener(Self::select_line_start))
            .on_action(cx.listener(Self::select_line_end))
            .on_action(cx.listener(Self::doc_start))
            .on_action(cx.listener(Self::doc_end))
            .on_action(cx.listener(Self::select_doc_start))
            .on_action(cx.listener(Self::select_doc_end))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::dismiss_menu))
            .on_action(cx.listener(Self::toggle_bold))
            .on_action(cx.listener(Self::toggle_italic))
            .on_action(cx.listener(Self::toggle_strikethrough))
            .on_action(cx.listener(Self::toggle_code))
            .on_action(cx.listener(Self::toggle_link))
            .on_action(cx.listener(Self::indent))
            .on_action(cx.listener(Self::outdent))
            // Without line breaks, Enter bubbles up (the title moves on to the body).
            .when(self.newlines, |this| {
                this.on_action(cx.listener(Self::newline))
            })
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move));
        #[cfg(feature = "ui-tests")]
        let field = field.on_action(cx.listener(Self::compose_text));
        field
            .child(TextFieldElement { field: cx.entity() })
            .children(self.render_context_menu(cx))
            .children(self.render_link_popup(window, cx))
            .into_any_element()
    }
}
