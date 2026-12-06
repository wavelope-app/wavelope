//! What you do to mail (archive, mark read, spam, delete, approve a sender, send a sender to the
//! news), and undoing it. Every window shares one `Mail`, and listens to it to stay up to date: a
//! message archived in its own window disappears from the main window's list.

use anyhow::{Context as _, Result};
use gpui::{App, AppContext, ClipboardItem, Context, Entity, EventEmitter, Global};

use crate::address::Address;
use crate::debug_log;
use crate::store::{EmailState, Mailbox, Store};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailAction {
    /// Archives a message (and marks it read); in the archive, moves it back to the inbox.
    Archive,
    /// Marks a message read, or unread again.
    ToggleRead,
    /// Marks a message read (powering through: it may be read already, after a while open).
    MarkRead,
    /// Moves a message to spam; in spam, back to the inbox.
    ToggleSpam,
    ApproveSender,
    /// Files the sender's mail in News from now on (approving them), or in the inbox again.
    ToggleNews,
    /// Moves a message or a draft to the trash; in the trash, back where it was.
    Delete,
}

/// What changed, as it was before: an undo puts it back.
#[derive(Clone, Debug)]
enum Revert {
    Email {
        id: i64,
        state: EmailState,
    },
    Sender {
        address: String,
        approved: bool,
        news: bool,
    },
}

/// A done action, for the toast and its undo.
#[derive(Clone, Debug)]
pub struct Done {
    pub email_id: i64,
    /// "Archived", "Marked as read", …
    pub label: String,
    /// Where it went, when it isn't where it was any more (archived, spam, moved to News): a
    /// list drops it, and the animation flies it there.
    pub to: Option<Mailbox>,
    revert: Vec<Revert>,
}

impl Done {
    /// The message isn't where it was.
    pub fn moved(&self) -> bool {
        self.to.is_some()
    }
}

pub enum MailEvent {
    /// Messages or senders changed: lists and counts read the database again.
    Changed,
    /// Only a draft changed (saved while it's written, or emptied): only what shows drafts
    /// reads again, and the counts.
    DraftChanged,
    /// Message `id` was sent (to `to`, the first recipient), from its sheet at `from`. It's a
    /// change too.
    Sent {
        id: i64,
        to: String,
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

pub fn init(cx: &mut App) {
    let mail = cx.new(|_| Mail::default());
    cx.set_global(MailGlobal(mail));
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

/// Who `ToggleNews` on message `id` would move to News (their mail goes there from now on: it
/// asks first), or `None` if it wouldn't: they're in News already (it takes them out), or it's
/// your own mail, or it's gone.
pub fn moving_to_news(store: &Store, id: i64) -> Option<Address> {
    let email = store.email(id).ok().flatten()?;
    if email.is_outgoing() {
        return None;
    }
    let sender = store.sender(&email.from.email).ok().flatten()?;
    (!sender.news).then_some(email.from)
}

/// Puts the address of message `id`'s sender on the clipboard. Returns it.
pub fn copy_sender_address(id: i64, cx: &mut App) -> Option<String> {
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
    /// do (approving an approved sender, archiving a draft).
    pub fn perform(
        &mut self,
        action: MailAction,
        email_id: i64,
        cx: &mut Context<Self>,
    ) -> Result<Option<Done>> {
        let done = apply(cx.global::<Store>(), action, email_id)?;
        if let Some(done) = &done {
            self.undo_stack.push(done.clone());
            cx.emit(MailEvent::Changed);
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

    /// A message open for a while (`email_view::MARK_READ_AFTER`) is marked read. That isn't an
    /// action to undo.
    pub fn mark_seen(&mut self, email_id: i64, cx: &mut Context<Self>) {
        let store = cx.global::<Store>();
        match store.email_state(email_id) {
            Ok(Some(state)) if !state.seen => {
                let seen = EmailState {
                    seen: true,
                    ..state
                };
                if let Err(error) = store.set_email_state(email_id, seen) {
                    eprintln!("failed to mark message {email_id} read: {error:#}");
                    return;
                }
                cx.emit(MailEvent::Changed);
            }
            Ok(_) => {}
            Err(error) => eprintln!("failed to read message {email_id}: {error:#}"),
        }
    }
}

/// Does `action` to a message, all of it or nothing. Returns what was done, or `None` if there
/// was nothing to do (approving an approved sender, archiving a draft).
pub fn apply(store: &Store, action: MailAction, email_id: i64) -> Result<Option<Done>> {
    store.in_transaction(|store| change(store, action, email_id))
}

fn change(store: &Store, action: MailAction, email_id: i64) -> Result<Option<Done>> {
    let email = store.email(email_id)?.context("the message is gone")?;
    let before = EmailState {
        mailbox: email.mailbox,
        seen: email.seen,
    };
    let address = email.from.email.to_lowercase();
    let done = match action {
        MailAction::Archive => {
            let (state, label, log) = match email.mailbox {
                Mailbox::Inbox | Mailbox::News | Mailbox::Junk => (
                    EmailState {
                        mailbox: Mailbox::Archive,
                        seen: true,
                    },
                    "Archived",
                    "archived",
                ),
                Mailbox::Archive => (
                    EmailState {
                        mailbox: Mailbox::Inbox,
                        seen: email.seen,
                    },
                    "Moved to the Inbox",
                    "unarchived",
                ),
                Mailbox::Sent | Mailbox::Drafts | Mailbox::Trash => return Ok(None),
            };
            store.set_email_state(email_id, state)?;
            debug_log(format_args!("{log} email {email_id}"));
            Done {
                email_id,
                label: label.into(),
                to: Some(state.mailbox),
                revert: vec![Revert::Email {
                    id: email_id,
                    state: before,
                }],
            }
        }
        MailAction::ToggleRead | MailAction::MarkRead => {
            let seen = action == MailAction::MarkRead || !email.seen;
            if seen == email.seen {
                return Ok(None);
            }
            store.set_email_state(
                email_id,
                EmailState {
                    mailbox: email.mailbox,
                    seen,
                },
            )?;
            let word = if seen { "read" } else { "unread" };
            debug_log(format_args!("marked email {email_id} {word}"));
            Done {
                email_id,
                label: format!("Marked as {word}"),
                to: None,
                revert: vec![Revert::Email {
                    id: email_id,
                    state: before,
                }],
            }
        }
        MailAction::ToggleSpam => {
            let (mailbox, label, log) = match email.mailbox {
                Mailbox::Junk => (Mailbox::Inbox, "Not spam: moved to the Inbox", "out of"),
                Mailbox::Sent | Mailbox::Drafts | Mailbox::Trash => return Ok(None),
                _ => (Mailbox::Junk, "Moved to Spam", "to"),
            };
            store.set_email_state(
                email_id,
                EmailState {
                    mailbox,
                    seen: email.seen,
                },
            )?;
            debug_log(format_args!("moved email {email_id} {log} spam"));
            Done {
                email_id,
                label: label.into(),
                to: Some(mailbox),
                revert: vec![Revert::Email {
                    id: email_id,
                    state: before,
                }],
            }
        }
        MailAction::ApproveSender => {
            // Your own mail (sent, or a draft, in the trash too) has no sender to approve.
            if email.is_outgoing() {
                return Ok(None);
            }
            let sender = store.sender(&address)?.context("no such sender")?;
            if sender.approved {
                return Ok(None);
            }
            store.set_sender_approved(&address, true)?;
            debug_log(format_args!("approved sender {address}"));
            Done {
                email_id,
                label: format!("Approved {address}"),
                to: None,
                revert: vec![sender_revert(&sender)],
            }
        }
        MailAction::ToggleNews => {
            if email.is_outgoing() {
                return Ok(None);
            }
            let sender = store.sender(&address)?.context("no such sender")?;
            let news = !sender.news;
            let refiled = store.set_sender_news(&address, news)?;
            if news {
                store.set_sender_approved(&address, true)?;
            }
            let mut revert = vec![sender_revert(&sender)];
            revert.extend(
                refiled
                    .into_iter()
                    .map(|(id, state)| Revert::Email { id, state }),
            );
            let (label, log) = if news {
                (format!("{address} goes to News now"), "news")
            } else {
                (format!("{address} goes to the Inbox now"), "inbox")
            };
            debug_log(format_args!("moved sender {address} to {log}"));
            let moved = matches!(email.mailbox, Mailbox::Inbox | Mailbox::News);
            Done {
                email_id,
                label,
                to: moved.then_some(if news { Mailbox::News } else { Mailbox::Inbox }),
                revert,
            }
        }
        MailAction::Delete => {
            let (state, label) = if email.mailbox == Mailbox::Trash {
                let to = email.trashed_from.unwrap_or(Mailbox::Inbox);
                debug_log(format_args!("restored email {email_id} to {}", to.code()));
                (
                    EmailState {
                        mailbox: to,
                        ..before
                    },
                    format!("Put back in {}", to.name()),
                )
            } else {
                debug_log(format_args!("moved email {email_id} to trash"));
                (
                    EmailState {
                        mailbox: Mailbox::Trash,
                        ..before
                    },
                    "Moved to Trash".to_string(),
                )
            };
            store.set_email_state(email_id, state)?;
            Done {
                email_id,
                label,
                to: Some(state.mailbox),
                revert: vec![Revert::Email {
                    id: email_id,
                    state: before,
                }],
            }
        }
    };
    Ok(Some(done))
}

/// Puts back what an action changed, all of it or nothing.
pub fn revert(store: &Store, done: &Done) -> Result<()> {
    store.in_transaction(|store| {
        // In reverse, so the messages a sender change moved go back after the sender.
        for revert in done.revert.iter().rev() {
            match revert {
                Revert::Email { id, state } => store.set_email_state(*id, *state)?,
                Revert::Sender {
                    address,
                    approved,
                    news,
                } => store.set_sender_flags(address, *approved, *news)?,
            }
        }
        Ok(())
    })
}

fn sender_revert(sender: &crate::store::Sender) -> Revert {
    Revert::Sender {
        address: sender.address.clone(),
        approved: sender.approved,
        news: sender.news,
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

    fn first(store: &Store, mailbox: Mailbox, pick: impl Fn(&EmailSummary) -> bool) -> i64 {
        store
            .emails(mailbox, 100)
            .unwrap()
            .into_iter()
            .find(|email| pick(email))
            .unwrap()
            .id
    }

    fn state(store: &Store, id: i64) -> EmailState {
        store.email_state(id).unwrap().unwrap()
    }

    #[test]
    fn archive_and_undo() {
        let store = store();
        let id = first(&store, Mailbox::Inbox, |email| !email.seen);
        let done = apply(&store, MailAction::Archive, id).unwrap().unwrap();
        assert!(done.moved());
        let archived = EmailState {
            mailbox: Mailbox::Archive,
            seen: true,
        };
        assert_eq!(state(&store, id), archived);
        revert(&store, &done).unwrap();
        let unread_in_inbox = EmailState {
            mailbox: Mailbox::Inbox,
            seen: false,
        };
        assert_eq!(state(&store, id), unread_in_inbox);
        // In the archive, archiving moves it back to the inbox.
        apply(&store, MailAction::Archive, id).unwrap();
        apply(&store, MailAction::Archive, id).unwrap();
        assert_eq!(state(&store, id).mailbox, Mailbox::Inbox);
    }

    #[test]
    fn spam_and_back() {
        let store = store();
        let id = first(&store, Mailbox::Junk, |_| true);
        apply(&store, MailAction::ToggleSpam, id).unwrap().unwrap();
        assert_eq!(state(&store, id).mailbox, Mailbox::Inbox);
        apply(&store, MailAction::ToggleSpam, id).unwrap().unwrap();
        assert_eq!(state(&store, id).mailbox, Mailbox::Junk);
        let draft = first(&store, Mailbox::Drafts, |_| true);
        assert!(
            apply(&store, MailAction::ToggleSpam, draft)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn news_moves_a_senders_mail_and_undo_moves_it_back() {
        let store = store();
        let id = first(&store, Mailbox::Inbox, |email| {
            email.from.email == "maria@acme-design.com"
        });
        let inbox_before = store.count(Mailbox::Inbox).unwrap();
        let done = apply(&store, MailAction::ToggleNews, id).unwrap().unwrap();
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
    fn moving_a_sender_to_news_asks_first_taking_them_out_doesnt() {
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
        let sarah = moving_to_news(&store, q4).unwrap();
        assert_eq!(sarah.email, "sarah@millerlabs.io");
        apply(&store, MailAction::ToggleNews, q4).unwrap().unwrap();
        // In News now: taking her out again doesn't ask.
        assert!(moving_to_news(&store, q4).is_none());
        // Your own mail has no sender to move; nor has a message that's gone.
        let sent = store.emails(Mailbox::Sent, 1).unwrap()[0].id;
        assert!(moving_to_news(&store, sent).is_none());
        assert!(moving_to_news(&store, i64::MAX).is_none());
    }

    #[test]
    fn your_own_mail_has_no_sender_to_approve_or_file_in_the_news() {
        let store = store();
        let sent = first(&store, Mailbox::Sent, |_| true);
        let draft = first(&store, Mailbox::Drafts, |_| true);
        for id in [sent, draft] {
            assert!(
                apply(&store, MailAction::ApproveSender, id)
                    .unwrap()
                    .is_none()
            );
            assert!(apply(&store, MailAction::ToggleNews, id).unwrap().is_none());
        }
        // Nor in the trash.
        apply(&store, MailAction::Delete, sent).unwrap().unwrap();
        assert!(
            apply(&store, MailAction::ToggleNews, sent)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn delete_to_the_trash_and_back_where_it_was() {
        let store = store();
        let id = first(&store, Mailbox::Inbox, |email| !email.seen);
        let done = apply(&store, MailAction::Delete, id).unwrap().unwrap();
        assert_eq!(done.to, Some(Mailbox::Trash));
        assert_eq!(state(&store, id).mailbox, Mailbox::Trash);
        assert!(!state(&store, id).seen);
        revert(&store, &done).unwrap();
        assert_eq!(state(&store, id).mailbox, Mailbox::Inbox);

        // A draft goes back to the drafts; it can't be archived or marked as spam there.
        let draft = first(&store, Mailbox::Drafts, |_| true);
        apply(&store, MailAction::Delete, draft).unwrap().unwrap();
        assert!(apply(&store, MailAction::Archive, draft).unwrap().is_none());
        assert!(
            apply(&store, MailAction::ToggleSpam, draft)
                .unwrap()
                .is_none()
        );
        let back = apply(&store, MailAction::Delete, draft).unwrap().unwrap();
        assert_eq!(back.label, "Put back in Drafts");
        assert_eq!(state(&store, draft).mailbox, Mailbox::Drafts);
    }

    #[test]
    fn read_and_unread() {
        let store = store();
        let id = first(&store, Mailbox::Inbox, |email| !email.seen);
        let done = apply(&store, MailAction::ToggleRead, id).unwrap().unwrap();
        assert_eq!(done.label, "Marked as read");
        assert!(!done.moved());
        assert!(state(&store, id).seen);
        apply(&store, MailAction::ToggleRead, id).unwrap();
        assert!(!state(&store, id).seen);
        // Marking read leaves read mail as it is: nothing to undo.
        apply(&store, MailAction::MarkRead, id).unwrap().unwrap();
        assert!(state(&store, id).seen);
        assert!(apply(&store, MailAction::MarkRead, id).unwrap().is_none());
        assert!(state(&store, id).seen);
    }
}
