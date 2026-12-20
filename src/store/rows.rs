//! Reading rows: the columns each query selects, and the structs made from them.

use std::path::PathBuf;

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::Row;

use super::{Attachment, Email, EmailSummary, Mailbox, PREVIEW_SOURCE_CHARS, Unsent, preview};
use crate::address::Address;

/// The mailbox the message `e` is in, in its thread `t`, as `Role::mailbox_in` has it: mail that
/// came in is where its thread is; mine is in Sent or Drafts, or in the Trash with its thread.
pub(super) const MAILBOX_OF: &str =
    "CASE WHEN e.role = 'received' THEN coalesce(t.mailbox, 'inbox')
         WHEN t.mailbox IS 'trash' THEN 'trash'
         WHEN e.role = 'sent' THEN 'sent' ELSE 'drafts' END";

/// Who a message `e` is from, by name: for mail that came in, the name of the contact its address
/// is (`from_address_id`; edited, it's shown wherever their mail is), or, without one, as the
/// message has it.
const FROM_NAME: &str = "coalesce(nullif(
         (SELECT c.name FROM contact_addresses ca JOIN contacts c ON c.id = ca.contact_id
          WHERE ca.id = e.from_address_id), ''), e.from_name) AS from_name";

/// What's said of a message's place, as `e` in its thread `t`: its role, its mailbox, and its
/// thread's.
fn place_columns() -> String {
    format!(
        "e.thread_id, e.role, {MAILBOX_OF} AS mailbox, t.mailbox AS thread_mailbox,
         t.trashed_from, t.held_out_of"
    )
}

/// Whether the message `e` is mine and its sending still queued, in a database that syncs
/// (`Unsent`, read by `unsent`): `unsent_error`, '' while it waits and why once it's refused,
/// and `unsent_retry`, when it's tried again. A database without an account (both `server` and
/// `username`, as `Store::sync_account` reads them) never sends what's queued: none.
fn unsent_columns() -> String {
    let queued = "FROM pending_changes p
         WHERE p.email_id = e.id AND p.change = 'send' AND e.role = 'sent'
           AND (SELECT count(*) FROM sync_state WHERE key IN ('server', 'username')) = 2
         ORDER BY p.id DESC LIMIT 1";
    format!(
        "(SELECT coalesce(p.last_error, '') {queued}) AS unsent_error,
         (SELECT p.retry_at {queued}) AS unsent_retry"
    )
}

/// What `unsent_columns` say of a message's sending: none once it's sent (or never to be), and
/// held while its thread is in the Trash (`thread_mailbox`, of `place_columns`).
fn unsent(row: &Row) -> rusqlite::Result<Option<Unsent>> {
    let Some(error) = row.get::<_, Option<String>>("unsent_error")? else {
        return Ok(None);
    };
    if row.get::<_, Option<Mailbox>>("thread_mailbox")? == Some(Mailbox::Trash) {
        let reason = (!error.is_empty()).then_some(error);
        return Ok(Some(Unsent::Trashed { reason }));
    }
    if error.is_empty() {
        return Ok(Some(Unsent::Waiting));
    }
    let retry_at = row.get::<_, Option<String>>("unsent_retry")?;
    Ok(Some(Unsent::Refused {
        reason: error,
        retry_at: retry_at.as_deref().and_then(parse_timestamp),
    }))
}

/// A whole message (`email_row`), as `e` in its thread `t`, without its attachments.
pub(super) fn email_select() -> String {
    format!(
        "SELECT e.id, {}, e.seen, {FROM_NAME}, e.from_address, e.reply_to, e.to_addresses,
                e.cc_addresses, e.bcc_addresses, e.subject, e.body, e.remote_images, e.language,
                e.received_at, e.in_reply_to, e.html IS NOT NULL AS has_html, e.rich, {}
         FROM emails e JOIN threads t ON t.id = e.thread_id",
        place_columns(),
        unsent_columns()
    )
}

pub(super) fn email_row(row: &Row) -> rusqlite::Result<Email> {
    Ok(Email {
        id: row.get("id")?,
        thread_id: row.get("thread_id")?,
        role: row.get("role")?,
        mailbox: row.get("mailbox")?,
        thread_mailbox: row.get("thread_mailbox")?,
        seen: row.get("seen")?,
        from: Address::new(
            row.get::<_, String>("from_name")?,
            row.get::<_, String>("from_address")?,
        ),
        reply_to: row.get("reply_to")?,
        to: row.get("to_addresses")?,
        cc: row.get("cc_addresses")?,
        bcc: row.get("bcc_addresses")?,
        subject: row.get("subject")?,
        body: row.get("body")?,
        remote_images: row.get("remote_images")?,
        language: row.get("language")?,
        received_at: timestamp_column(row, "received_at")?,
        in_reply_to: row.get("in_reply_to")?,
        attachments: Vec::new(),
        trashed_from: row.get("trashed_from")?,
        held_out_of: row.get("held_out_of")?,
        has_html: row.get("has_html")?,
        rich: row.get("rich")?,
        unsent: unsent(row)?,
    })
}

/// A message as a list shows it (`summary_row`), as `e` in its thread `t`. Each query builds its
/// SQL from it once (a `LazyLock`). `substr` counts characters, so the preview never splits a
/// multi-byte character.
pub(super) fn summary_select() -> String {
    format!(
        "SELECT {} FROM emails e JOIN threads t ON t.id = e.thread_id",
        summary_columns("e.subject", "e.received_at")
    )
}

/// A thread's subject: its first message's, as its page has it.
pub(super) const THREAD_SUBJECT: &str = "(SELECT f.subject FROM emails f
    WHERE f.thread_id = e.thread_id ORDER BY f.received_at, f.id LIMIT 1)";

/// A list's row for each thread `t` (`summary_row`): its oldest message that came in unread, or,
/// all of it read, its newest, as `e`; under the thread's subject (`THREAD_SUBJECT`), dated when
/// it was last written in (`latest_at`), so the list is in the order its dates are. Unread while
/// any of it is, as the row's own message is: its folded corner is that message's, as its sheet
/// has it.
pub(super) fn thread_row_select() -> String {
    format!(
        "SELECT {} FROM threads t JOIN emails e ON e.id = coalesce(
             (SELECT u.id FROM emails u
              WHERE u.thread_id = t.id AND u.role = 'received' AND NOT u.seen
              ORDER BY u.received_at, u.id LIMIT 1),
             (SELECT n.id FROM emails n
              WHERE n.thread_id = t.id ORDER BY n.received_at DESC, n.id DESC LIMIT 1))",
        summary_columns(THREAD_SUBJECT, "t.latest_at")
    )
}

/// The columns `summary_row` reads, with the subject and the date from `subject` and
/// `received_at`.
pub(super) fn summary_columns(subject: &str, received_at: &str) -> String {
    format!(
        "e.id, {}, e.seen, {FROM_NAME}, e.from_address, e.to_addresses, {subject} AS subject,
         CASE WHEN e.preview IS NULL THEN substr(e.body, 1, {PREVIEW_SOURCE_CHARS}) END
             AS body_start,
         {received_at} AS received_at,
         (SELECT count(*) FROM attachments a WHERE a.email_id = e.id) AS attachment_count,
         coalesce((SELECT c.approved FROM contact_addresses ca
                   JOIN contacts c ON c.id = ca.contact_id
                   WHERE ca.id = e.from_address_id), 1) AS sender_approved,
         (SELECT count(*) FROM emails c WHERE c.thread_id = e.thread_id) AS thread_size,
         (SELECT ca.contact_id FROM contact_addresses ca WHERE ca.id = e.from_address_id)
             AS from_contact,
         e.preview, {}",
        place_columns(),
        unsent_columns()
    )
}

pub(super) fn summary_row(row: &Row) -> rusqlite::Result<EmailSummary> {
    Ok(EmailSummary {
        id: row.get("id")?,
        thread_id: row.get("thread_id")?,
        role: row.get("role")?,
        mailbox: row.get("mailbox")?,
        thread_mailbox: row.get("thread_mailbox")?,
        seen: row.get("seen")?,
        from: Address::new(
            row.get::<_, String>("from_name")?,
            row.get::<_, String>("from_address")?,
        ),
        to: row.get("to_addresses")?,
        subject: row.get("subject")?,
        preview: match row.get::<_, Option<String>>("preview")? {
            Some(preview) => preview,
            None => preview(
                &row.get::<_, Option<String>>("body_start")?
                    .unwrap_or_default(),
            ),
        },
        received_at: timestamp_column(row, "received_at")?,
        attachments: row.get("attachment_count")?,
        sender_approved: row.get("sender_approved")?,
        trashed_from: row.get("trashed_from")?,
        thread_size: row.get("thread_size")?,
        contact: row.get("from_contact")?,
        unsent: unsent(row)?,
    })
}

pub(super) fn attachment_row(row: &Row) -> rusqlite::Result<Attachment> {
    let path: Option<String> = row.get("path")?;
    Ok(Attachment {
        id: row.get("id")?,
        email_id: row.get("email_id")?,
        name: row.get("name")?,
        mime_type: row.get("mime_type")?,
        size: row.get("size")?,
        blob_id: row.get("blob_id")?,
        path: path.map(PathBuf::from),
        content_id: row.get("content_id")?,
    })
}

/// A timestamp column (`timestamp` wrote it), by name.
pub(super) fn timestamp_column(row: &Row, name: &str) -> rusqlite::Result<DateTime<Utc>> {
    let text: String = row.get(name)?;
    parse_timestamp(&text).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            row.as_ref().column_index(name).unwrap_or_default(),
            rusqlite::types::Type::Text,
            format!("bad timestamp {text}").into(),
        )
    })
}

pub(super) fn parse_timestamp(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|time| time.with_timezone(&Utc))
}

pub(super) fn timestamp(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Millis, true)
}
