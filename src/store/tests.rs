use chrono::{Duration, TimeZone};

use super::*;
use crate::rich::TextFormat;
use crate::spelling::Language;

fn at(minutes: i64) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 1, 9, 0, 0).unwrap() + Duration::minutes(minutes)
}

#[test]
fn remote_content_loads_only_for_my_own_mail_and_approved_senders() {
    let store = Store::open_in_memory().unwrap();
    crate::sample::seed_at(&store, Utc::now()).unwrap();
    let from = |address: &str| {
        let id: EmailId = store
            .connection
            .query_row(
                "SELECT id FROM emails WHERE from_address = ?1 LIMIT 1",
                [address],
                |row| row.get(0),
            )
            .unwrap();
        store.email(id).unwrap().unwrap()
    };
    let remote = |email: &Email| store.remote_content(email);
    assert_eq!(
        remote(&from("maria@acme-design.com")),
        RemoteContent::Allowed
    );
    // A new sender, a blocked one.
    assert_eq!(remote(&from("emma@talenthub.io")), RemoteContent::Blocked);
    assert_eq!(
        remote(&from("kevin@growthloop-mail.com")),
        RemoteContent::Blocked
    );
    // No sender row at all: blocked too.
    let mut stranger = from("emma@talenthub.io");
    stranger.from = Address::new("", "nobody@example.org");
    assert_eq!(remote(&stranger), RemoteContent::Blocked);
    // Mine.
    let sent = store.emails(Mailbox::Sent, 1).unwrap()[0].id;
    assert_eq!(
        remote(&store.email(sent).unwrap().unwrap()),
        RemoteContent::Allowed
    );
}

fn incoming<'a>(from: &str, subject: &'a str, body: &'a str, minutes: i64) -> Incoming<'a> {
    Incoming {
        mailbox: Mailbox::Inbox,
        seen: false,
        from: Address::new("", from),
        reply_to: "",
        to: "me@example.com",
        cc: "",
        subject,
        text: body,
        html: "",
        format: TextFormat::default(),
        remote_images: 0,
        received_at: at(minutes),
        message_id: None,
        references: "",
    }
}

fn subjects(emails: &[EmailSummary]) -> Vec<&str> {
    emails.iter().map(|email| email.subject.as_str()).collect()
}

#[test]
fn lists_a_mailbox_newest_first_with_attachments_and_sender_state() {
    let store = Store::open_in_memory().unwrap();
    let first = store
        .insert_incoming(&incoming("a@x.com", "First", "one", 0))
        .unwrap();
    store
        .insert_incoming(&incoming("b@y.sk", "Second", "two", 5))
        .unwrap();
    store
        .add_attachment(first, "plan.pdf", "application/pdf", 2048, None)
        .unwrap();
    store.set_sender_approved("A@X.com", true).unwrap();

    let inbox = store.emails(Mailbox::Inbox, 10).unwrap();
    assert_eq!(subjects(&inbox), ["Second", "First"]);
    assert_eq!(inbox[1].attachments, 1);
    assert!(inbox[1].sender_approved);
    assert!(!inbox[0].sender_approved);
    assert_eq!(store.unseen_count(Mailbox::Inbox).unwrap(), 2);
    // Read, it isn't counted, a new sender's no more than an approved sender's.
    let seen = EmailState {
        mailbox: Mailbox::Inbox,
        also_in: None,
        seen: true,
    };
    store.set_email_state(inbox[0].id, seen).unwrap();
    assert_eq!(store.unseen_count(Mailbox::Inbox).unwrap(), 1);

    let email = store.email(first).unwrap().unwrap();
    assert_eq!(email.attachments[0].name, "plan.pdf");
    assert_eq!(email.attachments[0].size, 2048);
    let sender = store.sender("a@x.com").unwrap().unwrap();
    assert_eq!(sender.first_seen_at, Some(at(0)));
}

#[test]
fn state_changes_are_queued_for_the_server_and_can_be_put_back() {
    let store = Store::open_in_memory().unwrap();
    let id = store
        .insert_incoming(&incoming("a@x.com", "Hi", "", 0))
        .unwrap();
    let before = store.email_state(id).unwrap().unwrap();
    let archived = EmailState {
        mailbox: Mailbox::Archive,
        also_in: None,
        seen: true,
    };
    store.set_email_state(id, archived).unwrap();
    assert_eq!(store.email_state(id).unwrap(), Some(archived));
    store.set_email_state(id, before).unwrap();
    assert_eq!(store.email_state(id).unwrap(), Some(before));
    assert_eq!(
        store.pending_changes(id).unwrap(),
        ["mailbox=archive", "seen=1", "mailbox=inbox", "seen=0"]
    );
}

#[test]
fn a_failed_transaction_changes_nothing_even_inside_another() {
    let store = Store::open_in_memory().unwrap();
    let id = store
        .insert_incoming(&incoming("a@x.com", "Hi", "", 0))
        .unwrap();
    let archived = EmailState {
        mailbox: Mailbox::Archive,
        also_in: None,
        seen: true,
    };
    let result: Result<()> = store.in_transaction(|store| {
        store.in_transaction(|store| store.set_email_state(id, archived))?;
        bail!("something went wrong")
    });
    assert!(result.is_err());
    assert_eq!(
        store.email_state(id).unwrap().unwrap().mailbox,
        Mailbox::Inbox
    );
    assert!(store.pending_changes(id).unwrap().is_empty());
    // And the next one works.
    store.set_email_state(id, archived).unwrap();
    assert_eq!(
        store.pending_changes(id).unwrap(),
        ["mailbox=archive", "seen=1"]
    );
}

#[test]
fn a_sender_in_the_news_has_their_mail_filed_there() {
    let store = Store::open_in_memory().unwrap();
    let old = store
        .insert_incoming(&incoming("news@paper.sk", "Monday", "", 0))
        .unwrap();
    let ids = |moved: Vec<(EmailId, EmailState)>| -> Vec<EmailId> {
        moved.into_iter().map(|(id, _)| id).collect()
    };
    let moved = store.set_sender_news("news@paper.sk", true).unwrap();
    let inbox = EmailState {
        mailbox: Mailbox::Inbox,
        also_in: None,
        seen: false,
    };
    assert_eq!(moved, [(old, inbox)]);
    let later = store
        .insert_incoming(&incoming("News@Paper.sk", "Tuesday", "", 10))
        .unwrap();
    assert_eq!(
        subjects(&store.emails(Mailbox::News, 10).unwrap()),
        ["Tuesday", "Monday"]
    );
    assert!(store.emails(Mailbox::Inbox, 10).unwrap().is_empty());

    let back = store.set_sender_news("news@paper.sk", false).unwrap();
    assert_eq!(ids(back), [old, later]);
    assert_eq!(store.count(Mailbox::Inbox).unwrap(), 2);
}

#[test]
fn a_blocked_sender_has_their_mail_filed_in_blocked() {
    let store = Store::open_in_memory().unwrap();
    let inbox = store
        .insert_incoming(&incoming("offers@spammy.biz", "Deal", "", 0))
        .unwrap();
    let news = store
        .insert_incoming(&incoming("offers@spammy.biz", "Digest", "", 5))
        .unwrap();
    store.set_sender_news("offers@spammy.biz", true).unwrap();
    store
        .set_sender_approved("offers@spammy.biz", true)
        .unwrap();
    store
        .set_email_state(
            inbox,
            EmailState {
                mailbox: Mailbox::Inbox,
                also_in: None,
                seen: false,
            },
        )
        .unwrap();

    // Blocked: no longer approved nor in the news, their mail in the inbox and News moves.
    let moved = store.set_sender_blocked("Offers@Spammy.biz", true).unwrap();
    let ids: Vec<EmailId> = moved.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, [inbox, news]);
    assert_eq!(moved[1].1.mailbox, Mailbox::News);
    let sender = store.sender("offers@spammy.biz").unwrap().unwrap();
    assert!(sender.blocked && !sender.approved && !sender.news);
    assert_eq!(store.count(Mailbox::Blocked).unwrap(), 2);
    // Their later mail goes there too.
    let later = store
        .insert_incoming(&incoming("offers@spammy.biz", "Again", "", 10))
        .unwrap();
    assert_eq!(
        subjects(&store.emails(Mailbox::Blocked, 10).unwrap()),
        ["Again", "Digest", "Deal"]
    );
    assert_eq!(
        store.pending_changes(news).unwrap().last().unwrap(),
        "mailbox=blocked"
    );

    // Unblocked, it's all in the inbox, a new sender's.
    let back = store
        .set_sender_blocked("offers@spammy.biz", false)
        .unwrap();
    assert_eq!(back.len(), 3);
    assert_eq!(store.count(Mailbox::Inbox).unwrap(), 3);
    assert!(!store.summary(later).unwrap().unwrap().sender_approved);
    let sender = store.sender("offers@spammy.biz").unwrap().unwrap();
    assert!(!sender.blocked && !sender.approved);
}

#[test]
fn search_ranks_subject_matches_first_and_ignores_diacritics() {
    let store = Store::open_in_memory().unwrap();
    store
        .insert_incoming(&incoming(
            "a@x.com",
            "Weekly digest",
            "about the faktúra",
            0,
        ))
        .unwrap();
    store
        .insert_incoming(&incoming("b@y.sk", "Faktúra 2026/11", "please pay", 5))
        .unwrap();
    store
        .insert_incoming(&incoming("c@z.com", "Lunch", "nothing here", 10))
        .unwrap();
    let results = store.search("faktura", 10).unwrap();
    assert_eq!(subjects(&results), ["Faktúra 2026/11", "Weekly digest"]);
    assert_eq!(
        subjects(&store.search("fakt pay", 10).unwrap()),
        ["Faktúra 2026/11"]
    );
    assert!(store.search("  ", 10).unwrap().is_empty());
    // The sender's address is searchable too.
    assert_eq!(subjects(&store.search("z.com", 10).unwrap()), ["Lunch"]);
}

#[test]
fn drafts_are_saved_then_sent_with_the_signature_and_language_remembered() {
    let store = Store::open_in_memory().unwrap();
    store
        .set_signature(Language::Slovak, "S pozdravom\nJa")
        .unwrap();
    let mut draft = Draft {
        to: "Jana <jana@example.com>".into(),
        cc: String::new(),
        subject: "Ahoj".into(),
        body: "Ako sa máš?".into(),
        rich: None,
        language: Language::Slovak,
        in_reply_to: None,
    };
    let id = store.save_draft(None, &draft, at(0)).unwrap();
    draft.body = "Ako sa máš?\n".into();
    assert_eq!(store.save_draft(Some(id), &draft, at(1)).unwrap(), id);
    // Moved to the Trash from another window, it isn't saved over (nor lost quietly).
    let trashed = store.save_draft(None, &draft, at(2)).unwrap();
    store
        .set_email_state(
            trashed,
            EmailState {
                mailbox: Mailbox::Trash,
                also_in: None,
                seen: true,
            },
        )
        .unwrap();
    assert!(store.save_draft(Some(trashed), &draft, at(3)).is_err());
    // Put back and emptied, it's deleted with what was noted for the server about it.
    store
        .set_email_state(
            trashed,
            EmailState {
                mailbox: Mailbox::Drafts,
                also_in: None,
                seen: true,
            },
        )
        .unwrap();
    store.delete_draft(trashed).unwrap();
    assert!(store.email(trashed).unwrap().is_none());
    assert!(store.pending_changes(trashed).unwrap().is_empty());
    assert_eq!(store.count(Mailbox::Drafts).unwrap(), 1);
    // Drafts don't turn up in searches.
    assert!(store.search("ahoj", 10).unwrap().is_empty());

    assert_eq!(store.language_rule_for("jana@example.com").unwrap(), None);
    store.send_draft(id, "S pozdravom\nJa", at(2)).unwrap();
    let sent = store.email(id).unwrap().unwrap();
    assert_eq!(sent.mailbox, Mailbox::Sent);
    assert_eq!(sent.body, "Ako sa máš?\n\n-- \nS pozdravom\nJa");
    assert_eq!(sent.received_at, at(2));
    assert_eq!(
        store.language_rule_for("jana@example.com").unwrap(),
        Some(Language::Slovak)
    );
    // .sk addresses are Slovak by default; writing to one in Slovak adds no rule.
    assert_eq!(
        store.language_rule_for("peter@zoznam.sk").unwrap(),
        Some(Language::Slovak)
    );
    assert_eq!(store.language_rules().unwrap().len(), 2);
}

#[test]
fn pages_through_a_mailbox_newest_first() {
    let store = Store::open_in_memory().unwrap();
    // Two at the same time: the id breaks the tie, so neither is skipped or repeated.
    for (subject, minutes) in [("a", 0), ("b", 1), ("c", 1), ("d", 2), ("e", 3)] {
        store
            .insert_incoming(&incoming("a@x.com", subject, "", minutes))
            .unwrap();
    }
    let first = store.emails_after(Mailbox::Inbox, None, 2).unwrap();
    assert_eq!(subjects(&first), ["e", "d"]);
    let second = store.emails_after(Mailbox::Inbox, first.last(), 2).unwrap();
    assert_eq!(subjects(&second), ["c", "b"]);
    let third = store
        .emails_after(Mailbox::Inbox, second.last(), 2)
        .unwrap();
    assert_eq!(subjects(&third), ["a"]);
    assert!(
        store
            .emails_after(Mailbox::Inbox, third.last(), 2)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn the_trash_remembers_where_a_message_was() {
    let store = Store::open_in_memory().unwrap();
    let id = store
        .insert_incoming(&incoming("a@x.com", "Hi", "", 0))
        .unwrap();
    let trashed = EmailState {
        mailbox: Mailbox::Trash,
        also_in: None,
        seen: false,
    };
    store.set_email_state(id, trashed).unwrap();
    let email = store.email(id).unwrap().unwrap();
    assert_eq!(email.trashed_from, Some(Mailbox::Inbox));
    assert!(!email.is_outgoing());
    assert_eq!(store.pending_changes(id).unwrap(), ["mailbox=trash"]);

    let draft = Draft {
        to: "b@y.com".into(),
        cc: String::new(),
        subject: "Draft".into(),
        body: String::new(),
        rich: None,
        language: Language::EnglishUs,
        in_reply_to: None,
    };
    let draft = store.save_draft(None, &draft, at(1)).unwrap();
    store
        .set_email_state(
            draft,
            EmailState {
                seen: true,
                ..trashed
            },
        )
        .unwrap();
    let trash = store.emails(Mailbox::Trash, 10).unwrap();
    assert_eq!(subjects(&trash), ["Draft", "Hi"]);
    assert_eq!(trash[0].trashed_from, Some(Mailbox::Drafts));
    assert!(trash[0].is_outgoing());
}

#[test]
fn a_reply_goes_into_the_thread_of_what_it_answers() {
    let store = Store::open_in_memory().unwrap();
    let first = store
        .insert_incoming(&incoming("a@x.com", "Plans", "Shall we?", 0))
        .unwrap();
    let other = store
        .insert_incoming(&incoming("b@y.com", "Other", "", 1))
        .unwrap();
    // On its own: a thread of one.
    assert_eq!(store.thread(first).unwrap().len(), 1);
    assert_eq!(store.summary(first).unwrap().unwrap().thread_size, 1);

    let reply = |to: EmailId, minutes: i64| {
        let draft = Draft {
            to: "a@x.com".into(),
            cc: String::new(),
            subject: "Re: Plans".into(),
            body: "Yes".into(),
            rich: None,
            language: Language::EnglishUs,
            in_reply_to: Some(to),
        };
        store.save_draft(None, &draft, at(minutes)).unwrap()
    };
    let draft = reply(first, 2);
    // A draft isn't shown in the thread (but for itself).
    assert_eq!(store.thread(first).unwrap().len(), 1);
    assert_eq!(store.thread(draft).unwrap().len(), 2);
    store.send_draft(draft, "", at(3)).unwrap();
    let answer = store
        .insert_incoming(&incoming("a@x.com", "Re: Plans", "Great", 4))
        .unwrap();
    store.join_thread(answer, draft).unwrap();
    // A reply to the reply is in the same thread.
    let again = reply(answer, 5);
    store.send_draft(again, "", at(6)).unwrap();

    let ids = |id: EmailId| -> Vec<EmailId> {
        store
            .thread(id)
            .unwrap()
            .iter()
            .map(|email| email.id)
            .collect()
    };
    assert_eq!(ids(first), [first, draft, answer, again], "oldest first");
    assert_eq!(ids(again), ids(first));
    assert_eq!(store.summary(answer).unwrap().unwrap().thread_size, 4);
    assert_eq!(ids(other), [other]);
    // In the trash, it leaves the thread (but for itself).
    store
        .set_email_state(
            answer,
            EmailState {
                mailbox: Mailbox::Trash,
                also_in: None,
                seen: true,
            },
        )
        .unwrap();
    assert_eq!(ids(first), [first, draft, again]);
    assert_eq!(ids(answer).len(), 4);
}

#[test]
fn a_version_2_database_gets_threads_for_the_replies_it_has() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 2;",
            MIGRATIONS[0]
        ))
        .unwrap();
    connection
        .execute_batch(
            "INSERT INTO emails (id, mailbox, subject, received_at)
             VALUES (1, 'inbox', 'Plans', '2026-01-01T09:00:00.000Z'),
                    (2, 'inbox', 'Alone', '2026-01-01T09:01:00.000Z');
             INSERT INTO emails (id, mailbox, subject, received_at, in_reply_to)
             VALUES (3, 'sent', 'Re: Plans', '2026-01-01T09:02:00.000Z', 1),
                    (4, 'drafts', 'Re: Re: Plans', '2026-01-01T09:03:00.000Z', 3);",
        )
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    let ids = |id: i64| -> Vec<i64> {
        store
            .thread(EmailId(id))
            .unwrap()
            .iter()
            .map(|email| email.id.0)
            .collect()
    };
    assert_eq!(ids(1), [1, 3]);
    assert_eq!(ids(4), [1, 3, 4]);
    assert_eq!(ids(2), [2]);
}

#[test]
fn a_version_3_database_gets_blocked_senders() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} {} PRAGMA user_version = 3;",
            MIGRATIONS[0], MIGRATIONS[1]
        ))
        .unwrap();
    connection
        .execute(
            "INSERT INTO senders (address, approved) VALUES ('a@x.com', 1)",
            [],
        )
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    let sender = store.sender("a@x.com").unwrap().unwrap();
    assert!(sender.approved && !sender.blocked);
    assert_eq!(store.count(Mailbox::Blocked).unwrap(), 0);
    let blocked: String = store
        .connection
        .query_row(
            "SELECT name FROM mailboxes WHERE role = 'blocked'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(blocked, "Blocked");
}

#[test]
fn a_version_1_database_gets_the_trash() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!("{SCHEMA} PRAGMA user_version = 1;"))
        .unwrap();
    connection
        .execute(
            "INSERT INTO emails (mailbox, subject, received_at)
             VALUES ('inbox', 'Old', '2026-01-01T09:00:00.000Z')",
            [],
        )
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    let version: i64 = store
        .connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 1 + MIGRATIONS.len() as i64);
    let id = store.emails(Mailbox::Inbox, 1).unwrap()[0].id;
    store
        .set_email_state(
            id,
            EmailState {
                mailbox: Mailbox::Trash,
                also_in: None,
                seen: false,
            },
        )
        .unwrap();
    assert_eq!(store.count(Mailbox::Trash).unwrap(), 1);
}

#[test]
fn a_version_4_database_gets_the_parts_of_messages() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} {} {} PRAGMA user_version = 4;",
            MIGRATIONS[0], MIGRATIONS[1], MIGRATIONS[2]
        ))
        .unwrap();
    connection
        .execute_batch(
            "INSERT INTO emails (id, mailbox, subject, body, received_at)
             VALUES (1, 'inbox', 'Old', 'Hi,\n\nIt came before.', '2026-01-01T09:00:00.000Z');
             INSERT INTO attachments (email_id, name, mime_type, size)
             VALUES (1, 'a.pdf', 'application/pdf', 3);",
        )
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    // No parts and no preview: its body is all it has, and the list cuts its preview.
    let old = store.email(EmailId(1)).unwrap().unwrap();
    assert_eq!((old.has_html, old.rich), (false, None));
    assert_eq!(old.attachments[0].content_id, None);
    assert_eq!(
        store.summary(EmailId(1)).unwrap().unwrap().preview,
        "Hi, It came before."
    );
    let mut new = incoming("a@x.com", "New", "Plain.", 1);
    new.html = "<p>Rich.</p>";
    let id = store.insert_incoming(&new).unwrap();
    let email = store.email(id).unwrap().unwrap();
    assert_eq!(store.html(id).unwrap().as_deref(), Some("<p>Rich.</p>"));
    assert!(email.has_html);
    // The HTML has text: it's what shows.
    assert_eq!(rich::shown(&email).text, "Rich.");
    assert_eq!(email.body, "Rich.");
    let id = store
        .insert_incoming(&incoming("a@x.com", "Text", "Plain.", 2))
        .unwrap();
    assert!(!store.email(id).unwrap().unwrap().has_html);
    assert_eq!(store.html(id).unwrap(), None);
    assert_eq!(store.html(EmailId(i64::MAX)).unwrap(), None);
    let attachment = store
        .add_attachment(id, "logo.png", "image/png", 4, None)
        .unwrap();
    store.set_content_id(attachment, "logo@x").unwrap();
    let attachments = store.attachments(id).unwrap();
    assert_eq!(attachments[0].content_id.as_deref(), Some("logo@x"));
}

#[test]
fn a_version_5_database_gets_get_back_to() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} {} {} {} PRAGMA user_version = 5;",
            MIGRATIONS[0], MIGRATIONS[1], MIGRATIONS[2], MIGRATIONS[3]
        ))
        .unwrap();
    connection
        .execute_batch(
            "INSERT INTO emails (id, mailbox, subject, received_at)
             VALUES (1, 'inbox', 'Old', '2026-01-01T09:00:00.000Z');",
        )
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    let name: String = store
        .connection
        .query_row(
            "SELECT name FROM mailboxes WHERE role = 'later'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(name, "Get back to");
    let later = EmailState {
        mailbox: Mailbox::Later,
        also_in: None,
        seen: false,
    };
    store.set_email_state(EmailId(1), later).unwrap();
    assert_eq!(store.count(Mailbox::Later).unwrap(), 1);
    assert_eq!(store.emails(Mailbox::Later, 10).unwrap()[0].subject, "Old");
    assert_eq!(
        store.pending_changes(EmailId(1)).unwrap(),
        ["mailbox=later"]
    );
}

#[test]
fn a_version_6_database_keeps_whats_in_the_trash_its_days_from_now() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} {} {} {} {} PRAGMA user_version = 6;",
            MIGRATIONS[0], MIGRATIONS[1], MIGRATIONS[2], MIGRATIONS[3], MIGRATIONS[4]
        ))
        .unwrap();
    connection
        .execute_batch(
            "INSERT INTO emails (id, mailbox, subject, received_at)
             VALUES (1, 'trash', 'Old', '2026-01-01T09:00:00.000Z'),
                    (2, 'inbox', 'Kept', '2026-01-01T09:00:00.000Z');",
        )
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    let trashed_at = |id: i64| -> Option<String> {
        store
            .connection
            .query_row("SELECT trashed_at FROM emails WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .unwrap()
    };
    let at = parse_timestamp(&trashed_at(1).unwrap()).unwrap();
    assert!((Utc::now() - at).num_seconds().abs() < 60, "{at}");
    assert_eq!(trashed_at(2), None);
    // Not 30 days yet: nothing goes.
    let cutoff = Utc::now() - chrono::Duration::days(TRASH_DAYS);
    assert!(store.destroy_trash(Some(cutoff)).unwrap().is_empty());
}

#[test]
fn the_trash_deletes_for_good_after_its_days_or_all_at_once_telling_the_server() {
    let store = Store::open_in_memory().unwrap();
    let mut ids = Vec::new();
    for n in 0..3 {
        ids.push(
            store
                .insert_incoming(&incoming("a@x.com", "A", "Hi", n))
                .unwrap(),
        );
    }
    let (old, recent, restored) = (ids[0], ids[1], ids[2]);
    store
        .connection
        .execute("UPDATE emails SET jmap_id = 'M1' WHERE id = ?1", [old])
        .unwrap();
    let trash = EmailState {
        mailbox: Mailbox::Trash,
        also_in: None,
        seen: true,
    };
    for id in &ids {
        store.set_email_state(*id, trash).unwrap();
    }
    // Put back: no time in the Trash any more.
    let inbox = EmailState {
        mailbox: Mailbox::Inbox,
        also_in: None,
        seen: true,
    };
    store.set_email_state(restored, inbox).unwrap();
    let trashed_at = |id: EmailId| -> Option<String> {
        store
            .connection
            .query_row("SELECT trashed_at FROM emails WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .unwrap()
    };
    assert!(trashed_at(recent).is_some());
    assert_eq!(trashed_at(restored), None);
    // Marked read in the Trash: still the time it went there.
    let before = trashed_at(recent);
    store
        .set_email_state(
            recent,
            EmailState {
                seen: false,
                ..trash
            },
        )
        .unwrap();
    assert_eq!(trashed_at(recent), before);
    let long_ago = timestamp(Utc::now() - chrono::Duration::days(TRASH_DAYS + 1));
    store
        .connection
        .execute(
            "UPDATE emails SET trashed_at = ?2 WHERE id = ?1",
            params![old, long_ago],
        )
        .unwrap();
    let cutoff = Utc::now() - chrono::Duration::days(TRASH_DAYS);
    assert_eq!(store.destroy_trash(Some(cutoff)).unwrap(), [old]);
    assert!(store.email(old).unwrap().is_none());
    // The server's told to destroy it, and nothing else about it.
    assert_eq!(store.pending_changes(old).unwrap(), ["destroy=M1"]);
    assert_eq!(store.count(Mailbox::Trash).unwrap(), 1);
    // Emptying it takes the rest; one never on the server leaves nothing to tell it.
    assert_eq!(store.destroy_trash(None).unwrap(), [recent]);
    assert!(store.pending_changes(recent).unwrap().is_empty());
    assert_eq!(store.count(Mailbox::Trash).unwrap(), 0);
    assert!(store.email(restored).unwrap().is_some());
    // Nor can search find what's gone.
    assert!(
        store
            .search("Hi", 10)
            .unwrap()
            .iter()
            .all(|email| email.id == restored)
    );
}

#[test]
fn mail_that_comes_in_is_tidied_and_its_body_is_what_shows() {
    let store = Store::open_in_memory().unwrap();
    let text = "Read more ( https://x.com/a )\r\nTom&#8217;s \r\nflowed.";
    let mut email = incoming("a@x.com", "News", text, 1);
    email.format = TextFormat {
        flowed: true,
        delsp: false,
    };
    let id = store.insert_incoming(&email).unwrap();
    let email = store.email(id).unwrap().unwrap();
    assert_eq!(
        email.body,
        "Read more <https://x.com/a>\nTom\u{2019}s flowed."
    );
    let shown = rich::shown(&email);
    assert_eq!(shown.text, "Read more\nTom\u{2019}s flowed.");
    assert_eq!(store.search("flowed", 10).unwrap().len(), 1);
    // Links as their text.
    assert_eq!(
        store.summary(id).unwrap().unwrap().preview,
        "Read more Tom\u{2019}s flowed."
    );
}

#[test]
fn a_draft_keeps_its_preview_up_to_date() {
    let store = Store::open_in_memory().unwrap();
    let mut draft = Draft {
        to: "a@x.com".into(),
        cc: String::new(),
        subject: "Plans".into(),
        body: "First go.".into(),
        rich: None,
        language: Language::EnglishUs,
        in_reply_to: None,
    };
    let id = store.save_draft(None, &draft, at(0)).unwrap();
    assert_eq!(store.summary(id).unwrap().unwrap().preview, "First go.");
    draft.body = "Second go.\n\nOn Friday, A wrote:\n> Hi".into();
    store.save_draft(Some(id), &draft, at(1)).unwrap();
    assert_eq!(store.summary(id).unwrap().unwrap().preview, "Second go.");
    store.send_draft(id, "Me", at(2)).unwrap();
    assert_eq!(store.summary(id).unwrap().unwrap().preview, "Second go.");
}

#[test]
fn a_draft_written_as_rich_text_goes_as_html_too() {
    let store = Store::open_in_memory().unwrap();
    let mut body = Rich::plain("Hi,\nmilk\nbread");
    body.toggle_style(0..2, rich::Style::Bold);
    for paragraph in &mut body.paragraphs[1..] {
        paragraph.kind = rich::Kind::Item {
            depth: 0,
            numbered: false,
            continued: false,
        };
    }
    let draft = Draft {
        to: "a@x.com".into(),
        cc: String::new(),
        subject: "Shopping".into(),
        body: body.to_text(),
        rich: Some(body.to_json()),
        language: Language::EnglishUs,
        in_reply_to: None,
    };
    let id = store.save_draft(None, &draft, at(0)).unwrap();
    assert_eq!(store.email(id).unwrap().unwrap().rich, draft.rich);
    store.send_draft(id, "Me", at(1)).unwrap();
    let sent = store.email(id).unwrap().unwrap();
    assert_eq!(sent.body, "Hi,\n- milk\n- bread\n\n-- \nMe");
    let html = store.html(id).unwrap().unwrap();
    assert!(html.contains("<p><b>Hi</b>,</p>"), "{html}");
    assert!(html.contains("<li>milk</li>"), "{html}");
    assert!(html.contains("<p>-- <br>Me</p>"), "{html}");
    // Its signature is in its rich text too, outside the list.
    let rich = Rich::from_json(&sent.rich.unwrap()).unwrap();
    assert_eq!(rich.paragraphs.last().unwrap().kind, rich::Kind::Text);
}

#[test]
fn a_database_from_a_newer_waterway_isnt_opened() {
    let connection = Connection::open_in_memory().unwrap();
    let newer = MIGRATIONS.len() + 2;
    connection
        .execute_batch(&format!("PRAGMA user_version = {newer};"))
        .unwrap();
    let error = Store::with_connection(connection, None).err().unwrap();
    assert!(error.to_string().contains("newer Waterway"), "{error}");
}

#[test]
fn a_version_7_database_never_gives_an_id_again_and_checks_what_rows_name() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 7;",
            MIGRATIONS[..6].join(" ")
        ))
        .unwrap();
    // 5 was deleted for good (its destroy still queued), and 4 answers a message that's
    // gone.
    connection
        .execute_batch(
            "INSERT INTO emails (id, mailbox, subject, body, received_at, in_reply_to)
             VALUES (1, 'inbox', 'Hello', 'Kale soup', '2026-01-01T09:00:00.000Z', NULL),
                    (2, 'sent', 'Re: Hello', 'Thanks', '2026-01-01T10:00:00.000Z', 1),
                    (4, 'drafts', 'Re: Gone', '', '2026-01-01T11:00:00.000Z', 99);
             INSERT INTO pending_changes (email_id, change, created_at)
             VALUES (5, 'destroy=M5', '2026-01-02T09:00:00.000Z');",
        )
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    let in_reply_to = |id: i64| -> Option<i64> {
        store
            .connection
            .query_row(
                "SELECT in_reply_to FROM emails WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .unwrap()
    };
    assert_eq!(in_reply_to(2), Some(1));
    assert_eq!(in_reply_to(4), None, "what it answered isn't there");
    // Search still finds what was there, and what comes in.
    assert_eq!(subjects(&store.search("kale", 10).unwrap()), ["Hello"]);
    let new = store
        .insert_incoming(&incoming("a@x.com", "Leek", "Leek soup", 0))
        .unwrap();
    assert!(
        new > EmailId(5),
        "not an id a change for the server names: {new}"
    );
    assert_eq!(subjects(&store.search("leek", 10).unwrap()), ["Leek"]);
    // A mailbox there isn't is refused.
    let refused = store
        .connection
        .execute("UPDATE emails SET mailbox = 'folder' WHERE id = ?1", [new]);
    assert!(refused.is_err());
    // Deleted, the newest's id isn't given to the next.
    store
        .set_email_state(
            new,
            EmailState {
                mailbox: Mailbox::Trash,
                also_in: None,
                seen: true,
            },
        )
        .unwrap();
    assert_eq!(store.destroy_trash(None).unwrap(), [new]);
    let next = store
        .insert_incoming(&incoming("a@x.com", "Next", "", 1))
        .unwrap();
    assert!(next > new);
}

#[test]
fn only_get_back_to_has_a_message_in_another_mailbox_too() {
    let store = Store::open_in_memory().unwrap();
    let id = store
        .insert_incoming(&Incoming {
            mailbox: Mailbox::News,
            ..incoming("weekly@news.example", "Issue 1", "News.", 0)
        })
        .unwrap();
    let kept = EmailState {
        mailbox: Mailbox::Later,
        also_in: Some(Mailbox::News),
        seen: false,
    };
    store.set_email_state(id, kept).unwrap();
    assert_eq!(store.email_state(id).unwrap(), Some(kept));
    assert_eq!(
        subjects(&store.emails(Mailbox::News, 10).unwrap()),
        ["Issue 1"]
    );
    assert_eq!(
        subjects(&store.emails(Mailbox::Later, 10).unwrap()),
        ["Issue 1"]
    );
    // Anywhere else, it's in its mailbox alone.
    let archived = EmailState {
        mailbox: Mailbox::Archive,
        ..kept
    };
    assert!(store.set_email_state(id, archived).is_err());
    assert_eq!(store.email_state(id).unwrap(), Some(kept));
    let alone = EmailState {
        also_in: None,
        ..kept
    };
    store.set_email_state(id, alone).unwrap();
    assert!(store.emails(Mailbox::News, 10).unwrap().is_empty());
    assert_eq!(
        store.pending_changes(id).unwrap(),
        ["mailbox=later", "also=news", "also=none"]
    );
}

#[test]
fn a_version_8_database_has_its_mail_in_one_mailbox_each() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 8;",
            MIGRATIONS[..7].join(" ")
        ))
        .unwrap();
    connection
        .execute_batch(
            "INSERT INTO emails (id, mailbox, subject, body, received_at)
             VALUES (1, 'later', 'Issue 1', 'News.', '2026-01-01T09:00:00.000Z');",
        )
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    let state = store.email_state(EmailId(1)).unwrap().unwrap();
    assert_eq!((state.mailbox, state.also_in), (Mailbox::Later, None));
    store
        .set_email_state(
            EmailId(1),
            EmailState {
                also_in: Some(Mailbox::News),
                ..state
            },
        )
        .unwrap();
    assert_eq!(
        subjects(&store.emails(Mailbox::News, 10).unwrap()),
        ["Issue 1"]
    );
    // A mailbox there isn't is refused there too.
    let refused = store
        .connection
        .execute("UPDATE emails SET also_in = 'folder' WHERE id = 1", []);
    assert!(refused.is_err());
}

#[test]
fn a_message_waiting_to_be_sent_stays_in_the_trash_until_its_gone() {
    let store = Store::open_in_memory().unwrap();
    let draft = Draft {
        to: "jana@example.com".into(),
        cc: String::new(),
        subject: "Ahoj".into(),
        body: "Ako sa máš?".into(),
        rich: None,
        language: Language::Slovak,
        in_reply_to: None,
    };
    let sent = store.save_draft(None, &draft, at(0)).unwrap();
    store.send_draft(sent, "", at(1)).unwrap();
    let other = store
        .insert_incoming(&incoming("a@x.com", "A", "Hi", 2))
        .unwrap();
    let trash = EmailState {
        mailbox: Mailbox::Trash,
        also_in: None,
        seen: true,
    };
    store.set_email_state(sent, trash).unwrap();
    store.set_email_state(other, trash).unwrap();
    assert_eq!(store.trash_to_empty().unwrap(), 1);
    assert_eq!(store.destroy_trash(None).unwrap(), [other]);
    assert_eq!(store.count(Mailbox::Trash).unwrap(), 1);
    assert_eq!(store.pending_changes(sent).unwrap()[0], "send");
    // Sent (the sync clears its changes), it goes too.
    store
        .connection
        .execute("DELETE FROM pending_changes WHERE email_id = ?1", [sent])
        .unwrap();
    assert_eq!(store.destroy_trash(None).unwrap(), [sent]);
}

#[test]
fn mail_sent_has_a_message_id_and_a_reply_the_references_of_what_it_answers() {
    let store = Store::open_in_memory().unwrap();
    let original = store
        .insert_incoming(&Incoming {
            message_id: Some("<2@b.sk>"),
            references: "<1@b.sk>",
            ..incoming("jana@b.sk", "Chata", "Ideme?", 0)
        })
        .unwrap();
    let reply = Draft {
        to: "jana@b.sk".into(),
        cc: String::new(),
        subject: "Re: Chata".into(),
        body: "Áno".into(),
        rich: None,
        language: Language::Slovak,
        in_reply_to: Some(original),
    };
    let id = store.save_draft(None, &reply, at(1)).unwrap();
    store.send_draft(id, "", at(2)).unwrap();
    let (message_id, references): (String, String) = store
        .connection
        .query_row(
            "SELECT message_id, references_header FROM emails WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert!(message_id.starts_with('<') && message_id.ends_with("@example.com>"));
    assert_eq!(references, "<1@b.sk> <2@b.sk>");
    // Another one sent: another id.
    let new = store
        .save_draft(
            None,
            &Draft {
                in_reply_to: None,
                ..reply
            },
            at(3),
        )
        .unwrap();
    store.send_draft(new, "", at(4)).unwrap();
    let other: String = store
        .connection
        .query_row(
            "SELECT message_id FROM emails WHERE id = ?1",
            [new],
            |row| row.get(0),
        )
        .unwrap();
    assert_ne!(other, message_id);
}

#[test]
fn my_own_mail_and_mail_without_an_address_make_no_sender() {
    let store = Store::open_in_memory().unwrap();
    store
        .insert_incoming(&Incoming {
            mailbox: Mailbox::Sent,
            ..incoming("me@example.com", "Sent", "", 0)
        })
        .unwrap();
    let nobody = store
        .insert_incoming(&incoming("", "No one", "", 1))
        .unwrap();
    assert!(store.sender("me@example.com").unwrap().is_none());
    assert!(store.sender("").unwrap().is_none());
    // Listed as anyone approved's (nothing to approve), but nothing remote loads for it.
    assert!(store.summary(nobody).unwrap().unwrap().sender_approved);
    let email = store.email(nobody).unwrap().unwrap();
    assert_eq!(store.remote_content(&email), RemoteContent::Blocked);
}

#[test]
fn a_change_reads_back_as_it_was_written() {
    let changes = [
        Change::Mailbox(Mailbox::Archive),
        Change::Seen(true),
        Change::Seen(false),
        Change::Send,
        Change::Destroy("M123".into()),
    ];
    for change in changes {
        assert_eq!(change.code().parse::<Change>().unwrap(), change);
    }
    for bad in ["mailbox=folder", "seen=2", "destroy=", "sent", ""] {
        assert!(bad.parse::<Change>().is_err(), "{bad}");
    }
}

#[test]
fn mailboxes_and_languages_are_stored_as_their_codes() {
    // The queries name some of them ('drafts', 'trash'): these must not change.
    let codes = Mailbox::ALL.map(Mailbox::code);
    assert_eq!(
        codes,
        [
            "inbox", "sent", "news", "archive", "junk", "drafts", "trash", "blocked", "later"
        ]
    );
    let store = Store::open_in_memory().unwrap();
    let roles: Vec<String> = store
        .connection
        .prepare("SELECT role FROM mailboxes ORDER BY role")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let mut sorted = codes.to_vec();
    sorted.sort();
    assert_eq!(roles, sorted, "every mailbox has its row in `mailboxes`");
    for mailbox in Mailbox::ALL {
        let read: Mailbox = store
            .connection
            .query_row("SELECT ?1", [mailbox], |row| row.get(0))
            .unwrap();
        assert_eq!(read, mailbox);
    }
    let read: Language = store
        .connection
        .query_row("SELECT ?1", [Language::Slovak], |row| row.get(0))
        .unwrap();
    assert_eq!(read, Language::Slovak);
    // An unknown code is an error, not another mailbox (nor none).
    let unknown = store.connection.query_row("SELECT 'folder'", [], |row| {
        row.get::<_, Option<Mailbox>>(0)
    });
    assert!(unknown.is_err());
}

#[test]
fn previews_leave_out_quotes_and_signatures() {
    let body = "Thanks!\n\nOn Friday, Maria wrote:\n> Hi,\n>\n> The contract.\n\n-- \nMe";
    assert_eq!(preview(body), "Thanks!");
    assert_eq!(preview("Line one\n  line two\n\n"), "Line one line two");
    assert_eq!(preview(&"word ".repeat(100)).chars().count(), PREVIEW_CHARS);
}

#[test]
fn signature_separator_only_with_a_signature() {
    assert_eq!(with_signature("Hi\n\n", ""), "Hi");
    assert_eq!(with_signature("Hi", "Bob\n"), "Hi\n\n-- \nBob");
}
