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
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ClickEvent, ClipboardEntry, ClipboardItem,
    ContentMask, Context, CursorStyle, ElementId, ElementInputHandler, Entity, EntityInputHandler,
    EventEmitter, FocusHandle, Focusable, Font, FontStyle, FontWeight, GlobalElementId, Hsla,
    KeyBinding, KeyDownEvent, Keystroke, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PaintQuad, PathBuilder, Pixels, Point, RenderImage, ScrollEvent, ScrollHandle,
    ShapedLine, SharedString, Size, StrikethroughStyle, Style, Subscription, Task, TextAlign,
    TextRun, UTF16Selection, UnderlineStyle, Window, WrappedLine, actions, anchored, deferred, div,
    fill, point, prelude::*, px, relative, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::address;
use crate::images::{self, ImageRequest};
use crate::pasteboard;
use crate::rich::{self, Kind, Paragraph, Rich, Span};
use crate::spelling::{self, Language, Spelling, WordList, words_to_check};
use crate::theme::{self, theme};

mod pictures;

use pictures::{PictureState, Shown};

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

/// How deep a list goes: Tab no further.
const MAX_DEPTH: u8 = 4;

/// A link's URL, from what's on the clipboard or selected: a web address, or an e-mail
/// address (`mailto:`).
fn link_url(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.contains(char::is_whitespace) {
        return None;
    }
    // Without its scheme, whatever case that's in. A scheme alone goes nowhere.
    let after = |start: &str| {
        let head = text.get(..start.len())?;
        (head.eq_ignore_ascii_case(start) && text.len() > start.len()).then(|| &text[start.len()..])
    };
    let schemes = ["https://", "http://", "mailto:"];
    if let Some((scheme, rest)) = (schemes.iter()).find_map(|scheme| Some((scheme, after(scheme)?)))
    {
        Some(format!("{scheme}{rest}"))
    } else if after("www.").is_some() {
        Some(format!("https://{text}"))
    } else if address::is_valid(text) {
        Some(format!("mailto:{text}"))
    } else {
        None
    }
}

/// A link's URL, from what's typed in ⌘K's popup: what `link_url` takes, and a web address
/// without `https://` or `www.` (`example.com/plans`). Not words, nor `localhost`.
fn typed_url(text: &str) -> Option<String> {
    let text = text.trim();
    if let Some(url) = link_url(text) {
        return Some(url);
    }
    if text.contains(char::is_whitespace) {
        return None;
    }
    // A colon is the path's to have (`en.wikipedia.org/wiki/Help:Contents`), not the host's: a
    // scheme not taken, or a port.
    let host = text.split(['/', '?', '#']).next().unwrap_or_default();
    let labels: Vec<&str> = host.split('.').collect();
    let tld = labels.last().copied().unwrap_or_default();
    let label = |label: &&str| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_alphanumeric() || c == '-')
    };
    let domain = labels.len() > 1
        && labels.iter().all(label)
        && tld.chars().count() >= 2
        && tld.chars().all(char::is_alphabetic);
    domain.then(|| format!("https://{text}"))
}

/// The text on the clipboard. Not a file's path, which `ClipboardItem::text` gives where files
/// were copied: nobody pastes that, least of all into a message.
fn clipboard_text(cx: &App) -> Option<String> {
    let item = cx.read_from_clipboard()?;
    let text: Vec<&str> = (item.entries().iter())
        .filter_map(|entry| match entry {
            ClipboardEntry::String(string) => Some(string.text().as_str()),
            _ => None,
        })
        .collect();
    (!text.is_empty()).then(|| text.concat())
}

/// How many suggestions the spelling menu lists: one for each of the keys 1–9.
const MAX_SUGGESTIONS: usize = 9;

pub fn bind_keys(cx: &mut App) {
    // A read-only field copies its selection and takes no other keys (see `read_only`).
    cx.bind_keys([KeyBinding::new("cmd-c", Copy, Some("SelectableText"))]);
    let context = Some("TextField");
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("shift-backspace", Backspace, context),
        KeyBinding::new("delete", Delete, context),
        KeyBinding::new("alt-backspace", DeleteWordLeft, context),
        KeyBinding::new("cmd-backspace", DeleteToLineStart, context),
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("up", Up, context),
        KeyBinding::new("down", Down, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("shift-up", SelectUp, context),
        KeyBinding::new("shift-down", SelectDown, context),
        KeyBinding::new("alt-left", WordLeft, context),
        KeyBinding::new("alt-right", WordRight, context),
        KeyBinding::new("alt-shift-left", SelectWordLeft, context),
        KeyBinding::new("alt-shift-right", SelectWordRight, context),
        KeyBinding::new("cmd-left", LineStart, context),
        KeyBinding::new("cmd-right", LineEnd, context),
        KeyBinding::new("home", LineStart, context),
        KeyBinding::new("end", LineEnd, context),
        KeyBinding::new("cmd-shift-left", SelectLineStart, context),
        KeyBinding::new("cmd-shift-right", SelectLineEnd, context),
        KeyBinding::new("shift-home", SelectLineStart, context),
        KeyBinding::new("shift-end", SelectLineEnd, context),
        KeyBinding::new("cmd-up", DocStart, context),
        KeyBinding::new("cmd-down", DocEnd, context),
        KeyBinding::new("cmd-shift-up", SelectDocStart, context),
        KeyBinding::new("cmd-shift-down", SelectDocEnd, context),
        KeyBinding::new("cmd-a", SelectAll, context),
        KeyBinding::new("enter", Newline, context),
        KeyBinding::new("cmd-c", Copy, context),
        KeyBinding::new("cmd-x", Cut, context),
        KeyBinding::new("cmd-v", Paste, context),
        KeyBinding::new("cmd-z", Undo, context),
        KeyBinding::new("cmd-shift-z", Redo, context),
        // No binding for ⌃⌘Space: macOS opens Emoji & Symbols for it by itself. Binding it to
        // `window.show_character_palette()` (as gpui's input example does) opens a second picker.
        KeyBinding::new("escape", DismissMenu, context),
        // Readline (bash) keys. ⌃A, ⌃E, ⌃U and ⌃K work on paragraphs (as in macOS text views),
        // where ⌘← and ⌘→ go to the ends of the row on screen.
        KeyBinding::new("ctrl-a", ParagraphStart, context),
        KeyBinding::new("ctrl-e", ParagraphEnd, context),
        KeyBinding::new("ctrl-b", Left, context),
        KeyBinding::new("ctrl-f", Right, context),
        KeyBinding::new("ctrl-p", Up, context),
        KeyBinding::new("ctrl-n", Down, context),
        KeyBinding::new("ctrl-h", Backspace, context),
        KeyBinding::new("ctrl-d", Delete, context),
        KeyBinding::new("ctrl-w", DeleteWordLeft, context),
        KeyBinding::new("ctrl-u", DeleteToParagraphStart, context),
        KeyBinding::new("ctrl-k", DeleteToParagraphEnd, context),
        // Formatting, in a rich text field. Headings and lists are on the number row, which
        // `format_key` reads by position.
        KeyBinding::new("cmd-b", ToggleBold, context),
        KeyBinding::new("cmd-i", ToggleItalic, context),
        KeyBinding::new("cmd-e", ToggleCode, context),
        KeyBinding::new("cmd-shift-x", ToggleStrikethrough, context),
        KeyBinding::new("cmd-k", ToggleLink, context),
        // A list item's level; anywhere else, they go on to the compose window's (the next
        // field).
        KeyBinding::new("tab", Indent, context),
        KeyBinding::new("shift-tab", Outdent, context),
    ]);
}

/// A key that picks something in a spelling menu.
#[derive(Clone, Copy, Debug, PartialEq)]
enum MenuKey {
    /// A key of the number row: 1–9 pick a suggestion.
    Digit(usize),
    Learn,
    Ignore,
}

/// What a key picks in a spelling menu: L learns the word, I ignores it, and the number row
/// picks a suggestion. The number row goes by position: a digit, or the key in a digit's place
/// on the US layout. On Slovak, for one, it types + ľ š č ť ž ý á í é without Shift.
/// `key_equivalents` maps US characters to what the same keys type on the current layout.
fn menu_key(
    keystroke: &Keystroke,
    key_equivalents: impl IntoIterator<Item = (char, char)>,
) -> Option<MenuKey> {
    let modifiers = &keystroke.modifiers;
    if modifiers.control || modifiers.alt || modifiers.platform || modifiers.function {
        return None;
    }
    let mut chars = keystroke.key.chars();
    let (Some(key), None) = (chars.next(), chars.next()) else {
        return None;
    };
    match key.to_ascii_lowercase() {
        'l' => return Some(MenuKey::Learn),
        'i' => return Some(MenuKey::Ignore),
        _ => {}
    }
    let digit = key.to_digit(10).or_else(|| {
        key_equivalents
            .into_iter()
            .find(|&(us, local)| local == key && us.is_ascii_digit())
            .and_then(|(us, _)| us.to_digit(10))
    })?;
    Some(MenuKey::Digit(digit as usize))
}

/// What a rich text field's formatting does, from its keys or from a toolbar's buttons
/// (`TextField::apply`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// ⌘B, ⌘I, ⌘⇧X, ⌘E: the selection (or what's typed next) so, or not any more.
    Bold,
    Italic,
    Strike,
    Mono,
    /// ⌘K: the selection a link to the URL copied, or the link taken off.
    Link,
    /// ⌘⌥1–3 a heading (again: text), and ⌘⌥0 a paragraph of text.
    Heading(u8),
    /// ⌘⇧7 numbered, ⌘⇧8 bulleted (again: text).
    List {
        numbered: bool,
    },
    /// ⌘⇧9: a quote, or out of one.
    Quote,
    /// ⌘\: bold, italic, struck through, monospaced and links taken off the selection (or off
    /// what's typed next). A heading, a list or a quote stays.
    Plain,
}

/// What a shortcut on the number row (or ⌘\) formats. The keys go by position, as in
/// `menu_key`. With ⌘⇧ the US layout reports the shifted character (⌘& for ⌘⇧7) and Slovak the
/// digit, and with ⌘ alone Slovak types its letters there (+ ľ š …), so all of those count.
fn format_key(
    keystroke: &Keystroke,
    key_equivalents: impl IntoIterator<Item = (char, char)>,
) -> Option<Format> {
    let modifiers = &keystroke.modifiers;
    if !modifiers.platform || modifiers.control || modifiers.function {
        return None;
    }
    let mut chars = keystroke.key.chars();
    let (Some(key), None) = (chars.next(), chars.next()) else {
        return None;
    };
    let us = key_equivalents
        .into_iter()
        .find(|&(_, local)| local == key)
        .map(|(us, _)| us);
    // Slovak types ň where US has \, ⌘ or not; gpui's table for it pairs ň with `, so it's
    // taken as it is.
    let backslash = key == '\\' || key == 'ň' || us == Some('\\');
    if !modifiers.alt && !modifiers.shift && backslash {
        return Some(Format::Plain);
    }
    let position = |key: char| {
        key.to_digit(10)
            .or_else(|| ")!@#$%^&*(".find(key).map(|digit| digit as u32))
    };
    let digit = position(key).or_else(|| us.and_then(position))?;
    match (modifiers.alt, digit) {
        (true, 0..=3) => Some(Format::Heading(digit as u8)),
        (false, 7) => Some(Format::List { numbered: true }),
        (false, 8) => Some(Format::List { numbered: false }),
        (false, 9) => Some(Format::Quote),
        _ => None,
    }
}

/// What the selection has on, for a toolbar's buttons (`TextField::formats`): a style while all
/// of it has it (or, with nothing selected, while what's typed next will), a paragraph's kind or
/// a quote while every paragraph it's in is so. Each is what its key would take off again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Formats {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub mono: bool,
    pub link: bool,
    /// 1–3: every paragraph that heading; 0 otherwise.
    pub heading: u8,
    /// Every paragraph an item of a numbered list (`Some(true)`), or of a bulleted one.
    pub list: Option<bool>,
    pub quote: bool,
}

impl Formats {
    pub fn has(&self, format: Format) -> bool {
        match format {
            Format::Bold => self.bold,
            Format::Italic => self.italic,
            Format::Strike => self.strike,
            Format::Mono => self.mono,
            Format::Link => self.link,
            Format::Heading(level) => self.heading == level,
            Format::List { numbered } => self.list == Some(numbered),
            Format::Quote => self.quote,
            Format::Plain => false,
        }
    }
}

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

/// What the menu of an image drawn in a message's text does (a right-click on it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageChoice {
    /// Opens it in the default browser: its URL, or its file.
    OpenInBrowser,
    /// Takes it for the picture of the contact who sent the message, under the editor's circle.
    UseAsPicture,
    /// Saves a copy of it in Downloads.
    SaveToDownloads,
    /// Leaves square images as big as it or smaller out of messages from now on
    /// (`images::set_small_squares`): only on a square one (`rich::is_square`), up to
    /// `rich::MOST_SMALL_SQUARE`.
    IgnoreSize,
}

impl ImageChoice {
    /// The menu's items, in their order.
    pub const ALL: [ImageChoice; 4] = [
        ImageChoice::OpenInBrowser,
        ImageChoice::UseAsPicture,
        ImageChoice::SaveToDownloads,
        ImageChoice::IgnoreSize,
    ];

    fn label(self) -> &'static str {
        match self {
            ImageChoice::OpenInBrowser => "Open Image in Browser",
            ImageChoice::UseAsPicture => "Use as Contact's Picture",
            ImageChoice::SaveToDownloads => "Save to Downloads",
            ImageChoice::IgnoreSize => "Ignore Images This Size and Smaller",
        }
    }

    /// As the log has it.
    pub fn code(self) -> &'static str {
        match self {
            ImageChoice::OpenInBrowser => "open in browser",
            ImageChoice::UseAsPicture => "use as picture",
            ImageChoice::SaveToDownloads => "save to downloads",
            ImageChoice::IgnoreSize => "ignore this size",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditKind {
    Typing,
    Deleting,
    Other,
}

struct Snapshot {
    content: String,
    selection: Range<usize>,
    /// Rich text's (`TextField::rich`): what it's styled with.
    paragraphs: Vec<Paragraph>,
    spans: Vec<Span>,
}

#[derive(Clone, PartialEq)]
struct SpellKey {
    content_version: usize,
    language: Language,
    spelling_generation: usize,
    typing_offset: Option<usize>,
}

struct ContextMenu {
    anchor: MenuAnchor,
    misspelling: Option<Misspelling>,
    /// A message shown instead of any items (⌘S found nothing to fix).
    notice: Option<&'static str>,
    /// An image drawn in read-only text, or a link in it, right-clicked: its menu alone.
    read_only: Option<ReadOnlyMenu>,
    _suggestions_task: Option<Task<()>>,
}

/// A right-click's menu in read-only text, and what it's for. While it's open it has the
/// keyboard, as a menu of macOS's does: a key closes it and does nothing else (`keys`).
struct ReadOnlyMenu {
    on: MenuOn,
    _keys: Subscription,
}

enum MenuOn {
    /// An image drawn there: its source, what it's loaded from (`ImageChoice`), and how big it
    /// is if it's square (`square_size`).
    Image {
        source: String,
        request: ImageRequest,
        square: Option<u32>,
    },
    /// A link, or a chip a click opens in the browser: its URL (Copy URL).
    Link(String),
}

impl MenuOn {
    /// As the log has it: `closed the link menu`.
    fn what(&self) -> &'static str {
        match self {
            MenuOn::Image { .. } => "image",
            MenuOn::Link(_) => "link",
        }
    }
}

/// How long the mouse rests on a link in read-only text before its URL shows.
pub const LINK_TIP_AFTER: Duration = Duration::from_millis(300);
/// On an image, how far under the mouse its URL goes: past the pointer, as a tooltip's text.
const LINK_TIP_BELOW_MOUSE: f32 = 16.;
/// Where the URL is from the row of text: right of the mouse, clear of the pointing hand, and a
/// little under the row (over it, flipped, when there's no room below).
const LINK_TIP_OFFSET: Point<Pixels> = Point {
    x: px(12.),
    y: px(4.),
};

/// Read-only text: the whole URL of the link the mouse is on (one whose menu has Copy URL), in a
/// little popup under its row of text, or over it when there's no room below. It shows once the
/// mouse has rested on the link `LINK_TIP_AFTER`, and at once going on from one link to another
/// (the mouse not leaving them for text first). It goes as the mouse leaves the link, with a key,
/// a click or a scroll, and with its window going behind another.
struct LinkTip {
    url: String,
    /// The row of text the mouse is on, no wider than the mouse; on an image, the mouse (from
    /// the pointer's tip down to where its picture ends, as a tooltip goes under it).
    row: Bounds<Pixels>,
    shown: bool,
    /// Showing it, once the mouse has rested on the link.
    _timer: Option<Task<()>>,
    /// Hiding it at a key.
    _keys: Subscription,
}

/// Rich text's link being made or changed: a popup under the words it links, with their URL
/// in a field (`open_link_popup`). ⌘K opens it with the keyboard in the field, for the selection
/// or the link the cursor's in; a click on a link opens it with the keyboard staying in the
/// text, following the cursor while it's in a link. Return links the words to what's typed
/// (`typed_url`; nothing typed takes the link off); Escape, a click elsewhere or the cursor
/// leaving the link leaves them as they were; its X takes the link off, leaving the words.
struct LinkPopup {
    /// The words it links: the selection ⌘K was pressed on, with any link it's in or over, or
    /// the link the cursor's in.
    range: Range<usize>,
    /// The URL they're linked to: none for words that aren't a link yet.
    url: Option<String>,
    input: Entity<TextField>,
    /// When it shook, refusing what's typed (not a URL).
    shook: Option<Instant>,
    /// It goes when the keyboard leaves its field for anything but the text.
    _blur: Subscription,
}

/// How wide the link popup's field is.
const LINK_FIELD_WIDTH: f32 = 320.;

#[derive(Clone, Copy)]
enum MenuAnchor {
    /// Right-click: at the mouse, with Cut, Copy and Paste below the spelling items.
    Mouse(Point<Pixels>),
    /// ⌘S: under the text at this offset, with only the spelling items.
    Text(usize),
}

struct Misspelling {
    range: Range<usize>,
    word: String,
    suggestions: Option<Vec<String>>,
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

    /// The images of its rich text to draw, by their source: what to load for each. The rest are
    /// chips. Each stays loaded while a field shows it (`images::hold`).
    pub fn set_pictures(
        &mut self,
        pictures: HashMap<String, ImageRequest>,
        cx: &mut Context<Self>,
    ) {
        if pictures == self.pictures {
            return;
        }
        images::hold(pictures.values(), cx);
        let old = std::mem::replace(&mut self.pictures, pictures);
        images::release(old.values(), cx);
        let kept = &self.pictures;
        self.picture_states
            .retain(|source, _| kept.contains_key(source));
        self.drawn.retain(|source| kept.contains_key(source));
        self.skipped.retain(|source| kept.contains_key(source));
        self.failed.retain(|source| kept.contains_key(source));
        cx.notify();
    }

    /// Up to how big, in pixels, its square images aren't drawn once they're loaded
    /// (`pictures::is_small_square`; `images::small_squares`): those whose HTML says their size
    /// aren't in its text at all (`Rich::without_small_squares`).
    pub fn set_small_squares(&mut self, limit: u32, cx: &mut Context<Self>) {
        if self.small_squares != limit {
            self.small_squares = limit;
            cx.notify();
        }
    }

    /// Draws one more image of its rich text, `source`, from `request` (one that came after the
    /// rest: an inline image downloaded from the server).
    pub fn add_picture(&mut self, source: String, request: ImageRequest, cx: &mut Context<Self>) {
        let mut pictures = self.pictures.clone();
        pictures.insert(source, request);
        self.set_pictures(pictures, cx);
    }

    /// How each of its images shows, in order: drawn, hidden, or a chip.
    fn shown_images(&self) -> Vec<(Range<usize>, &rich::Picture, Shown)> {
        let image = rich::IMAGE.len_utf8();
        (self.spans.iter())
            .filter_map(|span| match &span.style {
                rich::Style::Image(picture) => Some((span.range.clone(), picture)),
                _ => None,
            })
            .map(|(range, picture)| {
                let decoration = range.len() == image;
                let state = (self.pictures.contains_key(&picture.source))
                    .then(|| self.picture_states.get(&picture.source))
                    .map(|state| state.unwrap_or(&PictureState::Loading));
                let shown = pictures::shown(picture, decoration, state, self.small_squares);
                (range, picture, shown)
            })
            .collect()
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

    /// The source of the image drawn at `offset` in read-only text (loaded, not a chip): what a
    /// double-click there opens.
    fn drawn_picture_at(&self, offset: usize) -> Option<String> {
        if !self.read_only || self.pictures.is_empty() {
            return None;
        }
        let at = |range: &Range<usize>| range.start <= offset && offset < range.end;
        (self.shown_images().into_iter())
            .find(|(range, _, shown)| {
                at(range) && matches!(shown, pictures::Shown::Drawn { image: Some(_), .. })
            })
            .map(|(_, picture, _)| picture.source.clone())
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

    /// Changes how the text looks, not what it says: a step of its own to undo.
    fn restyle(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Rich)) {
        self.start_undo_step();
        self.with_rich(change);
        self.revision += 1;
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

    // MARK: Selection and movement

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn move_to(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        self.selection_changed(window, cx);
    }

    /// Moves the cursor to a place found from a position on screen (see `cursor_upstream`).
    fn move_to_place(
        &mut self,
        (offset, upstream): (usize, bool),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_to(offset, window, cx);
        self.cursor_upstream = upstream;
    }

    fn select_to_place(
        &mut self,
        (offset, upstream): (usize, bool),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(offset, window, cx);
        self.cursor_upstream = upstream;
    }

    /// Where the cursor shows, relative to the text origin.
    fn cursor_position(&self, layout: &FieldLayout) -> Point<Pixels> {
        layout.position(self.cursor_offset(), self.cursor_upstream)
    }

    fn select_to(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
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

    fn selection_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(index, _)| (index < offset).then_some(index))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(index, _)| (index > offset).then_some(index))
            .unwrap_or(self.content.len())
    }

    fn previous_word_start(&self, offset: usize) -> usize {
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

    fn word_range_at(&self, offset: usize) -> Range<usize> {
        self.content
            .split_word_bound_indices()
            .map(|(start, segment)| start..start + segment.len())
            .find(|range| range.start <= offset && offset < range.end)
            .unwrap_or(offset..offset)
    }

    /// Start or end of the visual (wrapped) row the cursor is on.
    fn row_boundary(&self, end: bool) -> (usize, bool) {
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

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        let target = if self.selected_range.is_empty() {
            self.previous_boundary(self.cursor_offset())
        } else {
            self.selected_range.start
        };
        self.move_to(target, window, cx)
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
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

    fn up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) {
        if self.on_first_row() {
            cx.emit(TextFieldEvent::ExitUp);
        }
        let target = self.vertical_target(-1.);
        let goal = self.goal_x;
        self.move_to_place(target, window, cx);
        self.goal_x = goal;
    }

    fn down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Self>) {
        if self.on_last_row() {
            cx.emit(TextFieldEvent::ExitDown);
        }
        let target = self.vertical_target(1.);
        let goal = self.goal_x;
        self.move_to_place(target, window, cx);
        self.goal_x = goal;
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to(self.previous_boundary(self.cursor_offset()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to(self.next_boundary(self.cursor_offset()), window, cx);
    }

    fn select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical_target(-1.);
        let goal = self.goal_x;
        self.select_to_place(target, window, cx);
        self.goal_x = goal;
    }

    fn select_down(&mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical_target(1.);
        let goal = self.goal_x;
        self.select_to_place(target, window, cx);
        self.goal_x = goal;
    }

    fn word_left(&mut self, _: &WordLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(self.previous_word_start(self.cursor_offset()), window, cx);
    }

    fn word_right(&mut self, _: &WordRight, window: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(self.next_word_end(self.cursor_offset()), window, cx);
    }

    fn select_word_left(
        &mut self,
        _: &SelectWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.goal_x = None;
        self.select_to(self.previous_word_start(self.cursor_offset()), window, cx);
    }

    fn select_word_right(
        &mut self,
        _: &SelectWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.goal_x = None;
        self.select_to(self.next_word_end(self.cursor_offset()), window, cx);
    }

    fn line_start(&mut self, _: &LineStart, window: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to_place(self.row_boundary(false), window, cx);
    }

    fn line_end(&mut self, _: &LineEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to_place(self.row_boundary(true), window, cx);
    }

    fn select_line_start(
        &mut self,
        _: &SelectLineStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.goal_x = None;
        self.select_to_place(self.row_boundary(false), window, cx);
    }

    fn select_line_end(&mut self, _: &SelectLineEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to_place(self.row_boundary(true), window, cx);
    }

    /// ⌃A: the start of the paragraph, or of the one before if already there.
    fn paragraph_start(&mut self, _: &ParagraphStart, window: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(
            previous_paragraph_start(&self.content, self.cursor_offset()),
            window,
            cx,
        );
    }

    /// ⌃E: the end of the paragraph, or of the one after if already there.
    fn paragraph_end(&mut self, _: &ParagraphEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(
            next_paragraph_end(&self.content, self.cursor_offset()),
            window,
            cx,
        );
    }

    fn doc_start(&mut self, _: &DocStart, window: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(0, window, cx);
    }

    fn doc_end(&mut self, _: &DocEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(self.content.len(), window, cx);
    }

    fn select_doc_start(
        &mut self,
        _: &SelectDocStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(0, window, cx);
    }

    fn select_doc_end(&mut self, _: &SelectDocEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.content.len(), window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
        self.select_to(self.content.len(), window, cx)
    }

    // MARK: Editing

    /// Every edit goes through here: undo bookkeeping, spelling state, notifications.
    fn edit(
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
        let line = self.content[..cursor].split('\n').count() - 1;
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
    fn start_undo_step(&mut self) {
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

    fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(snapshot) = self.undo_stack.pop() {
            self.redo_stack.push(self.snapshot());
            self.restore(snapshot, window, cx);
        }
    }

    fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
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

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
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

    /// The paragraph at `offset` a little less formatted: an item or a heading made text, or a
    /// quote one level less deep. Returns whether there was something to take off.
    fn unformat_paragraph(
        &mut self,
        offset: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let line = self.content[..offset].split('\n').count() - 1;
        let Some(paragraph) = self.paragraphs.get(line).cloned() else {
            return false;
        };
        if paragraph.kind.is_text() && paragraph.quote == 0 {
            return false;
        }
        self.change_paragraphs(line..line + 1, window, cx, |paragraph| {
            if paragraph.kind.is_text() {
                paragraph.quote -= 1;
            } else {
                paragraph.kind = Kind::Text;
            }
        });
        true
    }

    /// Changes the paragraphs `lines` (an edit ⌘Z undoes).
    fn change_paragraphs(
        &mut self,
        lines: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnMut(&mut Paragraph),
    ) {
        self.start_undo_step();
        let count = self.content.split('\n').count();
        self.paragraphs.resize(count, Paragraph::default());
        let end = lines.end.min(count);
        self.paragraphs[lines.start.min(end)..end]
            .iter_mut()
            .for_each(change);
        self.revision += 1;
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextFieldEvent::Changed);
        cx.notify();
    }

    /// The paragraphs the selection is in.
    fn selected_lines(&self) -> Range<usize> {
        let line = |offset: usize| self.content[..offset].split('\n').count() - 1;
        line(self.selected_range.start)..line(self.selected_range.end) + 1
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        self.delete_selection_or(self.next_boundary(self.cursor_offset()), window, cx)
    }

    fn delete_word_left(
        &mut self,
        _: &DeleteWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.delete_selection_or(self.previous_word_start(self.cursor_offset()), window, cx)
    }

    fn delete_to_line_start(
        &mut self,
        _: &DeleteToLineStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.delete_selection_or(self.row_boundary(false).0, window, cx)
    }

    fn delete_to_paragraph_start(
        &mut self,
        _: &DeleteToParagraphStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cursor = self.cursor_offset();
        self.delete_selection_or(paragraph_start(&self.content, cursor), window, cx)
    }

    fn delete_to_paragraph_end(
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

    fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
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

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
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

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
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

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.copy_html();
            self.edit(self.selected_range.clone(), "", EditKind::Other, window, cx)
        }
    }

    // MARK: Formatting

    /// ⌘B, ⌘I, ⌘⇧X, ⌘E: the selection (or what's typed next) bold, italic, struck through or
    /// monospaced, or not any more.
    fn toggle_style(&mut self, style: rich::Style, cx: &mut Context<Self>) {
        if !self.rich || self.read_only {
            cx.propagate();
            return;
        }
        let range = self.selected_range.clone();
        if range.is_empty() {
            let mut styles = self
                .typing_styles
                .clone()
                .unwrap_or_else(|| self.rich_text().typing_styles(range.start));
            match styles.iter().position(|other| *other == style) {
                Some(at) => {
                    styles.remove(at);
                }
                None => styles.push(style),
            }
            self.typing_styles = Some(styles);
            cx.notify();
            return;
        }
        self.restyle(cx, |rich| rich.toggle_style(range, style));
    }

    fn toggle_bold(&mut self, _: &ToggleBold, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_style(rich::Style::Bold, cx);
    }

    fn toggle_italic(&mut self, _: &ToggleItalic, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_style(rich::Style::Italic, cx);
    }

    fn toggle_strikethrough(
        &mut self,
        _: &ToggleStrikethrough,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_style(rich::Style::Strike, cx);
    }

    fn toggle_code(&mut self, _: &ToggleCode, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_style(rich::Style::Mono, cx);
    }

    /// The link at `offset` (touching it counts), if there's one.
    fn link_around(&self, offset: usize) -> Option<Range<usize>> {
        self.spans
            .iter()
            .find(|span| {
                matches!(span.style, rich::Style::Link(_))
                    && span.range.start <= offset
                    && offset <= span.range.end
            })
            .map(|span| span.range.clone())
    }

    /// The link `offset` is in or at either end of: its words and URL.
    fn link_span_around(&self, offset: usize) -> Option<(Range<usize>, String)> {
        self.spans.iter().find_map(|span| match &span.style {
            rich::Style::Link(url) if span.range.start <= offset && offset <= span.range.end => {
                Some((span.range.clone(), url.clone()))
            }
            _ => None,
        })
    }

    /// ⌘K: the link popup (`LinkPopup`) for the selection or the link the cursor's in.
    fn toggle_link(&mut self, _: &ToggleLink, window: &mut Window, cx: &mut Context<Self>) {
        if !self.rich || self.read_only {
            cx.propagate();
            return;
        }
        self.open_link_popup(true, window, cx);
    }

    /// Opens the link popup (`LinkPopup`): for the selection, with any link it's in or over
    /// (theirs and its words together), or with nothing selected for the link the cursor's in.
    /// Neither: nothing. Its field has the link's URL; for words that aren't a link yet, the URL
    /// on the clipboard or the one they are (so ⌘K and Return link them to it), or nothing.
    /// With `keyboard`, the keyboard goes to its field, all of it selected.
    fn open_link_popup(&mut self, keyboard: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.rich || self.read_only {
            return;
        }
        let selected = self.selected_range.clone();
        let (range, url) = if selected.is_empty() {
            match self.link_span_around(selected.start) {
                Some((range, url)) => (range, Some(url)),
                None => return,
            }
        } else {
            let links: Vec<(Range<usize>, &String)> = (self.spans.iter())
                .filter_map(|span| match &span.style {
                    rich::Style::Link(url)
                        if span.range.start <= selected.end && selected.start <= span.range.end =>
                    {
                        Some((span.range.clone(), url))
                    }
                    _ => None,
                })
                .collect();
            let start =
                (links.iter().map(|(range, _)| range.start)).fold(selected.start, usize::min);
            let end = (links.iter().map(|(range, _)| range.end)).fold(selected.end, usize::max);
            (start..end, links.first().map(|(_, url)| (*url).clone()))
        };
        let prefill = url.clone().unwrap_or_else(|| {
            let clipboard = clipboard_text(cx);
            [clipboard.as_deref(), Some(&self.content[range.clone()])]
                .into_iter()
                .flatten()
                .find_map(link_url)
                .unwrap_or_default()
        });
        self.close_link_popup(window, cx);
        let input = cx.new(|cx| {
            let mut input = TextField::new("Paste or type a URL", window, cx);
            input.set_text(&prefill, prefill.len(), cx);
            input
        });
        input.update(cx, |input, cx| input.select_all_text(window, cx));
        let handle = input.focus_handle(cx);
        // Its field let go of the keyboard, not to the text (Return, Escape and the X give it
        // back there, closing it first): it goes.
        let _blur = cx.on_blur(&handle, window, |this, window, cx| {
            if !this.focus_handle.is_focused(window) {
                this.close_link_popup(window, cx);
            }
        });
        crate::debug_log(format_args!(
            "opened the link popup on {}..{}{}",
            range.start,
            range.end,
            if url.is_some() { ", a link" } else { "" },
        ));
        self.link_popup = Some(LinkPopup {
            range,
            url,
            input,
            shook: None,
            _blur,
        });
        if keyboard {
            window.focus(&handle, cx);
        }
        cx.notify();
    }

    /// Return in the link popup: its words linked to what's typed (`typed_url`), or with nothing
    /// typed the link taken off, and the cursor after them. Not a URL: it shakes, and stays.
    fn apply_link_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(popup) = &mut self.link_popup else {
            return;
        };
        let typed = popup.input.read(cx).text().trim().to_string();
        let url = match typed_url(&typed) {
            _ if typed.is_empty() => None,
            Some(url) => Some(url),
            None => {
                crate::debug_log(format_args!("the link popup refused {typed}"));
                if !cx.reduce_motion() {
                    popup.shook = Some(crate::now(cx));
                }
                cx.notify();
                return;
            }
        };
        let (range, was_link) = (popup.range.clone(), popup.url.is_some());
        // Not if that's what all of the words link to already. One link's URL isn't all of them:
        // a selection can go past it, or over another.
        let linked = url.as_ref().is_some_and(|url| {
            (self.link_span_around(range.start))
                .is_some_and(|(link, to)| to == *url && link.end >= range.end)
        });
        if !linked && (url.is_some() || was_link) {
            self.set_link(range.clone(), url, cx);
        }
        // Typing goes on after the words, not over them (a link doesn't go on as typed).
        self.close_link_popup(window, cx);
        self.move_to(range.end.min(self.content.len()), window, cx);
    }

    /// The link popup's X: its words aren't a link any more.
    fn remove_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(popup) = &self.link_popup else {
            return;
        };
        let range = popup.range.clone();
        let linked = (self.spans.iter()).any(|span| {
            matches!(span.style, rich::Style::Link(_))
                && span.range.start < range.end
                && range.start < span.range.end
        });
        if linked {
            self.set_link(range, None, cx);
        }
        self.close_link_popup(window, cx);
    }

    /// Links `range` to `url`, or with none takes the links there off (`Rich::set_link`): ⌘Z
    /// undoes it. Logged `linked N..M to URL` or `took the link off N..M`.
    fn set_link(&mut self, range: Range<usize>, url: Option<String>, cx: &mut Context<Self>) {
        let valid = |offset| offset <= self.content.len() && self.content.is_char_boundary(offset);
        if range.is_empty() || !valid(range.start) || !valid(range.end) {
            return;
        }
        match &url {
            Some(url) => crate::debug_log(format_args!(
                "linked {}..{} to {url}",
                range.start, range.end
            )),
            None => crate::debug_log(format_args!(
                "took the link off {}..{}",
                range.start, range.end
            )),
        }
        self.restyle(cx, |rich| rich.set_link(range, url));
    }

    /// Closes the link popup, if it's open, the text's words as they are: the keyboard back in
    /// the text if it was in the popup's field. Logged `closed the link popup`.
    fn close_link_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(popup) = self.link_popup.take() else {
            return;
        };
        if popup.input.focus_handle(cx).is_focused(window) {
            window.focus(&self.focus_handle, cx);
        }
        crate::debug_log(format_args!("closed the link popup"));
        cx.notify();
    }

    /// The cursor moved, or the text changed, with the keyboard in the text: a popup opened by
    /// a click follows it from link to link, and goes when it leaves them.
    fn follow_link_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(popup) = &self.link_popup else {
            return;
        };
        if popup.input.focus_handle(cx).is_focused(window) {
            return;
        }
        let link = (self.selected_range.is_empty())
            .then(|| self.link_span_around(self.cursor_offset()))
            .flatten();
        let Some((range, url)) = link else {
            return self.close_link_popup(window, cx);
        };
        let popup = self.link_popup.as_mut().expect("open");
        if popup.url.as_ref() != Some(&url) {
            (popup.input).update(cx, |input, cx| input.set_text(&url, url.len(), cx));
        }
        popup.range = range;
        popup.url = Some(url);
        cx.notify();
    }

    /// Formats the selection (or the paragraphs it's in) as `format`'s key does: a rich text
    /// field's keys, and a toolbar's buttons for the field (which keep the keyboard in it).
    pub fn apply(&mut self, format: Format, window: &mut Window, cx: &mut Context<Self>) {
        if !self.rich || self.read_only {
            return;
        }
        crate::debug_log(format_args!("format: {format:?}"));
        match format {
            Format::Bold => self.toggle_style(rich::Style::Bold, cx),
            Format::Italic => self.toggle_style(rich::Style::Italic, cx),
            Format::Strike => self.toggle_style(rich::Style::Strike, cx),
            Format::Mono => self.toggle_style(rich::Style::Mono, cx),
            Format::Link => self.open_link_popup(true, window, cx),
            Format::Heading(_) | Format::List { .. } => self.format(format, window, cx),
            Format::Quote => self.toggle_quote(window, cx),
            Format::Plain => self.plain(cx),
        }
    }

    /// What the selection has on (`Formats`).
    pub fn formats(&self) -> Formats {
        if !self.rich {
            return Formats::default();
        }
        let rich = self.rich_text();
        let range = self.selected_range.clone();
        let styles = if range.is_empty() {
            self.typing_styles
                .clone()
                .unwrap_or_else(|| rich.typing_styles(range.start))
        } else {
            [
                rich::Style::Bold,
                rich::Style::Italic,
                rich::Style::Strike,
                rich::Style::Mono,
            ]
            .into_iter()
            .filter(|style| rich.has_style(range.clone(), style))
            .collect()
        };
        let link = if range.is_empty() {
            self.link_around(range.start).is_some()
        } else {
            self.spans.iter().any(|span| {
                matches!(span.style, rich::Style::Link(_))
                    && span.range.start < range.end
                    && range.start < span.range.end
            })
        };
        let lines = self.selected_lines();
        let paragraphs = &rich.paragraphs[lines.start..lines.end.min(rich.paragraphs.len())];
        let all = |kind: &dyn Fn(&Kind) -> bool| {
            !paragraphs.is_empty() && paragraphs.iter().all(|paragraph| kind(&paragraph.kind))
        };
        let heading = (1..=3)
            .find(|level| all(&|kind| *kind == Kind::Heading(*level)))
            .unwrap_or(0);
        let list = [true, false].into_iter().find(|numbered| {
            all(&|kind| matches!(kind, Kind::Item { numbered: n, .. } if n == numbered))
        });
        Formats {
            bold: styles.contains(&rich::Style::Bold),
            italic: styles.contains(&rich::Style::Italic),
            strike: styles.contains(&rich::Style::Strike),
            mono: styles.contains(&rich::Style::Mono),
            link,
            heading,
            list,
            quote: !paragraphs.is_empty() && paragraphs.iter().all(|p| p.quote > 0),
        }
    }

    /// ⌘⇧9: the paragraphs the selection is in a quote; all of them in one already, out of it
    /// (a level, for a quote in a quote).
    fn toggle_quote(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lines = self.selected_lines();
        let count = self.content.split('\n').count();
        self.paragraphs.resize(count, Paragraph::default());
        let all = self.paragraphs[lines.start..lines.end.min(count)]
            .iter()
            .all(|paragraph| paragraph.quote > 0);
        self.change_paragraphs(lines, window, cx, |paragraph| {
            paragraph.quote = if all {
                paragraph.quote - 1
            } else {
                paragraph.quote.max(1)
            };
        });
    }

    /// ⌘\: the selection's bold, italic, struck through, monospaced and links taken off; with
    /// nothing selected, what's typed next is plain.
    fn plain(&mut self, cx: &mut Context<Self>) {
        let range = self.selected_range.clone();
        if range.is_empty() {
            self.typing_styles = Some(Vec::new());
            cx.notify();
            return;
        }
        let mut plain = self.rich_text();
        plain.unstyle(range.clone());
        if plain.spans == self.spans {
            return;
        }
        self.restyle(cx, |rich| rich.unstyle(range));
    }

    /// ⌘⌥1–3 a heading (again: text), ⌘⌥0 text, ⌘⇧7 and ⌘⇧8 a numbered or bulleted list (again:
    /// text), over the paragraphs the selection is in.
    fn format(&mut self, format: Format, window: &mut Window, cx: &mut Context<Self>) {
        let lines = self.selected_lines();
        let target = match format {
            Format::Heading(0) => Kind::Text,
            Format::Heading(level) => Kind::Heading(level),
            Format::List { numbered } => Kind::Item {
                depth: 0,
                numbered,
                continued: false,
            },
            _ => return,
        };
        let same = |kind: &Kind| match (kind, &target) {
            (Kind::Item { numbered: a, .. }, Kind::Item { numbered: b, .. }) => a == b,
            (kind, target) => kind == target,
        };
        let count = self.content.split('\n').count();
        self.paragraphs.resize(count, Paragraph::default());
        let all = self.paragraphs[lines.start..lines.end.min(count)]
            .iter()
            .all(|paragraph| same(&paragraph.kind));
        self.change_paragraphs(lines, window, cx, |paragraph| {
            paragraph.kind = match (&paragraph.kind, &target) {
                _ if all => Kind::Text,
                // An item keeps its level as its list changes.
                (Kind::Item { depth, .. }, Kind::Item { numbered, .. }) => Kind::Item {
                    depth: *depth,
                    numbered: *numbered,
                    continued: false,
                },
                _ => target.clone(),
            };
        });
    }

    /// Tab and ⇧Tab in a list's items: a level deeper or shallower. Anywhere else, the key goes
    /// on (to the next field).
    fn indent(&mut self, _: &Indent, window: &mut Window, cx: &mut Context<Self>) {
        self.change_depth(true, window, cx);
    }

    fn outdent(&mut self, _: &Outdent, window: &mut Window, cx: &mut Context<Self>) {
        self.change_depth(false, window, cx);
    }

    fn change_depth(&mut self, deeper: bool, window: &mut Window, cx: &mut Context<Self>) {
        let lines = self.selected_lines();
        let in_list = self.rich
            && !self.read_only
            && self.spelling_menu_word().is_none()
            && lines.clone().all(|line| {
                matches!(
                    self.paragraphs.get(line).map(|paragraph| &paragraph.kind),
                    Some(Kind::Item { .. })
                )
            });
        if !in_list {
            cx.propagate();
            return;
        }
        self.change_paragraphs(lines, window, cx, |paragraph| {
            if let Kind::Item { depth, .. } = &mut paragraph.kind {
                *depth = if deeper {
                    depth.saturating_add(1).min(MAX_DEPTH)
                } else {
                    depth.saturating_sub(1)
                };
            }
        });
    }

    // MARK: Mouse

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

    /// What a click at `position` (in the window) opens (`link_at`), where the mouse is over
    /// it, as it was drawn last: where the pointing hand shows, and what a right-click's Copy URL
    /// copies.
    fn link_under(&self, position: Point<Pixels>) -> Option<String> {
        self.link_spot(position).map(|(url, _)| url)
    }

    /// `link_under`, and where its URL shows (`LinkTip::row`), in the window.
    fn link_spot(&self, position: Point<Pixels>) -> Option<(String, Bounds<Pixels>)> {
        let layout = self.layout.as_ref()?;
        let origin = layout.text_origin;
        let position = position - origin;
        let offset = layout.offset_for_position(position);
        let line = layout.line_for_offset(offset);
        let row = if line.figure.is_some() {
            // In a figure: on an image with a link over it. Under the mouse, as a tooltip.
            (layout.figure_image_at(offset))
                .filter(|image| image.contains(&position))
                .map(|_| Bounds::new(position, size(px(0.), px(LINK_TIP_BELOW_MOUSE))))
        } else {
            // Over the text, not past the end of its line. Under the row the mouse is on.
            let at = layout.position_for_offset(offset);
            let height = line.line_height;
            let over = (at.y - position.y).abs() < height * line.rows as f32
                && position.x <= layout.position_for_offset(offset + 1).x.max(at.x) + px(2.);
            let rows = line.rows.max(1) as f32;
            let row = ((position.y - line.y) / height)
                .floor()
                .clamp(0., rows - 1.);
            over.then(|| {
                Bounds::new(
                    point(position.x, line.y + height * row),
                    size(px(0.), height),
                )
            })
        }?;
        Some((self.link_at(offset)?, row + origin))
    }

    /// The mouse moved, onto the link `spot` (`link_spot`) or off any: its URL shows after a
    /// moment (`LinkTip`), at once if another's was showing; off a link, the URL goes.
    fn hover_link(
        &mut self,
        spot: Option<(String, Bounds<Pixels>)>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some((url, row)) = spot.filter(|_| crate::hover_card::in_front(window)) else {
            return self.hide_link_tip(cx);
        };
        match &mut self.link_tip {
            // Shown, it stays where it is, while the mouse is on its link.
            Some(tip) if tip.url == url && tip.shown => return,
            // About to show: where the mouse is when it does.
            Some(tip) if tip.url == url => {
                tip.row = row;
                return;
            }
            _ => {}
        }
        let at_once = self.link_tip.as_ref().is_some_and(|tip| tip.shown);
        self.hide_link_tip(cx);
        let timer = (!at_once).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LINK_TIP_AFTER).await;
                this.update(cx, |this, cx| this.show_link_tip(cx)).ok();
            })
        });
        // A key goes on to another message, or scrolls, from under the mouse: the URL goes.
        let _keys = cx.observe_keystrokes(|this, event, _, cx| {
            let alone = matches!(
                event.keystroke.key.as_str(),
                "shift" | "control" | "alt" | "platform" | "function"
            );
            if !alone {
                this.hide_link_tip(cx);
            }
        });
        self.link_tip = Some(LinkTip {
            url,
            row,
            shown: false,
            _timer: timer,
            _keys,
        });
        if at_once {
            self.show_link_tip(cx);
        }
    }

    fn show_link_tip(&mut self, cx: &mut Context<Self>) {
        if let Some(tip) = self.link_tip.as_mut().filter(|tip| !tip.shown) {
            tip.shown = true;
            crate::debug_log(format_args!("showed the URL of link {}", tip.url));
            cx.notify();
        }
    }

    /// Hides the link's URL, or forgets it was about to show: `hid the URL of link …`.
    fn hide_link_tip(&mut self, cx: &mut Context<Self>) {
        if let Some(tip) = self.link_tip.take()
            && tip.shown
        {
            crate::debug_log(format_args!("hid the URL of link {}", tip.url));
            cx.notify();
        }
    }

    // MARK: Automatic diacritics

    /// The word that a space, a punctuation mark or Return typed at `end` finishes, and where it
    /// is: what `add_diacritics` is given once that's typed.
    fn word_finished_at(&self, end: usize) -> Option<(String, Range<usize>)> {
        let range = word_finished_at(&self.content, end)?;
        Some((self.content[range.clone()].to_string(), range))
    }

    /// Tab, ⇧Tab or Return leaving the field (compose's `next_field`): the word being typed at
    /// the cursor is finished, as a space would finish it, and gets its diacritics. Only a word
    /// just typed (not one the cursor is merely at the end of), and only up to the cursor.
    pub fn finish_word(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cursor = self.cursor_offset();
        if !self.selected_range.is_empty()
            || self.typing_offset != Some(cursor)
            || self.content[cursor..]
                .chars()
                .next()
                .is_some_and(char::is_alphanumeric)
        {
            return;
        }
        if let Some(word) = self.word_finished_at(cursor) {
            self.add_diacritics(word, window, cx);
        }
    }

    /// Puts the diacritics on `word`, just finished, if they're on (Settings), the word is still
    /// where it was and misspelled (learned and ignored words aren't), it isn't monospaced or a
    /// link, and it's clearly one word but for them (see `Spelling::diacritics_fix`). That's a
    /// step of its own to undo: ⌘Z takes them off again, and leaves the space, punctuation mark
    /// or Return that finished the word.
    fn add_diacritics(
        &mut self,
        (word, range): (String, Range<usize>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Autoformatting (`- ` starting a list) may have changed the text before the cursor.
        if !self.spellcheck
            || self.read_only
            || !spelling::adds_diacritics(cx)
            || self.content.get(range.clone()) != Some(word.as_str())
            || self.spans.iter().any(|span| {
                matches!(span.style, rich::Style::Mono | rich::Style::Link(_))
                    && span.range.start < range.end
                    && range.start < span.range.end
            })
        {
            return;
        }
        let Some(fixed) = cx
            .try_global::<Spelling>()
            .and_then(|spelling| spelling.diacritics_fix(self.language, &word))
        else {
            return;
        };
        crate::debug_log(format_args!("added diacritics: {word} → {fixed}"));
        let (selection, reversed) = (self.selected_range.clone(), self.selection_reversed);
        let typing_styles = self.typing_styles.take();
        self.replace_word(range.clone(), &fixed, window, cx);
        self.typing_styles = typing_styles;
        let shift = |offset: usize| {
            if offset >= range.end {
                offset - range.len() + fixed.len()
            } else {
                offset
            }
        };
        self.selected_range = shift(selection.start)..shift(selection.end);
        self.selection_reversed = reversed;
        window.notify_text_selection_changed(&self.focus_handle);
    }

    /// Puts `text` in place of the word at `range`, as it looks: with the styles over all of it
    /// (bold, say, and a link), not those of what's before it, which is what's typed there.
    fn replace_word(
        &mut self,
        range: Range<usize>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let over =
            |span: &&rich::Span| span.range.start <= range.start && range.end <= span.range.end;
        let styles = (self.spans.iter().filter(over)).map(|span| span.style.clone());
        self.typing_styles = Some(styles.collect());
        self.edit(range, text, EditKind::Other, window, cx);
        self.typing_styles = None;
    }

    // MARK: Spelling

    /// Re-checks the text if anything it depends on changed. Runs right after every edit (so the
    /// ranges never go stale) and on render (dictionaries loaded, a word was learned elsewhere).
    fn refresh_spelling(&mut self, cx: &mut Context<Self>) {
        if !self.spellcheck {
            return;
        }
        let Some(spelling) = cx.try_global::<Spelling>() else {
            return;
        };
        let key = SpellKey {
            content_version: self.content_version,
            language: self.language,
            spelling_generation: spelling.generation(),
            typing_offset: self.typing_offset,
        };
        if self.spell_key.as_ref() == Some(&key) {
            return;
        }
        // Looked up in another language, or before a word was learned: not to go by.
        let same_words = self.spell_key.as_ref().is_some_and(|before| {
            before.language == key.language && before.spelling_generation == key.spelling_generation
        });
        if !same_words {
            self.checked_words.clear();
        }
        let being_typed = (self.typing_offset).filter(|_| self.selected_range.is_empty());
        let mut misspelled = words_to_check(&self.content);
        misspelled.retain(|range| {
            if Some(range.end) == being_typed {
                return false;
            }
            let word = &self.content[range.clone()];
            let correct = self.checked_words.get(word).copied().unwrap_or_else(|| {
                let correct = spelling.is_correct(self.language, word);
                self.checked_words.insert(word.to_string(), correct);
                correct
            });
            !correct
        });
        self.misspelled = misspelled;
        self.spell_key = Some(key);
    }

    /// The misspelled word whose menu is open (from ⌘S or a right-click), if one is.
    pub fn spelling_menu_word(&self) -> Option<Range<usize>> {
        let misspelling = self.context_menu.as_ref()?.misspelling.as_ref()?;
        Some(misspelling.range.clone())
    }

    /// Every misspelled word, including the one being typed: what ⌘S goes through.
    pub fn misspellings(&self, cx: &App) -> Vec<Range<usize>> {
        let Some(spelling) = cx.try_global::<Spelling>().filter(|_| self.spellcheck) else {
            return Vec::new();
        };
        let mut words = words_to_check(&self.content);
        words.retain(|range| !spelling.is_correct(self.language, &self.content[range.clone()]));
        words
    }

    pub fn revision(&self) -> usize {
        self.revision
    }

    /// Selects a misspelled word and opens its menu underneath it (⌘S).
    pub fn open_spelling_menu(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.goal_x = None;
        self.move_to(range.start, window, cx);
        self.select_to(range.end, window, cx);
        self.context_menu = Some(self.spelling_menu(MenuAnchor::Text(range.start), range, cx));
        cx.notify();
    }

    /// A short message under the cursor, closed by the next key or click.
    pub fn show_notice(&mut self, notice: &'static str, cx: &mut Context<Self>) {
        self.context_menu = Some(ContextMenu {
            anchor: MenuAnchor::Text(self.cursor_offset()),
            misspelling: None,
            notice: Some(notice),
            read_only: None,
            _suggestions_task: None,
        });
        cx.notify();
    }

    pub fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.context_menu.take().is_some() {
            cx.notify();
        }
    }

    /// A menu for the misspelled word at `range`; its suggestions arrive in the background.
    fn spelling_menu(
        &self,
        anchor: MenuAnchor,
        range: Range<usize>,
        cx: &mut Context<Self>,
    ) -> ContextMenu {
        let word = self
            .content
            .get(range.clone())
            .unwrap_or_default()
            .to_string();
        let suggestions = Spelling::suggest(cx, self.language, word.clone());
        let task = cx.spawn({
            let word = word.clone();
            async move |this, cx| {
                let suggestions = suggestions.await;
                this.update(cx, |this, cx| {
                    if let Some(misspelling) = this
                        .context_menu
                        .as_mut()
                        .and_then(|menu| menu.misspelling.as_mut())
                        .filter(|misspelling| misspelling.word == word)
                    {
                        misspelling.suggestions = Some(suggestions);
                        cx.notify();
                    }
                })
                .ok();
            }
        });
        ContextMenu {
            anchor,
            misspelling: Some(Misspelling {
                range,
                word,
                suggestions: None,
            }),
            notice: None,
            read_only: None,
            _suggestions_task: Some(task),
        }
    }

    fn on_right_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only {
            self.hide_link_tip(cx);
            return self.open_read_only_menu(event.position, window, cx);
        }
        window.focus(&self.focus_handle, cx);
        let offset = self.place_for_mouse_position(event.position).0;
        let misspelled = self
            .misspelled
            .iter()
            .find(|range| range.start <= offset && offset <= range.end)
            .cloned();

        let anchor = MenuAnchor::Mouse(event.position);
        let menu = if let Some(range) = misspelled {
            self.move_to(range.start, window, cx);
            self.select_to(range.end, window, cx);
            self.spelling_menu(anchor, range, cx)
        } else {
            if !(self.selected_range.start <= offset && offset <= self.selected_range.end) {
                self.move_to(offset, window, cx);
            }
            ContextMenu {
                anchor,
                misspelling: None,
                notice: None,
                read_only: None,
                _suggestions_task: None,
            }
        };
        self.context_menu = Some(menu);
        cx.notify();
    }

    /// A right-click in read-only text: on an image drawn there (loaded, not a chip), its menu
    /// (`ImageChoice`); on a link (`link_under`) to the web or a mail address, Copy URL; anywhere
    /// else, nothing. At the mouse.
    fn open_read_only_menu(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let image = (self.drawn_image_at(position))
            .and_then(|source| Some((self.pictures.get(&source)?.clone(), source)));
        let on = match image {
            Some((request, source)) => MenuOn::Image {
                square: self.square_size(&source),
                source,
                request,
            },
            None => match self.link_under(position) {
                Some(url) if rich::external_link(&url) => MenuOn::Link(url),
                _ => return,
            },
        };
        cx.stop_propagation();
        window.focus(&self.focus_handle, cx);
        match &on {
            MenuOn::Image { source, .. } => crate::debug_log(format_args!(
                "opened the menu of image {}",
                images::short(source)
            )),
            MenuOn::Link(url) => crate::debug_log(format_args!("opened the menu of link {url}")),
        }
        // Any key closes it, in this window, and goes no further.
        let field = cx.entity().downgrade();
        let window_id = window.window_handle().window_id();
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            let alone = matches!(
                event.keystroke.key.as_str(),
                "shift" | "control" | "alt" | "platform" | "function"
            );
            if window.window_handle().window_id() != window_id || alone {
                return;
            }
            let Some(field) = field.upgrade() else {
                return;
            };
            cx.stop_propagation();
            field.update(cx, |field, cx| field.close_read_only_menu(cx));
        });
        self.context_menu = Some(ContextMenu {
            anchor: MenuAnchor::Mouse(position),
            misspelling: None,
            notice: None,
            read_only: Some(ReadOnlyMenu { on, _keys: keys }),
            _suggestions_task: None,
        });
        cx.notify();
    }

    /// Closes an image's or a link's menu, if one's open: `closed the link menu`.
    fn close_read_only_menu(&mut self, cx: &mut Context<Self>) {
        let menu = self.context_menu.take_if(|menu| menu.read_only.is_some());
        if let Some(menu) = menu.and_then(|menu| menu.read_only) {
            crate::debug_log(format_args!("closed the {} menu", menu.on.what()));
            cx.notify();
        }
    }

    /// What an image's or a link's menu is for, taken as an item's picked: the menu closes.
    fn take_read_only_menu(&mut self) -> Option<MenuOn> {
        let menu = self.context_menu.take_if(|menu| menu.read_only.is_some())?;
        Some(menu.read_only?.on)
    }

    /// An item picked in an image's menu: it closes, and the field says what was picked.
    fn choose_image(&mut self, choice: ImageChoice, cx: &mut Context<Self>) {
        let Some(MenuOn::Image {
            source,
            request,
            square,
        }) = self.take_read_only_menu()
        else {
            return;
        };
        crate::debug_log(format_args!(
            "image menu: {} image {}",
            choice.code(),
            images::short(&source)
        ));
        cx.emit(TextFieldEvent::ImageChosen {
            source,
            request,
            choice,
            square,
        });
        cx.notify();
    }

    /// Copy URL, picked in a link's menu: it closes, and the link's URL is on the pasteboard, as
    /// it's written in the message (`mailto:` too).
    fn copy_link(&mut self, cx: &mut Context<Self>) {
        let Some(MenuOn::Link(url)) = self.take_read_only_menu() else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
        crate::debug_log(format_args!("copied link {url}"));
        cx.notify();
    }

    /// How big image `source` is, loaded, if it's square (`rich::is_square`) and no bigger than
    /// `rich::MOST_SMALL_SQUARE`: its longer side as it shows (`pictures::size_of`), in pixels,
    /// rounded up.
    fn square_size(&self, source: &str) -> Option<u32> {
        let Some(PictureState::Loaded(loaded)) = self.picture_states.get(source) else {
            return None;
        };
        let picture = (self.spans.iter()).find_map(|span| match &span.style {
            rich::Style::Image(picture) if picture.source == source => Some(picture),
            _ => None,
        })?;
        let shown = pictures::size_of(picture, Some(loaded.natural))?;
        let (width, height) = (shown.width.as_f32(), shown.height.as_f32());
        let side = width.max(height).ceil() as u32;
        (rich::is_square(width, height) && side <= rich::MOST_SMALL_SQUARE).then_some(side)
    }

    /// The source of the image drawn under `position` (in the window), loaded: as it was drawn
    /// last.
    fn drawn_image_at(&self, position: Point<Pixels>) -> Option<String> {
        let layout = self.layout.as_ref()?;
        let at = position - layout.text_origin;
        images_to_paint(layout)
            .into_iter()
            .find(|(image, bounds)| image.image.is_some() && bounds.contains(&at))
            .map(|(image, _)| image.source.clone())
            .filter(|source| self.pictures.contains_key(source))
    }

    /// While a spelling menu is open, some keys pick from it instead of typing: 1–9 on the number
    /// row a suggestion, L learns the word and I ignores it. (Not key bindings: they'd only match
    /// the digit characters, which the number row doesn't type on layouts like Slovak.)
    ///
    /// In a rich text field, the formatting shortcuts on the number row are read here too, for the
    /// same reason.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key_equivalents = crate::keys::key_equivalents(cx);
        if self.spelling_menu_word().is_none() {
            if self.rich
                && !self.read_only
                && let Some(format) = format_key(&event.keystroke, key_equivalents)
            {
                cx.stop_propagation();
                self.apply(format, window, cx);
            }
            return;
        }
        let Some(key) = menu_key(&event.keystroke, key_equivalents) else {
            return;
        };
        cx.stop_propagation();
        match key {
            MenuKey::Learn => self.learn_misspelling(cx),
            MenuKey::Ignore => self.ignore_misspelling(cx),
            // The whole number row belongs to the menu, but there's no suggestion on 0.
            MenuKey::Digit(0) => {}
            MenuKey::Digit(digit) => self.apply_suggestion(digit - 1, window, cx),
        }
    }

    fn apply_suggestion(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        // A number with no suggestion (or pressed before they've arrived) does nothing.
        let Some(replacement) = self
            .context_menu
            .as_ref()
            .and_then(|menu| menu.misspelling.as_ref()?.suggestions.as_ref()?.get(index))
            .cloned()
        else {
            return;
        };
        let Some(menu) = self.context_menu.take() else {
            return;
        };
        let Some(misspelling) = menu.misspelling else {
            return;
        };
        // The text may have changed while the menu was open.
        if self.content.get(misspelling.range.clone()) == Some(misspelling.word.as_str()) {
            self.replace_word(misspelling.range.clone(), &replacement, window, cx);
            resolved(menu.anchor, misspelling.range, replacement.len(), cx);
        }
        cx.notify();
    }

    /// Ignore Spelling: the word isn't marked in any message, whatever its language.
    fn ignore_misspelling(&mut self, cx: &mut Context<Self>) {
        self.add_misspelling_to(WordList::Ignored, cx);
    }

    /// Learn Spelling: the word is correct in every message in this language.
    fn learn_misspelling(&mut self, cx: &mut Context<Self>) {
        self.add_misspelling_to(WordList::Learned(self.language), cx);
    }

    fn add_misspelling_to(&mut self, list: WordList, cx: &mut Context<Self>) {
        if let Some(menu) = self.context_menu.take()
            && let Some(misspelling) = menu.misspelling
        {
            Spelling::add(cx, list, misspelling.word);
            let len = misspelling.range.len();
            resolved(menu.anchor, misspelling.range, len, cx);
        }
        self.refresh_spelling(cx);
        cx.notify();
    }

    fn dismiss_menu(&mut self, _: &DismissMenu, window: &mut Window, cx: &mut Context<Self>) {
        if self.context_menu.take().is_some() {
            cx.notify();
        } else if self.link_popup.is_some() {
            self.close_link_popup(window, cx);
        } else {
            cx.propagate();
        }
    }

    /// The link popup (`LinkPopup`), under the words it links (over them at the window's
    /// bottom), from where they start: the URL's field, then the X. While its field has the
    /// keyboard, Return and Escape are its own, and the text's keys don't reach the text (⌘B,
    /// Tab, a ⌘ key of the number row): the field is inside the text, as gpui sees it.
    fn render_link_popup(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let popup = self.link_popup.as_ref()?;
        let layout = self.layout.as_ref()?;
        let rects = layout.selection_rects(popup.range.clone());
        let first = *rects.first()?;
        let all = rects.iter().fold(first, |all, rect| all.union(rect));
        let target = Bounds::from_corners(
            point(first.left(), all.top()),
            point(first.left(), all.bottom()),
        ) + layout.text_origin;
        let shake = (popup.shook)
            .map(|shook| crate::now(cx).saturating_duration_since(shook))
            .filter(|shaking| *shaking < crate::shake::DURATION)
            .map_or(0., |shaking| {
                window.request_animation_frame();
                crate::shake::at(shaking)
            });
        let theme = theme(cx);
        let field = div()
            .w(px(LINK_FIELD_WIDTH))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(7.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.sheet)
            .text_size(theme::ui_px(14.))
            .line_height(theme::ui_px(20.))
            .child(popup.input.clone());
        let remove = div()
            .id("link popup remove")
            .flex_none()
            .p(px(5.))
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|style| style.bg(theme.hover))
            .tooltip(crate::ui::tooltip_text("Remove the link"))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.remove_link(window, cx)))
            .child(crate::ui::icon("icons/x.svg", 14., theme.icon));
        let panel =
            div()
                .key_context("LinkPopup")
                .occlude()
                .ml(px(shake))
                .flex()
                .items_center()
                .gap(px(6.))
                .p(px(6.))
                .bg(theme.surface)
                .rounded(px(9.))
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .font_family(theme::SANS)
                .text_color(theme.text)
                .on_action(
                    cx.listener(|this, _: &Newline, window, cx| this.apply_link_popup(window, cx)),
                )
                .on_action(cx.listener(|this, _: &DismissMenu, window, cx| {
                    this.close_link_popup(window, cx)
                }))
                // What its field doesn't take stops here, not going on to the text around it.
                .on_action(|_: &ToggleLink, _, _| {})
                .on_action(|_: &ToggleBold, _, _| {})
                .on_action(|_: &ToggleItalic, _, _| {})
                .on_action(|_: &ToggleCode, _, _| {})
                .on_action(|_: &ToggleStrikethrough, _, _| {})
                .on_action(|_: &Indent, _, _| {})
                .on_action(|_: &Outdent, _, _| {})
                .on_key_down(|event: &KeyDownEvent, _, cx| {
                    if event.keystroke.modifiers.platform {
                        cx.stop_propagation();
                    }
                })
                // A click on it keeps the keyboard where it is; one elsewhere closes it.
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    this.close_link_popup(window, cx)
                }))
                .child(placed_div(field, "link popup field"))
                .child(placed(remove, "link popup remove".to_string()));
        Some(
            deferred(
                anchored()
                    .attach(target, gpui::Anchor::BottomLeft)
                    .offset(point(px(-6.), px(6.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(panel),
            )
            .priority(crate::ui::layer::MENUS),
        )
    }

    /// The URL of the link the mouse is on, once it shows (`LinkTip`): under its row, right of
    /// the mouse, kept in the window. The mouse goes through it, to the text under it.
    fn render_link_tip(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let tip = self.link_tip.as_ref().filter(|tip| tip.shown)?;
        Some(
            deferred(
                anchored()
                    .attach(tip.row, gpui::Anchor::BottomLeft)
                    .offset(LINK_TIP_OFFSET)
                    .snap_to_window_with_margin(px(8.))
                    .child(crate::ui::url_tip(tip.url.clone().into(), cx)),
            )
            .priority(crate::ui::layer::MENUS),
        )
    }

    fn render_context_menu(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let menu = self.context_menu.as_ref()?;
        let position = match menu.anchor {
            MenuAnchor::Mouse(position) => position,
            MenuAnchor::Text(offset) => {
                let layout = self.layout.as_ref()?;
                layout.text_origin
                    + layout.position_for_offset(offset)
                    + point(px(-10.), layout.row_height_at(offset))
            }
        };
        let mut items: Vec<AnyElement> = Vec::new();
        let colors = MenuColors::new(cx);
        if let Some(notice) = menu.notice {
            items.push(menu_label(notice, false, &colors));
        }

        // An image's or a link's: its items alone, each where the tests can click it (`image
        // menu: save to downloads`, `link menu: copy url`).
        match menu.read_only.as_ref().map(|menu| &menu.on) {
            Some(MenuOn::Image { square, .. }) => {
                // Ignore Images This Size and Smaller only on a square one.
                let choices = (ImageChoice::ALL.into_iter())
                    .filter(|choice| *choice != ImageChoice::IgnoreSize || square.is_some());
                items.extend(choices.map(|choice| {
                    let item = menu_item(choice.code(), None, choice.label(), true, &colors)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.choose_image(choice, cx)
                        }));
                    placed(item, format!("image menu: {}", choice.code()))
                }));
            }
            Some(MenuOn::Link(_)) => {
                let item = menu_item("copy url", None, "Copy URL", true, &colors)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.copy_link(cx)));
                items.push(placed(item, "link menu: copy url".to_string()));
            }
            None => {}
        }

        // With a misspelling, every row has a column for its key (1–9, I, L) so the labels line up.
        let numbered = menu.misspelling.is_some();
        if let Some(misspelling) = &menu.misspelling {
            match &misspelling.suggestions {
                None => items.push(menu_label("Looking for suggestions…", true, &colors)),
                Some(suggestions) if suggestions.is_empty() => {
                    items.push(menu_label("No Guesses Found", true, &colors))
                }
                Some(suggestions) => {
                    for (index, suggestion) in suggestions.iter().take(MAX_SUGGESTIONS).enumerate()
                    {
                        items.push(
                            menu_item(
                                ("suggestion", index),
                                Some(DIGITS[index + 1]),
                                suggestion.clone(),
                                true,
                                &colors,
                            )
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.apply_suggestion(index, window, cx)
                            }))
                            .into_any_element(),
                        );
                    }
                }
            }
            items.push(menu_separator(&colors));
            items.push(
                menu_item("ignore", Some("I"), "Ignore Spelling", true, &colors)
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.ignore_misspelling(cx)),
                    )
                    .into_any_element(),
            );
            items.push(
                menu_item("learn", Some("L"), "Learn Spelling", true, &colors)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.learn_misspelling(cx)))
                    .into_any_element(),
            );
        }

        if menu.read_only.is_none()
            && let MenuAnchor::Mouse(_) = menu.anchor
        {
            if numbered {
                items.push(menu_separator(&colors));
            }
            let key = numbered.then_some("");
            let has_selection = !self.selected_range.is_empty();
            let close_and = |action: fn(&mut Self, &mut Window, &mut Context<Self>)| {
                cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
                    this.context_menu = None;
                    action(this, window, cx);
                })
            };
            items.push(
                menu_item("cut", key, "Cut", has_selection, &colors)
                    .when(has_selection, |item| {
                        item.on_click(close_and(|this, window, cx| this.cut(&Cut, window, cx)))
                    })
                    .into_any_element(),
            );
            items.push(
                menu_item("copy", key, "Copy", has_selection, &colors)
                    .when(has_selection, |item| {
                        item.on_click(close_and(|this, window, cx| this.copy(&Copy, window, cx)))
                    })
                    .into_any_element(),
            );
            items.push(
                menu_item("paste", key, "Paste", true, &colors)
                    // As ⌘V: what the field's in may take what's copied itself (files).
                    .on_click(close_and(|this, window, cx| {
                        window.focus(&this.focus_handle, cx);
                        window.dispatch_action(Box::new(Paste), cx);
                    }))
                    .into_any_element(),
            );
        }

        Some(
            deferred(
                anchored()
                    .position(position)
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        theme::menu_panel(cx)
                            .min_w(px(if menu.notice.is_some() { 0. } else { 220. }))
                            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                this.close_read_only_menu(cx);
                                this.context_menu = None;
                                cx.notify();
                            }))
                            .children(items),
                    ),
            )
            .priority(crate::ui::layer::MENUS),
        )
    }
}

const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];

#[derive(Clone, Copy)]
struct MenuColors {
    text: Hsla,
    disabled: Hsla,
    accent: Hsla,
    accent_text: Hsla,
    separator: Hsla,
}

impl MenuColors {
    fn new(cx: &App) -> Self {
        let theme = theme(cx);
        Self {
            text: theme.text,
            disabled: theme.disabled,
            accent: theme.accent,
            accent_text: theme.accent_text,
            separator: theme.separator,
        }
    }
}

/// Width of the column on the left of a spelling menu that shows each row's key.
const KEY_COLUMN: f32 = 18.;

/// A menu row. `key` adds the key column: the key that picks the row, or `Some("")` for none.
fn menu_item(
    id: impl Into<ElementId>,
    key: Option<&'static str>,
    label: impl Into<SharedString>,
    enabled: bool,
    colors: &MenuColors,
) -> gpui::Stateful<gpui::Div> {
    let colors = *colors;
    div()
        .id(id)
        .group("menu-item")
        .flex()
        .px_2()
        .py(px(3.))
        .rounded(px(5.))
        .text_color(if enabled {
            colors.text
        } else {
            colors.disabled
        })
        .when(enabled, |item| {
            item.cursor_pointer()
                .hover(move |style| style.bg(colors.accent).text_color(colors.accent_text))
        })
        .children(key.map(|key| {
            div()
                .w(px(KEY_COLUMN))
                .flex_none()
                .font_weight(gpui::FontWeight::NORMAL)
                .text_color(colors.disabled)
                .group_hover("menu-item", move |style| {
                    style.text_color(colors.accent_text.opacity(0.75))
                })
                .child(key)
        }))
        .child(label.into())
}

/// A menu row that logs where it's drawn, as `what`, for the tests to click.
fn placed(item: gpui::Stateful<gpui::Div>, what: String) -> AnyElement {
    let at = gpui::canvas(
        move |bounds, _, _| crate::layout::log_position(what, bounds.center()),
        |_, _, _, _| {},
    );
    (item.relative())
        .child(at.absolute().top_0().left_0().size_full())
        .into_any_element()
}

/// `placed` for a box with no id.
fn placed_div(item: gpui::Div, what: &'static str) -> AnyElement {
    let at = gpui::canvas(
        move |bounds, _, _| crate::layout::log_position(what.to_string(), bounds.center()),
        |_, _, _, _| {},
    );
    (item.relative())
        .child(at.absolute().top_0().left_0().size_full())
        .into_any_element()
}

fn menu_label(label: &'static str, indented: bool, colors: &MenuColors) -> AnyElement {
    div()
        .px_2()
        .py(px(3.))
        .when(indented, |label| label.pl(px(8. + KEY_COLUMN)))
        .text_color(colors.disabled)
        .child(label)
        .into_any_element()
}

fn menu_separator(colors: &MenuColors) -> AnyElement {
    div()
        .my_1()
        .mx_2()
        .h(px(1.))
        .bg(colors.separator)
        .into_any_element()
}

// MARK: Platform text input (typing, IME, dictation, accent menu)

impl TextField {
    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;
        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }
        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        self.content[..offset.min(self.content.len())]
            .encode_utf16()
            .count()
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }
}

/// Off screen, text being composed (a dead key's `´`), as macOS's text system gives it.
#[cfg(feature = "ui-tests")]
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = text_field, no_json)]
pub struct ComposeText(pub String);

#[cfg(feature = "ui-tests")]
impl TextField {
    fn compose_text(&mut self, text: &ComposeText, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_and_mark_text_in_range(None, &text.0, None, window, cx);
    }
}

impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        self.selection_changed(window, cx);
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        // A space or punctuation mark typed at the cursor (not one that ends a composition)
        // finishes the word before it.
        let finished = (range.is_empty() && self.marked_range.is_none() && ends_word(new_text))
            .then(|| self.word_finished_at(range.start))
            .flatten();
        self.edit(range, new_text, EditKind::Typing, window, cx);
        if let Some(word) = finished {
            self.add_diacritics(word, window, cx);
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        self.edit(range.clone(), new_text, EditKind::Typing, window, cx);
        if !new_text.is_empty() {
            self.marked_range = Some(range.start..range.start + new_text.len());
        }
        let insertion_start_utf16 = self.offset_to_utf16(range.start);
        let inserted_length_utf16 = new_text.encode_utf16().count();
        if let Some(selected) = new_selected_range_utf16 {
            self.selected_range = self.range_from_utf16(
                &(insertion_start_utf16 + selected.start.min(inserted_length_utf16)
                    ..insertion_start_utf16 + selected.end.min(inserted_length_utf16)),
            );
        }
        // Composing text (e.g. a dead key) isn't a word to check yet.
        self.typing_offset = Some(self.selected_range.end);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.layout.as_ref()?;
        let range = self.range_from_utf16(&range_utf16);
        let start = layout.position_for_offset(range.start);
        let end = layout.position_for_offset(range.end);
        let end_x = if end.y == start.y { end.x } else { start.x };
        Some(Bounds::from_corners(
            layout.text_origin + start,
            layout.text_origin + point(end_x, start.y + layout.row_height_at(range.start)),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        let Some(layout) = self.layout.as_ref() else {
            return Vec::new();
        };
        let range = self.range_from_utf16(&range_utf16);
        layout
            .selection_rects(range)
            .into_iter()
            .map(|rect| rect + layout.text_origin)
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let layout = self.layout.as_ref()?;
        let offset = layout.offset_for_position(point - layout.text_origin);
        Some(self.offset_to_utf16(offset))
    }
}

// MARK: Layout

/// The shaped text from the last paint, one entry per hard line ("\n"-separated).
struct FieldLayout {
    lines: Vec<HardLine>,
    /// Window position of the text's top-left corner (shifted left when a single-line field scrolls).
    text_origin: Point<Pixels>,
    total_height: Pixels,
    /// The images drawn among text, in the room the text makes for them.
    inline: Vec<DrawnImage>,
}

/// An image drawn (`pictures.rs`): in a figure, a paragraph of images alone, or among text.
struct DrawnImage {
    /// Its character and alt text.
    range: Range<usize>,
    source: String,
    /// `None` while it loads.
    image: Option<Arc<RenderImage>>,
    /// In a figure, its box, from the line's top left, right of its indent. Among text, how big
    /// it shows at most (its room in the text may make it smaller), from nowhere.
    bounds: Bounds<Pixels>,
}

/// Between the images of a figure, side by side and one row under another.
const FIGURE_GAP: f32 = 6.;

/// A line of text (a paragraph of rich text), shaped on its own so a heading can be larger than
/// the text around it. A table's row is in pieces, a cell each, in their columns.
struct HardLine {
    start: usize,
    /// In bytes, without the line break.
    len: usize,
    y: Pixels,
    rows: usize,
    line_height: Pixels,
    font_size: Pixels,
    /// Where its text starts: right of a quote's bars, and a list item's marker.
    indent: Pixels,
    /// Its text: one piece, or a table row's cells, left to right.
    pieces: Vec<Piece>,
    /// A list item's bullet or number, and where it starts.
    marker: Option<(ShapedLine, Pixels)>,
    /// How many quotes it's in: a bar for each, left of it.
    bars: u8,
    /// A paragraph of images alone: them, drawn in place of its text (which is shaped, for the
    /// offsets, but not drawn). Its one row is as high as they are.
    figure: Option<Vec<DrawnImage>>,
}

/// A stretch of a line shaped and wrapped together: all of it, or a cell of a table's row.
struct Piece {
    /// In the text.
    start: usize,
    len: usize,
    /// Right of the line's indent.
    x: Pixels,
    /// The room it has: what's left of the field after the indent, or its column.
    width: Pixels,
    wrapped: WrappedLine,
    align: TextAlign,
    /// How far right of `x` each row starts, centered or aligned right; empty for left.
    shifts: Vec<Pixels>,
}

impl Piece {
    fn end(&self) -> usize {
        self.start + self.len
    }

    fn shift(&self, row: usize) -> Pixels {
        self.shifts.get(row).copied().unwrap_or_default()
    }

    /// Where a row (one but the last of a selection) ends, right of `x`.
    fn row_end(&self, row: usize) -> Pixels {
        match self.align {
            TextAlign::Center => self.width - self.shift(row),
            _ => self.width,
        }
    }

    fn rows(&self) -> usize {
        self.wrapped.wrap_boundaries().len() + 1
    }
}

impl HardLine {
    /// In a figure, where `offset` is, from the text's origin: at the top left of its image, or
    /// the top right of the one before it.
    fn figure_position(&self, figure: &[DrawnImage], offset: usize) -> Point<Pixels> {
        let origin = point(self.indent, self.y);
        match figure
            .iter()
            .rev()
            .find(|image| image.range.start <= offset)
        {
            Some(image) if offset < image.range.end => origin + image.bounds.origin,
            Some(image) => origin + image.bounds.top_right(),
            None => origin,
        }
    }

    /// In a figure, the offset at `position` (from the text's origin): an image's start, on it;
    /// beside or under images, the end of the last before it; above them all, the start.
    fn figure_offset(&self, figure: &[DrawnImage], position: Point<Pixels>) -> usize {
        let local = position - point(self.indent, self.y);
        if let Some(image) = figure.iter().find(|image| image.bounds.contains(&local)) {
            return image.range.start;
        }
        (figure.iter().rev())
            .find(|image| image.bounds.left() <= local.x && image.bounds.top() <= local.y)
            .map_or(self.start, |image| image.range.end)
    }

    /// The piece `offset` is in: the last one starting at or before it.
    fn piece_for_offset(&self, offset: usize) -> &Piece {
        self.pieces
            .iter()
            .rev()
            .find(|piece| piece.start <= offset)
            .unwrap_or(&self.pieces[0])
    }

    /// As wide as its text needs: its indent, and its last piece's end (a figure's images).
    fn natural_width(&self) -> Pixels {
        if let Some(figure) = &self.figure {
            let right = (figure.iter())
                .map(|image| image.bounds.right())
                .fold(px(0.), Pixels::max);
            return self.indent + right;
        }
        self.pieces
            .iter()
            .map(|piece| match self.pieces.len() {
                1 => piece.x + piece.wrapped.width(),
                _ => piece.x + piece.width,
            })
            .fold(px(0.), Pixels::max)
            + self.indent
    }
}

/// Where each row of `wrapped` starts, aligned in `room`: for the center, half of what's left
/// of it, for the right, all of it. (As gpui aligns a row when it paints it: from the x of the
/// glyph it wraps at to the next one's.)
fn align_shifts(wrapped: &WrappedLine, room: Pixels, align: TextAlign) -> Vec<Pixels> {
    if align == TextAlign::Left {
        return Vec::new();
    }
    let layout = &wrapped.unwrapped_layout;
    let mut start = px(0.);
    wrapped
        .wrap_boundaries()
        .iter()
        .map(|boundary| {
            layout.runs[boundary.run_ix].glyphs[boundary.glyph_ix]
                .position
                .x
        })
        .chain([layout.width])
        .map(|end| {
            let left = room - (end - start);
            start = end;
            match align {
                TextAlign::Center => left / 2.,
                _ => left,
            }
        })
        .collect()
}

impl FieldLayout {
    fn line_for_offset(&self, offset: usize) -> &HardLine {
        self.lines
            .iter()
            .rev()
            .find(|line| line.start <= offset)
            .unwrap_or(&self.lines[0])
    }

    /// The height of the row `offset` is on.
    fn row_height_at(&self, offset: usize) -> Pixels {
        self.line_for_offset(offset).line_height
    }

    /// The box of the image drawn in a figure at `offset`, from the text's origin.
    fn figure_image_at(&self, offset: usize) -> Option<Bounds<Pixels>> {
        let line = self.line_for_offset(offset);
        let image = (line.figure.as_ref()?.iter())
            .find(|image| image.range.start <= offset && offset < image.range.end)?;
        Some(image.bounds + point(line.indent, line.y))
    }

    /// Position relative to the text origin. An offset where a row wraps is at the start of
    /// the row it begins.
    fn position_for_offset(&self, offset: usize) -> Point<Pixels> {
        self.position(offset, false)
    }

    /// Position relative to the text origin. `upstream` puts an offset where a row wraps at the
    /// end of the row above instead (see `TextField::cursor_upstream`).
    fn position(&self, offset: usize, upstream: bool) -> Point<Pixels> {
        let line = self.line_for_offset(offset);
        if let Some(figure) = &line.figure {
            return line.figure_position(figure, offset);
        }
        let piece = line.piece_for_offset(offset);
        let index = offset.saturating_sub(piece.start).min(piece.len);
        let line_height = line.line_height;
        // gpui gives an index where a row wraps the end of the row above.
        let mut position = piece
            .wrapped
            .position_for_index(index, line_height)
            .unwrap_or_default();
        let next_row = position.y + line_height;
        if !upstream && next_row < line_height * piece.rows() as f32 {
            let next_row_start = match piece.wrapped.closest_index_for_position(
                point(px(-1.), next_row + line_height / 2.),
                line_height,
            ) {
                Ok(index) | Err(index) => index,
            };
            if next_row_start == index {
                position = point(px(0.), next_row);
            }
        }
        let row = (position.y / line_height).round() as usize;
        point(
            line.indent + piece.x + piece.shift(row) + position.x,
            line.y + position.y,
        )
    }

    /// The offset closest to a position, and whether a cursor there belongs at the end of the
    /// row above (the position is past the end of a row that wraps).
    fn place_for_position(&self, position: Point<Pixels>) -> (usize, bool) {
        let offset = self.offset_for_position(position);
        (offset, self.position_for_offset(offset).y > position.y)
    }

    /// Text offset closest to a position relative to the text origin.
    fn offset_for_position(&self, position: Point<Pixels>) -> usize {
        let line = self
            .lines
            .iter()
            .find(|line| position.y < line.y + line.line_height * line.rows as f32)
            .unwrap_or_else(|| self.lines.last().unwrap());
        if let Some(figure) = &line.figure {
            return line.figure_offset(figure, position);
        }
        let x = position.x - line.indent;
        let piece = line
            .pieces
            .iter()
            .rev()
            .find(|piece| piece.x <= x)
            .unwrap_or(&line.pieces[0]);
        let max_y = line.line_height * piece.rows() as f32 - px(1.);
        let y = (position.y - line.y).clamp(px(0.), max_y);
        let row = (y / line.line_height).floor() as usize;
        let x = x - piece.x - piece.shift(row);
        let index = match piece
            .wrapped
            .closest_index_for_position(point(x, y), line.line_height)
        {
            Ok(index) | Err(index) => index,
        };
        piece.start + index.min(piece.len)
    }

    /// Highlight rectangles for a selection, relative to the text origin.
    fn selection_rects(&self, range: Range<usize>) -> Vec<Bounds<Pixels>> {
        let mut rects = Vec::new();
        for line in &self.lines {
            let line_end = line.start + line.len;
            if range.end < line.start || range.start > line_end {
                continue;
            }
            if let Some(figure) = &line.figure {
                let origin = point(line.indent, line.y);
                rects.extend(
                    (figure.iter())
                        .filter(|image| {
                            range.start < image.range.end && image.range.start < range.end
                        })
                        .map(|image| image.bounds + origin),
                );
                continue;
            }
            let line_height = line.line_height;
            for (number, piece) in line.pieces.iter().enumerate() {
                if range.end < piece.start || range.start > piece.end() {
                    continue;
                }
                let start = self.position_for_offset(range.start.max(piece.start));
                let mut end = self.position_for_offset(range.end.min(piece.end()));
                if range.end > piece.end() {
                    // The selected line break, or tab to the next cell.
                    let last = number + 1 == line.pieces.len();
                    end.x += if last { px(6.) } else { px(3.) };
                }
                let first_row = ((start.y - line.y) / line_height).round() as usize;
                let last_row = ((end.y - line.y) / line_height).round() as usize;
                for row in first_row..=last_row {
                    let top = line.y + line_height * row as f32;
                    let left = if row == first_row {
                        start.x
                    } else {
                        line.indent + piece.x + piece.shift(row)
                    };
                    let right = if row == last_row {
                        end.x
                    } else {
                        line.indent + piece.x + piece.row_end(row)
                    };
                    if right > left {
                        rects.push(Bounds::from_corners(
                            point(left, top),
                            point(right, top + line_height),
                        ));
                    }
                }
            }
        }
        rects
    }
}

/// The look of plain text in the field, from the element's text style.
struct BaseStyle {
    font: Font,
    color: Hsla,
    font_size: Pixels,
    line_height: Pixels,
}

impl BaseStyle {
    fn new(window: &Window) -> Self {
        let text_style = window.text_style();
        Self {
            font: text_style.font(),
            color: text_style.color,
            font_size: text_style.font_size.to_pixels(window.rem_size()),
            line_height: window.line_height(),
        }
    }
}

/// Colors for what rich text and spellchecking add to the text.
struct MarkupColors {
    /// A list item's bullet or number.
    list_marker: Hsla,
    code_background: Hsla,
    misspelling: Hsla,
    /// Muted text (quotes, a note).
    muted: Hsla,
    /// A signature, fainter.
    faint: Hsla,
    /// A link, and the hairline under it.
    link: Hsla,
    link_line: Hsla,
    /// The text of the word found that's gone to, on its strong marker.
    found_text: Hsla,
}

impl MarkupColors {
    fn new(cx: &App) -> Self {
        let theme = theme(cx);
        Self {
            list_marker: theme.secondary_text,
            code_background: theme.hover,
            misspelling: theme.misspelling,
            muted: theme.secondary_text,
            faint: theme.signature,
            link: theme.link,
            link_line: theme.link_line,
            found_text: theme.found_current_text,
        }
    }
}

/// The bar left of a quoted line, and how far its text is indented, for each quote it's in.
const BAR_WIDTH: f32 = 2.;
const BAR_INDENT: f32 = 12.;
/// How far a list item is indented for each level, in ems.
const ITEM_INDENT: f32 = 1.5;

/// How much larger than the text a heading of each level is.
fn heading_scale(level: u8) -> f32 {
    match level {
        1 => 1.45,
        2 => 1.25,
        3 => 1.1,
        _ => 1.,
    }
}

/// A bullet for each level of nesting.
fn bullet(depth: u8) -> char {
    ['•', '◦', '▪'][depth as usize % 3]
}

/// What a stretch of rich text is styled as.
#[derive(Default)]
struct RunStyle {
    bold: bool,
    italic: bool,
    strike: bool,
    mono: bool,
    link: bool,
    /// An image's alt text, with nothing to open.
    image: bool,
}

/// What a field's layout is made of: its lines, their total height, and the images drawn among
/// text.
struct Laid {
    lines: Vec<HardLine>,
    height: Pixels,
    inline: Vec<DrawnImage>,
    /// Where the room left between its lines starts (`TextField::set_gap`), from its top.
    gap_top: Option<Pixels>,
}

/// How big a line's font is: a heading's larger.
fn font_size_of(paragraph: &Paragraph, base: &BaseStyle) -> Pixels {
    match paragraph.kind {
        Kind::Heading(level) => base.font_size * heading_scale(level),
        _ => base.font_size,
    }
}

/// How big an image among text shows at most: its own size, no taller than a line
/// (`pictures::INLINE_HEIGHT`); an em square until it's known.
fn inline_size(shown: Option<Size<Pixels>>, font_size: Pixels) -> Size<Pixels> {
    let most = font_size * pictures::INLINE_HEIGHT;
    match shown {
        Some(shown) if shown.width > px(0.) && shown.height > px(0.) => {
            let height = shown.height.min(most);
            size(shown.width * (height / shown.height), height)
        }
        _ => size(font_size, font_size),
    }
}

/// The text as it's shaped: an image drawn among text as room for it (`pictures::room`), one
/// hidden as nothing (`pictures::nothing`), each as long as it was, so every offset stays.
fn shaped_text(
    field: &TextField,
    images: &[(Range<usize>, &rich::Picture, Shown)],
    base: &BaseStyle,
    text_system: &Rc<gpui::WindowTextSystem>,
) -> String {
    let mut shown = field.content.clone();
    let plain = Paragraph::default();
    // How wide an `M` is (`pictures::ROOM_LETTER`), at each size.
    let mut letter_widths: Vec<(Pixels, Pixels)> = Vec::new();
    for (range, _, image) in images {
        let replacement = match image {
            Shown::Chip => continue,
            Shown::Hidden => pictures::nothing(range.len()),
            Shown::Drawn { size, .. } => {
                let line = field.content[..range.start].matches('\n').count();
                let paragraph = field.paragraphs.get(line).unwrap_or(&plain);
                let font_size = font_size_of(paragraph, base);
                let letter = match letter_widths.iter().find(|(of, _)| *of == font_size) {
                    Some(&(_, width)) => width,
                    None => {
                        let run = TextRun {
                            len: pictures::ROOM_LETTER.len(),
                            font: Font {
                                family: SYSTEM_FONT.into(),
                                ..base.font.clone()
                            },
                            color: base.color,
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let letter = pictures::ROOM_LETTER.into();
                        let width =
                            (text_system.shape_line(letter, font_size, &[run], None)).width();
                        letter_widths.push((font_size, width));
                        width
                    }
                };
                let width = inline_size(*size, font_size).width;
                pictures::room(range.len(), width, font_size, letter)
            }
        };
        shown.replace_range(range.clone(), &replacement);
    }
    shown
}

/// The numbers of a text's list items, counted as its paragraphs go by (`rich::item_number` says
/// one alone, looking back over its list).
#[derive(Default)]
struct ItemNumbers {
    /// The last number at each depth of the list.
    last: Vec<usize>,
}

impl ItemNumbers {
    /// The number of the next paragraph, of `kind`: 0 if it isn't a list's item.
    fn next(&mut self, kind: &Kind) -> usize {
        let Kind::Item {
            depth, continued, ..
        } = kind
        else {
            self.last.clear();
            return 0;
        };
        let depth = *depth as usize;
        self.last.resize(depth + 1, 0);
        // A paragraph that goes on with an item is that item's.
        if !continued {
            self.last[depth] += 1;
        }
        self.last[depth]
    }
}

/// Shapes the field's text line by line, wrapped to `width` if given: its lines, their total
/// height, and the images drawn among text. A paragraph of images alone that load (or don't, but
/// are nothing then) is a figure: the images, as big as they are, side by side as many as fit
/// (`pictures::flow`).
fn layout_lines(
    field: &TextField,
    base: &BaseStyle,
    colors: &MarkupColors,
    width: Option<Pixels>,
    window: &mut Window,
) -> Laid {
    let content = field.content.as_str();
    let marked = field.marked_range.as_ref();

    // Where runs may change: around misspellings, composed text and rich text's spans.
    let mut boundaries = vec![0, content.len()];
    let spans = field.spans.iter().map(|span| &span.range);
    let current = field.found_current.and_then(|index| field.found.get(index));
    let marks = field.misspelled.iter().chain(marked).chain(current);
    for range in marks.chain(&field.muted).chain(&field.faint).chain(spans) {
        boundaries.extend([range.start, range.end].map(|offset| offset.min(content.len())));
    }
    // An image's character is a run of its own (`shape`).
    for span in &field.spans {
        if matches!(span.style, rich::Style::Image(_)) {
            boundaries.push((span.range.start + rich::IMAGE.len_utf8()).min(content.len()));
        }
    }
    boundaries.sort_unstable();
    boundaries.dedup();

    let text_system = window.text_system().clone();
    let images = field.shown_images();
    let shaped = shaped_text(field, &images, base, &text_system);
    // Drawn or hidden: their text isn't (`runs`).
    let drawn: Vec<Range<usize>> = (images.iter())
        .filter(|(_, _, shown)| !shown.is_chip())
        .map(|(range, _, _)| range.clone())
        .collect();
    let columns = table_columns(
        field,
        TableText {
            shaped: &shaped,
            boundaries: &boundaries,
            drawn: &drawn,
        },
        base,
        colors,
        width,
        &text_system,
    );
    let plain = Paragraph::default();
    let mut lines = Vec::new();
    let mut inline = Vec::new();
    let mut start = 0;
    let mut y = px(0.);
    let mut gap_top = None;
    let mut numbers = ItemNumbers::default();
    for (index, text) in content.split('\n').enumerate() {
        if let Some((line, height)) = field.gap
            && line == index
        {
            gap_top = Some(y);
            y += height;
        }
        let end = start + text.len();
        let paragraph = field.paragraphs.get(index).unwrap_or(&plain);
        let heading = match paragraph.kind {
            Kind::Heading(level) => Some(level),
            _ => None,
        };
        let font_size = font_size_of(paragraph, base);
        let (font_size, mut line_height) = match heading {
            Some(_) => (font_size, (font_size * 1.35).max(base.line_height)),
            // Between paragraphs of a message, half a line.
            None if field.read_only && text.trim().is_empty() => {
                (base.font_size, (base.line_height * 0.5).round())
            }
            None => (base.font_size, base.line_height),
        };
        let mut font = base.font.clone();
        if heading.is_some() {
            font.weight = FontWeight::BOLD;
        }

        let mut indent = px(BAR_INDENT) * paragraph.quote as f32;
        let mut marker = None;
        let number = numbers.next(&paragraph.kind);
        if let Kind::Item {
            depth,
            numbered,
            continued,
        } = paragraph.kind
        {
            indent += font_size * ITEM_INDENT * (depth as f32 + 1.);
            if !continued {
                let shown: SharedString = if numbered {
                    format!("{number}.").into()
                } else {
                    bullet(depth).to_string().into()
                };
                let run = TextRun {
                    len: shown.len(),
                    font: font.clone(),
                    color: colors.list_marker,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = text_system.shape_line(shown, font_size, &[run], None);
                let x = indent - shaped.width() - font_size * 0.4;
                marker = Some((shaped, x));
            }
        }
        let muted = paragraph.quote > 0;
        let runs_for = |range: Range<usize>, bold: bool| {
            runs(
                field,
                &boundaries,
                range,
                RunContext {
                    font: &font,
                    base,
                    colors,
                    muted,
                    bold,
                    drawn: &drawn,
                },
            )
        };
        let wrap_width = width.map(|width| (width - indent).max(px(1.)));
        let line_images: Vec<&(Range<usize>, &rich::Picture, Shown)> = (images.iter())
            .filter(|(range, _, _)| start <= range.start && range.end <= end)
            .collect();
        let figure = is_figure(content, start..end, &line_images, &paragraph.kind).then(|| {
            let sizes: Vec<Option<Size<Pixels>>> = (line_images.iter())
                .map(|(_, _, shown)| match shown {
                    Shown::Drawn { size, .. } => *size,
                    _ => None,
                })
                .collect();
            let (boxes, height) = pictures::flow(&sizes, wrap_width, px(FIGURE_GAP));
            line_height = height.max(px(1.));
            (line_images.iter().zip(boxes))
                .filter_map(|((range, picture, shown), bounds)| match shown {
                    Shown::Drawn { image, .. } => Some(DrawnImage {
                        range: range.clone(),
                        source: picture.source.clone(),
                        image: image.clone(),
                        bounds,
                    }),
                    _ => None,
                })
                .collect::<Vec<_>>()
        });
        if figure.is_none() {
            for (range, picture, shown) in &line_images {
                if let Shown::Drawn { image, size } = shown {
                    inline.push(DrawnImage {
                        range: range.clone(),
                        source: picture.source.clone(),
                        image: image.clone(),
                        bounds: Bounds::new(Point::default(), inline_size(*size, font_size)),
                    });
                }
            }
        }
        let pieces =
            if let (Kind::Row { cells, .. }, Some(widths)) = (&paragraph.kind, &columns[index]) {
                // A table's row: a piece for each cell, in its column.
                let gap = font_size * COLUMN_GAP;
                let mut x = px(0.);
                let mut cell_start = start;
                let mut pieces = Vec::new();
                for (column, cell_text) in shaped[start..end].split('\t').enumerate() {
                    let cell = cells.get(column).cloned().unwrap_or_default();
                    let room = widths.get(column).copied().unwrap_or_default();
                    let range = cell_start..cell_start + cell_text.len();
                    let runs = runs_for(range.clone(), cell.header);
                    let wrap = wrap_width.map(|_| room.max(px(1.)));
                    let wrapped = shape(&text_system, cell_text, font_size, &runs, wrap);
                    let align = match cell.align {
                        rich::Align::Left => TextAlign::Left,
                        rich::Align::Center => TextAlign::Center,
                        rich::Align::Right => TextAlign::Right,
                    };
                    pieces.push(Piece {
                        start: range.start,
                        len: range.len(),
                        x,
                        width: room,
                        shifts: align_shifts(&wrapped, room, align),
                        wrapped,
                        align,
                    });
                    x += room + gap;
                    cell_start = range.end + 1;
                }
                pieces
            } else {
                let runs = runs_for(start..end, false);
                let wrapped = shape(
                    &text_system,
                    &shaped[start..end],
                    font_size,
                    &runs,
                    wrap_width,
                );
                let align = if field.centered {
                    TextAlign::Center
                } else {
                    TextAlign::Left
                };
                let shifts = match wrap_width {
                    Some(room) => align_shifts(&wrapped, room, align),
                    None => Vec::new(),
                };
                vec![Piece {
                    start,
                    len: text.len(),
                    x: px(0.),
                    width: wrap_width.unwrap_or_else(|| wrapped.width()),
                    wrapped,
                    align,
                    shifts,
                }]
            };
        let rows = match figure {
            Some(_) => 1,
            None => pieces.iter().map(Piece::rows).max().unwrap_or(1),
        };
        lines.push(HardLine {
            start,
            len: text.len(),
            y,
            rows,
            line_height,
            font_size,
            indent,
            pieces,
            marker,
            bars: paragraph.quote,
            figure,
        });
        y += line_height * rows as f32;
        start = end + 1;
    }
    // Past the last line: under it.
    if let Some((_, height)) = field.gap.filter(|_| gap_top.is_none()) {
        gap_top = Some(y);
        y += height;
    }
    Laid {
        lines,
        height: y,
        inline,
        gap_top,
    }
}

/// Whether the line `range` is a figure: images alone in it (and white space), every one of them
/// drawn or nothing (none a chip), and not a table's row.
fn is_figure(
    content: &str,
    range: Range<usize>,
    images: &[&(Range<usize>, &rich::Picture, Shown)],
    kind: &Kind,
) -> bool {
    if images.is_empty()
        || matches!(kind, Kind::Row { .. })
        || images.iter().any(|(_, _, shown)| shown.is_chip())
    {
        return false;
    }
    let mut at = range.start;
    for (image, _, _) in images {
        if !content[at..image.start].trim().is_empty() {
            return false;
        }
        at = image.end;
    }
    content[at..range.end].trim().is_empty()
}

/// The colors of an image's chip (`Theme::image_chip` and the rest).
struct ChipColors {
    chip: Hsla,
    sky: Hsla,
    sun: Hsla,
    hill: Hsla,
}

impl ChipColors {
    fn new(cx: &App) -> Self {
        let theme = theme(cx);
        Self {
            chip: theme.image_chip,
            sky: theme.image_sky,
            sun: theme.image_sun,
            hill: theme.image_hill,
        }
    }
}

/// A word found (`range`): a marker's stroke behind it on each row it's on, as tall as the
/// text, a little wider than the word.
fn paint_found(layout: &FieldLayout, range: Range<usize>, color: Hsla, window: &mut Window) {
    let line = layout.line_for_offset(range.start);
    let height = (line.font_size * 1.3).min(line.line_height);
    for rect in layout.selection_rects(range) {
        let top = rect.origin.y + (rect.size.height - height) / 2.;
        let marker = Bounds::from_corners(
            point(rect.left() - px(2.), top),
            point(rect.right() + px(2.), top + height),
        );
        window.paint_quad(fill(marker + layout.text_origin, color).corner_radii(px(4.)));
    }
}

/// An image in rich text (`rich::IMAGE` and its alt text, `range`): a chip around it, and a
/// little picture where the image's character is (shaped as an em space: `shape`), sky, sun and
/// a green hill.
fn paint_chip(layout: &FieldLayout, range: Range<usize>, colors: &ChipColors, window: &mut Window) {
    let line = layout.line_for_offset(range.start);
    let em = line.font_size;
    let height = (em * 1.45).min(line.line_height);
    for rect in layout.selection_rects(range.clone()) {
        let top = rect.origin.y + (rect.size.height - height) / 2.;
        let chip = Bounds::from_corners(
            point(rect.left() - px(3.), top),
            point(rect.right() + px(4.), top + height),
        );
        window.paint_quad(fill(chip + layout.text_origin, colors.chip).corner_radii(px(4.)));
    }
    let at = layout.position_for_offset(range.start);
    // As wide as the em space it's over, a little gap after it.
    let next = layout.position_for_offset(range.start + rich::IMAGE.len_utf8());
    let advance = if next.y == at.y { next.x - at.x } else { em };
    let width = (advance - em * 0.25).clamp(em * 0.5, em * 0.9);
    let height = width * 0.78;
    let origin = layout.text_origin + at + point(px(0.), (line.line_height - height) / 2.);
    let sky = Bounds::new(origin, size(width, height));
    window.paint_quad(fill(sky, colors.sky).corner_radii(px(2.5)));
    let radius = height * 0.15;
    let sun = point(origin.x + width * 0.72, origin.y + height * 0.32);
    let sun = Bounds::new(sun - point(radius, radius), size(radius * 2., radius * 2.));
    window.paint_quad(fill(sun, colors.sun).corner_radii(radius));
    // The hill, its feet inside the sky's rounded corners.
    let at = |x: f32, y: f32| point(origin.x + width * x, origin.y + height * y);
    let corner = 0.08;
    let mut hill = PathBuilder::fill();
    hill.move_to(at(0., 1. - corner * 1.3));
    hill.line_to(at(0., 0.78));
    hill.curve_to(at(0.62, 0.70), at(0.30, 0.30));
    hill.curve_to(at(1., 0.74), at(0.82, 0.55));
    hill.line_to(at(1., 1. - corner * 1.3));
    hill.line_to(at(1. - corner, 1.));
    hill.line_to(at(corner, 1.));
    hill.close();
    if let Ok(hill) = hill.build() {
        window.paint_path(hill, colors.hill);
    }
}

/// The system's font, for an image's em space.
const SYSTEM_FONT: &str = ".AppleSystemUIFont";

/// How far apart a table's columns are, in ems.
const COLUMN_GAP: f32 = 1.5;

/// What `table_columns` shapes a table's cells from: the text as it's shaped (`shaped_text`),
/// where its runs may change, and the images drawn (or hidden) in it.
struct TableText<'a> {
    shaped: &'a str,
    boundaries: &'a [usize],
    drawn: &'a [Range<usize>],
}

/// The widths of the columns of each table in the field's rich text (rows in a row, the first
/// marked `first`), for each of its lines: none for a line that isn't a table's row.
fn table_columns(
    field: &TextField,
    text: TableText,
    base: &BaseStyle,
    colors: &MarkupColors,
    width: Option<Pixels>,
    text_system: &Rc<gpui::WindowTextSystem>,
) -> Vec<Option<Rc<Vec<Pixels>>>> {
    let content = field.content.as_str();
    let mut lines = Vec::new();
    let mut start = 0;
    for text in content.split('\n') {
        lines.push(start..start + text.len());
        start += text.len() + 1;
    }
    let mut columns = vec![None; lines.len()];
    let row_of = |index: usize| match field.paragraphs.get(index) {
        Some(Paragraph {
            kind: Kind::Row { cells, first },
            quote,
        }) => Some((cells, *first, *quote)),
        _ => None,
    };
    let mut index = 0;
    while index < lines.len() {
        let Some((_, _, quote)) = row_of(index) else {
            index += 1;
            continue;
        };
        let mut end = index + 1;
        while row_of(end).is_some_and(|(_, first, other)| !first && other == quote) {
            end += 1;
        }
        // Each column as wide as its widest cell, unwrapped.
        let mut natural: Vec<Pixels> = Vec::new();
        for line in index..end {
            let (cells, _, _) = row_of(line).unwrap();
            let mut cell_start = lines[line].start;
            for (column, cell_text) in text.shaped[lines[line].clone()].split('\t').enumerate() {
                let range = cell_start..cell_start + cell_text.len();
                cell_start = range.end + 1;
                let context = RunContext {
                    font: &base.font,
                    base,
                    colors,
                    muted: quote > 0,
                    bold: cells.get(column).is_some_and(|cell| cell.header),
                    drawn: text.drawn,
                };
                let runs = runs(field, text.boundaries, range, context);
                let shaped = shape(text_system, cell_text, base.font_size, &runs, None);
                // A pixel more, so the text fits when it's wrapped to the column.
                let needed = shaped.width().ceil() + px(1.);
                if natural.len() <= column {
                    natural.resize(column + 1, px(0.));
                }
                natural[column] = natural[column].max(needed);
            }
        }
        let widths = match width {
            Some(width) => {
                let room = width - px(BAR_INDENT) * quote as f32;
                column_widths(&natural, room, base.font_size * COLUMN_GAP)
            }
            None => natural,
        };
        let widths = Rc::new(widths);
        for column in &mut columns[index..end] {
            *column = Some(widths.clone());
        }
        index = end;
    }
    columns
}

/// The widths of a table's columns in `room`, `gap` apart: as wide as they need (`natural`) if
/// they fit; if not, the ones narrower than an equal share of what's left keep their width,
/// and the others share the rest equally (wrapping their text).
fn column_widths(natural: &[Pixels], room: Pixels, gap: Pixels) -> Vec<Pixels> {
    let gaps = gap * natural.len().saturating_sub(1) as f32;
    let mut left = (room - gaps).max(px(0.));
    if natural.iter().fold(px(0.), |sum, width| sum + *width) <= left {
        return natural.to_vec();
    }
    let mut widths = natural.to_vec();
    let mut wide: Vec<usize> = (0..natural.len()).collect();
    loop {
        let share = left / wide.len() as f32;
        let (narrow, rest): (Vec<usize>, Vec<usize>) =
            wide.iter().partition(|&&column| natural[column] <= share);
        if narrow.is_empty() || rest.is_empty() {
            for column in rest {
                widths[column] = share.max(px(1.));
            }
            return widths;
        }
        for column in narrow {
            left -= natural[column];
        }
        wide = rest;
    }
}

/// What `runs` styles a stretch of a line with.
struct RunContext<'a> {
    font: &'a Font,
    base: &'a BaseStyle,
    colors: &'a MarkupColors,
    /// Quoted.
    muted: bool,
    /// All of it bold (a table's header cell).
    bold: bool,
    /// The images drawn, or hidden: their text is room for them, and shows nothing.
    drawn: &'a [Range<usize>],
}

/// The text runs over `range` of the field's text: its spans, misspellings, composed text and
/// muted parts.
fn runs(
    field: &TextField,
    boundaries: &[usize],
    range: Range<usize>,
    context: RunContext,
) -> Vec<TextRun> {
    let RunContext {
        font,
        base,
        colors,
        muted,
        bold,
        drawn,
    } = context;
    let marked = field.marked_range.as_ref();
    // Of what the text has all along it, what's over this stretch: each run looks through that.
    let over = |other: &&Range<usize>| other.start < range.end && range.start < other.end;
    let over_range = |ranges: &'_ [Range<usize>]| -> Vec<Range<usize>> {
        ranges.iter().filter(over).cloned().collect()
    };
    let spans: Vec<&Span> = (field.spans.iter())
        .filter(|span| over(&&span.range))
        .collect();
    let drawn = over_range(drawn);
    let misspelled = over_range(&field.misspelled);
    let muted_parts = over_range(&field.muted);
    let faint_parts = over_range(&field.faint);
    let mut runs = Vec::new();
    let mut run_start = range.start;
    let first = boundaries.partition_point(|&boundary| boundary <= range.start);
    for &boundary in boundaries[first..]
        .iter()
        .take_while(|&&boundary| boundary < range.end)
        .chain([&range.end])
    {
        if boundary <= run_start {
            continue;
        }
        let run = run_start..boundary;
        let within = |other: &Range<usize>| other.start <= run.start && run.end <= other.end;
        let mut style = RunStyle {
            bold,
            ..RunStyle::default()
        };
        for span in spans.iter().filter(|span| within(&span.range)) {
            match &span.style {
                rich::Style::Bold => style.bold = true,
                rich::Style::Italic => style.italic = true,
                rich::Style::Strike => style.strike = true,
                rich::Style::Mono => style.mono = true,
                rich::Style::Link(_) => style.link = true,
                // A click opens its image: the color of a link. Nothing to open: muted.
                rich::Style::Image(picture) if picture.link().is_some() => style.link = true,
                rich::Style::Image(_) => style.image = true,
            }
        }
        // Room for an image drawn: in the system's font (where its letters are as wide as
        // `pictures::room` reckons), and nothing of it shows.
        if drawn.iter().any(within) {
            runs.push(TextRun {
                len: run.len(),
                font: Font {
                    family: SYSTEM_FONT.into(),
                    ..font.clone()
                },
                color: gpui::transparent_black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            });
            run_start = boundary;
            continue;
        }
        let is_marked = marked.is_some_and(within);
        let is_misspelled = misspelled.iter().any(within);
        let is_muted = muted || style.image || muted_parts.iter().any(within);
        let is_faint = faint_parts.iter().any(within);
        // The em space an image's picture is drawn over: in the system's font, where it's an em
        // wide (the app's font has none).
        let is_picture = run.len() == rich::IMAGE.len_utf8()
            && spans.iter().any(|span| {
                matches!(span.style, rich::Style::Image(_)) && span.range.start == run.start
            });
        let is_found =
            (field.found_current.and_then(|index| field.found.get(index))).is_some_and(within);
        let color = if is_found {
            colors.found_text
        } else if style.link {
            colors.link
        } else if is_faint {
            colors.faint
        } else if is_muted {
            colors.muted
        } else {
            base.color
        };
        let underline = if is_marked {
            Some(UnderlineStyle {
                color: Some(base.color),
                thickness: px(1.),
                wavy: false,
            })
        } else if is_misspelled {
            Some(UnderlineStyle {
                color: Some(colors.misspelling),
                thickness: px(1.5),
                wavy: true,
            })
        } else if style.link && !is_picture {
            // A hairline under a link, to tell it from the words around it (not its picture's).
            Some(UnderlineStyle {
                color: Some(colors.link_line),
                thickness: px(1.),
                wavy: false,
            })
        } else {
            None
        };
        runs.push(TextRun {
            len: run.len(),
            font: Font {
                family: if style.mono {
                    theme::MONO.into()
                } else if is_picture {
                    SYSTEM_FONT.into()
                } else {
                    font.family.clone()
                },
                weight: if style.bold {
                    FontWeight::BOLD
                } else {
                    font.weight
                },
                style: if style.italic {
                    FontStyle::Italic
                } else {
                    font.style
                },
                ..font.clone()
            },
            color,
            background_color: style.mono.then_some(colors.code_background),
            underline,
            strikethrough: style.strike.then_some(StrikethroughStyle {
                thickness: px(1.5),
                color: Some(color),
            }),
        });
        run_start = boundary;
    }
    runs
}

/// Shapes a stretch of text, wrapped to `width` if given. An image's character (`rich::IMAGE`)
/// is shaped as an em space, where its icon is drawn, and a tab between cells as a space: the
/// same length in bytes, so offsets stay as they are.
fn shape(
    text_system: &Rc<gpui::WindowTextSystem>,
    text: &str,
    font_size: Pixels,
    runs: &[TextRun],
    width: Option<Pixels>,
) -> WrappedLine {
    let shown = text.replace(rich::IMAGE, "\u{2003}").replace('\t', " ");
    text_system
        .shape_text(shown.into(), font_size, runs, width, None)
        .ok()
        .and_then(|lines| lines.into_iter().next())
        .unwrap_or_default()
}

struct TextFieldElement {
    field: Entity<TextField>,
}

struct PrepaintState {
    layout: Option<FieldLayout>,
    placeholder: Option<ShapedLine>,
    cursor: Option<PaintQuad>,
    selections: Vec<PaintQuad>,
}

impl Element for TextFieldElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        if self.field.read(cx).read_only {
            // As wide as its longest line, up to the room it has, and wrapped to that.
            let field = self.field.clone();
            let base = BaseStyle::new(window);
            let layout_id =
                window.request_measured_layout(style, move |known, available, window, cx| {
                    let field = field.read(cx);
                    let colors = MarkupColors::new(cx);
                    let width = known.width.unwrap_or_else(|| {
                        let laid = layout_lines(field, &base, &colors, None, window);
                        let natural = laid
                            .lines
                            .iter()
                            .map(HardLine::natural_width)
                            .fold(px(0.), Pixels::max)
                            .ceil();
                        match available.width {
                            AvailableSpace::Definite(room) => natural.min(room),
                            _ => natural,
                        }
                    });
                    let height = layout_lines(field, &base, &colors, Some(width), window).height;
                    size(width, height)
                });
            return (layout_id, ());
        }
        style.size.width = relative(1.).into();
        if !self.field.read(cx).wrap {
            style.size.height = window.line_height().into();
            return (window.request_layout(style, [], cx), ());
        }

        // A wrapping field is as tall as its wrapped text.
        let field = self.field.clone();
        let base = BaseStyle::new(window);
        let layout_id =
            window.request_measured_layout(style, move |known, available, window, cx| {
                let width = known.width.or(match available.width {
                    AvailableSpace::Definite(width) => Some(width),
                    _ => None,
                });
                let colors = MarkupColors::new(cx);
                let height = layout_lines(field.read(cx), &base, &colors, width, window).height;
                size(width.unwrap_or_default(), height)
            });
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let base = BaseStyle::new(window);
        let field = self.field.read(cx);
        let colors = theme(cx).clone();
        let (caret_color, selection_color, placeholder_color) = if field.on_toolbar {
            (
                colors.toolbar_text,
                colors.toolbar_text.opacity(0.3),
                colors.toolbar_placeholder,
            )
        } else {
            (colors.accent, colors.selection, colors.placeholder)
        };

        let wrap_width = field.wrap.then_some(bounds.size.width);
        let laid = layout_lines(field, &base, &MarkupColors::new(cx), wrap_width, window);
        let mut layout = FieldLayout {
            lines: laid.lines,
            text_origin: bounds.origin,
            total_height: laid.height,
            inline: laid.inline,
        };
        (field.gap_at).set(laid.gap_top.map(|top| bounds.origin + point(px(0.), top)));

        let cursor_offset = field.cursor_offset();
        let cursor_position = field.cursor_position(&layout);
        let mut scroll_x = field.scroll_x;
        if !field.wrap {
            // Keep the cursor in view in a single-line field.
            let visible = bounds.size.width - px(2.);
            let text_width = layout.lines[0].pieces[0].wrapped.width();
            if cursor_position.x - scroll_x > visible {
                scroll_x = cursor_position.x - visible;
            } else if cursor_position.x < scroll_x {
                scroll_x = cursor_position.x;
            }
            scroll_x = scroll_x.min((text_width - visible).max(px(0.)));
        }
        layout.text_origin.x -= scroll_x;

        // Like native text views, only the focused field shows its selection and cursor.
        let focused = field.focus_handle.is_focused(window);
        // The words a link popup links, while the keyboard's in its field.
        let selected = match &field.link_popup {
            _ if focused => Some(field.selected_range.clone()),
            Some(popup) => Some(popup.range.clone()),
            None => None,
        };
        let selections = (selected.into_iter())
            .flat_map(|range| layout.selection_rects(range))
            .map(|rect| fill(rect + layout.text_origin, selection_color))
            .collect();
        // With generous line spacing, a full-line caret looks too tall: size it to the font.
        let cursor_line = layout.line_for_offset(cursor_offset);
        let row_height = cursor_line.line_height;
        let cursor_height = (cursor_line.font_size * 1.3).min(row_height);
        let cursor = (focused
            && !field.read_only
            && field.cursor_visible
            && field.selected_range.is_empty())
        .then(|| {
            fill(
                Bounds::new(
                    layout.text_origin
                        + cursor_position
                        + point(px(0.), (row_height - cursor_height) / 2.),
                    size(px(2.), cursor_height),
                ),
                caret_color,
            )
        });
        let placeholder = field.content.is_empty().then(|| {
            let run = TextRun {
                len: field.placeholder.len(),
                font: base.font.clone(),
                color: placeholder_color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window
                .text_system()
                .shape_line(field.placeholder.clone(), base.font_size, &[run], None)
        });

        let autoscroll = field
            .autoscroll
            .then(|| field.scroll_handle.clone())
            .flatten();
        let bottom_room = field.bottom_room;
        self.field.update(cx, |field, _| {
            field.scroll_x = scroll_x;
            field.autoscroll = false;
        });

        // Keep the cursor visible in the scroll container around a wrapping field.
        if let Some(scroll_handle) = autoscroll {
            let viewport = scroll_handle.bounds();
            let top = layout.text_origin.y + cursor_position.y;
            let bottom = top + row_height;
            let mut offset = scroll_handle.offset();
            let shown_bottom = viewport.bottom() - bottom_room;
            if bottom > shown_bottom {
                offset.y -= bottom - shown_bottom;
            } else if top < viewport.top() {
                offset.y += viewport.top() - top;
            }
            if offset != scroll_handle.offset() {
                scroll_handle.set_offset(offset);
                // The container has already been laid out for this frame; draw another.
                window.request_animation_frame();
            }
        }

        PrepaintState {
            layout: Some(layout),
            placeholder,
            cursor,
            selections,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let field = self.field.read(cx);
        let focus_handle = field.focus_handle.clone();
        // A drag selecting goes on past the field's edges (beyond the end of a line, say), as in
        // a native text view: the field's own `on_mouse_move` sees the mouse only over it.
        if field.is_selecting {
            let entity = self.field.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == gpui::DispatchPhase::Bubble
                    && event.pressed_button == Some(MouseButton::Left)
                {
                    entity.update(cx, |field, cx| {
                        if field.is_selecting {
                            let place = field.place_for_mouse_position(event.position);
                            field.select_to_place(place, window, cx);
                        }
                    });
                }
            });
        }
        // Typing goes to an editable field only; a read-only one leaves the keys to shortcuts.
        if !field.read_only {
            window.handle_input(
                &focus_handle,
                ElementInputHandler::new(bounds, self.field.clone()),
                cx,
            );
        }
        let bar_color = theme(cx).border;
        let chip_colors = ChipColors::new(cx);
        let chips: Vec<Range<usize>> = (self.field.read(cx).shown_images().into_iter())
            .filter(|(_, _, shown)| shown.is_chip())
            .map(|(range, _, _)| range)
            .collect();
        let (found, found_current) = {
            let field = self.field.read(cx);
            (field.found.clone(), field.found_current)
        };
        let found_colors = (theme(cx).found, theme(cx).found_current);
        let layout = prepaint.layout.take().unwrap();
        let mut drawn = Vec::new();
        // Let the selection, cursor, and descenders spill slightly past the field (and an image's
        // chip past its text).
        let mask = Bounds::from_corners(
            bounds.origin - point(px(4.), px(0.)),
            bounds.bottom_right() + point(px(4.), px(4.)),
        );
        window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
            for line in layout.lines.iter().filter(|line| line.figure.is_none()) {
                for piece in &line.pieces {
                    let origin = layout.text_origin + point(line.indent + piece.x, line.y);
                    let room = Bounds::new(origin, size(piece.width, px(0.)));
                    piece
                        .wrapped
                        .paint_background(
                            origin,
                            line.line_height,
                            piece.align,
                            Some(room),
                            window,
                            cx,
                        )
                        .ok();
                }
            }
            for (index, range) in found.iter().enumerate() {
                let color = match found_current == Some(index) {
                    true => found_colors.1,
                    false => found_colors.0,
                };
                paint_found(&layout, range.clone(), color, window);
            }
            for chip in &chips {
                paint_chip(&layout, chip.clone(), &chip_colors, window);
            }
            for (image, bounds) in images_to_paint(&layout) {
                let bounds = bounds + layout.text_origin;
                match &image.image {
                    Some(data) => {
                        window
                            .paint_image(bounds, bounds, Default::default(), data.clone(), 0, false)
                            .ok();
                        drawn.push((image.source.clone(), bounds));
                    }
                    // Room for it while it loads.
                    None => window.paint_quad(fill(bounds, chip_colors.chip)),
                }
            }
            for selection in prepaint.selections.drain(..) {
                window.paint_quad(selection);
            }
            for line in &layout.lines {
                let height = line.line_height * line.rows as f32;
                for depth in 0..line.bars {
                    let top = layout.text_origin + point(px(BAR_INDENT) * depth as f32, line.y);
                    window.paint_quad(fill(
                        Bounds::new(top, size(px(BAR_WIDTH), height)),
                        bar_color,
                    ));
                }
            }
            if let Some(placeholder) = &prepaint.placeholder {
                let line_height = layout.lines[0].line_height;
                placeholder
                    .paint(
                        layout.text_origin,
                        line_height,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    )
                    .ok();
            }
            for line in &layout.lines {
                let origin = layout.text_origin + point(px(0.), line.y);
                if line.figure.is_some() {
                    continue;
                }
                if let Some((marker, x)) = &line.marker {
                    marker
                        .paint(
                            origin + point(*x, px(0.)),
                            line.line_height,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        )
                        .ok();
                }
                for piece in &line.pieces {
                    let origin = origin + point(line.indent + piece.x, px(0.));
                    let room = Bounds::new(origin, size(piece.width, px(0.)));
                    piece
                        .wrapped
                        .paint(
                            origin,
                            line.line_height,
                            piece.align,
                            Some(room),
                            window,
                            cx,
                        )
                        .ok();
                }
            }
            if let Some(cursor) = prepaint.cursor.take() {
                window.paint_quad(cursor);
            }
        });
        self.field.update(cx, |field, _| {
            field.layout = Some(layout);
            field.laid_out = field.content_version;
            for (source, bounds) in drawn {
                // Where it is, for the e2e test to click: `image cid:hero@weeklybyte.news`.
                let logged = images::short(&source);
                crate::layout::log_position(format!("image {logged}"), bounds.center());
                if field.drawn.insert(source.clone()) {
                    crate::debug_log(format_args!("drew image {logged}"));
                }
            }
        });
        // The text moved under a mouse at rest (an image loaded above it, the page gliding):
        // a link's URL, shown or about to be, goes if its link isn't under the mouse any more.
        let field = self.field.read(cx);
        if let Some(tip) = &field.link_tip
            && field.link_under(window.mouse_position()).as_ref() != Some(&tip.url)
        {
            let (entity, url) = (self.field.clone(), tip.url.clone());
            window.defer(cx, move |_, cx| {
                entity.update(cx, |field, cx| {
                    if field.link_tip.as_ref().is_some_and(|tip| tip.url == url) {
                        field.hide_link_tip(cx);
                    }
                })
            });
        }
    }
}

/// The images a layout draws, and where, from the text's origin: a figure's in their boxes, and
/// each among text in its room, as big as it shows (smaller if the room is), in the middle of its
/// row. Not one that's no bigger than nothing.
fn images_to_paint(layout: &FieldLayout) -> Vec<(&DrawnImage, Bounds<Pixels>)> {
    let mut images = Vec::new();
    for line in &layout.lines {
        for image in line.figure.iter().flatten() {
            images.push((image, image.bounds + point(line.indent, line.y)));
        }
    }
    for image in &layout.inline {
        let line = layout.line_for_offset(image.range.start);
        let start = layout.position_for_offset(image.range.start);
        let end = layout.position_for_offset(image.range.end);
        let room = if end.y == start.y {
            end.x - start.x
        } else {
            image.bounds.size.width
        };
        let wanted = image.bounds.size;
        let scale = if wanted.width > room && wanted.width > px(0.) {
            room / wanted.width
        } else {
            1.
        };
        let shown = size(wanted.width * scale, wanted.height * scale);
        let top = start.y + (line.line_height - shown.height) / 2.;
        images.push((image, Bounds::new(point(start.x, top), shown)));
    }
    images.retain(|(_, bounds)| bounds.size.width > px(0.) && bounds.size.height > px(0.));
    images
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

/// A ⌘S menu's word was dealt with: lets the editor take the cursor back (see `SpellingResolved`).
fn resolved(anchor: MenuAnchor, range: Range<usize>, new_len: usize, cx: &mut Context<TextField>) {
    if let MenuAnchor::Text(_) = anchor {
        cx.emit(TextFieldEvent::SpellingResolved { range, new_len });
    }
}

/// The word a space or punctuation mark typed at `end` of `text` finishes: the last one since
/// the whitespace before, with nothing but punctuation after it (`napriklad)`).
fn word_finished_at(text: &str, end: usize) -> Option<Range<usize>> {
    let before = text.get(..end)?;
    let start = before
        .char_indices()
        .rev()
        .find(|(_, letter)| letter.is_whitespace())
        .map_or(0, |(index, space)| index + space.len_utf8());
    let run = &before[start..];
    let word = words_to_check(run).pop()?;
    if run[word.end..].chars().any(char::is_alphanumeric) {
        return None;
    }
    Some(start + word.start..start + word.end)
}

/// What finishes the word before it when it's typed on its own: a space (a no-break space,
/// ⌥Space, too), or a mark that comes at the end of a word: `. , : ; ! ? …`, closing brackets
/// and quotes, and a dash. Not `-`, `'` and `’`, which come inside words too
/// (`slovensko-anglický`), nor `/`, as in paths and links.
fn ends_word(text: &str) -> bool {
    const WORD_ENDS: &str = ".,:;!?…)]}\"“”«»–—";
    let mut chars = text.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some(end), None) if end.is_whitespace() || WORD_ENDS.contains(end)
    )
}

/// Start of the paragraph (the text between line breaks) that `offset` is in.
fn paragraph_start(text: &str, offset: usize) -> usize {
    text[..offset].rfind('\n').map_or(0, |index| index + 1)
}

/// End of the paragraph that `offset` is in, before its line break.
fn paragraph_end(text: &str, offset: usize) -> usize {
    text[offset..]
        .find('\n')
        .map_or(text.len(), |index| offset + index)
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
    fn a_space_finishes_the_word_before_it() {
        fn finished(text: &str) -> Option<&str> {
            word_finished_at(text, text.len()).map(|word| &text[word])
        }
        assert_eq!(finished("Bol to napriklad"), Some("napriklad"));
        assert_eq!(finished("napriklad,"), Some("napriklad"));
        assert_eq!(finished("(napriklad"), Some("napriklad"));
        assert_eq!(finished("slovensko-anglicky"), Some("anglicky"));
        assert_eq!(finished("napriklad "), None); // a second space
        assert_eq!(finished("napriklad, "), None);
        assert_eq!(finished("dalsi2"), None);
        assert_eq!(finished("www.napriklad.sk"), None);
        assert_eq!(finished("ja@napriklad.sk"), None);
        assert_eq!(finished(""), None);
        // Only up to where the space (or the comma, …) goes in.
        assert_eq!(word_finished_at("dalsi kusok", 5), Some(0..5));
        assert_eq!(word_finished_at("dalsi", 9), None);
    }

    #[test]
    fn spaces_and_punctuation_end_words() {
        for end in [
            " ", "\u{a0}", "\n", ".", ",", ":", ";", "!", "?", "…", ")", "”", "“", "»", "–",
        ] {
            assert!(ends_word(end), "{end:?}");
        }
        for not in ["-", "'", "’", "/", "(", "„", "*", "a", "1", "", "  ", ", "] {
            assert!(!ends_word(not), "{not:?}");
        }
    }

    #[test]
    fn a_tables_columns_are_as_wide_as_they_need_or_share_the_room() {
        let widths = |natural: &[f32], room: f32| -> Vec<f32> {
            let natural: Vec<Pixels> = natural.iter().map(|width| px(*width)).collect();
            column_widths(&natural, px(room), px(10.))
                .into_iter()
                .map(|width| width.as_f32())
                .collect()
        };
        // They fit: as wide as they need.
        assert_eq!(widths(&[100., 40., 60.], 300.), [100., 40., 60.]);
        // They don't: the narrow ones keep theirs, the others share what's left.
        assert_eq!(widths(&[400., 40., 60.], 300.), [180., 40., 60.]);
        assert_eq!(widths(&[400., 300., 50.], 300.), [115., 115., 50.]);
        // All wide: equal shares.
        assert_eq!(widths(&[500., 500.], 210.), [100., 100.]);
    }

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

    #[test]
    fn number_row_picks_by_position_on_any_layout() {
        let key = |source: &'static str| Keystroke::parse(source).unwrap();
        let digit = |source, slovak: bool| {
            // What the US 1, 2 and 0 keys type on the Slovak layout.
            let pairs = [('1', '+'), ('2', 'ľ'), ('0', 'é'), ('@', '2')];
            menu_key(&key(source), pairs.into_iter().filter(|_| slovak))
        };
        assert_eq!(digit("1", false), Some(MenuKey::Digit(1)));
        assert_eq!(digit("0", false), Some(MenuKey::Digit(0)));
        assert_eq!(digit("+", true), Some(MenuKey::Digit(1)));
        assert_eq!(digit("ľ", true), Some(MenuKey::Digit(2)));
        assert_eq!(digit("é", true), Some(MenuKey::Digit(0)));
        // Shift + the number row types the digits themselves there.
        assert_eq!(digit("2", true), Some(MenuKey::Digit(2)));
        // Letters elsewhere, other layouts' number rows, and shortcuts still type or run.
        assert_eq!(digit("a", true), None);
        assert_eq!(digit("ľ", false), None);
        assert_eq!(digit("cmd-1", false), None);
        assert_eq!(digit("ctrl-1", true), None);
    }

    #[test]
    fn formatting_keys_on_the_number_row_work_on_any_layout() {
        let key = |source: &'static str, slovak: bool| {
            // gpui's table for Slovak: what the US 1, 7, 8, 9 and 0 keys type there, Shift + 7
            // and 9, and ň paired with ` (macOS types it where \ is).
            let pairs = [
                ('1', '+'),
                ('7', 'ý'),
                ('8', 'á'),
                ('9', 'í'),
                ('0', 'é'),
                ('`', 'ň'),
                ('&', '7'),
                ('(', '9'),
            ];
            format_key(
                &Keystroke::parse(source).unwrap(),
                pairs.into_iter().filter(|_| slovak),
            )
        };
        let numbered = Some(Format::List { numbered: true });
        let bulleted = Some(Format::List { numbered: false });
        // US: ⌘⌥1 is reported as cmd-alt-1, ⌘⇧7 as cmd-& and ⌘⇧8 as cmd-*.
        assert_eq!(key("cmd-alt-1", false), Some(Format::Heading(1)));
        assert_eq!(key("cmd-alt-0", false), Some(Format::Heading(0)));
        assert_eq!(key("cmd-&", false), numbered);
        assert_eq!(key("cmd-*", false), bulleted);
        // Slovak: ⌘⌥1 as cmd-alt-+, ⌘⇧7 as cmd-7, and ⌘7 alone as cmd-ý.
        assert_eq!(key("cmd-alt-+", true), Some(Format::Heading(1)));
        assert_eq!(key("cmd-alt-é", true), Some(Format::Heading(0)));
        assert_eq!(key("cmd-7", true), numbered);
        assert_eq!(key("cmd-á", true), bulleted);
        // Other numbers and modifiers aren't formatting.
        assert_eq!(key("cmd-alt-7", false), None);
        assert_eq!(key("cmd-1", false), None);
        assert_eq!(key("alt-1", false), None);
        assert_eq!(key("ctrl-alt-1", false), None);
        assert_eq!(key("cmd-b", false), None);
        // ⌘⇧9 a quote: cmd-( on US, cmd-9 on Slovak. ⌘\ plain text, ⌘ň on Slovak; not with ⇧.
        assert_eq!(key("cmd-(", false), Some(Format::Quote));
        assert_eq!(key("cmd-9", true), Some(Format::Quote));
        assert_eq!(key("cmd-\\", false), Some(Format::Plain));
        assert_eq!(key("cmd-ň", true), Some(Format::Plain));
        assert_eq!(key("cmd-shift-\\", false), None);
    }

    #[test]
    fn a_url_typed_in_the_link_popup_gets_its_scheme() {
        let url = |text| typed_url(text);
        assert_eq!(
            url("https://a.example/x"),
            Some("https://a.example/x".into())
        );
        assert_eq!(
            url("  example.com/plans?rev=3 "),
            Some("https://example.com/plans?rev=3".into())
        );
        assert_eq!(url("www.example.sk"), Some("https://www.example.sk".into()));
        assert_eq!(
            url("studio.acme-design.com"),
            Some("https://studio.acme-design.com".into())
        );
        assert_eq!(url("me@example.com"), Some("mailto:me@example.com".into()));
        assert_eq!(
            url("mailto:me@example.com"),
            Some("mailto:me@example.com".into())
        );
        assert_eq!(url("kód.sk"), Some("https://kód.sk".into()));
        // A scheme in capitals is one, and a path may have a colon.
        assert_eq!(url("HTTPS://A.example"), Some("https://A.example".into()));
        assert_eq!(
            url("en.wikipedia.org/wiki/Help:Contents"),
            Some("https://en.wikipedia.org/wiki/Help:Contents".into())
        );
        for words in [
            "our site",
            "hello",
            "localhost",
            "a.b1",
            "-a.com",
            "a..com",
            "x:y.com",
            "example.com:8080",
            "https://",
            "MAILTO:",
            "www.",
            "",
        ] {
            assert_eq!(url(words), None, "{words}");
        }
    }

    #[test]
    fn list_items_count_as_their_text_goes_by() {
        let item = |depth, continued| Kind::Item {
            depth,
            numbered: true,
            continued,
        };
        let kinds = [
            item(0, false),
            item(0, true),
            item(1, false),
            item(1, false),
            item(2, false),
            item(0, false),
            item(1, false),
            Kind::Text,
            item(1, false),
            item(0, false),
        ];
        let paragraphs: Vec<Paragraph> = (kinds.iter())
            .map(|kind| Paragraph {
                kind: kind.clone(),
                ..Paragraph::default()
            })
            .collect();
        let mut numbers = ItemNumbers::default();
        let counted: Vec<usize> = kinds.iter().map(|kind| numbers.next(kind)).collect();
        assert_eq!(counted, [1, 1, 1, 2, 1, 2, 1, 0, 1, 1]);
        for (index, number) in counted.iter().enumerate() {
            if !matches!(
                kinds[index],
                Kind::Item {
                    continued: true,
                    ..
                }
            ) {
                assert_eq!(rich::item_number(&paragraphs, index), *number, "{index}");
            }
        }
    }

    #[test]
    fn l_learns_and_i_ignores() {
        let key = |source: &'static str| menu_key(&Keystroke::parse(source).unwrap(), []);
        assert_eq!(key("l"), Some(MenuKey::Learn));
        assert_eq!(key("i"), Some(MenuKey::Ignore));
        assert_eq!(key("shift-l"), Some(MenuKey::Learn));
        // ⌘L still runs its shortcut, and ⌃I or ⌥L aren't the menu's.
        assert_eq!(key("cmd-l"), None);
        assert_eq!(key("ctrl-i"), None);
        assert_eq!(key("alt-l"), None);
    }
}
