//! The store's side of the sync, without a server: mail brought in and brought up to date, what
//! the server deleted, and the queue of changes for it. (`sync/tests.rs` runs the sync against a
//! real one.)

use chrono::{DateTime, Duration, TimeZone, Utc};

use super::*;
use crate::spelling::Language;
use crate::store::{Draft, EmailSummary, Purge, RemoteContent, ThreadState, Unsent};

fn at(minutes: i64) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 1, 9, 0, 0).unwrap() + Duration::minutes(minutes)
}

/// A store whose mailboxes are the server's: I(nbox), A(rchive), S(ent), D(rafts), J(unk),
/// T(rash), B(locked), and the map the sync reads back.
fn store() -> (Store, HashMap<String, Mailbox>) {
    let store = Store::open_in_memory().unwrap();
    let ours: HashMap<Mailbox, String> = [
        (Mailbox::Inbox, "I"),
        (Mailbox::Archive, "A"),
        (Mailbox::Sent, "S"),
        (Mailbox::Drafts, "D"),
        (Mailbox::Junk, "J"),
        (Mailbox::Trash, "T"),
        (Mailbox::Blocked, "B"),
    ]
    .into_iter()
    .map(|(mailbox, id)| (mailbox, id.to_string()))
    .collect();
    store.set_server_mailboxes(&ours).unwrap();
    let map = store.server_mailboxes().unwrap();
    assert_eq!(map.len(), 7);
    (store, map)
}

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(ToString::to_string).collect()
}

/// A message from `from` on the server as `id`, in its `thread` there, in `mailboxes`.
fn server(id: &str, thread: &str, mailboxes: &[&str], from: &str, minutes: i64) -> ServerEmail {
    ServerEmail {
        jmap_id: id.parse().unwrap(),
        thread: thread.into(),
        blob_id: Some(format!("blob-{id}")),
        mailboxes: ids(mailboxes),
        keywords: Vec::new(),
        from: Address::new("", from),
        reply_to: String::new(),
        to: "Me <me@example.com>".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: format!("Message {id}"),
        text: format!("Text of {id}."),
        html: String::new(),
        format: TextFormat::default(),
        remote_images: 0,
        received_at: at(minutes),
        sent_at: Some(at(minutes - 1)),
        message_id: Some(format!("<{id}@example.com>")),
        in_reply_to: None,
        references: String::new(),
        attachments: Vec::new(),
        headers: String::new(),
    }
}

fn import(store: &Store, map: &HashMap<String, Mailbox>, email: &ServerEmail) -> EmailId {
    match store.import_server_email(map, email).unwrap() {
        Imported::Added(id) | Imported::Updated(id) | Imported::Adopted(id) => id,
        Imported::Skipped => panic!("{} left out", email.jmap_id),
    }
}

fn place(store: &Store, id: EmailId) -> Mailbox {
    store.place_of(id).unwrap().unwrap()
}

#[test]
fn where_a_message_is_comes_from_its_mailboxes_and_keywords() {
    let (_, map) = store();
    let place = |mailboxes: &[&str], keywords: &[&str]| {
        place_on_server(&map, &ids(mailboxes), &ids(keywords))
    };
    assert_eq!(place(&["I"], &[]), (Role::Received, Mailbox::Inbox));
    assert_eq!(place(&["I", "J"], &[]), (Role::Received, Mailbox::Junk));
    assert_eq!(place(&["S"], &["$seen"]), (Role::Sent, Mailbox::Sent));
    assert_eq!(place(&["S", "T"], &[]), (Role::Sent, Mailbox::Trash));
    assert_eq!(place(&["D"], &[]), (Role::Draft, Mailbox::Drafts));
    assert_eq!(place(&["I"], &["$draft"]), (Role::Draft, Mailbox::Drafts));
    assert_eq!(place(&["T"], &["$draft"]), (Role::Draft, Mailbox::Trash));
    // A folder of its own, the server's: in the archive here, left alone.
    assert_eq!(
        place(&["Projects"], &[]),
        (Role::Received, Mailbox::Archive)
    );
    assert_eq!(
        place(&["Projects", "I"], &[]),
        (Role::Received, Mailbox::Inbox)
    );
    assert_eq!(
        remote_images(r#"<p><IMG SRC="https://x.example/a.png"><img src=cid:b>"#),
        1
    );
    assert_eq!(
        remote_images("<img src='http://x.example/t.gif' width=1>"),
        1
    );
}

#[test]
fn the_account_is_the_databases_for_good_and_its_state_kept() {
    let (store, _) = store();
    assert_eq!(store.sync_account().unwrap(), None);
    let account = SyncAccount {
        server: "https://api.example.com/".into(),
        username: "me@example.com".into(),
    };
    for (server, username) in [("http://example.com", "me"), ("https://example.com", " ")] {
        assert!(
            store
                .set_sync_account(&SyncAccount {
                    server: server.into(),
                    username: username.into(),
                })
                .is_err()
        );
        assert_eq!(store.sync_account().unwrap(), None);
    }
    store.set_sync_account(&account).unwrap();
    store.set_sync_account(&account).unwrap();
    let kept = store.sync_account().unwrap().unwrap();
    assert_eq!(kept.server, "https://api.example.com");
    store.set_sync_account(&kept).unwrap();
    let other = SyncAccount {
        username: "friend@example.com".into(),
        ..kept.clone()
    };
    assert!(store.set_sync_account(&other).is_err());
    store.set_sync_value("email_state", "s1").unwrap();
    store.set_sync_value("email_state", "s2").unwrap();
    assert_eq!(
        store.sync_value("email_state").unwrap().as_deref(),
        Some("s2")
    );
}

#[test]
fn mail_comes_in_to_its_server_threads_thread_here() {
    let (store, map) = store();
    let mut first = server("M1", "X", &["I"], "jana@example.sk", 0);
    first.attachments = vec![
        ServerAttachment {
            blob_id: "B1".into(),
            name: "plan.pdf".into(),
            mime_type: "application/pdf".into(),
            size: 1200,
            content_id: None,
        },
        ServerAttachment {
            blob_id: "B2".into(),
            name: "logo.png".into(),
            mime_type: "image/png".into(),
            size: 80,
            content_id: Some("logo@example.org".into()),
        },
    ];
    let one = import(&store, &map, &first);
    let thread = store.thread_of(one).unwrap().unwrap();
    let jmap_thread: Option<String> = store
        .connection
        .query_row(
            "SELECT jmap_id FROM threads WHERE id = ?1",
            [thread],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(jmap_thread.as_deref(), Some("X"));
    let attachments = store.attachments(one).unwrap();
    assert_eq!(attachments.len(), 2);
    assert_eq!(attachments[0].blob_id.as_deref(), Some("B1"));
    assert_eq!(
        attachments[1].content_id.as_deref(),
        Some("logo@example.org")
    );
    let copy = store.server_copy(one).unwrap().unwrap();
    assert_eq!(copy.mailboxes, ["I"]);
    assert_eq!(copy.jmap_id.unwrap().to_string(), "M1");

    // Another in the thread, older (brought in after, newest first): it joins, and doesn't move
    // the thread; it goes where its thread is, the server told.
    let older = import(
        &store,
        &map,
        &server("M0", "X", &["A"], "jana@example.sk", -60),
    );
    assert_eq!(store.thread_of(older).unwrap(), Some(thread));
    assert_eq!(place(&store, one), Mailbox::Inbox);
    assert_eq!(store.pending_changes(older).unwrap(), ["mailbox=inbox"]);
    // Brought in again: brought up to date, the same.
    assert_eq!(
        store.import_server_email(&map, &first).unwrap(),
        Imported::Updated(one)
    );
}

#[test]
fn mail_held_out_of_a_thread_leaves_the_server_thread_with_it() {
    let (store, map) = store();
    let jana = import(
        &store,
        &map,
        &server("M1", "X", &["I"], "jana@example.sk", 0),
    );
    let thread = store.thread_of(jana).unwrap().unwrap();
    // A spammer's reply in her thread is held out of it, on a thread of its own…
    let spam = import(
        &store,
        &map,
        &server("M2", "X", &["J"], "spam@example.net", 5),
    );
    let held = store.thread_of(spam).unwrap().unwrap();
    assert_ne!(held, thread);
    assert_eq!(place(&store, spam), Mailbox::Junk);
    // …and her next message comes in to hers, the server's.
    let next = import(
        &store,
        &map,
        &server("M3", "X", &["I"], "jana@example.sk", 10),
    );
    assert_eq!(store.thread_of(next).unwrap(), Some(thread));
}

#[test]
fn mine_sent_from_here_is_found_on_the_server_by_its_message_id() {
    let (store, map) = store();
    let jana = import(
        &store,
        &map,
        &server("M1", "X", &["I"], "jana@example.sk", 0),
    );
    let draft = Draft {
        to: "Jana <jana@example.sk>".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Re: Message M1".into(),
        body: "Yes.".into(),
        rich: None,
        language: Language::EnglishUs,
        in_reply_to: Some(jana),
    };
    let id = store.save_draft(None, &draft, at(5)).unwrap();
    store.send_draft(id, "", at(6)).unwrap();
    let outgoing = store.outgoing(id).unwrap().unwrap();
    assert_eq!(outgoing.in_reply_to.as_deref(), Some("<M1@example.com>"));
    assert!(outgoing.references.contains("<M1@example.com>"));
    let mut copy = server("S1", "X", &["S"], "me@example.com", 6);
    copy.message_id = Some(outgoing.message_id.clone());
    assert_eq!(
        store.import_server_email(&map, &copy).unwrap(),
        Imported::Adopted(id)
    );
    assert_eq!(store.thread_of(id).unwrap(), store.thread_of(jana).unwrap());

    // One I started here, in a thread of its own: the server's thread for it is another one
    // here already, and it joins that.
    let draft = Draft {
        to: "Peter <peter@example.org>".into(),
        subject: "Plan".into(),
        in_reply_to: None,
        ..draft
    };
    let mine = store.save_draft(None, &draft, at(10)).unwrap();
    store.send_draft(mine, "", at(11)).unwrap();
    let peter = import(
        &store,
        &map,
        &server("M5", "Y", &["I"], "peter@example.org", 12),
    );
    let mut copy = server("S2", "Y", &["S"], "me@example.com", 11);
    copy.message_id = Some(store.outgoing(mine).unwrap().unwrap().message_id);
    assert_eq!(
        store.import_server_email(&map, &copy).unwrap(),
        Imported::Adopted(mine)
    );
    assert_eq!(
        store.thread_of(mine).unwrap(),
        store.thread_of(peter).unwrap()
    );
}

#[test]
fn mine_whose_answer_was_lost_is_found_whatever_the_server_has_of_it() {
    let (store, map) = store();
    let draft = Draft {
        to: "Jana <jana@example.sk>".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Plan".into(),
        body: "Saturday?".into(),
        rich: None,
        language: Language::EnglishUs,
        in_reply_to: None,
    };
    let tried = |id: EmailId, change: Change| {
        let pending = (store.due_changes(at(100), 100).unwrap().into_iter())
            .find(|pending| pending.email == id && pending.change == change)
            .expect("queued");
        store.tried(pending.id).unwrap();
    };
    let destroys = |old: &str| {
        let destroy = Change::Destroy(old.parse().unwrap());
        (store.due_changes(at(100), 100).unwrap().iter()).any(|pending| pending.change == destroy)
    };
    // Each has a draft on the server, replaced by one whose answer was lost: in Sent, archived
    // since, or made and not sent yet.
    let copies = [
        ("S1", vec!["S"], vec!["$seen"]),
        ("S2", vec!["A"], vec!["$seen"]),
        ("S3", vec!["D"], vec!["$draft", "$seen"]),
    ];
    for (jmap_id, mailboxes, keywords) in copies {
        let old = format!("D-{jmap_id}");
        let id = store.save_draft(None, &draft, at(5)).unwrap();
        store
            .set_server_copy(id, &old.parse().unwrap(), &ids(&["D"]), &ids(&["$draft"]))
            .unwrap();
        store.send_draft(id, "", at(6)).unwrap();
        let mut copy = server(jmap_id, jmap_id, &mailboxes, "me@example.com", 6);
        copy.message_id = Some(store.outgoing(id).unwrap().unwrap().message_id);
        copy.keywords = ids(&keywords);
        // Mine that came to me too isn't the one sent.
        let mut came = copy.clone();
        came.jmap_id = format!("I-{jmap_id}").parse().unwrap();
        came.mailboxes = ids(&["I"]);
        came.keywords = Vec::new();
        came.headers = "Return-Path: <me@example.com>\r\n".into();

        tried(id, Change::Send);
        let imported = store.import_server_email(&map, &came).unwrap();
        assert!(matches!(imported, Imported::Added(_)), "{jmap_id}");
        assert_eq!(
            store.import_server_email(&map, &copy).unwrap(),
            Imported::Adopted(id),
            "{jmap_id}"
        );
        assert!(destroys(&old), "{jmap_id} replaces its draft");
        assert!(store.waits_to_be_sent(id).unwrap(), "looked for, then done");
    }

    // A draft's revision too.
    let id = store.save_draft(None, &draft, at(7)).unwrap();
    let message_id = store.outgoing(id).unwrap().unwrap().message_id;
    store
        .set_server_copy(id, &"D1".parse().unwrap(), &ids(&["D"]), &ids(&["$draft"]))
        .unwrap();
    tried(id, Change::Draft);
    let mut copy = server("D2", "D2", &["D"], "me@example.com", 7);
    (copy.message_id, copy.keywords) = (Some(message_id), ids(&["$draft"]));
    assert_eq!(
        store.import_server_email(&map, &copy).unwrap(),
        Imported::Adopted(id)
    );
    assert!(destroys("D1"));
}

#[test]
fn a_copy_that_came_in_as_mail_of_its_own_goes_as_its_found_to_be_mine() {
    let (store, map) = store();
    let copy = server("S1", "X", &["A"], "me@example.com", 6);
    let other = import(&store, &map, &copy);
    let draft = Draft {
        to: "Jana <jana@example.sk>".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Plan".into(),
        body: "Saturday?".into(),
        rich: None,
        language: Language::EnglishUs,
        in_reply_to: None,
    };
    let id = store.save_draft(None, &draft, at(5)).unwrap();
    store.send_draft(id, "", at(6)).unwrap();
    store
        .adopt_server_copy(id, &copy.jmap_id, &copy.mailboxes, &copy.keywords)
        .unwrap();
    assert!(store.email(other).unwrap().is_none());
    assert_eq!(store.email_by_jmap_id(&copy.jmap_id).unwrap(), Some(id));
}

#[test]
fn a_reply_to_mail_i_started_here_comes_in_to_its_thread() {
    let (store, map) = store();
    let draft = Draft {
        to: "Peter <peter@example.org>".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Plan".into(),
        body: "Shall we?".into(),
        rich: None,
        language: Language::EnglishUs,
        in_reply_to: None,
    };
    // Sent, the server says which of its threads it's in, and Peter's reply comes in to it.
    let mine = store.save_draft(None, &draft, at(0)).unwrap();
    store.send_draft(mine, "", at(1)).unwrap();
    let s1: JmapEmailId = "S1".parse().unwrap();
    store
        .set_server_copy(mine, &s1, &ids(&["S"]), &ids(&["$seen"]))
        .unwrap();
    assert_eq!(store.sent_without_server_thread().unwrap(), [(mine, s1)]);
    store.set_server_thread(mine, "Y").unwrap();
    assert_eq!(store.sent_without_server_thread().unwrap(), []);
    let peter = import(
        &store,
        &map,
        &server("M1", "Y", &["I"], "peter@example.org", 5),
    );
    assert_eq!(
        store.thread_of(peter).unwrap(),
        store.thread_of(mine).unwrap()
    );

    // Sent by an older Wavelope, its thread there not kept: the reply came in to a thread of
    // its own. Once the server says, mine joins it, and the reply stays where it is.
    let lunch = Draft {
        subject: "Lunch".into(),
        ..draft
    };
    let older = store.save_draft(None, &lunch, at(10)).unwrap();
    store.send_draft(older, "", at(11)).unwrap();
    store
        .set_server_copy(
            older,
            &"S2".parse().unwrap(),
            &ids(&["S"]),
            &ids(&["$seen"]),
        )
        .unwrap();
    let reply = import(
        &store,
        &map,
        &server("M2", "Z", &["I"], "peter@example.org", 15),
    );
    let theirs = store.thread_of(reply).unwrap().unwrap();
    let alone = store.thread_of(older).unwrap().unwrap();
    assert_ne!(alone, theirs);
    store.set_server_thread(older, "Z").unwrap();
    assert_eq!(store.thread_of(older).unwrap(), Some(theirs));
    assert_eq!(
        store.thread_state(alone).unwrap(),
        None,
        "the empty one gone"
    );
    assert_eq!(place(&store, reply), Mailbox::Inbox);
    assert_eq!(place(&store, older), Mailbox::Sent);
    assert_eq!(store.sent_without_server_thread().unwrap(), []);
}

#[test]
fn those_i_write_to_are_known_when_mail_comes_from_the_server() {
    let (store, map) = store();
    // Peter wrote first, and is new; then mail I sent him comes from the server: he's known.
    let peter = import(
        &store,
        &map,
        &server("M1", "Y", &["I"], "peter@example.org", 0),
    );
    assert!(!store.sender_of(peter).unwrap().unwrap().approved);
    let mut sent = server("S1", "X", &["S"], "me@example.com", 5);
    sent.to = "Jana <jana@example.sk>, Peter <peter@example.org>".into();
    import(&store, &map, &sent);
    assert!(store.sender_of(peter).unwrap().unwrap().approved);
    // Jana isn't a contact for it; mail from her comes, and she's known (I wrote to her).
    assert_eq!(store.sender("jana@example.sk").unwrap(), None);
    let jana = import(
        &store,
        &map,
        &server("M2", "Z", &["I"], "jana@example.sk", 10),
    );
    assert!(store.sender_of(jana).unwrap().unwrap().approved);
    let stranger = import(
        &store,
        &map,
        &server("M3", "W", &["I"], "new@example.com", 11),
    );
    assert!(!store.sender_of(stranger).unwrap().unwrap().approved);
}

#[test]
fn a_move_elsewhere_moves_the_thread_only_for_its_newest_message() {
    let (store, map) = store();
    let first = import(
        &store,
        &map,
        &server("M1", "X", &["I"], "jana@example.sk", 0),
    );
    let last = import(
        &store,
        &map,
        &server("M2", "X", &["I"], "jana@example.sk", 10),
    );
    let thread = store.thread_of(first).unwrap().unwrap();
    // The older one archived elsewhere: put back with its thread, the server told.
    store
        .update_from_server(&map, first, &ids(&["A"]), &[])
        .unwrap();
    assert_eq!(place(&store, first), Mailbox::Inbox);
    assert_eq!(store.pending_changes(first).unwrap(), ["mailbox=inbox"]);
    // The newest archived: the thread goes, the older one told to follow.
    store
        .update_from_server(&map, last, &ids(&["A"]), &["$seen".into()])
        .unwrap();
    assert_eq!(
        store.thread_state(thread).unwrap().unwrap().mailbox,
        Some(Mailbox::Archive)
    );
    assert!(store.email(last).unwrap().unwrap().seen);
    assert_eq!(store.pending_changes(first).unwrap(), ["mailbox=archive"]);
    assert!(
        store.pending_changes(last).unwrap().is_empty(),
        "it's there already"
    );
    // To Spam: in Spam here, Not spam going back to the archive; its sender, new, a spammer.
    store
        .update_from_server(&map, last, &ids(&["J"]), &[])
        .unwrap();
    let state = store.thread_state(thread).unwrap().unwrap();
    assert_eq!(state.mailbox, Some(Mailbox::Junk));
    assert_eq!(state.spam_from, Some(Mailbox::Archive));
    assert!(store.sender_of(last).unwrap().unwrap().spam);
    // To the Trash: back where it was, as an undo here would.
    store
        .update_from_server(&map, last, &ids(&["T"]), &[])
        .unwrap();
    let state = store.thread_state(thread).unwrap().unwrap();
    assert_eq!(state.mailbox, Some(Mailbox::Trash));
    assert_eq!(state.trash.unwrap().from, Some(Mailbox::Junk));
}

#[test]
fn spam_from_the_server_makes_a_new_sender_a_spammer_and_takes_the_rest_of_theirs_along() {
    let (store, map) = store();
    let from_sort_through = |store: &Store, id| {
        assert_eq!(
            store
                .thread_state(store.thread_of(id).unwrap().unwrap())
                .unwrap(),
            Some(ThreadState {
                spam_from: Some(Mailbox::Inbox),
                ..ThreadState::at(Mailbox::Junk)
            }),
            "to go back to Sort through as it's not spam"
        );
        assert_eq!(store.pending_changes(id).unwrap(), ["mailbox=junk"]);
    };
    // Come in in the server's Junk (its filter): a spammer, as `x` makes them, the rest of theirs
    // in Sort through going to Spam with it, the server told. Theirs elsewhere stays.
    let promo = "promo@shop.example";
    let hello = import(&store, &map, &server("M1", "X", &["I"], promo, 0));
    let receipt = import(&store, &map, &server("M2", "Y", &["A"], promo, 2));
    let junk = import(&store, &map, &server("M3", "Z", &["J"], promo, 5));
    assert_eq!(place(&store, junk), Mailbox::Junk);
    assert!(store.pending_changes(junk).unwrap().is_empty());
    let sender = store.sender_of(hello).unwrap().unwrap();
    assert!(sender.spam && !sender.approved, "a spammer");
    from_sort_through(&store, hello);
    assert_eq!(place(&store, receipt), Mailbox::Archive);
    assert!(store.pending_changes(receipt).unwrap().is_empty());
    // Their next, come in to the server's inbox, goes to Spam.
    let next = import(&store, &map, &server("M4", "W", &["I"], promo, 8));
    assert_eq!(place(&store, next), Mailbox::Junk);
    assert_eq!(store.pending_changes(next).unwrap(), ["mailbox=junk"]);

    // Moved to Junk by another app: the same.
    let deals = "news@deals.example";
    let first = import(&store, &map, &server("M5", "P", &["I"], deals, 10));
    let offer = import(&store, &map, &server("M6", "Q", &["I"], deals, 15));
    store
        .update_from_server(&map, offer, &ids(&["J"]), &[])
        .unwrap();
    assert_eq!(place(&store, offer), Mailbox::Junk);
    assert!(
        store.pending_changes(offer).unwrap().is_empty(),
        "it's there already"
    );
    assert!(store.sender_of(offer).unwrap().unwrap().spam, "a spammer");
    from_sort_through(&store, first);

    // An approved sender's moved there stays approved, no spammer, the rest of theirs in place.
    let friend = "friend@example.org";
    let lunch = import(&store, &map, &server("M7", "R", &["I"], friend, 20));
    let odd = import(&store, &map, &server("M8", "S", &["I"], friend, 25));
    let contact = store.sender_of(lunch).unwrap().unwrap().contact_id;
    store.set_sender_approved(contact, true).unwrap();
    store
        .update_from_server(&map, odd, &ids(&["J"]), &[])
        .unwrap();
    assert_eq!(place(&store, odd), Mailbox::Junk);
    let sender = store.sender_of(odd).unwrap().unwrap();
    assert!(sender.approved && !sender.spam);
    assert_eq!(place(&store, lunch), Mailbox::Inbox);
    assert!(store.pending_changes(lunch).unwrap().is_empty());
}

#[test]
fn a_blocked_senders_thread_stays_in_blocked() {
    let (store, map) = store();
    let id = import(
        &store,
        &map,
        &server("M1", "X", &["I"], "pest@example.com", 0),
    );
    let sender = store.sender_of(id).unwrap().unwrap();
    store.set_sender_blocked(sender.contact_id, true).unwrap();
    let thread = store.thread_of(id).unwrap().unwrap();
    assert_eq!(
        store.thread_state(thread).unwrap().unwrap().mailbox,
        Some(Mailbox::Blocked)
    );
    store
        .connection
        .execute("DELETE FROM pending_changes", [])
        .unwrap();
    store
        .update_from_server(&map, id, &ids(&["I"]), &[])
        .unwrap();
    assert_eq!(place(&store, id), Mailbox::Blocked);
    assert_eq!(store.pending_changes(id).unwrap(), ["mailbox=blocked"]);
    // New mail from them comes in to Blocked, wherever the server put it.
    let more = import(
        &store,
        &map,
        &server("M2", "Y", &["I"], "pest@example.com", 5),
    );
    assert_eq!(place(&store, more), Mailbox::Blocked);
}

#[test]
fn what_changed_here_and_isnt_sent_yet_isnt_undone_by_the_server() {
    let (store, map) = store();
    let id = import(
        &store,
        &map,
        &server("M1", "X", &["I"], "jana@example.sk", 0),
    );
    let thread = store.thread_of(id).unwrap().unwrap();
    store.set_seen(id, true).unwrap();
    store
        .set_thread_state(thread, ThreadState::at(Mailbox::Archive))
        .unwrap();
    store
        .update_from_server(&map, id, &ids(&["T"]), &[])
        .unwrap();
    let email = store.email(id).unwrap().unwrap();
    assert!(email.seen);
    assert_eq!(email.mailbox, Mailbox::Archive);
    // Its mailboxes and keywords are kept as the server has them, for the patch.
    let copy = store.server_copy(id).unwrap().unwrap();
    assert_eq!(copy.mailboxes, ["T"]);
    assert!(copy.keywords.is_empty());
}

#[test]
fn mail_deleted_here_and_not_yet_on_the_server_is_left_out() {
    let (store, map) = store();
    let id = import(
        &store,
        &map,
        &server("M1", "X", &["T"], "jana@example.sk", 0),
    );
    let thread = store.thread_of(id).unwrap().unwrap();
    store
        .destroy_trash(crate::store::Purge::Thread(thread))
        .unwrap();
    assert!(store.email(id).unwrap().is_none());
    assert_eq!(
        store
            .import_server_email(&map, &server("M1", "X", &["T"], "jana@example.sk", 0))
            .unwrap(),
        Imported::Skipped
    );
}

#[test]
fn what_the_server_deleted_goes_here_but_a_draft_being_written() {
    let (store, map) = store();
    let id = import(
        &store,
        &map,
        &server("M1", "X", &["I"], "jana@example.sk", 0),
    );
    store.set_seen(id, true).unwrap();
    assert!(store.server_destroyed(&"M1".parse().unwrap()).unwrap());
    assert!(store.email(id).unwrap().is_none());
    assert_eq!(store.pending_count().unwrap(), 0, "nothing left to tell it");
    assert!(!store.server_destroyed(&"M1".parse().unwrap()).unwrap());

    let mut draft = server("D1", "Y", &["D"], "me@example.com", 5);
    draft.keywords = ids(&["$draft"]);
    let draft_id = import(&store, &map, &draft);
    assert_eq!(store.email(draft_id).unwrap().unwrap().role, Role::Draft);
    // Edited here, deleted elsewhere: it stays, a new one to the server.
    let edit = Draft {
        to: "jana@example.sk".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Edited".into(),
        body: "More.".into(),
        rich: None,
        language: Language::EnglishUs,
        in_reply_to: None,
    };
    store.save_draft(Some(draft_id), &edit, at(6)).unwrap();
    assert!(!store.server_destroyed(&"D1".parse().unwrap()).unwrap());
    let copy = store.server_copy(draft_id).unwrap().unwrap();
    assert_eq!(copy.jmap_id, None);
    assert_eq!(store.pending_changes(draft_id).unwrap(), ["draft"]);

    // Put in the Trash elsewhere, not being written: deleted here, the server's copy destroyed.
    let mut other = server("D2", "Z", &["D"], "me@example.com", 7);
    other.keywords = ids(&["$draft"]);
    let other_id = import(&store, &map, &other);
    store
        .update_from_server(&map, other_id, &ids(&["T"]), &ids(&["$draft"]))
        .unwrap();
    assert!(store.email(other_id).unwrap().is_none());
    assert!(store.pending_destroy(&"D2".parse().unwrap()).unwrap());
}

#[test]
fn changes_for_the_server_are_tried_again_later_without_holding_up_the_rest() {
    let (store, map) = store();
    let one = import(
        &store,
        &map,
        &server("M1", "X", &["I"], "jana@example.sk", 0),
    );
    let two = import(
        &store,
        &map,
        &server("M2", "Y", &["I"], "peter@example.org", 1),
    );
    store.set_seen(one, true).unwrap();
    store.set_seen(two, true).unwrap();
    let now = at(0);
    let due = store.due_changes(now, 10).unwrap();
    assert_eq!(due.len(), 2);
    assert_eq!(due[0].email, one);
    assert_eq!(due[0].change, Change::Seen(true));
    store.tried(due[0].id).unwrap();
    store
        .postpone(&due[0], "forbidden", now + Duration::minutes(5))
        .unwrap();
    let due_now = store.due_changes(now, 10).unwrap();
    assert_eq!(due_now.len(), 1);
    assert_eq!(due_now[0].email, two);
    assert_eq!(
        store.next_retry().unwrap(),
        Some(now + Duration::minutes(5))
    );
    store.acknowledge(due_now[0].id).unwrap();
    let later = store.due_changes(now + Duration::minutes(6), 10).unwrap();
    assert_eq!(later.len(), 1);
    assert_eq!(later[0].attempts, 1);
    // A newer change replaces it, fresh: the late acknowledgement can't take it.
    store.set_seen(one, false).unwrap();
    store.acknowledge(later[0].id).unwrap();
    assert_eq!(store.pending_changes(one).unwrap(), ["seen=0"]);
}

#[test]
fn a_draft_put_back_as_its_server_copy_was_destroyed_goes_to_the_server_again() {
    let (store, map) = store();
    let mut draft = server("D1", "Y", &["D"], "me@example.com", 5);
    draft.keywords = ids(&["$draft"]);
    let id = import(&store, &map, &draft);
    let gone = store.delete_draft(id).unwrap().unwrap();
    let destroy = store.due_changes(Utc::now(), 10).unwrap();
    assert_eq!(destroy[0].change, Change::Destroy("D1".parse().unwrap()));
    // The sync asks the server to destroy it; it's put back as the request goes.
    store.restore_draft(&gone).unwrap();
    store
        .destroyed_on_server(destroy[0].id, &"D1".parse().unwrap())
        .unwrap();
    assert_eq!(store.server_copy(id).unwrap().unwrap().jmap_id, None);
    assert_eq!(store.pending_changes(id).unwrap(), ["draft"]);
}

#[test]
fn a_draft_gets_a_message_id_for_the_server_kept_for_its_revisions() {
    let (store, _) = store();
    let draft = Draft {
        to: "jana@example.sk".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Hi".into(),
        body: "Hi.".into(),
        rich: None,
        language: Language::EnglishUs,
        in_reply_to: None,
    };
    let id = store.save_draft(None, &draft, at(0)).unwrap();
    let first = store.outgoing(id).unwrap().unwrap();
    assert!(first.message_id.starts_with('<') && first.message_id.ends_with("@example.com>"));
    store.save_draft(Some(id), &draft, at(1)).unwrap();
    assert_eq!(
        store.outgoing(id).unwrap().unwrap().message_id,
        first.message_id
    );
    assert_eq!(first.role, Role::Draft);
    assert_eq!(first.mailbox, Mailbox::Drafts);
}

#[test]
fn replacing_a_draft_keeps_cleanup_separate_from_discard_and_undo() {
    let (store, map) = store();
    let mut draft = server("D1", "Y", &["D"], "me@example.com", 5);
    draft.keywords = ids(&["$draft", "$seen"]);
    let id = import(&store, &map, &draft);
    let old = "D1".parse().unwrap();
    store.retire_draft(id, &old).unwrap();
    assert!(store.pending_changes(id).unwrap().is_empty());
    store
        .set_server_copy(
            id,
            &"D2".parse().unwrap(),
            &draft.mailboxes,
            &draft.keywords,
        )
        .unwrap();
    store.retire_draft(id, &old).unwrap();
    store.retire_draft(id, &old).unwrap();
    let before = store.server_copy(id).unwrap();
    let gone = store.delete_draft(id).unwrap().unwrap();
    assert_eq!(
        store.pending_changes(id).unwrap(),
        ["destroy=D1", "destroy=D2"]
    );
    assert!(store.is_empty().unwrap());
    assert!(
        store
            .set_sync_account(&SyncAccount {
                server: "https://example.com".into(),
                username: "me@example.com".into(),
            })
            .is_err()
    );
    store.restore_draft(&gone).unwrap();
    assert_eq!(store.server_copy(id).unwrap(), before);
    assert_eq!(store.pending_changes(id).unwrap(), ["destroy=D1", "draft"]);
}

/// A reply to Jana's message M1 sent here at `minutes`, and what it answers.
fn reply_sent(store: &Store, map: &HashMap<String, Mailbox>, minutes: i64) -> (EmailId, EmailId) {
    let jana = import(store, map, &server("M1", "X", &["I"], "jana@example.sk", 0));
    let draft = Draft {
        to: "Jana <jana@example.sk>".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Re: Message M1".into(),
        body: "Yes.".into(),
        rich: None,
        language: Language::EnglishUs,
        in_reply_to: Some(jana),
    };
    let id = store.save_draft(None, &draft, at(minutes)).unwrap();
    store.send_draft(id, "", at(minutes + 1)).unwrap();
    (id, jana)
}

/// What every list showing message `id` says of its sending: the Sent list, its thread's row
/// in the inbox (once it's the thread's newest, read), the thread, a search; and its sheet.
fn unsent_everywhere(store: &Store, id: EmailId) -> Vec<Option<Unsent>> {
    let sent = store.emails_after(Mailbox::Sent, None, 50).unwrap();
    let inbox = store.emails_after(Mailbox::Inbox, None, 50).unwrap();
    let thread = store.thread(id).unwrap();
    let found = store.search("Yes", 50).unwrap();
    let of = |rows: &[EmailSummary]| {
        let row = rows.iter().find(|row| row.id == id);
        row.unwrap_or_else(|| panic!("{id} listed: {rows:?}"))
            .unsent
            .clone()
    };
    vec![
        of(&sent),
        of(&inbox),
        of(&thread),
        of(&found),
        store.email(id).unwrap().unwrap().unsent,
    ]
}

#[test]
fn mail_sent_here_reads_as_not_sent_till_the_server_has_sent_it() {
    // Without an account, nothing queued is ever sent: nothing's marked.
    let (alone, map) = store();
    let (id, jana) = reply_sent(&alone, &map, 5);
    alone.set_seen(jana, true).unwrap();
    assert!(
        alone
            .pending_changes(id)
            .unwrap()
            .contains(&"send".to_string())
    );
    assert_eq!(unsent_everywhere(&alone, id), vec![None; 5]);
    assert_eq!(alone.refused_sends().unwrap(), 0);

    // Syncing: waiting, in every list that shows it, and on its sheet.
    let (store, map) = store();
    store
        .set_sync_account(&SyncAccount::new(
            "https://jmap.example.com",
            "me@example.com",
        ))
        .unwrap();
    let (id, jana) = reply_sent(&store, &map, 5);
    store.set_seen(jana, true).unwrap();
    assert_eq!(
        unsent_everywhere(&store, id),
        vec![Some(Unsent::Waiting); 5]
    );
    // Jana's isn't mine; nor is a draft, which isn't sent.
    assert_eq!(store.email(jana).unwrap().unwrap().unsent, None);
    let draft = Draft {
        to: "Peter <peter@example.org>".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Later".into(),
        body: "Not yet.".into(),
        rich: None,
        language: Language::EnglishUs,
        in_reply_to: None,
    };
    let kept = store.save_draft(None, &draft, at(20)).unwrap();
    assert_eq!(store.email(kept).unwrap().unwrap().unsent, None);

    // Tried, and no answer (offline): waiting still.
    let send = (store.due_changes(at(10), 10).unwrap().into_iter())
        .find(|pending| pending.email == id && pending.change == Change::Send)
        .unwrap();
    store.tried(send.id).unwrap();
    assert_eq!(
        unsent_everywhere(&store, id),
        vec![Some(Unsent::Waiting); 5]
    );

    // Refused: not sent, why, and when it's tried again.
    let again = at(15);
    store
        .postpone(&send, "forbiddenFrom: not yours", again)
        .unwrap();
    let refused = Unsent::Refused {
        reason: "forbiddenFrom: not yours".into(),
        retry_at: Some(again),
    };
    assert_eq!(
        unsent_everywhere(&store, id),
        vec![Some(refused.clone()); 5]
    );
    assert_eq!(store.refused_sends().unwrap(), 1);

    // A new token: due now, and not sent till it's sent.
    assert_eq!(store.retry_now().unwrap(), 1);
    let refused_now = Unsent::Refused {
        reason: "forbiddenFrom: not yours".into(),
        retry_at: None,
    };
    assert_eq!(store.email(id).unwrap().unwrap().unsent, Some(refused_now));

    // Sent: nothing more to say, anywhere.
    store.acknowledge(send.id).unwrap();
    assert_eq!(unsent_everywhere(&store, id), vec![None; 5]);
    assert_eq!(store.refused_sends().unwrap(), 0);
}

#[test]
fn a_read_only_token_holds_what_waits_to_be_sent_saying_why() {
    let (store, map) = store();
    store
        .set_sync_account(&SyncAccount::new(
            "https://jmap.example.com",
            "me@example.com",
        ))
        .unwrap();
    let (id, jana) = reply_sent(&store, &map, 5);
    store.set_seen(jana, true).unwrap();
    assert_eq!(store.hold_sends("the token is read-only").unwrap(), 1);
    assert_eq!(
        store.hold_sends("the token is read-only").unwrap(),
        0,
        "once"
    );
    assert_eq!(
        store.email(id).unwrap().unwrap().unsent,
        Some(Unsent::Refused {
            reason: "the token is read-only".into(),
            retry_at: None,
        })
    );
    // Only the message: Jana's read state waits as it was, and both are due for a token that may.
    let due = store.due_changes(at(6), 10).unwrap();
    assert_eq!(due.len(), 2, "{due:?}");
    assert!(due.iter().all(|pending| pending.attempts == 0));
    assert_eq!(store.next_retry().unwrap(), None);
}

#[test]
fn mine_not_sent_is_held_in_the_trash_and_deleted_for_good_with_it() {
    let (store, _) = store();
    store
        .set_sync_account(&SyncAccount::new(
            "https://jmap.example.com",
            "me@example.com",
        ))
        .unwrap();
    let draft = Draft {
        to: "Jana <jana@example.sk>".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Testing".into(),
        body: "Yes.".into(),
        rich: None,
        language: Language::EnglishUs,
        in_reply_to: None,
    };
    let id = store.save_draft(None, &draft, at(0)).unwrap();
    store.send_draft(id, "", at(1)).unwrap();
    let thread = store.thread_of(id).unwrap().unwrap();
    let sends = |store: &Store, now| -> Vec<Pending> {
        (store.due_changes(now, 10).unwrap().into_iter())
            .filter(|pending| pending.email == id && pending.change == Change::Send)
            .collect()
    };
    // Refused: made on the server as a draft, tried again in a while.
    let send = sends(&store, at(2)).pop().expect("due");
    store.tried(send.id).unwrap();
    let copy: JmapEmailId = "M9".parse().unwrap();
    store
        .set_server_copy(id, &copy, &ids(&["D"]), &ids(&["$draft", "$seen"]))
        .unwrap();
    store
        .postpone(&send, "forbiddenFrom: not yours", at(5))
        .unwrap();
    assert_eq!(store.next_retry().unwrap(), Some(at(5)));
    assert_eq!(store.refused_sends().unwrap(), 1);
    assert_eq!(store.changes_to_send().unwrap(), 1);

    // In the Trash: held, not tried even once it's due, nor waited for, nor counted as to send.
    let before = store.thread_state(thread).unwrap().unwrap();
    store
        .set_thread_state(thread, ThreadState::at(Mailbox::Trash))
        .unwrap();
    assert_eq!(sends(&store, at(60)), []);
    assert_eq!(
        store.next_retry().unwrap(),
        None,
        "nothing to wake the sync for"
    );
    assert_eq!(store.refused_sends().unwrap(), 0);
    assert_eq!(
        store.changes_to_send().unwrap(),
        1,
        "only its move to the Trash"
    );
    assert_eq!(store.pending_count().unwrap(), 2, "its sending kept");
    let trashed = Unsent::Trashed {
        reason: Some("forbiddenFrom: not yours".into()),
    };
    assert_eq!(
        store.email(id).unwrap().unwrap().unsent,
        Some(trashed.clone())
    );
    let trash = store.emails_after(Mailbox::Trash, None, 10).unwrap();
    assert_eq!(trash[0].unsent, Some(trashed));

    // Out of it (⌘Z, as here, or `s`): tried again, as it was.
    store.set_thread_state(thread, before).unwrap();
    assert_eq!(sends(&store, at(60)).len(), 1);
    assert_eq!(store.next_retry().unwrap(), Some(at(5)));
    assert_eq!(store.refused_sends().unwrap(), 1);
    assert!(matches!(
        store.email(id).unwrap().unwrap().unsent,
        Some(Unsent::Refused { .. })
    ));

    // In the Trash again, it's deleted for good with the rest: its sending goes, and the copy
    // the server made is destroyed there.
    store
        .set_thread_state(thread, ThreadState::at(Mailbox::Trash))
        .unwrap();
    assert_eq!(store.to_destroy(Purge::Thread(thread)).unwrap(), 1);
    assert_eq!(store.destroy_trash(Purge::Thread(thread)).unwrap(), [id]);
    assert!(store.email(id).unwrap().is_none());
    assert_eq!(store.pending_changes(id).unwrap(), ["destroy=M9"]);
    assert_eq!(store.thread_state(thread).unwrap(), None);
}

#[test]
fn mine_waiting_to_be_sent_says_so_in_the_trash_and_goes_with_it() {
    let (store, map) = store();
    store
        .set_sync_account(&SyncAccount::new(
            "https://jmap.example.com",
            "me@example.com",
        ))
        .unwrap();
    // A reply, not tried yet: never on the server, nothing to tell it once it's gone.
    let (id, jana) = reply_sent(&store, &map, 5);
    let thread = store.thread_of(id).unwrap().unwrap();
    store
        .set_thread_state(thread, ThreadState::at(Mailbox::Trash))
        .unwrap();
    assert_eq!(
        store.email(id).unwrap().unwrap().unsent,
        Some(Unsent::Trashed { reason: None })
    );
    assert_eq!(store.email(jana).unwrap().unwrap().unsent, None);
    assert_eq!(store.destroy_trash(Purge::All).unwrap(), [jana, id]);
    assert_eq!(store.pending_changes(id).unwrap(), Vec::<String>::new());
}

#[test]
fn what_a_message_not_sent_says_of_itself() {
    let now = at(0);
    assert_eq!(Unsent::Waiting.short(), "Waiting to be sent");
    assert!(!Unsent::Waiting.warns(), "it only waits");
    assert_eq!(Unsent::Waiting.describe(now), "Waiting to be sent");
    let refused = |reason: &str, retry_at| Unsent::Refused {
        reason: reason.into(),
        retry_at,
    };
    let later = now + Duration::minutes(30);
    let local = later.with_timezone(&chrono::Local).format("%H:%M");
    assert_eq!(refused("x", Some(later)).short(), "Not sent");
    assert!(refused("x", Some(later)).warns());
    assert_eq!(
        refused("the token can't send mail", Some(later)).describe(now),
        format!("Not sent: the token can't send mail. Trying again at {local}.")
    );
    // Its own full stop once; due already, tried again as the sync can; or not till a token may.
    assert_eq!(
        refused("Rate limit exceeded.", Some(now)).describe(now),
        "Not sent: Rate limit exceeded. Trying again."
    );
    assert_eq!(
        refused("the token is read-only", None).describe(now),
        "Not sent: the token is read-only."
    );
    // In the Trash: not sent, quietly, nor tried again from there; why, if it was refused.
    let trashed = |reason: Option<&str>| Unsent::Trashed {
        reason: reason.map(String::from),
    };
    assert_eq!(trashed(None).short(), "Not sent");
    assert!(!trashed(Some("x")).warns(), "nothing to do about it there");
    assert_eq!(trashed(None).describe(now), "Not sent: it's in the Trash.");
    assert_eq!(
        trashed(Some("forbiddenFrom: not yours.")).describe(now),
        "Not sent: forbiddenFrom: not yours. Not tried again in the Trash."
    );
}

/// A header section with Fastmail's Authentication-Results at its top, saying `dmarc` for
/// `domain`, and a sender's own under it.
fn fastmail_said(dmarc: &str, domain: &str) -> String {
    format!(
        "Received: from mx by compute\r\n\
         Authentication-Results: phl-mx-02.messagingengine.com;\r\n    dkim=pass \
         header.d={domain};\r\n    dmarc={dmarc} (p=none) header.from={domain};\r\n    \
         spf=pass smtp.mailfrom=me@{domain}\r\n\
         Authentication-Results: mx.example.org; dmarc=pass header.from={domain}\r\n\
         From: me@{domain}\r\n"
    )
}

#[test]
fn mail_from_my_address_loads_remote_content_only_when_fastmail_said_it_passed_dmarc() {
    let (store, map) = store();
    store
        .set_identity(&Address::new("", "me@example.com"))
        .unwrap();
    store
        .set_sync_account(&SyncAccount::new(
            "https://api.fastmail.com",
            "me@example.com",
        ))
        .unwrap();
    let remote = |id: EmailId| store.remote_content(&store.email(id).unwrap().unwrap());
    let headers = |id: EmailId| -> Option<String> {
        store
            .connection
            .query_row("SELECT headers FROM emails WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .unwrap()
    };
    let mine = |id: &str, thread: &str, headers: String| ServerEmail {
        headers,
        ..server(id, thread, &["I"], "me@example.com", 0)
    };
    // Mine, passed: it loads. Its header section is kept as it came.
    let passed = import(
        &store,
        &map,
        &mine("M1", "X", fastmail_said("pass", "example.com")),
    );
    assert_eq!(headers(passed), Some(fastmail_said("pass", "example.com")));
    assert_eq!(remote(passed), RemoteContent::Allowed);
    // Mine, not passed, or passed for another domain, or no word at all: nothing loads, as a
    // stranger's doesn't.
    let failed = import(
        &store,
        &map,
        &mine("M2", "Y", fastmail_said("fail", "example.com")),
    );
    assert_eq!(remote(failed), RemoteContent::Blocked);
    let other = import(
        &store,
        &map,
        &mine("M3", "Z", fastmail_said("pass", "example.org")),
    );
    assert_eq!(remote(other), RemoteContent::Blocked);
    let none = import(&store, &map, &mine("M4", "W", String::new()));
    assert_eq!(remote(none), RemoteContent::Blocked);
    // Brought in again, what the server says now.
    assert_eq!(
        store
            .import_server_email(&map, &mine("M2", "Y", fastmail_said("pass", "example.com")))
            .unwrap(),
        Imported::Updated(failed)
    );
    assert_eq!(remote(failed), RemoteContent::Allowed);
    // In Spam, nothing loads, passed or not.
    store
        .set_thread_state(
            store.thread_of(failed).unwrap().unwrap(),
            ThreadState::at(Mailbox::Junk),
        )
        .unwrap();
    assert_eq!(remote(failed), RemoteContent::Blocked);
    // A new sender's, passed: nothing either. Approving them is what loads theirs.
    let stranger = ServerEmail {
        headers: fastmail_said("pass", "example.org"),
        ..server("M5", "V", &["I"], "kevin@example.org", 0)
    };
    let stranger = import(&store, &map, &stranger);
    assert_eq!(remote(stranger), RemoteContent::Blocked);

    // Brought in before its headers were kept: nothing loads till they're here. The sync asks
    // for mine first, from the server (not mine that's here alone).
    store
        .connection
        .execute(
            "UPDATE emails SET headers = NULL WHERE id IN (?1, ?2)",
            [stranger, passed],
        )
        .unwrap();
    let here_alone = store
        .insert_incoming(&Incoming {
            jmap_id: None,
            bcc: "",
            mailbox: Mailbox::Inbox,
            thread: None,
            seen: false,
            from: Address::new("", "me@example.com"),
            reply_to: "",
            to: "me@example.com",
            cc: "",
            subject: "Note to self",
            text: "",
            html: "",
            format: TextFormat::default(),
            remote_images: 0,
            received_at: at(10),
            message_id: None,
            references: "",
        })
        .unwrap();
    assert_eq!(headers(here_alone), None);
    assert_eq!(remote(passed), RemoteContent::Blocked);
    assert_eq!(
        store.without_headers(10).unwrap(),
        [
            (passed, "M1".parse().unwrap()),
            (stranger, "M5".parse().unwrap())
        ]
    );
    store
        .set_headers(passed, &fastmail_said("pass", "example.com"))
        .unwrap();
    assert_eq!(remote(passed), RemoteContent::Allowed);
    store.set_headers(stranger, "").unwrap();
    assert_eq!(store.without_headers(10).unwrap(), []);
}

#[test]
fn an_approved_senders_mail_loads_unless_fastmail_doubts_its_theirs_or_i_say_so() {
    let (store, map) = store();
    store
        .set_sync_account(&SyncAccount::new(
            "https://api.fastmail.com",
            "me@example.com",
        ))
        .unwrap();
    let maria = "maria@example.org";
    let theirs = |id: &str, headers: String| {
        let email = ServerEmail {
            headers,
            ..server(id, id, &["I"], maria, 0)
        };
        import(&store, &map, &email)
    };
    let passed = theirs("M1", fastmail_said("pass", "example.org"));
    store
        .connection
        .execute(
            "UPDATE contacts SET approved = 1 WHERE id = ?1",
            [store.sender(maria).unwrap().unwrap().contact_id],
        )
        .unwrap();
    let email = |id: EmailId| store.email(id).unwrap().unwrap();
    let remote = |id: EmailId| store.remote_content(&email(id));
    let doubt = |id: EmailId| store.doubt(&email(id));
    assert_eq!(
        (remote(passed), doubt(passed)),
        (RemoteContent::Allowed, None)
    );
    // Their domain has no DMARC, but signed it.
    let signed = theirs("M2", fastmail_said("none", "example.org"));
    assert_eq!(
        (remote(signed), doubt(signed)),
        (RemoteContent::Allowed, None)
    );
    // Brought in from elsewhere: Fastmail never saw it come in.
    let imported = theirs(
        "M3",
        "Authentication-Results: mx.example.com; dmarc=fail\r\n".into(),
    );
    assert_eq!(
        (remote(imported), doubt(imported)),
        (RemoteContent::Allowed, None)
    );
    // Failed: nothing loads, till I say so, of this one alone.
    let forged = theirs("M4", fastmail_said("fail", "example.org"));
    let again = theirs("M5", fastmail_said("fail", "example.org"));
    assert_eq!(doubt(forged), Some(RemoteContent::Blocked));
    assert_eq!(remote(forged), RemoteContent::Blocked);
    store.load_remote(forged).unwrap();
    assert_eq!(doubt(forged), Some(RemoteContent::Allowed));
    assert_eq!(remote(forged), RemoteContent::Allowed);
    assert_eq!(remote(again), RemoteContent::Blocked);
    // Not in Spam, nor once they're blocked, whatever I said.
    let thread = store.thread_of(forged).unwrap().unwrap();
    store
        .set_thread_state(thread, ThreadState::at(Mailbox::Junk))
        .unwrap();
    assert_eq!(
        (remote(forged), doubt(forged)),
        (RemoteContent::Blocked, None)
    );
    // Its headers not here yet: nothing loads, and nothing's said.
    store
        .connection
        .execute("UPDATE emails SET headers = NULL WHERE id = ?1", [passed])
        .unwrap();
    assert_eq!(
        (remote(passed), doubt(passed)),
        (RemoteContent::Blocked, None)
    );
    // Another server's word isn't taken: as before, approving them is enough.
    store
        .set_sync_value("server", "https://mail.example.com")
        .unwrap();
    assert_eq!(
        (remote(again), doubt(again)),
        (RemoteContent::Allowed, None)
    );
}

#[test]
fn older_mail_and_mine_dont_follow_a_message_deleted_alone_to_the_trash() {
    // The newest first, as the backfill brings them in, and the oldest first.
    for newest_first in [true, false] {
        let (store, map) = store();
        let gone = server("M4", "X", &["T"], "jana@example.sk", 30);
        let mine = server("M3", "X", &["S"], "me@example.com", 20);
        let older = server("M2", "X", &["A"], "jana@example.sk", 10);
        let oldest = server("M1", "X", &["A"], "jana@example.sk", 0);
        let mut order = [&gone, &mine, &older, &oldest];
        if !newest_first {
            order.reverse();
        }
        for email in order {
            import(&store, &map, email);
        }
        let id = |email: &ServerEmail| store.email_by_jmap_id(&email.jmap_id).unwrap().unwrap();
        assert_eq!(place(&store, id(&gone)), Mailbox::Trash);
        assert_eq!(place(&store, id(&mine)), Mailbox::Sent);
        assert_eq!(place(&store, id(&older)), Mailbox::Archive);
        assert_eq!(place(&store, id(&oldest)), Mailbox::Archive);
        // Nothing for the server to move, and the rest are one thread, the server's.
        assert_eq!(store.pending_count().unwrap(), 0);
        let thread = store.thread_of(id(&older)).unwrap();
        assert_eq!(store.thread_of(id(&mine)).unwrap(), thread);
        assert_eq!(store.thread_of(id(&oldest)).unwrap(), thread);
        assert_ne!(store.thread_of(id(&gone)).unwrap(), thread);
        assert_eq!(store.local_thread_for("X").unwrap(), thread);
        // A new one comes in to them; the one deleted stays deleted.
        let new = import(
            &store,
            &map,
            &server("M5", "X", &["I"], "jana@example.sk", 40),
        );
        assert_eq!(store.thread_of(new).unwrap(), thread);
        assert_eq!(place(&store, id(&older)), Mailbox::Inbox);
        assert_eq!(place(&store, id(&gone)), Mailbox::Trash);
    }
}

#[test]
fn new_mail_takes_its_thread_out_of_the_trash() {
    let (store, map) = store();
    let gone = import(
        &store,
        &map,
        &server("M1", "X", &["T"], "jana@example.sk", 0),
    );
    let new = import(
        &store,
        &map,
        &server("M2", "X", &["I"], "jana@example.sk", 5),
    );
    assert_eq!(
        store.thread_of(new).unwrap(),
        store.thread_of(gone).unwrap()
    );
    assert_eq!(place(&store, gone), Mailbox::Inbox);
    assert_eq!(store.pending_changes(gone).unwrap(), ["mailbox=inbox"]);
}

/// A draft to `to`.
fn note(to: &str) -> Draft {
    Draft {
        to: to.into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Plan".into(),
        body: "Shall we?".into(),
        rich: None,
        language: Language::EnglishUs,
        in_reply_to: None,
    }
}

#[test]
fn mine_sent_from_here_doesnt_join_its_server_thread_in_the_trash() {
    let (store, map) = store();
    let gone = import(
        &store,
        &map,
        &server("M1", "X", &["T"], "jana@example.sk", 0),
    );
    let mine = store
        .save_draft(None, &note("jana@example.sk"), at(5))
        .unwrap();
    store.send_draft(mine, "", at(6)).unwrap();
    store.set_server_thread(mine, "X").unwrap();
    assert_eq!(place(&store, mine), Mailbox::Sent);
    assert_eq!(place(&store, gone), Mailbox::Trash);
    // A reply comes in to mine.
    let reply = import(
        &store,
        &map,
        &server("M2", "X", &["I"], "jana@example.sk", 10),
    );
    assert_eq!(
        store.thread_of(reply).unwrap(),
        store.thread_of(mine).unwrap()
    );
    assert_eq!(place(&store, gone), Mailbox::Trash);
}

#[test]
fn mail_put_in_the_trash_again_is_dated_then_not_as_it_went_there_before() {
    let (store, map) = store();
    let long_ago = "2026-01-02T00:00:00.000Z";
    let read = |thread: &str| {
        store
            .connection
            .execute(
                "INSERT INTO trash_dates (jmap_thread_id, trashed_at) VALUES (?1, ?2)",
                [thread, long_ago],
            )
            .unwrap();
    };
    read("X");
    let id = import(
        &store,
        &map,
        &server("M1", "X", &["T"], "jana@example.sk", 0),
    );
    let thread = store.thread_of(id).unwrap().unwrap();
    let trashed_at = || {
        let state = store.thread_state(thread).unwrap().unwrap();
        state.trash.unwrap().at
    };
    assert_eq!(timestamp(trashed_at()), long_ago);
    // Taken out here, and put there again elsewhere before the Trash's record is written.
    store
        .set_thread_state(thread, ThreadState::at(Mailbox::Inbox))
        .unwrap();
    store
        .connection
        .execute("DELETE FROM pending_changes", [])
        .unwrap();
    store
        .update_from_server(&map, id, &ids(&["T"]), &[])
        .unwrap();
    assert_eq!(place(&store, id), Mailbox::Trash);
    assert!(Utc::now() - trashed_at() < Duration::minutes(1));
    assert_eq!(
        store
            .destroy_trash(Purge::Before(Utc::now() - Duration::days(30)))
            .unwrap(),
        []
    );
}

#[test]
fn someone_i_wrote_to_is_known_however_long_their_address() {
    let (store, map) = store();
    // Longer than a `LIKE` pattern may be (50,000 bytes).
    let long = format!("{}@example.sk", "a".repeat(50_001));
    import(
        &store,
        &map,
        &server("S1", "X", &["S"], "me@example.com", 0),
    );
    let id = import(&store, &map, &server("M1", "Y", &["I"], &long, 5));
    assert!(!store.sender_of(id).unwrap().unwrap().approved);
    assert!(!store.wrote_to(&long).unwrap());
    let mut mine = server("S2", "Z", &["S"], "me@example.com", 10);
    mine.to = long.clone();
    import(&store, &map, &mine);
    assert!(store.wrote_to(&long).unwrap());
    // `%` and `_` in an address are themselves.
    let mut mine = server("S3", "W", &["S"], "me@example.com", 15);
    mine.to = "a_b@example.sk".into();
    import(&store, &map, &mine);
    assert!(store.wrote_to("a_b@example.sk").unwrap());
    assert!(!store.wrote_to("a%b@example.sk").unwrap());
}

#[test]
fn a_thread_left_with_only_mine_as_the_server_deletes_the_rest_is_in_no_drawer() {
    let (store, map) = store();
    let theirs = import(
        &store,
        &map,
        &server("M1", "X", &["I"], "jana@example.sk", 0),
    );
    let mine = import(
        &store,
        &map,
        &server("M2", "X", &["S"], "me@example.com", 5),
    );
    let thread = store.thread_of(theirs).unwrap().unwrap();
    assert_eq!(store.thread_of(mine).unwrap(), Some(thread));
    assert!(store.server_destroyed(&"M1".parse().unwrap()).unwrap());
    assert_eq!(
        store.thread_state(thread).unwrap(),
        Some(ThreadState::default())
    );
    assert_eq!(place(&store, mine), Mailbox::Sent);
    assert_eq!(store.count(Mailbox::Inbox).unwrap(), 0);
    assert_eq!(store.pending_count().unwrap(), 0);
}

#[test]
fn mine_in_the_servers_trash_is_put_back_in_sent_with_others_mail_in_its_thread() {
    let (store, map) = store();
    import(
        &store,
        &map,
        &server("M1", "X", &["A"], "jana@example.sk", 0),
    );
    let mine = import(
        &store,
        &map,
        &server("M2", "X", &["S", "T"], "me@example.com", 5),
    );
    assert_eq!(store.email(mine).unwrap().unwrap().role, Role::Sent);
    assert_eq!(place(&store, mine), Mailbox::Sent);
    assert_eq!(store.pending_changes(mine).unwrap(), ["mailbox=sent"]);
}

#[test]
fn where_a_thread_was_is_read_as_waterway_wrote_it_too() {
    let words = |words: &[&str]| words.iter().map(ToString::to_string).collect::<Vec<_>>();
    let earlier = words(&["$seen", "waterway_trashed_from_archive"]);
    assert_eq!(
        Origin::Trashed.in_keywords(&earlier),
        Some(Mailbox::Archive)
    );
    assert_eq!(Origin::Spam.in_keywords(&earlier), None);
    assert!(Origin::is_one("waterway_trashed_from_archive"));
    assert!(!Origin::is_one("waterway_trashed"));
    // Written since, today's goes first.
    let both = words(&[
        "waterway_trashed_from_archive",
        "wavelope_trashed_from_inbox",
    ]);
    assert_eq!(Origin::Trashed.in_keywords(&both), Some(Mailbox::Inbox));
    assert_eq!(
        Origin::Trashed.keyword(Mailbox::Inbox),
        "wavelope_trashed_from_inbox"
    );
}
