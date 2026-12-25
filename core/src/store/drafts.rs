//! Editing, discarding and sending drafts, including their queued changes and undo snapshots.

use anyhow::{Result, bail};
use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension, params};

use super::{
    Attachment, Change, DeletedDraft, Draft, EmailId, Mailbox, Role, Store, ThreadId, ThreadState,
    preview, settings::with_signature, timestamp,
};
use crate::{address, rich::Rich};

impl Store {
    /// Saves a draft, new (`id` is `None`) or again. Returns its id: another than `id` if that's
    /// no longer a draft in Drafts (deleted on the server, sent or moved to the Trash from another
    /// window meanwhile). That one's left alone, and what's written is kept as a new draft.
    pub fn save_draft(
        &self,
        id: Option<EmailId>,
        draft: &Draft,
        at: DateTime<Utc>,
    ) -> Result<EmailId> {
        self.in_transaction(|store| {
            let id = store.write_draft(id, draft, at)?;
            store.record_change(id, Change::Draft)?;
            Ok(id)
        })
    }

    /// `save_draft`, with the message's `files`. A new draft has none of its own yet: they're
    /// carried onto it as it's saved (`carry_attachments`), and its rows for them returned. All of
    /// it is saved, or nothing. Saved again, the draft has its files already: `None`.
    pub fn save_draft_with_files(
        &self,
        id: Option<EmailId>,
        draft: &Draft,
        files: &[Attachment],
        at: DateTime<Utc>,
    ) -> Result<(EmailId, Option<Vec<Attachment>>)> {
        self.in_transaction(|store| {
            let saved = store.save_draft(id, draft, at)?;
            if id == Some(saved) {
                return Ok((saved, None));
            }
            Ok((saved, Some(store.carry_attachments(saved, files)?)))
        })
    }

    fn write_draft(
        &self,
        id: Option<EmailId>,
        draft: &Draft,
        at: DateTime<Utc>,
    ) -> Result<EmailId> {
        let me = self.identity()?;
        if let Some(id) = id {
            let updated = self.connection.execute(
                "UPDATE emails SET to_addresses = ?2, cc_addresses = ?3, subject = ?4,
                     body = ?5, language = ?6, received_at = ?7, from_name = ?8,
                     from_address = ?9, preview = ?10, rich = ?11, bcc_addresses = ?12,
                     html = NULL, remote_images = 0
                 WHERE id = ?1 AND role = 'draft'
                   AND (SELECT mailbox FROM threads WHERE id = thread_id) IS NOT 'trash'",
                params![
                    id,
                    draft.to,
                    draft.cc,
                    draft.subject,
                    draft.body,
                    draft.language,
                    timestamp(at),
                    me.name,
                    me.email,
                    preview(&draft.body),
                    draft.rich,
                    draft.bcc,
                ],
            )?;
            if updated > 0 {
                return Ok(id);
            }
        }
        // What it answers may be gone meanwhile (deleted for good): then it answers none.
        let in_reply_to = match draft.in_reply_to {
            Some(original) if self.thread_of(original)?.is_some() => Some(original),
            _ => None,
        };
        // A purge can clear the foreign key before this draft is sent.
        let references = match in_reply_to {
            Some(original) => self.references_after(original)?,
            None => String::new(),
        };
        // A thread of its own until it's sent (`send_draft`).
        let thread = self.new_thread(None)?;
        self.connection.execute(
            "INSERT INTO emails (thread_id, role, seen, from_name, from_address,
                                 to_addresses, cc_addresses, subject, body, language,
                                 received_at, in_reply_to, preview, rich, bcc_addresses,
                                 references_header)
             VALUES (?1, 'draft', 1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                thread,
                me.name,
                me.email,
                draft.to,
                draft.cc,
                draft.subject,
                draft.body,
                draft.language,
                timestamp(at),
                in_reply_to,
                preview(&draft.body),
                draft.rich,
                draft.bcc,
                references,
            ],
        )?;
        Ok(EmailId(self.connection.last_insert_rowid()))
    }

    /// Deletes a draft for good (discarded, deleted, or emptied before it was closed), its thread
    /// (its own) with it, and what was noted for the server about it; the server's copy, if it
    /// has one, is to be destroyed (`Change::Destroy`). Not one in the Trash (from before drafts
    /// were deleted for good: the Trash deletes those). Returns it as it was, for an undo
    /// (`restore_draft`); `None` if it isn't a draft there.
    pub fn delete_draft(&self, id: EmailId) -> Result<Option<DeletedDraft>> {
        self.in_transaction(|store| {
            let Some(email) = store
                .email(id)?
                .filter(|email| email.mailbox == Mailbox::Drafts)
            else {
                return Ok(None);
            };
            let pending = store.queued_changes(id)?;
            let gone = store.connection.query_row(
                "SELECT html, preview, message_id, references_header, jmap_id,
                        server_mailboxes, keywords FROM emails WHERE id = ?1",
                [id],
                |row| {
                    Ok(DeletedDraft {
                        email,
                        html: row.get("html")?,
                        preview: row.get("preview")?,
                        message_id: row.get("message_id")?,
                        references: row.get("references_header")?,
                        jmap_id: row.get("jmap_id")?,
                        server_mailboxes: row.get("server_mailboxes")?,
                        keywords: row.get("keywords")?,
                        pending,
                    })
                },
            )?;
            store.discard_edits(id)?;
            if let Some(jmap_id) = &gone.jmap_id {
                store.record_change(id, Change::Destroy(jmap_id.clone()))?;
            }
            store
                .connection
                .execute("DELETE FROM emails WHERE id = ?1", [id])?;
            Ok(Some(gone))
        })
    }

    /// Puts a draft deleted for good back (an undo of `delete_draft`), as it was: under its own
    /// id, in its own thread again, in Drafts. The server's copy is still its, if it hasn't been
    /// told to destroy it yet (the change withdrawn); told, it's a new draft to the server. Either
    /// way a revision goes to the server (`Change::Draft`): another app may have deleted its copy
    /// meanwhile, which the server needn't say if it was made since the sync last asked.
    pub fn restore_draft(&self, gone: &DeletedDraft) -> Result<()> {
        self.in_transaction(|store| {
            let email = &gone.email;
            let withdrawn = match &gone.jmap_id {
                Some(jmap_id) => {
                    store.connection.execute(
                        "DELETE FROM pending_changes WHERE email_id = ?1 AND change = ?2",
                        params![email.id, Change::Destroy(jmap_id.clone()).code()],
                    )? > 0
                }
                None => false,
            };
            // What it answers may be gone meanwhile (deleted for good): then it answers none.
            let in_reply_to = match email.in_reply_to {
                Some(original) if store.thread_of(original)?.is_some() => Some(original),
                _ => None,
            };
            store
                .connection
                .execute("INSERT INTO threads (id) VALUES (?1)", [email.thread_id])?;
            store.connection.execute(
                "INSERT INTO emails (id, thread_id, role, seen, from_name, from_address,
                                     to_addresses, cc_addresses, bcc_addresses, subject, body,
                                     rich, preview, language, received_at, in_reply_to, jmap_id,
                                     html, reply_to, remote_images, message_id, references_header,
                                     server_mailboxes, keywords)
                 VALUES (?1, ?2, 'draft', ?21, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                         ?15, ?16, ?17, ?18, ?19, ?20, ?22, ?23)",
                params![
                    email.id,
                    email.thread_id,
                    email.from.name,
                    email.from.email,
                    email.to,
                    email.cc,
                    email.bcc,
                    email.subject,
                    email.body,
                    email.rich,
                    gone.preview,
                    email.language,
                    timestamp(email.received_at),
                    in_reply_to,
                    gone.jmap_id.as_ref().filter(|_| withdrawn),
                    gone.html, email.reply_to, email.remote_images, gone.message_id,
                    gone.references, email.seen,
                    gone.server_mailboxes.as_ref().filter(|_| withdrawn),
                    gone.keywords.as_ref().filter(|_| withdrawn),
                ],
            )?;
            for attachment in &email.attachments {
                store.connection.execute(
                    "INSERT INTO attachments (id, email_id, name, mime_type, size, blob_id, path, content_id)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![attachment.id, email.id, attachment.name, attachment.mime_type,
                        attachment.size, attachment.blob_id,
                        attachment.path.as_ref().map(|path| path.to_string_lossy()), attachment.content_id],
                )?;
            }
            if withdrawn {
                for change in &gone.pending {
                    if matches!(change, Change::Destroy(_)) { continue; }
                    store.record_change(email.id, change.clone())?;
                }
            }
            store.record_change(email.id, Change::Draft)?;
            Ok(())
        })
    }

    /// Sends a saved draft: its body gets the signature, it's mine sent (in Sent), and the
    /// language it was written in is remembered for its recipients. A reply joins the thread of
    /// what it answers, which comes out of the Trash if it's there (back where it was). It gets a
    /// Message-ID of its own (so the sync can tell whether the server has it already, after a
    /// send that timed out), and a reply the References of what it answers. One to anyone
    /// blocked is refused (`blocked_recipients`), and stays a draft. (Phase 6 submits it over
    /// JMAP.)
    pub fn send_draft(&self, id: EmailId, signature: &str, at: DateTime<Utc>) -> Result<()> {
        self.in_transaction(|store| {
            let Some(email) = store.email(id)? else {
                bail!("the draft is gone");
            };
            if email.mailbox != Mailbox::Drafts {
                bail!("message {id} isn't a draft in Drafts");
            }
            for header in [
                &email.from.name,
                &email.from.email,
                &email.to,
                &email.cc,
                &email.bcc,
                &email.subject,
            ] {
                if header.contains(['\r', '\n', '\0']) {
                    bail!("a message header contains a line break or null character");
                }
            }
            if !address::is_valid(&email.from.email) {
                bail!("invalid sender address");
            }
            address::validate_recipients(&email.to, &email.cc, &email.bcc)
                .map_err(anyhow::Error::msg)?;
            // Nothing goes to anyone blocked.
            let lists = [email.to.as_str(), email.cc.as_str(), email.bcc.as_str()];
            if let Some(blocked) = store.blocked_recipients(&lists)?.first() {
                bail!("{} is blocked", blocked.address);
            }
            let message_id = new_message_id(&email.from.email, id, at);
            let references = match email.in_reply_to {
                Some(original) => {
                    if store
                        .email(original)?
                        .is_some_and(|e| e.role == Role::Draft)
                    {
                        bail!("can't reply to a draft");
                    }
                    store.references_after(original)?
                }
                None => store.connection.query_row(
                    "SELECT references_header FROM emails WHERE id = ?1",
                    [id],
                    |row| row.get(0),
                )?,
            };
            if references.contains(['\r', '\n', '\0']) {
                bail!("invalid reply headers");
            }
            // Written as rich text, it goes as HTML too (our subset), and its text from that. The
            // signature goes above a reply's quote, or a forward's message.
            let rich = email.rich.as_deref().and_then(Rich::from_json);
            let (body, html, rich) = match rich {
                Some(rich) => {
                    let rich = attached_only(&rich, &email.attachments)
                        .with_signature_above(signature, email.in_reply_to.is_some());
                    (
                        rich.to_text(),
                        Some(rich.to_html_document()),
                        Some(rich.to_json()),
                    )
                }
                None => (with_signature(&email.body, signature), None, None),
            };
            store.connection.execute(
                "UPDATE emails SET role = 'sent', body = ?2, received_at = ?3, preview = ?4,
                     html = ?5, rich = ?6, message_id = ?7, references_header = ?8
                 WHERE id = ?1",
                params![
                    id,
                    body,
                    timestamp(at),
                    preview(&body),
                    html,
                    rich,
                    message_id,
                    references
                ],
            )?;
            store.record_change(id, Change::Send)?;
            if let Some(original) = email.in_reply_to {
                store.join_thread_of(id, original)?;
            }
            if let Some(language) = email.language {
                for recipient in address::parse_list(&email.to) {
                    store.remember_language(&recipient.email, language)?;
                }
            }
            Ok(())
        })
    }

    /// Puts the message with `id` (mine, sent) in the thread of `original`, the one it answers,
    /// bringing that thread out of the Trash if it's there: back where it was, or, with nothing
    /// saying where (it came in to the Trash), where its sender's mail goes. Nothing for the
    /// server: it works the thread out from the headers.
    fn join_thread_of(&self, id: EmailId, original: EmailId) -> Result<()> {
        let Some(thread) = self.thread_of(original)? else {
            return Ok(());
        };
        let place: Option<(Option<Mailbox>, Option<Mailbox>)> = self
            .connection
            .query_row(
                "SELECT mailbox, trashed_from FROM threads WHERE id = ?1",
                [thread],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        if let Some((Some(Mailbox::Trash), back)) = place {
            self.set_thread_state(
                thread,
                ThreadState {
                    mailbox: match back {
                        Some(back) => Some(back),
                        None => self.new_mails_place(thread)?,
                    },
                    ..ThreadState::default()
                },
            )?;
        }
        self.move_to_thread(id, thread)
    }

    /// Where the mail that came in `thread` goes as new mail does: the latest news if its latest
    /// sender is in the news, Sort through if not. `None` with none come in: in no drawer.
    fn new_mails_place(&self, thread: ThreadId) -> Result<Option<Mailbox>> {
        let news: Option<Option<bool>> = self
            .connection
            .query_row(
                "SELECT (SELECT c.news FROM contact_addresses a
                         JOIN contacts c ON c.id = a.contact_id WHERE a.id = e.from_address_id)
                 FROM emails e WHERE e.thread_id = ?1 AND e.role = 'received'
                 ORDER BY e.received_at DESC, e.id DESC LIMIT 1",
                [thread],
                |row| row.get(0),
            )
            .optional()?;
        Ok(news.map(|news| match news {
            Some(true) => Mailbox::News,
            _ => Mailbox::Inbox,
        }))
    }

    /// The References of a reply to `original` (RFC 5322): its References, then its Message-ID.
    fn references_after(&self, original: EmailId) -> Result<String> {
        let found: Option<(Option<String>, String)> = self
            .connection
            .query_row(
                "SELECT message_id, references_header FROM emails WHERE id = ?1",
                [original],
                |row| Ok((row.get("message_id")?, row.get("references_header")?)),
            )
            .optional()?;
        let Some((message_id, references)) = found else {
            return Ok(String::new());
        };
        let ids = references.split_whitespace().chain(message_id.as_deref());
        Ok(ids.collect::<Vec<_>>().join(" "))
    }
}

/// `rich` without the inline images (`cid:`) none of `attachments` is: a forward's whose file
/// was taken off it. Their parts aren't sent, so neither are they.
pub(super) fn attached_only(rich: &Rich, attachments: &[super::Attachment]) -> Rich {
    rich.with_inline_images(|content_id, _| {
        let attached = (attachments.iter())
            .any(|attachment| attachment.content_id.as_deref() == Some(content_id));
        (!attached).then(String::new)
    })
}

/// A Message-ID for a message sent from `from`, unique without asking anyone: when, its id
/// here and a random number, at the sender's domain.
pub(super) fn new_message_id(from: &str, id: EmailId, at: DateTime<Utc>) -> String {
    use std::hash::{BuildHasher, RandomState};
    let random = RandomState::new().hash_one((id, at));
    let domain = match address::domain(from) {
        domain if domain.is_empty() => "wavelope.invalid".to_string(),
        domain => domain,
    };
    format!("<{}.{id}.{random:016x}@{domain}>", at.timestamp_millis())
}
