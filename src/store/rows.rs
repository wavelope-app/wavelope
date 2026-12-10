//! Reading rows: the columns each query selects, and the structs made from them.

use std::path::PathBuf;

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::Row;

use super::{Attachment, Email, EmailSummary, PREVIEW_SOURCE_CHARS, preview};
use crate::address::Address;

/// The message `?1` and what's in its thread with it, as `e`: not drafts, nor the trash (but
/// itself).
pub(super) const IN_THREAD: &str = "(e.id = ?1
    OR (e.thread_id = (SELECT thread_id FROM emails WHERE id = ?1)
        AND e.mailbox NOT IN ('drafts', 'trash')))";

/// A whole message (`email_row`), as `e`, without its attachments.
pub(super) const EMAIL_SELECT: &str =
    "SELECT e.id, e.mailbox, e.also_in, e.seen, e.from_name, e.from_address, e.reply_to,
        e.to_addresses, e.cc_addresses, e.subject, e.body, e.remote_images, e.language,
        e.received_at, e.in_reply_to, e.trashed_from, e.html IS NOT NULL AS has_html, e.rich
     FROM emails e";

pub(super) fn email_row(row: &Row) -> rusqlite::Result<Email> {
    Ok(Email {
        id: row.get("id")?,
        mailbox: row.get("mailbox")?,
        also_in: row.get("also_in")?,
        seen: row.get("seen")?,
        from: Address::new(
            row.get::<_, String>("from_name")?,
            row.get::<_, String>("from_address")?,
        ),
        reply_to: row.get("reply_to")?,
        to: row.get("to_addresses")?,
        cc: row.get("cc_addresses")?,
        subject: row.get("subject")?,
        body: row.get("body")?,
        remote_images: row.get::<_, i64>("remote_images")? as usize,
        language: row.get("language")?,
        received_at: timestamp_column(row, "received_at")?,
        in_reply_to: row.get("in_reply_to")?,
        attachments: Vec::new(),
        trashed_from: row.get("trashed_from")?,
        has_html: row.get("has_html")?,
        rich: row.get("rich")?,
    })
}

/// `substr` counts characters, so the preview never splits a multi-byte character.
/// A message as a list shows it (`summary_row`), as `e`. Each query builds its SQL from it once
/// (a `LazyLock`).
pub(super) fn summary_select() -> String {
    format!(
        "SELECT e.id, e.mailbox, e.also_in, e.seen, e.from_name, e.from_address, e.to_addresses,
                e.subject,
                CASE WHEN e.preview IS NULL THEN substr(e.body, 1, {PREVIEW_SOURCE_CHARS}) END
                    AS body_start,
                e.received_at,
                (SELECT count(*) FROM attachments a WHERE a.email_id = e.id) AS attachment_count,
                coalesce((SELECT s.approved FROM senders s WHERE s.address = e.from_address), 1)
                    AS sender_approved,
                e.trashed_from,
                CASE WHEN e.thread_id IS NULL THEN 1
                     ELSE (SELECT count(*) FROM emails t WHERE t.thread_id = e.thread_id
                           AND (t.id = e.id OR t.mailbox NOT IN ('drafts', 'trash')))
                END AS thread_size,
                e.preview
         FROM emails e"
    )
}

pub(super) fn summary_row(row: &Row) -> rusqlite::Result<EmailSummary> {
    Ok(EmailSummary {
        id: row.get("id")?,
        mailbox: row.get("mailbox")?,
        also_in: row.get("also_in")?,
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
        attachments: row.get::<_, i64>("attachment_count")? as usize,
        sender_approved: row.get("sender_approved")?,
        trashed_from: row.get("trashed_from")?,
        thread_size: row.get::<_, i64>("thread_size")? as usize,
    })
}

pub(super) fn attachment_row(row: &Row) -> rusqlite::Result<Attachment> {
    let path: Option<String> = row.get("path")?;
    Ok(Attachment {
        id: row.get("id")?,
        email_id: row.get("email_id")?,
        name: row.get("name")?,
        mime_type: row.get("mime_type")?,
        size: row.get::<_, i64>("size")? as u64,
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
