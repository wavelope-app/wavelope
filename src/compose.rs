//! Writing a message, in the main window: To, Cc, Bcc, Subject and the text, on a sheet of
//! paper, spellchecked in the message's language, with that language's signature under it. A new
//! message (or a forward, or a draft) is on a page of its own; a reply is at the bottom of the
//! thread it answers (`EmailView::reply`). Along the bottom of the sheet, a band of what can be
//! done to it and to its text (`band.rs`): the language, the formatting, Discard and Send, kept on
//! the page while the sheet runs past its bottom.
//!
//! The language starts as the first recipient's (the language rules: their address, their
//! domain, or its top-level domain, `.sk` being Slovak), and follows the recipient until it's
//! picked by hand (⌘L, or the band's menu). The keyboard switches to it too, and back to the one
//! there was when writing ends. Sending remembers the language for the recipients.
//!
//! What's written is saved as a draft as you type. Closing it (Escape, ⌘W) keeps the draft (on a
//! page of its own, under Writings, the page lands on the drafts' list); ⇧⌘⌫ discards it: it's
//! deleted for good, and ⌘Z brings it back. ⌘Return sends: the sheet folds into an envelope that
//! flies to the Sent drawer. Going elsewhere keeps the draft too (it's saved when the view goes).
//!
//! While writing, the mail actions' ⌘ keys don't act on the message answered (`Mail &&
//! !Compose`): ⌘S, say, isn't spam there.
//!
//! In To, Cc and Bcc, known contacts whose name or address has what's typed are suggested in a
//! menu under the field (`contacts::suggest`): ↓ and ↑ go through it, Return picks one (Tab
//! too, and goes on to the next field), Escape closes it, a click picks one too.
//!
//! Each recipient there is a pill (`pills.rs`), what's being typed after them: a pick, a comma or
//! a semicolon, Tab or Return (or leaving the field) makes one of what's typed. ⌫ or ← from the
//! start of what's typed selects the last, ← and → go along them, ⌫ or ⌦ takes the one selected
//! away (its × too), a double-click takes it out to edit, and ⌘Z takes the last of those back.
//!
//! Cc and Bcc are hidden till they're asked for (the operator's pick from
//! `references/cc-bcc.html`, Cc Bcc on To's row): quiet words at the right end of To, Cc and
//! Bcc, a click on one showing that row with the cursor in it, its word gone; ⌥⌘C and ⌥⌘B
//! (macOS Mail's) do it from any field (`toggle_copy`). A row with anyone in it always shows (a
//! reply's Cc, a draft's Bcc); one left empty, the cursor gone to To, the subject, the text or
//! off the sheet, hides again (`shows`). Tab and ⇧Tab skip what's hidden.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use chrono::Utc;
use gpui::{
    AnyElement, AnyWindowHandle, App, Bounds, ClickEvent, Context, Entity, EventEmitter,
    FocusHandle, Focusable, KeyBinding, MouseButton, MouseDownEvent, Pixels, ScrollHandle,
    SharedString, Subscription, Task, Window, actions, anchored, canvas, deferred, div, prelude::*,
    px,
};

mod band;
mod files;

use crate::LogErr;
use crate::address::{self, Address};
use crate::avatars;
use crate::confirm::{self, About, Back, Words};
use crate::contacts::{self, Suggestion};
use crate::debug_log;
use crate::email_view::{BODY_LINE_HEIGHT, BODY_SIZE, SHEET_PADDING, TOP};
use crate::email_window::EmailWindow;
use crate::flight;
use crate::format;
use crate::input_source;
use crate::keys::CloseWindow;
use crate::languages;
use crate::layout;
use crate::layout::Layout;
use crate::mail::{self, MailAction, MailEvent};
use crate::margin::{self, Side, Who};
use crate::pills;
use crate::quote_button;
use crate::rich::Rich;
use crate::shake;
use crate::spelling::{self, Language};
use crate::spelling_walk::{Direction, SpellingWalk};
use crate::store::{Attachment, Contact, Draft, Email, EmailId, Role, Sender, Store};
use crate::text_field::{self, TextField, TextFieldEvent};
use crate::theme::{self, Theme, theme, ui_px};
use crate::ui;

use band::BandMenu;

actions!(
    compose,
    [
        Send,
        NextField,
        PreviousField,
        ToggleLanguage,
        DiscardDraft,
        PreviousMisspelling,
        ToggleReplyQuote,
        SuggestNext,
        SuggestPrevious,
        PickSuggestion,
        DismissSuggestions,
        PillBackspace,
        PillDelete,
        PillLeft,
        PillRight,
        PillEscape,
        PillUndo,
        ToggleCc,
        ToggleBcc
    ]
);

pub fn bind_keys(cx: &mut App) {
    let context = Some("Compose");
    cx.bind_keys([
        KeyBinding::new("cmd-enter", Send, context),
        KeyBinding::new("tab", NextField, context),
        KeyBinding::new("shift-tab", PreviousField, context),
        KeyBinding::new("cmd-l", ToggleLanguage, context),
        KeyBinding::new("cmd-shift-backspace", DiscardDraft, context),
        KeyBinding::new("cmd-s", PreviousMisspelling, context),
        // A reply's quote, as ⌃Q shows and hides it while reading too.
        KeyBinding::new("ctrl-q", ToggleReplyQuote, context),
        // Cc and Bcc, shown (and hidden again while empty) from any field.
        KeyBinding::new("alt-cmd-c", ToggleCc, context),
        KeyBinding::new("alt-cmd-b", ToggleBcc, context),
        // In a field, the field's own Escape runs first (and passes it on here).
        KeyBinding::new("escape", text_field::DismissMenu, context),
    ]);
    // In a field of addresses, the keys for its pills: each passes the key on to the field when
    // there's nothing for it to do. Bound after the text field's (these are as deep as its own,
    // and the later binding wins), and before the suggestions', whose Escape wins while they're
    // open.
    let context = Some("Addresses > TextField");
    cx.bind_keys([
        KeyBinding::new("backspace", PillBackspace, context),
        KeyBinding::new("delete", PillDelete, context),
        KeyBinding::new("left", PillLeft, context),
        KeyBinding::new("right", PillRight, context),
        KeyBinding::new("escape", PillEscape, context),
        KeyBinding::new("cmd-z", PillUndo, context),
    ]);
    // While contacts are suggested under a field, its keys go through them. Bound after the
    // text field's (these are as deep as its own, and the later binding wins).
    let context = Some("Suggesting > TextField");
    cx.bind_keys([
        KeyBinding::new("down", SuggestNext, context),
        KeyBinding::new("up", SuggestPrevious, context),
        KeyBinding::new("enter", PickSuggestion, context),
        KeyBinding::new("escape", DismissSuggestions, context),
    ]);
    files::bind_keys(cx);
}

#[cfg(feature = "ui-tests")]
pub use files::PanelFiles;

/// Contacts suggested under an address field, for what's being typed there.
struct Suggesting {
    field: Field,
    /// What they were suggested for.
    query: String,
    items: Vec<Suggestion>,
    /// The one Return picks: none for an address typed whole that none of them is.
    selected: Option<usize>,
}

/// A contact's picture in the suggestions, across.
pub const SUGGESTION_PICTURE: f32 = 28.;
/// The suggestions' text: as large as what's typed in the field they're under.
const SUGGESTION_SIZE: f32 = 16.;
const SUGGESTION_LINE_HEIGHT: f32 = 22.;

/// Me, writing `what` ("Reply", "New message"), for the margin beside the sheet: my name and my
/// picture (`Contact::me`).
pub fn me(what: &'static str, cx: &App) -> Who {
    let name = cx
        .global::<Store>()
        .identity()
        .map(|me| me.short().to_string())
        .unwrap_or_default();
    Who {
        side: Side::Mine,
        name: name.into(),
        when: div().child(what).into_any_element(),
        current: true,
        contact: None,
        picture: crate::avatars::me(cx).and_then(|me| crate::avatars::of(me, cx)),
        found: None,
        email: None,
    }
}

/// Wait this long after the last keystroke before saving the draft.
const SAVE_DELAY: Duration = Duration::from_millis(600);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ComposeKind {
    New,
    /// A reply, to everyone (`reply_recipients`): narrowed by taking them out of To and Cc.
    Reply(EmailId),
    Forward(EmailId),
    /// A draft, to go on writing.
    Draft(EmailId),
}

/// Who a reply to `email` goes to, `mine` (my addresses) aside: everyone, as there's no other
/// reply. In To, whoever it's answered to (its Reply-To, or its sender); in Cc, everyone else it
/// was to or copied to, once each. Mine (a follow-up) goes to whom it went, its To and its Cc;
/// its Bcc stays out of it. Taking someone out of To or Cc narrows it. Anyone `blocked` is left
/// out: nothing's sent to them (`Store::blocked_recipients`). A message to myself (every address
/// on it mine, one address to another) goes back to whom it's answered to after all: its
/// sender, or for mine, whom it went to.
fn reply_recipients(
    email: &Email,
    mine: &[String],
    blocked: impl Fn(&str) -> bool,
) -> (Vec<Address>, Vec<Address>) {
    let (to, others) = if email.is_outgoing() {
        (
            address::parse_list(&email.to),
            address::parse_list(&email.cc),
        )
    } else {
        let reply_to = address::parse_list(&email.reply_to);
        let to = if reply_to.is_empty() {
            // A malformed From must never expand into several recipients on save.
            address::is_valid(&email.from.email)
                .then(|| email.from.clone())
                .into_iter()
                .collect()
        } else {
            reply_to
        };
        (
            to,
            address::parse_list(&email.to)
                .into_iter()
                .chain(address::parse_list(&email.cc))
                .collect(),
        )
    };
    let mut taken: Vec<String> = mine.iter().map(|mine| mine.to_lowercase()).collect();
    let mut once = |addresses: Vec<Address>| -> Vec<Address> {
        addresses
            .into_iter()
            .filter(|address| {
                let email = address.email.to_lowercase();
                let new = !taken.contains(&email);
                taken.push(email);
                new && !blocked(&address.email)
            })
            .collect()
    };
    let answered = to.clone();
    let mut to = once(to);
    let cc = once(others);
    if to.is_empty() && cc.is_empty() {
        let mut taken: Vec<String> = Vec::new();
        to = (answered.into_iter())
            .filter(|address| {
                let email = address.email.to_lowercase();
                let new = !taken.contains(&email);
                taken.push(email);
                new && !blocked(&address.email)
            })
            .collect();
    }
    (to, cc)
}

/// Why a message to `blocked` isn't sent: "You blocked Sarah Miller: take them out, or unblock
/// them, to send it." (each by name, or address without one).
fn blocked_words(blocked: &[Sender]) -> String {
    let names: Vec<&str> = (blocked.iter())
        .map(|sender| match sender.name.trim() {
            "" => sender.address.as_str(),
            name => name,
        })
        .collect();
    let names = match names.split_last() {
        Some((last, [])) => last.to_string(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    };
    format!("You blocked {names}: take them out, or unblock them, to send it.")
}

/// What writing starts with.
struct Start {
    draft_id: Option<EmailId>,
    draft: Draft,
    /// The language was picked already (a draft's): it doesn't follow the recipient.
    language_fixed: bool,
    /// Where the cursor goes.
    focus: Field,
    /// Its files: a draft's rows, or a forward's to carry (`carrying`) as it's first saved.
    files: Vec<Attachment>,
    carrying: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Field {
    To,
    Cc,
    Bcc,
    Subject,
    Body,
}

impl Field {
    const ALL: [Field; 5] = [
        Field::To,
        Field::Cc,
        Field::Bcc,
        Field::Subject,
        Field::Body,
    ];

    /// The field below this one (`forward`), or above.
    fn step(self, forward: bool) -> Option<Field> {
        let index = Field::ALL.iter().position(|field| *field == self)?;
        let index = if forward {
            index + 1
        } else {
            index.checked_sub(1)?
        };
        Field::ALL.get(index).copied()
    }

    fn placeholder(self) -> &'static str {
        match self {
            Field::To => "Recipients",
            Field::Cc | Field::Bcc => "",
            Field::Subject => "Subject",
            Field::Body => "Write your message…",
        }
    }

    /// What's written is spellchecked; addresses aren't.
    fn spellchecked(self) -> bool {
        matches!(self, Field::Subject | Field::Body)
    }

    /// Addresses: its recipients are pills, before what's typed.
    fn addresses(self) -> bool {
        matches!(self, Field::To | Field::Cc | Field::Bcc)
    }

    /// Its place in `ComposeView::asked`: Cc and Bcc, hidden till asked for.
    fn copy(self) -> Option<usize> {
        match self {
            Field::Cc => Some(0),
            Field::Bcc => Some(1),
            _ => None,
        }
    }

    /// Its pills' place in `ComposeView::pills`, a field of addresses.
    fn slot(self) -> Option<usize> {
        match self {
            Field::To => Some(0),
            Field::Cc => Some(1),
            Field::Bcc => Some(2),
            Field::Subject | Field::Body => None,
        }
    }

    /// As the log names it.
    fn name(self) -> &'static str {
        match self {
            Field::To => "to",
            Field::Cc => "cc",
            Field::Bcc => "bcc",
            Field::Subject => "subject",
            Field::Body => "body",
        }
    }
}

/// A change to a field's pills, for ⌘Z in it, until something's typed there.
enum PillEdit {
    /// Put in at `index`, from what was typed (`typed`, given back as it's taken back).
    Added {
        field: Field,
        index: usize,
        typed: String,
    },
    /// Taken away from `index` (or out, to edit), with what was typed then.
    Removed {
        field: Field,
        index: usize,
        address: Address,
        typed: String,
    },
}

impl PillEdit {
    fn field(&self) -> Field {
        match self {
            PillEdit::Added { field, .. } | PillEdit::Removed { field, .. } => *field,
        }
    }
}

/// What writing `kind` starts with: a new message, a forward and a reply in `default` (the
/// language picked last), a reply in its recipient's if a rule says, a draft in its own.
fn start(store: &Store, default: Language, kind: ComposeKind) -> anyhow::Result<Start> {
    let original = |id: EmailId| -> anyhow::Result<Email> {
        store
            .email(id)?
            .ok_or_else(|| anyhow::anyhow!("message {id} is gone"))
    };
    Ok(match kind {
        ComposeKind::New => Start {
            draft_id: None,
            draft: Draft {
                to: String::new(),
                cc: String::new(),
                bcc: String::new(),
                subject: String::new(),
                body: String::new(),
                rich: None,
                language: default,
                in_reply_to: None,
            },
            language_fixed: false,
            focus: Field::To,
            files: Vec::new(),
            carrying: false,
        },
        ComposeKind::Reply(id) => {
            let email = original(id)?;
            anyhow::ensure!(email.role != Role::Draft, "can't reply to a draft");
            let blocked = |address: &str| {
                (store.sender(address).ok().flatten()).is_some_and(|sender| sender.blocked)
            };
            let (to, cc) = reply_recipients(&email, &store.my_addresses()?, blocked);
            let language = match to.first() {
                Some(to) => store.language_rule_for(&to.email)?.unwrap_or(default),
                None => default,
            };
            Start {
                draft_id: None,
                draft: Draft {
                    to: address::header_list(&to),
                    cc: address::header_list(&cc),
                    bcc: String::new(),
                    subject: format::reply_subject(&email.subject),
                    body: String::new(),
                    rich: Some(format::reply_body(&email).to_json()),
                    language,
                    in_reply_to: Some(id),
                },
                language_fixed: false,
                focus: Field::Body,
                files: Vec::new(),
                carrying: false,
            }
        }
        ComposeKind::Forward(id) => {
            let email = original(id)?;
            let forwarded = format::forward_body(&email);
            Start {
                draft_id: None,
                draft: Draft {
                    to: String::new(),
                    cc: String::new(),
                    bcc: String::new(),
                    subject: format::forward_subject(&email.subject),
                    body: String::new(),
                    rich: Some(forwarded.to_json()),
                    language: default,
                    in_reply_to: None,
                },
                language_fixed: false,
                focus: Field::To,
                files: files::carried(&email, &forwarded),
                carrying: true,
            }
        }
        ComposeKind::Draft(id) => {
            let email = original(id)?;
            Start {
                draft_id: Some(id),
                draft: Draft {
                    to: email.to,
                    cc: email.cc,
                    bcc: email.bcc,
                    subject: email.subject,
                    body: email.body,
                    rich: email.rich,
                    language: email.language.unwrap_or(default),
                    in_reply_to: email.in_reply_to,
                },
                language_fixed: true,
                focus: Field::Body,
                files: email.attachments,
                carrying: false,
            }
        }
    })
}

/// What became of the message being written, for what shows it (the main window's page, or the
/// thread a reply is at the bottom of), which then takes it away.
pub enum ComposeEvent {
    /// Closed: what's written is kept as a draft, `kept` (or dropped, if there's nothing).
    Closed { kept: Option<EmailId> },
    /// Discarded: its draft is deleted for good (⌘Z brings it back).
    Discarded,
    /// Sent, as the message `id` (`MailEvent::Sent` says where its sheet was, for the
    /// envelope).
    Sent { id: EmailId },
}

/// Where a message is written: on a page of its own, which scrolls; or at the bottom of a
/// thread, in the thread's column (`ScrollHandle` is the column's).
pub enum Place {
    Page,
    Thread(ScrollHandle),
}

pub struct ComposeView {
    kind: ComposeKind,
    draft_id: Option<EmailId>,
    in_reply_to: Option<EmailId>,
    /// What the database holds for the draft.
    saved: Option<Draft>,
    to: Entity<TextField>,
    cc: Entity<TextField>,
    bcc: Entity<TextField>,
    subject: Entity<TextField>,
    body: Entity<TextField>,
    /// A reply's quote at the end (with "On …, … wrote:"), kept out of the text
    /// (`Rich::split_reply_quote`), hidden as it starts; the draft has it after the text, and
    /// what's sent after the signature.
    quote: Option<Rich>,
    /// What shows under the signature, as it's sent, in a field of its own to edit: a reply's
    /// quote asked for (⌃Q, until it's hidden again), or the message a forward forwards.
    under_signature: Option<(Entity<TextField>, Subscription)>,
    /// When the quote was last shown or hidden: its button's chevrons turn (`quote_button`).
    quote_turned: Option<Instant>,
    language: Language,
    /// Picked by hand (or the draft's): no longer follows the recipient.
    language_fixed: bool,
    error: Option<SharedString>,
    /// Something was written (or the language picked): a reply or a forward isn't kept as a
    /// draft before, with only what it started with.
    touched: bool,
    /// Sent, discarded or closed: nothing more to save.
    finished: bool,
    /// On a page of its own, with its own scrolling and its buttons beside it; otherwise in a
    /// thread, which has both.
    on_page: bool,
    /// The column that scrolls: the page's, or the thread's.
    scroll: ScrollHandle,
    /// The field that had the keyboard last, to give it back to.
    last_field: Field,
    /// ⌘S going through the misspelled words.
    spelling: SpellingWalk,
    /// The keyboard there was when writing started, to go back to, in this window.
    keyboard_before: Option<String>,
    window: AnyWindowHandle,
    /// Where the sheet was drawn last, in the window: where it folds up from when it's sent.
    sheet_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    focus_handle: FocusHandle,
    /// Contacts suggested under the address field being written in.
    suggesting: Option<Suggesting>,
    /// The contacts, to suggest and to name the pills by, read as writing starts: they don't
    /// change while writing.
    contacts: Rc<Vec<Contact>>,
    /// The recipients in To, Cc and Bcc, as pills before what's typed (`Field::slot`).
    pills: [Vec<Address>; 3],
    /// The pill ⌫, ← or a click went to, in the field with the keyboard.
    selected_pill: Option<(Field, usize)>,
    /// The changes to the pills, for ⌘Z, the last last.
    pill_edits: Vec<PillEdit>,
    /// The pill taken out to edit (a double-click): where it was, and as it was, for Escape.
    /// Finished, it goes back in its place.
    editing: Option<(Field, usize, Address)>,
    /// Cc and Bcc asked for (`Field::copy`: their word on To's row, ⌥⌘C or ⌥⌘B), or with the
    /// cursor in them: each shows while it's empty, till the cursor leaves them both (`shows`).
    asked: [bool; 2],
    /// Where the cursor was as Cc or Bcc was asked for: where it goes back to as the row goes
    /// again (⌥⌘C or ⌥⌘B in it, empty).
    came_from: Field,
    /// Whether Cc and Bcc showed, as last logged (`showed the cc row`, `hid the cc row`).
    rows_shown: [bool; 2],
    /// Cc or Bcc shaking (its key in it, with someone in it: only taking them out hides it), and
    /// since when.
    shaking: Option<(Field, Instant)>,
    /// The band's menu open (the heading's, the language's), and the one a click outside just
    /// closed, where (that click, on its button, doesn't open it again).
    band_menu: Option<BandMenu>,
    closed_menu: Option<(BandMenu, gpui::Point<Pixels>)>,
    /// The band stuck to the page's bottom, as last logged.
    band_stuck: Rc<Cell<bool>>,
    /// The message's files (`files.rs`): the draft's rows, or a forward's, still the original's
    /// (`carrying`), kept as the draft's as it's first saved.
    files: Vec<Attachment>,
    carrying: bool,
    /// The box, with the keys on a row of it (`file_row`).
    files_focus: FocusHandle,
    file_row: usize,
    /// Files dragged over the sheet: how many.
    dropping: Option<usize>,
    /// What attaching, removing or opening a file said, under the rows.
    files_notice: Option<SharedString>,
    /// Draws the box again while its files wait to upload.
    _uploads: Option<Task<()>>,
    _save_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ComposeEvent> for ComposeView {}

/// A reply can be open in any window, including behind another compose page. Check for
/// unsaved edits while the window can still refuse to close or change pages.
#[derive(Default)]
struct Editors(Vec<gpui::WeakEntity<ComposeView>>);
impl gpui::Global for Editors {}

pub fn save_before_leaving(window: Option<&Window>, cx: &mut App) -> bool {
    let editors: Vec<_> = cx
        .default_global::<Editors>()
        .0
        .iter()
        .filter_map(|e| e.upgrade())
        .collect();
    editors.into_iter().all(|editor| {
        if window.is_some_and(|w| w.window_handle() != editor.read(cx).window) {
            return true;
        }
        editor.update(cx, |view, cx| view.try_save(cx))
    })
}

impl ComposeView {
    /// Writing `kind`, in `place`, with the keyboard in it. `Err` if what it answers or
    /// forwards (or the draft) is gone.
    pub fn open(
        kind: ComposeKind,
        place: Place,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<Self>> {
        let start = start(cx.global::<Store>(), spelling::default_language(cx), kind)?;
        log::debug!("opened compose ({kind:?})");
        let editor = cx.new(|cx| Self::new(kind, start, place, window, cx));
        let editors = &mut cx.default_global::<Editors>().0;
        editors.retain(|e| e.upgrade().is_some());
        editors.push(editor.downgrade());
        Ok(editor)
    }

    fn new(
        kind: ComposeKind,
        start: Start,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (on_page, scroll) = match place {
            Place::Page => (true, ScrollHandle::new()),
            Place::Thread(scroll) => (false, scroll),
        };
        let draft = start.draft;
        let language = draft.language;
        let new_field = |field: Field, text: &str, window: &mut Window, cx: &mut Context<Self>| {
            let text = text.to_string();
            let scroll = scroll.clone();
            cx.new(|cx| {
                let mut text_field = TextField::new(field.placeholder(), window, cx);
                if field == Field::Body {
                    // The cursor kept above the band, stuck at the page's bottom.
                    text_field = text_field.multiline(scroll).rich().keep_above(band::HEIGHT);
                }
                if field.spellchecked() {
                    text_field = text_field.spellchecked(language);
                }
                text_field.set_text(&text, text.len(), cx);
                text_field
            })
        };
        let to = new_field(Field::To, "", window, cx);
        let cc = new_field(Field::Cc, "", window, cx);
        let bcc = new_field(Field::Bcc, "", window, cx);
        let pills = [&draft.to, &draft.cc, &draft.bcc].map(|list| address::parse_list(list));
        let store = cx.global::<Store>();
        let contacts = Rc::new(
            store
                .contacts()
                .log_err("read the contacts")
                .unwrap_or_default(),
        );
        let subject = new_field(Field::Subject, &draft.subject, window, cx);
        let body = new_field(Field::Body, &draft.body, window, cx);
        // Written as rich text: a reply's quote, a draft's formatting.
        if let Some(rich) = draft.rich.as_deref().and_then(Rich::from_json) {
            body.update(cx, |field, cx| field.set_rich(&rich, rich.text.len(), cx));
        }
        // A reply's quote is hidden until it's asked for, as when it's read.
        let quote = draft.in_reply_to.and_then(|_| {
            body.update(cx, |field, cx| {
                let (written, quote) = field.rich_text().split_reply_quote()?;
                field.set_rich(&written, written.text.len(), cx);
                Some(quote)
            })
        });
        // A forward's message shows under the signature from the start, as it's sent.
        let forwarded = (draft.in_reply_to.is_none())
            .then(|| {
                body.update(cx, |field, cx| {
                    let (written, forwarded) = field.rich_text().split_forward()?;
                    field.set_rich(&written, written.text.len(), cx);
                    Some(forwarded)
                })
            })
            .flatten();

        let mut subscriptions = Vec::new();
        for (field, entity) in Field::ALL
            .into_iter()
            .zip([&to, &cc, &bcc, &subject, &body])
        {
            subscriptions.push(cx.subscribe_in(
                entity,
                window,
                move |this, _, event, window, cx| match event {
                    TextFieldEvent::Changed => {
                        if field.addresses() {
                            this.typed(field, window, cx);
                        }
                        if field == Field::To {
                            this.recipients_changed(window, cx);
                        }
                        this.edited(cx);
                    }
                    TextFieldEvent::ExitDown => {
                        if let Some(below) = this.step_shown(field, true, cx) {
                            this.focus_field(below, false, window, cx)
                        } else if field == Field::Body && this.under_signature.is_some() {
                            this.focus_under_signature(window, cx);
                        } else if field == Field::Body {
                            this.focus_files(window, cx);
                        }
                    }
                    TextFieldEvent::ExitUp => {
                        if let Some(above) = this.step_shown(field, false, cx) {
                            this.focus_field(above, true, window, cx)
                        }
                    }
                    TextFieldEvent::SpellingResolved { range, new_len } => {
                        let index = field as usize;
                        let fields = this.fields();
                        this.spelling
                            .resolved(&fields, index, range, *new_len, window, cx);
                    }
                    TextFieldEvent::OpenLink(_)
                    | TextFieldEvent::OpenPicture(_)
                    | TextFieldEvent::PictureFailed(_)
                    | TextFieldEvent::ImageChosen { .. } => {}
                },
            ));
        }
        // However it goes (another page, another thread), what's written is kept, and the
        // keyboard goes back.
        cx.on_release(|this, cx| {
            this.finish(cx).log_err("keep the draft");
            if let Some(id) = this.keyboard_before.take() {
                let window = this.window;
                cx.defer(move |cx| {
                    window
                        .update(cx, |_, window, _| input_source::restore(&id, window))
                        .ok();
                });
            }
        })
        .detach();

        let keyboard_before = input_source::current(window);
        let mut this = Self {
            kind,
            draft_id: start.draft_id,
            in_reply_to: draft.in_reply_to,
            saved: start.draft_id.map(|_| draft.clone()),
            to,
            cc,
            bcc,
            subject,
            body,
            quote,
            under_signature: None,
            quote_turned: None,
            language,
            language_fixed: start.language_fixed,
            error: None,
            touched: false,
            finished: false,
            on_page,
            scroll,
            last_field: start.focus,
            spelling: SpellingWalk::default(),
            keyboard_before,
            window: window.window_handle(),
            sheet_bounds: Rc::default(),
            focus_handle: cx.focus_handle(),
            suggesting: None,
            contacts,
            pills,
            selected_pill: None,
            pill_edits: Vec::new(),
            editing: None,
            asked: [false; 2],
            came_from: Field::To,
            rows_shown: [false; 2],
            shaking: None,
            band_menu: None,
            closed_menu: None,
            band_stuck: Rc::default(),
            files: start.files,
            carrying: start.carrying,
            files_focus: cx.focus_handle(),
            file_row: 0,
            dropping: None,
            files_notice: None,
            _uploads: None,
            _save_task: None,
            _subscriptions: subscriptions,
        };
        this.show_placeholder(cx);
        this.watch_uploads(cx);
        if let Some(forwarded) = forwarded {
            this.show_under_signature(&forwarded, window, cx);
        }
        // A reply starts above the quoted text.
        let at_end = start.focus != Field::Body || start.draft_id.is_some();
        this.focus_field(start.focus, at_end, window, cx);
        input_source::select_for(language, window);
        this
    }

    /// What's being written, under my name beside its sheet.
    pub fn heading(&self) -> &'static str {
        match self.kind {
            ComposeKind::New => "New message",
            ComposeKind::Reply(_) => "Reply",
            ComposeKind::Forward(_) => "Forward",
            ComposeKind::Draft(_) => "Draft",
        }
    }

    /// Whether the keyboard is in it (the mouse over the thread doesn't change its current
    /// message then).
    pub fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.contains_focused(window, cx)
    }

    /// Gives the keyboard back to the field that had it last, as it was.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.field(self.last_field).focus_handle(cx), cx);
    }

    fn field(&self, field: Field) -> &Entity<TextField> {
        match field {
            Field::To => &self.to,
            Field::Cc => &self.cc,
            Field::Bcc => &self.bcc,
            Field::Subject => &self.subject,
            Field::Body => &self.body,
        }
    }

    fn focused_field(&self, window: &Window, cx: &App) -> Option<Field> {
        Field::ALL
            .into_iter()
            .find(|field| self.field(*field).focus_handle(cx).is_focused(window))
    }

    fn focus_field(
        &mut self,
        field: Field,
        at_end: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.last_field != field {
            self.finish_typing(self.last_field, window, cx);
        }
        self.last_field = field;
        self.suggesting = None;
        self.selected_pill = None;
        let field = self.field(field).clone();
        window.focus(&field.focus_handle(cx), cx);
        field.update(cx, |field, cx| field.move_cursor_to(at_end, window, cx));
    }

    /// Gives the keyboard back to `field`, its cursor where it was.
    fn return_to(&mut self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        self.last_field = field;
        self.suggesting = None;
        self.selected_pill = None;
        window.focus(&self.field(field).focus_handle(cx), cx);
    }

    /// Whether `field` has anyone in it: its pills, or what's typed.
    fn has_anyone(&self, field: Field, cx: &App) -> bool {
        !self.pills(field).is_empty() || !self.field(field).read(cx).text().trim().is_empty()
    }

    /// Whether `field` shows: Cc and Bcc with anyone in them, or asked for; the others always.
    fn shows(&self, field: Field, cx: &App) -> bool {
        field
            .copy()
            .is_none_or(|copy| self.asked[copy] || self.has_anyone(field, cx))
    }

    /// The field after `field` (`forward`) or before it that shows, for Tab, ⇧Tab and the arrows
    /// out of a field.
    fn step_shown(&self, field: Field, forward: bool, cx: &App) -> Option<Field> {
        let mut next = field.step(forward)?;
        while !self.shows(next, cx) {
            next = next.step(forward)?;
        }
        Some(next)
    }

    /// Cc or Bcc asked for (its word on To's row, or its key): it shows, the cursor in it.
    fn show_copy(&mut self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        let Some(copy) = field.copy() else {
            return;
        };
        self.asked[copy] = true;
        self.came_from = (self.focused_field(window, cx))
            .filter(|focused| *focused != field)
            .unwrap_or(Field::To);
        self.focus_field(field, true, window, cx);
        cx.notify();
    }

    /// ⌥⌘C or ⌥⌘B: Cc or Bcc. Hidden, it shows, the cursor in it; showing, the cursor goes to
    /// it; in it and empty, it goes again, the cursor back where it was; with anyone in it, it
    /// shakes (only taking them out hides it).
    fn toggle_copy(&mut self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        let Some(copy) = field.copy() else {
            return;
        };
        if !self.shows(field, cx) {
            return self.show_copy(field, window, cx);
        }
        if self.focused_field(window, cx) != Some(field) {
            return self.focus_field(field, true, window, cx);
        }
        if self.has_anyone(field, cx) {
            if !cx.reduce_motion() {
                self.shaking = Some((field, crate::now(cx)));
                debug_log(format_args!("shook the {} row", field.name()));
            }
            cx.notify();
            return;
        }
        self.asked[copy] = false;
        let back = Some(self.came_from)
            .filter(|back| *back != field && self.shows(*back, cx))
            .unwrap_or(Field::To);
        self.return_to(back, window, cx);
        cx.notify();
    }

    /// How far to the side the row shaking is now, asking for another frame while it shakes.
    fn shaken(&mut self, window: &mut Window, cx: &App) -> Option<(Field, f32)> {
        let (field, started) = self.shaking?;
        let elapsed = crate::now(cx).saturating_duration_since(started);
        if elapsed >= shake::DURATION {
            self.shaking = None;
            return None;
        }
        window.request_animation_frame();
        Some((field, shake::at(elapsed)))
    }

    /// A field's pills: none for the subject and the text.
    fn pills(&self, field: Field) -> &[Address] {
        field.slot().map_or(&[], |slot| &self.pills[slot])
    }

    /// What's typed in a field of addresses changed: what a comma or a semicolon finished goes
    /// in as pills (the suggestion highlighted, if it was for that), the rest stays to go on
    /// typing; then the contacts to suggest for it. The pills' changes before are for good.
    fn typed(&mut self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_pill = None;
        self.pill_edits.clear();
        let text = self.field(field).read(cx).text().to_string();
        let (done, rest) = address::finished(&text);
        if rest.len() < text.len() {
            let rest = rest.to_string();
            let before = text[..text.len() - rest.len()].trim_end_matches([',', ';', ' ']);
            let suggested = self
                .suggesting
                .take()
                .filter(|suggesting| suggesting.field == field && suggesting.query == before.trim())
                .and_then(|suggesting| suggesting.items.get(suggesting.selected?).cloned());
            let done = match suggested {
                Some(suggestion) if done.len() == 1 => {
                    debug_log(format_args!("picked suggestion {}", suggestion.address));
                    vec![suggestion.recipient()]
                }
                _ => done,
            };
            self.add_pills(field, done, before.trim().to_string());
            self.field(field)
                .update(cx, |input, cx| input.set_text(&rest, rest.len(), cx));
            self.pills_changed(field, window, cx);
        }
        self.suggest(field, cx);
    }

    /// `addresses` go in at the end of `field`'s pills (or where the one being edited was),
    /// made of what was `typed`.
    fn add_pills(&mut self, field: Field, addresses: Vec<Address>, typed: String) {
        let Some(slot) = field.slot() else {
            return;
        };
        let editing = self.editing.take_if(|(editing, ..)| *editing == field);
        let mut index = editing.map_or(usize::MAX, |(_, index, _)| index);
        for (n, address) in addresses.into_iter().enumerate() {
            debug_log(format_args!("added {} to {}", address.email, field.name()));
            index = index.min(self.pills[slot].len());
            self.pill_edits.push(PillEdit::Added {
                field,
                index,
                // Taken back, the first gives back what was typed.
                typed: if n == 0 { typed.clone() } else { String::new() },
            });
            self.pills[slot].insert(index, address);
            index += 1;
        }
    }

    /// What's typed in a field of addresses, as the field's left (Tab, Return, another field),
    /// goes in as its pills.
    fn finish_typing(&mut self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        if !field.addresses() {
            return;
        }
        let typed = self.field(field).read(cx).text().to_string();
        let addresses = address::parse_list(&typed);
        if addresses.is_empty() {
            // A pill being edited, emptied, is gone.
            self.editing.take_if(|(editing, ..)| *editing == field);
            return;
        }
        self.add_pills(field, addresses, typed);
        self.field(field)
            .update(cx, |input, cx| input.set_text("", 0, cx));
        self.pills_changed(field, window, cx);
    }

    /// A field's pills changed: To's leads the language, and the draft's saved.
    fn pills_changed(&mut self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        if field == Field::To {
            self.show_placeholder(cx);
            self.recipients_changed(window, cx);
        }
        self.edited(cx);
    }

    /// "Recipients" in To while it has none.
    fn show_placeholder(&self, cx: &mut App) {
        let placeholder = if self.pills[0].is_empty() {
            Field::To.placeholder()
        } else {
            ""
        };
        self.to
            .update(cx, |to, cx| to.set_placeholder(placeholder, cx));
    }

    /// The field of addresses with the keyboard, if it's at the start of what's typed there,
    /// with pills before it: where ⌫ and ← go to them.
    fn at_pills(&self, window: &Window, cx: &App) -> Option<Field> {
        let field = self.focused_field(window, cx)?;
        let selection = self.field(field).read(cx).selection();
        (selection == (0..0) && !self.pills(field).is_empty()).then_some(field)
    }

    /// The pill selected, in the field with the keyboard.
    fn selected_pill(&self, window: &Window, cx: &App) -> Option<(Field, usize)> {
        self.selected_pill
            .filter(|(field, _)| self.focused_field(window, cx) == Some(*field))
    }

    fn select_pill(&mut self, field: Field, index: usize, cx: &mut Context<Self>) {
        let Some(address) = self.pills(field).get(index) else {
            return;
        };
        debug_log(format_args!(
            "selected pill {} in {}",
            address.email,
            field.name()
        ));
        self.selected_pill = Some((field, index));
        self.suggesting = None;
        cx.notify();
    }

    /// ⌫, ⌦ or its ×: pill `index` taken away; or, to `edit`, out into what's typed (a
    /// double-click), to fix.
    fn remove_pill(
        &mut self,
        field: Field,
        index: usize,
        edit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(slot) = field.slot().filter(|slot| index < self.pills[*slot].len()) else {
            return;
        };
        // What's typed already goes in as pills first, not lost to the one to edit: before it, if
        // they go where another being edited was.
        let index = if edit {
            let count = self.pills[slot].len();
            let editing = self.editing.as_ref().filter(|(other, ..)| *other == field);
            let at = editing.map_or(count, |(_, at, _)| *at);
            self.finish_typing(field, window, cx);
            let added = self.pills[slot].len() - count;
            if at <= index { index + added } else { index }
        } else {
            index
        };
        let address = self.pills[slot].remove(index);
        let input = self.field(field).clone();
        let typed = input.read(cx).text().to_string();
        let what = if edit { "editing" } else { "removed" };
        let from = if edit { "in" } else { "from" };
        debug_log(format_args!(
            "{what} {} {from} {}",
            address.email,
            field.name()
        ));
        if edit {
            let text = address.header();
            input.update(cx, |input, cx| input.set_text(&text, text.len(), cx));
            self.editing = Some((field, index, address.clone()));
        }
        self.pill_edits.push(PillEdit::Removed {
            field,
            index,
            address,
            typed,
        });
        self.selected_pill = None;
        self.pills_changed(field, window, cx);
        if edit {
            self.suggest(field, cx);
        }
    }

    /// ⌘Z, after a change to the pills: it's taken back, and what was typed then with it.
    fn undo_pills(&mut self, edit: PillEdit, window: &mut Window, cx: &mut Context<Self>) {
        let field = edit.field();
        let Some(slot) = field.slot() else {
            return;
        };
        let pills = &mut self.pills[slot];
        let typed = match edit {
            PillEdit::Added { index, typed, .. } => {
                if index < pills.len() {
                    let address = pills.remove(index);
                    debug_log(format_args!(
                        "took back {} from {}",
                        address.email,
                        field.name()
                    ));
                }
                typed
            }
            PillEdit::Removed {
                index,
                address,
                typed,
                ..
            } => {
                self.editing = None;
                debug_log(format_args!(
                    "put back {} in {}",
                    address.email,
                    field.name()
                ));
                pills.insert(index.min(pills.len()), address);
                typed
            }
        };
        self.field(field)
            .update(cx, |input, cx| input.set_text(&typed, typed.len(), cx));
        self.selected_pill = None;
        self.pills_changed(field, window, cx);
        self.suggest(field, cx);
    }

    /// ⌫: the pill selected goes; at the start of what's typed, the last is selected.
    fn pill_backspace(&mut self, _: &PillBackspace, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((field, index)) = self.selected_pill(window, cx) {
            self.remove_pill(field, index, false, window, cx);
        } else if let Some(field) = self.at_pills(window, cx) {
            self.select_pill(field, self.pills(field).len() - 1, cx);
        } else {
            cx.propagate();
        }
    }

    /// ⌦: the pill selected goes.
    fn pill_delete(&mut self, _: &PillDelete, window: &mut Window, cx: &mut Context<Self>) {
        match self.selected_pill(window, cx) {
            Some((field, index)) => self.remove_pill(field, index, false, window, cx),
            None => cx.propagate(),
        }
    }

    /// ←: the pill before the one selected; at the start of what's typed, the last.
    fn pill_left(&mut self, _: &PillLeft, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((field, index)) = self.selected_pill(window, cx) {
            self.select_pill(field, index.saturating_sub(1), cx);
        } else if let Some(field) = self.at_pills(window, cx) {
            self.select_pill(field, self.pills(field).len() - 1, cx);
        } else {
            cx.propagate();
        }
    }

    /// →: the pill after the one selected; past the last, back to what's typed.
    fn pill_right(&mut self, _: &PillRight, window: &mut Window, cx: &mut Context<Self>) {
        match self.selected_pill(window, cx) {
            Some((field, index)) if index + 1 < self.pills(field).len() => {
                self.select_pill(field, index + 1, cx)
            }
            Some(_) => {
                self.selected_pill = None;
                cx.notify();
            }
            None => cx.propagate(),
        }
    }

    /// Escape with a pill selected: none is. Editing one: it's put back as it was.
    fn pill_escape(&mut self, _: &PillEscape, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self.focused_field(window, cx);
        if let Some((field, index, address)) =
            (self.editing).take_if(|(field, ..)| Some(*field) == focused)
            && let Some(slot) = field.slot()
        {
            debug_log(format_args!(
                "put back {} in {}",
                address.email,
                field.name()
            ));
            let pills = &mut self.pills[slot];
            pills.insert(index.min(pills.len()), address);
            self.pill_edits.clear();
            self.suggesting = None;
            self.field(field)
                .update(cx, |input, cx| input.set_text("", 0, cx));
            return self.pills_changed(field, window, cx);
        }
        match self.selected_pill(window, cx) {
            Some(_) => {
                self.selected_pill = None;
                cx.notify();
            }
            None => cx.propagate(),
        }
    }

    /// ⌘Z in a field of addresses: the last change to its pills, if nothing's been typed since;
    /// otherwise the field's own undo.
    fn pill_undo(&mut self, _: &PillUndo, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self.focused_field(window, cx);
        match self.pill_edits.pop() {
            Some(edit) if Some(edit.field()) == focused => self.undo_pills(edit, window, cx),
            edit => {
                self.pill_edits.extend(edit);
                cx.propagate();
            }
        }
    }

    /// What's typed in an address field changed: the contacts to suggest for it
    /// (`contacts::suggest`), none of those in the field already.
    fn suggest(&mut self, field: Field, cx: &mut Context<Self>) {
        cx.notify();
        let entity = self.field(field).read(cx);
        let (text, selection) = (entity.text().to_string(), entity.selection());
        let query = text.trim();
        // A whole recipient (`Name <email>`) isn't looked for again.
        if !selection.is_empty() || query.is_empty() || query.contains('<') {
            self.suggesting = None;
            return;
        }
        let taken: Vec<String> = self
            .pills(field)
            .iter()
            .map(|recipient| recipient.email.clone())
            .collect();
        let items = contacts::suggest(&self.contacts, query, &taken);
        if items.is_empty() {
            debug_log(format_args!("suggested nothing for \"{query}\""));
            self.suggesting = None;
            return;
        }
        let shown: Vec<&str> = items.iter().map(|item| item.address.as_str()).collect();
        debug_log(format_args!(
            "suggested for \"{query}\": {}",
            shown.join(", ")
        ));
        // An address typed whole is the one highlighted, whatever comes before it. If it's none of
        // theirs (only in one: `novakova@…` in `jana.novakova@…`), nothing is: it goes in as typed.
        let selected = (items.iter())
            .position(|item| item.address.eq_ignore_ascii_case(query))
            .or_else(|| (!address::is_valid(query)).then_some(0));
        self.suggesting = Some(Suggesting {
            field,
            query: query.to_string(),
            items,
            selected,
        });
    }

    /// ↓ (or ↑, `step` -1) in the suggestions: the next one, around; from none, the first (or
    /// last).
    fn step_suggestion(&mut self, step: isize, cx: &mut Context<Self>) {
        if let Some(suggesting) = &mut self.suggesting {
            let count = suggesting.items.len() as isize;
            let from = match suggesting.selected {
                Some(index) => index as isize,
                None if step > 0 => -1,
                None => 0,
            };
            suggesting.selected = Some((from + step).rem_euclid(count) as usize);
            cx.notify();
        }
    }

    /// Return, Tab or a click: suggestion `index` goes in as a pill, in place of what was typed
    /// for it.
    fn pick_suggestion(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(suggesting) = self.suggesting.take() else {
            return;
        };
        let Some(suggestion) = suggesting.items.get(index) else {
            return;
        };
        let field = suggesting.field;
        let input = self.field(field).clone();
        let typed = input.read(cx).text().trim().to_string();
        debug_log(format_args!("picked suggestion {}", suggestion.address));
        self.pill_edits.clear();
        self.add_pills(field, vec![suggestion.recipient()], typed);
        input.update(cx, |input, cx| input.set_text("", 0, cx));
        self.pills_changed(field, window, cx);
    }

    fn dismiss_suggestions(&mut self, cx: &mut Context<Self>) {
        if self.suggesting.take().is_some() {
            debug_log(format_args!("dismissed the suggestions"));
            cx.notify();
        }
    }

    /// The suggestions, under the field they're for: a row for each address, all alike, the
    /// contact's picture, their name and the address (a contact's in their order). The one Return
    /// picks is highlighted; the mouse highlights the one under it.
    fn render_suggestions(&self, suggesting: &Suggesting, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx).clone();
        let rows = suggesting.items.iter().enumerate().map(|(index, item)| {
            let selected = suggesting.selected == Some(index);
            let (text, faint) = if selected {
                (theme.accent_text, theme.accent_text.opacity(0.75))
            } else {
                (theme.text, theme.secondary_text)
            };
            let picture = avatars::of(item.contact, cx);
            // Beside their name, `<address>`, as a name and its address go together; with no
            // name, the address alone, as their name.
            let named = !item.name.is_empty();
            let address = div()
                .min_w_0()
                .when(named, |address| address.text_color(faint))
                .child(match named {
                    true => format!("<{}>", item.address),
                    false => item.address.to_string(),
                });
            div()
                .id(("suggestion", index))
                .relative()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(8.))
                .py(px(5.))
                .rounded(px(7.))
                .cursor_pointer()
                .text_color(text)
                .when(selected, |row| row.bg(theme.accent))
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .child(margin::picture_of(SUGGESTION_PICTURE, picture, &theme))
                        .child(layout::logged(format!("suggestion {index} picture"))),
                )
                .when(named, |row| {
                    row.child(
                        div()
                            .flex_none()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(item.name.clone()),
                    )
                })
                .child(address)
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if let Some(suggesting) = this.suggesting.as_mut().filter(|_| *hovered) {
                        suggesting.selected = Some(index);
                        cx.notify();
                    }
                }))
                // The keyboard stays in the field.
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        this.pick_suggestion(index, window, cx);
                    }),
                )
                .child(layout::logged(format!("suggestion {index}")))
        });
        theme::menu_panel(cx)
            .min_w(px(380.))
            .text_size(ui_px(SUGGESTION_SIZE))
            .line_height(ui_px(SUGGESTION_LINE_HEIGHT))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.dismiss_suggestions(cx)))
            .children(rows)
            .into_any_element()
    }

    /// The fields in their order, as ⌘S goes through them (`Field as usize`).
    fn fields(&self) -> [Entity<TextField>; 5] {
        Field::ALL.map(|field| self.field(field).clone())
    }

    /// ⌘S: the closest misspelled word behind the cursor, then the one before it.
    fn previous_misspelling(
        &mut self,
        _: &PreviousMisspelling,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fields = self.fields();
        self.spelling.go(&fields, Direction::Back, window, cx);
    }

    /// The field being left finishes the word typed last, which gets its diacritics (as a space
    /// would give them: `TextField::finish_word`).
    fn leave_field(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = self.focused_field(window, cx) {
            let field = self.field(field).clone();
            field.update(cx, |field, cx| field.finish_word(window, cx));
        }
    }

    /// Tab (and Return in a one-line field): the next field, or in a spelling menu, the next
    /// misspelled word.
    fn next_field(&mut self, _: &NextField, window: &mut Window, cx: &mut Context<Self>) {
        // Contacts suggested under the field: the one highlighted goes in first.
        let highlighted = self
            .suggesting
            .as_ref()
            .filter(|suggesting| Some(suggesting.field) == self.focused_field(window, cx))
            .and_then(|suggesting| suggesting.selected);
        if let Some(index) = highlighted {
            self.pick_suggestion(index, window, cx);
        }
        self.suggesting = None;
        let fields = self.fields();
        if SpellingWalk::menu_open(&fields, window, cx) {
            return self.spelling.go(&fields, Direction::Forward, window, cx);
        }
        self.leave_field(window, cx);
        if let Some(field) = self.focused_field(window, cx) {
            self.finish_typing(field, window, cx);
        }
        // Past Cc and Bcc while they're hidden.
        let next = (self.focused_field(window, cx))
            .and_then(|field| self.step_shown(field, true, cx))
            .unwrap_or(Field::Body);
        self.focus_field(next, next != Field::Body, window, cx);
    }

    /// ⇧Tab: the field before, or in a spelling menu, the misspelled word before.
    fn previous_field(&mut self, _: &PreviousField, window: &mut Window, cx: &mut Context<Self>) {
        let fields = self.fields();
        if SpellingWalk::menu_open(&fields, window, cx) {
            return self.spelling.go(&fields, Direction::Back, window, cx);
        }
        self.leave_field(window, cx);
        if let Some(field) = self.focused_field(window, cx) {
            self.finish_typing(field, window, cx);
        }
        let previous = (self.focused_field(window, cx))
            .and_then(|field| self.step_shown(field, false, cx))
            .unwrap_or(Field::To);
        self.focus_field(previous, true, window, cx);
    }

    /// What's written, the addresses as a message's header has them.
    fn draft(&self, cx: &App) -> Draft {
        let written = self.body.read(cx).rich_text();
        let shown = (self.under_signature.as_ref()).map(|(field, _)| field.read(cx).rich_text());
        let quote = (self.quote.clone().or(shown)).filter(|quote| !quote.is_blank());
        let body = match quote {
            Some(quote) => written.with_quote(&quote),
            None => written,
        };
        let header = |field: Field| address::header_list(&self.recipients(field, cx));
        Draft {
            to: header(Field::To),
            cc: header(Field::Cc),
            bcc: header(Field::Bcc),
            subject: self.subject.read(cx).text().to_string(),
            body: body.to_text(),
            rich: Some(body.to_json()),
            language: self.language,
            in_reply_to: self.in_reply_to,
        }
    }

    /// A field's recipients: its pills, and what's typed after them.
    fn recipients(&self, field: Field, cx: &App) -> Vec<Address> {
        let mut recipients = self.pills(field).to_vec();
        recipients.extend(address::parse_list(self.field(field).read(cx).text()));
        recipients
    }

    /// Nothing written, and no file: not kept.
    fn is_empty(&self, draft: &Draft) -> bool {
        Self::is_blank(draft) && !self.has_files()
    }

    fn is_blank(draft: &Draft) -> bool {
        draft.to.is_empty()
            && draft.cc.is_empty()
            && draft.bcc.is_empty()
            && draft.subject.trim().is_empty()
            && draft.body.trim().is_empty()
    }

    /// The language follows the first recipient with a language rule, until picked by hand.
    fn recipients_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        if self.language_fixed {
            return;
        }
        let mut to = self.recipients(Field::To, cx);
        to.retain(|recipient| address::is_valid(&recipient.email));
        if to.is_empty() {
            return;
        }
        let rules = cx.global::<Store>().language_rules();
        let rules = rules.log_err("read the language rules").unwrap_or_default();
        let language =
            (to.iter()).find_map(|recipient| languages::language_for(&recipient.email, &rules));
        if let Some(language) = language
            && language != self.language
        {
            self.apply_language(language, window, cx);
        }
    }

    fn apply_language(&mut self, language: Language, window: &mut Window, cx: &mut Context<Self>) {
        self.language = language;
        for field in [&self.subject, &self.body] {
            field.update(cx, |field, cx| field.set_language(language, cx));
        }
        input_source::select_for(language, window);
        log::debug!("compose language: {}", language.code());
        self.edited(cx);
        cx.notify();
    }

    /// ⌘L: the next language. Picked by hand, it stays, and new messages start in it.
    fn toggle_language(&mut self, _: &ToggleLanguage, window: &mut Window, cx: &mut Context<Self>) {
        self.close_band_menu(cx);
        self.pick_language(self.language.next(), window, cx);
    }

    fn edited(&mut self, cx: &mut Context<Self>) {
        self.touched = true;
        self._save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            this.update(cx, |this, cx| {
                this.try_save(cx);
            })
            .ok();
        }));
        cx.notify();
    }

    fn try_save(&mut self, cx: &mut Context<Self>) -> bool {
        if let Err(error) = self.save(cx) {
            self.error = Some(format!("{error:#}").into());
            cx.notify();
            return false;
        }
        true
    }

    /// Saves the draft if it changed. A message with nothing written isn't kept, nor one that's
    /// as it started (a reply that was only opened).
    fn save(&mut self, cx: &mut App) -> Result<()> {
        self._save_task = None;
        if self.finished {
            return Ok(());
        }
        let draft = self.draft(cx);
        if self.saved.as_ref() == Some(&draft)
            || (self.draft_id.is_none() && (self.is_empty(&draft) || !self.touched))
        {
            return Ok(());
        }
        self.keep(draft, cx)?;
        Ok(())
    }

    /// `draft` saved, with the files it carries: its id. As a new one if it's no longer a draft
    /// here (deleted on the server, sent from another window): nothing written is lost.
    fn keep(&mut self, draft: Draft, cx: &mut App) -> Result<EmailId> {
        let (id, files) = cx
            .global::<Store>()
            .save_draft_with_files(self.draft_id, &draft, &self.files, Utc::now())
            .context("Couldn't save the draft")?;
        if self.draft_id != Some(id) {
            log::debug!("saved draft {id}");
        }
        self.draft_id = Some(id);
        self.saved = Some(draft);
        if let Some(files) = files {
            self.files_carried(files);
        }
        self.error = None;
        mail::draft_changed(cx);
        Ok(id)
    }

    /// Whether the draft saved is still one here. A failed read says it is: what's done with it
    /// next fails, and says so.
    fn still_draft(&self, cx: &App) -> bool {
        self.draft_id.is_some_and(|id| {
            let in_drafts = cx.global::<Store>().in_drafts(id);
            in_drafts.log_err("look for the draft").unwrap_or(true)
        })
    }

    /// Done for now: keeps what's written as a draft, and drops a draft that's been emptied.
    /// Kept, its sheet folds up into an envelope that flies to Drafts, from where it is
    /// (`MailEvent::DraftKept`).
    fn finish(&mut self, cx: &mut App) -> Result<()> {
        if self.finished {
            return Ok(());
        }
        let draft = self.draft(cx);
        if self.is_empty(&draft) {
            if let Some(id) = self.draft_id {
                cx.global::<Store>()
                    .delete_draft(id)
                    .context("Couldn't delete the empty draft")?;
                self.draft_id = None;
                mail::draft_changed(cx);
            }
        } else {
            self.save(cx)?;
        }
        // Deleted or sent elsewhere, with nothing written since: there's none to keep.
        if !self.still_draft(cx) {
            self.draft_id = None;
        }
        if let Some(id) = self.draft_id {
            let from = self.visible_sheet_bounds().map(|bounds| flight::Origin {
                window: self.window,
                bounds,
            });
            mail::draft_kept(id, from, cx);
        }
        self.finished = true;
        Ok(())
    }

    /// The keyboard back to the one there was when writing started.
    fn restore_keyboard(&mut self, window: &Window) {
        if let Some(id) = self.keyboard_before.take() {
            input_source::restore(&id, window);
        }
    }

    /// Closed now, it would be kept as a draft: something's written in it (saved already, or
    /// written since it opened).
    pub fn keeps_draft(&self) -> bool {
        self.draft_id.is_some() || self.touched
    }

    /// Escape, ⌘W: closed, the draft kept.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        if !self.leave(window, cx) {
            return;
        }
        log::debug!("closed compose");
        cx.emit(ComposeEvent::Closed {
            kept: self.draft_id,
        });
    }

    /// Done here, quietly (another message is written in its place): the draft kept, and the
    /// keyboard back.
    pub fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Err(error) = self.finish(cx) {
            self.error = Some(format!("{error:#}").into());
            cx.notify();
            return false;
        }
        self.restore_keyboard(window);
        true
    }

    /// ⇧⌘⌫, or the band's bin: discards the draft, asking first if anything's written.
    fn ask_to_discard(&mut self, _: &DiscardDraft, window: &mut Window, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        let draft = self.draft(cx);
        let kept = self.still_draft(cx);
        let loses = match self.draft_id {
            // Deleted or sent elsewhere: only what's written since is lost.
            Some(_) => kept || self.saved.as_ref() != Some(&draft),
            None => self.touched && !self.is_empty(&draft),
        };
        if !loses {
            return self.discard(window, cx);
        }
        let back = match window.root::<EmailWindow>().flatten() {
            _ if self.draft_id.is_some() && !kept => Back::Nothing,
            Some(_) => Back::UndoInMainWindow,
            None => Back::Undo,
        };
        let what = match self.draft_id {
            Some(id) => format!("discarding draft {id}"),
            None => "discarding a draft".to_string(),
        };
        let this = cx.entity().downgrade();
        // The window's root asks: not from within this view's own update.
        window.defer(cx, move |window, cx| {
            let words = Words::discard_draft(back);
            let about = vec![About::Button("discard")];
            confirm::ask_in_window(words, what, about, window, cx, move |window, cx| {
                this.update(cx, |this, cx| this.discard(window, cx)).ok();
            });
        });
    }

    /// Deletes the draft for good (`MailAction::Delete` on a draft: ⌘Z brings it back), with
    /// what's written since it was last saved.
    fn discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        // Deleted or sent elsewhere already: nothing to delete, and that message is left alone.
        let gone = self.draft_id.is_some() && !self.still_draft(cx);
        if !gone && !self.try_save(cx) {
            return;
        }
        if let Some(id) = self.draft_id.filter(|_| !gone) {
            let mail = mail::mail(cx);
            match mail.update(cx, |mail, cx| mail.perform(MailAction::Delete, id, cx)) {
                Ok(Some(_)) => log::info!("discarded draft {id}"),
                Ok(None) => {}
                Err(error) => {
                    self.error = Some(format!("Couldn't discard the draft: {error:#}").into());
                    cx.notify();
                    return;
                }
            }
        }
        self.finished = true;
        self.restore_keyboard(window);
        cx.emit(ComposeEvent::Discarded);
    }

    fn send(&mut self, _: &Send, window: &mut Window, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        // Saved first, as it is (sent as it started, all the same): a save still to come would
        // take away what's said here.
        self.touched = true;
        // The draft deleted meanwhile (on the server, say): kept again, to send. One that's been
        // sent stays as it is, and sending it again is refused.
        let gone = self.draft_id.is_some_and(|id| {
            let email = cx.global::<Store>().email(id);
            email.is_ok_and(|email| email.is_none())
        });
        if gone {
            self.saved = None;
        }
        if !self.try_save(cx) {
            return;
        }
        let draft = self.draft(cx);
        // A file the server won't take, or that's gone from here before it was uploaded.
        self.reload_files(cx);
        if let Some(why) = self.files_refusal(cx) {
            log::info!("refused sending: its attachments");
            self.error = Some(why.into());
            cx.notify();
            return;
        }
        if let Err(error) = address::validate_recipients(&draft.to, &draft.cc, &draft.bcc) {
            self.error = Some(error.into());
            cx.notify();
            return;
        }
        // Nothing goes to anyone blocked: `refused sending to blocked A, B`.
        let lists = [draft.to.as_str(), draft.cc.as_str(), draft.bcc.as_str()];
        let blocked = (cx.global::<Store>().blocked_recipients(&lists))
            .log_err("look for blocked recipients")
            .unwrap_or_default();
        if !blocked.is_empty() {
            let addresses: Vec<&str> = blocked.iter().map(|b| b.address.as_str()).collect();
            log::info!("refused sending to blocked {}", addresses.join(", "));
            self.error = Some(blocked_words(&blocked).into());
            cx.notify();
            return;
        }
        let Some(id) = self.draft_id else {
            return;
        };
        let store = cx.global::<Store>();
        let sent = store
            .signature(self.language)
            .and_then(|signature| store.send_draft(id, &signature, Utc::now()));
        if let Err(error) = sent {
            self.error = Some(format!("Couldn't send it: {error:#}").into());
            cx.notify();
            return;
        }
        log::info!("sent email {id}");
        self.finished = true;
        // On a page of its own, its sheet folds up into an envelope that flies to Sent, from where
        // it is. A reply stays in its thread: the thread folds it up and unfolds it in place.
        let from = self
            .visible_sheet_bounds()
            .filter(|_| self.on_page)
            .map(|bounds| flight::Origin {
                window: window.window_handle(),
                bounds,
            });
        mail::mail(cx).update(cx, |_, cx| cx.emit(MailEvent::Sent { id, from }));
        self.restore_keyboard(window);
        cx.emit(ComposeEvent::Sent { id });
    }

    /// How tall its sheet was drawn last (a reply's, to fold up in its thread once it's sent).
    pub fn sheet_height(&self) -> Option<f32> {
        Some(self.sheet_bounds.get()?.size.height.as_f32())
    }

    /// The part of the sheet on screen, in the window.
    fn visible_sheet_bounds(&self) -> Option<Bounds<Pixels>> {
        let sheet = self.sheet_bounds.get()?;
        let visible = sheet.intersect(&self.scroll.bounds());
        (visible.size.height > px(0.)).then_some(visible)
    }

    fn render_row(
        &self,
        label: &'static str,
        field: Field,
        suggesting: Option<Field>,
        shaken: Option<(Field, f32)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shift = shaken
            .filter(|(shaking, _)| *shaking == field)
            .map_or(0., |(_, shift)| shift);
        let copies = (field == Field::To)
            .then(|| self.render_copy_words(cx))
            .flatten();
        let menu = self
            .suggesting
            .as_ref()
            .filter(|_| suggesting == Some(field))
            .map(|suggesting| self.render_suggestions(suggesting, cx));
        let pills = self.render_pills(field, cx);
        let theme = theme(cx);
        let addresses = field.addresses();
        div()
            // Its keys go through the suggestions (`bind_keys`).
            .when(menu.is_some(), |row| row.key_context("Suggesting"))
            .relative()
            .left(px(shift))
            .flex()
            .items_center()
            .gap(px(12.))
            .py(px(10.))
            // Its label by the first line of pills, as tall as the rows without.
            .when(addresses, |row| row.items_start().py(px(7.)))
            .border_b_1()
            .border_color(theme.separator)
            // Its label too: a click there goes to the field.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.focus_field(field, true, window, cx);
                    cx.stop_propagation();
                }),
            )
            .child(
                div()
                    .flex_none()
                    .w(ui_px(64.))
                    .text_size(ui_px(14.))
                    .text_color(theme.secondary_text)
                    .when(addresses, |label| {
                        label.h(ui_px(pills::HEIGHT)).flex().items_center()
                    })
                    .child(label),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .text_size(ui_px(16.))
                    .line_height(ui_px(23.))
                    .when(!addresses, |this| this.child(self.field(field).clone()))
                    // Its pills, then what's typed, along the lines they need.
                    .when(addresses, |this| {
                        this.key_context("Addresses")
                            .min_h(ui_px(pills::HEIGHT))
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.))
                            .children(pills)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(80.))
                                    .child(self.field(field).clone()),
                            )
                    })
                    .children(menu.map(|menu| {
                        // Under the row's line, its rows' text in line with the field's.
                        div()
                            .absolute()
                            .top_full()
                            .left(px(-13.))
                            .pt(px(14.))
                            .child(
                                deferred(anchored().snap_to_window_with_margin(px(8.)).child(menu))
                                    .priority(ui::layer::MENUS),
                            )
                    })),
            )
            .children(copies)
            .into_any_element()
    }

    /// At the right end of To, Cc and Bcc while they're hidden: quiet words, a click on one
    /// showing its row, its key in its tooltip. Logged as `cc button at X,Y` (for the tests).
    fn render_copy_words(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = theme(cx);
        let (hover, text) = (theme.hover, theme.text);
        let words: Vec<AnyElement> = [(Field::Cc, "Cc", "A copy (⌥⌘C)")]
            .into_iter()
            .chain([(Field::Bcc, "Bcc", "A blind copy (⌥⌘B)")])
            .filter(|(field, ..)| !self.shows(*field, cx))
            .map(|(field, label, tip)| {
                let what = format!("{} button", field.name());
                div()
                    .id(SharedString::from(what.clone()))
                    .relative()
                    .h(ui_px(27.))
                    .px(px(8.))
                    .rounded(px(7.))
                    .flex()
                    .items_center()
                    .text_size(ui_px(14.))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(theme.secondary_text)
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover).text_color(text))
                    .tooltip(ui::tooltip_text(tip))
                    // The keyboard stays where it is till the row takes it.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            window.prevent_default();
                            this.show_copy(field, window, cx);
                        }),
                    )
                    .child(label)
                    .child(layout::logged(what))
                    .into_any_element()
            })
            .collect();
        (!words.is_empty()).then(|| {
            div()
                .flex_none()
                .h(ui_px(pills::HEIGHT))
                .mr(px(-6.))
                .flex()
                .items_center()
                .gap(px(2.))
                .children(words)
                .into_any_element()
        })
    }

    /// A field's pills (`pills.rs`): a click selects one, a double-click takes it out to edit, its
    /// × takes it away.
    fn render_pills(&self, field: Field, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = theme(cx).clone();
        let selected = self
            .selected_pill
            .filter(|(selected, _)| *selected == field)
            .map(|(_, index)| index);
        (self.pills(field).iter().enumerate())
            .map(|(index, address)| {
                let (kind, label, contact) = pills::label(address, &self.contacts);
                let picture = contact
                    .filter(|_| kind == pills::Kind::Contact)
                    .and_then(|contact| avatars::of(contact, cx));
                let look = pills::Look {
                    kind,
                    label,
                    address: address.email.clone(),
                    contact,
                    tip: pills::tip(address, kind),
                    selected: selected == Some(index),
                    picture,
                };
                let down = cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    this.focus_field(field, true, window, cx);
                    if event.click_count >= 2 {
                        this.remove_pill(field, index, true, window, cx);
                    } else {
                        this.select_pill(field, index, cx);
                    }
                });
                let remove = cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    this.focus_field(field, true, window, cx);
                    this.remove_pill(field, index, false, window, cx);
                });
                pills::render(field.name(), look, down, remove, &theme)
            })
            .collect()
    }

    /// The sheet: the addresses and the subject, the text, the signature under it, a reply's
    /// quote under that (or the button that shows it), and the band at its foot.
    fn render_sheet(
        &mut self,
        theme: &Theme,
        suggesting: Option<Field>,
        shaken: Option<(Field, f32)>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Only shown: a failed read shows none (sending reads it again, and says so). As it's
        // sent, under one `-- ` or a sign-off without it (`store::signature_block`).
        let signature = cx
            .global::<Store>()
            .signature(self.language)
            .unwrap_or_default();
        let signature = crate::store::signature_block(&signature);
        let sheet_bounds = self.sheet_bounds.clone();
        div()
            .id("compose-sheet")
            .relative()
            .px(px(SHEET_PADDING))
            .pt(px(18.))
            .bg(theme.sheet)
            .shadow(theme::sheet_shadow(theme))
            .cursor_text()
            // Files dropped on it are attached; dragged over it, the box shows where they'll go.
            .on_drop(cx.listener(Self::drop_files))
            .on_drag_move(cx.listener(|this, event, _, cx| this.drag_files(event, cx)))
            // A click on the sheet away from the fields goes to the end of the text.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.focus_field(Field::Body, true, window, cx);
                    cx.stop_propagation();
                }),
            )
            .child(
                canvas(
                    move |bounds, _, _| sheet_bounds.set(Some(bounds)),
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .child(self.render_row("To", Field::To, suggesting, shaken, cx))
            .children(self.error.clone().map(|error| {
                div()
                    .pt(px(6.))
                    .text_size(ui_px(13.))
                    .text_color(theme.danger)
                    .child(error)
            }))
            // Cc and Bcc while they're asked for, or have anyone in them.
            .children(
                (self.shows(Field::Cc, cx))
                    .then(|| self.render_row("Cc", Field::Cc, suggesting, shaken, cx)),
            )
            .children(
                (self.shows(Field::Bcc, cx))
                    .then(|| self.render_row("Bcc", Field::Bcc, suggesting, shaken, cx)),
            )
            .child(self.render_row("Subject", Field::Subject, suggesting, shaken, cx))
            .child(
                div()
                    .relative()
                    .pt(px(22.))
                    .text_size(px(BODY_SIZE))
                    .line_height(px(BODY_LINE_HEIGHT))
                    .child(self.body.clone())
                    .child(self.render_link_position()),
            )
            .child(
                div()
                    .mt(px(18.))
                    .text_size(px(BODY_SIZE))
                    .line_height(px(BODY_LINE_HEIGHT))
                    .text_color(theme.signature)
                    .when(signature.trim().is_empty(), |this| {
                        this.text_color(theme.placeholder).child(format!(
                            "No signature for {} (on my card, under Me in Contacts)",
                            self.language.label()
                        ))
                    })
                    .when(!signature.trim().is_empty(), |this| {
                        let color = theme.signature;
                        this.children(
                            signature
                                .lines()
                                .map(|line| div().text_color(color).child(line.to_string())),
                        )
                    }),
            )
            // A reply's button for its quote, under the signature; its quote under it once shown,
            // or a forward's message, as it's sent.
            .children(self.render_quote_button(theme, cx))
            .children(self.under_signature.as_ref().map(|(field, _)| {
                let above = match self.in_reply_to {
                    Some(_) => quote_button::BELOW,
                    None => BODY_LINE_HEIGHT,
                };
                div()
                    .mt(px(above))
                    .text_size(px(BODY_SIZE))
                    .line_height(px(BODY_LINE_HEIGHT))
                    .child(field.clone())
            }))
            .children(self.render_files(theme, window, cx))
            .child(self.render_band(theme, window, cx))
            .into_any_element()
    }

    /// ⌃Q: a reply's quote, hidden, shown under the signature in a field of its own (to edit),
    /// or hidden again, as it was left. The cursor stays where it is, or goes back to the text.
    /// Not a forward's message, which always shows.
    fn toggle_quote(&mut self, _: &ToggleReplyQuote, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_reply_to.is_none() {
            return;
        }
        if let Some(quote) = self.quote.take() {
            self.show_under_signature(&quote, window, cx);
            self.quote_turned = Some(crate::now(cx));
            debug_log(format_args!("compose quote: shown"));
        } else if let Some((field, _)) = self.under_signature.take() {
            self.quote_turned = Some(crate::now(cx));
            let had_keyboard = field.focus_handle(cx).is_focused(window);
            let quote = field.read(cx).rich_text();
            self.quote = (!quote.is_blank()).then_some(quote);
            if had_keyboard {
                self.focus_field(Field::Body, true, window, cx);
            }
            if self.quote.is_some() {
                debug_log(format_args!("compose quote: hidden"));
            }
        }
        cx.notify();
    }

    /// `rich` under the signature, in a field of its own: someone else's words, not
    /// spellchecked; the cursor kept above the band; ↑ from its first line back to the text.
    fn show_under_signature(&mut self, rich: &Rich, window: &mut Window, cx: &mut Context<Self>) {
        let scroll = self.scroll.clone();
        let field = cx.new(|cx| {
            let mut field = TextField::new("", window, cx)
                .multiline(scroll)
                .rich()
                .keep_above(band::HEIGHT);
            field.set_rich(rich, 0, cx);
            field
        });
        let subscription =
            cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
                TextFieldEvent::Changed => this.edited(cx),
                TextFieldEvent::ExitUp => this.focus_field(Field::Body, true, window, cx),
                TextFieldEvent::ExitDown => {
                    this.focus_files(window, cx);
                }
                _ => {}
            });
        self.under_signature = Some((field, subscription));
    }

    /// ↓ on the text's last line, with something under the signature: its start.
    fn focus_under_signature(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((field, _)) = &self.under_signature else {
            return;
        };
        let field = field.clone();
        self.finish_typing(self.last_field, window, cx);
        window.focus(&field.focus_handle(cx), cx);
        field.update(cx, |field, cx| field.move_cursor_to(false, window, cx));
        debug_log(format_args!("compose: cursor under the signature"));
    }

    /// The text the cursor's in: what's written, or what's under the signature (a reply's quote
    /// shown, a forward's message).
    fn text_in_use(&self, window: &Window, cx: &App) -> Option<Entity<TextField>> {
        let under = self.under_signature.as_ref().map(|(field, _)| field);
        [Some(&self.body), under]
            .into_iter()
            .flatten()
            .find(|field| field.focus_handle(cx).is_focused(window))
            .cloned()
    }

    /// Where the text's first link is, once it's drawn, for the tests to click: `link in compose
    /// at X,Y` (painted after the text, so as it's drawn this frame).
    fn render_link_position(&self) -> impl IntoElement + use<> {
        let body = self.body.clone();
        canvas(
            |_, _, _| {},
            move |_, _, _, cx| {
                if let Some(link) = body.read(cx).first_link_position() {
                    layout::log_position("link in compose".into(), link);
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// Under a reply's signature, over its quote once that's shown, the round button that shows
    /// the quote and hides it again (⌃Q), as a message's does while it's read
    /// (`quote_button.rs`).
    fn render_quote_button(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = match (&self.quote, &self.under_signature) {
            (Some(_), _) => false,
            (None, Some(_)) if self.in_reply_to.is_some() => true,
            _ => return None,
        };
        let (turn, _) = quote_button::turn(shown, self.quote_turned, cx);
        let button = quote_button::button("compose-quote", shown, turn, theme)
            // The keyboard stays where it is (the sheet would take a click to the text's end).
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.toggle_quote(&ToggleReplyQuote, window, cx)
            }))
            // Where it is, for the tests to click.
            .child(layout::logged("compose quote button"));
        Some(
            div()
                .mt(px(quote_button::ABOVE))
                .flex()
                .child(button)
                .into_any_element(),
        )
    }
}

impl Focusable for ComposeView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ComposeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The quote's button turning.
        if quote_button::turn(self.quote.is_none(), self.quote_turned, cx).1 {
            window.request_animation_frame();
        }
        if let Some(field) = self.focused_field(window, cx) {
            // Left by a click in another field: what was typed in it goes in as pills.
            if field != self.last_field && self.last_field.addresses() {
                let left = self.last_field;
                cx.defer_in(window, move |this, window, cx| {
                    this.finish_typing(left, window, cx)
                });
            }
            self.last_field = field;
        }
        // The cursor in Cc or Bcc keeps it, emptied too; left for To, the subject, the text or
        // off the sheet, they hide again while they're empty.
        match self.focused_field(window, cx).and_then(Field::copy) {
            Some(copy) => self.asked[copy] = true,
            None => self.asked = [false; 2],
        }
        for field in [Field::Cc, Field::Bcc] {
            let shows = self.shows(field, cx);
            let logged = &mut self.rows_shown[field.copy().unwrap_or_default()];
            if shows != *logged {
                *logged = shows;
                let done = if shows { "showed" } else { "hid" };
                debug_log(format_args!("{done} the {} row", field.name()));
            }
        }
        // The heading's menu is the text's: it goes with the cursor.
        if self.band_menu == Some(BandMenu::Heading) && self.text_in_use(window, cx).is_none() {
            self.band_menu = None;
        }
        let shaken = self.shaken(window, cx);
        // A pill is selected while its field has the keyboard.
        self.selected_pill = self.selected_pill(window, cx);
        let theme = theme(cx).clone();
        // Suggestions show under the field that has the keyboard, only.
        let suggesting = self
            .suggesting
            .as_ref()
            .map(|suggesting| suggesting.field)
            .filter(|field| self.field(*field).focus_handle(cx).is_focused(window));
        let sheet = self.render_sheet(&theme, suggesting, shaken, window, cx);
        let view = div()
            .key_context("Compose")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::send))
            .on_action(cx.listener(Self::next_field))
            .on_action(cx.listener(Self::previous_field))
            .on_action(cx.listener(Self::toggle_language))
            .on_action(cx.listener(Self::ask_to_discard))
            .on_action(cx.listener(Self::previous_misspelling))
            .on_action(cx.listener(Self::toggle_quote))
            .on_action(
                cx.listener(|this, _: &ToggleCc, window, cx| {
                    this.toggle_copy(Field::Cc, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &ToggleBcc, window, cx| {
                this.toggle_copy(Field::Bcc, window, cx)
            }))
            .on_action(cx.listener(|this, _: &SuggestNext, _, cx| this.step_suggestion(1, cx)))
            .on_action(cx.listener(|this, _: &SuggestPrevious, _, cx| this.step_suggestion(-1, cx)))
            .on_action(cx.listener(|this, _: &PickSuggestion, window, cx| {
                match this.suggesting.as_ref().and_then(|s| s.selected) {
                    Some(index) => this.pick_suggestion(index, window, cx),
                    // An address typed whole: as Return with nothing suggested.
                    None => this.next_field(&NextField, window, cx),
                }
            }))
            .on_action(
                cx.listener(|this, _: &DismissSuggestions, _, cx| this.dismiss_suggestions(cx)),
            )
            .on_action(cx.listener(Self::pill_backspace))
            .on_action(cx.listener(Self::pill_delete))
            .on_action(cx.listener(Self::pill_left))
            .on_action(cx.listener(Self::pill_right))
            .on_action(cx.listener(Self::pill_escape))
            .on_action(cx.listener(Self::pill_undo))
            .on_action(cx.listener(Self::attach_files))
            // Before the field it's pasted in takes it, from ⌘V, the Edit menu or the field's.
            .capture_action(cx.listener(Self::paste_files))
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| this.close(window, cx)))
            // Escape closes the band's menu first.
            .on_action(
                cx.listener(|this, _: &text_field::DismissMenu, window, cx| {
                    if this.band_menu.is_some() {
                        this.close_band_menu(cx);
                    } else {
                        this.close(window, cx);
                    }
                }),
            )
            // Return in a one-line field goes on to the next one.
            .on_action(cx.listener(|this, _: &text_field::Newline, window, cx| {
                this.next_field(&NextField, window, cx)
            }))
            .font_family(theme::SANS)
            .text_color(theme.text);
        if !self.on_page {
            // At the bottom of a thread.
            return view.w_full().child(sheet).into_any_element();
        }
        let layout = Layout::for_window(window);
        view.relative()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("compose-page")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    // Clicks below the sheet go to the end of the text.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.focus_field(Field::Body, true, window, cx)
                        }),
                    )
                    .child(
                        div().flex_none().w_full().flex().justify_center().child(
                            div()
                                .w(px(layout.sheet_width))
                                .pt(px(TOP))
                                .child(margin::beside(
                                    sheet,
                                    layout.sheet_width,
                                    me(self.heading(), cx),
                                    layout,
                                    &theme,
                                )),
                        ),
                    )
                    .child(div().flex_none().h(px(160.))),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use super::*;
    use crate::address::Address;
    use crate::rich::TextFormat;
    use crate::store::{Incoming, Mailbox};

    /// A message from Jana to me and Peter, Eva copied.
    fn store_with_message(reply_to: &str) -> (Store, EmailId) {
        let store = Store::open_in_memory().unwrap();
        let id = store
            .insert_incoming(&Incoming {
                mailbox: Mailbox::Inbox,
                thread: None,
                seen: false,
                from: Address::new("Jana", "jana@example.com"),
                reply_to,
                to: "Me <me@example.com>, Peter <peter@example.com>",
                cc: "Jana <jana@example.com>, Eva <eva@example.com>",
                subject: "Lunch",
                text: "Tomorrow at noon?",
                html: "",
                format: TextFormat::default(),
                remote_images: 0,
                received_at: Utc::now(),
                jmap_id: None,
                bcc: "",
                message_id: None,
                references: "",
            })
            .unwrap();
        (store, id)
    }

    #[test]
    fn a_new_message_and_a_forward_start_in_the_language_picked_last() {
        let (store, id) = store_with_message("");
        let new = start(&store, Language::Slovak, ComposeKind::New).unwrap();
        assert_eq!(new.draft.language, Language::Slovak);
        assert_eq!((new.draft_id, new.focus), (None, Field::To));
        assert!(!new.language_fixed);

        let forward = start(&store, Language::Slovak, ComposeKind::Forward(id)).unwrap();
        assert_eq!(forward.draft.subject, "Fwd: Lunch");
        assert_eq!((forward.draft.to.as_str(), forward.focus), ("", Field::To));
        assert_eq!(forward.draft.language, Language::Slovak);
        assert_eq!(forward.draft.in_reply_to, None);
    }

    #[test]
    fn a_malformed_sender_cannot_expand_into_reply_recipients() {
        let (store, id) = store_with_message("");
        let mut email = store.email(id).unwrap().unwrap();
        email.from.email = "a@example.com,b@example.com".into();
        email.to = r#""unfinished"#.into();
        let (to, cc) = reply_recipients(&email, &[], |_| false);
        assert!(to.is_empty());
        assert!(cc.contains(&Address::new("Eva", "eva@example.com")));
    }

    #[test]
    fn a_reply_goes_to_the_sender_and_to_all_but_me() {
        let (store, id) = store_with_message("");
        let answer = start(&store, Language::EnglishUs, ComposeKind::Reply(id)).unwrap();
        assert_eq!(answer.draft.to, "Jana <jana@example.com>");
        // Everyone else it was to or copied to, but me and Jana (who it's to already).
        assert_eq!(
            answer.draft.cc,
            "Peter <peter@example.com>, Eva <eva@example.com>"
        );
        assert_eq!(answer.draft.bcc, "");
        assert_eq!(answer.draft.subject, "Re: Lunch");
        assert_eq!(answer.draft.in_reply_to, Some(id));
        assert_eq!(answer.focus, Field::Body);
    }

    #[test]
    fn a_reply_leaves_out_every_address_of_mine() {
        let (store, _) = store_with_message("");
        let me = store.me().unwrap().unwrap();
        store
            .save_contact(&crate::store::ContactEdit {
                id: Some(me.id),
                name: me.name,
                addresses: vec!["me@example.com".into(), "me@work.example".into()],
                ..crate::store::ContactEdit::default()
            })
            .unwrap();
        let id = store
            .insert_incoming(&Incoming {
                mailbox: Mailbox::Inbox,
                thread: None,
                seen: false,
                from: Address::new("Jana", "jana@example.com"),
                reply_to: "",
                to: "Me <ME@work.example>, Peter <peter@example.com>",
                cc: "Me <me@example.com>",
                subject: "Budget",
                text: "",
                html: "",
                format: TextFormat::default(),
                remote_images: 0,
                received_at: Utc::now(),
                jmap_id: None,
                bcc: "",
                message_id: None,
                references: "",
            })
            .unwrap();
        let answer = start(&store, Language::EnglishUs, ComposeKind::Reply(id)).unwrap();
        assert_eq!(answer.draft.to, "Jana <jana@example.com>");
        assert_eq!(answer.draft.cc, "Peter <peter@example.com>");
    }

    #[test]
    fn a_reply_to_a_message_to_myself_goes_back_to_where_it_came_from() {
        let (store, _) = store_with_message("");
        let me = store.me().unwrap().unwrap();
        store
            .save_contact(&crate::store::ContactEdit {
                id: Some(me.id),
                name: me.name,
                addresses: vec!["me@example.com".into(), "me@work.example".into()],
                ..crate::store::ContactEdit::default()
            })
            .unwrap();
        // Sent from one address of mine to another: it came in from the first.
        let id = store
            .insert_incoming(&Incoming {
                mailbox: Mailbox::Inbox,
                thread: None,
                seen: false,
                from: Address::new("Me", "me@work.example"),
                reply_to: "",
                to: "Me <me@example.com>",
                cc: "",
                subject: "Note",
                text: "",
                html: "",
                format: TextFormat::default(),
                remote_images: 0,
                received_at: Utc::now(),
                jmap_id: None,
                bcc: "",
                message_id: None,
                references: "",
            })
            .unwrap();
        let answer = start(&store, Language::EnglishUs, ComposeKind::Reply(id)).unwrap();
        assert_eq!(answer.draft.to, "Me <me@work.example>");
        assert_eq!(answer.draft.cc, "");
        // Its copy in Sent: to whom it went, the other.
        let draft = Draft {
            to: "Me <me@example.com>".into(),
            cc: String::new(),
            bcc: String::new(),
            subject: "Note".into(),
            body: "Milk".into(),
            rich: None,
            language: Language::EnglishUs,
            in_reply_to: None,
        };
        let mine = store.save_draft(None, &draft, Utc::now()).unwrap();
        store.send_draft(mine, "", Utc::now()).unwrap();
        let follow_up = start(&store, Language::EnglishUs, ComposeKind::Reply(mine)).unwrap();
        assert_eq!(follow_up.draft.to, "Me <me@example.com>");
    }

    #[test]
    fn a_reply_leaves_out_anyone_blocked() {
        let (store, id) = store_with_message("");
        // Eva has written too: a contact, blocked.
        store
            .insert_incoming(&Incoming {
                mailbox: Mailbox::Inbox,
                thread: None,
                seen: false,
                from: Address::new("Eva", "eva@example.com"),
                reply_to: "",
                to: "Me <me@example.com>",
                cc: "",
                subject: "Deal",
                text: "",
                html: "",
                format: TextFormat::default(),
                remote_images: 0,
                received_at: Utc::now(),
                jmap_id: None,
                bcc: "",
                message_id: None,
                references: "",
            })
            .unwrap();
        let eva = store.contact_of("eva@example.com").unwrap().unwrap();
        store.set_sender_blocked(eva, true).unwrap();
        let answer = start(&store, Language::EnglishUs, ComposeKind::Reply(id)).unwrap();
        assert_eq!(answer.draft.to, "Jana <jana@example.com>");
        assert_eq!(answer.draft.cc, "Peter <peter@example.com>");
        // Jana blocked too: To is empty, to fill.
        let jana = store.contact_of("jana@example.com").unwrap().unwrap();
        store.set_sender_blocked(jana, true).unwrap();
        let answer = start(&store, Language::EnglishUs, ComposeKind::Reply(id)).unwrap();
        assert_eq!(answer.draft.to, "");
        assert_eq!(answer.draft.cc, "Peter <peter@example.com>");
    }

    #[test]
    fn a_follow_up_to_mine_goes_to_whom_it_went_but_its_bcc() {
        let (store, _) = store_with_message("");
        let draft = Draft {
            to: "Peter <peter@example.com>, Me <me@example.com>".into(),
            cc: "Eva <eva@example.com>, PETER@example.com".into(),
            bcc: "Zuzana <zuzana@example.sk>".into(),
            subject: "Offsite".into(),
            body: "Friday?".into(),
            rich: None,
            language: Language::EnglishUs,
            in_reply_to: None,
        };
        let mine = store.save_draft(None, &draft, Utc::now()).unwrap();
        store.send_draft(mine, "", Utc::now()).unwrap();
        let follow_up = start(&store, Language::EnglishUs, ComposeKind::Reply(mine)).unwrap();
        // Not to me, nor to Peter twice; the Bcc stays mine.
        assert_eq!(follow_up.draft.to, "Peter <peter@example.com>");
        assert_eq!(follow_up.draft.cc, "Eva <eva@example.com>");
        assert_eq!(follow_up.draft.bcc, "");
        assert_eq!(follow_up.draft.subject, "Re: Offsite");
    }

    #[test]
    fn a_reply_goes_to_its_reply_to_in_its_recipients_language() {
        let (store, id) = store_with_message("List <list@example.com>");
        store
            .set_language_rule("list@example.com", Language::Slovak)
            .unwrap();
        let answer = start(&store, Language::EnglishUs, ComposeKind::Reply(id)).unwrap();
        assert_eq!(answer.draft.to, "List <list@example.com>");
        assert_eq!(
            answer.draft.cc,
            "Peter <peter@example.com>, Jana <jana@example.com>, Eva <eva@example.com>"
        );
        assert_eq!(answer.draft.language, Language::Slovak);
        assert!(!answer.language_fixed);
    }

    #[test]
    fn a_draft_goes_on_in_its_own_language_and_whats_gone_cant_be_answered() {
        let (store, id) = store_with_message("");
        let draft = Draft {
            to: "Jana <jana@example.com>".into(),
            cc: String::new(),
            bcc: String::new(),
            subject: "Re: Lunch".into(),
            body: "Áno".into(),
            rich: None,
            language: Language::Slovak,
            in_reply_to: Some(id),
        };
        let draft_id = store.save_draft(None, &draft, Utc::now()).unwrap();
        assert!(start(&store, Language::EnglishUs, ComposeKind::Reply(draft_id)).is_err());
        let mut invalid = draft.clone();
        invalid.in_reply_to = Some(draft_id);
        let other = store.save_draft(None, &invalid, Utc::now()).unwrap();
        assert!(store.send_draft(other, "", Utc::now()).is_err());
        assert!(store.in_drafts(other).unwrap());
        assert_ne!(
            store.thread_of(other).unwrap(),
            store.thread_of(draft_id).unwrap()
        );
        let going_on = start(&store, Language::EnglishUs, ComposeKind::Draft(draft_id)).unwrap();
        assert_eq!(going_on.draft_id, Some(draft_id));
        assert_eq!(going_on.draft, draft);
        assert!(going_on.language_fixed);
        assert_eq!(going_on.focus, Field::Body);

        let gone = start(
            &store,
            Language::EnglishUs,
            ComposeKind::Reply(EmailId(i64::MAX)),
        );
        assert!(gone.is_err());
    }
}
