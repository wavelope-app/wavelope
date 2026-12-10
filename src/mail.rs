//! What you do to mail (archive, put it in Get back to or back in the inbox, mark read, spam,
//! delete, approve a sender, send a sender to the news, block a sender), and undoing it. Every
//! window shares one `Mail`, and listens to it to stay up to date: a message archived in its own
//! window disappears from the main window's list.

use std::borrow::Cow;
use std::time::Duration;

use anyhow::{Context as _, Result};
use chrono::{DateTime, Utc};
use gpui::{App, AppContext, ClipboardItem, Context, Entity, EventEmitter, Global};

use crate::LogErr;
use crate::address::Address;
use crate::debug_log;
use crate::shake;
use crate::store::{Email, EmailId, EmailState, Mailbox, Sender, Store, TRASH_DAYS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
///
/// A move goes one way: to where a message is already (archiving what's archived, ⌫ in the
/// Trash), or one it can't make (a draft to the archive), does nothing (`apply` returns `None`),
/// and the window shakes the message (`shake.rs`). Out of a place is into another: `s` takes mail
/// out of the archive, Spam, Blocked or the Trash.
pub enum MailAction {
    /// Archives a message's whole thread (and marks it read), from any of its messages, mine
    /// too: its mail in the inbox, Get back to and News, and the message itself from Spam or
    /// Blocked. From the Trash, the message alone (not mine). Not a draft.
    Archive,
    /// `d`: puts a message's whole thread in Get back to, as `Archive` archives it (its mail in the
    /// inbox, the archive and News), read or not as it was. What's in News stays there too.
    GetBackTo,
    /// `s`: puts a message's whole thread in the inbox, to sort through (its mail in Get back to,
    /// the archive and News, and the message itself from Spam or Blocked), read or not as it was;
    /// from the Trash, the message alone, and mine back where it was (Sent, Drafts). In News, its
    /// sender's mail too, from now on: they're out of the news.
    SortThrough,
    /// Marks a message read, or unread again.
    ToggleRead,
    /// `x`: moves a message to Spam (from the Trash too). Not mine.
    Spam,
    /// Approves the sender (unblocking them, if they're blocked).
    ApproveSender,
    /// `⇧N`: files the sender's mail in News from now on (approving them), what of it is in the
    /// inbox (or Blocked) now too.
    News,
    /// `e`: blocks the sender: their mail goes to Blocked from now on, and what's in the inbox and
    /// News already. (`q` lets them in again.)
    Block,
    /// `⌫`: moves a message or a draft to the Trash.
    Delete,
}

impl MailAction {
    /// As the log has it when it does nothing: `refused CODE of email N`.
    pub fn code(self) -> &'static str {
        match self {
            MailAction::Archive => "archive",
            MailAction::GetBackTo => "get back to",
            MailAction::SortThrough => "sort through",
            MailAction::ToggleRead => "read",
            MailAction::Spam => "spam",
            MailAction::ApproveSender => "approve",
            MailAction::News => "news",
            MailAction::Block => "block",
            MailAction::Delete => "delete",
        }
    }
}

/// What changed, as it was before: an undo puts it back.
#[derive(Clone, Debug)]
enum Revert {
    Email {
        id: EmailId,
        state: EmailState,
    },
    Sender {
        address: String,
        approved: bool,
        news: bool,
        blocked: bool,
    },
}

/// A done action, for its undo.
#[derive(Clone, Debug)]
pub struct Done {
    pub email_id: EmailId,
    /// "Archived", "Marked as read", …
    pub label: Cow<'static, str>,
    /// Where it went, when it isn't where it was any more (archived, spam, moved to News): a
    /// list drops it, and the animation flies it there.
    pub to: Option<Mailbox>,
    /// It went (`to`), and it's where it was too: news put in Get back to stays in News. Its
    /// envelope flies all the same, but no list drops it.
    pub stayed: bool,
    revert: Vec<Revert>,
}

impl Done {
    /// The message isn't where it was.
    pub fn moved(&self) -> bool {
        self.to.is_some() && !self.stayed
    }
}

pub enum MailEvent {
    /// Messages or senders changed: lists and counts read the database again.
    Changed,
    /// Only a draft changed (saved while it's written, or emptied): only what shows drafts
    /// reads again, and the counts.
    DraftChanged,
    /// Writing stopped without sending (closed with Escape or ⌘W, or left for another page) and
    /// what was written is kept as draft `id`, from its sheet at `from` (`None`: not on the
    /// page): its envelope flies to Drafts. A change to the drafts too.
    DraftKept {
        id: EmailId,
        from: Option<crate::flight::Origin>,
    },
    /// Message `id` was sent, from its sheet at `from` on a page of its own (`None`: a reply, at
    /// the bottom of its thread, where it stays). It's a change too.
    Sent {
        id: EmailId,
        from: Option<crate::flight::Origin>,
    },
}

#[derive(Default)]
pub struct Mail {
    /// Actions since launch, the last one last. ⌘Z undoes them one at a time.
    undo_stack: Vec<Done>,
}

impl EventEmitter<MailEvent> for Mail {}

struct MailGlobal(Entity<Mail>);

impl Global for MailGlobal {}

/// How often what's been in the Trash its days (`store::TRASH_DAYS`) is deleted for good, after
/// once as the app starts.
const PURGE_EVERY: Duration = Duration::from_secs(60 * 60);

pub fn init(cx: &mut App) {
    let mail = cx.new(|_| Mail::default());
    cx.set_global(MailGlobal(mail.clone()));
    let mail = mail.downgrade();
    cx.spawn(async move |cx| {
        loop {
            if mail.update(cx, |mail, cx| mail.purge_trash(cx)).is_err() {
                return;
            }
            cx.background_executor().timer(PURGE_EVERY).await;
        }
    })
    .detach();
}

pub fn mail(cx: &App) -> Entity<Mail> {
    cx.global::<MailGlobal>().0.clone()
}

/// Tells every window that a draft changed.
pub fn draft_changed(cx: &mut App) {
    // A draft is saved as its view goes, which may be as the app quits.
    if let Some(MailGlobal(mail)) = cx.try_global::<MailGlobal>() {
        mail.clone()
            .update(cx, |_, cx| cx.emit(MailEvent::DraftChanged));
    }
}

/// Tells every window that writing stopped with draft `id` kept, its sheet at `from`.
pub fn draft_kept(id: EmailId, from: Option<crate::flight::Origin>, cx: &mut App) {
    // As the app quits, maybe.
    if let Some(MailGlobal(mail)) = cx.try_global::<MailGlobal>() {
        mail.clone()
            .update(cx, |_, cx| cx.emit(MailEvent::DraftKept { id, from }));
    }
}

/// What an action asks before it's done: whether a sender's mail goes to News from now on, an
/// approved sender's message to spam, an approved sender blocked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    News,
    Spam,
    Block,
}

impl Ask {
    /// The action it asks about.
    pub fn action(self) -> MailAction {
        match self {
            Ask::News => MailAction::News,
            Ask::Spam => MailAction::Spam,
            Ask::Block => MailAction::Block,
        }
    }

    /// What's logged as it's asked (`asked about …`) or cancelled (`cancelled …`).
    pub fn what(self, id: EmailId, sender: &Address) -> String {
        match self {
            Ask::News => format!("moving sender {} to news", sender.email),
            Ask::Spam => format!("moving email {id} to spam"),
            Ask::Block => format!("blocking sender {}", sender.email),
        }
    }
}

/// What `action` on message `id` asks first, and about whom: moving the sender's mail to News
/// (from now on), and moving an approved sender's message to spam or blocking them (they were let
/// in). `None` if it just does it (or does nothing): a new sender's spam, what's in Spam, News or
/// Blocked already, your own mail.
pub fn asks_first(store: &Store, action: MailAction, id: EmailId) -> Option<(Ask, Address)> {
    let email = store.email(id).ok().flatten()?;
    if email.is_outgoing() {
        return None;
    }
    let sender = store.sender(&email.from.email).ok().flatten()?;
    let ask = match action {
        MailAction::News => (!sender.news).then_some(Ask::News),
        MailAction::Spam => {
            (email.mailbox != Mailbox::Junk && sender.approved).then_some(Ask::Spam)
        }
        MailAction::Block => (!sender.blocked && sender.approved).then_some(Ask::Block),
        _ => None,
    };
    ask.map(|ask| (ask, email.from))
}

/// Puts the address of message `id`'s sender on the clipboard. Returns it.
pub fn copy_sender_address(id: EmailId, cx: &mut App) -> Option<String> {
    let address = cx.global::<Store>().email(id).ok().flatten()?.from.email;
    cx.write_to_clipboard(ClipboardItem::new_string(address.clone()));
    debug_log(format_args!("copied sender address {address}"));
    Some(address)
}

impl Mail {
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Does `action` to a message. Returns what was done, or `None` if there was nothing to
    /// do (archiving what's archived, approving an approved sender, archiving a draft): that's
    /// logged (`refused CODE of email N`), and the message shakes (`shake::start`).
    pub fn perform(
        &mut self,
        action: MailAction,
        email_id: EmailId,
        cx: &mut Context<Self>,
    ) -> Result<Option<Done>> {
        let done = apply(cx.global::<Store>(), action, email_id)?;
        match &done {
            Some(done) => {
                self.undo_stack.push(done.clone());
                cx.emit(MailEvent::Changed);
            }
            None => {
                debug_log(format_args!(
                    "refused {} of email {email_id}",
                    action.code()
                ));
                shake::start(email_id, cx);
            }
        }
        Ok(done)
    }

    /// ⌘Z: puts back what the last action changed. Returns it.
    pub fn undo(&mut self, cx: &mut Context<Self>) -> Result<Option<Done>> {
        let Some(done) = self.undo_stack.pop() else {
            return Ok(None);
        };
        if let Err(error) = revert(cx.global::<Store>(), &done) {
            self.undo_stack.push(done);
            return Err(error);
        }
        debug_log(format_args!(
            "undid {} of email {}",
            done.label, done.email_id
        ));
        cx.emit(MailEvent::Changed);
        Ok(Some(done))
    }

    /// Empties the Trash: everything in it deleted for good, after asking (`confirm.rs`).
    /// Returns how many messages went.
    pub fn empty_trash(&mut self, cx: &mut Context<Self>) -> Result<usize> {
        let destroyed = self.destroy_trash(None, cx)?;
        debug_log(format_args!("emptied the trash: {destroyed} emails"));
        Ok(destroyed)
    }

    /// Deletes for good what's been in the Trash `TRASH_DAYS` (`store::TRASH_DAYS`).
    fn purge_trash(&mut self, cx: &mut Context<Self>) {
        let before = Utc::now() - chrono::Duration::days(TRASH_DAYS);
        match self
            .destroy_trash(Some(before), cx)
            .log_err("clear the trash")
        {
            None | Some(0) => {}
            Some(destroyed) => debug_log(format_args!(
                "deleted {destroyed} emails after {TRASH_DAYS} days in the trash"
            )),
        }
    }

    /// Deletes messages in the Trash for good (`Store::destroy_trash`), and what was done to
    /// them for ⌘Z with them: there's nothing to put back.
    fn destroy_trash(
        &mut self,
        before: Option<DateTime<Utc>>,
        cx: &mut Context<Self>,
    ) -> Result<usize> {
        let destroyed = cx.global::<Store>().destroy_trash(before)?;
        if destroyed.is_empty() {
            return Ok(0);
        }
        self.undo_stack
            .retain(|done| !destroyed.contains(&done.email_id));
        cx.emit(MailEvent::Changed);
        Ok(destroyed.len())
    }

    /// A message open for a while (`email_view::MARK_READ_AFTER`) is marked read. That isn't an
    /// action to undo.
    pub fn mark_seen(&mut self, email_id: EmailId, cx: &mut Context<Self>) {
        let store = cx.global::<Store>();
        let state = store.email_state(email_id);
        let Some(Some(state)) = state.log_err(format_args!("read message {email_id}")) else {
            return;
        };
        if state.seen {
            return;
        }
        let seen = EmailState {
            seen: true,
            ..state
        };
        let result = store.set_email_state(email_id, seen);
        if result
            .log_err(format_args!("mark message {email_id} read"))
            .is_some()
        {
            cx.emit(MailEvent::Changed);
        }
    }
}

/// Does `action` to a message, all of it or nothing. Returns what was done, or `None` if there
/// was nothing to do (archiving what's archived, approving an approved sender, archiving a
/// draft).
pub fn apply(store: &Store, action: MailAction, email_id: EmailId) -> Result<Option<Done>> {
    store.in_transaction(|store| change(store, action, email_id))
}

fn change(store: &Store, action: MailAction, email_id: EmailId) -> Result<Option<Done>> {
    let email = store.email(email_id)?.context("the message is gone")?;
    match action {
        MailAction::Archive => file_thread(store, &email, Mailbox::Archive, "Archived"),
        MailAction::GetBackTo => file_thread(store, &email, Mailbox::Later, "Moved to Get back to"),
        MailAction::SortThrough => sort_through(store, &email),
        MailAction::ToggleRead => toggle_read(store, &email).map(Some),
        MailAction::Spam => spam(store, &email),
        MailAction::ApproveSender => approve_sender(store, &email),
        MailAction::News => news(store, &email),
        MailAction::Block => block(store, &email),
        MailAction::Delete => delete(store, &email),
    }
}

/// Where a message is and whether it's read: what an undo of a change to it puts back.
fn state_of(email: &Email) -> EmailState {
    EmailState {
        mailbox: email.mailbox,
        also_in: email.also_in,
        seen: email.seen,
    }
}

/// The message moved to `mailbox`, read or not as it was: there alone (out of News too, if it
/// was in Get back to from there).
fn moved_to(email: &Email, mailbox: Mailbox) -> EmailState {
    EmailState {
        mailbox,
        also_in: None,
        seen: email.seen,
    }
}

impl From<(EmailId, EmailState)> for Revert {
    fn from((id, state): (EmailId, EmailState)) -> Self {
        Revert::Email { id, state }
    }
}

impl Done {
    /// One message changed, `label` saying how; an undo puts it back as it was (`email`).
    fn one(email: &Email, label: impl Into<Cow<'static, str>>, to: Option<Mailbox>) -> Self {
        Done {
            email_id: email.id,
            label: label.into(),
            to,
            stayed: false,
            revert: vec![(email.id, state_of(email)).into()],
        }
    }
}

/// Its sender, to approve, block or send to the news: none for my own mail (sent, or a draft,
/// in the trash too), nor for mail without an address.
fn sender_of(store: &Store, email: &Email) -> Result<Option<Sender>> {
    if email.is_outgoing() {
        return Ok(None);
    }
    store.sender(&email.from.email)
}

/// The thread to the inbox (`file_thread`); in News, the sender's mail too, from now on (out of
/// the news, their mail there back in the inbox). Mine in the Trash: back where it was.
fn sort_through(store: &Store, email: &Email) -> Result<Option<Done>> {
    if email.mailbox == Mailbox::Trash
        && let Some(from) = email.trashed_from.filter(|from| from.is_outgoing())
    {
        store.set_email_state(email.id, moved_to(email, from))?;
        debug_log(format_args!(
            "restored email {} to {}",
            email.id,
            from.code()
        ));
        let label = format!("Put back in {}", from.name());
        return Ok(Some(Done::one(email, label, Some(from))));
    }
    let in_news = email.mailbox == Mailbox::News || email.also_in == Some(Mailbox::News);
    let Some(sender) = sender_of(store, email)?.filter(|sender| in_news && sender.news) else {
        return file_thread(store, email, Mailbox::Inbox, "Moved to Sort through");
    };
    let address = &sender.address;
    let mut revert = vec![sender_revert(&sender)];
    let refiled = store.set_sender_news(address, false)?;
    revert.extend(refiled.into_iter().map(Revert::from));
    debug_log(format_args!("moved sender {address} to inbox"));
    // The rest of the thread (and what of it Get back to kept in News too).
    if let Some(filed) = file_thread(store, email, Mailbox::Inbox, "")? {
        revert.extend(filed.revert);
    }
    Ok(Some(Done {
        email_id: email.id,
        label: format!("{address} goes to the Inbox now").into(),
        to: Some(Mailbox::Inbox),
        stayed: false,
        revert,
    }))
}

fn toggle_read(store: &Store, email: &Email) -> Result<Done> {
    let seen = !email.seen;
    store.set_email_state(
        email.id,
        EmailState {
            seen,
            ..state_of(email)
        },
    )?;
    let word = if seen { "read" } else { "unread" };
    debug_log(format_args!("marked email {} {word}", email.id));
    Ok(Done::one(email, format!("Marked as {word}"), None))
}

/// To Spam (from the Trash too). Not what's there already, nor my own mail.
fn spam(store: &Store, email: &Email) -> Result<Option<Done>> {
    if email.mailbox == Mailbox::Junk || email.is_outgoing() {
        return Ok(None);
    }
    store.set_email_state(email.id, moved_to(email, Mailbox::Junk))?;
    debug_log(format_args!("moved email {} to spam", email.id));
    Ok(Some(Done::one(email, "Moved to Spam", Some(Mailbox::Junk))))
}

fn approve_sender(store: &Store, email: &Email) -> Result<Option<Done>> {
    let Some(sender) = sender_of(store, email)?.filter(|sender| !sender.approved) else {
        return Ok(None);
    };
    let address = &sender.address;
    let mut revert = vec![sender_revert(&sender)];
    // Blocked, they're let in: their mail goes back to the inbox.
    let unblocked = unblock(store, &sender, &mut revert)?;
    store.set_sender_approved(address, true)?;
    debug_log(format_args!("approved sender {address}"));
    Ok(Some(Done {
        email_id: email.id,
        label: format!("Approved {address}").into(),
        to: (unblocked && email.mailbox == Mailbox::Blocked).then_some(Mailbox::Inbox),
        stayed: false,
        revert,
    }))
}

/// The sender's mail to News, from now on (approving them): what of it is in the inbox (or
/// Blocked) now too. In the news already, with none of it in the inbox, nothing.
fn news(store: &Store, email: &Email) -> Result<Option<Done>> {
    let Some(sender) = sender_of(store, email)? else {
        return Ok(None);
    };
    let address = &sender.address;
    let mut revert = vec![sender_revert(&sender)];
    // Blocked, their mail goes to the inbox first, and on to News with the rest.
    unblock(store, &sender, &mut revert)?;
    let refiled = store.set_sender_news(address, true)?;
    if sender.news && refiled.is_empty() {
        return Ok(None);
    }
    store.set_sender_approved(address, true)?;
    let moved = refiled.iter().any(|(id, _)| *id == email.id);
    revert.extend(refiled.into_iter().map(Revert::from));
    debug_log(format_args!("moved sender {address} to news"));
    Ok(Some(Done {
        email_id: email.id,
        label: format!("{address} goes to News now").into(),
        to: moved.then_some(Mailbox::News),
        stayed: false,
        revert,
    }))
}

/// Blocks the sender, their mail to Blocked, now and from now on. Blocked already, with none of
/// their mail in the inbox or News, nothing.
fn block(store: &Store, email: &Email) -> Result<Option<Done>> {
    let Some(sender) = sender_of(store, email)? else {
        return Ok(None);
    };
    let address = &sender.address;
    let refiled = store.set_sender_blocked(address, true)?;
    if sender.blocked && refiled.is_empty() {
        return Ok(None);
    }
    let moved = refiled.iter().any(|(id, _)| *id == email.id);
    let mut revert = vec![sender_revert(&sender)];
    revert.extend(refiled.into_iter().map(Revert::from));
    debug_log(format_args!("blocked sender {address}"));
    Ok(Some(Done {
        email_id: email.id,
        label: format!("Blocked {address}").into(),
        to: moved.then_some(Mailbox::Blocked),
        stayed: false,
        revert,
    }))
}

/// To the Trash. Not what's there already.
fn delete(store: &Store, email: &Email) -> Result<Option<Done>> {
    if email.mailbox == Mailbox::Trash {
        return Ok(None);
    }
    debug_log(format_args!("moved email {} to trash", email.id));
    store.set_email_state(email.id, moved_to(email, Mailbox::Trash))?;
    Ok(Some(Done::one(
        email,
        "Moved to Trash",
        Some(Mailbox::Trash),
    )))
}

/// Moves the thread of `email` to `to`, from any of its messages (mine stay in Sent): its mail in
/// the inbox's drawers (the inbox, Get back to, the archive) and News, and the message itself
/// from Spam or Blocked; from the Trash, the message alone (not mine: `sort_through` puts that
/// back). Archiving reads it;
/// anything else leaves it as it was. What goes to Get back to from News stays in News too
/// (`also_in`); anywhere else, it's there alone. `None` with nothing to move: a draft, or a thread
/// that's there already.
fn file_thread(
    store: &Store,
    email: &Email,
    to: Mailbox,
    label: &'static str,
) -> Result<Option<Done>> {
    // A draft (a reply's is in the thread it answers) isn't.
    if email.mailbox == Mailbox::Drafts {
        return Ok(None);
    }
    let email_id = email.id;
    let thread = store.thread(email_id)?;
    // What's in the Trash was deleted alone, and leaves it alone.
    let alone = email.mailbox == Mailbox::Trash;
    let moving: Vec<_> = thread
        .iter()
        .filter(|other| other.mailbox != to && (!alone || other.id == email_id))
        .filter(|other| match other.mailbox {
            Mailbox::Inbox | Mailbox::Later | Mailbox::Archive | Mailbox::News => true,
            Mailbox::Junk | Mailbox::Blocked | Mailbox::Trash => {
                other.id == email_id && !other.is_outgoing()
            }
            _ => false,
        })
        .collect();
    // What it's about, for undo to show again: this message if it moved, or else the newest
    // that did.
    let Some(shown) = moving
        .iter()
        .find(|other| other.id == email_id)
        .or(moving.last())
        .map(|other| other.id)
    else {
        return Ok(None);
    };
    let mut revert = Vec::new();
    let mut stayed = false;
    for other in moving {
        let before = EmailState {
            mailbox: other.mailbox,
            also_in: other.also_in,
            seen: other.seen,
        };
        let also_in =
            (to == Mailbox::Later && other.mailbox == Mailbox::News).then_some(other.mailbox);
        let seen = to == Mailbox::Archive || other.seen;
        let after = EmailState {
            mailbox: to,
            also_in,
            seen,
        };
        store.set_email_state(other.id, after)?;
        match (to, other.mailbox) {
            (Mailbox::Archive, _) => debug_log(format_args!("archived email {}", other.id)),
            (_, Mailbox::Trash) => {
                debug_log(format_args!("restored email {} to {}", other.id, to.code()))
            }
            _ => match also_in {
                Some(also) => debug_log(format_args!(
                    "moved email {} to {}, still in {}",
                    other.id,
                    to.code(),
                    also.code()
                )),
                None => debug_log(format_args!("moved email {} to {}", other.id, to.code())),
            },
        }
        stayed |= other.id == shown && also_in.is_some();
        revert.push((other.id, before).into());
    }
    Ok(Some(Done {
        email_id: shown,
        label: label.into(),
        to: Some(to),
        stayed,
        revert,
    }))
}

/// Puts back what an action changed, all of it or nothing.
pub fn revert(store: &Store, done: &Done) -> Result<()> {
    store.in_transaction(|store| {
        // In reverse, so the messages a sender change moved go back after the sender.
        for revert in done.revert.iter().rev() {
            match revert {
                // One of a thread's deleted for good since (from the Trash): the rest go back.
                Revert::Email { id, .. } if store.email_state(*id)?.is_none() => {}
                Revert::Email { id, state } => store.set_email_state(*id, *state)?,
                Revert::Sender {
                    address,
                    approved,
                    news,
                    blocked,
                } => store.set_sender_flags(address, *approved, *news, *blocked)?,
            }
        }
        Ok(())
    })
}

fn sender_revert(sender: &Sender) -> Revert {
    Revert::Sender {
        address: sender.address.clone(),
        approved: sender.approved,
        news: sender.news,
        blocked: sender.blocked,
    }
}

/// Unblocks a blocked sender, their mail back in the inbox, noting what moved in `revert`.
/// Returns whether they were blocked.
fn unblock(store: &Store, sender: &Sender, revert: &mut Vec<Revert>) -> Result<bool> {
    if !sender.blocked {
        return Ok(false);
    }
    let moved = store.set_sender_blocked(&sender.address, false)?;
    revert.extend(moved.into_iter().map(Revert::from));
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;
    use crate::store::EmailSummary;

    fn store() -> Store {
        let store = Store::open_in_memory().unwrap();
        sample::seed(&store).unwrap();
        store
    }

    fn first(store: &Store, mailbox: Mailbox, pick: impl Fn(&EmailSummary) -> bool) -> EmailId {
        store
            .emails(mailbox, 100)
            .unwrap()
            .into_iter()
            .find(|email| pick(email))
            .unwrap()
            .id
    }

    fn state(store: &Store, id: EmailId) -> EmailState {
        store.email_state(id).unwrap().unwrap()
    }

    #[test]
    fn spam_and_blocking_ask_first_about_an_approved_sender_news_about_anyone() {
        let store = store();
        let approved = first(&store, Mailbox::Inbox, |email| {
            email.subject == "Contract for the redesign"
        });
        let new = first(&store, Mailbox::Inbox, |email| {
            email.subject == "Partnership opportunity"
        });
        let asks = |action, id| asks_first(&store, action, id).map(|(ask, _)| ask);
        assert_eq!(asks(MailAction::Spam, approved), Some(Ask::Spam));
        assert_eq!(asks(MailAction::Block, approved), Some(Ask::Block));
        assert_eq!(asks(MailAction::News, approved), Some(Ask::News));
        // A new sender's: straight to spam or Blocked; News asks all the same.
        assert_eq!(asks(MailAction::Spam, new), None);
        assert_eq!(asks(MailAction::Block, new), None);
        assert_eq!(asks(MailAction::News, new), Some(Ask::News));
        // The rest never ask.
        for action in [
            MailAction::Archive,
            MailAction::GetBackTo,
            MailAction::SortThrough,
            MailAction::Delete,
            MailAction::ApproveSender,
        ] {
            assert_eq!(asks(action, approved), None, "{action:?}");
        }
        // In Spam already: no question (it does nothing there).
        apply(&store, MailAction::Spam, approved).unwrap();
        assert_eq!(asks(MailAction::Spam, approved), None);
        // Mine: nothing to ask, nobody to block.
        let mine = first(&store, Mailbox::Sent, |_| true);
        assert_eq!(asks(MailAction::Block, mine), None);
        let (ask, sender) = asks_first(&store, MailAction::Block, approved).unwrap();
        assert_eq!(
            ask.what(approved, &sender),
            format!("blocking sender {}", sender.email)
        );
    }

    #[test]
    fn archive_and_undo() {
        let store = store();
        let id = first(&store, Mailbox::Inbox, |email| !email.seen);
        let done = apply(&store, MailAction::Archive, id).unwrap().unwrap();
        assert!(done.moved());
        let archived = EmailState {
            mailbox: Mailbox::Archive,
            also_in: None,
            seen: true,
        };
        assert_eq!(state(&store, id), archived);
        revert(&store, &done).unwrap();
        let unread_in_inbox = EmailState {
            mailbox: Mailbox::Inbox,
            also_in: None,
            seen: false,
        };
        assert_eq!(state(&store, id), unread_in_inbox);
        // In the archive, archiving does nothing (it doesn't go back to the inbox): s takes it
        // out.
        apply(&store, MailAction::Archive, id).unwrap().unwrap();
        assert!(apply(&store, MailAction::Archive, id).unwrap().is_none());
        assert_eq!(state(&store, id), archived);
        apply(&store, MailAction::SortThrough, id).unwrap().unwrap();
        assert_eq!(state(&store, id).mailbox, Mailbox::Inbox);
    }

    #[test]
    fn a_thread_is_archived_whole_from_any_of_its_messages() {
        let store = store();
        let contract = first(&store, Mailbox::Inbox, |email| {
            email.subject == "Contract for the redesign"
        });
        let thread = store.thread(contract).unwrap();
        let states = |store: &Store| -> Vec<EmailState> {
            thread.iter().map(|email| state(store, email.id)).collect()
        };
        let before = states(&store);
        let mine = thread
            .iter()
            .find(|email| email.mailbox == Mailbox::Sent)
            .unwrap()
            .id;
        let done = apply(&store, MailAction::Archive, mine).unwrap().unwrap();
        assert_eq!(done.to, Some(Mailbox::Archive));
        // Undo shows the contract again: mine didn't move.
        assert_eq!(done.email_id, contract);
        assert_eq!(
            state(&store, contract),
            EmailState {
                mailbox: Mailbox::Archive,
                also_in: None,
                seen: true,
            }
        );
        assert_eq!(state(&store, mine).mailbox, Mailbox::Sent);
        // All of it archived: again, from any of its messages, it does nothing.
        for id in [contract, mine] {
            assert!(apply(&store, MailAction::Archive, id).unwrap().is_none());
        }
        assert_eq!(state(&store, contract).mailbox, Mailbox::Archive);
        revert(&store, &done).unwrap();
        assert_eq!(states(&store), before);
    }

    #[test]
    fn e_and_i_move_a_thread_whole_to_get_back_to_and_back_to_sort_through() {
        let store = store();
        let contract = first(&store, Mailbox::Inbox, |email| {
            email.subject == "Contract for the redesign"
        });
        let thread = store.thread(contract).unwrap();
        let in_thread = |mailbox: Mailbox| {
            thread
                .iter()
                .find(|email| email.mailbox == mailbox)
                .unwrap()
                .id
        };
        let (proposal, mine) = (in_thread(Mailbox::Archive), in_thread(Mailbox::Sent));
        let states = |store: &Store| -> Vec<EmailState> {
            thread.iter().map(|email| state(store, email.id)).collect()
        };
        let before = states(&store);
        let later = apply(&store, MailAction::GetBackTo, contract)
            .unwrap()
            .unwrap();
        assert_eq!(later.to, Some(Mailbox::Later));
        assert_eq!(later.label, "Moved to Get back to");
        assert_eq!(later.email_id, contract);
        // The contract, unread as it was, and the proposal from the archive; mine stays in Sent.
        let unread_later = EmailState {
            mailbox: Mailbox::Later,
            also_in: None,
            seen: false,
        };
        assert_eq!(state(&store, contract), unread_later);
        assert_eq!(state(&store, proposal).mailbox, Mailbox::Later);
        assert_eq!(state(&store, mine).mailbox, Mailbox::Sent);
        assert_eq!(
            store.pending_changes(contract).unwrap().last().unwrap(),
            "mailbox=later"
        );
        // All of it there: nothing more to move.
        assert!(
            apply(&store, MailAction::GetBackTo, contract)
                .unwrap()
                .is_none()
        );
        // Archiving takes it from there.
        let archived = apply(&store, MailAction::Archive, proposal)
            .unwrap()
            .unwrap();
        assert_eq!(state(&store, contract).mailbox, Mailbox::Archive);
        assert_eq!(state(&store, proposal).mailbox, Mailbox::Archive);
        revert(&store, &archived).unwrap();
        // I puts it back in the inbox, to sort through, from any of its messages.
        let sorted = apply(&store, MailAction::SortThrough, mine)
            .unwrap()
            .unwrap();
        assert_eq!(sorted.to, Some(Mailbox::Inbox));
        assert_eq!(sorted.label, "Moved to Sort through");
        assert_eq!(state(&store, contract).mailbox, Mailbox::Inbox);
        assert!(!state(&store, contract).seen);
        assert_eq!(state(&store, proposal).mailbox, Mailbox::Inbox);
        assert_eq!(state(&store, mine).mailbox, Mailbox::Sent);
        revert(&store, &sorted).unwrap();
        revert(&store, &later).unwrap();
        assert_eq!(states(&store), before);
        // From the archive, I takes the thread to the inbox too.
        let unarchived = apply(&store, MailAction::SortThrough, proposal)
            .unwrap()
            .unwrap();
        assert_eq!(state(&store, proposal).mailbox, Mailbox::Inbox);
        revert(&store, &unarchived).unwrap();
        // A draft isn't moved.
        let draft = first(&store, Mailbox::Drafts, |_| true);
        assert!(
            apply(&store, MailAction::GetBackTo, draft)
                .unwrap()
                .is_none()
        );
        // What's in the Trash goes where it's sent, out of it: just itself.
        let trashed = first(&store, Mailbox::Trash, |email| !email.is_outgoing());
        for (action, to) in [
            (MailAction::SortThrough, Mailbox::Inbox),
            (MailAction::GetBackTo, Mailbox::Later),
            (MailAction::Archive, Mailbox::Archive),
        ] {
            let done = apply(&store, action, trashed).unwrap().unwrap();
            assert_eq!((done.email_id, done.to), (trashed, Some(to)), "{action:?}");
            assert_eq!(state(&store, trashed).mailbox, to, "{action:?}");
            revert(&store, &done).unwrap();
            assert_eq!(state(&store, trashed).mailbox, Mailbox::Trash, "{action:?}");
        }
    }

    #[test]
    fn news_put_in_get_back_to_stays_in_news_until_it_goes_elsewhere() {
        let store = store();
        let id = first(&store, Mailbox::News, |_| true);
        let listed = |mailbox| {
            store
                .emails(mailbox, 100)
                .unwrap()
                .iter()
                .any(|email| email.id == id)
        };
        let news_before = store.emails(Mailbox::News, 100).unwrap().len();
        let before = state(&store, id);
        let later = apply(&store, MailAction::GetBackTo, id).unwrap().unwrap();
        // It flies to Get back to, but it's still where it was: no list drops it.
        assert_eq!(later.to, Some(Mailbox::Later));
        assert!(later.stayed && !later.moved());
        assert_eq!(
            state(&store, id),
            EmailState {
                mailbox: Mailbox::Later,
                also_in: Some(Mailbox::News),
                seen: before.seen,
            }
        );
        assert!(listed(Mailbox::Later) && listed(Mailbox::News));
        assert_eq!(store.emails(Mailbox::News, 100).unwrap().len(), news_before);
        assert_eq!(
            store.pending_changes(id).unwrap(),
            ["mailbox=later", "also=news"]
        );
        // There already: nothing to do.
        assert!(apply(&store, MailAction::GetBackTo, id).unwrap().is_none());
        // Anywhere else it goes, it leaves News too; undone, it's in both again.
        for action in [
            MailAction::Archive,
            MailAction::SortThrough,
            MailAction::Spam,
            MailAction::Delete,
        ] {
            let done = apply(&store, action, id).unwrap().unwrap();
            assert!(done.moved() && !done.stayed, "{action:?}");
            assert_eq!(state(&store, id).also_in, None, "{action:?}");
            assert!(
                !listed(Mailbox::News) && !listed(Mailbox::Later),
                "{action:?}"
            );
            revert(&store, &done).unwrap();
            assert_eq!(state(&store, id).also_in, Some(Mailbox::News), "{action:?}");
            assert!(listed(Mailbox::News), "{action:?}");
        }
        // Read or not, it's in both.
        let read = apply(&store, MailAction::ToggleRead, id).unwrap().unwrap();
        assert_eq!(state(&store, id).also_in, Some(Mailbox::News));
        revert(&store, &read).unwrap();
        revert(&store, &later).unwrap();
        assert_eq!(state(&store, id), before);
        assert!(!listed(Mailbox::Later));
        // From the inbox, Get back to is the only place it is.
        let inbox = first(&store, Mailbox::Inbox, |_| true);
        let moved = apply(&store, MailAction::GetBackTo, inbox)
            .unwrap()
            .unwrap();
        assert!(moved.moved() && !moved.stayed);
        assert_eq!(state(&store, inbox).also_in, None);
    }

    #[test]
    fn a_sender_out_of_the_news_or_blocked_takes_what_get_back_to_kept_out_of_news() {
        let store = store();
        let id = first(&store, Mailbox::News, |_| true);
        let address = store.email(id).unwrap().unwrap().from.email;
        let none_in_news = |store: &Store| {
            store
                .emails(Mailbox::News, 100)
                .unwrap()
                .iter()
                .all(|email| email.from.email != address)
        };
        let in_news = |store: &Store| store.sender(&address).unwrap().unwrap().news;
        apply(&store, MailAction::GetBackTo, id).unwrap().unwrap();
        // Blocked, it stays in Get back to, only there.
        let blocked = apply(&store, MailAction::Block, id).unwrap().unwrap();
        let now = state(&store, id);
        assert_eq!((now.mailbox, now.also_in), (Mailbox::Later, None));
        assert!(none_in_news(&store) && !in_news(&store));
        revert(&store, &blocked).unwrap();
        assert_eq!(state(&store, id).also_in, Some(Mailbox::News));
        // s takes the sender out of the news: it leaves News and Get back to for the inbox.
        let sorted = apply(&store, MailAction::SortThrough, id).unwrap().unwrap();
        assert_eq!(sorted.label, format!("{address} goes to the Inbox now"));
        assert!(sorted.moved());
        let now = state(&store, id);
        assert_eq!((now.mailbox, now.also_in), (Mailbox::Inbox, None));
        assert!(none_in_news(&store) && !in_news(&store));
        revert(&store, &sorted).unwrap();
        let now = state(&store, id);
        assert_eq!(
            (now.mailbox, now.also_in),
            (Mailbox::Later, Some(Mailbox::News))
        );
        assert!(in_news(&store));
    }

    #[test]
    fn spam_and_out_of_it() {
        let store = store();
        let id = first(&store, Mailbox::Junk, |_| true);
        // In Spam, x does nothing; s takes it out, to the inbox.
        assert!(apply(&store, MailAction::Spam, id).unwrap().is_none());
        assert_eq!(state(&store, id).mailbox, Mailbox::Junk);
        let out = apply(&store, MailAction::SortThrough, id).unwrap().unwrap();
        assert_eq!(out.to, Some(Mailbox::Inbox));
        assert_eq!(state(&store, id).mailbox, Mailbox::Inbox);
        apply(&store, MailAction::Spam, id).unwrap().unwrap();
        assert_eq!(state(&store, id).mailbox, Mailbox::Junk);
        // From the Trash too, but not mine.
        let trashed = first(&store, Mailbox::Trash, |email| !email.is_outgoing());
        apply(&store, MailAction::Spam, trashed).unwrap().unwrap();
        assert_eq!(state(&store, trashed).mailbox, Mailbox::Junk);
        let draft = first(&store, Mailbox::Drafts, |_| true);
        let discarded = first(&store, Mailbox::Trash, |email| email.is_outgoing());
        for mine in [draft, discarded] {
            assert!(apply(&store, MailAction::Spam, mine).unwrap().is_none());
        }
    }

    #[test]
    fn news_moves_a_senders_mail_and_undo_moves_it_back() {
        let store = store();
        let id = first(&store, Mailbox::Inbox, |email| {
            email.from.email == "maria@acme-design.com"
        });
        let inbox_before = store.count(Mailbox::Inbox).unwrap();
        let done = apply(&store, MailAction::News, id).unwrap().unwrap();
        assert_eq!(store.count(Mailbox::Inbox).unwrap(), inbox_before - 2);
        assert_eq!(state(&store, id).mailbox, Mailbox::News);

        revert(&store, &done).unwrap();
        assert_eq!(state(&store, id).mailbox, Mailbox::Inbox);
        assert_eq!(store.count(Mailbox::Inbox).unwrap(), inbox_before);
        let sender = store.sender("maria@acme-design.com").unwrap().unwrap();
        assert!(!sender.news);
    }

    #[test]
    fn approving_a_new_sender_once_and_undoing_it() {
        let store = store();
        let id = first(&store, Mailbox::Inbox, |email| !email.sender_approved);
        let done = apply(&store, MailAction::ApproveSender, id)
            .unwrap()
            .unwrap();
        assert!(store.summary(id).unwrap().unwrap().sender_approved);
        assert!(
            apply(&store, MailAction::ApproveSender, id)
                .unwrap()
                .is_none()
        );
        revert(&store, &done).unwrap();
        assert!(!store.summary(id).unwrap().unwrap().sender_approved);
    }

    #[test]
    fn moving_a_sender_to_news_asks_first_and_s_takes_them_out() {
        let store = Store::open_in_memory().unwrap();
        sample::seed(&store).unwrap();
        let id = |subject: &str| {
            store
                .search(subject, 10)
                .unwrap()
                .into_iter()
                .find(|email| email.subject == subject)
                .unwrap()
                .id
        };
        let q4 = id("Q4 numbers");
        let news = |id| asks_first(&store, MailAction::News, id);
        let (ask, sarah) = news(q4).unwrap();
        assert_eq!(
            (ask, sarah.email.as_str()),
            (Ask::News, "sarah@millerlabs.io")
        );
        apply(&store, MailAction::News, q4).unwrap().unwrap();
        // In News now: ⇧N doesn't ask, and does nothing; s takes her out, without asking.
        assert!(news(q4).is_none());
        assert!(apply(&store, MailAction::News, q4).unwrap().is_none());
        assert!(asks_first(&store, MailAction::SortThrough, q4).is_none());
        let out = apply(&store, MailAction::SortThrough, q4).unwrap().unwrap();
        assert_eq!(out.to, Some(Mailbox::Inbox));
        assert_eq!(store.email(q4).unwrap().unwrap().mailbox, Mailbox::Inbox);
        assert!(!store.sender("sarah@millerlabs.io").unwrap().unwrap().news);
        // Back in News, and one of hers archived, then put in the inbox again (s from the
        // archive moves the message alone, she's still in the news): ⇧N moves it to News, without
        // asking.
        revert(&store, &out).unwrap();
        apply(&store, MailAction::Archive, q4).unwrap().unwrap();
        apply(&store, MailAction::SortThrough, q4).unwrap().unwrap();
        assert!(store.sender("sarah@millerlabs.io").unwrap().unwrap().news);
        assert!(news(q4).is_none());
        let again = apply(&store, MailAction::News, q4).unwrap().unwrap();
        assert_eq!(again.to, Some(Mailbox::News));
        // Your own mail has no sender to move; nor has a message that's gone.
        let sent = store.emails(Mailbox::Sent, 1).unwrap()[0].id;
        assert!(news(sent).is_none());
        assert!(news(EmailId(i64::MAX)).is_none());
    }

    #[test]
    fn blocking_moves_a_senders_mail_to_blocked_and_undoing_or_approving_moves_it_back() {
        let store = store();
        let id = first(&store, Mailbox::Inbox, |email| !email.sender_approved);
        let address = store.email(id).unwrap().unwrap().from.email;
        let sender = |store: &Store| store.sender(&address).unwrap().unwrap();
        let done = apply(&store, MailAction::Block, id).unwrap().unwrap();
        assert_eq!(done.to, Some(Mailbox::Blocked));
        assert_eq!(done.label, format!("Blocked {address}"));
        assert_eq!(state(&store, id).mailbox, Mailbox::Blocked);
        assert!(sender(&store).blocked);
        revert(&store, &done).unwrap();
        assert_eq!(state(&store, id).mailbox, Mailbox::Inbox);
        assert!(!sender(&store).blocked);

        // In Blocked, e does nothing: it doesn't unblock them. s moves the message to the inbox,
        // the sender still blocked; e again sends it back.
        apply(&store, MailAction::Block, id).unwrap().unwrap();
        assert!(apply(&store, MailAction::Block, id).unwrap().is_none());
        assert_eq!(state(&store, id).mailbox, Mailbox::Blocked);
        let sorted = apply(&store, MailAction::SortThrough, id).unwrap().unwrap();
        assert_eq!(state(&store, id).mailbox, Mailbox::Inbox);
        assert!(sender(&store).blocked);
        let again = apply(&store, MailAction::Block, id).unwrap().unwrap();
        assert_eq!(again.to, Some(Mailbox::Blocked));
        assert_eq!(state(&store, id).mailbox, Mailbox::Blocked);
        revert(&store, &again).unwrap();
        revert(&store, &sorted).unwrap();
        assert_eq!(state(&store, id).mailbox, Mailbox::Blocked);

        // Approving a blocked sender lets them in; undone, they're blocked again.
        let approved = apply(&store, MailAction::ApproveSender, id)
            .unwrap()
            .unwrap();
        assert_eq!(approved.to, Some(Mailbox::Inbox));
        assert_eq!(state(&store, id).mailbox, Mailbox::Inbox);
        assert!(sender(&store).approved && !sender(&store).blocked);
        revert(&store, &approved).unwrap();
        assert_eq!(state(&store, id).mailbox, Mailbox::Blocked);
        assert!(sender(&store).blocked && !sender(&store).approved);
        // So does filing them in the news: through the inbox to News.
        let news = apply(&store, MailAction::News, id).unwrap().unwrap();
        assert_eq!(news.to, Some(Mailbox::News));
        assert_eq!(state(&store, id).mailbox, Mailbox::News);
        assert!(sender(&store).news && !sender(&store).blocked);
        revert(&store, &news).unwrap();
        assert_eq!(state(&store, id).mailbox, Mailbox::Blocked);
        assert!(sender(&store).blocked && !sender(&store).news);

        // An approved sender, blocked, isn't approved any more.
        let q4 = first(&store, Mailbox::Inbox, |email| {
            email.subject == "Q4 numbers"
        });
        apply(&store, MailAction::Block, q4).unwrap().unwrap();
        let sarah = store.sender("sarah@millerlabs.io").unwrap().unwrap();
        assert!(sarah.blocked && !sarah.approved);
        assert_eq!(state(&store, q4).mailbox, Mailbox::Blocked);
    }

    #[test]
    fn your_own_mail_has_no_sender_to_approve_file_in_the_news_or_block() {
        let store = store();
        let sent = first(&store, Mailbox::Sent, |_| true);
        let draft = first(&store, Mailbox::Drafts, |_| true);
        for id in [sent, draft] {
            assert!(
                apply(&store, MailAction::ApproveSender, id)
                    .unwrap()
                    .is_none()
            );
            assert!(apply(&store, MailAction::News, id).unwrap().is_none());
            assert!(apply(&store, MailAction::Block, id).unwrap().is_none());
        }
        // Nor in the trash.
        apply(&store, MailAction::Delete, sent).unwrap().unwrap();
        assert!(apply(&store, MailAction::News, sent).unwrap().is_none());
    }

    #[test]
    fn delete_to_the_trash_and_out_of_it() {
        let store = store();
        let id = first(&store, Mailbox::Inbox, |email| !email.seen);
        let done = apply(&store, MailAction::Delete, id).unwrap().unwrap();
        assert_eq!(done.to, Some(Mailbox::Trash));
        assert_eq!(state(&store, id).mailbox, Mailbox::Trash);
        assert!(!state(&store, id).seen);
        revert(&store, &done).unwrap();
        assert_eq!(state(&store, id).mailbox, Mailbox::Inbox);
        // In the Trash, ⌫ does nothing (it doesn't put it back); s takes it to the inbox.
        apply(&store, MailAction::Delete, id).unwrap().unwrap();
        assert!(apply(&store, MailAction::Delete, id).unwrap().is_none());
        assert_eq!(state(&store, id).mailbox, Mailbox::Trash);
        let out = apply(&store, MailAction::SortThrough, id).unwrap().unwrap();
        assert_eq!(
            (out.to, out.label.as_ref()),
            (Some(Mailbox::Inbox), "Moved to Sort through")
        );
        assert_eq!(state(&store, id).mailbox, Mailbox::Inbox);
        assert!(!state(&store, id).seen);

        // A draft can't be archived or marked as spam there; s puts it back in the drafts.
        let draft = first(&store, Mailbox::Drafts, |_| true);
        apply(&store, MailAction::Delete, draft).unwrap().unwrap();
        for action in [MailAction::Archive, MailAction::GetBackTo, MailAction::Spam] {
            assert!(
                apply(&store, action, draft).unwrap().is_none(),
                "{action:?}"
            );
        }
        let back = apply(&store, MailAction::SortThrough, draft)
            .unwrap()
            .unwrap();
        assert_eq!(back.label, "Put back in Drafts");
        assert_eq!(back.to, Some(Mailbox::Drafts));
        assert_eq!(state(&store, draft).mailbox, Mailbox::Drafts);
        // As mine goes back to Sent.
        let sent = first(&store, Mailbox::Sent, |_| true);
        apply(&store, MailAction::Delete, sent).unwrap().unwrap();
        apply(&store, MailAction::SortThrough, sent)
            .unwrap()
            .unwrap();
        assert_eq!(state(&store, sent).mailbox, Mailbox::Sent);
    }

    #[test]
    fn a_move_to_where_a_message_is_already_does_nothing() {
        let store = store();
        let summary = |id| store.summary(id).unwrap().unwrap();
        let id_in = |mailbox, pick: &dyn Fn(&EmailSummary) -> bool| first(&store, mailbox, pick);
        let archived = id_in(Mailbox::Archive, &|_| true);
        let later = id_in(Mailbox::Later, &|_| true);
        let inbox = id_in(Mailbox::Inbox, &|email| {
            store.thread(email.id).unwrap().len() == 1
        });
        let junk = id_in(Mailbox::Junk, &|_| true);
        let blocked = id_in(Mailbox::Blocked, &|_| true);
        let news = id_in(Mailbox::News, &|_| true);
        let trashed = id_in(Mailbox::Trash, &|_| true);
        let approved = id_in(Mailbox::Inbox, &|email| email.sender_approved);
        let cases = [
            (MailAction::Archive, archived),
            (MailAction::GetBackTo, later),
            (MailAction::SortThrough, inbox),
            (MailAction::Spam, junk),
            (MailAction::Block, blocked),
            (MailAction::News, news),
            (MailAction::Delete, trashed),
            (MailAction::ApproveSender, approved),
        ];
        for (action, id) in cases {
            let before = (summary(id), store.pending_changes(id).unwrap());
            assert!(apply(&store, action, id).unwrap().is_none(), "{action:?}");
            let after = (summary(id), store.pending_changes(id).unwrap());
            assert_eq!(
                (after.0.mailbox, after.0.seen, &after.1),
                (before.0.mailbox, before.0.seen, &before.1),
                "{action:?}"
            );
            assert!(asks_first(&store, action, id).is_none(), "{action:?}");
        }
        assert_eq!(MailAction::Archive.code(), "archive");
    }

    #[test]
    fn read_and_unread() {
        let store = store();
        let id = first(&store, Mailbox::Inbox, |email| !email.seen);
        let done = apply(&store, MailAction::ToggleRead, id).unwrap().unwrap();
        assert_eq!(done.label, "Marked as read");
        assert!(!done.moved());
        assert!(state(&store, id).seen);
        let done = apply(&store, MailAction::ToggleRead, id).unwrap().unwrap();
        assert_eq!(done.label, "Marked as unread");
        assert!(!state(&store, id).seen);
    }
}
