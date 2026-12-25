//! What you do to mail (archive, put it in Get back to or back in the inbox, mark read, spam,
//! delete, approve a sender, send a sender to the news, block a sender), and to contacts (moved
//! from one of Contacts' drawers to another: `Actions::move_contacts`), and undoing it. A front
//! end has one `Actions` for all of its windows, and tells them what changed: a message archived
//! in its own window disappears from the main window's list.

use std::borrow::Cow;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use chrono::{DateTime, Utc};

use crate::LogErr as _;
use crate::address::Address;
use crate::store::{
    Contact, ContactEdit, ContactId, ContactStatus, DeletedDraft, Email, EmailId, HeldOut, Mailbox,
    MergePick, Moved, Purge, PutBack, Refiled, Role, Sender, Store, TRASH_DAYS, ThreadId,
    ThreadState,
};

/// What's done to a message: a move is its whole thread's (`Store::set_thread_state`), from any
/// of its messages, mine too, wherever the thread is.
///
/// A move goes one way: to where a thread is already (archiving what's archived, ⌫ in the
/// Trash), or one it can't make (a draft to the archive), does nothing (`apply` returns `None`),
/// and the window shakes the message. Out of a place is into another: `s` takes a
/// thread out of the archive, Spam, Blocked or the Trash.
///
/// Spam and Blocked are about who sent a message: a sender's going there out of someone else's
/// thread (where another sender's mail came in) is held out of it (`Store::hold_out`), and the
/// thread stays where it is; `s` puts it back (`Store::put_back`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailAction {
    /// Archives a message's thread, and marks all of it read. Not a draft. A newsletter in News's
    /// drawers goes to News's archive (`files_as_news`).
    Archive,
    /// `d`: puts a message's thread in Get back to, read or not as it was; a newsletter in News's
    /// drawers, in Read later.
    GetBackTo,
    /// `s`: puts a message's thread in the inbox, to sort through, read or not as it was; a
    /// newsletter in News's drawers, in the latest news. From the Trash, a thread with no mail
    /// that came in (mine, a draft) back where it was (in no drawer: Sent, Drafts). Held out of a
    /// thread, back in it, which comes to the inbox (but from Get back to).
    SortThrough,
    /// Marks a message read, or unread again.
    ToggleRead,
    /// `m` on a list's row (`Root` makes it so: no key of its own): with any of the thread
    /// unread, marks all of it read; read, its newest message that came in unread again.
    ToggleThreadRead,
    /// `x`: moves a message's thread to Spam (from the Trash too); someone else's, holds the
    /// sender's messages out of it into Spam. Not mine.
    Spam,
    /// Approves the sender (unblocking them, if they're blocked: what of theirs is held out in
    /// Blocked goes back in its thread). In Spam, it's not spam instead (`not_spam`): the
    /// message comes out of it, back where it was, its sender as they were (a new sender still
    /// new).
    ApproveSender,
    /// `⇧N`: files the sender's threads in News from now on (approving them), those in the inbox
    /// (or Blocked) now too.
    News,
    /// `⇧N` on a news sender's newsletter in News's drawers (no key of its own: the question asked
    /// first makes it so, `asks_first`): takes them out of the news, theirs in the latest news
    /// back to Sort through.
    OutOfNews,
    /// `e`: blocks the sender: their threads go to Blocked from now on, and those in the inbox and
    /// News already; their messages in someone else's there are held out into Blocked. (`q` lets
    /// them in again.)
    Block,
    /// `⌫`: moves a message's thread to the Trash, mine too; a draft is a thread of its own.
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
            MailAction::ToggleThreadRead => "read thread",
            MailAction::Spam => "spam",
            MailAction::ApproveSender => "approve",
            MailAction::News => "news",
            MailAction::OutOfNews => "out of news",
            MailAction::Block => "block",
            MailAction::Delete => "delete",
        }
    }
}

/// What changed, as it was before: an undo puts it back. Putting it back gives the same of how it
/// was till then (`revert_all`), for a redo, and so on.
#[derive(Clone, Debug)]
enum Revert {
    Thread {
        id: ThreadId,
        state: ThreadState,
    },
    Seen {
        id: EmailId,
        seen: bool,
    },
    Sender {
        contact: ContactId,
        approved: bool,
        news: bool,
        blocked: bool,
        spam: bool,
    },
    /// A draft deleted for good, back in Drafts.
    Draft(Arc<DeletedDraft>),
    /// A draft that's back in Drafts, deleted again.
    DeleteDraft(EmailId),
    /// Messages held out, back in the thread they were held out of.
    Rejoin {
        emails: Vec<EmailId>,
        into: ThreadId,
    },
    /// Messages put back, held out of their thread again, on the thread they were on.
    HoldOut {
        held: ThreadId,
        emails: Vec<EmailId>,
        state: ThreadState,
    },
}

/// A done action, for its undo (or, undone, its redo).
#[derive(Clone, Debug)]
pub struct Done {
    /// The message it was done to: where its envelope flies from, and back to after an undo.
    pub email_id: EmailId,
    /// Its thread, what moved.
    pub thread_id: ThreadId,
    /// "Archived", "Marked as read", …
    pub label: Cow<'static, str>,
    /// Where it went, when it isn't where it was any more (archived, spam, moved to News): a
    /// list drops it, and the animation flies it there.
    pub to: Option<Mailbox>,
    /// It went (`to`) without its thread, held out of it (`Store::hold_out`): the thread stays
    /// where it is, on the page too.
    pub held_out: bool,
    revert: Vec<Revert>,
}

impl Done {
    /// The message isn't where it was.
    pub fn moved(&self) -> bool {
        self.to.is_some()
    }
}

/// A contact moved from one of Contacts' drawers (`ContactStatus::DRAWERS`) to another, for its
/// undo: their picture flies back out of `to`.
#[derive(Clone, Debug)]
pub struct ContactMove {
    pub contact: ContactId,
    pub to: ContactStatus,
    revert: Vec<Revert>,
}

/// What one key did, for ⌘Z to undo all of it: to messages (one, or every row marked), or to
/// contacts (one, or every card marked).
#[derive(Clone, Debug)]
pub enum Undo {
    Mail(Vec<Done>),
    Contacts(Vec<ContactMove>),
}

impl Undo {
    /// It the other way: undone (`back`), or done again. What puts it back again, the same way.
    fn turn(&self, store: &Store, back: bool) -> Result<Self> {
        fn each<T>(all: &[T], back: bool, turn: impl Fn(&T) -> Result<T>) -> Result<Vec<T>> {
            // Undone, the last thing done first; done again, in the order they were.
            let mut turned = match back {
                true => all.iter().rev().map(turn).collect::<Result<Vec<_>>>()?,
                false => all.iter().map(turn).collect::<Result<Vec<_>>>()?,
            };
            if back {
                turned.reverse();
            }
            Ok(turned)
        }
        store.in_transaction(|store| {
            Ok(match self {
                Undo::Mail(group) => Undo::Mail(each(group, back, |done| revert(store, done))?),
                Undo::Contacts(moves) => Undo::Contacts(each(moves, back, |moved| {
                    let revert = revert_all(store, &moved.revert)?;
                    Ok(ContactMove {
                        revert,
                        ..moved.clone()
                    })
                })?),
            })
        })
    }

    /// Says what was undone, or redone (`word`): each message, or contact.
    fn log(&self, word: &str) {
        match self {
            Undo::Mail(group) => {
                for done in group {
                    log::info!(
                        "{word} {} of email {} in thread {}",
                        done.label,
                        done.email_id,
                        done.thread_id
                    );
                }
            }
            Undo::Contacts(moves) => {
                for moved in moves {
                    log::info!(
                        "{word} moving contact {} to drawer {}",
                        moved.contact,
                        moved.to.code()
                    );
                }
            }
        }
    }
}

/// What's been done since launch, for ⌘Z, and undone, for ⇧⌘Z: the one way a front end does
/// anything to mail that can be undone.
#[derive(Default)]
pub struct Actions {
    /// The last one last, each what one key did: to a message, or to every row marked
    /// (`perform_all`), or to contacts (`move_contacts`). ⌘Z undoes them one at a time.
    undo_stack: Vec<Undo>,
    /// What ⌘Z undid, the last one last, for ⇧⌘Z to do again: until something else is done.
    redo_stack: Vec<Undo>,
}

impl Actions {
    /// Forgets what ⌘Z would undo, and ⇧⌘Z redo: the mail it was done to is gone (another
    /// account's in its place: `account::Connecting::take_over`).
    pub fn forget_undo(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    /// Something was done that isn't an action to undo (a draft written, a contact edited): what
    /// was undone before it isn't done again over it.
    pub fn forget_redo(&mut self) {
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// What ⇧⌘Z does again: where it is now, before it goes, is the front end's to look up.
    pub fn next_redo(&self) -> Option<&Undo> {
        self.redo_stack.last()
    }

    /// Something was done: ⌘Z undoes it, and what was undone before it is forgotten.
    fn did(&mut self, done: Undo) {
        self.undo_stack.push(done);
        self.redo_stack.clear();
    }

    /// Does `action` to a message. Returns what was done, or `None` if there was nothing to
    /// do (archiving what's archived, approving an approved sender, archiving a draft): that's
    /// logged (`refused CODE of email N`).
    pub fn perform(
        &mut self,
        store: &Store,
        action: MailAction,
        email_id: EmailId,
    ) -> Result<Option<Done>> {
        let done = apply(store, action, email_id)?;
        match &done {
            Some(done) => self.did(Undo::Mail(vec![done.clone()])),
            None => log::info!("refused {} of email {email_id}", action.code()),
        }
        Ok(done)
    }

    /// Does `action` to each of the messages `ids` (the rows marked, or a count's), in one
    /// transaction, and makes it one thing for ⌘Z to undo. Returns what was done, and the
    /// messages it refused, each logged as `perform` logs it. One that another's took with it
    /// (`Outcome::Along`) is in neither.
    pub fn perform_all(
        &mut self,
        store: &Store,
        action: MailAction,
        ids: &[EmailId],
    ) -> Result<(Vec<Done>, Vec<EmailId>)> {
        let mut done = Vec::new();
        let mut refused = Vec::new();
        for (id, outcome) in apply_all(store, action, ids)? {
            match outcome {
                Outcome::Done(one) => done.push(*one),
                Outcome::Along => {}
                Outcome::Refused => refused.push(id),
            }
        }
        for id in &refused {
            log::info!("refused {} of email {id}", action.code());
        }
        if !done.is_empty() {
            self.did(Undo::Mail(done.clone()));
        }
        Ok((done, refused))
    }

    /// Moves contacts `ids` to `to`'s drawer (`move_contact`), in one transaction, one thing for
    /// ⌘Z to undo. Returns those moved, and those refused (in that drawer already, or gone), each
    /// logged: `moved contact N to drawer CODE`, `refused moving contact N to drawer CODE`.
    pub fn move_contacts(
        &mut self,
        store: &Store,
        ids: &[ContactId],
        to: ContactStatus,
    ) -> Result<(Vec<ContactMove>, Vec<ContactId>)> {
        let results = store.in_transaction(|store| {
            (ids.iter())
                .map(|&id| Ok((id, move_contact(store, id, to)?)))
                .collect::<Result<Vec<_>>>()
        })?;
        let mut moved = Vec::new();
        let mut refused = Vec::new();
        for (id, done) in results {
            match done {
                Some(done) => {
                    log::info!("moved contact {id} to drawer {}", to.code());
                    moved.push(done);
                }
                None => {
                    log::info!("refused moving contact {id} to drawer {}", to.code());
                    refused.push(id);
                }
            }
        }
        if !moved.is_empty() {
            self.did(Undo::Contacts(moved.clone()));
        }
        Ok((moved, refused))
    }

    /// ⌘Z: puts back what the last action changed (to every message, or contact, it was done
    /// to). Returns it.
    pub fn undo(&mut self, store: &Store) -> Result<Option<Undo>> {
        let Some(last) = self.undo_stack.last() else {
            return Ok(None);
        };
        let undone = last.turn(store, true)?;
        self.undo_stack.pop();
        undone.log("undid");
        self.redo_stack.push(undone.clone());
        Ok(Some(undone))
    }

    /// ⇧⌘Z: what ⌘Z undid last is as it was before that, without asking again (a message deleted
    /// is in the Trash since it was first put there). ⌘Z undoes it again. Returns it.
    pub fn redo(&mut self, store: &Store) -> Result<Option<Undo>> {
        let Some(last) = self.redo_stack.last() else {
            return Ok(None);
        };
        let redone = last.turn(store, false)?;
        self.redo_stack.pop();
        redone.log("redid");
        self.undo_stack.push(redone.clone());
        Ok(Some(redone))
    }

    /// Empties the Trash: everything in it deleted for good, once that's been asked. Returns how
    /// many messages went.
    pub fn empty_trash(&mut self, store: &Store) -> Result<usize> {
        let destroyed = self.destroy_trash(store, Purge::All)?;
        log::info!("emptied the trash: {destroyed} emails");
        Ok(destroyed)
    }

    /// "Permanently delete this thread", under a thread in the Trash, once that's been asked: the
    /// thread of message `id` deleted for good, mine not sent yet too. Returns how many messages
    /// went (none for a thread that isn't in the Trash).
    pub fn delete_thread(&mut self, store: &Store, id: EmailId) -> Result<usize> {
        let Some(thread) = store.thread_of(id)? else {
            return Ok(0);
        };
        let destroyed = self.destroy_trash(store, Purge::Thread(thread))?;
        log::info!("deleted the thread of email {id} for good: {destroyed} emails");
        Ok(destroyed)
    }

    /// Deletes for good what's been in the Trash or Spam its days (`store::TRASH_DAYS`), for a
    /// front end to call every so often. Returns how many messages went.
    pub fn purge(&mut self, store: &Store) -> usize {
        let before = Utc::now() - chrono::Duration::days(TRASH_DAYS);
        let from_trash = (self.destroy_trash(store, Purge::Before(before)))
            .log_err("clear the trash")
            .unwrap_or_default();
        if from_trash > 0 {
            log::info!("deleted {from_trash} emails after {TRASH_DAYS} days in the trash");
        }
        let destroyed = store.destroy_spam(before).log_err("clear spam");
        let from_spam = self.forget(&destroyed.unwrap_or_default());
        if from_spam > 0 {
            log::info!("deleted {from_spam} emails after {TRASH_DAYS} days in spam");
        }
        from_trash + from_spam
    }

    /// Empties Spam ("Permanently delete all spam", under its mail), once that's been asked: what
    /// came in there before `before` deleted for good, what came since staying
    /// (`Store::destroy_spam`). Returns how many messages went.
    pub fn empty_spam(&mut self, store: &Store, before: DateTime<Utc>) -> Result<usize> {
        let destroyed = self.forget(&store.destroy_spam(before)?);
        log::info!("emptied spam: {destroyed} emails");
        Ok(destroyed)
    }

    /// Deletes threads in the Trash for good (`Store::destroy_trash`), and what was done to them
    /// for ⌘Z with them: there's nothing to put back.
    fn destroy_trash(&mut self, store: &Store, purge: Purge) -> Result<usize> {
        Ok(self.forget(&store.destroy_trash(purge)?))
    }

    /// What was done to messages deleted for good, gone from ⌘Z (and ⇧⌘Z) with them: there's
    /// nothing to put back. Returns how many there were.
    fn forget(&mut self, destroyed: &[EmailId]) -> usize {
        // A missing thread can still be restored by undo (deleted drafts, held-out mail).
        // Only discard actions on the very messages this purge removed.
        let purged: std::collections::HashSet<_> = destroyed.iter().copied().collect();
        for stack in [&mut self.undo_stack, &mut self.redo_stack] {
            stack.retain_mut(|undo| match undo {
                Undo::Mail(group) => {
                    group.retain(|done| !purged.contains(&done.email_id));
                    !group.is_empty()
                }
                Undo::Contacts(_) => true,
            });
        }
        destroyed.len()
    }
}

/// The switch on a contact's page: their mail to News from now on, and what of theirs is in
/// the inbox now (approving them, as `⇧N` does), or back to the Inbox (Sort through), theirs
/// in the latest news back in the inbox (as `⇧N` in News does). Not an action to undo: the
/// switch goes back. Not for someone blocked (their mail goes to Blocked). Whether anything
/// changed.
pub fn set_contact_news(store: &Store, contact: &Contact, news: bool) -> Result<bool> {
    if contact.news == news || contact.blocked || contact.me {
        return Ok(false);
    }
    store.in_transaction(|store| {
        store.set_sender_news(contact.id, news)?;
        if news {
            store.set_sender_approved(contact.id, true)?;
        }
        Ok(())
    })?;
    let to = if news { "news" } else { "inbox" };
    log::info!("moved contact {} to {to}", contact.id);
    Ok(true)
}

/// Saves a contact as edited, or a new one (`Store::save_contact`). Not an action to undo:
/// it's edited again. Its id, or what's wrong (an address that isn't one, say).
pub fn save_contact(store: &Store, edit: &ContactEdit) -> Result<ContactId> {
    let id = store.save_contact(edit)?;
    match edit.id {
        Some(_) => log::info!("saved contact {id}"),
        None => log::info!("added contact {id}"),
    }
    Ok(id)
}

/// Merges contacts `ids` into the first, keeping what's in `picks` from the contact picked
/// (`Store::merge_contacts_keeping`), once that's been asked. Not an action to undo: an address
/// taken off again in the editor is a contact of its own. Its id.
pub fn merge_contacts(store: &Store, ids: &[ContactId], picks: &[MergePick]) -> Result<ContactId> {
    let into = store.merge_contacts_keeping(ids, picks)?;
    let merged: Vec<String> = (ids.iter())
        .filter(|&&id| id != into)
        .map(ToString::to_string)
        .collect();
    log::info!("merged contacts {} into {into}", merged.join(", "));
    for (field, from) in picks {
        log::info!("kept the {} of contact {from}", field.code());
    }
    Ok(into)
}

/// What an action asks before it's done: whether a sender's mail goes to News from now on (or
/// to the inbox again, out of the news), an approved sender's message to spam, an approved sender
/// blocked, a message's thread to the Trash, a draft discarded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    News,
    OutOfNews,
    Spam,
    Block,
    Trash,
    /// A draft, deleted: it doesn't go to the Trash.
    Discard,
}

impl Ask {
    /// The action it asks about.
    pub fn action(self) -> MailAction {
        match self {
            Ask::News => MailAction::News,
            Ask::OutOfNews => MailAction::OutOfNews,
            Ask::Spam => MailAction::Spam,
            Ask::Block => MailAction::Block,
            Ask::Trash | Ask::Discard => MailAction::Delete,
        }
    }

    /// Whether saying yes loses something (mail to Spam, Blocked or the Trash): its answer's red.
    /// Into the news or out of it, nothing is: the accent's blue.
    pub fn loses(self) -> bool {
        matches!(self, Ask::Spam | Ask::Block | Ask::Trash | Ask::Discard)
    }

    /// What's logged as it's asked about `count` messages at once, marked (`perform_all`).
    pub fn what_of_many(self, count: usize) -> String {
        match self {
            Ask::News => format!("moving the senders of {count} emails to news"),
            Ask::OutOfNews => format!("moving the senders of {count} emails to inbox"),
            Ask::Spam => format!("moving {count} emails to spam"),
            Ask::Block => format!("blocking the senders of {count} emails"),
            Ask::Trash => format!("moving {count} emails to trash"),
            Ask::Discard => format!("discarding {count} drafts"),
        }
    }

    /// What's logged as it's asked (`asked about …`) or cancelled (`cancelled …`).
    pub fn what(self, id: EmailId, sender: &Address) -> String {
        match self {
            Ask::News => format!("moving sender {} to news", sender.email),
            Ask::OutOfNews => format!("moving sender {} to inbox", sender.email),
            Ask::Spam => format!("moving email {id} to spam"),
            Ask::Block => format!("blocking sender {}", sender.email),
            Ask::Trash => format!("moving email {id} to trash"),
            Ask::Discard => format!("discarding draft {id}"),
        }
    }
}

/// What `action` on message `id` asks first, and about whom: moving the sender's mail to News
/// (from now on), or out of it (`⇧N` on a news sender's newsletter in News's drawers), moving an
/// approved sender's message to spam or blocking them (they were let in), and moving a thread to
/// the Trash, mine too, or discarding a draft. `None` if it just does it (or does nothing): a new
/// sender's spam, what's in Spam, News, Blocked or the Trash already, your own mail but to the
/// Trash. An error is no leave to do it unasked: whoever asks does nothing.
pub fn asks_first(
    store: &Store,
    action: MailAction,
    id: EmailId,
) -> Result<Option<(Ask, Address)>> {
    let Some(email) = store.email(id)? else {
        return Ok(None);
    };
    if action == MailAction::Delete {
        let ask = match email.role {
            Role::Draft => Some(Ask::Discard),
            _ => (email.thread_mailbox != Some(Mailbox::Trash)).then_some(Ask::Trash),
        };
        return Ok(ask.map(|ask| (ask, email.from)));
    }
    if email.is_outgoing() {
        return Ok(None);
    }
    // From an address of mine, nobody to block or move to News: refused, not asked about.
    let sender = match action {
        MailAction::Spam => store.sender_of(id)?,
        _ => sender_of(store, &email)?,
    };
    let Some(sender) = sender else {
        return Ok(None);
    };
    let in_news = email.thread_mailbox.is_some_and(Mailbox::is_news);
    let ask = match action {
        MailAction::News if sender.news => in_news.then_some(Ask::OutOfNews),
        MailAction::News => Some(Ask::News),
        MailAction::Spam => {
            (email.thread_mailbox != Some(Mailbox::Junk) && sender.approved).then_some(Ask::Spam)
        }
        MailAction::Block => (!sender.blocked && sender.approved).then_some(Ask::Block),
        _ => None,
    };
    Ok(ask.map(|ask| (ask, email.from)))
}

/// What `action` on messages `ids` asks first: what the first of them that asks does, drafts
/// last (among mail for the Trash, they go along).
pub fn any_asks_first(
    store: &Store,
    action: MailAction,
    ids: &[EmailId],
) -> Result<Option<(Ask, Address)>> {
    let mut discard = None;
    for &id in ids {
        match asks_first(store, action, id)? {
            Some((Ask::Discard, sender)) => {
                discard.get_or_insert((Ask::Discard, sender));
            }
            Some(asks) => return Ok(Some(asks)),
            None => {}
        }
    }
    Ok(discard)
}

/// Does `action` to a message, all of it or nothing. Returns what was done, or `None` if there
/// was nothing to do (archiving what's archived, approving an approved sender, archiving a
/// draft).
pub fn apply(store: &Store, action: MailAction, email_id: EmailId) -> Result<Option<Done>> {
    store.in_transaction(|store| change(store, action, email_id))
}

/// What an action did to one of several messages (`apply_all`).
#[derive(Clone, Debug)]
pub enum Outcome {
    Done(Box<Done>),
    /// Nothing left to do to it: doing it to one before it did (another of the same sender's).
    Along,
    /// There was nothing to do.
    Refused,
}

/// `apply`, to each of messages `ids`, in one transaction: what it did to each. `m` leaves them
/// all alike: all read if any of their threads had something unread (those all read left out),
/// all unread if none had.
pub fn apply_all(
    store: &Store,
    action: MailAction,
    ids: &[EmailId],
) -> Result<Vec<(EmailId, Outcome)>> {
    store.in_transaction(|store| {
        let unread = |id| Ok::<_, anyhow::Error>(store.thread(id)?.iter().any(|email| !email.seen));
        let mut ids = ids.to_vec();
        if matches!(action, MailAction::ToggleThreadRead) {
            let unread_ones: Vec<EmailId> = (ids.iter().copied())
                .filter_map(|id| unread(id).map(|unread| unread.then_some(id)).transpose())
                .collect::<Result<_>>()?;
            if !unread_ones.is_empty() {
                ids = unread_ones;
            }
        }
        // Where each was, and its sender's flags, before any of it.
        let before = (ids.iter())
            .map(|&id| standing(store, id))
            .collect::<Result<Vec<_>>>()?;
        (ids.into_iter().zip(before))
            .map(|(id, before)| {
                let outcome = match change(store, action, id)? {
                    Some(done) => Outcome::Done(Box::new(done)),
                    None if standing(store, id)? != before => Outcome::Along,
                    None => Outcome::Refused,
                };
                Ok((id, outcome))
            })
            .collect()
    })
}

/// What an action on another message can change of message `id`: its thread, where that is, and
/// its sender (`their_sender`).
type Standing = (ThreadId, Option<ThreadState>, Option<Sender>);

fn standing(store: &Store, id: EmailId) -> Result<Standing> {
    let email = store.email(id)?.context("the message is gone")?;
    let state = store.thread_state(email.thread_id)?;
    Ok((email.thread_id, state, their_sender(store, &email)?))
}

fn change(store: &Store, action: MailAction, email_id: EmailId) -> Result<Option<Done>> {
    let email = store.email(email_id)?.context("the message is gone")?;
    // A blocked sender's mail is all in Blocked: only letting them in takes it out (`s`, `q`,
    // `n`), and only the Trash takes it from there.
    if matches!(
        action,
        MailAction::Archive | MailAction::GetBackTo | MailAction::Spam
    ) && store.blocked_sender_in(email.thread_id)?.is_some()
    {
        return Ok(None);
    }
    let as_news = files_as_news(&email);
    let done = match action {
        MailAction::Archive if as_news => {
            file_thread(store, &email, Mailbox::NewsArchive, "Archived")
        }
        MailAction::Archive => file_thread(store, &email, Mailbox::Archive, "Archived"),
        MailAction::GetBackTo if as_news => {
            file_thread(store, &email, Mailbox::ReadLater, "Moved to Read later")
        }
        MailAction::GetBackTo => file_thread(store, &email, Mailbox::Later, "Moved to Get back to"),
        MailAction::SortThrough => sort_through(store, &email),
        MailAction::ToggleRead => toggle_read(store, &email).map(Some),
        MailAction::ToggleThreadRead => toggle_thread_read(store, &email).map(Some),
        MailAction::Spam => spam(store, &email),
        MailAction::ApproveSender => approve_sender(store, &email),
        MailAction::News => news(store, &email),
        MailAction::OutOfNews => out_of_news(store, &email),
        MailAction::Block => block(store, &email),
        MailAction::Delete => delete(store, &email),
    }?;
    match done {
        Some(done) => mark_spammer(store, &email, done).map(Some),
        None => Ok(None),
    }
}

/// Its sender a spammer, or not (`Contact::spam`), as `done` moved it: into Spam, a new sender's
/// (neither approved nor blocked) makes them one, and the rest of their threads in Sort through
/// go to Spam with it (`Store::file_spammer`); out of it, into any drawer but the Trash and
/// Blocked (`q`, Not spam, or `s`, `a`, `d`), makes them a new sender again. Blocking or
/// approving them has made them no spammer already (`Store::set_sender_flags`).
fn mark_spammer(store: &Store, email: &Email, mut done: Done) -> Result<Done> {
    let into_spam = done.to == Some(Mailbox::Junk) && email.thread_mailbox != Some(Mailbox::Junk);
    let out_of_spam = email.thread_mailbox == Some(Mailbox::Junk)
        && done
            .to
            .is_some_and(|to| !matches!(to, Mailbox::Junk | Mailbox::Trash | Mailbox::Blocked));
    if !into_spam && !out_of_spam {
        return Ok(done);
    }
    let Some(sender) = their_sender(store, email)? else {
        return Ok(done);
    };
    let spam = into_spam && !sender.approved && !sender.blocked;
    let address = &sender.address;
    if sender.spam != spam {
        done.revert.push(sender_revert(&sender));
        store.set_sender_spam(sender.contact_id, spam)?;
        let word = if spam { "spammer" } else { "not spammer" };
        log::info!("marked sender {address} {word}");
    }
    // The rest of a spammer's in Sort through goes with it (undone first, before the sender).
    if spam {
        for (thread, before) in store.file_spammer(sender.contact_id)? {
            log::info!("moved thread {thread} of spammer {address} to spam");
            done.revert.push(Revert::from((thread, before)));
        }
    }
    Ok(done)
}

/// The sender of `email`'s; on mine, of the newest message that came in its thread (`q` on mine
/// is about whoever I answered).
fn their_sender(store: &Store, email: &Email) -> Result<Option<Sender>> {
    if !email.is_outgoing() {
        return sender_of(store, email);
    }
    let theirs = store
        .thread(email.id)?
        .into_iter()
        .rev()
        .find(|other| !other.is_outgoing());
    match theirs {
        Some(theirs) => store.sender_of(theirs.id),
        None => Ok(None),
    }
}

/// Whether `a`, `s` and `d` file the thread in News's drawers (the news archive, the latest
/// news, Read later) rather than the Inbox's: it's in one of them, or in the Trash from one.
fn files_as_news(email: &Email) -> bool {
    let place = match email.thread_mailbox {
        Some(Mailbox::Trash) => email.trashed_from,
        place => place,
    };
    place.is_some_and(Mailbox::is_news)
}

impl From<(ThreadId, ThreadState)> for Revert {
    fn from((id, state): (ThreadId, ThreadState)) -> Self {
        Revert::Thread { id, state }
    }
}

/// Who `email` came from (`Store::sender_of`), to approve, block or move to News: none for mine
/// (sent, or a draft, in the Trash too), for mail from an address of mine (I'm never blocked, a
/// spammer or in the news), nor for mail without an address.
fn sender_of(store: &Store, email: &Email) -> Result<Option<Sender>> {
    Ok(store.sender_of(email.id)?.filter(|sender| !sender.me))
}

/// The thread to the inbox (`file_thread`); a newsletter in News's drawers (or in the Trash from
/// one) to the latest news. From the Trash, a thread with no mail that came in (mine, a draft)
/// goes back where it was instead: in no drawer, Sent or Drafts. Held out of a thread, back in it
/// (`Store::put_back`), unless that's in the Trash. A blocked sender's, they're let in (`let_in`).
fn sort_through(store: &Store, email: &Email) -> Result<Option<Done>> {
    if let Some(sender) = store.blocked_sender_in(email.thread_id)? {
        return let_in(store, email, &sender);
    }
    if email.held_out_of.is_some()
        && let Some((back, moved)) = store.put_back(email.thread_id)?
    {
        log_moves(&moved);
        log_put_back(&back);
        let mut revert = Vec::new();
        undo_refiled(Refiled::PutBack(back.clone()), &mut revert);
        return Ok(Some(Done {
            email_id: email.id,
            thread_id: back.into,
            label: "Put back in its thread".into(),
            to: back.to,
            held_out: false,
            revert,
        }));
    }
    if email.thread_mailbox == Some(Mailbox::Trash) {
        let thread = store.thread(email.id)?;
        if thread.iter().all(|other| other.is_outgoing()) {
            let back = ThreadState {
                mailbox: email.trashed_from,
                trash: None,
                blocked_from: None,
                spam_from: None,
            };
            // Where its envelope flies: the drawer it was in, or its list (Sent, Drafts).
            let to = back.mailbox.unwrap_or(email.role.mailbox_in(None));
            let label = format!("Put back in {}", to.name());
            return move_thread(store, email, back, Some(to), label);
        }
    }
    if files_as_news(email) {
        return file_thread(store, email, Mailbox::News, "Moved to Latest news");
    }
    file_thread(store, email, Mailbox::Inbox, "Moved to Sort through")
}

/// `s` on a blocked sender's mail: they're let in again, a new sender (not approved, as before
/// they were blocked), all of their mail going back where it goes (`Store::set_sender_blocked`),
/// and the thread to the inbox. Held out of someone else's thread, it's back in it, wherever
/// that is.
fn let_in(store: &Store, email: &Email, sender: &Sender) -> Result<Option<Done>> {
    let address = &sender.address;
    let mut revert = vec![sender_revert(sender)];
    unblock(store, sender, &mut revert)?;
    log::info!("unblocked sender {address}");
    let email = store.email(email.id)?.context("the message is gone")?;
    if email.held_out_of.is_none()
        && let Some(filed) = file_thread(store, &email, Mailbox::Inbox, "")?
    {
        revert.extend(filed.revert);
    }
    let to = store
        .thread_state(email.thread_id)?
        .and_then(|state| state.mailbox);
    Ok(Some(Done {
        email_id: email.id,
        thread_id: email.thread_id,
        label: format!("{address} isn't blocked now").into(),
        to,
        held_out: false,
        revert,
    }))
}

fn toggle_read(store: &Store, email: &Email) -> Result<Done> {
    let seen = !email.seen;
    store.set_seen(email.id, seen)?;
    let word = if seen { "read" } else { "unread" };
    log::info!("marked email {} {word}", email.id);
    Ok(Done {
        email_id: email.id,
        thread_id: email.thread_id,
        label: format!("Marked as {word}").into(),
        to: None,
        held_out: false,
        revert: vec![Revert::Seen {
            id: email.id,
            seen: email.seen,
        }],
    })
}

/// The thread read, all of it, if any of it is unread; read already, its newest message that came
/// in (or its newest) unread again.
fn toggle_thread_read(store: &Store, email: &Email) -> Result<Done> {
    let thread = store.thread(email.id)?;
    let unread: Vec<EmailId> = thread
        .iter()
        .filter(|other| !other.seen)
        .map(|other| other.id)
        .collect();
    let (changed, seen) = if unread.is_empty() {
        let newest = thread
            .iter()
            .rev()
            .find(|other| other.role == Role::Received)
            .or(thread.last())
            .map(|newest| newest.id)
            .context("the thread is empty")?;
        (vec![newest], false)
    } else {
        (unread, true)
    };
    let word = if seen { "read" } else { "unread" };
    let mut revert = Vec::new();
    for id in changed {
        if store.set_seen(id, seen)? {
            log::info!("marked email {id} {word}");
            revert.push(Revert::Seen { id, seen: !seen });
        }
    }
    Ok(Done {
        email_id: email.id,
        thread_id: email.thread_id,
        label: format!("Marked as {word}").into(),
        to: None,
        held_out: false,
        revert,
    })
}

/// The thread to Spam (from the Trash too), remembering the drawer it was in, for `q` to take it
/// back there (`ThreadState::spam_from`); someone else's (another sender's mail came in it), the
/// sender's messages held out of it into Spam (`Store::hold_out`), the thread staying where it
/// is. Not one there already, nor from my own mail.
fn spam(store: &Store, email: &Email) -> Result<Option<Done>> {
    if email.thread_mailbox == Some(Mailbox::Junk) || email.is_outgoing() {
        return Ok(None);
    }
    let to = ThreadState::at(Mailbox::Junk);
    let sender = match sender_of(store, email)? {
        Some(sender) if !store.is_senders_thread(email.thread_id, sender.contact_id)? => sender,
        _ => {
            let spam_from = email
                .thread_mailbox
                .filter(|from| Mailbox::SPAM_FROM.contains(from));
            let to = ThreadState { spam_from, ..to };
            return move_thread(store, email, to, Some(Mailbox::Junk), "Moved to Spam");
        }
    };
    let emails = store.senders_emails_in(email.thread_id, sender.contact_id)?;
    let (out, _) = store.hold_out(&emails, to, None)?;
    log_held_out(&out, Mailbox::Junk);
    let held = out.held;
    let mut revert = Vec::new();
    undo_refiled(Refiled::HeldOut(out), &mut revert);
    Ok(Some(Done {
        email_id: email.id,
        thread_id: held,
        label: "Moved to Spam".into(),
        to: Some(Mailbox::Junk),
        held_out: true,
        revert,
    }))
}

/// Approves the sender (a blocked one let in, their mail back where it was). On mine (a read
/// thread's row is its newest message: my reply, say), the blocked sender's in its thread (it's
/// the way out of Blocked), or else the sender of the newest message that came in it. On a
/// message in Spam, it isn't spam (`not_spam`), and its sender isn't approved.
fn approve_sender(store: &Store, email: &Email) -> Result<Option<Done>> {
    if email.thread_mailbox == Some(Mailbox::Junk) {
        return not_spam(store, email);
    }
    let sender = match sender_of(store, email)? {
        Some(sender) => Some(sender),
        None if email.is_outgoing() => match store.blocked_sender_in(email.thread_id)? {
            Some(blocked) => Some(blocked),
            None => their_sender(store, email)?,
        },
        None => None,
    };
    let Some(sender) = sender.filter(|sender| !sender.approved) else {
        return Ok(None);
    };
    let address = &sender.address;
    let mut revert = vec![sender_revert(&sender)];
    // Blocked, they're let in: their threads go back to the inbox, and what was held out of a
    // thread back in it.
    let refiled = unblock(store, &sender, &mut revert)?;
    if !sender.approved {
        store.set_sender_approved(sender.contact_id, true)?;
        log::info!("approved sender {address}");
    }
    let label = format!("Approved {address}").into();
    let put_back = refiled.iter().find_map(|refiled| match refiled {
        Refiled::PutBack(back) if back.emails.contains(&email.id) => Some((back.into, back.to)),
        _ => None,
    });
    let moved = refiled
        .iter()
        .any(|refiled| matches!(refiled, Refiled::Moved(id, _) if *id == email.thread_id));
    // Where it went: back where it was before they were blocked.
    let (thread_id, to) = match put_back {
        Some(back) => back,
        None if moved => (
            email.thread_id,
            store
                .thread_state(email.thread_id)?
                .and_then(|state| state.mailbox),
        ),
        None => (email.thread_id, None),
    };
    Ok(Some(Done {
        email_id: email.id,
        thread_id,
        label,
        to,
        held_out: false,
        revert,
    }))
}

/// `q` on a message in Spam: it isn't spam. Held out of someone else's thread, it's back in it
/// (`Store::put_back`, as `s` does). Otherwise its thread goes back to the drawer it was moved to
/// Spam from (`ThreadState::spam_from`); come in as spam, where its sender's mail goes: the
/// latest news, a newsletter's sender's, Sort through anyone else's. Its sender is no spammer
/// (`mark_spammer`) but otherwise as they were: a new sender is still new, and approving them is
/// `q` again, out of Spam.
fn not_spam(store: &Store, email: &Email) -> Result<Option<Done>> {
    let label: Cow<'static, str> = "Not spam".into();
    let done = if email.held_out_of.is_some()
        && let Some((back, moved)) = store.put_back(email.thread_id)?
    {
        log_moves(&moved);
        log_put_back(&back);
        let mut revert = Vec::new();
        undo_refiled(Refiled::PutBack(back.clone()), &mut revert);
        Done {
            email_id: email.id,
            thread_id: back.into,
            label,
            to: back.to,
            held_out: false,
            revert,
        }
    } else {
        let state = store
            .thread_state(email.thread_id)?
            .context("the thread is gone")?;
        let to = match state.spam_from {
            Some(from) => from,
            None => {
                let news = their_sender(store, email)?.is_some_and(|sender| sender.news);
                if news { Mailbox::News } else { Mailbox::Inbox }
            }
        };
        move_thread(store, email, ThreadState::at(to), Some(to), label)?
            .context("the thread didn't move")?
    };
    log::info!("marked email {} not spam", email.id);
    Ok(Some(done))
}

/// The sender's threads to News, from now on (approving them): those in the inbox (or Blocked)
/// now too. In the news already, with none of theirs in the inbox, nothing.
fn news(store: &Store, email: &Email) -> Result<Option<Done>> {
    let Some(sender) = sender_of(store, email)? else {
        return Ok(None);
    };
    let address = &sender.address;
    let mut revert = vec![sender_revert(&sender)];
    // Blocked, their threads go to the inbox first, and on to News with the rest.
    unblock(store, &sender, &mut revert)?;
    let refiled = store.set_sender_news(sender.contact_id, true)?;
    if sender.news && refiled.is_empty() {
        return Ok(None);
    }
    store.set_sender_approved(sender.contact_id, true)?;
    // Held out in Blocked, it's back in its thread now.
    let thread_id = store.thread_of(email.id)?.unwrap_or(email.thread_id);
    let moved = refiled.iter().any(|(id, _)| *id == thread_id);
    revert.extend(refiled.into_iter().map(Revert::from));
    log::info!("moved sender {address} to news");
    Ok(Some(Done {
        email_id: email.id,
        thread_id,
        label: format!("{address} goes to News now").into(),
        to: moved.then_some(Mailbox::News),
        held_out: false,
        revert,
    }))
}

/// `⇧N` on a news sender's newsletter in News's drawers: they're out of the news, from now on,
/// their threads in the latest news back in Sort through (`Store::set_sender_news`), and this
/// thread too if it's there (with someone else's mail in it). News's archive and Read later keep
/// theirs. Not in the news, and this not in the latest news, nothing. Asked first, as moving
/// them to News is (`Ask::OutOfNews`); the switch on their card doesn't ask.
fn out_of_news(store: &Store, email: &Email) -> Result<Option<Done>> {
    let Some(sender) = sender_of(store, email)? else {
        return Ok(None);
    };
    if !sender.news && email.thread_mailbox != Some(Mailbox::News) {
        return Ok(None);
    }
    let address = &sender.address;
    let mut revert = vec![sender_revert(&sender)];
    let refiled = store.set_sender_news(sender.contact_id, false)?;
    let mut moved = refiled.iter().any(|(id, _)| *id == email.thread_id);
    revert.extend(refiled.into_iter().map(Revert::from));
    log::info!("moved sender {address} to inbox");
    if !moved
        && email.thread_mailbox == Some(Mailbox::News)
        && let Some(filed) = file_thread(store, email, Mailbox::Inbox, "")?
    {
        revert.extend(filed.revert);
        moved = true;
    }
    Ok(Some(Done {
        email_id: email.id,
        thread_id: email.thread_id,
        label: format!("{address} goes to the Inbox now").into(),
        to: moved.then_some(Mailbox::Inbox),
        held_out: false,
        revert,
    }))
}

/// Blocks the sender, all their mail to Blocked (but the Trash's), now and from now on. Blocked
/// already, with none of theirs anywhere else, nothing.
fn block(store: &Store, email: &Email) -> Result<Option<Done>> {
    let Some(sender) = sender_of(store, email)? else {
        return Ok(None);
    };
    let address = &sender.address;
    let refiled = store.set_sender_blocked(sender.contact_id, true)?;
    if sender.blocked && refiled.is_empty() {
        return Ok(None);
    }
    // Its thread, theirs, went; or it went without it, held out of someone else's.
    let went = refiled.iter().find_map(|refiled| match refiled {
        Refiled::Moved(id, _) if *id == email.thread_id => Some((*id, false)),
        Refiled::HeldOut(out) if out.emails.contains(&email.id) => Some((out.held, true)),
        _ => None,
    });
    let mut revert = vec![sender_revert(&sender)];
    for refiled in refiled {
        if let Refiled::HeldOut(out) = &refiled {
            log_held_out(out, Mailbox::Blocked);
        }
        undo_refiled(refiled, &mut revert);
    }
    log::info!("blocked sender {address}");
    Ok(Some(Done {
        email_id: email.id,
        thread_id: went.map_or(email.thread_id, |(id, _)| id),
        label: format!("Blocked {address}").into(),
        to: went.map(|_| Mailbox::Blocked),
        held_out: went.is_some_and(|(_, held_out)| held_out),
        revert,
    }))
}

/// The thread to the Trash, mine too; a draft is deleted for good instead
/// (`Store::delete_draft`), nowhere to go, ⌘Z bringing it back. Not one there already.
fn delete(store: &Store, email: &Email) -> Result<Option<Done>> {
    if email.thread_mailbox == Some(Mailbox::Trash) {
        return Ok(None);
    }
    if email.role == Role::Draft {
        let Some(gone) = store.delete_draft(email.id)? else {
            return Ok(None);
        };
        log::info!("deleted draft {} for good", email.id);
        return Ok(Some(Done {
            email_id: email.id,
            thread_id: email.thread_id,
            label: "Deleted the draft".into(),
            to: None,
            held_out: false,
            revert: vec![Revert::Draft(Arc::new(gone))],
        }));
    }
    let to = ThreadState::at(Mailbox::Trash);
    move_thread(store, email, to, Some(Mailbox::Trash), "Moved to Trash")
}

/// Moves the thread of `email` to `to`, from any of its messages: a drawer, the Inbox's (Sort
/// through, Get back to, the archive) or News's (the latest news, Read later, the news archive).
/// Archiving reads all of it; anything else leaves it as it was. `None` for a draft, or a thread
/// that's there already.
fn file_thread(
    store: &Store,
    email: &Email,
    to: Mailbox,
    label: &'static str,
) -> Result<Option<Done>> {
    if email.role == Role::Draft || email.thread_mailbox == Some(to) {
        return Ok(None);
    }
    let state = ThreadState::at(to);
    let Some(mut done) = move_thread(store, email, state, Some(to), label)? else {
        return Ok(None);
    };
    if matches!(to, Mailbox::Archive | Mailbox::NewsArchive) {
        for other in store.thread(email.id)? {
            if store.set_seen(other.id, true)? {
                done.revert.push(Revert::Seen {
                    id: other.id,
                    seen: false,
                });
            }
        }
    }
    Ok(Some(done))
}

/// Moves the thread of `email` (`set_thread_state`), saying where it went (`to`, for the flight
/// and the lists), and logs each message whose mailbox changed.
fn move_thread(
    store: &Store,
    email: &Email,
    state: ThreadState,
    to: Option<Mailbox>,
    label: impl Into<Cow<'static, str>>,
) -> Result<Option<Done>> {
    let before = store
        .thread_state(email.thread_id)?
        .context("the thread is gone")?;
    let moved = store.set_thread_state(email.thread_id, state)?;
    log_moves(&moved);
    Ok(Some(Done {
        email_id: email.id,
        thread_id: email.thread_id,
        label: label.into(),
        to,
        held_out: false,
        revert: vec![Revert::Thread {
            id: email.thread_id,
            state: before,
        }],
    }))
}

/// Says where each message went: `archived email N`, `restored email N to MAILBOX` (out of the
/// Trash), `moved email N to MAILBOX`. Spam is `spam` there, as it's called.
fn log_moves(moved: &[Moved]) {
    for moved in moved {
        let id = moved.id;
        let to = log_name(moved.to);
        match (moved.to, moved.from) {
            (Mailbox::Archive, _) => log::info!("archived email {id}"),
            (_, Mailbox::Trash) => log::info!("restored email {id} to {to}"),
            _ => log::info!("moved email {id} to {to}"),
        }
    }
}

/// Contact `id` to `to`'s drawer, their mail with them: approved (let in first if they're
/// blocked, as `q` on their mail does); a new sender again (no longer approved, their mail where
/// it is; blocked, let in: `Store::set_sender_blocked`); or blocked, all their mail to Blocked
/// (as `e` on their mail does). `None` if they're in that drawer already, or gone.
pub fn move_contact(
    store: &Store,
    id: ContactId,
    to: ContactStatus,
) -> Result<Option<ContactMove>> {
    let Some(contact) = store.contact(id)? else {
        return Ok(None);
    };
    // Me, nowhere but Approved.
    if contact.status() == to || contact.me {
        return Ok(None);
    }
    let mut revert = vec![Revert::Sender {
        contact: id,
        approved: contact.approved,
        news: contact.news,
        blocked: contact.blocked,
        spam: contact.spam,
    }];
    match to {
        // No key moves a contact there: their mail marked spam does.
        ContactStatus::Spammer => return Ok(None),
        ContactStatus::Known | ContactStatus::New if contact.blocked => {
            unblock_contact(store, id, &mut revert)?;
            if to == ContactStatus::Known {
                store.set_sender_approved(id, true)?;
            }
        }
        ContactStatus::Known => store.set_sender_approved(id, true)?,
        // A spammer made a new sender again is one.
        ContactStatus::New => {
            store.set_sender_approved(id, false)?;
            store.set_sender_spam(id, false)?;
        }
        ContactStatus::Blocked => {
            for refiled in store.set_sender_blocked(id, true)? {
                if let Refiled::HeldOut(out) = &refiled {
                    log_held_out(out, Mailbox::Blocked);
                }
                undo_refiled(refiled, &mut revert);
            }
        }
    }
    Ok(Some(ContactMove {
        contact: id,
        to,
        revert,
    }))
}

/// Puts back what an action changed, all of it or nothing. Returns the action to put back in turn.
pub fn revert(store: &Store, done: &Done) -> Result<Done> {
    Ok(Done {
        revert: revert_all(store, &done.revert)?,
        ..done.clone()
    })
}

/// Puts back what changed (`reverts`, as it was before), all of it or nothing. Returns what puts
/// that back in turn: how each was till now, in the order they went.
fn revert_all(store: &Store, reverts: &[Revert]) -> Result<Vec<Revert>> {
    store.in_transaction(|store| {
        let mut back = Vec::new();
        // In reverse, so the messages a sender change moved go back after the sender.
        for revert in reverts.iter().rev() {
            back.extend(put_one_back(store, revert)?);
        }
        Ok(back)
    })
}

/// Puts back one thing that changed. Returns what puts it back in turn; `None` if there was
/// nothing to put back: deleted for good since (from the Trash), or as it was already.
fn put_one_back(store: &Store, revert: &Revert) -> Result<Option<Revert>> {
    Ok(match revert {
        Revert::Thread { id, state } => {
            let Some(before) = store.thread_state(*id)? else {
                return Ok(None);
            };
            store.set_thread_state(*id, *state)?;
            Some(Revert::Thread {
                id: *id,
                state: before,
            })
        }
        Revert::Seen { id, .. } if store.thread_of(*id)?.is_none() => None,
        Revert::Seen { id, seen } => store.set_seen(*id, *seen)?.then_some(Revert::Seen {
            id: *id,
            seen: !seen,
        }),
        Revert::Sender {
            contact,
            approved,
            news,
            blocked,
            spam,
        } => {
            let Some(before) = store.contact(*contact)? else {
                return Ok(None);
            };
            store.set_sender_flags(*contact, *approved, *news, *blocked)?;
            store.set_sender_spam(*contact, *spam)?;
            Some(Revert::Sender {
                contact: *contact,
                approved: before.approved,
                news: before.news,
                blocked: before.blocked,
                spam: before.spam,
            })
        }
        Revert::Draft(gone) => {
            store.restore_draft(gone)?;
            Some(Revert::DeleteDraft(gone.id()))
        }
        // As it is now, with what's been written in it since. Sent since, it's no draft.
        Revert::DeleteDraft(id) => (store.delete_draft(*id)?).map(|gone| {
            log::info!("deleted draft {id} for good");
            Revert::Draft(Arc::new(gone))
        }),
        Revert::Rejoin { into, .. } if store.thread_state(*into)?.is_none() => None,
        Revert::Rejoin { emails, into } => {
            let emails = still_there(store, emails)?;
            let held = match emails.first() {
                Some(&first) => store.thread_of(first)?.filter(|held| held != into),
                None => None,
            };
            let state = match held {
                Some(held) => store.thread_state(held)?,
                None => None,
            };
            store.move_emails(&emails, *into)?;
            held.zip(state).map(|(held, state)| Revert::HoldOut {
                held,
                emails,
                state,
            })
        }
        Revert::HoldOut {
            held,
            emails,
            state,
        } => {
            let emails = still_there(store, emails)?;
            if emails.is_empty() {
                return Ok(None);
            }
            let (out, _) = store.hold_out(&emails, *state, Some(*held))?;
            Some(Revert::Rejoin {
                emails: out.emails,
                into: out.of,
            })
        }
    })
}

/// Those of `emails` not deleted for good since.
fn still_there(store: &Store, emails: &[EmailId]) -> Result<Vec<EmailId>> {
    let mut there = Vec::new();
    for &id in emails {
        if store.thread_of(id)?.is_some() {
            there.push(id);
        }
    }
    Ok(there)
}

fn sender_revert(sender: &Sender) -> Revert {
    Revert::Sender {
        contact: sender.contact_id,
        approved: sender.approved,
        news: sender.news,
        blocked: sender.blocked,
        spam: sender.spam,
    }
}

/// Unblocks a blocked sender, their threads back where they go (`Store::set_sender_blocked`) and
/// what was held out of a thread back in it, noting what moved in `revert`. Returns what moved.
fn unblock(store: &Store, sender: &Sender, revert: &mut Vec<Revert>) -> Result<Vec<Refiled>> {
    if !sender.blocked {
        return Ok(Vec::new());
    }
    unblock_contact(store, sender.contact_id, revert)
}

/// Unblocks contact `id` (`unblock`), noting what moved in `revert`. Returns what moved.
fn unblock_contact(store: &Store, id: ContactId, revert: &mut Vec<Revert>) -> Result<Vec<Refiled>> {
    let refiled = store.set_sender_blocked(id, false)?;
    for refiled in &refiled {
        if let Refiled::PutBack(back) = refiled {
            log_put_back(back);
        }
        undo_refiled(refiled.clone(), revert);
    }
    Ok(refiled)
}

/// What puts back what a sender change (or a message held out, or put back) moved.
fn undo_refiled(refiled: Refiled, revert: &mut Vec<Revert>) {
    match refiled {
        Refiled::Moved(id, state) => revert.push(Revert::Thread { id, state }),
        Refiled::HeldOut(out) => revert.push(Revert::Rejoin {
            emails: out.emails,
            into: out.of,
        }),
        // Reverted in reverse: held out again first, then the thread back where it was.
        Refiled::PutBack(back) => {
            revert.push(Revert::Thread {
                id: back.into,
                state: back.before,
            });
            revert.push(Revert::HoldOut {
                held: back.held,
                emails: back.emails,
                state: back.state,
            });
        }
    }
}

/// `held email N out of its thread into MAILBOX`, each.
fn log_held_out(out: &HeldOut, to: Mailbox) {
    for id in &out.emails {
        log::info!("held email {id} out of its thread into {}", log_name(to));
    }
}

/// `put email N back in its thread, in MAILBOX`, each.
fn log_put_back(back: &PutBack) {
    let place = back.to.map_or("no drawer", log_name);
    for id in &back.emails {
        log::info!("put email {id} back in its thread, in {place}");
    }
}

/// A mailbox as the log says it: Spam is `spam`, as it's called.
fn log_name(mailbox: Mailbox) -> &'static str {
    match mailbox {
        Mailbox::Junk => "spam",
        mailbox => mailbox.code(),
    }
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

    /// Where a message is (`Role::mailbox_in`: mine in Sent or Drafts, or the Trash).
    fn place(store: &Store, id: EmailId) -> Mailbox {
        store.email(id).unwrap().unwrap().mailbox
    }

    fn seen(store: &Store, id: EmailId) -> bool {
        store.email(id).unwrap().unwrap().seen
    }

    /// Where a message's thread is.
    fn thread_state(store: &Store, id: EmailId) -> ThreadState {
        store
            .thread_state(store.thread_of(id).unwrap().unwrap())
            .unwrap()
            .unwrap()
    }

    /// Each of a thread's messages: where it is, and whether it's read.
    fn states(store: &Store, thread: &[EmailSummary]) -> Vec<(Mailbox, bool)> {
        thread
            .iter()
            .map(|email| (place(store, email.id), seen(store, email.id)))
            .collect()
    }

    /// A message come in from `from`, `minutes` from now: where its sender's mail goes.
    fn come_in(store: &Store, from: (&str, &str), subject: &str, minutes: i64) -> EmailId {
        store
            .insert_incoming(&crate::store::Incoming {
                mailbox: Mailbox::Inbox,
                thread: None,
                seen: false,
                from: Address::new(from.0, from.1),
                reply_to: "",
                to: "me@example.com",
                cc: "",
                subject,
                text: "Hello.",
                html: "",
                format: Default::default(),
                remote_images: 0,
                received_at: chrono::Utc::now() + chrono::Duration::minutes(minutes),
                jmap_id: None,
                bcc: "",
                message_id: None,
                references: "",
            })
            .unwrap()
    }

    fn contract(store: &Store) -> EmailId {
        first(store, Mailbox::Inbox, |email| {
            email.subject == "Contract for the redesign"
        })
    }

    #[test]
    fn spam_and_blocking_ask_first_about_an_approved_sender_news_and_the_trash_about_anyone() {
        let store = store();
        let approved = contract(&store);
        let new = first(&store, Mailbox::Inbox, |email| {
            email.subject == "Partnership opportunity"
        });
        let asks = |action, id| asks_first(&store, action, id).unwrap().map(|(ask, _)| ask);
        assert_eq!(asks(MailAction::Spam, approved), Some(Ask::Spam));
        assert_eq!(asks(MailAction::Block, approved), Some(Ask::Block));
        assert_eq!(asks(MailAction::News, approved), Some(Ask::News));
        // A new sender's: straight to spam or Blocked; News asks all the same.
        assert_eq!(asks(MailAction::Spam, new), None);
        assert_eq!(asks(MailAction::Block, new), None);
        assert_eq!(asks(MailAction::News, new), Some(Ask::News));
        // The Trash, anyone's, mine too; not what's there. A draft is discarded.
        assert_eq!(asks(MailAction::Delete, approved), Some(Ask::Trash));
        assert_eq!(asks(MailAction::Delete, new), Some(Ask::Trash));
        let sent = first(&store, Mailbox::Sent, |_| true);
        assert_eq!(asks(MailAction::Delete, sent), Some(Ask::Trash));
        let draft = first(&store, Mailbox::Drafts, |_| true);
        assert_eq!(asks(MailAction::Delete, draft), Some(Ask::Discard));
        // With mail for the Trash, drafts go along: it's the Trash that's asked about.
        let both = any_asks_first(&store, MailAction::Delete, &[draft, sent]).unwrap();
        assert_eq!(both.map(|(ask, _)| ask), Some(Ask::Trash));
        let drafts = any_asks_first(&store, MailAction::Delete, &[draft]).unwrap();
        assert_eq!(drafts.map(|(ask, _)| ask), Some(Ask::Discard));
        let (ask, sender) = asks_first(&store, MailAction::Delete, new)
            .unwrap()
            .unwrap();
        assert_eq!(
            ask.what(new, &sender),
            format!("moving email {new} to trash")
        );
        apply(&store, MailAction::Delete, new).unwrap().unwrap();
        assert_eq!(asks(MailAction::Delete, new), None);
        // The rest never ask.
        for action in [
            MailAction::Archive,
            MailAction::GetBackTo,
            MailAction::SortThrough,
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
        let (ask, sender) = asks_first(&store, MailAction::Block, approved)
            .unwrap()
            .unwrap();
        assert_eq!(
            ask.what(approved, &sender),
            format!("blocking sender {}", sender.email)
        );
    }

    #[test]
    fn archive_and_undo() {
        let store = store();
        let id = first(&store, Mailbox::Inbox, |email| {
            !email.seen && store.thread(email.id).unwrap().len() == 1
        });
        let done = apply(&store, MailAction::Archive, id).unwrap().unwrap();
        assert!(done.moved());
        assert_eq!(
            (place(&store, id), seen(&store, id)),
            (Mailbox::Archive, true)
        );
        assert_eq!(
            store.pending_changes(id).unwrap(),
            ["mailbox=archive", "seen=1"]
        );
        revert(&store, &done).unwrap();
        assert_eq!(
            (place(&store, id), seen(&store, id)),
            (Mailbox::Inbox, false)
        );
        // In the archive, archiving does nothing (it doesn't go back to the inbox): s takes it
        // out.
        apply(&store, MailAction::Archive, id).unwrap().unwrap();
        assert!(apply(&store, MailAction::Archive, id).unwrap().is_none());
        assert_eq!(place(&store, id), Mailbox::Archive);
        apply(&store, MailAction::SortThrough, id).unwrap().unwrap();
        assert_eq!(place(&store, id), Mailbox::Inbox);
    }

    #[test]
    fn a_thread_is_in_one_place_and_archived_whole_from_any_of_its_messages() {
        let store = store();
        let contract = contract(&store);
        let thread = store.thread(contract).unwrap();
        // The proposal, my reply, the contract: in Sort through, all of it but mine (in Sent).
        let places: Vec<Mailbox> = thread.iter().map(|email| email.mailbox).collect();
        assert_eq!(places, [Mailbox::Inbox, Mailbox::Sent, Mailbox::Inbox]);
        let before = states(&store, &thread);
        let mine = thread[1].id;
        let done = apply(&store, MailAction::Archive, mine).unwrap().unwrap();
        assert_eq!((done.email_id, done.to), (mine, Some(Mailbox::Archive)));
        assert_eq!(
            states(&store, &thread),
            [
                (Mailbox::Archive, true),
                (Mailbox::Sent, true),
                (Mailbox::Archive, true)
            ]
        );
        assert_eq!(
            thread_state(&store, mine),
            ThreadState::at(Mailbox::Archive)
        );
        // Mine stays in Sent: nothing for the server to move.
        assert!(
            !store
                .pending_changes(mine)
                .unwrap()
                .iter()
                .any(|change| change.starts_with("mailbox="))
        );
        // All of it archived: again, from any of its messages, it does nothing.
        for email in &thread {
            assert!(
                apply(&store, MailAction::Archive, email.id)
                    .unwrap()
                    .is_none()
            );
        }
        revert(&store, &done).unwrap();
        assert_eq!(states(&store, &thread), before);
        assert_eq!(thread_state(&store, mine), ThreadState::at(Mailbox::Inbox));
    }

    #[test]
    fn d_and_s_move_a_thread_whole_to_get_back_to_and_back_to_sort_through() {
        let store = store();
        let contract = contract(&store);
        let thread = store.thread(contract).unwrap();
        let (proposal, mine) = (thread[0].id, thread[1].id);
        let before = states(&store, &thread);
        let later = apply(&store, MailAction::GetBackTo, contract)
            .unwrap()
            .unwrap();
        assert_eq!(later.to, Some(Mailbox::Later));
        assert_eq!(later.label, "Moved to Get back to");
        assert_eq!(later.email_id, contract);
        // The contract unread as it was, the proposal with it; mine stays in Sent.
        assert_eq!(
            (place(&store, contract), seen(&store, contract)),
            (Mailbox::Later, false)
        );
        assert_eq!(place(&store, proposal), Mailbox::Later);
        assert_eq!(place(&store, mine), Mailbox::Sent);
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
        assert_eq!(place(&store, contract), Mailbox::Archive);
        assert_eq!(place(&store, proposal), Mailbox::Archive);
        revert(&store, &archived).unwrap();
        // s puts it back in the inbox, to sort through, from any of its messages.
        let sorted = apply(&store, MailAction::SortThrough, mine)
            .unwrap()
            .unwrap();
        assert_eq!(sorted.to, Some(Mailbox::Inbox));
        assert_eq!(sorted.label, "Moved to Sort through");
        assert_eq!(place(&store, contract), Mailbox::Inbox);
        assert!(!seen(&store, contract));
        assert_eq!(place(&store, proposal), Mailbox::Inbox);
        assert_eq!(place(&store, mine), Mailbox::Sent);
        revert(&store, &sorted).unwrap();
        revert(&store, &later).unwrap();
        assert_eq!(states(&store, &thread), before);
        // A draft isn't moved.
        let draft = first(&store, Mailbox::Drafts, |_| true);
        assert!(
            apply(&store, MailAction::GetBackTo, draft)
                .unwrap()
                .is_none()
        );
        // What's in the Trash goes where it's sent, out of it.
        let trashed = first(&store, Mailbox::Trash, |email| !email.is_outgoing());
        for (action, to) in [
            (MailAction::SortThrough, Mailbox::Inbox),
            (MailAction::GetBackTo, Mailbox::Later),
            (MailAction::Archive, Mailbox::Archive),
        ] {
            let done = apply(&store, action, trashed).unwrap().unwrap();
            assert_eq!((done.email_id, done.to), (trashed, Some(to)), "{action:?}");
            assert_eq!(place(&store, trashed), to, "{action:?}");
            assert_eq!(
                store.pending_changes(trashed).unwrap().last().unwrap(),
                &format!("mailbox={}", to.code()),
                "{action:?}"
            );
            revert(&store, &done).unwrap();
            assert_eq!(place(&store, trashed), Mailbox::Trash, "{action:?}");
        }
    }

    #[test]
    fn delete_takes_the_whole_thread_to_the_trash_mine_too_and_s_takes_it_out() {
        let store = store();
        let contract = contract(&store);
        let thread = store.thread(contract).unwrap();
        let mine = thread[1].id;
        let before = states(&store, &thread);
        let sent_before = store.count(Mailbox::Sent).unwrap();
        let deleted = apply(&store, MailAction::Delete, contract)
            .unwrap()
            .unwrap();
        assert_eq!(deleted.to, Some(Mailbox::Trash));
        assert!(
            states(&store, &thread)
                .iter()
                .all(|(mailbox, _)| *mailbox == Mailbox::Trash)
        );
        // Out of Sent until it's put back; the server hears of mine too.
        assert_eq!(store.count(Mailbox::Sent).unwrap(), sent_before - 1);
        assert_eq!(
            store.pending_changes(mine).unwrap().last().unwrap(),
            "mailbox=trash"
        );
        // s, from mine: the thread to Sort through, mine in Sent again.
        let out = apply(&store, MailAction::SortThrough, mine)
            .unwrap()
            .unwrap();
        assert_eq!(
            (out.to, out.label.as_ref()),
            (Some(Mailbox::Inbox), "Moved to Sort through")
        );
        assert_eq!(states(&store, &thread), before);
        assert_eq!(
            store.pending_changes(mine).unwrap().last().unwrap(),
            "mailbox=sent"
        );
        // The Trash emptied, it'd all go: undone, it's back.
        revert(&store, &out).unwrap();
        revert(&store, &deleted).unwrap();
        assert_eq!(states(&store, &thread), before);
    }

    #[test]
    fn a_thread_of_only_mine_is_in_no_drawer_and_can_be_put_in_one() {
        let store = store();
        let mine = first(&store, Mailbox::Sent, |email| {
            store.thread(email.id).unwrap().len() == 1
        });
        assert_eq!(thread_state(&store, mine).mailbox, None);
        // d: waiting on an answer, in Get back to, and still in Sent.
        let later = apply(&store, MailAction::GetBackTo, mine).unwrap().unwrap();
        assert_eq!(later.to, Some(Mailbox::Later));
        assert_eq!(thread_state(&store, mine), ThreadState::at(Mailbox::Later));
        assert_eq!(place(&store, mine), Mailbox::Sent);
        let listed = |mailbox| {
            store
                .emails(mailbox, 100)
                .unwrap()
                .iter()
                .any(|email| email.id == mine)
        };
        assert!(
            !listed(Mailbox::Later),
            "a list of messages has mine in Sent"
        );
        assert!(listed(Mailbox::Sent));
        // Deleted and put back: where it was, in Get back to.
        apply(&store, MailAction::Delete, mine).unwrap().unwrap();
        assert!(!listed(Mailbox::Sent));
        let back = apply(&store, MailAction::SortThrough, mine)
            .unwrap()
            .unwrap();
        assert_eq!(back.label, "Put back in Get back to");
        assert_eq!(back.to, Some(Mailbox::Later));
        assert_eq!(thread_state(&store, mine), ThreadState::at(Mailbox::Later));
        assert!(listed(Mailbox::Sent));
        // a: archived.
        apply(&store, MailAction::Archive, mine).unwrap().unwrap();
        assert_eq!(
            thread_state(&store, mine),
            ThreadState::at(Mailbox::Archive)
        );
        // Nobody to block nor mark as spam.
        assert!(apply(&store, MailAction::Spam, mine).unwrap().is_none());
        assert!(apply(&store, MailAction::Block, mine).unwrap().is_none());
    }

    #[test]
    fn a_s_and_d_sort_news_into_news_s_drawers_and_mail_into_the_inbox_s() {
        let store = store();
        let id = first(&store, Mailbox::News, |_| true);
        let before = (thread_state(&store, id), seen(&store, id));
        assert!(!before.1, "unread");
        // In the latest news, s does nothing; d puts it in Read later, as it was.
        assert!(
            apply(&store, MailAction::SortThrough, id)
                .unwrap()
                .is_none()
        );
        let later = apply(&store, MailAction::GetBackTo, id).unwrap().unwrap();
        assert_eq!(
            (later.to, later.label.as_ref()),
            (Some(Mailbox::ReadLater), "Moved to Read later")
        );
        assert!(later.moved());
        assert_eq!(place(&store, id), Mailbox::ReadLater);
        assert!(!seen(&store, id));
        assert!(apply(&store, MailAction::GetBackTo, id).unwrap().is_none());
        // a: News's archive, read; s: back in the latest news.
        let archived = apply(&store, MailAction::Archive, id).unwrap().unwrap();
        assert_eq!(archived.to, Some(Mailbox::NewsArchive));
        assert_eq!(place(&store, id), Mailbox::NewsArchive);
        assert!(seen(&store, id));
        assert!(apply(&store, MailAction::Archive, id).unwrap().is_none());
        let latest = apply(&store, MailAction::SortThrough, id).unwrap().unwrap();
        assert_eq!(
            (latest.to, latest.label.as_ref()),
            (Some(Mailbox::News), "Moved to Latest news")
        );
        assert_eq!(
            store.pending_changes(id).unwrap(),
            ["seen=1", "mailbox=news"]
        );
        for done in [&latest, &archived, &later] {
            revert(&store, done).unwrap();
        }
        assert_eq!((thread_state(&store, id), seen(&store, id)), before);
        // Deleted from News, they sort it back into News's drawers from the Trash.
        let deleted = apply(&store, MailAction::Delete, id).unwrap().unwrap();
        let back = apply(&store, MailAction::SortThrough, id).unwrap().unwrap();
        assert_eq!(back.to, Some(Mailbox::News));
        revert(&store, &back).unwrap();
        let later = apply(&store, MailAction::GetBackTo, id).unwrap().unwrap();
        assert_eq!(later.to, Some(Mailbox::ReadLater));
        revert(&store, &later).unwrap();
        revert(&store, &deleted).unwrap();
        // From the Inbox's, the Inbox's: Get back to, the archive, and from the Trash, Sort
        // through.
        let inbox = first(&store, Mailbox::Inbox, |_| true);
        let moved = apply(&store, MailAction::GetBackTo, inbox)
            .unwrap()
            .unwrap();
        assert_eq!(moved.to, Some(Mailbox::Later));
        let archived = apply(&store, MailAction::Archive, inbox).unwrap().unwrap();
        assert_eq!(archived.to, Some(Mailbox::Archive));
        apply(&store, MailAction::Delete, inbox).unwrap().unwrap();
        let back = apply(&store, MailAction::SortThrough, inbox)
            .unwrap()
            .unwrap();
        assert_eq!(back.to, Some(Mailbox::Inbox));
    }

    #[test]
    fn shift_n_on_news_takes_its_sender_out_of_the_news_and_blocking_keeps_read_later() {
        let store = store();
        let id = first(&store, Mailbox::News, |_| true);
        let address = store.email(id).unwrap().unwrap().from.email;
        let in_news = |store: &Store| store.sender(&address).unwrap().unwrap().news;
        assert!(in_news(&store));
        // Asked, as moving them in is: out of the news, its thread in the latest news to Sort
        // through.
        let (ask, sender) = asks_first(&store, MailAction::News, id).unwrap().unwrap();
        assert_eq!(ask, Ask::OutOfNews);
        assert_eq!(
            ask.what(id, &sender),
            format!("moving sender {address} to inbox")
        );
        let out = apply(&store, MailAction::OutOfNews, id).unwrap().unwrap();
        assert_eq!(out.label, format!("{address} goes to the Inbox now"));
        assert_eq!(out.to, Some(Mailbox::Inbox));
        assert_eq!(place(&store, id), Mailbox::Inbox);
        assert!(!in_news(&store));
        revert(&store, &out).unwrap();
        assert_eq!(place(&store, id), Mailbox::News);
        assert!(in_news(&store));
        // In Read later, it stays there, its sender out of the news all the same.
        let later = apply(&store, MailAction::GetBackTo, id).unwrap().unwrap();
        let out = apply(&store, MailAction::OutOfNews, id).unwrap().unwrap();
        assert_eq!(out.to, None);
        assert_eq!(place(&store, id), Mailbox::ReadLater);
        assert!(!in_news(&store));
        revert(&store, &out).unwrap();
        assert!(in_news(&store));
        // Blocked, it's in Blocked, out of the news, and back in Read later as they're let in.
        let blocked = apply(&store, MailAction::Block, id).unwrap().unwrap();
        assert_eq!(place(&store, id), Mailbox::Blocked);
        assert_eq!(
            thread_state(&store, id).blocked_from,
            Some(Mailbox::ReadLater)
        );
        assert!(!in_news(&store));
        let approved = apply(&store, MailAction::ApproveSender, id)
            .unwrap()
            .unwrap();
        assert_eq!(approved.to, Some(Mailbox::ReadLater));
        revert(&store, &approved).unwrap();
        revert(&store, &blocked).unwrap();
        revert(&store, &later).unwrap();
        assert_eq!(place(&store, id), Mailbox::News);
        assert!(in_news(&store));
    }

    #[test]
    fn spam_and_out_of_it() {
        let store = store();
        let id = first(&store, Mailbox::Junk, |_| true);
        // In Spam, x does nothing; s takes it out, to the inbox.
        assert!(apply(&store, MailAction::Spam, id).unwrap().is_none());
        assert_eq!(place(&store, id), Mailbox::Junk);
        let out = apply(&store, MailAction::SortThrough, id).unwrap().unwrap();
        assert_eq!(out.to, Some(Mailbox::Inbox));
        assert_eq!(place(&store, id), Mailbox::Inbox);
        apply(&store, MailAction::Spam, id).unwrap().unwrap();
        assert_eq!(place(&store, id), Mailbox::Junk);
        assert_eq!(
            store.pending_changes(id).unwrap().last().unwrap(),
            "mailbox=junk"
        );
        // From the Trash too, but not mine.
        let trashed = first(&store, Mailbox::Trash, |email| !email.is_outgoing());
        apply(&store, MailAction::Spam, trashed).unwrap().unwrap();
        assert_eq!(place(&store, trashed), Mailbox::Junk);
        let draft = first(&store, Mailbox::Drafts, |_| true);
        let discarded = first(&store, Mailbox::Trash, |email| email.is_outgoing());
        for mine in [draft, discarded] {
            assert!(apply(&store, MailAction::Spam, mine).unwrap().is_none());
        }
    }

    #[test]
    fn news_moves_a_senders_threads_and_undo_moves_them_back() {
        let store = store();
        let maria = |store: &Store, mailbox| {
            store
                .emails(mailbox, 100)
                .unwrap()
                .iter()
                .filter(|email| email.from.email == "maria@acme-design.com")
                .count()
        };
        let in_inbox = maria(&store, Mailbox::Inbox);
        assert!(
            in_inbox >= 2,
            "the proposal and the contract, in one thread"
        );
        let id = contract(&store);
        let done = apply(&store, MailAction::News, id).unwrap().unwrap();
        assert_eq!(done.to, Some(Mailbox::News));
        assert_eq!(maria(&store, Mailbox::Inbox), 0);
        assert_eq!(place(&store, id), Mailbox::News);

        revert(&store, &done).unwrap();
        assert_eq!(place(&store, id), Mailbox::Inbox);
        assert_eq!(maria(&store, Mailbox::Inbox), in_inbox);
        let sender = store.sender("maria@acme-design.com").unwrap().unwrap();
        assert!(!sender.news);
    }

    #[test]
    fn a_thread_that_isnt_all_theirs_stays_where_it_is_when_a_sender_moves() {
        let store = store();
        // The roadmap: Sarah's, and mine in it: hers. Make it someone else's too.
        let roadmap = first(&store, Mailbox::Archive, |email| {
            email.subject == "Roadmap for 2027"
        });
        let thread = store.thread(roadmap).unwrap();
        assert!(thread.iter().any(|email| email.is_outgoing()));
        let sarah = "sarah@millerlabs.io";
        let theirs = |store: &Store| {
            store
                .emails(Mailbox::Archive, 300)
                .unwrap()
                .iter()
                .any(|email| email.id == roadmap)
        };
        // Blocked from her Q4 numbers in the inbox: the roadmap, in the archive, goes to Blocked
        // with her, and back to the archive as she's let in (⌘Z, here).
        let q4 = first(&store, Mailbox::Inbox, |email| {
            email.subject == "Q4 numbers"
        });
        let blocked = apply(&store, MailAction::Block, q4).unwrap().unwrap();
        assert!(!theirs(&store));
        assert_eq!(place(&store, roadmap), Mailbox::Blocked);
        // q on mine in it (its row's message) lets her in: back to the archive.
        let mine = thread.iter().find(|email| email.is_outgoing()).unwrap().id;
        let approved = apply(&store, MailAction::ApproveSender, mine)
            .unwrap()
            .unwrap();
        assert_eq!(approved.to, Some(Mailbox::Archive));
        assert!(theirs(&store));
        revert(&store, &approved).unwrap();
        assert!(!theirs(&store));
        revert(&store, &blocked).unwrap();
        assert!(theirs(&store));
        // In the inbox, all of it hers: it goes to Blocked with her.
        apply(&store, MailAction::SortThrough, roadmap)
            .unwrap()
            .unwrap();
        let blocked = apply(&store, MailAction::Block, q4).unwrap().unwrap();
        assert_eq!(place(&store, roadmap), Mailbox::Blocked);
        revert(&store, &blocked).unwrap();
        assert_eq!(place(&store, roadmap), Mailbox::Inbox);
        // Someone else's mail in it too: nobody's to move. Hers are held out of it into Blocked,
        // the thread staying where it is, mine in it; ⌘Z puts them back.
        let other = store
            .insert_incoming(&crate::store::Incoming {
                mailbox: Mailbox::Inbox,
                thread: Some(thread[0].thread_id),
                seen: false,
                from: crate::address::Address::new("Tom", "tom@millerlabs.io"),
                reply_to: "",
                to: "Me <me@example.com>",
                cc: "",
                subject: "Re: Roadmap for 2027",
                text: "Me too.",
                html: "",
                format: Default::default(),
                remote_images: 0,
                received_at: chrono::Utc::now(),
                jmap_id: None,
                bcc: "",
                message_id: None,
                references: "",
            })
            .unwrap();
        let roadmap_thread = thread[0].thread_id;
        assert_eq!(store.thread_of(other).unwrap(), Some(roadmap_thread));
        let blocked = apply(&store, MailAction::Block, q4).unwrap().unwrap();
        assert!(store.sender(sarah).unwrap().unwrap().blocked);
        assert_eq!(place(&store, other), Mailbox::Inbox);
        let hers: Vec<EmailId> = thread
            .iter()
            .filter(|email| !email.is_outgoing())
            .map(|email| email.id)
            .collect();
        assert_eq!(hers.len(), 2);
        let held = store.email(roadmap).unwrap().unwrap();
        assert_eq!(held.held_out_of, Some(roadmap_thread));
        assert_eq!(held.mailbox, Mailbox::Blocked);
        assert_eq!(
            store.thread(roadmap).unwrap().len(),
            2,
            "hers, together, out of it"
        );
        let mine = thread.iter().find(|email| email.is_outgoing()).unwrap();
        assert_eq!(store.thread_of(mine.id).unwrap(), Some(roadmap_thread));
        assert_eq!(
            store.pending_changes(roadmap).unwrap().last().unwrap(),
            "mailbox=blocked"
        );
        revert(&store, &blocked).unwrap();
        for &id in &hers {
            assert_eq!(store.thread_of(id).unwrap(), Some(roadmap_thread));
            assert_eq!(place(&store, id), Mailbox::Inbox);
        }
        assert_eq!(store.thread(other).unwrap().len(), 4);
        // Blocked again, q on hers in Blocked lets her in: back in the thread; ⌘Z, out again.
        apply(&store, MailAction::Block, q4).unwrap().unwrap();
        let approved = apply(&store, MailAction::ApproveSender, roadmap)
            .unwrap()
            .unwrap();
        assert_eq!(
            (approved.thread_id, approved.to),
            (roadmap_thread, Some(Mailbox::Inbox))
        );
        for &id in &hers {
            assert_eq!(store.thread_of(id).unwrap(), Some(roadmap_thread));
        }
        revert(&store, &approved).unwrap();
        assert_eq!(place(&store, roadmap), Mailbox::Blocked);
        assert_eq!(store.thread(roadmap).unwrap().len(), 2);
        assert!(store.sender(sarah).unwrap().unwrap().blocked);
    }

    #[test]
    fn s_puts_a_message_held_out_back_in_its_thread_and_x_holds_it_out_again() {
        let store = store();
        let contract = contract(&store);
        let thread = store.thread_of(contract).unwrap().unwrap();
        // The lookalike's invoice, written in Maria's thread, is held out of it in Spam.
        let invoice = first(&store, Mailbox::Junk, |email| {
            email.subject == "Invoice overdue - action required"
        });
        let held = store.email(invoice).unwrap().unwrap();
        assert_eq!(held.held_out_of, Some(thread));
        // The thread archived meanwhile: s puts it back in it, which comes to Sort through.
        apply(&store, MailAction::Archive, contract)
            .unwrap()
            .unwrap();
        let back = apply(&store, MailAction::SortThrough, invoice)
            .unwrap()
            .unwrap();
        assert_eq!(
            (back.thread_id, back.to, back.held_out),
            (thread, Some(Mailbox::Inbox), false)
        );
        assert_eq!(store.thread_of(invoice).unwrap(), Some(thread));
        assert_eq!(store.thread_state(held.thread_id).unwrap(), None);
        assert_eq!(
            [place(&store, invoice), place(&store, contract)],
            [Mailbox::Inbox, Mailbox::Inbox]
        );
        assert_eq!(
            store.pending_changes(invoice).unwrap().last().unwrap(),
            "mailbox=inbox"
        );
        // ⌘Z: held out again, on the thread it was on, the thread archived again.
        revert(&store, &back).unwrap();
        assert_eq!(store.thread_of(invoice).unwrap(), Some(held.thread_id));
        let again = store.email(invoice).unwrap().unwrap();
        assert_eq!(
            (again.mailbox, again.held_out_of),
            (Mailbox::Junk, Some(thread))
        );
        assert_eq!(place(&store, contract), Mailbox::Archive);
        // Back in it, x holds it out into Spam again, the thread staying where it is.
        apply(&store, MailAction::SortThrough, invoice)
            .unwrap()
            .unwrap();
        let spam = apply(&store, MailAction::Spam, invoice).unwrap().unwrap();
        assert_eq!((spam.to, spam.held_out), (Some(Mailbox::Junk), true));
        assert_ne!(spam.thread_id, thread);
        assert_eq!(place(&store, invoice), Mailbox::Junk);
        assert_eq!(place(&store, contract), Mailbox::Inbox);
        assert_eq!(store.thread(contract).unwrap().len(), 3);
        // ⌘Z: back in it.
        revert(&store, &spam).unwrap();
        assert_eq!(store.thread_of(invoice).unwrap(), Some(thread));
        assert_eq!(store.thread(contract).unwrap().len(), 4);
        // ⌫ takes the whole thread to the Trash, the lookalike's too; held out into the Trash on
        // its own instead, s puts it back.
        let spam = apply(&store, MailAction::Spam, invoice).unwrap().unwrap();
        apply(&store, MailAction::Delete, invoice).unwrap().unwrap();
        assert_eq!(place(&store, invoice), Mailbox::Trash);
        assert_eq!(place(&store, contract), Mailbox::Inbox);
        apply(&store, MailAction::SortThrough, invoice)
            .unwrap()
            .unwrap();
        assert_eq!(store.thread_of(invoice).unwrap(), Some(thread));
        assert_ne!(spam.thread_id, thread);
    }

    #[test]
    fn q_in_spam_is_not_spam_its_sender_as_they_were() {
        let store = store();
        let prize = first(&store, Mailbox::Junk, |email| {
            email.subject == "You have won €1,000,000"
        });
        let sender = |store: &Store| store.sender_of(prize).unwrap().unwrap();
        assert!(!sender(&store).approved);
        // Come in as spam: out to Sort through, a new sender still.
        let out = apply(&store, MailAction::ApproveSender, prize)
            .unwrap()
            .unwrap();
        assert_eq!(
            (out.label.as_ref(), out.to),
            ("Not spam", Some(Mailbox::Inbox))
        );
        assert_eq!(place(&store, prize), Mailbox::Inbox);
        assert!(!sender(&store).approved);
        assert_eq!(
            store.pending_changes(prize).unwrap().last().unwrap(),
            "mailbox=inbox"
        );
        // ⌘Z: back in Spam.
        revert(&store, &out).unwrap();
        assert_eq!(thread_state(&store, prize), ThreadState::at(Mailbox::Junk));
        // Approved already (x on their mail since), q takes it out the same, and they stay
        // approved; out of Spam, q has nothing more to do.
        store
            .set_sender_approved(sender(&store).contact_id, true)
            .unwrap();
        let out = apply(&store, MailAction::ApproveSender, prize)
            .unwrap()
            .unwrap();
        assert_eq!(
            (out.to, place(&store, prize)),
            (Some(Mailbox::Inbox), Mailbox::Inbox)
        );
        assert!(sender(&store).approved);
        assert!(
            apply(&store, MailAction::ApproveSender, prize)
                .unwrap()
                .is_none()
        );
        // A newsletter's sender's, come in as spam: out to the latest news, where theirs goes.
        revert(&store, &out).unwrap();
        store
            .set_sender_flags(sender(&store).contact_id, false, true, false)
            .unwrap();
        let out = apply(&store, MailAction::ApproveSender, prize)
            .unwrap()
            .unwrap();
        assert_eq!(
            (out.to, place(&store, prize)),
            (Some(Mailbox::News), Mailbox::News)
        );
        assert!(!sender(&store).approved);
    }

    #[test]
    fn a_new_sender_s_mail_marked_spam_makes_them_a_spammer_till_it_s_not_spam() {
        let store = store();
        let status = |store: &Store, id: EmailId| {
            let sender = store.sender_of(id).unwrap().unwrap();
            store.contact(sender.contact_id).unwrap().unwrap().status()
        };
        // Come in as spam from a new sender: a spammer, in Spammers rather than New senders.
        let prize = first(&store, Mailbox::Junk, |email| {
            email.subject == "You have won €1,000,000"
        });
        assert_eq!(status(&store, prize), ContactStatus::Spammer);
        // Not spam (`q`, or `s` out to Sort through): a new sender again. ⌘Z: a spammer.
        for action in [MailAction::ApproveSender, MailAction::SortThrough] {
            let out = apply(&store, action, prize).unwrap().unwrap();
            assert_eq!(place(&store, prize), Mailbox::Inbox);
            assert_eq!(status(&store, prize), ContactStatus::New, "{action:?}");
            revert(&store, &out).unwrap();
            assert_eq!(status(&store, prize), ContactStatus::Spammer, "{action:?}");
        }
        // Deleted from Spam, still one; blocked, they're blocked, and no spammer once let in.
        let out = apply(&store, MailAction::Delete, prize).unwrap().unwrap();
        assert_eq!(status(&store, prize), ContactStatus::Spammer);
        revert(&store, &out).unwrap();
        let out = apply(&store, MailAction::Block, prize).unwrap().unwrap();
        assert_eq!(status(&store, prize), ContactStatus::Blocked);
        revert(&store, &out).unwrap();
        assert_eq!(status(&store, prize), ContactStatus::Spammer);
        // A new sender's mail in Sort through marked spam (`x`): a spammer; ⌘Z, new again.
        let new_sender = |email: &EmailSummary| {
            (store.sender_of(email.id).unwrap())
                .is_some_and(|sender| !sender.approved && !sender.blocked && !sender.spam)
        };
        let hello = first(&store, Mailbox::Inbox, new_sender);
        let out = apply(&store, MailAction::Spam, hello).unwrap().unwrap();
        assert_eq!(status(&store, hello), ContactStatus::Spammer);
        revert(&store, &out).unwrap();
        assert_eq!(status(&store, hello), ContactStatus::New);
        // An approved sender's stays approved.
        let approved = |email: &EmailSummary| {
            (store.sender_of(email.id).unwrap()).is_some_and(|sender| sender.approved)
        };
        let known = first(&store, Mailbox::Inbox, approved);
        apply(&store, MailAction::Spam, known).unwrap().unwrap();
        assert_eq!(status(&store, known), ContactStatus::Known);
        // Approved, or made a new sender again in Contacts: no spammer; ⌘Z, one again.
        let spammer = store.sender_of(prize).unwrap().unwrap().contact_id;
        for to in [ContactStatus::Known, ContactStatus::New] {
            let moved = move_contact(&store, spammer, to).unwrap().unwrap();
            assert_eq!(status(&store, prize), to);
            revert_all(&store, &moved.revert).unwrap();
            assert_eq!(status(&store, prize), ContactStatus::Spammer);
        }
        // Nothing moves a contact to Spammers but their mail.
        assert!(
            move_contact(&store, spammer, ContactStatus::Spammer)
                .unwrap()
                .is_none()
        );
        let new_contact = store.sender_of(hello).unwrap().unwrap().contact_id;
        assert!(
            move_contact(&store, new_contact, ContactStatus::Spammer)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn x_on_a_new_sender_s_mail_takes_the_rest_of_theirs_in_sort_through_to_spam() {
        let store = store();
        let from_prince = |subject: &str, minutes: i64| {
            come_in(
                &store,
                ("Prince", "prince@crypto.example"),
                subject,
                minutes,
            )
        };
        let offer = from_prince("Royal offer", 0);
        let reminder = from_prince("Royal reminder", 1);
        let status = |store: &Store| {
            let sender = store.sender_of(offer).unwrap().unwrap();
            store.contact(sender.contact_id).unwrap().unwrap().status()
        };
        // `x` on one: a spammer, and the other goes to Spam with it. ⌘Z: both back, new again.
        let done = apply(&store, MailAction::Spam, offer).unwrap().unwrap();
        assert_eq!(status(&store), ContactStatus::Spammer);
        assert_eq!(place(&store, offer), Mailbox::Junk);
        assert_eq!(place(&store, reminder), Mailbox::Junk);
        revert(&store, &done).unwrap();
        assert_eq!(status(&store), ContactStatus::New);
        assert_eq!(place(&store, offer), Mailbox::Inbox);
        assert_eq!(place(&store, reminder), Mailbox::Inbox);
        assert_eq!(
            store.pending_changes(reminder).unwrap().last().unwrap(),
            "mailbox=inbox"
        );
        // Both marked, `x`: the first takes the other along, which has nothing left to do.
        let both = apply_all(&store, MailAction::Spam, &[offer, reminder]).unwrap();
        assert!(matches!(
            both[..],
            [(_, Outcome::Done(_)), (_, Outcome::Along)]
        ));
        assert_eq!(place(&store, reminder), Mailbox::Junk);
        // Their next comes in to Spam. Not spam (`q`) on it: Sort through, and no spammer, so
        // the one after stays there.
        let again = from_prince("Royal again", 2);
        assert_eq!(place(&store, again), Mailbox::Junk);
        apply(&store, MailAction::ApproveSender, again)
            .unwrap()
            .unwrap();
        assert_eq!(place(&store, again), Mailbox::Inbox);
        assert_eq!(status(&store), ContactStatus::New);
        assert_eq!(place(&store, from_prince("Royal later", 3)), Mailbox::Inbox);
    }

    #[test]
    fn q_on_my_reply_in_a_new_sender_s_thread_approves_them() {
        let store = store();
        // A new sender's message in Sort through, and my reply to it: the newest, the row's once
        // the thread's read.
        let theirs = first(&store, Mailbox::Inbox, |email| !email.sender_approved);
        let thread = store.thread_of(theirs).unwrap().unwrap();
        let mine = store
            .insert_incoming(&crate::store::Incoming {
                mailbox: Mailbox::Sent,
                thread: Some(thread),
                seen: true,
                from: crate::address::Address::new("Me", "me@example.com"),
                reply_to: "",
                to: "",
                cc: "",
                subject: "Re: hello",
                text: "Thanks.",
                html: "",
                format: Default::default(),
                remote_images: 0,
                received_at: chrono::Utc::now(),
                jmap_id: None,
                bcc: "",
                message_id: None,
                references: "",
            })
            .unwrap();
        let sender = |store: &Store| store.sender_of(theirs).unwrap().unwrap();
        assert!(!sender(&store).approved);
        let done = apply(&store, MailAction::ApproveSender, mine)
            .unwrap()
            .unwrap();
        assert!(sender(&store).approved);
        assert_eq!(done.label, format!("Approved {}", sender(&store).address));
        revert(&store, &done).unwrap();
        assert!(!sender(&store).approved);
        // Only mine in a thread: no one to approve.
        let sent = first(&store, Mailbox::Sent, |email| email.thread_size == 1);
        assert!(
            apply(&store, MailAction::ApproveSender, sent)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn q_in_spam_takes_a_thread_back_to_the_drawer_it_was_moved_there_from() {
        let store = store();
        // Archived, Get back to, Read later, Sort through: back there; from the Trash, where new
        // mail from its sender goes.
        let archived = first(&store, Mailbox::Archive, |email| !email.is_outgoing());
        let later = first(&store, Mailbox::Later, |email| !email.is_outgoing());
        let read_later = first(&store, Mailbox::ReadLater, |email| !email.is_outgoing());
        let inbox = contract(&store);
        let trashed = first(&store, Mailbox::Trash, |email| !email.is_outgoing());
        for (id, back) in [
            (archived, Mailbox::Archive),
            (later, Mailbox::Later),
            (read_later, Mailbox::ReadLater),
            (inbox, Mailbox::Inbox),
            (trashed, Mailbox::Inbox),
        ] {
            let seen_before = seen(&store, id);
            let spam = apply(&store, MailAction::Spam, id).unwrap().unwrap();
            let state = thread_state(&store, id);
            assert_eq!(state.mailbox, Some(Mailbox::Junk), "{back:?}");
            assert_eq!(
                state.spam_from,
                (back != Mailbox::Inbox || id == inbox).then_some(back)
            );
            let out = apply(&store, MailAction::ApproveSender, id)
                .unwrap()
                .unwrap();
            assert_eq!((out.to, place(&store, id)), (Some(back), back));
            assert_eq!(thread_state(&store, id), ThreadState::at(back));
            assert_eq!(seen(&store, id), seen_before, "read or not as it was");
            // ⌘Z: in Spam again, remembering where it was; and again out to there.
            revert(&store, &out).unwrap();
            assert_eq!(thread_state(&store, id), state);
            let again = apply(&store, MailAction::ApproveSender, id)
                .unwrap()
                .unwrap();
            assert_eq!(again.to, Some(back));
            revert(&store, &again).unwrap();
            revert(&store, &spam).unwrap();
            assert_ne!(place(&store, id), Mailbox::Junk);
        }
        // s takes it to Sort through, wherever it was.
        apply(&store, MailAction::Spam, archived).unwrap().unwrap();
        let out = apply(&store, MailAction::SortThrough, archived)
            .unwrap()
            .unwrap();
        assert_eq!(out.to, Some(Mailbox::Inbox));
        assert_eq!(
            thread_state(&store, archived),
            ThreadState::at(Mailbox::Inbox)
        );
    }

    #[test]
    fn q_on_mine_in_a_spam_thread_takes_all_of_it_out() {
        let store = store();
        let theirs = first(&store, Mailbox::Archive, |email| {
            !email.is_outgoing() && email.thread_size > 1
        });
        let mine = store
            .thread(theirs)
            .unwrap()
            .into_iter()
            .find(|email| email.is_outgoing())
            .unwrap()
            .id;
        apply(&store, MailAction::Spam, theirs).unwrap().unwrap();
        assert_eq!(place(&store, theirs), Mailbox::Junk);
        let out = apply(&store, MailAction::ApproveSender, mine)
            .unwrap()
            .unwrap();
        assert_eq!(out.to, Some(Mailbox::Archive));
        assert_eq!(place(&store, theirs), Mailbox::Archive);
        assert_eq!(place(&store, mine), Mailbox::Sent);
    }

    #[test]
    fn q_on_the_lookalike_in_spam_puts_their_invoice_back_in_its_thread() {
        let store = store();
        let contract = contract(&store);
        let thread = store.thread_of(contract).unwrap().unwrap();
        let invoice = first(&store, Mailbox::Junk, |email| {
            email.subject == "Invoice overdue - action required"
        });
        let held = store.email(invoice).unwrap().unwrap();
        let out = apply(&store, MailAction::ApproveSender, invoice)
            .unwrap()
            .unwrap();
        assert_eq!((out.thread_id, out.to), (thread, Some(Mailbox::Inbox)));
        assert_eq!(store.thread_of(invoice).unwrap(), Some(thread));
        assert!(!store.sender_of(invoice).unwrap().unwrap().approved);
        // ⌘Z: held out again, in Spam, on the thread it was on.
        revert(&store, &out).unwrap();
        let again = store.email(invoice).unwrap().unwrap();
        assert_eq!(
            (again.thread_id, again.mailbox, again.held_out_of),
            (held.thread_id, Mailbox::Junk, Some(thread))
        );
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
    fn moving_a_sender_to_news_asks_first_and_shift_n_there_takes_them_out() {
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
        let news = |id| asks_first(&store, MailAction::News, id).unwrap();
        let (ask, sarah) = news(q4).unwrap();
        assert_eq!(
            (ask, sarah.email.as_str()),
            (Ask::News, "sarah@millerlabs.io")
        );
        apply(&store, MailAction::News, q4).unwrap().unwrap();
        // In the latest news now: s does nothing; ⇧N asks, and takes her out.
        assert_eq!(news(q4).map(|(ask, _)| ask), Some(Ask::OutOfNews));
        assert!(
            apply(&store, MailAction::SortThrough, q4)
                .unwrap()
                .is_none()
        );
        let out = apply(&store, MailAction::OutOfNews, q4).unwrap().unwrap();
        assert_eq!(out.to, Some(Mailbox::Inbox));
        assert_eq!(place(&store, q4), Mailbox::Inbox);
        assert!(!store.sender("sarah@millerlabs.io").unwrap().unwrap().news);
        // Back in News, and the thread in Spam, then put in the inbox again (s from Spam moves
        // the thread alone, she's still in the news): ⇧N moves it to News, without asking.
        revert(&store, &out).unwrap();
        apply(&store, MailAction::Spam, q4).unwrap().unwrap();
        apply(&store, MailAction::SortThrough, q4).unwrap().unwrap();
        assert_eq!(place(&store, q4), Mailbox::Inbox);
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
    fn rows_marked_go_the_way_that_was_asked_whoever_wrote_them() {
        let store = store();
        let weekly = ("Weekly", "weekly@paper.example");
        let one = come_in(&store, weekly, "Issue 1", 0);
        let two = come_in(&store, weekly, "Issue 2", 1);
        let new = come_in(&store, ("Prince", "prince@crypto.example"), "Offer", 2);
        let in_news = |address: &str| store.sender(address).unwrap().unwrap().news;
        let outcomes = |action, ids: &[EmailId]| -> Vec<&str> {
            (apply_all(&store, action, ids).unwrap().iter())
                .map(|(_, outcome)| match outcome {
                    Outcome::Done(_) => "done",
                    Outcome::Along => "along",
                    Outcome::Refused => "refused",
                })
                .collect()
        };
        // Two of one sender's: in the news, not in and out again; the second went along.
        assert_eq!(outcomes(MailAction::News, &[one, two]), ["done", "along"]);
        assert!(in_news(weekly.1));
        assert_eq!(place(&store, one), Mailbox::News);
        assert_eq!(place(&store, two), Mailbox::News);
        assert_eq!(outcomes(MailAction::News, &[one, two]), ["refused"; 2]);
        // One in News and a new sender's in the inbox: asked about the first of them, both do
        // that or nothing, never the opposite.
        let asked = any_asks_first(&store, MailAction::News, &[one, new]).unwrap();
        assert_eq!(asked.map(|(ask, _)| ask), Some(Ask::OutOfNews));
        let asked = any_asks_first(&store, MailAction::News, &[new, one]).unwrap();
        assert_eq!(asked.map(|(ask, _)| ask), Some(Ask::News));
        assert_eq!(
            outcomes(MailAction::OutOfNews, &[one, two, new]),
            ["done", "along", "refused"]
        );
        assert!(!in_news(weekly.1) && !in_news("prince@crypto.example"));
        assert_eq!(place(&store, two), Mailbox::Inbox);
        // Undone in order from the last, as ⌘Z does.
        let done = apply_all(&store, MailAction::News, &[new, one, two]).unwrap();
        assert!(in_news(weekly.1) && in_news("prince@crypto.example"));
        for (_, outcome) in done.iter().rev() {
            if let Outcome::Done(done) = outcome {
                revert(&store, done).unwrap();
            }
        }
        assert!(!in_news(weekly.1) && !in_news("prince@crypto.example"));
        assert_eq!(place(&store, two), Mailbox::Inbox);
        // Approving and blocking them take the other row along too.
        for action in [MailAction::ApproveSender, MailAction::Block] {
            store
                .set_sender_approved(
                    store.sender(weekly.1).unwrap().unwrap().contact_id,
                    action == MailAction::Block,
                )
                .unwrap();
            assert_eq!(
                outcomes(action, &[one, two]),
                ["done", "along"],
                "{action:?}"
            );
        }
    }

    #[test]
    fn nothing_is_asked_about_mail_from_an_address_of_mine_and_an_error_is_no_leave() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wavelope.db");
        let store = Store::open(&path).unwrap();
        sample::seed(&store).unwrap();
        // Come in from me (sent from another app, say): nobody to block or move to News.
        let mine = come_in(&store, ("Me", "me@example.com"), "Note to self", 0);
        assert!(store.sender_of(mine).unwrap().unwrap().me);
        for action in [MailAction::News, MailAction::Block] {
            assert!(asks_first(&store, action, mine).unwrap().is_none());
            assert!(apply(&store, action, mine).unwrap().is_none());
        }
        // What can't be read isn't "nothing to ask".
        let id = contract(&store);
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch("ALTER TABLE contacts RENAME COLUMN approved TO was_approved")
            .unwrap();
        assert!(asks_first(&store, MailAction::Block, id).is_err());
        assert!(any_asks_first(&store, MailAction::Block, &[id]).is_err());
    }

    #[test]
    fn a_contact_moves_from_drawer_to_drawer_their_mail_with_them_and_back_on_undo() {
        let store = store();
        let id = first(&store, Mailbox::Inbox, |email| !email.sender_approved);
        let address = store.email(id).unwrap().unwrap().from.email;
        let contact = store.sender(&address).unwrap().unwrap().contact_id;
        let status = |store: &Store| store.contact(contact).unwrap().unwrap().status();
        let to = |status| move_contact(&store, contact, status).unwrap();
        assert_eq!(status(&store), ContactStatus::New);
        // Where they are already: nothing.
        assert!(to(ContactStatus::New).is_none());
        // Approved, their mail where it is; undone, a new sender again.
        let approved = to(ContactStatus::Known).unwrap();
        assert_eq!(approved.to, ContactStatus::Known);
        assert_eq!(status(&store), ContactStatus::Known);
        assert_eq!(place(&store, id), Mailbox::Inbox);
        revert_all(&store, &approved.revert).unwrap();
        assert_eq!(status(&store), ContactStatus::New);
        // Blocked: their mail to Blocked.
        let blocked = to(ContactStatus::Blocked).unwrap();
        assert_eq!(status(&store), ContactStatus::Blocked);
        assert_eq!(place(&store, id), Mailbox::Blocked);
        // From there approved: let in, their mail back where it was; undone, blocked again.
        let let_in = to(ContactStatus::Known).unwrap();
        assert_eq!(status(&store), ContactStatus::Known);
        assert_eq!(place(&store, id), Mailbox::Inbox);
        revert_all(&store, &let_in.revert).unwrap();
        assert_eq!(status(&store), ContactStatus::Blocked);
        assert_eq!(place(&store, id), Mailbox::Blocked);
        // Or a new sender: let in, not approved.
        let new = to(ContactStatus::New).unwrap();
        assert_eq!(status(&store), ContactStatus::New);
        assert_eq!(place(&store, id), Mailbox::Inbox);
        revert_all(&store, &new.revert).unwrap();
        revert_all(&store, &blocked.revert).unwrap();
        assert_eq!(status(&store), ContactStatus::New);
        assert_eq!(place(&store, id), Mailbox::Inbox);

        // An approved one a new sender again: not approved, their mail still in News.
        let news = |store: &Store| store.sender("newsletter@dennikrano.sk").unwrap().unwrap();
        let dennik = news(&store).contact_id;
        let unapproved = move_contact(&store, dennik, ContactStatus::New)
            .unwrap()
            .unwrap();
        let after = news(&store);
        assert!(!after.approved && after.news && !after.blocked);
        revert_all(&store, &unapproved.revert).unwrap();
        assert!(news(&store).approved);
        // One that's gone: nothing.
        let gone = ContactId(i64::MAX);
        assert!(
            move_contact(&store, gone, ContactStatus::Known)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn blocking_moves_a_senders_threads_to_blocked_and_undoing_or_approving_moves_them_back() {
        let store = store();
        let id = first(&store, Mailbox::Inbox, |email| !email.sender_approved);
        let address = store.email(id).unwrap().unwrap().from.email;
        let sender = |store: &Store| store.sender(&address).unwrap().unwrap();
        let done = apply(&store, MailAction::Block, id).unwrap().unwrap();
        assert_eq!(done.to, Some(Mailbox::Blocked));
        assert_eq!(done.label, format!("Blocked {address}"));
        assert_eq!(place(&store, id), Mailbox::Blocked);
        assert!(sender(&store).blocked);
        revert(&store, &done).unwrap();
        assert_eq!(place(&store, id), Mailbox::Inbox);
        assert!(!sender(&store).blocked);

        // In Blocked, e does nothing: it doesn't unblock them. Their mail stays there: a, d and x
        // do nothing. s lets them in (a new sender again, not approved): the thread to the
        // inbox; e again sends it back.
        apply(&store, MailAction::Block, id).unwrap().unwrap();
        assert!(apply(&store, MailAction::Block, id).unwrap().is_none());
        assert_eq!(place(&store, id), Mailbox::Blocked);
        for action in [MailAction::Archive, MailAction::GetBackTo, MailAction::Spam] {
            assert!(apply(&store, action, id).unwrap().is_none(), "{action:?}");
            assert_eq!(place(&store, id), Mailbox::Blocked);
        }
        let sorted = apply(&store, MailAction::SortThrough, id).unwrap().unwrap();
        assert_eq!(sorted.label, format!("{address} isn't blocked now"));
        assert_eq!(sorted.to, Some(Mailbox::Inbox));
        assert_eq!(place(&store, id), Mailbox::Inbox);
        assert!(!sender(&store).blocked && !sender(&store).approved);
        let again = apply(&store, MailAction::Block, id).unwrap().unwrap();
        assert_eq!(again.to, Some(Mailbox::Blocked));
        assert_eq!(place(&store, id), Mailbox::Blocked);
        revert(&store, &again).unwrap();
        revert(&store, &sorted).unwrap();
        assert_eq!(place(&store, id), Mailbox::Blocked);
        assert!(sender(&store).blocked);
        // Only the Trash takes it from there; s there lets them in too.
        let deleted = apply(&store, MailAction::Delete, id).unwrap().unwrap();
        assert_eq!(place(&store, id), Mailbox::Trash);
        let sorted = apply(&store, MailAction::SortThrough, id).unwrap().unwrap();
        assert_eq!(place(&store, id), Mailbox::Inbox);
        assert!(!sender(&store).blocked);
        revert(&store, &sorted).unwrap();
        assert_eq!(place(&store, id), Mailbox::Trash);
        assert!(sender(&store).blocked);
        revert(&store, &deleted).unwrap();
        assert_eq!(place(&store, id), Mailbox::Blocked);

        // Approving a blocked sender lets them in; undone, they're blocked again.
        let approved = apply(&store, MailAction::ApproveSender, id)
            .unwrap()
            .unwrap();
        assert_eq!(approved.to, Some(Mailbox::Inbox));
        assert_eq!(place(&store, id), Mailbox::Inbox);
        assert!(sender(&store).approved && !sender(&store).blocked);
        revert(&store, &approved).unwrap();
        assert_eq!(place(&store, id), Mailbox::Blocked);
        assert!(sender(&store).blocked && !sender(&store).approved);
        // So does filing them in the news: through the inbox to News.
        let news = apply(&store, MailAction::News, id).unwrap().unwrap();
        assert_eq!(news.to, Some(Mailbox::News));
        assert_eq!(place(&store, id), Mailbox::News);
        assert!(sender(&store).news && !sender(&store).blocked);
        revert(&store, &news).unwrap();
        assert_eq!(place(&store, id), Mailbox::Blocked);
        assert!(sender(&store).blocked && !sender(&store).news);

        // An approved sender, blocked, isn't approved any more.
        let q4 = first(&store, Mailbox::Inbox, |email| {
            email.subject == "Q4 numbers"
        });
        apply(&store, MailAction::Block, q4).unwrap().unwrap();
        let sarah = store.sender("sarah@millerlabs.io").unwrap().unwrap();
        assert!(sarah.blocked && !sarah.approved);
        assert_eq!(place(&store, q4), Mailbox::Blocked);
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

    /// Undoes the last thing done and does it again, over and over: `before` it, then as it was
    /// `after` it, each time.
    fn back_and_forth(actions: &mut Actions, store: &Store, what: &str, before: &[String]) {
        let after = store.filed();
        for round in 0..2 {
            assert!(actions.undo(store).unwrap().is_some());
            assert_eq!(store.filed(), before, "{what}, undone, {round}");
            assert!(actions.redo(store).unwrap().is_some());
            assert_eq!(store.filed(), after, "{what}, redone, {round}");
        }
        actions.undo(store).unwrap();
    }

    const EVERY_ACTION: [MailAction; 11] = [
        MailAction::Archive,
        MailAction::GetBackTo,
        MailAction::SortThrough,
        MailAction::ToggleRead,
        MailAction::ToggleThreadRead,
        MailAction::Spam,
        MailAction::ApproveSender,
        MailAction::News,
        MailAction::OutOfNews,
        MailAction::Block,
        MailAction::Delete,
    ];

    /// Every message, of every mailbox.
    fn every_message(store: &Store) -> Vec<EmailId> {
        (Mailbox::ALL.iter())
            .flat_map(|&mailbox| store.emails(mailbox, 1000).unwrap())
            .map(|email| email.id)
            .collect()
    }

    /// Each of `actions` done to each message, undone and redone. How many did something.
    fn each_back_and_forth(which: &[MailAction]) -> usize {
        let store = store();
        let mut actions = Actions::default();
        let start = store.filed();
        let mut done = 0;
        for id in every_message(&store) {
            for &action in which {
                if actions.perform(&store, action, id).unwrap().is_some() {
                    done += 1;
                    let what = format!("{action:?} of email {id}");
                    back_and_forth(&mut actions, &store, &what, &start);
                }
            }
        }
        done
    }

    // In parts, which run at the same time.
    #[test]
    fn filing_and_reading_are_undone_and_redone_over_and_over() {
        let done = each_back_and_forth(&EVERY_ACTION[..5]);
        assert!(done > 50, "{done}");
    }

    #[test]
    fn spam_and_approving_and_news_are_undone_and_redone_over_and_over() {
        let done = each_back_and_forth(&EVERY_ACTION[5..8]);
        assert!(done > 20, "{done}");
    }

    #[test]
    fn blocking_and_deleting_are_undone_and_redone_over_and_over() {
        let done = each_back_and_forth(&EVERY_ACTION[8..]);
        assert!(done > 20, "{done}");
    }

    #[test]
    fn every_action_on_all_the_mail_at_once_is_undone_and_redone() {
        let store = store();
        let mut actions = Actions::default();
        let ids = every_message(&store);
        let start = store.filed();
        for action in EVERY_ACTION {
            if !(actions.perform_all(&store, action, &ids).unwrap().0).is_empty() {
                back_and_forth(&mut actions, &store, &format!("{action:?} of all"), &start);
            }
        }
    }

    #[test]
    fn contacts_moved_are_moved_back_and_again_over_and_over() {
        let store = store();
        let mut actions = Actions::default();
        let start = store.filed();
        for contact in store.contacts().unwrap() {
            for to in ContactStatus::DRAWERS {
                let moved = actions.move_contacts(&store, &[contact.id], to).unwrap().0;
                if !moved.is_empty() {
                    let what = format!("contact {} to {to:?}", contact.id);
                    back_and_forth(&mut actions, &store, &what, &start);
                }
            }
        }
    }

    #[test]
    fn redo_goes_through_what_was_undone_until_something_else_is_done() {
        let store = store();
        let mut actions = Actions::default();
        let id = contract(&store);
        assert!(!actions.can_redo() && actions.redo(&store).unwrap().is_none());
        let mut steps = vec![store.filed()];
        for action in [
            MailAction::Block,
            MailAction::ApproveSender,
            MailAction::Spam,
            MailAction::Delete,
            MailAction::SortThrough,
        ] {
            let done = actions.perform(&store, action, id).unwrap();
            assert!(done.is_some(), "{action:?}");
            assert!(!actions.can_redo());
            steps.push(store.filed());
        }
        for _ in 0..2 {
            for step in steps.iter().rev().skip(1) {
                actions.undo(&store).unwrap().unwrap();
                assert_eq!(&store.filed(), step);
            }
            assert!(!actions.can_undo());
            for step in &steps[1..] {
                actions.redo(&store).unwrap().unwrap();
                assert_eq!(&store.filed(), step);
            }
            assert!(!actions.can_redo());
        }
        // Something else done, there's nothing to redo; refused, there still is.
        actions.undo(&store).unwrap();
        actions
            .perform(&store, MailAction::Delete, id)
            .unwrap()
            .ok_or(())
            .unwrap_err();
        assert!(actions.can_redo());
        actions.perform(&store, MailAction::ToggleRead, id).unwrap();
        assert!(!actions.can_redo());
        // Nor once it's forgotten.
        actions.undo(&store).unwrap();
        actions.forget_redo();
        assert!(!actions.can_redo() && actions.can_undo());
    }

    #[test]
    fn a_draft_deleted_again_keeps_whats_written_since_and_one_sent_stays() {
        let store = store();
        let mut actions = Actions::default();
        let id = first(&store, Mailbox::Drafts, |_| true);
        actions.perform(&store, MailAction::Delete, id).unwrap();
        actions.undo(&store).unwrap();
        let draft = store.email(id).unwrap().unwrap();
        let written = crate::store::Draft {
            to: "nobody@example.com".into(),
            subject: "Written since".into(),
            language: draft.language.unwrap(),
            cc: String::new(),
            bcc: String::new(),
            body: "Hello.".into(),
            rich: None,
            in_reply_to: draft.in_reply_to,
        };
        store.save_draft(Some(id), &written, Utc::now()).unwrap();
        actions.redo(&store).unwrap();
        assert_eq!(store.email(id).unwrap(), None);
        actions.undo(&store).unwrap();
        let back = store.email(id).unwrap().unwrap();
        assert_eq!(back.subject, "Written since");
        store.send_draft(id, "", Utc::now()).unwrap();
        actions.redo(&store).unwrap();
        assert_eq!(place(&store, id), Mailbox::Sent);
    }

    #[test]
    fn whats_deleted_for_good_is_gone_from_redo_too() {
        let store = store();
        let mut actions = Actions::default();
        let id = first(&store, Mailbox::Trash, |_| true);
        actions
            .perform(&store, MailAction::SortThrough, id)
            .unwrap();
        actions.undo(&store).unwrap();
        assert!(actions.can_redo());
        actions.empty_trash(&store).unwrap();
        assert!(!actions.can_redo());
    }

    #[test]
    fn undo_restores_the_original_trash_entry() {
        let store = store();
        let id = first(&store, Mailbox::Inbox, |_| true);
        let thread = store.thread_of(id).unwrap().unwrap();
        apply(&store, MailAction::Delete, id).unwrap().unwrap();
        let mut before = thread_state(&store, id);
        before.trash.as_mut().unwrap().at -= chrono::Duration::days(12);
        store.set_thread_state(thread, before).unwrap();
        let archived = apply(&store, MailAction::Archive, id).unwrap().unwrap();
        revert(&store, &archived).unwrap();
        assert_eq!(thread_state(&store, id), before);
    }

    #[test]
    fn delete_to_the_trash_and_out_of_it() {
        let store = store();
        let id = first(&store, Mailbox::Inbox, |email| !email.seen);
        let done = apply(&store, MailAction::Delete, id).unwrap().unwrap();
        assert_eq!(done.to, Some(Mailbox::Trash));
        assert_eq!(place(&store, id), Mailbox::Trash);
        assert!(!seen(&store, id));
        revert(&store, &done).unwrap();
        assert_eq!(place(&store, id), Mailbox::Inbox);
        // In the Trash, ⌫ does nothing (it doesn't put it back); s takes it to the inbox.
        apply(&store, MailAction::Delete, id).unwrap().unwrap();
        assert!(apply(&store, MailAction::Delete, id).unwrap().is_none());
        assert_eq!(place(&store, id), Mailbox::Trash);
        let out = apply(&store, MailAction::SortThrough, id).unwrap().unwrap();
        assert_eq!(
            (out.to, out.label.as_ref()),
            (Some(Mailbox::Inbox), "Moved to Sort through")
        );
        assert_eq!(place(&store, id), Mailbox::Inbox);
        assert!(!seen(&store, id));

        // A draft (a thread of its own) can't be archived or marked as spam; ⌫ deletes it for
        // good, nothing of the thread it answers moving, and ⌘Z puts it back as it was.
        let draft = first(&store, Mailbox::Drafts, |_| true);
        let before = store.email(draft).unwrap().unwrap();
        let answered = before.in_reply_to.unwrap();
        let answered_before = place(&store, answered);
        for action in [MailAction::Archive, MailAction::GetBackTo, MailAction::Spam] {
            assert!(
                apply(&store, action, draft).unwrap().is_none(),
                "{action:?}"
            );
        }
        let deleted = apply(&store, MailAction::Delete, draft).unwrap().unwrap();
        assert_eq!(
            (deleted.to, deleted.label.as_ref()),
            (None, "Deleted the draft")
        );
        assert_eq!(store.email(draft).unwrap(), None);
        assert_eq!(store.thread_state(before.thread_id).unwrap(), None);
        assert_eq!(place(&store, answered), answered_before);
        assert_eq!(
            store.to_destroy(Purge::All).unwrap(),
            2,
            "nothing of it in the Trash"
        );
        revert(&store, &deleted).unwrap();
        assert_eq!(store.email(draft).unwrap().unwrap(), before);
        assert_eq!(place(&store, draft), Mailbox::Drafts);
        // One in the Trash from before drafts were deleted for good: s puts it back in Drafts.
        store
            .set_thread_state(before.thread_id, ThreadState::at(Mailbox::Trash))
            .unwrap();
        let back = apply(&store, MailAction::SortThrough, draft)
            .unwrap()
            .unwrap();
        assert_eq!(back.label, "Put back in Drafts");
        assert_eq!(back.to, Some(Mailbox::Drafts));
        assert_eq!(place(&store, draft), Mailbox::Drafts);
        // As mine goes back to Sent.
        let sent = first(&store, Mailbox::Sent, |_| true);
        apply(&store, MailAction::Delete, sent).unwrap().unwrap();
        apply(&store, MailAction::SortThrough, sent)
            .unwrap()
            .unwrap();
        assert_eq!(place(&store, sent), Mailbox::Sent);
    }

    #[test]
    fn a_move_to_where_a_thread_is_already_does_nothing() {
        let store = store();
        let summary = |id| store.summary(id).unwrap().unwrap();
        let id_in = |mailbox, pick: &dyn Fn(&EmailSummary) -> bool| first(&store, mailbox, pick);
        let archived = id_in(Mailbox::Archive, &|_| true);
        let later = id_in(Mailbox::Later, &|_| true);
        let inbox = id_in(Mailbox::Inbox, &|_| true);
        let junk = id_in(Mailbox::Junk, &|_| true);
        let blocked = id_in(Mailbox::Blocked, &|_| true);
        let news = id_in(Mailbox::News, &|_| true);
        let news_archived = id_in(Mailbox::NewsArchive, &|_| true);
        let read_later = id_in(Mailbox::ReadLater, &|_| true);
        let trashed = id_in(Mailbox::Trash, &|_| true);
        let approved = id_in(Mailbox::Inbox, &|email| email.sender_approved);
        let cases = [
            (MailAction::Archive, archived),
            (MailAction::GetBackTo, later),
            (MailAction::SortThrough, inbox),
            (MailAction::Spam, junk),
            (MailAction::Block, blocked),
            (MailAction::SortThrough, news),
            (MailAction::Archive, news_archived),
            (MailAction::GetBackTo, read_later),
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
            let asks = asks_first(&store, action, id).unwrap();
            assert!(asks.is_none(), "{action:?}");
        }
        assert_eq!(MailAction::Archive.code(), "archive");
    }

    #[test]
    fn m_on_a_row_reads_the_whole_thread_or_its_newest_unread_again() {
        let store = store();
        let contract = contract(&store);
        let thread = store.thread(contract).unwrap();
        let proposal = thread[0].id;
        store.set_seen(proposal, false).unwrap();
        let read = apply(&store, MailAction::ToggleThreadRead, contract)
            .unwrap()
            .unwrap();
        assert_eq!(read.label, "Marked as read");
        assert!(thread.iter().all(|email| seen(&store, email.id)));
        let unread = apply(&store, MailAction::ToggleThreadRead, contract)
            .unwrap()
            .unwrap();
        assert_eq!(unread.label, "Marked as unread");
        // Its newest that came in, not mine.
        assert!(!seen(&store, contract));
        assert!(seen(&store, proposal) && seen(&store, thread[1].id));
        revert(&store, &unread).unwrap();
        revert(&store, &read).unwrap();
        assert!(!seen(&store, contract) && !seen(&store, proposal));
    }

    #[test]
    fn read_and_unread() {
        let store = store();
        let id = first(&store, Mailbox::Inbox, |email| !email.seen);
        let done = apply(&store, MailAction::ToggleRead, id).unwrap().unwrap();
        assert_eq!(done.label, "Marked as read");
        assert!(!done.moved());
        assert!(seen(&store, id));
        assert_eq!(store.pending_changes(id).unwrap(), ["seen=1"]);
        let done = apply(&store, MailAction::ToggleRead, id).unwrap().unwrap();
        assert_eq!(done.label, "Marked as unread");
        assert!(!seen(&store, id));
    }
}
