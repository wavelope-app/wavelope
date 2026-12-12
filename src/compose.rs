//! Writing a message, in the main window: To, Cc, Bcc, Subject and the text, on a sheet of
//! paper, spellchecked in the message's language, with that language's signature under it. A new
//! message (or a forward, or a draft) is on a page of its own; a reply is at the bottom of the
//! thread it answers (`EmailView::reply`). Along the bottom of the sheet, what can be done to it,
//! each led by its key (`render_buttons`).
//!
//! The language starts as the first recipient's (the language rules: their address, their
//! domain, or its top-level domain, `.sk` being Slovak), and follows the recipient until it's
//! picked by hand (⌘L, or its button). The keyboard switches to it too, and back to the one
//! there was when writing ends. Sending remembers the language for the recipients.
//!
//! What's written is saved as a draft as you type. Closing it (Escape, ⌘W) keeps the draft; ⇧⌘⌫
//! discards it: it goes to the trash, and ⌘Z brings it back. ⌘Return sends: the sheet folds into
//! an envelope that flies to the Sent tab. Going elsewhere keeps the draft too (it's saved when
//! the view goes).
//!
//! While writing, the mail actions' ⌘ keys don't act on the message answered (`Mail &&
//! !Compose`): ⌘S, say, isn't spam there.
//!
//! In To, Cc and Bcc, known contacts whose name or address has what's typed are suggested in a
//! menu under the field (`contacts::suggest`): ↓ and ↑ go through it, Return picks one (Tab
//! too, and goes on to the next field), Escape closes it, a click picks one too.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context as _, Result};
use chrono::Utc;
use gpui::{
    Action, AnyElement, AnyWindowHandle, App, Bounds, ClickEvent, Context, Entity, EventEmitter,
    FocusHandle, Focusable, KeyBinding, MouseButton, Pixels, ScrollHandle, SharedString,
    Subscription, Task, Window, actions, anchored, canvas, deferred, div, prelude::*, px,
};

use crate::LogErr;
use crate::address;
use crate::avatars;
use crate::contacts::{self, Suggestion};
use crate::debug_log;
use crate::email_view::{self, BODY_LINE_HEIGHT, BODY_SIZE, SHEET_PADDING, TOP};
use crate::flight;
use crate::format;
use crate::input_source;
use crate::keys::CloseWindow;
use crate::languages;
use crate::layout;
use crate::layout::Layout;
use crate::mail::{self, MailAction, MailEvent};
use crate::margin::{self, Side, Who};
use crate::rich::Rich;
use crate::spelling::{self, Language};
use crate::spelling_walk::{Direction, SpellingWalk};
use crate::store::{Contact, Draft, Email, EmailId, Role, Store};
use crate::text_field::{self, TextField, TextFieldEvent};
use crate::theme::{self, Theme, theme, ui_px};
use crate::ui::{self, ButtonKind};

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
        DismissSuggestions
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
        // In a field, the field's own Escape runs first (and passes it on here).
        KeyBinding::new("escape", text_field::DismissMenu, context),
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
}

/// Contacts suggested under an address field, for what's being typed there.
struct Suggesting {
    field: Field,
    items: Vec<Suggestion>,
    /// The one Return picks.
    selected: usize,
}

/// Me, beside a message being written (on the right, as mine are in a thread): how far down from
/// the top of its sheet.
pub const MARGIN_TOP: f32 = 18.;

/// A contact's picture in the suggestions, across.
const SUGGESTION_PICTURE: f32 = 24.;

/// Me, writing `what` ("Reply", "New message"), for the margin beside the sheet: my name, from
/// the identity in the settings.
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
        warning: None,
        current: true,
        contact: None,
        picture: None,
    }
}

/// Wait this long after the last keystroke before saving the draft.
const SAVE_DELAY: Duration = Duration::from_millis(600);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ComposeKind {
    New,
    Reply {
        id: EmailId,
        all: bool,
    },
    Forward(EmailId),
    /// A draft, to go on writing.
    Draft(EmailId),
}

/// What writing starts with.
struct Start {
    draft_id: Option<EmailId>,
    draft: Draft,
    /// The language was picked already (a draft's): it doesn't follow the recipient.
    language_fixed: bool,
    /// Where the cursor goes.
    focus: Field,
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

    /// Addresses, shown as the app shows them (`TextField::address_list`).
    fn addresses(self) -> bool {
        matches!(self, Field::To | Field::Cc | Field::Bcc)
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
        },
        ComposeKind::Reply { id, all } => {
            let email = original(id)?;
            anyhow::ensure!(email.role != Role::Draft, "can't reply to a draft");
            let me = store.identity()?;
            let reply_to = address::parse_list(&email.reply_to);
            let to = if reply_to.is_empty() {
                vec![email.from.clone()]
            } else {
                reply_to
            };
            let cc = if all {
                address::parse_list(&format!("{}, {}", email.to, email.cc))
                    .into_iter()
                    .filter(|address| {
                        !address.email.eq_ignore_ascii_case(&me.email)
                            && !to
                                .iter()
                                .any(|to| to.email.eq_ignore_ascii_case(&address.email))
                    })
                    .collect()
            } else {
                Vec::new()
            };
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
            }
        }
        ComposeKind::Forward(id) => {
            let email = original(id)?;
            Start {
                draft_id: None,
                draft: Draft {
                    to: String::new(),
                    cc: String::new(),
                    bcc: String::new(),
                    subject: format::forward_subject(&email.subject),
                    body: String::new(),
                    rich: Some(format::forward_body(&email).to_json()),
                    language: default,
                    in_reply_to: None,
                },
                language_fixed: false,
                focus: Field::To,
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
            }
        }
    })
}

/// What became of the message being written, for what shows it (the main window's page, or the
/// thread a reply is at the bottom of), which then takes it away.
pub enum ComposeEvent {
    /// Closed: what's written is kept as a draft (or dropped, if there's nothing).
    Closed,
    /// Discarded: its draft went to the trash.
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
    /// A reply's quote at the end (with "On …, … wrote:"), kept out of the text while it's
    /// hidden, as it starts (`Rich::split_reply_quote`); the draft has it after the text.
    quote: Option<Rich>,
    /// The quote was asked for (⌃Q): it's in the text, to edit, until it's hidden again.
    quote_shown: bool,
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
    /// The contacts to suggest, read as the first is: they don't change while writing.
    contacts: Option<Rc<Vec<Contact>>>,
    /// A suggestion was just put in: the change that makes isn't typing, to suggest for.
    picked: bool,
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
        debug_log(format_args!("opened compose ({kind:?})"));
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
                    // A quote's "Jana <jana@example.sk> wrote:", say: the address in mono.
                    text_field = text_field.multiline(scroll).addresses().rich();
                }
                if field.spellchecked() {
                    text_field = text_field.spellchecked(language);
                }
                // Addresses as the app shows them, `Jana · jana@example.sk` (the draft keeps them
                // as a header has them: `draft`).
                let text = if field.addresses() {
                    text_field = text_field.address_list();
                    address::display_list(&address::parse_list(&text))
                } else {
                    text
                };
                text_field.set_text(&text, text.len(), cx);
                text_field
            })
        };
        let to = new_field(Field::To, &draft.to, window, cx);
        let cc = new_field(Field::Cc, &draft.cc, window, cx);
        let bcc = new_field(Field::Bcc, &draft.bcc, window, cx);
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
                        if field == Field::To {
                            this.recipients_changed(window, cx);
                        }
                        if field.addresses() {
                            this.suggest(field, cx);
                        }
                        this.edited(cx);
                    }
                    TextFieldEvent::ExitDown => {
                        if let Some(below) = field.step(true) {
                            this.focus_field(below, false, window, cx)
                        }
                    }
                    TextFieldEvent::ExitUp => {
                        if let Some(above) = field.step(false) {
                            this.focus_field(above, true, window, cx)
                        }
                    }
                    TextFieldEvent::SpellingResolved { range, new_len } => {
                        let index = field as usize;
                        let fields = this.fields();
                        this.spelling
                            .resolved(&fields, index, range, *new_len, window, cx);
                    }
                    TextFieldEvent::OpenLink(_) => {}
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
            quote_shown: false,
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
            contacts: None,
            picked: false,
            _save_task: None,
            _subscriptions: subscriptions,
        };
        // A reply starts above the quoted text.
        let at_end = start.focus != Field::Body || start.draft_id.is_some();
        this.focus_field(start.focus, at_end, window, cx);
        input_source::select_for(language, window);
        this
    }

    /// What's being written, in its sheet's top right corner (where a message's date is).
    /// What's being written, under my name beside its sheet.
    pub fn heading(&self) -> &'static str {
        match self.kind {
            ComposeKind::New => "New message",
            ComposeKind::Reply { all: false, .. } => "Reply",
            ComposeKind::Reply { all: true, .. } => "Reply to all",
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
        self.last_field = field;
        self.suggesting = None;
        let field = self.field(field).clone();
        window.focus(&field.focus_handle(cx), cx);
        field.update(cx, |field, cx| field.move_cursor_to(at_end, window, cx));
    }

    /// What's typed in an address field changed: the contacts to suggest for the recipient at
    /// the cursor (`contacts::suggest`), none of those in the field already.
    fn suggest(&mut self, field: Field, cx: &mut Context<Self>) {
        cx.notify();
        if std::mem::take(&mut self.picked) {
            self.suggesting = None;
            return;
        }
        let entity = self.field(field).read(cx);
        let (text, selection) = (entity.text().to_string(), entity.selection());
        let at = address::recipient_at(&text, selection.end);
        let query = text[at.clone()].trim();
        // A whole recipient (`Name · email`, `Name <email>`) isn't looked for again.
        if !selection.is_empty() || query.is_empty() || query.contains([address::DOT, '<']) {
            self.suggesting = None;
            return;
        }
        let others = format!("{}{}", &text[..at.start], &text[at.end..]);
        let taken: Vec<String> = address::parse_list(&others)
            .into_iter()
            .map(|recipient| recipient.email)
            .collect();
        let contacts = self
            .contacts
            .get_or_insert_with(|| {
                let store = cx.global::<Store>();
                Rc::new(
                    store
                        .contacts()
                        .log_err("read the contacts")
                        .unwrap_or_default(),
                )
            })
            .clone();
        let items = contacts::suggest(&contacts, query, &taken);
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
        // An address typed whole is the one highlighted, whoever's primary comes first.
        let selected = items
            .iter()
            .position(|item| item.address.eq_ignore_ascii_case(query))
            .unwrap_or(0);
        self.suggesting = Some(Suggesting {
            field,
            items,
            selected,
        });
    }

    /// ↓ (or ↑, `step` -1) in the suggestions: the next one, around.
    fn step_suggestion(&mut self, step: isize, cx: &mut Context<Self>) {
        if let Some(suggesting) = &mut self.suggesting {
            let count = suggesting.items.len() as isize;
            suggesting.selected = (suggesting.selected as isize + step).rem_euclid(count) as usize;
            cx.notify();
        }
    }

    /// Return, Tab or a click: suggestion `index` takes the place of what was typed for it,
    /// `Name · email` (and a comma after it, at the end, for the next one).
    fn pick_suggestion(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(suggesting) = self.suggesting.take() else {
            return;
        };
        let Some(suggestion) = suggesting.items.get(index) else {
            return;
        };
        let field = self.field(suggesting.field).clone();
        let (text, cursor) = {
            let field = field.read(cx);
            (field.text().to_string(), field.selection().end)
        };
        let at = address::recipient_at(&text, cursor);
        let mut recipient = suggestion.recipient().display();
        if text[at.end..].trim().is_empty() {
            recipient.push_str(", ");
        }
        let at = if recipient.ends_with(", ") {
            at.start..text.len()
        } else {
            at
        };
        self.picked = true;
        field.update(cx, |field, cx| field.replace(at, &recipient, window, cx));
        debug_log(format_args!("picked suggestion {}", suggestion.address));
        cx.notify();
    }

    fn dismiss_suggestions(&mut self, cx: &mut Context<Self>) {
        if self.suggesting.take().is_some() {
            debug_log(format_args!("dismissed the suggestions"));
            cx.notify();
        }
    }

    /// The suggestions, under the field they're for: each contact's picture and name by their
    /// primary address, their other addresses that match under it. The one Return picks is
    /// highlighted; the mouse highlights the one under it.
    fn render_suggestions(&self, suggesting: &Suggesting, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx).clone();
        let rows = suggesting.items.iter().enumerate().map(|(index, item)| {
            let selected = index == suggesting.selected;
            let (text, faint) = if selected {
                (theme.accent_text, theme.accent_text.opacity(0.75))
            } else {
                (theme.text, theme.secondary_text)
            };
            let picture = item
                .has_picture
                .then(|| avatars::of(item.contact, cx))
                .flatten();
            let address = div()
                .font_family(theme::MONO)
                .text_size(ui_px(13.))
                .text_color(faint)
                .child(item.address.clone());
            div()
                .id(("suggestion", index))
                .relative()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(8.))
                .py(px(4.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_color(text)
                .when(selected, |row| row.bg(theme.accent))
                .when(item.primary, |row| {
                    row.child(margin::picture_of(SUGGESTION_PICTURE, picture, &theme))
                        .when(!item.name.is_empty(), |row| {
                            row.child(
                                div()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(item.name.clone()),
                            )
                            .child(ui::name_dot(&theme).when(selected, |dot| dot.text_color(faint)))
                        })
                })
                // Another address of theirs: under the primary, past its picture.
                .when(!item.primary, |row| {
                    row.pl(px(8. + SUGGESTION_PICTURE + 8.))
                })
                .child(address)
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if let Some(suggesting) = this.suggesting.as_mut().filter(|_| *hovered) {
                        suggesting.selected = index;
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
                .child(
                    canvas(
                        move |bounds, _, _| {
                            layout::log_position(format!("suggestion {index}"), bounds.center())
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
        });
        theme::menu_panel(cx)
            .min_w(px(320.))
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
            .map(|suggesting| suggesting.selected);
        if let Some(index) = highlighted {
            self.pick_suggestion(index, window, cx);
        }
        self.suggesting = None;
        let fields = self.fields();
        if SpellingWalk::menu_open(&fields, window, cx) {
            return self.spelling.go(&fields, Direction::Forward, window, cx);
        }
        self.leave_field(window, cx);
        let next = match self.focused_field(window, cx) {
            Some(Field::To) => Field::Cc,
            Some(Field::Cc) => Field::Bcc,
            Some(Field::Bcc) => Field::Subject,
            _ => Field::Body,
        };
        self.focus_field(next, next != Field::Body, window, cx);
    }

    /// ⇧Tab: the field before, or in a spelling menu, the misspelled word before.
    fn previous_field(&mut self, _: &PreviousField, window: &mut Window, cx: &mut Context<Self>) {
        let fields = self.fields();
        if SpellingWalk::menu_open(&fields, window, cx) {
            return self.spelling.go(&fields, Direction::Back, window, cx);
        }
        self.leave_field(window, cx);
        let previous = match self.focused_field(window, cx) {
            Some(Field::Body) => Field::Subject,
            Some(Field::Subject) => Field::Bcc,
            Some(Field::Bcc) => Field::Cc,
            _ => Field::To,
        };
        self.focus_field(previous, true, window, cx);
    }

    /// What's written, the addresses as a message's header has them.
    fn draft(&self, cx: &App) -> Draft {
        let written = self.body.read(cx).rich_text();
        let body = match &self.quote {
            Some(quote) => written.with_quote(quote),
            None => written,
        };
        let header = |field: &Entity<TextField>| {
            address::header_list(&address::parse_list(field.read(cx).text()))
        };
        Draft {
            to: header(&self.to),
            cc: header(&self.cc),
            bcc: header(&self.bcc),
            subject: self.subject.read(cx).text().to_string(),
            body: body.to_text(),
            rich: Some(body.to_json()),
            language: self.language,
            in_reply_to: self.in_reply_to,
        }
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
        let to = self.to.read(cx).text().to_string();
        let rules = cx.global::<Store>().language_rules();
        let rules = rules.log_err("read the language rules").unwrap_or_default();
        let language = address::parse_list(&to)
            .iter()
            .filter(|recipient| address::is_valid(&recipient.email))
            .find_map(|recipient| languages::language_for(&recipient.email, &rules));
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
        debug_log(format_args!("compose language: {}", language.code()));
        self.edited(cx);
        cx.notify();
    }

    /// ⌘L (or its button): the next language. Picked by hand, it stays, and new messages
    /// start in it.
    fn toggle_language(&mut self, _: &ToggleLanguage, window: &mut Window, cx: &mut Context<Self>) {
        let language = self.language.next();
        self.language_fixed = true;
        spelling::set_default_language(language, cx);
        self.apply_language(language, window, cx);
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
            || (self.draft_id.is_none() && (Self::is_blank(&draft) || !self.touched))
        {
            return Ok(());
        }
        let id = cx
            .global::<Store>()
            .save_draft(self.draft_id, &draft, Utc::now())
            .context("Couldn't save the draft")?;
        if self.draft_id.is_none() {
            debug_log(format_args!("saved draft {id}"));
        }
        self.draft_id = Some(id);
        self.saved = Some(draft);
        self.error = None;
        mail::draft_changed(cx);
        Ok(())
    }

    /// Done for now: keeps what's written as a draft, and drops a draft that's been emptied.
    /// Kept, its sheet folds up into an envelope that flies to Drafts, from where it is
    /// (`MailEvent::DraftKept`).
    fn finish(&mut self, cx: &mut App) -> Result<()> {
        if self.finished {
            return Ok(());
        }
        let draft = self.draft(cx);
        if Self::is_blank(&draft) {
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

    /// Escape, ⌘W: closed, the draft kept.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        if !self.leave(window, cx) {
            return;
        }
        debug_log(format_args!("closed compose"));
        cx.emit(ComposeEvent::Closed);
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

    /// To the trash, with what's written since it was last saved.
    fn discard(&mut self, _: &DiscardDraft, window: &mut Window, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        if !self.try_save(cx) {
            return;
        }
        if let Some(id) = self.draft_id {
            // Another editor may already have sent it. Never trash its sent thread.
            let result = cx.global::<Store>().in_drafts(id).and_then(|in_drafts| {
                if in_drafts {
                    mail::mail(cx).update(cx, |mail, cx| mail.perform(MailAction::Delete, id, cx))
                } else {
                    Ok(None)
                }
            });
            match result {
                Ok(Some(_)) => debug_log(format_args!("discarded draft {id}")),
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
        let draft = self.draft(cx);
        let recipients = address::parse_list(&format!("{}, {}, {}", draft.to, draft.cc, draft.bcc));
        if address::parse_list(&draft.to).is_empty() {
            self.error = Some("Who is it to? Add a recipient.".into());
            cx.notify();
            return;
        }
        if let Some(bad) = recipients
            .iter()
            .find(|recipient| !address::is_valid(&recipient.email))
        {
            self.error = Some(format!("“{}” isn't an e-mail address.", bad.email).into());
            cx.notify();
            return;
        }
        // Sent as it started, it's saved first all the same.
        self.touched = true;
        if !self.try_save(cx) {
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
        debug_log(format_args!("sent email {id}"));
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

    /// The part of the sheet on screen, in the window.
    /// How tall its sheet was drawn last (a reply's, to fold up in its thread once it's sent).
    pub fn sheet_height(&self) -> Option<f32> {
        Some(self.sheet_bounds.get()?.size.height.as_f32())
    }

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
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let menu = self
            .suggesting
            .as_ref()
            .filter(|_| suggesting == Some(field))
            .map(|suggesting| self.render_suggestions(suggesting, cx));
        let theme = theme(cx);
        div()
            // Its keys go through the suggestions (`bind_keys`).
            .when(menu.is_some(), |row| row.key_context("Suggesting"))
            .flex()
            .items_center()
            .gap(px(12.))
            .py(px(10.))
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
                    .child(label),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .text_size(ui_px(16.))
                    .line_height(ui_px(23.))
                    .child(self.field(field).clone())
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
            .into_any_element()
    }

    /// The sheet: the addresses and the subject, the text, and the signature under it.
    fn render_sheet(
        &self,
        theme: &Theme,
        suggesting: Option<Field>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Only shown: a failed read shows none (sending reads it again, and says so).
        let signature = cx
            .global::<Store>()
            .signature(self.language)
            .unwrap_or_default();
        let sheet_bounds = self.sheet_bounds.clone();
        div()
            .id("compose-sheet")
            .relative()
            .px(px(SHEET_PADDING))
            .pt(px(18.))
            .pb(px(SHEET_PADDING))
            .bg(theme.sheet)
            .shadow(theme::sheet_shadow(theme))
            .cursor_text()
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
            .child(self.render_row("To", Field::To, suggesting, cx))
            .children(self.error.clone().map(|error| {
                div()
                    .pt(px(6.))
                    .text_size(ui_px(13.))
                    .text_color(theme.danger)
                    .child(error)
            }))
            .child(self.render_row("Cc", Field::Cc, suggesting, cx))
            .child(self.render_row("Bcc", Field::Bcc, suggesting, cx))
            .child(self.render_row("Subject", Field::Subject, suggesting, cx))
            .child(
                div()
                    .pt(px(22.))
                    .text_size(px(BODY_SIZE))
                    .line_height(px(BODY_LINE_HEIGHT))
                    .child(self.body.clone()),
            )
            .children(self.render_quote_button(theme, cx))
            .child(
                div()
                    .mt(px(18.))
                    .text_size(px(BODY_SIZE))
                    .line_height(px(BODY_LINE_HEIGHT))
                    .text_color(theme.secondary_text)
                    .when(signature.trim().is_empty(), |this| {
                        this.text_color(theme.placeholder).child(format!(
                            "No signature for {} (Settings, ⌘,)",
                            self.language.label()
                        ))
                    })
                    .when(!signature.trim().is_empty(), |this| {
                        let color = theme.secondary_text;
                        this.child("-- ").children(signature.lines().map(|line| {
                            div().child(ui::text_with_addresses(
                                line.to_string(),
                                color,
                                gpui::FontWeight::NORMAL,
                            ))
                        }))
                    }),
            )
            .child(self.render_buttons(theme))
            .into_any_element()
    }

    /// ⌃Q: a reply's quote, hidden, put back in the text (to edit), or taken out of it again
    /// (what's at its end, as `Rich::reply_quote` finds it). The text's undo starts over.
    fn toggle_quote(&mut self, _: &ToggleReplyQuote, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(quote) = self.quote.take() {
            self.body.update(cx, |field, cx| {
                let cursor = field.selection().end;
                field.set_rich(&field.rich_text().with_quote(&quote), cursor, cx);
            });
            self.quote_shown = true;
            debug_log(format_args!("compose quote: shown"));
        } else if self.quote_shown {
            self.quote = self.body.update(cx, |field, cx| {
                let (written, quote) = field.rich_text().split_reply_quote()?;
                let cursor = field.selection().end.min(written.text.len());
                field.set_rich(&written, cursor, cx);
                Some(quote)
            });
            self.quote_shown = false;
            if self.quote.is_some() {
                debug_log(format_args!("compose quote: hidden"));
            }
        }
        cx.notify();
    }

    /// Under a reply's text, the box that shows its quote, and hides it again (⌃Q), as a
    /// message's does while it's read.
    fn render_quote_button(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let label = match (&self.quote, self.quote_shown) {
            (Some(_), _) => "Reveal quoted text",
            (None, true) => "Hide quoted text",
            (None, false) => return None,
        };
        let button = email_view::footer_button(("compose-quote", 0), label, "⌃Q", theme)
            // The keyboard stays where it is (the sheet would take a click to the text's end).
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.toggle_quote(&ToggleReplyQuote, window, cx)
            }));
        Some(div().mt(px(14.)).flex().child(button).into_any_element())
    }

    /// What can be done to the message being written, along the bottom of its sheet, each led
    /// by its key: switch its language, close it (the draft kept), discard it; and on the right,
    /// send it. They act on the message that has the keyboard (their clicks leave it there).
    fn render_buttons(&self, theme: &Theme) -> AnyElement {
        let button = |id: &'static str,
                      label: SharedString,
                      key: &'static str,
                      kind: ButtonKind,
                      action: Box<dyn Action>| {
            ui::key_button(id, label, key, kind, theme).on_click(
                move |_: &ClickEvent, window, cx| window.dispatch_action(action.boxed_clone(), cx),
            )
        };
        div()
            .mt(px(30.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(button(
                "language",
                self.language.label().into(),
                "⌘L",
                ButtonKind::Plain,
                Box::new(ToggleLanguage),
            ))
            .child(button(
                "close",
                "Close".into(),
                "Esc",
                ButtonKind::Plain,
                Box::new(text_field::DismissMenu),
            ))
            .child(button(
                "discard",
                "Discard".into(),
                "⇧⌘⌫",
                ButtonKind::Danger,
                Box::new(DiscardDraft),
            ))
            .child(div().flex_1())
            .child(button(
                "send",
                "Send".into(),
                "⌘↩",
                ButtonKind::Primary,
                Box::new(Send),
            ))
            .into_any_element()
    }
}

impl Focusable for ComposeView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ComposeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(field) = self.focused_field(window, cx) {
            self.last_field = field;
        }
        let theme = theme(cx).clone();
        // Suggestions show under the field that has the keyboard, only.
        let suggesting = self
            .suggesting
            .as_ref()
            .map(|suggesting| suggesting.field)
            .filter(|field| self.field(*field).focus_handle(cx).is_focused(window));
        let sheet = self.render_sheet(&theme, suggesting, cx);
        let view = div()
            .key_context("Compose")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::send))
            .on_action(cx.listener(Self::next_field))
            .on_action(cx.listener(Self::previous_field))
            .on_action(cx.listener(Self::toggle_language))
            .on_action(cx.listener(Self::discard))
            .on_action(cx.listener(Self::previous_misspelling))
            .on_action(cx.listener(Self::toggle_quote))
            .on_action(cx.listener(|this, _: &SuggestNext, _, cx| this.step_suggestion(1, cx)))
            .on_action(cx.listener(|this, _: &SuggestPrevious, _, cx| this.step_suggestion(-1, cx)))
            .on_action(cx.listener(|this, _: &PickSuggestion, window, cx| {
                let index = this.suggesting.as_ref().map_or(0, |s| s.selected);
                this.pick_suggestion(index, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &DismissSuggestions, _, cx| this.dismiss_suggestions(cx)),
            )
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| this.close(window, cx)))
            .on_action(
                cx.listener(|this, _: &text_field::DismissMenu, window, cx| this.close(window, cx)),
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
                                    MARGIN_TOP,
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
    fn a_reply_goes_to_the_sender_and_to_all_but_me() {
        let (store, id) = store_with_message("");
        let one = start(&store, Language::EnglishUs, reply(id, false)).unwrap();
        assert_eq!(one.draft.to, "Jana <jana@example.com>");
        assert_eq!(one.draft.cc, "");
        assert_eq!(one.draft.subject, "Re: Lunch");
        assert_eq!(one.draft.in_reply_to, Some(id));
        assert_eq!(one.focus, Field::Body);

        // Everyone else it was to or copied to, but me and Jana (who it's to already).
        let all = start(&store, Language::EnglishUs, reply(id, true)).unwrap();
        assert_eq!(all.draft.to, "Jana <jana@example.com>");
        assert_eq!(
            all.draft.cc,
            "Peter <peter@example.com>, Eva <eva@example.com>"
        );
    }

    #[test]
    fn a_reply_goes_to_its_reply_to_in_its_recipients_language() {
        let (store, id) = store_with_message("List <list@example.com>");
        store
            .set_language_rule("list@example.com", Language::Slovak)
            .unwrap();
        let answer = start(&store, Language::EnglishUs, reply(id, false)).unwrap();
        assert_eq!(answer.draft.to, "List <list@example.com>");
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
        for all in [false, true] {
            assert!(start(&store, Language::EnglishUs, reply(draft_id, all)).is_err());
        }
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

        let gone = start(&store, Language::EnglishUs, reply(EmailId(i64::MAX), false));
        assert!(gone.is_err());
    }

    fn reply(id: EmailId, all: bool) -> ComposeKind {
        ComposeKind::Reply { id, all }
    }
}
