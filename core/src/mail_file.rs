//! Mail from a JSON file, to try the app on real mail before there's a server (Phase 6):
//! `--mail FILE` fills a new database from it instead of the sample mail. The file is kept
//! outside the repo, with what it refers to.
//!
//! ```json
//! {
//!   "format": 1,
//!   "identity": { "name": "Me", "email": "me@example.com" },
//!   "senders": [{ "address": "a@b.sk", "approved": true, "news": false, "blocked": false }],
//!   "messages": [{
//!     "mailbox": "inbox", "seen": false,
//!     "from": "Name <a@b.sk>", "reply_to": "", "to": "Me <me@example.com>", "cc": "",
//!     "subject": "…", "received_at": "2026-11-25T07:41:00Z",
//!     "thread": "t1", "text": "…", "html": "<p>…</p>", "remote_images": 0,
//!     "attachments": [{ "name": "a.pdf", "type": "application/pdf", "file": "a/a.pdf",
//!                       "cid": "logo@x" }]
//!   }]
//! }
//! ```
//!
//! - `mailbox` is a mailbox's code (`inbox`, `later` (Get back to), `news` (the latest news),
//!   `news_archive`, `read_later`, `archive`, `sent`, `junk` or `spam`, `drafts`, `trash`,
//!   `blocked`), and the message goes there as it is: a sender's flags don't move it.
//! - Messages with the same `thread` are one thread (none: on its own), which is where the newest
//!   of its messages that came in is (they're added oldest first: `Store::insert_incoming`); mine
//!   sent go with it, and a draft or a message in the trash is on its own. `message_id` and
//!   `references` are its Message-ID header and the message ids of its References header, if it
//!   had them (`"<b@b.sk>"`, `["<a@b.sk>"]`).
//! - `text` and `html` are its parts (either may be left out); `text_format_flowed` and
//!   `text_delsp`, how its text part is written (`format=flowed`). An attachment's `file` is
//!   relative to the JSON file; `cid`, an inline image's content id, which the HTML refers to.
//! - A sender's flags apply to whoever sent one of the messages; anyone else is left out.
//! - Fields it doesn't know are skipped.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use serde::Deserialize;

use crate::address;
use crate::rich::TextFormat;
use crate::store::{Incoming, Mailbox, Store, ThreadId};

#[derive(Deserialize)]
struct MailFile {
    format: u32,
    identity: Option<Identity>,
    #[serde(default)]
    senders: Vec<SenderFlags>,
    messages: Vec<Message>,
}

#[derive(Deserialize)]
struct Identity {
    name: String,
    email: String,
}

#[derive(Deserialize)]
struct SenderFlags {
    address: String,
    #[serde(default)]
    approved: bool,
    #[serde(default)]
    news: bool,
    #[serde(default)]
    blocked: bool,
}

#[derive(Deserialize)]
struct Message {
    mailbox: String,
    #[serde(default)]
    seen: bool,
    from: String,
    #[serde(default)]
    reply_to: String,
    #[serde(default)]
    to: String,
    #[serde(default)]
    cc: String,
    #[serde(default)]
    bcc: String,
    #[serde(default)]
    subject: String,
    received_at: DateTime<Utc>,
    thread: Option<String>,
    text: Option<String>,
    html: Option<String>,
    #[serde(default)]
    text_format_flowed: bool,
    #[serde(default)]
    text_delsp: bool,
    #[serde(default)]
    remote_images: usize,
    #[serde(default)]
    attachments: Vec<AttachmentFile>,
    message_id: Option<String>,
    #[serde(default)]
    references: Vec<String>,
}

#[derive(Deserialize)]
struct AttachmentFile {
    name: String,
    #[serde(rename = "type")]
    mime_type: String,
    file: String,
    cid: Option<String>,
}

/// Adds the mail in the file at `path` to the store, all of it or nothing. How many messages.
pub fn load(store: &Store, path: &Path) -> Result<usize> {
    let json =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let file: MailFile =
        serde_json::from_str(&json).with_context(|| format!("reading {}", path.display()))?;
    if file.format != 1 {
        bail!("{} is format {}, not 1", path.display(), file.format);
    }
    let folder = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()?;
    store.in_transaction(|store| {
        if let Some(identity) = &file.identity {
            store.set_identity(&address::Address::new(&*identity.name, &*identity.email))?;
        }
        // Oldest first: the newest of a thread's messages that came in says where it is.
        let mut messages: Vec<(usize, &Message)> = file.messages.iter().enumerate().collect();
        messages.sort_by_key(|(_, message)| message.received_at);
        let mut threads: HashMap<&str, ThreadId> = HashMap::new();
        for (index, message) in messages {
            let mailbox = mailbox(&message.mailbox)
                .with_context(|| format!("message {index}: no mailbox {:?}", message.mailbox))?;
            let from = address::parse_list(&message.from)
                .into_iter()
                .next()
                .with_context(|| format!("message {index}: no sender in {:?}", message.from))?;
            let thread = message.thread.as_deref();
            let id = store.insert_incoming(&Incoming {
                mailbox,
                thread: thread.and_then(|thread| threads.get(thread).copied()),
                seen: message.seen,
                from,
                reply_to: &message.reply_to,
                to: &message.to,
                cc: &message.cc,
                bcc: &message.bcc,
                jmap_id: None,
                subject: &message.subject,
                text: message.text.as_deref().unwrap_or_default(),
                html: message.html.as_deref().unwrap_or_default(),
                format: TextFormat {
                    flowed: message.text_format_flowed,
                    delsp: message.text_delsp,
                },
                remote_images: message.remote_images,
                received_at: message.received_at,
                message_id: message.message_id.as_deref(),
                references: &message.references.join(" "),
            })?;
            for (number, attachment) in message.attachments.iter().enumerate() {
                let relative = Path::new(&attachment.file);
                anyhow::ensure!(
                    relative.is_relative(),
                    "message {index}: expected a relative attachment path"
                );
                let file = folder
                    .join(relative)
                    .canonicalize()
                    .with_context(|| format!("locating attachment {number} of message {index}"))?;
                anyhow::ensure!(
                    file.starts_with(&folder) && file.is_file(),
                    "message {index}: expected an attachment file inside the mail folder"
                );
                let data =
                    std::fs::read(&file).with_context(|| format!("reading {}", file.display()))?;
                let blob_id = format!("file-{index}-{number}");
                store.add_mock_blob(&blob_id, &data)?;
                let attachment_id = store.add_attachment(
                    id,
                    &attachment.name,
                    &attachment.mime_type,
                    data.len() as u64,
                    Some(&blob_id),
                )?;
                if let Some(cid) = &attachment.cid {
                    store.set_content_id(attachment_id, cid)?;
                }
            }
            // A draft and a message in the trash are threads of their own: the next joins another.
            if let Some(thread) = thread
                && !matches!(mailbox, Mailbox::Drafts | Mailbox::Trash)
                && !threads.contains_key(thread)
                && let Some(joined) = store.thread_of(id)?
            {
                threads.insert(thread, joined);
            }
        }
        // Flags after the mail: a sender's contact is made by their first message.
        for sender in &file.senders {
            if let Some(contact) = store.contact_of(&sender.address)? {
                store.set_sender_flags(contact, sender.approved, sender.news, sender.blocked)?;
            }
        }
        Ok(file.messages.len())
    })
}

/// A mailbox by its code; Spam's is `junk`, and `spam` is taken too.
fn mailbox(code: &str) -> Option<Mailbox> {
    match code {
        "spam" => Some(Mailbox::Junk),
        code => Mailbox::from_code(code),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"{
      "format": 1,
      "built_at": "2026-12-07T12:00:00Z",
      "identity": { "name": "Me", "email": "me@example.com" },
      "senders": [
        { "address": "jana@example.sk", "approved": true, "news": false, "blocked": false },
        { "address": "weekly@news.example", "approved": true, "news": true, "blocked": false },
        { "address": "nobody@example.com", "approved": true }
      ],
      "messages": [
        { "mailbox": "archive", "seen": true, "from": "Jana Nováková <jana@example.sk>",
          "to": "Me <me@example.com>", "subject": "Chata", "received_at": "2026-11-01T08:00:00Z",
          "thread": "t1", "text": "Ideme na chatu?", "eml": "eml/0001.eml",
          "attachments": [{ "name": "mapa.pdf", "type": "application/pdf", "size": 3,
                            "file": "files/mapa.pdf" },
                          { "name": "logo.png", "type": "image/png", "file": "files/logo.png",
                            "cid": "logo@example" }] },
        { "mailbox": "sent", "seen": true, "from": "Me <me@example.com>",
          "to": "Jana Nováková <jana@example.sk>", "subject": "Re: Chata",
          "received_at": "2026-11-01T09:00:00Z", "thread": "t1", "text": "Jasné." },
        { "mailbox": "inbox", "seen": false, "from": "Jana Nováková <jana@example.sk>",
          "to": "Me <me@example.com>", "subject": "Re: Chata",
          "received_at": "2026-11-02T10:00:00Z", "thread": "t1", "text": "Super!",
          "html": "<p>Super!</p>", "message_id": "<3@example.sk>",
          "references": ["<1@example.sk>", "<2@example.com>"] },
        { "mailbox": "news", "seen": false, "from": "Weekly <weekly@news.example>",
          "to": "me@example.com", "subject": "Issue 1", "received_at": "2026-11-03T06:00:00Z",
          "thread": null, "text": "News.", "html": null, "remote_images": 4 },
        { "mailbox": "inbox", "seen": false, "from": "stranger@example.org",
          "to": "me@example.com", "subject": "Hello", "received_at": "2026-11-04T06:00:00Z",
          "text": "Hi." },
        { "mailbox": "spam", "from": "Offers <offers@spammy.example>", "to": "me@example.com",
          "subject": "You won", "received_at": "2026-11-05T06:00:00Z", "text": "Click." }
      ]
    }"#;

    fn loaded() -> (Store, tempfile::TempDir) {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join("files")).unwrap();
        std::fs::write(folder.path().join("files/mapa.pdf"), b"PDF").unwrap();
        std::fs::write(folder.path().join("files/logo.png"), b"PNG!").unwrap();
        let path = folder.path().join("mail.json");
        std::fs::write(&path, FILE).unwrap();
        let store = Store::open_in_memory().unwrap();
        assert_eq!(load(&store, &path).unwrap(), 6);
        (store, folder)
    }

    #[test]
    fn messages_go_where_the_file_says_a_thread_where_its_newest_that_came_in_is() {
        let (store, _folder) = loaded();
        let inbox = store.emails(Mailbox::Inbox, 10).unwrap();
        // Chata was archived, but Jana's answer to it is in the inbox: all of it is.
        let subjects: Vec<&str> = inbox.iter().map(|email| email.subject.as_str()).collect();
        assert_eq!(subjects, ["Hello", "Re: Chata", "Chata"]);
        assert_eq!(inbox.iter().filter(|email| !email.seen).count(), 2);
        assert!(store.emails(Mailbox::Archive, 10).unwrap().is_empty());
        assert_eq!(store.emails(Mailbox::Sent, 10).unwrap().len(), 1);
        assert_eq!(
            store.emails(Mailbox::Junk, 10).unwrap()[0].subject,
            "You won"
        );
        let news = store.emails(Mailbox::News, 10).unwrap();
        assert_eq!(news[0].subject, "Issue 1");
        let issue = store.email(news[0].id).unwrap().unwrap();
        assert_eq!(issue.body, "News.");
        assert!(!issue.has_html);
        assert_eq!(issue.remote_images, 4);
        assert_eq!(issue.received_at.to_rfc3339(), "2026-11-03T06:00:00+00:00");
    }

    #[test]
    fn a_thread_is_the_messages_with_its_key() {
        let (store, _folder) = loaded();
        let reply = store.emails(Mailbox::Inbox, 10).unwrap();
        let reply = reply
            .iter()
            .find(|email| email.subject == "Re: Chata")
            .unwrap();
        let thread = store.thread(reply.id).unwrap();
        let subjects: Vec<_> = thread.iter().map(|email| email.subject.as_str()).collect();
        assert_eq!(subjects, ["Chata", "Re: Chata", "Re: Chata"]);
        let hello = store.emails(Mailbox::Inbox, 10).unwrap();
        let hello = hello.iter().find(|email| email.subject == "Hello").unwrap();
        assert_eq!(store.thread(hello.id).unwrap().len(), 1);
    }

    #[test]
    fn senders_get_their_flags_and_the_rest_are_new() {
        let (store, _folder) = loaded();
        let jana = store.sender("jana@example.sk").unwrap().unwrap();
        assert!(jana.approved && !jana.news);
        assert!(store.sender("weekly@news.example").unwrap().unwrap().news);
        assert!(
            !store
                .sender("stranger@example.org")
                .unwrap()
                .unwrap()
                .approved
        );
        assert!(store.sender("nobody@example.com").unwrap().is_none());
        // My own mail (here only sent) makes no sender to approve: my address is mine.
        assert!(store.sender("me@example.com").unwrap().unwrap().me);
        assert_eq!(store.identity().unwrap().header(), "Me <me@example.com>");
    }

    #[test]
    fn attachments_come_from_their_files() {
        let (store, _folder) = loaded();
        let inbox = store.emails(Mailbox::Inbox, 10).unwrap();
        let chata = inbox.iter().find(|email| email.subject == "Chata").unwrap();
        let attachments = store.attachments(chata.id).unwrap();
        assert_eq!(attachments.len(), 2);
        assert_eq!(attachments[0].name, "mapa.pdf");
        assert_eq!(attachments[0].size, 3);
        assert_eq!(attachments[0].content_id, None);
        assert_eq!(attachments[1].content_id.as_deref(), Some("logo@example"));
    }

    #[test]
    fn message_ids_and_references_are_kept() {
        let (_store, folder) = loaded();
        let db = folder.path().join("mail.sqlite");
        let store = Store::open(&db).unwrap();
        load(&store, &folder.path().join("mail.json")).unwrap();
        let headers: Vec<(Option<String>, String)> = rusqlite::Connection::open(&db)
            .unwrap()
            .prepare("SELECT message_id, references_header FROM emails WHERE body = 'Super!'")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            headers,
            [(
                Some("<3@example.sk>".to_string()),
                "<1@example.sk> <2@example.com>".to_string()
            )]
        );
    }

    /// The operator's mail, where it's there (git ignores it): a file `references/mail/build.py`
    /// wrote reads here as it is.
    #[test]
    fn the_operators_mail_file_loads() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../references/mail/mail.json");
        if !path.exists() {
            return;
        }
        let store = Store::open_in_memory().unwrap();
        assert!(load(&store, &path).unwrap() > 0);
    }

    #[test]
    fn attachments_must_be_files_inside_the_mail_folder() {
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside");
        std::fs::write(&outside, b"private").unwrap();
        let folder = dir.path().join("mail");
        std::fs::create_dir(&folder).unwrap();
        std::os::unix::fs::symlink(&outside, folder.join("link")).unwrap();
        let path = folder.join("mail.json");
        let store = Store::open_in_memory().unwrap();
        for bad in ["../outside", "link", ".", outside.to_str().unwrap()] {
            std::fs::write(
                &path,
                FILE.replace("files/mapa.pdf", bad)
                    .replace("files/logo.png", bad),
            )
            .unwrap();
            assert!(load(&store, &path).is_err());
            assert!(store.is_empty().unwrap());
        }
    }

    #[test]
    fn incoming_mail_claiming_my_address_is_mine_but_loads_nothing_remote() {
        let (_, folder) = loaded();
        let path = folder.path().join("mail.json");
        std::fs::write(
            &path,
            FILE.replace("stranger@example.org", "me@example.com"),
        )
        .unwrap();
        let store = Store::open_in_memory().unwrap();
        load(&store, &path).unwrap();
        // Anyone can write my address on their mail: nothing remote loads from it.
        let claimed = (store.emails(Mailbox::Inbox, 10).unwrap().into_iter())
            .find(|email| email.from.email == "me@example.com")
            .unwrap();
        assert!(store.sender_of(claimed.id).unwrap().unwrap().me);
        let email = store.email(claimed.id).unwrap().unwrap();
        assert_eq!(
            store.remote_content(&email),
            crate::store::RemoteContent::Blocked
        );
        assert_eq!(store.contacts().unwrap().iter().filter(|c| c.me).count(), 1);
    }

    #[test]
    fn a_bad_file_adds_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("mail.json");
        // The attachment's file isn't there: the messages before it go too.
        std::fs::write(&path, FILE).unwrap();
        let store = Store::open_in_memory().unwrap();
        assert!(load(&store, &path).is_err());
        assert!(store.is_empty().unwrap());
        std::fs::write(&path, FILE.replace(r#""format": 1"#, r#""format": 2"#)).unwrap();
        assert!(load(&store, &path).is_err());
    }
}
