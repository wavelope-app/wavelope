//! What you do to mail and contacts, and undoing it (`wavelope_core::mail`), shared by the app's
//! windows. Every window shares one `Mail`, and listens to it to stay up to date: a message
//! archived in its own window disappears from the main window's list.

use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, Utc};
use gpui::{App, AppContext, ClipboardItem, Context, Entity, EventEmitter, Global};

use crate::LogErr;
use crate::debug_log;
use crate::shake;
use crate::store::{
    Contact, ContactEdit, ContactId, ContactStatus, EmailId, MergePick, StoreContext as _,
};
use wavelope_core::mail as core;
pub use wavelope_core::mail::*;

pub enum MailEvent {
    /// Messages or senders changed: lists and counts read the database again.
    Changed,
    /// Only a draft changed (saved while it's written, or emptied): only what shows drafts
    /// reads again.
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
    /// What's been done since launch, for ⌘Z.
    actions: Actions,
}

impl EventEmitter<MailEvent> for Mail {}

struct MailGlobal(Entity<Mail>);

impl Global for MailGlobal {}

/// How often what's been in the Trash or Spam its days (`store::TRASH_DAYS`) is deleted for good,
/// after once as the app starts (`purge_hourly`).
const PURGE_EVERY: Duration = Duration::from_secs(60 * 60);

pub fn init(cx: &mut App) {
    let mail = cx.new(|_| Mail::default());
    cx.set_global(MailGlobal(mail));
}

/// Deletes for good what's been in the Trash or Spam its days, now and every `PURGE_EVERY`: once the
/// database is the app's (`crate::started`), after a vacuum as it starts.
pub fn purge_hourly(cx: &mut App) {
    let mail = mail(cx).downgrade();
    cx.spawn(async move |cx| {
        loop {
            if mail.update(cx, |mail, cx| mail.purge(cx)).is_err() {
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
        mail.clone().update(cx, |mail, cx| {
            mail.actions.forget_redo();
            cx.emit(MailEvent::DraftChanged)
        });
    }
}

/// Tells every window that what's shown of a message changed, with nothing for ⌘Z to undo.
pub fn message_changed(cx: &mut App) {
    mail(cx).update(cx, |_, cx| cx.emit(MailEvent::Changed));
}

/// Tells every window that the sync changed messages (`sync.rs`).
pub fn changed_on_server(cx: &mut App) {
    if let Some(MailGlobal(mail)) = cx.try_global::<MailGlobal>() {
        mail.clone().update(cx, |_, cx| cx.emit(MailEvent::Changed));
    }
}

/// Tells every window that writing stopped with draft `id` kept, its sheet at `from`.
pub fn draft_kept(id: EmailId, from: Option<crate::flight::Origin>, cx: &mut App) {
    // As the app quits, maybe.
    if let Some(MailGlobal(mail)) = cx.try_global::<MailGlobal>() {
        mail.clone().update(cx, |mail, cx| {
            mail.actions.forget_redo();
            cx.emit(MailEvent::DraftKept { id, from })
        });
    }
}

/// Puts the address of message `id`'s sender on the clipboard. Returns it.
pub fn copy_sender_address(id: EmailId, cx: &mut App) -> Option<String> {
    let address = cx.store().email(id).ok().flatten()?.from.email;
    cx.write_to_clipboard(ClipboardItem::new_string(address.clone()));
    debug_log(format_args!("copied sender address {address}"));
    Some(address)
}

impl Mail {
    /// Forgets what ⌘Z would undo: the mail it was done to is gone (`account::connect`).
    pub fn forget_undo(&mut self) {
        self.actions.forget_undo();
    }

    pub fn can_undo(&self) -> bool {
        self.actions.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.actions.can_redo()
    }

    /// What ⇧⌘Z does again (`Actions::next_redo`).
    pub fn next_redo(&self) -> Option<&Undo> {
        self.actions.next_redo()
    }

    /// Message `id` was sent, from its sheet at `from` (`MailEvent::Sent`).
    pub fn sent(
        &mut self,
        id: EmailId,
        from: Option<crate::flight::Origin>,
        cx: &mut Context<Self>,
    ) {
        self.actions.forget_redo();
        cx.emit(MailEvent::Sent { id, from });
    }

    /// Does `action` to a message (`Actions::perform`). Refused, the message shakes
    /// (`shake::start`).
    pub fn perform(
        &mut self,
        action: MailAction,
        email_id: EmailId,
        cx: &mut Context<Self>,
    ) -> Result<Option<Done>> {
        let done = self.actions.perform(cx.store(), action, email_id)?;
        match &done {
            Some(_) => cx.emit(MailEvent::Changed),
            None => shake::start(email_id, cx),
        }
        Ok(done)
    }

    /// Does `action` to each of the messages `ids`, one thing for ⌘Z to undo
    /// (`Actions::perform_all`). Those it refuses shake only if it refuses all of them.
    pub fn perform_all(
        &mut self,
        action: MailAction,
        ids: &[EmailId],
        cx: &mut Context<Self>,
    ) -> Result<(Vec<Done>, Vec<EmailId>)> {
        let (done, refused) = self.actions.perform_all(cx.store(), action, ids)?;
        if done.is_empty() {
            for &id in &refused {
                shake::start(id, cx);
            }
        } else {
            cx.emit(MailEvent::Changed);
        }
        Ok((done, refused))
    }

    /// Moves contacts `ids` to `to`'s drawer, one thing for ⌘Z to undo: those moved, and those
    /// refused (`Actions::move_contacts`).
    pub fn move_contacts(
        &mut self,
        ids: &[ContactId],
        to: ContactStatus,
        cx: &mut Context<Self>,
    ) -> Result<(Vec<ContactMove>, Vec<ContactId>)> {
        let (moved, refused) = self.actions.move_contacts(cx.store(), ids, to)?;
        if !moved.is_empty() {
            cx.emit(MailEvent::Changed);
        }
        Ok((moved, refused))
    }

    /// ⌘Z: puts back what the last action changed (to every message, or contact, it was done
    /// to). Returns it.
    pub fn undo(&mut self, cx: &mut Context<Self>) -> Result<Option<Undo>> {
        let undone = self.actions.undo(cx.store())?;
        if undone.is_some() {
            cx.emit(MailEvent::Changed);
        }
        Ok(undone)
    }

    /// ⇧⌘Z: does what ⌘Z undid last again, without asking again. Returns it.
    pub fn redo(&mut self, cx: &mut Context<Self>) -> Result<Option<Undo>> {
        let redone = self.actions.redo(cx.store())?;
        if redone.is_some() {
            cx.emit(MailEvent::Changed);
        }
        Ok(redone)
    }

    /// Empties the Trash: everything in it deleted for good, after asking (`confirm.rs`).
    /// Returns how many messages went.
    pub fn empty_trash(&mut self, cx: &mut Context<Self>) -> Result<usize> {
        let destroyed = self.actions.empty_trash(cx.store())?;
        Ok(deleted(destroyed, cx))
    }

    /// "Permanently delete this thread", under a thread in the Trash, after asking (`confirm.rs`):
    /// the thread of message `id` deleted for good (`Actions::delete_thread`). Returns how many
    /// messages went.
    pub fn delete_thread(&mut self, id: EmailId, cx: &mut Context<Self>) -> Result<usize> {
        let destroyed = self.actions.delete_thread(cx.store(), id)?;
        Ok(deleted(destroyed, cx))
    }

    /// Deletes for good what's been in the Trash or Spam its days (`Actions::purge`).
    fn purge(&mut self, cx: &mut Context<Self>) {
        let destroyed = self.actions.purge(cx.store());
        deleted(destroyed, cx);
    }

    /// Empties Spam ("Permanently delete all spam", under its mail), after asking
    /// (`confirm.rs`): what came in there before `before` (`Actions::empty_spam`). Returns how
    /// many messages went.
    pub fn empty_spam(&mut self, before: DateTime<Utc>, cx: &mut Context<Self>) -> Result<usize> {
        let destroyed = self.actions.empty_spam(cx.store(), before)?;
        Ok(deleted(destroyed, cx))
    }

    /// The switch on a contact's page (`core::set_contact_news`). Whether anything changed.
    pub fn set_contact_news(
        &mut self,
        contact: &Contact,
        news: bool,
        cx: &mut Context<Self>,
    ) -> Result<bool> {
        let changed = core::set_contact_news(cx.store(), contact, news)?;
        if changed {
            self.actions.forget_redo();
            cx.emit(MailEvent::Changed);
        }
        Ok(changed)
    }

    /// Saves a contact as edited, or a new one (`core::save_contact`): its id, or what's wrong.
    pub fn save_contact(
        &mut self,
        edit: &ContactEdit,
        cx: &mut Context<Self>,
    ) -> Result<ContactId> {
        let id = core::save_contact(cx.store(), edit)?;
        self.actions.forget_redo();
        crate::avatars::forget(id, cx);
        cx.emit(MailEvent::Changed);
        Ok(id)
    }

    /// Merges contacts `ids` into the first, keeping what's in `picks`, after asking
    /// (`confirm.rs`, `core::merge_contacts`). Its id.
    pub fn merge_contacts(
        &mut self,
        ids: &[ContactId],
        picks: &[MergePick],
        cx: &mut Context<Self>,
    ) -> Result<ContactId> {
        let into = core::merge_contacts(cx.store(), ids, picks)?;
        self.actions.forget_redo();
        for &id in ids {
            crate::avatars::forget(id, cx);
        }
        cx.emit(MailEvent::Changed);
        Ok(into)
    }

    /// A message open for a while (`email_view::MARK_READ_AFTER`) is marked read. That isn't an
    /// action to undo.
    pub fn mark_seen(&mut self, email_id: EmailId, cx: &mut Context<Self>) {
        let result = cx.store().set_seen(email_id, true);
        if let Some(true) = result.log_err(format_args!("mark message {email_id} read")) {
            cx.emit(MailEvent::Changed);
        }
    }
}

/// `destroyed` messages were deleted for good: the windows are told, if there were any.
fn deleted(destroyed: usize, cx: &mut Context<Mail>) -> usize {
    if destroyed > 0 {
        cx.emit(MailEvent::Changed);
    }
    destroyed
}
