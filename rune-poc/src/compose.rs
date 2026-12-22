//! Writing a message: the Mac app's compose sheet (`src/compose.rs`, `src/text_field.rs`) on
//! Rune's own rich text field. Here's its state and what its keys and buttons do to it; `view`
//! draws it and `band` its toolbar.
//!
//! Rune's `TextEdit` holds the text, its formatting, the selection and undo, and takes the keys;
//! what's here is what Rune doesn't know: what goes with a recipient, a language, a misspelled
//! word, a draft.

pub mod band;
pub mod view;

use std::cell::Cell;
use std::ops::Range;
use std::path::PathBuf;

use rune::{Block, ClipboardContent, InputCause, Key, KeyEvent, Mark, Mods, TextEdit, Tx};

use crate::State;
use crate::address::{self, Address};
use crate::languages::{self, Rule};
use crate::links;
use crate::recipients::{self, Kind};
use crate::spelling::{self, Language, Spelling, WordList};
use crate::walk::{self, Direction, Pass, Word};

/// How long after the last change a draft is kept.
pub const SAVE_DELAY: f64 = 0.6;
/// The most a message's attachments may be together, as a server would say.
const MESSAGE_LIMIT: u64 = 25 * 1024 * 1024;
/// The most suggestions a spelling menu shows: a key each.
pub const SUGGESTIONS: usize = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    To,
    Cc,
    Bcc,
    Subject,
    Body,
    Quote,
}

impl Field {
    pub fn key(self) -> &'static str {
        match self {
            Field::To => "to",
            Field::Cc => "cc",
            Field::Bcc => "bcc",
            Field::Subject => "subject",
            Field::Body => "body",
            Field::Quote => "quote",
        }
    }

    pub fn addresses(self) -> bool {
        matches!(self, Field::To | Field::Cc | Field::Bcc)
    }
}

/// The fields whose spelling's checked, in ⌘S's order.
pub const CHECKED: [Field; 2] = [Field::Subject, Field::Body];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BandMenu {
    Language,
    Heading,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Bold,
    Italic,
    Strike,
    Mono,
    /// 1 to 3, or 0 for text.
    Heading(u8),
    Bullets,
    Numbers,
    Quote,
    Link,
    Plain,
}

/// The suggestions open under what's typed in a field of addresses.
#[derive(Clone, Debug)]
pub struct Suggesting {
    pub field: Field,
    pub items: Vec<Address>,
    pub selected: Option<usize>,
}

/// A misspelled word's menu, under it.
#[derive(Clone, Debug, PartialEq)]
pub struct SpellingMenu {
    pub field: Field,
    pub range: Range<usize>,
    pub word: String,
    pub suggestions: Vec<String>,
}

/// The words being linked, and their URL being typed.
#[derive(Clone, Debug)]
pub struct LinkPopup {
    pub range: Range<usize>,
    pub url: Option<String>,
    pub input: TextEdit,
    /// What's typed isn't a URL.
    pub refused: bool,
    /// Where the words are in the window, as last drawn with the cursor in them.
    pub at: Cell<Option<[f32; 4]>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    pub id: u64,
    pub name: String,
    pub size: u64,
}

/// A draft as it's kept: what a store would write, the text as HTML.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub html: String,
    pub quote: Option<String>,
    pub language: Language,
    pub language_fixed: bool,
    pub files: Vec<Attachment>,
}

/// A message as it's sent.
#[derive(Clone, Debug, PartialEq)]
pub struct Outgoing {
    pub to: Vec<Address>,
    pub subject: String,
    pub html: String,
    pub text: String,
}

#[derive(Clone, Default)]
pub struct Compose {
    pub to: TextEdit,
    pub cc: TextEdit,
    pub bcc: TextEdit,
    pub subject: TextEdit,
    pub body: TextEdit,
    pub quote: Option<TextEdit>,
    pub quote_shown: bool,
    pub cc_shown: bool,
    pub bcc_shown: bool,
    pub language: Language,
    /// Picked by hand: the recipients don't change it.
    pub language_fixed: bool,
    pub focused: Option<Field>,
    /// Where the cursor was left by typing: while it's there, the word at it is still being
    /// typed, and isn't marked yet.
    typed_at: Option<(Field, usize)>,
    /// The misspelled words of `CHECKED`'s fields.
    misspelled: [Vec<Range<usize>>; 2],
    pub suggesting: Option<Suggesting>,
    pub menu: Option<SpellingMenu>,
    pass: Option<Pass>,
    pub link: Option<LinkPopup>,
    pub band_menu: Option<BandMenu>,
    pub files: Vec<Attachment>,
    pub files_notice: Option<String>,
    pub dropping: bool,
    pub error: Option<String>,
    /// Said for a moment, over the band: "No misspelled words".
    pub notice: Option<(&'static str, f64)>,
    /// Asked whether to discard it.
    pub asking: bool,
    pub save_at: Option<f64>,
    pub saved: Option<Draft>,
}

/// The rules a new message's language comes from: an address in Slovakia gets Slovak.
fn rules() -> Vec<Rule> {
    vec![Rule {
        pattern: ".sk".into(),
        language: Language::Slovak,
    }]
}

/// The signature that goes under a message, as it's sent (`store::signature_block`).
pub fn signature(language: Language) -> &'static str {
    match language {
        Language::EnglishUs => "-- \nMe\nme@example.com",
        Language::Slovak => "S pozdravom\nMe",
    }
}

fn rich(html: &str) -> TextEdit {
    let mut edit = TextEdit::from_html(html);
    edit.clear_history();
    edit
}

/// The message's text as plain text: a list's items marked, a quote's lines after `> `.
pub fn plain_text(edit: &TextEdit) -> String {
    let mut lines = Vec::new();
    let mut counts = [0; rune::MAX_LIST_LEVEL as usize + 1];
    for (at, line) in edit.text.split('\n').enumerate() {
        let block = edit.blocks().get(at).copied().unwrap_or_default();
        if !matches!(block, Block::Numbered(_) | Block::Bullet(_)) {
            counts.fill(0);
        }
        lines.push(match block {
            Block::Bullet(level) => format!("{}- {line}", "  ".repeat(level as usize)),
            Block::Numbered(level) => {
                counts[level as usize + 1..].fill(0);
                counts[level as usize] += 1;
                let number = counts[level as usize];
                format!("{}{number}. {line}", "  ".repeat(level as usize))
            }
            Block::Quote => format!("> {line}"),
            _ => line.to_string(),
        });
    }
    lines.join("\n")
}

impl Compose {
    pub fn new() -> Self {
        Compose {
            to: TextEdit::new(""),
            cc: TextEdit::new(""),
            bcc: TextEdit::new(""),
            subject: TextEdit::new(""),
            body: TextEdit::new("").rich(),
            ..Compose::default()
        }
    }

    /// A reply to `from`, what they wrote quoted (hidden until it's asked for).
    pub fn reply(from: &Address, subject: &str, quote: &str) -> Self {
        let bare = subject.trim_start_matches("Re: ");
        let mut compose = Compose {
            to: recipients::field_of(std::slice::from_ref(from)),
            subject: TextEdit::new(format!("Re: {bare}")),
            quote: Some(rich(quote)),
            ..Compose::new()
        };
        compose.follow_recipients();
        compose
    }

    pub fn from_draft(draft: &Draft, spelling: &Spelling) -> Self {
        let field = |list: &str| recipients::field_of(&address::parse_list(list));
        let mut compose = Compose {
            to: field(&draft.to),
            cc: field(&draft.cc),
            bcc: field(&draft.bcc),
            subject: TextEdit::new(draft.subject.clone()),
            body: rich(&draft.html).rich(),
            quote: draft.quote.as_deref().map(rich),
            language: draft.language,
            language_fixed: draft.language_fixed,
            files: draft.files.clone(),
            saved: Some(draft.clone()),
            ..Compose::default()
        };
        compose.check_spelling(spelling);
        compose
    }

    pub fn draft(&self) -> Draft {
        let list = |field: &TextEdit| {
            let mut all = recipients::of(field);
            for gap in recipients::typed(field) {
                all.extend(address::parse_list(&field.text[gap]));
            }
            address::header_list(&all)
        };
        Draft {
            to: list(&self.to),
            cc: list(&self.cc),
            bcc: list(&self.bcc),
            subject: self.subject.text.trim().to_string(),
            html: self.body.to_html(),
            quote: self.quote.as_ref().map(TextEdit::to_html),
            language: self.language,
            language_fixed: self.language_fixed,
            files: self.files.clone(),
        }
    }

    /// Nothing written: there's nothing to keep, nor to ask about.
    pub fn is_blank(&self) -> bool {
        let empty = |field: &TextEdit| field.text.trim().is_empty();
        [&self.cc, &self.bcc, &self.body].into_iter().all(empty)
            && self.files.is_empty()
            && (self.quote.is_some() || (empty(&self.to) && empty(&self.subject)))
    }

    pub fn edit(&self, field: Field) -> Option<&TextEdit> {
        Some(match field {
            Field::To => &self.to,
            Field::Cc => &self.cc,
            Field::Bcc => &self.bcc,
            Field::Subject => &self.subject,
            Field::Body => &self.body,
            Field::Quote => return self.quote.as_ref(),
        })
    }

    pub fn edit_mut(&mut self, field: Field) -> Option<&mut TextEdit> {
        Some(match field {
            Field::To => &mut self.to,
            Field::Cc => &mut self.cc,
            Field::Bcc => &mut self.bcc,
            Field::Subject => &mut self.subject,
            Field::Body => &mut self.body,
            Field::Quote => return self.quote.as_mut(),
        })
    }

    pub fn shows(&self, field: Field) -> bool {
        match field {
            Field::Cc => self.cc_shown || !self.cc.text.is_empty(),
            Field::Bcc => self.bcc_shown || !self.bcc.text.is_empty(),
            Field::Quote => self.quote.is_some() && self.quote_shown,
            _ => true,
        }
    }

    /// The text with the cursor in it that takes formatting.
    pub fn writing(&self) -> Option<Field> {
        self.focused
            .filter(|f| matches!(f, Field::Body | Field::Quote))
    }

    // ---- What's typed ----

    /// `field` changed, by `cause`.
    pub fn changed(&mut self, field: Field, cause: Option<InputCause>, spelling: &Spelling) {
        self.error = None;
        self.menu = None;
        let typed = matches!(cause, Some(InputCause::Typed | InputCause::ImeCommit));
        if field.addresses() {
            let edit = self.edit_mut(field).expect("a field of addresses");
            recipients::finish(edit, false);
            self.suggest(field);
            self.follow_recipients();
        } else if typed && !(field != Field::Subject && self.format_as_typed(field)) {
            self.put_diacritics(field, spelling);
        }
        if self.link.as_ref().is_some_and(|_| field == Field::Body) {
            self.link = None;
        }
        self.typed_at = matches!(cause, Some(InputCause::Typed | InputCause::Delete))
            .then(|| (field, self.edit(field).map_or(0, |edit| edit.focus)));
        self.check_spelling(spelling);
    }

    /// `- `, `1. ` or `> ` typed at a paragraph's start makes it a list's item or a quote, in a
    /// step of its own.
    fn format_as_typed(&mut self, field: Field) -> bool {
        let edit = self.edit_mut(field).expect("a text");
        let line = edit.line_range(edit.line_of_byte(edit.focus));
        if edit.active_block() != Block::Paragraph {
            return false;
        }
        let block = match &edit.text[line.start..edit.focus] {
            "- " | "* " => Block::Bullet(0),
            "1. " => Block::Numbered(0),
            "> " => Block::Quote,
            _ => return false,
        };
        let typed = line.start..edit.focus;
        edit.undo_group(|edit| {
            edit.set_selection(typed.start, typed.end);
            edit.insert("");
            edit.set_block(block);
        });
        true
    }

    /// Slovak: the word a space or a punctuation mark just finished gets its diacritics, in a
    /// step of its own, so ⌘Z takes them off and leaves the space.
    fn put_diacritics(&mut self, field: Field, spelling: &Spelling) {
        let language = self.language;
        let edit = self.edit_mut(field).expect("a text");
        let cursor = edit.focus;
        if edit.anchor != cursor {
            return;
        }
        let last = edit.text[..cursor].char_indices().next_back();
        let Some((end, _)) = last.filter(|(at, _)| spelling::ends_word(&edit.text[*at..cursor]))
        else {
            return;
        };
        let Some(word) = spelling::word_finished_at(&edit.text, end) else {
            return;
        };
        if is_code_or_link(edit, &word) {
            return;
        }
        let Some(fixed) = spelling.diacritics_fix(language, &edit.text[word.clone()]) else {
            return;
        };
        let cursor = cursor - word.len() + fixed.len();
        edit.undo_group(|edit| {
            edit.set_selection(word.start, word.end);
            edit.insert(&fixed);
            edit.set_caret(cursor);
        });
    }

    /// The selection moved. Rune says so after a key that typed too: then nothing's finished.
    pub fn moved(&mut self, field: Field) {
        if self.typed_at == self.edit(field).map(|edit| (field, edit.focus)) {
            return;
        }
        self.typed_at = None;
        if self.menu.as_ref().is_some_and(|menu| {
            let range = self.edit(menu.field).map(TextEdit::range);
            range != Some((menu.range.start, menu.range.end))
        }) {
            self.menu = None;
        }
        if field.addresses() {
            self.suggesting = None;
        }
    }

    pub fn focus_changed(&mut self, field: Field, focused: bool) {
        if focused {
            self.focused = Some(field);
            return;
        }
        self.typed_at = None;
        if self.focused == Some(field) {
            self.focused = None;
        }
        if field.addresses() {
            self.finish(field);
            self.suggesting = None;
        }
        // Cc and Bcc hide again, left empty.
        match field {
            Field::Cc if self.cc.text.is_empty() => self.cc_shown = false,
            Field::Bcc if self.bcc.text.is_empty() => self.bcc_shown = false,
            _ => {}
        }
    }

    // ---- Recipients ----

    fn finish(&mut self, field: Field) -> bool {
        let edit = self.edit_mut(field).expect("a field of addresses");
        let finished = recipients::finish(edit, true);
        self.follow_recipients();
        finished
    }

    fn suggest(&mut self, field: Field) {
        self.suggesting = None;
        let edit = self.edit(field).expect("a field of addresses");
        let Some(query) = recipients::typing(edit).map(|gap| edit.text[gap].trim()) else {
            return;
        };
        if query.contains('<') {
            return;
        }
        let items = recipients::suggest(query, &recipients::of(edit));
        if items.is_empty() {
            return;
        }
        // An address typed whole is the one highlighted, or if it's none of theirs, nothing.
        let selected = (items.iter())
            .position(|item| item.email.eq_ignore_ascii_case(query))
            .or_else(|| (!address::is_valid(query)).then_some(0));
        self.suggesting = Some(Suggesting {
            field,
            items,
            selected,
        });
    }

    /// The suggestion takes the place of what's typed.
    pub fn pick_suggestion(&mut self, at: usize) {
        let Some(suggesting) = self.suggesting.take() else {
            return;
        };
        let edit = self.edit_mut(suggesting.field).expect("its field");
        if let (Some(gap), Some(address)) = (recipients::typing(edit), suggesting.items.get(at)) {
            edit.undo_group(|edit| {
                recipients::put(edit, gap, address);
            });
        }
        self.follow_recipients();
    }

    /// The first recipient with a rule for their address picks the language, until one's picked
    /// by hand.
    fn follow_recipients(&mut self) {
        if self.language_fixed {
            return;
        }
        let rules = rules();
        let language = (recipients::of(&self.to).iter())
            .filter(|to| address::is_valid(&to.email))
            .find_map(|to| languages::language_for(&to.email, &rules));
        self.language = language.unwrap_or(self.language);
    }

    /// A pill double-clicked: its address as text again, to edit.
    pub fn edit_pill(&mut self, field: Field, id: &str) {
        let edit = self.edit_mut(field).expect("a field of addresses");
        let pill = edit
            .pills()
            .find(|(_, each)| *each == id)
            .map(|(range, _)| range);
        if let Some(pill) = pill {
            edit.undo_group(|edit| {
                edit.set_selection(pill.start, pill.end);
                edit.insert("");
                edit.insert(id);
            });
            self.suggesting = None;
        }
    }

    fn address_key(&mut self, field: Field, event: &KeyEvent) -> bool {
        let plain = event.mods == Mods::default();
        if let Some(suggesting) = &mut self.suggesting {
            let last = suggesting.items.len() - 1;
            match (&event.key, suggesting.selected) {
                (Key::Down, at) => {
                    suggesting.selected =
                        Some(at.map_or(0, |at| if at == last { 0 } else { at + 1 }));
                    return true;
                }
                (Key::Up, at) => {
                    let at = at.filter(|at| *at > 0);
                    suggesting.selected = Some(at.map_or(last, |at| at - 1));
                    return true;
                }
                (Key::Enter | Key::Tab, Some(at)) if plain => {
                    self.pick_suggestion(at);
                    return true;
                }
                (Key::Escape, _) => {
                    self.suggesting = None;
                    return true;
                }
                _ => {}
            }
        }
        match &event.key {
            Key::Enter => {
                self.finish(field);
                true
            }
            Key::Tab => {
                self.finish(field);
                self.suggesting = None;
                false
            }
            // ⌫ and ← select the pill before the cursor; then ⌫ takes it away.
            Key::Backspace | Key::Left if plain => {
                let edit = self.edit_mut(field).expect("a field of addresses");
                let (from, to) = edit.range();
                let selected = edit.pills().any(|(pill, _)| pill == (from..to));
                if from != to && !(selected && event.key == Key::Left) {
                    return false;
                }
                let before = edit
                    .pills()
                    .find(|(pill, _)| pill.end == from)
                    .map(|(pill, _)| pill);
                if let Some(pill) = before {
                    edit.set_selection(pill.start, pill.end);
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    // ---- Spelling ----

    pub fn check_spelling(&mut self, spelling: &Spelling) {
        self.misspelled = CHECKED.map(|field| {
            let edit = self.edit(field).expect("a text");
            let mut words = spelling.misspellings(self.language, &edit.text);
            words.retain(|word| !is_code_or_link(edit, word));
            words
        });
    }

    /// The words marked in `field`: not the one being typed.
    pub fn marked(&self, field: Field) -> Vec<Range<usize>> {
        let Some(at) = CHECKED.iter().position(|each| *each == field) else {
            return Vec::new();
        };
        let cursor = self.edit(field).expect("a text").focus;
        let typing = self.typed_at == Some((field, cursor));
        (self.misspelled[at].iter())
            .filter(|word| !(typing && word.start < cursor && cursor <= word.end))
            .cloned()
            .collect()
    }

    fn words(&self) -> Vec<Word> {
        (self.misspelled.iter().enumerate())
            .flat_map(|(at, words)| words.iter().map(move |word| (at, word.clone())))
            .collect()
    }

    fn revisions(&self) -> [u64; 2] {
        [
            self.subject.content_revision(),
            self.body.content_revision(),
        ]
    }

    /// ⌘S (or Tab, ⇧Tab in a word's menu): the next misspelled word that way, its menu open.
    pub fn walk(&mut self, direction: Direction, spelling: &Spelling, tx: &mut Tx) {
        let place = |field| CHECKED.iter().position(|each| *each == field);
        // From the recipients: before the subject.
        let (field, cursor) = match self.focused {
            Some(field) => match place(field) {
                Some(at) => (at, self.edit(field).expect("a text").range()),
                None => (0, (0, 0)),
            },
            None => (1, (self.body.text.len(), self.body.text.len())),
        };
        let here = (field, cursor.0..cursor.1);
        let revisions = self.revisions();
        let pass = self.pass.take().filter(|pass| pass.revisions == revisions);
        let menu =
            (self.menu.as_ref()).map(|menu| (place(menu.field).unwrap_or(1), menu.range.clone()));
        let from = menu
            .or_else(|| pass.as_ref().map(|pass| pass.at.clone()))
            .unwrap_or((field, cursor.1..cursor.1));
        let origin = pass.map_or(here, |pass| pass.origin);
        match walk::next(&self.words(), &from, direction) {
            Some(word) => self.open_word(word, origin, direction, spelling, tx),
            None => self.say("No misspelled words", tx),
        }
    }

    fn open_word(
        &mut self,
        (at, range): Word,
        origin: Word,
        direction: Direction,
        spelling: &Spelling,
        tx: &mut Tx,
    ) {
        self.open_menu(CHECKED[at], range.clone(), spelling, tx);
        self.pass = Some(Pass {
            origin,
            at: (at, range),
            direction,
            revisions: self.revisions(),
        });
    }

    /// Selects a misspelled word and opens its menu.
    pub fn open_menu(
        &mut self,
        field: Field,
        range: Range<usize>,
        spelling: &Spelling,
        tx: &mut Tx,
    ) {
        let language = self.language;
        let edit = self.edit_mut(field).expect("a text");
        edit.set_selection(range.start, range.end);
        let word = edit.text[range.clone()].to_string();
        let mut suggestions = spelling.suggest(language, &word);
        suggestions.truncate(SUGGESTIONS);
        self.menu = Some(SpellingMenu {
            field,
            range,
            word,
            suggestions,
        });
        self.typed_at = None;
        self.link = None;
        tx.focus(field.key(), false);
    }

    /// The menu's word is dealt with: replaced by `with`, or learned or ignored (`None`). On to
    /// the next one on a walk, or with none left, back to where the cursor was.
    fn resolve(&mut self, with: Option<&str>, spelling: &Spelling, tx: &mut Tx) {
        let Some(menu) = self.menu.take() else { return };
        let len = with.map_or(menu.range.len(), str::len);
        if let Some(with) = with {
            let edit = self.edit_mut(menu.field).expect("a text");
            edit.undo_group(|edit| {
                edit.set_selection(menu.range.start, menu.range.end);
                edit.insert(with);
            });
        }
        self.check_spelling(spelling);
        let end = menu.range.start + len;
        let Some(mut pass) = self.pass.take() else {
            self.edit_mut(menu.field).expect("a text").set_caret(end);
            return;
        };
        pass.at = (pass.at.0, menu.range.start..end);
        if pass.origin.0 == pass.at.0 {
            let shift = |at| walk::shift_offset(at, &menu.range, len);
            pass.origin.1 = shift(pass.origin.1.start)..shift(pass.origin.1.end);
        }
        if let Some(next) = walk::neighbor(&self.words(), &pass.at, pass.direction) {
            self.open_word(next, pass.origin, pass.direction, spelling, tx);
            return;
        }
        let (at, selection) = pass.origin;
        let field = CHECKED[at];
        let edit = self.edit_mut(field).expect("a text");
        edit.set_selection(selection.start, selection.end);
        tx.focus(field.key(), false);
    }

    pub fn pick_spelling(&mut self, at: usize, spelling: &Spelling, tx: &mut Tx) {
        let word = (self.menu.as_ref()).and_then(|menu| menu.suggestions.get(at).cloned());
        if let Some(word) = word {
            self.resolve(Some(&word), spelling, tx);
            self.keep(tx);
        }
    }

    pub fn teach(&mut self, learn: bool, spelling: &mut Spelling, tx: &mut Tx) {
        let Some(menu) = &self.menu else { return };
        let list = match learn {
            true => WordList::Learned(self.language),
            false => WordList::Ignored,
        };
        spelling.add(list, &menu.word);
        self.resolve(None, spelling, tx);
    }

    fn menu_key(&mut self, event: &KeyEvent, spelling: &mut Spelling, tx: &mut Tx) -> bool {
        match &event.key {
            Key::Escape => self.menu = None,
            Key::Tab if event.mods.shift => self.walk(Direction::Back, spelling, tx),
            Key::Tab => self.walk(Direction::Forward, spelling, tx),
            Key::Text(text) if event.mods == Mods::default() => {
                let digit = text
                    .parse::<usize>()
                    .ok()
                    .filter(|n| (1..=SUGGESTIONS).contains(n));
                match (text.as_str(), digit) {
                    (_, Some(digit)) => self.pick_spelling(digit - 1, spelling, tx),
                    ("l", _) => self.teach(true, spelling, tx),
                    ("i", _) => self.teach(false, spelling, tx),
                    _ => return false,
                }
            }
            _ => return false,
        }
        true
    }

    // ---- The language ----

    pub fn pick_language(&mut self, language: Language, spelling: &Spelling) {
        self.language_fixed = true;
        self.language = language;
        self.band_menu = None;
        self.menu = None;
        self.check_spelling(spelling);
    }

    // ---- Formatting ----

    pub fn has(&self, format: Format) -> bool {
        let Some(edit) = self.writing().and_then(|field| self.edit(field)) else {
            return false;
        };
        let block = edit.active_block();
        match format {
            Format::Bold => edit.has_mark(&Mark::Bold),
            Format::Italic => edit.has_mark(&Mark::Italic),
            Format::Strike => edit.has_mark(&Mark::Strike),
            Format::Mono => edit.has_mark(&Mark::Code),
            Format::Heading(level) => self.heading() == level,
            Format::Bullets => matches!(block, Block::Bullet(_)),
            Format::Numbers => matches!(block, Block::Numbered(_)),
            Format::Quote => block == Block::Quote,
            Format::Link => edit.active_link().is_some(),
            Format::Plain => false,
        }
    }

    /// The heading the selection's at, 0 for text.
    pub fn heading(&self) -> u8 {
        let edit = self.writing().and_then(|field| self.edit(field));
        match edit.map(TextEdit::active_block) {
            Some(Block::Heading(level)) => level,
            _ => 0,
        }
    }

    pub fn apply(&mut self, format: Format, tx: &mut Tx) {
        let Some(field) = self.writing() else { return };
        if format == Format::Link {
            return self.open_link(field, tx);
        }
        let edit = self.edit_mut(field).expect("a text");
        match format {
            Format::Bold => edit.toggle_mark(Mark::Bold),
            Format::Italic => edit.toggle_mark(Mark::Italic),
            Format::Strike => edit.toggle_mark(Mark::Strike),
            Format::Mono => edit.toggle_mark(Mark::Code),
            Format::Heading(0) => edit.set_block(Block::Paragraph),
            Format::Heading(level) => edit.toggle_block(Block::Heading(level)),
            Format::Bullets => edit.toggle_block(Block::Bullet(0)),
            Format::Numbers => edit.toggle_block(Block::Numbered(0)),
            Format::Quote => edit.toggle_block(Block::Quote),
            Format::Plain => edit.undo_group(|edit| {
                for mark in [
                    Mark::Bold,
                    Mark::Italic,
                    Mark::Underline,
                    Mark::Strike,
                    Mark::Code,
                ] {
                    edit.remove_mark(&mark);
                }
                edit.set_link(None);
                edit.set_block(Block::Paragraph);
            }),
            Format::Link => unreachable!(),
        }
        self.band_menu = None;
        self.keep(tx);
    }

    // ---- Links ----

    /// ⌘K: the selection's (or the word's, or the link's) URL, in a popup under it. Empty, it
    /// takes a URL off the clipboard.
    fn open_link(&mut self, field: Field, tx: &mut Tx) {
        if field != Field::Body {
            return;
        }
        let (from, to) = self.body.range();
        let range = link_at(&self.body, from)
            .map(|(range, _)| range.start.min(from)..range.end.max(to))
            .or_else(|| (from != to).then_some(from..to))
            .or_else(|| {
                spelling::words_to_check(&self.body.text)
                    .into_iter()
                    .find(|word| word.start <= from && from <= word.end)
            });
        let Some(range) = range else { return };
        let url = link_at(&self.body, from).map(|(_, url)| url);
        self.body.set_selection(range.start, range.end);
        let mut input = TextEdit::new(url.clone().unwrap_or_default());
        input.set_selection(0, input.text.len());
        if url.is_none() {
            tx.read_clipboard(|s: &mut State, content: &ClipboardContent, _| {
                let link = s.compose.as_mut().and_then(|c| c.link.as_mut());
                if let (Some(link), Some(url)) = (link, links::link_url(content.text()))
                    && link.input.text.is_empty()
                {
                    link.input = TextEdit::new(url);
                    link.input.set_selection(0, link.input.text.len());
                }
            });
        }
        self.link = Some(LinkPopup {
            range,
            url,
            input,
            refused: false,
            at: Cell::default(),
        });
        tx.focus_when_shown("link", false);
    }

    /// Return in the popup: links the words to what's typed; nothing takes the link off.
    pub fn commit_link(&mut self, tx: &mut Tx) {
        let Some(link) = &mut self.link else { return };
        let typed = link.input.text.trim();
        let url = links::typed_url(typed);
        if url.is_none() && !typed.is_empty() {
            link.refused = true;
            return;
        }
        self.set_link(url.as_deref(), tx);
    }

    pub fn set_link(&mut self, url: Option<&str>, tx: &mut Tx) {
        let Some(link) = self.link.take() else { return };
        self.body.undo_group(|body| {
            body.set_selection(link.range.start, link.range.end);
            body.set_link(url);
            body.set_caret(link.range.end);
        });
        tx.focus("body", false);
        self.keep(tx);
    }

    /// A click on a link opens its popup, the keyboard staying in the text.
    pub fn clicked_text(&mut self, offset: usize) {
        self.link = link_at(&self.body, offset).map(|(range, url)| LinkPopup {
            range,
            input: TextEdit::new(url.clone()),
            url: Some(url),
            refused: false,
            at: Cell::default(),
        });
    }

    // ---- Attachments ----

    pub fn attach(&mut self, paths: &[PathBuf], tx: &mut Tx) {
        self.dropping = false;
        self.files_notice = None;
        for path in paths {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            match std::fs::metadata(path) {
                Ok(meta) if meta.is_dir() => {
                    self.files_notice = Some(format!("{name} is a folder: zip it to attach it."));
                }
                Ok(meta) => self.add_file(name.into_owned(), meta.len()),
                Err(_) => self.files_notice = Some(format!("Couldn't read {name}.")),
            }
        }
        self.keep(tx);
    }

    pub fn add_file(&mut self, name: String, size: u64) {
        let id = self.files.iter().map(|file| file.id).max().unwrap_or(0) + 1;
        self.files.push(Attachment { id, name, size });
    }

    pub fn remove_file(&mut self, id: u64, tx: &mut Tx) {
        self.files.retain(|file| file.id != id);
        self.files_notice = None;
        self.keep(tx);
    }

    /// Why the files can't go: together over what a message may carry.
    pub fn files_refusal(&self) -> Option<String> {
        let mut total = 0;
        for file in &self.files {
            if total + file.size > MESSAGE_LIMIT {
                return Some(format!(
                    "{} is {}, and your server takes {} with a message.",
                    file.name,
                    size_words(file.size),
                    size_words(MESSAGE_LIMIT)
                ));
            }
            total += file.size;
        }
        None
    }

    // ---- Keeping and sending ----

    fn say(&mut self, words: &'static str, tx: &mut Tx) {
        let until = tx.clock() + 1.6;
        self.notice = Some((words, until));
        tx.wake_at(until);
    }

    /// A change to keep, a moment after the last.
    pub fn keep(&mut self, tx: &mut Tx) {
        let at = tx.clock() + SAVE_DELAY;
        self.save_at = Some(at);
        tx.wake_at(at);
    }

    /// What `poll` does here: the draft kept, the notice gone. Whether anything changed.
    pub fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        let mut changed = false;
        if let Some(at) = self.save_at {
            if now >= at {
                self.save_at = None;
                self.saved = (!self.is_blank()).then(|| self.draft());
                changed = true;
            } else {
                tx.wake_at(at);
            }
        }
        if let Some((_, until)) = self.notice {
            if now >= until {
                self.notice = None;
                changed = true;
                tx.animated();
            } else {
                tx.wake_at(until);
            }
        }
        changed
    }

    /// The message to send, or why it can't be.
    pub fn outgoing(&mut self) -> Result<Outgoing, String> {
        for field in [Field::To, Field::Cc, Field::Bcc] {
            self.finish(field);
        }
        let draft = self.draft();
        if let Some(why) = self.files_refusal() {
            return Err(why);
        }
        address::validate_recipients(&draft.to, &draft.cc, &draft.bcc)?;
        let everyone = [&self.to, &self.cc, &self.bcc].map(recipients::of).concat();
        let blocked: Vec<String> = (everyone.iter())
            .map(recipients::label)
            .filter(|(kind, _)| *kind == Kind::Blocked)
            .map(|(_, name)| name)
            .collect();
        if !blocked.is_empty() {
            let them = if blocked.len() == 1 { "them" } else { "each" };
            return Err(format!(
                "You blocked {}: take {them} out, or unblock {them}, to send it.",
                blocked.join(", ")
            ));
        }
        let signature = signature(self.language);
        let mut text = format!("{}\n\n{signature}", plain_text(&self.body).trim_end());
        let lines: Vec<String> = signature.lines().map(escape_html).collect();
        let mut html = format!("{}<p>{}</p>", self.body.to_html(), lines.join("<br>"));
        if let Some(quote) = &self.quote {
            let quoted = plain_text(quote).replace('\n', "\n> ");
            text = format!("{text}\n\n> {quoted}");
            html = format!("{html}<blockquote>{}</blockquote>", quote.to_html());
        }
        Ok(Outgoing {
            to: recipients::of(&self.to),
            subject: draft.subject,
            html,
            text,
        })
    }
}

/// `text`, safe in HTML.
fn escape_html(text: &str) -> String {
    (text.replace('&', "&amp;").replace('<', "&lt;")).replace('>', "&gt;")
}

pub fn size_words(size: u64) -> String {
    match size {
        0..1024 => format!("{size} bytes"),
        1024..1_048_576 => format!("{} KB", size / 1024),
        _ => format!("{:.1} MB", size as f64 / 1_048_576.),
    }
}

/// Whether any of `range` is monospaced or linked: neither checked nor given diacritics.
fn is_code_or_link(edit: &TextEdit, range: &Range<usize>) -> bool {
    edit.marks().iter().any(|mark| {
        matches!(mark.mark, Mark::Code | Mark::Link(_))
            && mark.start < range.end
            && range.start < mark.end
    })
}

/// The link at `offset`: its words and its URL.
fn link_at(edit: &TextEdit, offset: usize) -> Option<(Range<usize>, String)> {
    edit.marks().iter().find_map(|mark| match &mark.mark {
        Mark::Link(url) if mark.start <= offset && offset <= mark.end => {
            Some((mark.start..mark.end, url.clone()))
        }
        _ => None,
    })
}

// ---- Keys ----

/// The keys of the whole sheet, before the field with the cursor sees them. Whether it's taken.
pub fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let State {
        compose: Some(compose),
        spelling,
        ..
    } = s
    else {
        return false;
    };
    if compose.asking {
        match event.key {
            Key::Enter => s.discard(tx),
            Key::Escape => compose.asking = false,
            _ => {}
        }
        return true;
    }
    if compose.menu.is_some() {
        if compose.menu_key(event, spelling, tx) {
            return true;
        }
        if !event.is_command('s') {
            compose.menu = None;
        }
    }
    let Mods {
        shift, alt, ctrl, ..
    } = event.mods;
    let chord = match &event.key {
        Key::Command(c) => Some(*c),
        _ => None,
    };
    let format = match (chord, shift, alt) {
        (Some('b'), false, false) => Some(Format::Bold),
        (Some('i'), false, false) => Some(Format::Italic),
        (Some('x'), true, false) => Some(Format::Strike),
        (Some('e'), false, false) => Some(Format::Mono),
        (Some('k'), false, false) => Some(Format::Link),
        (Some('\\'), false, false) => Some(Format::Plain),
        (Some(level @ '0'..='3'), false, true) => Some(Format::Heading(level as u8 - b'0')),
        // Rune says which character a key types with ⇧ held, not which key it is.
        (Some('8' | '*'), true, false) => Some(Format::Bullets),
        (Some('7' | '&'), true, false) => Some(Format::Numbers),
        (Some('9' | '('), true, false) => Some(Format::Quote),
        _ => None,
    };
    if let Some(format) = format {
        compose.apply(format, tx);
        return true;
    }
    match (&event.key, shift, alt) {
        (Key::Command('s'), false, false) => compose.walk(Direction::Back, spelling, tx),
        (Key::Command('l'), false, false) => {
            compose.pick_language(compose.language.next(), spelling);
        }
        (Key::Command('c'), false, true) => show_copy(compose, Field::Cc, tx),
        (Key::Command('b'), false, true) => show_copy(compose, Field::Bcc, tx),
        (Key::Command('a'), true, false) => attach_files(tx),
        (Key::Command('w'), false, false) => s.close_compose(tx),
        (Key::Text(q), false, false) if q == "q" && ctrl => toggle_quote(compose, tx),
        (Key::Enter, false, false) if event.mods.cmd => s.send(tx),
        (Key::Backspace, true, false) if event.mods.cmd => s.ask_to_discard(tx),
        (Key::Escape, ..) if compose.suggesting.is_some() => return false,
        (Key::Escape, ..) => {
            if compose.link.take().is_some() {
                tx.focus("body", false);
            } else if compose.band_menu.take().is_none() {
                s.close_compose(tx);
            }
        }
        _ => return false,
    }
    true
}

/// ⌥⌘C, ⌥⌘B: Cc or Bcc shown, the cursor in it; or, empty, hidden again.
pub fn show_copy(compose: &mut Compose, field: Field, tx: &mut Tx) {
    let empty = compose.edit(field).is_some_and(|edit| edit.text.is_empty());
    let hide = compose.focused == Some(field) && empty;
    match field {
        Field::Cc => compose.cc_shown = !hide,
        _ => compose.bcc_shown = !hide,
    }
    tx.focus_when_shown(if hide { "to" } else { field.key() }, false);
}

/// ⌃Q: the reply's quote shown, or hidden again.
pub fn toggle_quote(compose: &mut Compose, tx: &mut Tx) {
    if compose.quote.is_some() {
        compose.quote_shown = !compose.quote_shown;
        if !compose.quote_shown && compose.focused == Some(Field::Quote) {
            tx.focus("body", false);
        }
    }
}

/// ⇧⌘A: macOS's panel.
pub fn attach_files(tx: &mut Tx) {
    let options = rune::FileDialogOptions::default();
    tx.open_files(options, |s: &mut State, chosen, tx| {
        if let (Some(compose), Ok(Some(paths))) = (s.compose.as_mut(), chosen) {
            compose.attach(&paths, tx);
        }
    });
}

/// Files or an image pasted are attached; anything else is the field's to paste.
pub fn paste(s: &mut State, content: &ClipboardContent, tx: &mut Tx) -> bool {
    let Some(compose) = s.compose.as_mut() else {
        return false;
    };
    if !content.files().is_empty() {
        compose.attach(content.files(), tx);
        return true;
    }
    if let Some(image) = content.image().filter(|_| content.text().is_empty()) {
        compose.add_file("Image.png".into(), image.png().len() as u64);
        compose.keep(tx);
        return true;
    }
    false
}

/// A field's own keys.
pub fn field_key(s: &mut State, field: Field, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(compose) = s.compose.as_mut() else {
        return false;
    };
    if field.addresses() {
        let taken = compose.address_key(field, event);
        compose.keep(tx);
        return taken;
    }
    if field == Field::Subject && event.key == Key::Enter && !event.mods.cmd {
        tx.focus("body", false);
        return true;
    }
    false
}
