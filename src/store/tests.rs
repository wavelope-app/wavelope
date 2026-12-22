use chrono::{DateTime, Duration, TimeZone};

use super::settings::with_signature;
use super::*;
use crate::address::Address;
use crate::rich::{Rich, TextFormat};
use crate::spelling::Language;

fn at(minutes: i64) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 1, 9, 0, 0).unwrap() + Duration::minutes(minutes)
}

#[test]
fn remote_content_loads_only_for_my_own_mail_and_approved_senders_out_of_spam() {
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
    let mut stale = from("maria@acme-design.com");
    stale.from.email = "different@example.org".into();
    assert_eq!(remote(&stale), RemoteContent::Blocked);
    let mut forged = from("emma@talenthub.io");
    forged.role = Role::Sent;
    assert_eq!(remote(&forged), RemoteContent::Blocked);
    // In Spam, nothing loads, even an approved sender's; out of it, theirs does again.
    let maria = from("maria@acme-design.com");
    store
        .set_thread_state(
            maria.thread_id,
            ThreadState {
                spam_from: Some(Mailbox::Inbox),
                ..ThreadState::at(Mailbox::Junk)
            },
        )
        .unwrap();
    assert_eq!(remote(&maria), RemoteContent::Blocked);
    store
        .set_thread_state(maria.thread_id, ThreadState::at(Mailbox::Inbox))
        .unwrap();
    assert_eq!(remote(&maria), RemoteContent::Allowed);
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
        jmap_id: None,
        bcc: "",
        message_id: None,
        references: "",
        thread: None,
    }
}

/// The thread a message is in.
fn thread_of(store: &Store, id: EmailId) -> ThreadId {
    store.thread_of(id).unwrap().unwrap()
}

/// Moves a message's thread.
fn move_thread(store: &Store, id: EmailId, mailbox: Mailbox) -> Vec<Moved> {
    store
        .set_thread_state(thread_of(store, id), ThreadState::at(mailbox))
        .unwrap()
}

/// Where a message is.
fn place(store: &Store, id: EmailId) -> Mailbox {
    store.email(id).unwrap().unwrap().mailbox
}

fn subjects(emails: &[EmailSummary]) -> Vec<&str> {
    emails.iter().map(|email| email.subject.as_str()).collect()
}

#[test]
fn a_row_has_its_senders_contact_and_mine_their_first_recipients() {
    let store = Store::open_in_memory().unwrap();
    store
        .insert_incoming(&incoming("a@x.com", "Hello", "one", 0))
        .unwrap();
    let a = id_of(&store, "a@x.com");
    let inbox = store.emails_after(Mailbox::Inbox, None, 10).unwrap();
    assert_eq!(inbox[0].contact, Some(a));

    let draft = |to: &str, minutes| {
        let draft = Draft {
            to: to.into(),
            cc: String::new(),
            bcc: String::new(),
            subject: to.into(),
            body: "Hi".into(),
            rich: None,
            language: Language::EnglishUs,
            in_reply_to: None,
        };
        store.save_draft(None, &draft, at(minutes)).unwrap();
    };
    draft("A <A@x.com>, nobody@z.org", 1);
    draft("nobody@z.org, a@x.com", 2);
    draft("", 3);
    let drafts = store.emails_after(Mailbox::Drafts, None, 10).unwrap();
    let contacts: Vec<_> = drafts
        .iter()
        .map(|draft| (draft.to.as_str(), draft.contact))
        .collect();
    assert_eq!(
        contacts,
        [
            ("", None),
            ("nobody@z.org, a@x.com", None),
            ("A <A@x.com>, nobody@z.org", Some(a)),
        ]
    );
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
    store
        .set_sender_approved(id_of(&store, "A@X.com"), true)
        .unwrap();

    let inbox = store.emails(Mailbox::Inbox, 10).unwrap();
    assert_eq!(subjects(&inbox), ["Second", "First"]);
    assert_eq!(inbox[1].attachments, 1);
    assert!(inbox[1].sender_approved);
    assert!(!inbox[0].sender_approved);
    assert_eq!(store.unseen_count(Mailbox::Inbox).unwrap(), 2);
    // Read, it isn't counted, a new sender's no more than an approved sender's.
    assert!(store.set_seen(inbox[0].id, true).unwrap());
    assert!(!store.set_seen(inbox[0].id, true).unwrap(), "read already");
    assert_eq!(store.unseen_count(Mailbox::Inbox).unwrap(), 1);

    let email = store.email(first).unwrap().unwrap();
    assert_eq!(email.attachments[0].name, "plan.pdf");
    assert_eq!(email.attachments[0].size, 2048);
    let sender = store.sender("a@x.com").unwrap().unwrap();
    assert_eq!(sender.first_seen_at, Some(at(0)));
}

#[test]
fn the_dock_counts_unread_messages_in_sort_through_but_a_new_senders() {
    let store = Store::open_in_memory().unwrap();
    let plans = store
        .insert_incoming(&incoming("a@x.com", "Plans", "", 0))
        .unwrap();
    store
        .insert_incoming(&Incoming {
            thread: Some(thread_of(&store, plans)),
            ..incoming("a@x.com", "Re: Plans", "", 1)
        })
        .unwrap();
    let new = store
        .insert_incoming(&incoming("b@y.sk", "Hello", "", 2))
        .unwrap();
    let later = store
        .insert_incoming(&incoming("c@z.org", "Later", "", 3))
        .unwrap();
    let read = store
        .insert_incoming(&incoming("d@w.net", "Read", "", 4))
        .unwrap();
    for address in ["a@x.com", "c@z.org", "d@w.net"] {
        store
            .set_sender_approved(id_of(&store, address), true)
            .unwrap();
    }
    move_thread(&store, later, Mailbox::Later);
    store.set_seen(read, true).unwrap();
    // Both of the thread's messages, not the thread: not the new sender's, not Get back to's,
    // not one read.
    assert_eq!(store.unread_to_sort().unwrap(), 2);

    // A sender with no contact (the address malformed) isn't a new sender.
    store
        .insert_incoming(&incoming("", "No address", "", 5))
        .unwrap();
    assert_eq!(store.unread_to_sort().unwrap(), 3);
    // Approved, theirs counts.
    store
        .set_sender_approved(id_of(&store, "b@y.sk"), true)
        .unwrap();
    assert_eq!(store.unread_to_sort().unwrap(), 4);
    // Read, it doesn't; archived, nor does what's left of it.
    store.set_seen(new, true).unwrap();
    assert_eq!(store.unread_to_sort().unwrap(), 3);
    move_thread(&store, plans, Mailbox::Archive);
    assert_eq!(store.unread_to_sort().unwrap(), 1);
}

#[test]
fn state_changes_are_queued_for_the_server_and_can_be_put_back() {
    let store = Store::open_in_memory().unwrap();
    let id = store
        .insert_incoming(&incoming("a@x.com", "Hi", "", 0))
        .unwrap();
    let thread = thread_of(&store, id);
    let before = store.thread_state(thread).unwrap().unwrap();
    assert_eq!(before, ThreadState::at(Mailbox::Inbox));
    let moved = store
        .set_thread_state(thread, ThreadState::at(Mailbox::Archive))
        .unwrap();
    assert_eq!(
        moved,
        [Moved {
            id,
            from: Mailbox::Inbox,
            to: Mailbox::Archive
        }]
    );
    store.set_seen(id, true).unwrap();
    assert_eq!(
        store.thread_state(thread).unwrap(),
        Some(ThreadState::at(Mailbox::Archive))
    );
    store.set_thread_state(thread, before).unwrap();
    store.set_seen(id, false).unwrap();
    assert_eq!(store.thread_state(thread).unwrap(), Some(before));
    assert_eq!(
        store.pending_changes(id).unwrap(),
        ["mailbox=inbox", "seen=0"]
    );
}

#[test]
fn a_thread_moves_whole_mine_only_into_and_out_of_the_trash() {
    let store = Store::open_in_memory().unwrap();
    let first = store
        .insert_incoming(&incoming("a@x.com", "Plans", "Shall we?", 0))
        .unwrap();
    let draft = Draft {
        to: "a@x.com".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Re: Plans".into(),
        body: "Yes".into(),
        rich: None,
        language: Language::EnglishUs,
        in_reply_to: Some(first),
    };
    let mine = store.save_draft(None, &draft, at(1)).unwrap();
    store.send_draft(mine, "", at(2)).unwrap();
    let answer = store
        .insert_incoming(&Incoming {
            thread: Some(thread_of(&store, first)),
            ..incoming("a@x.com", "Re: Plans", "Great", 3)
        })
        .unwrap();
    let thread = thread_of(&store, first);
    assert_eq!(thread_of(&store, mine), thread);
    assert_eq!(thread_of(&store, answer), thread);
    // Archived: what came in moves; mine stays in Sent, nothing for the server.
    let moved = move_thread(&store, mine, Mailbox::Archive);
    let ids: Vec<EmailId> = moved.iter().map(|moved| moved.id).collect();
    assert_eq!(ids, [first, answer]);
    assert_eq!(place(&store, mine), Mailbox::Sent);
    assert_eq!(store.pending_changes(mine).unwrap(), ["send"]);
    // In the Trash, all of it, mine too, remembering where it was and since when.
    let moved = move_thread(&store, first, Mailbox::Trash);
    assert_eq!(moved.len(), 3);
    assert_eq!(
        moved[1],
        Moved {
            id: mine,
            from: Mailbox::Sent,
            to: Mailbox::Trash
        }
    );
    let email = store.email(mine).unwrap().unwrap();
    assert_eq!(
        (email.mailbox, email.trashed_from),
        (Mailbox::Trash, Some(Mailbox::Archive))
    );
    assert_eq!(store.count(Mailbox::Sent).unwrap(), 0);
    // Out of it: mine back in Sent, the rest where it goes.
    move_thread(&store, first, Mailbox::Inbox);
    assert_eq!(place(&store, mine), Mailbox::Sent);
    assert_eq!(place(&store, answer), Mailbox::Inbox);
    assert_eq!(store.email(mine).unwrap().unwrap().trashed_from, None);
    assert_eq!(
        store.pending_changes(mine).unwrap(),
        ["send", "mailbox=sent"]
    );
    // Sent and Drafts aren't places for a thread.
    for mailbox in [Mailbox::Sent, Mailbox::Drafts] {
        assert!(
            store
                .set_thread_state(thread, ThreadState::at(mailbox))
                .is_err()
        );
    }
    assert_eq!(place(&store, answer), Mailbox::Inbox);
}

#[test]
fn a_failed_transaction_changes_nothing_even_inside_another() {
    let store = Store::open_in_memory().unwrap();
    let id = store
        .insert_incoming(&incoming("a@x.com", "Hi", "", 0))
        .unwrap();
    let thread = thread_of(&store, id);
    let archived = ThreadState::at(Mailbox::Archive);
    let result: Result<()> = store.in_transaction(|store| {
        store.in_transaction(|store| store.set_thread_state(thread, archived))?;
        store.set_seen(id, true)?;
        bail!("something went wrong")
    });
    assert!(result.is_err());
    assert_eq!(place(&store, id), Mailbox::Inbox);
    assert!(store.pending_changes(id).unwrap().is_empty());
    // And the next one works.
    store.set_thread_state(thread, archived).unwrap();
    assert_eq!(store.pending_changes(id).unwrap(), ["mailbox=archive"]);
}

#[test]
fn a_sender_in_the_news_has_their_mail_filed_there() {
    let store = Store::open_in_memory().unwrap();
    let old = store
        .insert_incoming(&incoming("news@paper.sk", "Monday", "", 0))
        .unwrap();
    let ids = |moved: Vec<(ThreadId, ThreadState)>| -> Vec<ThreadId> {
        moved.into_iter().map(|(id, _)| id).collect()
    };
    let moved = store
        .set_sender_news(id_of(&store, "news@paper.sk"), true)
        .unwrap();
    assert_eq!(
        moved,
        [(thread_of(&store, old), ThreadState::at(Mailbox::Inbox))]
    );
    let later = store
        .insert_incoming(&incoming("News@Paper.sk", "Tuesday", "", 10))
        .unwrap();
    assert_eq!(
        subjects(&store.emails(Mailbox::News, 10).unwrap()),
        ["Tuesday", "Monday"]
    );
    assert!(store.emails(Mailbox::Inbox, 10).unwrap().is_empty());

    let back = store
        .set_sender_news(id_of(&store, "news@paper.sk"), false)
        .unwrap();
    assert_eq!(
        ids(back),
        [thread_of(&store, old), thread_of(&store, later)]
    );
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
    store
        .set_sender_news(id_of(&store, "offers@spammy.biz"), true)
        .unwrap();
    store
        .set_sender_approved(id_of(&store, "offers@spammy.biz"), true)
        .unwrap();
    move_thread(&store, inbox, Mailbox::Inbox);

    // Blocked: no longer approved nor in the news, their threads in the inbox and News move.
    let moved = store
        .set_sender_blocked(id_of(&store, "Offers@Spammy.biz"), true)
        .unwrap();
    assert_eq!(
        moved,
        [
            Refiled::Moved(thread_of(&store, inbox), ThreadState::at(Mailbox::Inbox)),
            Refiled::Moved(thread_of(&store, news), ThreadState::at(Mailbox::News)),
        ]
    );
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
        .set_sender_blocked(id_of(&store, "offers@spammy.biz"), false)
        .unwrap();
    assert_eq!(back.len(), 3);
    assert_eq!(store.count(Mailbox::Inbox).unwrap(), 3);
    assert!(!store.summary(later).unwrap().unwrap().sender_approved);
    let sender = store.sender("offers@spammy.biz").unwrap().unwrap();
    assert!(!sender.blocked && !sender.approved);
}

#[test]
fn a_spammers_mail_in_sort_through_and_their_later_mail_go_to_spam() {
    let store = Store::open_in_memory().unwrap();
    let prince = "prince@crypto.example";
    let offer = store
        .insert_incoming(&incoming(prince, "Royal offer", "", 0))
        .unwrap();
    let reminder = store
        .insert_incoming(&incoming(prince, "Royal reminder", "", 5))
        .unwrap();
    let receipt = store
        .insert_incoming(&incoming(prince, "Royal receipt", "", 6))
        .unwrap();
    move_thread(&store, receipt, Mailbox::Archive);
    let iron = store
        .insert_incoming(&incoming("kika@grapes.example", "Iron", "", 7))
        .unwrap();

    // A spammer: the rest of theirs in Sort through goes to Spam, to go back there as it's not
    // spam. Theirs elsewhere stays, and so does anyone else's.
    let contact = id_of(&store, prince);
    store.set_sender_spam(contact, true).unwrap();
    let moved = store.file_spammer(contact).unwrap();
    assert_eq!(
        moved,
        [
            (thread_of(&store, offer), ThreadState::at(Mailbox::Inbox)),
            (thread_of(&store, reminder), ThreadState::at(Mailbox::Inbox)),
        ]
    );
    let from_sort_through = ThreadState {
        spam_from: Some(Mailbox::Inbox),
        ..ThreadState::at(Mailbox::Junk)
    };
    assert_eq!(
        store.thread_state(thread_of(&store, offer)).unwrap(),
        Some(from_sort_through)
    );
    assert_eq!(
        store.pending_changes(reminder).unwrap().last().unwrap(),
        "mailbox=junk"
    );
    assert_eq!(place(&store, receipt), Mailbox::Archive);
    assert_eq!(place(&store, iron), Mailbox::Inbox);
    assert!(store.file_spammer(contact).unwrap().is_empty());

    // Their later mail comes in to Spam, as spam does (Not spam takes it to Sort through), and
    // the server's told. What the server filed elsewhere stays there.
    let again = store
        .insert_incoming(&incoming(prince, "Royal again", "", 10))
        .unwrap();
    assert_eq!(
        store.thread_state(thread_of(&store, again)).unwrap(),
        Some(ThreadState::at(Mailbox::Junk))
    );
    assert_eq!(store.pending_changes(again).unwrap(), ["mailbox=junk"]);
    let archived = store
        .insert_incoming(&Incoming {
            mailbox: Mailbox::Archive,
            ..incoming(prince, "Royal archive", "", 11)
        })
        .unwrap();
    assert_eq!(place(&store, archived), Mailbox::Archive);

    // No spammer any more, or approved: their mail comes in to Sort through again. Blocked, to
    // Blocked.
    store.set_sender_spam(contact, false).unwrap();
    let later = store
        .insert_incoming(&incoming(prince, "Royal later", "", 15))
        .unwrap();
    assert_eq!(place(&store, later), Mailbox::Inbox);
    store.set_sender_spam(contact, true).unwrap();
    store.set_sender_approved(contact, true).unwrap();
    let known = store
        .insert_incoming(&incoming(prince, "Royal known", "", 20))
        .unwrap();
    assert_eq!(place(&store, known), Mailbox::Inbox);
    store.set_sender_blocked(contact, true).unwrap();
    let blocked = store
        .insert_incoming(&incoming(prince, "Royal blocked", "", 25))
        .unwrap();
    assert_eq!(place(&store, blocked), Mailbox::Blocked);
}

#[test]
fn a_new_senders_mail_come_in_as_spam_makes_them_a_spammer_the_rest_of_theirs_along() {
    let store = Store::open_in_memory().unwrap();
    let parcel = "notice@parcel.example";
    let waiting = store
        .insert_incoming(&incoming(parcel, "Your parcel is waiting", "", 0))
        .unwrap();
    let thread = thread_of(&store, waiting);
    let receipt = store
        .insert_incoming(&incoming(parcel, "Your receipt", "", 2))
        .unwrap();
    move_thread(&store, receipt, Mailbox::Archive);
    // The server's filter put it in Junk: they're a spammer, as `x` makes them.
    let pay = store
        .insert_incoming(&Incoming {
            mailbox: Mailbox::Junk,
            ..incoming(parcel, "Pay 1.99 €", "", 5)
        })
        .unwrap();
    assert_eq!(
        store.thread_state(thread_of(&store, pay)).unwrap(),
        Some(ThreadState::at(Mailbox::Junk)),
        "come in as spam: Not spam takes it to Sort through"
    );
    assert!(
        store.pending_changes(pay).unwrap().is_empty(),
        "the server has it there"
    );
    let sender = store.sender(parcel).unwrap().unwrap();
    assert!(sender.spam && !sender.approved, "a spammer");
    let contact = store.contact(sender.contact_id).unwrap().unwrap();
    assert_eq!(contact.status(), ContactStatus::Spammer);
    // The rest of theirs in Sort through goes to Spam, to go back there as it's not spam; the
    // server's told. Theirs elsewhere stays.
    assert_eq!(
        store.thread_state(thread).unwrap(),
        Some(ThreadState {
            spam_from: Some(Mailbox::Inbox),
            ..ThreadState::at(Mailbox::Junk)
        })
    );
    assert_eq!(store.pending_changes(waiting).unwrap(), ["mailbox=junk"]);
    assert_eq!(place(&store, receipt), Mailbox::Archive);
    // Their next comes in to Spam, as a spammer's does.
    let next = store
        .insert_incoming(&incoming(parcel, "Delivery today", "", 10))
        .unwrap();
    assert_eq!(place(&store, next), Mailbox::Junk);
    assert_eq!(store.pending_changes(next).unwrap(), ["mailbox=junk"]);
}

#[test]
fn spam_come_in_from_someone_approved_blocked_or_me_makes_no_spammer() {
    let store = Store::open_in_memory().unwrap();
    let spam = |from: &str, subject: &str, minutes| {
        store
            .insert_incoming(&Incoming {
                mailbox: Mailbox::Junk,
                ..incoming(from, subject, "", minutes)
            })
            .unwrap()
    };
    // Approved: in Spam, and they're approved still; the rest of theirs stays.
    let friend = "friend@example.org";
    let hello = store
        .insert_incoming(&incoming(friend, "Hello", "", 0))
        .unwrap();
    store
        .set_sender_approved(id_of(&store, friend), true)
        .unwrap();
    let odd = spam(friend, "An odd one", 5);
    assert_eq!(place(&store, odd), Mailbox::Junk);
    let sender = store.sender(friend).unwrap().unwrap();
    assert!(sender.approved && !sender.spam);
    assert_eq!(place(&store, hello), Mailbox::Inbox);
    // Blocked: in Blocked, as their mail is.
    let pest = "pest@example.net";
    store
        .insert_incoming(&incoming(pest, "First", "", 10))
        .unwrap();
    store.set_sender_blocked(id_of(&store, pest), true).unwrap();
    let again = spam(pest, "Again", 15);
    assert_eq!(place(&store, again), Mailbox::Blocked);
    let sender = store.sender(pest).unwrap().unwrap();
    assert!(sender.blocked && !sender.spam);
    // Mine (an address of mine, made up by a spammer): I'm never a spammer.
    let mine = spam("me@example.com", "From yourself", 20);
    assert_eq!(place(&store, mine), Mailbox::Junk);
    let me = store.sender("me@example.com").unwrap().unwrap();
    assert!(me.me && !me.spam);
}

#[test]
fn nothing_is_sent_to_anyone_blocked() {
    let store = Store::open_in_memory().unwrap();
    store
        .insert_incoming(&incoming("offers@spammy.biz", "Deal", "", 0))
        .unwrap();
    store
        .set_sender_blocked(id_of(&store, "offers@spammy.biz"), true)
        .unwrap();
    let draft = |bcc: &str| Draft {
        to: "a@x.com".into(),
        cc: String::new(),
        bcc: bcc.into(),
        subject: "Hi".into(),
        body: "Hello".into(),
        rich: None,
        language: Language::EnglishUs,
        in_reply_to: None,
    };
    // Even in Bcc, in other letters: refused, it stays a draft.
    let id = store
        .save_draft(None, &draft("Offers <OFFERS@spammy.biz>"), at(1))
        .unwrap();
    let blocked = store
        .blocked_recipients(&[
            "a@x.com",
            "",
            "offers@spammy.biz, Offers <offers@spammy.biz>",
        ])
        .unwrap();
    assert_eq!(blocked.len(), 1, "once");
    let refused = store.send_draft(id, "", at(2)).unwrap_err();
    assert_eq!(refused.to_string(), "offers@spammy.biz is blocked");
    assert!(store.in_drafts(id).unwrap());
    // Unblocked, it goes.
    store
        .set_sender_blocked(id_of(&store, "offers@spammy.biz"), false)
        .unwrap();
    store.send_draft(id, "", at(3)).unwrap();
    assert!(!store.in_drafts(id).unwrap());
}

#[test]
fn a_list_has_a_row_for_each_thread_under_its_subject_by_when_it_was_last_written_in() {
    let store = Store::open_in_memory().unwrap();
    let plans = store
        .insert_incoming(&incoming("a@x.com", "Plans", "Shall we?", 0))
        .unwrap();
    let thread = thread_of(&store, plans);
    let other = store
        .insert_incoming(&incoming("b@y.com", "Other", "", 5))
        .unwrap();
    let answer = store
        .insert_incoming(&Incoming {
            thread: Some(thread),
            ..incoming("a@x.com", "Re: Plans", "Yes", 10)
        })
        .unwrap();
    // Both unread: the row is the oldest unread, under the thread's subject, dated when it was
    // last written in; newest thread first.
    let rows = store.emails_after(Mailbox::Inbox, None, 10).unwrap();
    assert_eq!(subjects(&rows), ["Plans", "Other"]);
    assert_eq!((rows[0].id, rows[0].received_at), (plans, at(10)));
    assert!(!rows[0].seen);
    assert_eq!(rows[0].thread_size, 2);
    assert_eq!(store.count(Mailbox::Inbox).unwrap(), 2);
    // The first read: the answer, unread.
    store.set_seen(plans, true).unwrap();
    assert_eq!(
        store.emails_after(Mailbox::Inbox, None, 10).unwrap()[0].id,
        answer
    );
    // All of it read: its newest, mine too (whom I wrote).
    store.set_seen(answer, true).unwrap();
    let reply = Draft {
        to: "a@x.com".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Re: Plans".into(),
        body: "Good".into(),
        rich: None,
        language: Language::EnglishUs,
        in_reply_to: Some(answer),
    };
    let mine = store.save_draft(None, &reply, at(15)).unwrap();
    // A draft isn't in the thread's row yet: a row of its own in Drafts.
    assert_eq!(
        store.emails_after(Mailbox::Inbox, None, 10).unwrap()[0].id,
        answer
    );
    assert_eq!(store.count(Mailbox::Drafts).unwrap(), 1);
    store.send_draft(mine, "", at(15)).unwrap();
    let rows = store.emails_after(Mailbox::Inbox, None, 10).unwrap();
    assert_eq!((rows[0].id, rows[0].mailbox), (mine, Mailbox::Sent));
    assert_eq!(rows[0].thread_mailbox, Some(Mailbox::Inbox));
    assert_eq!(subjects(&rows), ["Plans", "Other"]);
    // A page ends with a thread and the next starts after it.
    let first = store.emails_after(Mailbox::Inbox, None, 1).unwrap();
    let next = store.emails_after(Mailbox::Inbox, first.last(), 1).unwrap();
    assert_eq!(next[0].id, other);
    // Sent: a row for the thread, by my latest in it; in the Trash, none.
    let sent = store.emails_after(Mailbox::Sent, None, 10).unwrap();
    assert_eq!((sent.len(), sent[0].id), (1, mine));
    assert_eq!(sent[0].subject, "Plans");
    assert_eq!(store.count(Mailbox::Sent).unwrap(), 1);
    move_thread(&store, plans, Mailbox::Trash);
    assert!(
        store
            .emails_after(Mailbox::Sent, None, 10)
            .unwrap()
            .is_empty()
    );
    assert_eq!(store.count(Mailbox::Sent).unwrap(), 0);
    assert_eq!(store.count(Mailbox::Trash).unwrap(), 1);
    assert_eq!(
        store.emails_after(Mailbox::Trash, None, 10).unwrap()[0].id,
        mine
    );
}

#[test]
fn search_has_a_row_for_each_thread_by_its_best_match() {
    let store = Store::open_in_memory().unwrap();
    let plans = store
        .insert_incoming(&incoming("a@x.com", "Plans", "the cabin", 0))
        .unwrap();
    let cabin = store
        .insert_incoming(&Incoming {
            thread: Some(thread_of(&store, plans)),
            ..incoming("a@x.com", "Cabin booked", "the cabin is ours", 5)
        })
        .unwrap();
    store
        .insert_incoming(&incoming("b@y.com", "Lunch", "near the cabin", 10))
        .unwrap();
    let results = store.search("cabin", 10).unwrap();
    // The thread once, by the message with it in the subject.
    assert_eq!(subjects(&results), ["Cabin booked", "Lunch"]);
    assert_eq!(results[0].id, cabin);
}

#[test]
fn new_mail_takes_its_thread_where_it_goes_but_from_get_back_to_and_spam() {
    use Mailbox::*;
    // Where the message goes on its own: the thread goes there.
    for thread in [
        None,
        Some(Archive),
        Some(Trash),
        Some(Inbox),
        Some(News),
        Some(Blocked),
    ] {
        for approved in [false, true] {
            let to = if thread == Some(Inbox) {
                None
            } else {
                Some(Inbox)
            };
            assert_eq!(file_new_mail(thread, Inbox, approved), to, "{thread:?}");
        }
    }
    assert_eq!(file_new_mail(Some(Inbox), News, true), Some(News));
    assert_eq!(file_new_mail(Some(Archive), Blocked, false), Some(Blocked));
    // Get back to keeps it, waiting there.
    for to in [Inbox, News, Blocked, Junk] {
        assert_eq!(file_new_mail(Some(Later), to, true), None, "{to:?}");
    }
    // Spam keeps it, but for an approved sender's.
    assert_eq!(file_new_mail(Some(Junk), Inbox, false), None);
    assert_eq!(file_new_mail(Some(Junk), Inbox, true), Some(Inbox));
    assert_eq!(file_new_mail(Some(Junk), Junk, true), None);

    let store = Store::open_in_memory().unwrap();
    let first = store
        .insert_incoming(&incoming("a@x.com", "Plans", "", 0))
        .unwrap();
    let thread = thread_of(&store, first);
    let answer = |minutes| {
        store
            .insert_incoming(&Incoming {
                thread: Some(thread),
                ..incoming("a@x.com", "Re: Plans", "", minutes)
            })
            .unwrap()
    };
    // Archived, an answer takes it to Sort through, the server told of the rest moving.
    move_thread(&store, first, Archive);
    answer(1);
    assert_eq!(place(&store, first), Inbox);
    assert_eq!(store.pending_changes(first).unwrap(), ["mailbox=inbox"]);
    // In Get back to or Read later, it stays as it is, the answer unread there.
    for waiting_in in [Later, ReadLater] {
        let kept = ThreadState::at(waiting_in);
        store.set_thread_state(thread, kept).unwrap();
        let waiting = answer(2);
        assert_eq!(store.thread_state(thread).unwrap(), Some(kept));
        assert!(!store.email(waiting).unwrap().unwrap().seen);
    }
    // In Spam, a new sender's answer leaves it there; once they're approved, it comes out.
    move_thread(&store, first, Junk);
    answer(3);
    assert_eq!(place(&store, first), Junk);
    store
        .set_sender_approved(id_of(&store, "a@x.com"), true)
        .unwrap();
    answer(4);
    assert_eq!(place(&store, first), Inbox);
    // In the Trash, it's back.
    move_thread(&store, first, Trash);
    answer(5);
    assert_eq!(place(&store, first), Inbox);
    assert_eq!(store.email(first).unwrap().unwrap().trashed_from, None);
}

#[test]
fn a_reply_does_not_release_blocked_mail_or_queue_a_spurious_move() {
    use Mailbox::*;
    for initial in [Blocked, Trash] {
        let store = Store::open_in_memory().unwrap();
        let first = store
            .insert_incoming(&incoming("a@x.co", "Plans", "", 0))
            .unwrap();
        let thread = thread_of(&store, first);
        let contact = id_of(&store, "a@x.co");
        store.set_sender_blocked(contact, true).unwrap();
        if initial == Trash {
            move_thread(&store, first, Trash);
        }
        let reply = store
            .insert_incoming(&Incoming {
                thread: Some(thread),
                ..incoming("b@x.co", "Re: Plans", "", 1)
            })
            .unwrap();
        assert_eq!(place(&store, first), initial);
        assert_eq!(thread_of(&store, reply), thread);
        assert_eq!(place(&store, reply), Inbox);
        assert!(store.pending_changes(reply).unwrap().is_empty());
        if initial == Trash {
            assert_eq!(store.pending_changes(first).unwrap(), ["mailbox=trash"]);
            continue;
        }
        assert_eq!(store.pending_changes(first).unwrap(), ["mailbox=blocked"]);
        move_thread(&store, reply, Archive);
        store.set_sender_blocked(contact, false).unwrap();
        assert_eq!(thread_of(&store, first), thread);
        assert_eq!(place(&store, first), Archive);
    }
}

#[test]
fn letting_one_sender_in_keeps_the_others_blocked() {
    let store = Store::open_in_memory().unwrap();
    let first = store
        .insert_incoming(&incoming("a@x.co", "Plans", "", 0))
        .unwrap();
    let thread = thread_of(&store, first);
    store
        .insert_incoming(&incoming("b@x.co", "Other", "", 0))
        .unwrap();
    let a = id_of(&store, "a@x.co");
    let b = id_of(&store, "b@x.co");
    store.set_sender_blocked(a, true).unwrap();
    store.set_sender_blocked(b, true).unwrap();
    let reply = store
        .insert_incoming(&Incoming {
            thread: Some(thread),
            ..incoming("b@x.co", "Re: Plans", "", 1)
        })
        .unwrap();
    store.set_sender_blocked(b, false).unwrap();
    assert_eq!(place(&store, reply), Mailbox::Inbox);
    assert_eq!(place(&store, first), Mailbox::Blocked);
    store.set_sender_blocked(a, false).unwrap();
    assert_eq!(thread_of(&store, first), thread_of(&store, reply));
}

#[test]
fn new_mail_bound_for_spam_or_blocked_is_held_out_of_someone_elses_thread() {
    use Mailbox::*;
    let store = Store::open_in_memory().unwrap();
    let plans = store
        .insert_incoming(&incoming("a@x.com", "Plans", "", 0))
        .unwrap();
    let thread = thread_of(&store, plans);
    let answer = |from: &str, mailbox, minutes| {
        store
            .insert_incoming(&Incoming {
                thread: Some(thread),
                mailbox,
                ..incoming(from, "Re: Plans", "", minutes)
            })
            .unwrap()
    };
    // Spam from someone else in it: held out of it, in Spam, the thread staying in the inbox.
    let spam = answer("b@x.co", Junk, 1);
    let held = store.email(spam).unwrap().unwrap();
    assert_ne!(held.thread_id, thread);
    assert_eq!((held.mailbox, held.held_out_of), (Junk, Some(thread)));
    assert_eq!(place(&store, plans), Inbox);
    assert_eq!(
        store.written_in(held.thread_id).unwrap(),
        Some((plans, "Plans".to_string()))
    );
    // More of theirs joins it there.
    let more = answer("b@x.co", Junk, 2);
    assert_eq!(thread_of(&store, more), held.thread_id);
    assert_eq!(store.count(Junk).unwrap(), 1);
    // A blocked sender's goes to Blocked, held out on a thread of its own.
    store
        .insert_incoming(&incoming("c@x.com", "Hello", "", 0))
        .unwrap();
    store
        .set_sender_blocked(id_of(&store, "c@x.com"), true)
        .unwrap();
    let blocked = answer("c@x.com", Inbox, 3);
    let held_blocked = store.email(blocked).unwrap().unwrap();
    assert_eq!(
        (held_blocked.mailbox, held_blocked.held_out_of),
        (Blocked, Some(thread))
    );
    assert_ne!(held_blocked.thread_id, held.thread_id);
    // The thread's own sender's spam takes it along, as any answer does.
    answer("a@x.com", Junk, 4);
    assert_eq!(place(&store, plans), Junk);
    // A thread of their own in Spam: theirs joins it, no matter who else is held out of it.
    let other = store
        .insert_incoming(&Incoming {
            thread: Some(held.thread_id),
            mailbox: Junk,
            ..incoming("b@x.co", "Re: Plans", "", 5)
        })
        .unwrap();
    assert_eq!(thread_of(&store, other), held.thread_id);
    // The thread they were written in deleted for good, they're held out of nothing.
    move_thread(&store, plans, Trash);
    store.destroy_trash(Purge::All).unwrap();
    assert_eq!(store.email(spam).unwrap().unwrap().held_out_of, None);
    assert_eq!(store.written_in(held.thread_id).unwrap(), None);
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
fn search_takes_or_brackets_and_phrases() {
    let store = Store::open_in_memory().unwrap();
    for (from, subject, body, minutes) in [
        ("a@x.com", "Invoice 12", "for the apple", 0),
        ("b@x.com", "Receipt", "an apple, paid", 5),
        ("c@x.com", "Invoice 13", "for the pear", 10),
        ("d@x.com", "Payment received", "thanks", 15),
        ("e@x.com", "Order", "we received the payment, thanks", 20),
    ] {
        store
            .insert_incoming(&incoming(from, subject, body, minutes))
            .unwrap();
    }
    let found = |typed: &str| {
        let mut found: Vec<String> = subjects(&store.search(typed, 10).unwrap())
            .into_iter()
            .map(str::to_string)
            .collect();
        found.sort();
        found
    };
    assert!(found("invoice receipt").is_empty(), "both");
    assert_eq!(
        found("invoice OR receipt"),
        ["Invoice 12", "Invoice 13", "Receipt"]
    );
    assert_eq!(
        found("receipt OR order OR payment"),
        ["Order", "Payment received", "Receipt"]
    );
    assert_eq!(
        found("apple (invoice OR receipt)"),
        ["Invoice 12", "Receipt"]
    );
    // The words one after the other: not the order's "received the payment".
    assert_eq!(
        found("\"payment received\" OR pear"),
        ["Invoice 13", "Payment received"]
    );
    assert_eq!(found("\"payment rec"), ["Payment received"], "still typed");
    // Lowercase, it's a word: none has invoice, receipt and a word starting with "or".
    assert!(found("invoice or receipt").is_empty());
    // As it's typed: an OR with nothing after it yet, a bracket not closed.
    assert_eq!(found("receipt OR"), ["Receipt"]);
    assert_eq!(found("apple (invoice OR"), ["Invoice 12"]);
    assert!(found("OR").is_empty());
    // FTS5's own syntax is only words here.
    assert_eq!(found("subject:order"), Vec::<String>::new());
    assert_eq!(found("NOT pear"), Vec::<String>::new());
}

#[test]
fn a_draft_deleted_for_good_goes_with_its_thread_and_comes_back_as_it_was() {
    let store = Store::open_in_memory().unwrap();
    let draft = Draft {
        to: "Jana <jana@example.com>".into(),
        cc: "Peter <peter@example.com>".into(),
        bcc: "Eva <eva@example.com>".into(),
        subject: "Ahoj".into(),
        body: "Ako sa máš?".into(),
        rich: Some("{}".into()),
        language: Language::Slovak,
        in_reply_to: None,
    };
    let id = store.save_draft(None, &draft, at(1)).unwrap();
    let before = store.email(id).unwrap().unwrap();
    // Not on the server yet: nothing to tell it.
    let gone = store.delete_draft(id).unwrap().unwrap();
    assert_eq!(gone.email, before);
    assert_eq!(store.email(id).unwrap(), None);
    assert_eq!(store.thread_state(before.thread_id).unwrap(), None);
    assert!(store.pending_changes(id).unwrap().is_empty());
    assert_eq!(store.count(Mailbox::Trash).unwrap(), 0);
    assert_eq!(store.delete_draft(id).unwrap(), None, "gone already");
    // Back as it was: its id, its thread, in Drafts.
    store.restore_draft(&gone).unwrap();
    assert_eq!(store.email(id).unwrap().unwrap(), before);
    assert!(store.in_drafts(id).unwrap());
    assert_eq!(store.pending_changes(id).unwrap(), ["draft"]);
    store
        .connection
        .execute("DELETE FROM pending_changes WHERE email_id = ?1", [id])
        .unwrap();
    // On the server: it's told to destroy it; put back before it's told, the change is
    // withdrawn and the draft is the server's still, a new revision replacing its copy (which
    // another app may have deleted meanwhile).
    store
        .connection
        .execute("UPDATE emails SET jmap_id = 'M7' WHERE id = ?1", [id])
        .unwrap();
    let gone = store.delete_draft(id).unwrap().unwrap();
    assert_eq!(store.pending_changes(id).unwrap(), ["destroy=M7"]);
    store.restore_draft(&gone).unwrap();
    assert_eq!(store.pending_changes(id).unwrap(), ["draft"]);
    let jmap_id = |store: &Store| -> Option<String> {
        store
            .connection
            .query_row("SELECT jmap_id FROM emails WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .unwrap()
    };
    assert_eq!(jmap_id(&store).as_deref(), Some("M7"));
    // Told already (the sync took the change): a new draft to the server.
    let gone = store.delete_draft(id).unwrap().unwrap();
    store
        .connection
        .execute("DELETE FROM pending_changes WHERE email_id = ?1", [id])
        .unwrap();
    store.restore_draft(&gone).unwrap();
    assert_eq!(jmap_id(&store), None);
    assert_eq!(store.pending_changes(id).unwrap(), ["draft"]);
    // Not from the Trash (one there from before: the Trash deletes it).
    store
        .set_thread_state(before.thread_id, ThreadState::at(Mailbox::Trash))
        .unwrap();
    assert_eq!(store.delete_draft(id).unwrap(), None);
    assert!(store.email(id).unwrap().is_some());
}

#[test]
fn a_drafts_files_are_copied_here_removed_kept_through_a_discard_and_sent() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("mail.sqlite")).unwrap();
    let draft = Draft {
        to: "Jana <jana@example.com>".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Plán".into(),
        body: "Posielam.".into(),
        rich: None,
        language: Language::Slovak,
        in_reply_to: None,
    };
    let id = store.save_draft(None, &draft, at(1)).unwrap();
    store
        .connection
        .execute("DELETE FROM pending_changes", [])
        .unwrap();
    // A file attached is copied at once, beside the database: the draft doesn't depend on it.
    let source = dir.path().join("floor-plan.pdf");
    std::fs::write(&source, b"%PDF plan").unwrap();
    let plan = store.attach_file(id, &source).unwrap();
    std::fs::remove_file(&source).unwrap();
    let copy = plan.path.clone().unwrap();
    assert!(copy.starts_with(store.attachments_dir()));
    assert_eq!(std::fs::read(&copy).unwrap(), b"%PDF plan");
    assert_eq!(
        (plan.name.as_str(), plan.mime_type.as_str(), plan.size),
        ("floor-plan.pdf", "application/pdf", 9)
    );
    assert_eq!(plan.blob_id, None, "to upload");
    assert_eq!(store.pending_changes(id).unwrap(), ["draft"]);
    // A picture pasted, as data.
    let image = store
        .attach_data(id, "Image.png", "image/png", b"png")
        .unwrap();
    // A folder is refused.
    let error = store.attach_file(id, dir.path()).unwrap_err();
    assert_eq!(error.to_string(), "A folder can't be attached");
    // A forward's: the same blob, no file of its own.
    let original = Attachment {
        id: 0,
        email_id: EmailId(0),
        name: "faktura.pdf".into(),
        mime_type: "application/pdf".into(),
        size: 84_000,
        blob_id: Some("B9".into()),
        path: None,
        content_id: None,
    };
    let carried = store.carry_attachments(id, &[original]).unwrap();
    assert_eq!(carried[0].blob_id.as_deref(), Some("B9"));
    assert_eq!(carried[0].path, None);
    let names = |store: &Store| -> Vec<String> {
        let rows = store.attachments(id).unwrap();
        rows.into_iter().map(|row| row.name).collect()
    };
    assert_eq!(
        names(&store),
        ["floor-plan.pdf", "Image.png", "faktura.pdf"]
    );
    // Removed: the row and its copy.
    store.remove_attachment(id, image.id).unwrap();
    assert!(!image.path.unwrap().exists());
    assert_eq!(names(&store), ["floor-plan.pdf", "faktura.pdf"]);

    // Discarded, the rows and the copies are kept for ⌘Z, which brings them back.
    let gone = store.delete_draft(id).unwrap().unwrap();
    assert!(store.attachments(id).unwrap().is_empty());
    assert!(copy.exists());
    store.restore_draft(&gone).unwrap();
    assert_eq!(names(&store), ["floor-plan.pdf", "faktura.pdf"]);
    // Gone for good (the app quit with its undo), the copy's cleared as the app starts.
    let gone = store.delete_draft(id).unwrap().unwrap();
    assert_eq!(store.sweep_attachments().unwrap(), 1);
    assert!(!copy.exists());
    store.restore_draft(&gone).unwrap();
    // Nothing named is ever cleared.
    let again = store
        .attach_file(id, &dir.path().join("mail.sqlite"))
        .unwrap();
    assert_eq!(store.sweep_attachments().unwrap(), 0);
    assert!(again.path.unwrap().exists());

    // Uploaded: its blob kept, unless the file was replaced meanwhile.
    assert!(
        !store
            .set_uploaded(again.id, Path::new("/elsewhere"), "B1")
            .unwrap()
    );
    let path = store.attachment(again.id).unwrap().unwrap().path.unwrap();
    assert!(store.set_uploaded(again.id, &path, "B1").unwrap());
    store.forget_blob(again.id).unwrap();
    assert_eq!(store.attachment(again.id).unwrap().unwrap().blob_id, None);

    // Sent, they're the sent message's; no longer a draft, nothing more is attached.
    store.send_draft(id, "Ja", at(5)).unwrap();
    assert_eq!(store.attachments(id).unwrap().len(), 3);
    let error = store
        .attach_data(id, "late.txt", "text/plain", b"x")
        .unwrap_err();
    assert_eq!(error.to_string(), "it isn't in Drafts any more");
}

#[test]
fn a_draft_no_longer_there_is_kept_as_a_new_one_with_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("mail.sqlite")).unwrap();
    let written = |body: &str| Draft {
        to: "Jana <jana@example.com>".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Plán".into(),
        body: body.into(),
        rich: None,
        language: Language::Slovak,
        in_reply_to: None,
    };
    let names = |id: EmailId| -> Vec<String> {
        let files = store.attachments(id).unwrap();
        files.into_iter().map(|file| file.name).collect()
    };
    let save = |id: Option<EmailId>, body: &str, files: &[Attachment]| {
        store
            .save_draft_with_files(id, &written(body), files, at(1))
            .unwrap()
    };

    // Sent from another window: it stays as it was sent, and what's written since is a new draft,
    // its files too, the one still to upload copied again.
    let (sent, none) = save(None, "Posielam.", &[]);
    assert_eq!(none, Some(Vec::new()));
    let mut plan = store
        .attach_data(sent, "plan.pdf", "application/pdf", b"%PDF plan")
        .unwrap();
    let uploaded = store
        .attach_data(sent, "photo.png", "image/png", b"png")
        .unwrap();
    let path = uploaded.path.clone().unwrap();
    assert!(store.set_uploaded(uploaded.id, &path, "B1").unwrap());
    // Saved again while it's there, the files are its own already.
    assert_eq!(save(Some(sent), "Posielam plán.", &[]), (sent, None));
    let files = store.attachments(sent).unwrap();
    store.send_draft(sent, "", at(2)).unwrap();
    let (new, carried) = save(Some(sent), "Posielam ho znova.", &files);
    assert_ne!(new, sent);
    assert_eq!(store.email(sent).unwrap().unwrap().role, Role::Sent);
    assert_eq!(store.email(sent).unwrap().unwrap().body, "Posielam plán.");
    assert_eq!(
        store.email(new).unwrap().unwrap().body,
        "Posielam ho znova."
    );
    assert_eq!(names(new), ["plan.pdf", "photo.png"]);
    assert_eq!(names(sent), ["plan.pdf", "photo.png"]);
    let carried = carried.unwrap();
    let copy = carried[0].path.clone().unwrap();
    assert_ne!(Some(&copy), plan.path.as_ref());
    assert_eq!(std::fs::read(copy).unwrap(), b"%PDF plan");
    assert_eq!(carried[1].blob_id.as_deref(), Some("B1"));

    // In the Trash: the same.
    let thread = store.email(new).unwrap().unwrap().thread_id;
    store
        .set_thread_state(thread, ThreadState::at(Mailbox::Trash))
        .unwrap();
    let again = store.save_draft(Some(new), &written("Ešte raz."), at(3));
    assert_ne!(again.unwrap(), new);
    assert!(!store.in_drafts(new).unwrap());

    // Deleted on the server, its files' copies with it: a file that's nowhere is left out.
    let (id, _) = save(None, "Posielam.", &[]);
    let jmap_id: JmapEmailId = "M9".parse().unwrap();
    store
        .connection
        .execute_batch("UPDATE emails SET jmap_id = 'M9' WHERE id = (SELECT max(id) FROM emails)")
        .unwrap();
    store
        .connection
        .execute("DELETE FROM pending_changes", [])
        .unwrap();
    assert!(store.server_destroyed(&jmap_id).unwrap());
    plan.path = Some(dir.path().join("gone.pdf"));
    let (new, carried) = save(Some(id), "Posielam ho.", &[plan, files[1].clone()]);
    assert!(store.in_drafts(new).unwrap());
    assert_eq!(carried.unwrap().len(), 1);
    assert_eq!(names(new), ["photo.png"]);
}

#[test]
fn a_draft_is_saved_with_its_files_or_not_at_all() {
    let store = Store::open_in_memory().unwrap();
    let draft = Draft {
        to: String::new(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Fwd: Faktúra".into(),
        body: String::new(),
        rich: None,
        language: Language::Slovak,
        in_reply_to: None,
    };
    let file = Attachment {
        id: 0,
        email_id: EmailId(0),
        name: "faktura.pdf".into(),
        mime_type: "application/pdf".into(),
        size: 84_000,
        blob_id: Some("B9".into()),
        path: None,
        content_id: None,
    };
    store
        .connection
        .execute_batch(
            "CREATE TRIGGER reject BEFORE INSERT ON attachments
             BEGIN SELECT RAISE(ABORT, 'test write failure'); END;",
        )
        .unwrap();
    let files = [file];
    assert!(
        store
            .save_draft_with_files(None, &draft, &files, at(1))
            .is_err()
    );
    let count = |store: &Store| -> i64 {
        let count = "SELECT count(*) FROM emails WHERE role = 'draft'";
        store
            .connection
            .query_row(count, [], |row| row.get(0))
            .unwrap()
    };
    assert_eq!(count(&store), 0);
    store
        .connection
        .execute_batch("DROP TRIGGER reject")
        .unwrap();
    store
        .save_draft_with_files(None, &draft, &files, at(1))
        .unwrap();
    assert_eq!(count(&store), 1);
}

#[test]
fn a_files_type_goes_by_its_name() {
    assert_eq!(super::attaching::mime_type_of("IMG_1234.JPG"), "image/jpeg");
    assert_eq!(
        super::attaching::mime_type_of("zmluva.pdf"),
        "application/pdf"
    );
    assert_eq!(
        super::attaching::mime_type_of("README"),
        "application/octet-stream"
    );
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
        bcc: String::new(),
        subject: "Ahoj".into(),
        body: "Ako sa máš?".into(),
        rich: None,
        language: Language::Slovak,
        in_reply_to: None,
    };
    let id = store.save_draft(None, &draft, at(0)).unwrap();
    draft.body = "Ako sa máš?\n".into();
    assert_eq!(store.save_draft(Some(id), &draft, at(1)).unwrap(), id);
    // A thread of its own, in no drawer.
    assert_ne!(
        thread_of(&store, id),
        thread_of(&store, store.save_draft(None, &draft, at(1)).unwrap())
    );
    // Moved to the Trash from another window, it isn't saved over: what's written is a new draft.
    let trashed = store.save_draft(None, &draft, at(2)).unwrap();
    let thread = thread_of(&store, trashed);
    assert_eq!(store.thread_state(thread).unwrap().unwrap().mailbox, None);
    move_thread(&store, trashed, Mailbox::Trash);
    assert!(!store.in_drafts(trashed).unwrap());
    let kept = store.save_draft(Some(trashed), &draft, at(3)).unwrap();
    assert_ne!(kept, trashed);
    assert!(store.in_drafts(kept).unwrap());
    store.delete_draft(kept).unwrap();
    store.delete_draft(trashed).unwrap();
    assert!(
        store.email(trashed).unwrap().is_some(),
        "not from the Trash"
    );
    // Put back and emptied, it's deleted with what was noted for the server about it, and
    // its thread with it.
    store
        .set_thread_state(thread, ThreadState::default())
        .unwrap();
    assert!(store.in_drafts(trashed).unwrap());
    store.delete_draft(trashed).unwrap();
    assert!(store.thread_state(thread).unwrap().is_none());
    assert!(store.email(trashed).unwrap().is_none());
    assert!(store.pending_changes(trashed).unwrap().is_empty());
    assert_eq!(store.count(Mailbox::Drafts).unwrap(), 2);
    // Drafts don't turn up in searches.
    assert!(store.search("ahoj", 10).unwrap().is_empty());

    assert_eq!(store.language_rule_for("jana@example.com").unwrap(), None);
    store.send_draft(id, "S pozdravom\nJa", at(2)).unwrap();
    let sent = store.email(id).unwrap().unwrap();
    assert_eq!((sent.role, sent.mailbox), (Role::Sent, Mailbox::Sent));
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
fn the_trash_remembers_where_a_thread_was() {
    let store = Store::open_in_memory().unwrap();
    let id = store
        .insert_incoming(&incoming("a@x.com", "Hi", "", 0))
        .unwrap();
    move_thread(&store, id, Mailbox::Later);
    move_thread(&store, id, Mailbox::Trash);
    let email = store.email(id).unwrap().unwrap();
    assert_eq!(email.trashed_from, Some(Mailbox::Later));
    assert!(!email.is_outgoing());
    assert_eq!(store.pending_changes(id).unwrap(), ["mailbox=trash"]);

    let draft = Draft {
        to: "b@y.com".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Draft".into(),
        body: String::new(),
        rich: None,
        language: Language::EnglishUs,
        in_reply_to: None,
    };
    let draft = store.save_draft(None, &draft, at(1)).unwrap();
    move_thread(&store, draft, Mailbox::Trash);
    let trash = store.emails(Mailbox::Trash, 10).unwrap();
    assert_eq!(subjects(&trash), ["Draft", "Hi"]);
    // A draft's thread was in no drawer: it goes back to Drafts.
    assert_eq!(trash[0].trashed_from, None);
    assert!(trash[0].is_outgoing());
    assert_eq!(trash[0].role, Role::Draft);
    assert_eq!(
        store.pending_changes(draft).unwrap(),
        ["draft", "mailbox=trash"]
    );
}

#[test]
fn a_reply_goes_into_the_thread_of_what_it_answers_once_its_sent() {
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
            bcc: String::new(),
            subject: "Re: Plans".into(),
            body: "Yes".into(),
            rich: None,
            language: Language::EnglishUs,
            in_reply_to: Some(to),
        };
        store.save_draft(None, &draft, at(minutes)).unwrap()
    };
    let draft = reply(first, 2);
    // A draft is a thread of its own until it's sent.
    assert_eq!(store.thread(first).unwrap().len(), 1);
    assert_eq!(store.thread(draft).unwrap().len(), 1);
    let own = thread_of(&store, draft);
    store.send_draft(draft, "", at(3)).unwrap();
    assert!(
        store.thread_state(own).unwrap().is_none(),
        "its own is gone"
    );
    let answer = store
        .insert_incoming(&Incoming {
            thread: Some(thread_of(&store, first)),
            ..incoming("a@x.com", "Re: Plans", "Great", 4)
        })
        .unwrap();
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
    // In the Trash, all of it; a reply sent into it brings it back where it was.
    move_thread(&store, first, Mailbox::Trash);
    assert_eq!(ids(first).len(), 4);
    let last = reply(again, 7);
    store.send_draft(last, "", at(8)).unwrap();
    assert_eq!(place(&store, first), Mailbox::Inbox);
    assert_eq!(place(&store, last), Mailbox::Sent);
    assert_eq!(ids(first).len(), 5);
}

#[test]
fn the_newest_message_of_a_thread_is_when_it_was_last_written_in() {
    let store = Store::open_in_memory().unwrap();
    let first = store
        .insert_incoming(&incoming("a@x.com", "Plans", "", 0))
        .unwrap();
    let thread = thread_of(&store, first);
    let latest_at = || -> String {
        store
            .connection
            .query_row(
                "SELECT latest_at FROM threads WHERE id = ?1",
                [thread],
                |row| row.get(0),
            )
            .unwrap()
    };
    assert_eq!(latest_at(), timestamp(at(0)));
    let answer = store
        .insert_incoming(&Incoming {
            thread: Some(thread),
            ..incoming("a@x.com", "Re: Plans", "", 5)
        })
        .unwrap();
    assert_eq!(latest_at(), timestamp(at(5)));
    // Gone, the one before is the newest again.
    move_thread(&store, answer, Mailbox::Trash);
    store
        .connection
        .execute("DELETE FROM emails WHERE id = ?1", [answer])
        .unwrap();
    assert_eq!(latest_at(), timestamp(at(0)));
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
    // A draft is a thread of its own until it's sent (version 10).
    assert_eq!(ids(4), [4]);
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
    move_thread(&store, id, Mailbox::Trash);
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
    move_thread(&store, EmailId(1), Mailbox::Later);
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
            .query_row(
                "SELECT t.trashed_at FROM emails e JOIN threads t ON t.id = e.thread_id
                 WHERE e.id = ?1",
                [id],
                |row| row.get(0),
            )
            .unwrap()
    };
    let at = parse_timestamp(&trashed_at(1).unwrap()).unwrap();
    assert!((Utc::now() - at).num_seconds().abs() < 60, "{at}");
    assert_eq!(trashed_at(2), None);
    // Not 30 days yet: nothing goes.
    let cutoff = Utc::now() - chrono::Duration::days(TRASH_DAYS);
    assert!(
        store
            .destroy_trash(Purge::Before(cutoff))
            .unwrap()
            .is_empty()
    );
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
    for id in &ids {
        move_thread(&store, *id, Mailbox::Trash);
    }
    // Put back: no time in the Trash any more.
    move_thread(&store, restored, Mailbox::Inbox);
    let trashed_at = |id: EmailId| -> Option<String> {
        store
            .connection
            .query_row(
                "SELECT trashed_at FROM threads WHERE id = ?1",
                [thread_of(&store, id)],
                |row| row.get(0),
            )
            .unwrap()
    };
    assert!(trashed_at(recent).is_some());
    assert_eq!(trashed_at(restored), None);
    // Marked read, or moved to the Trash again, in the Trash: still the time it went there.
    let before = trashed_at(recent);
    store.set_seen(recent, false).unwrap();
    assert!(
        store
            .set_thread_state(thread_of(&store, recent), ThreadState::at(Mailbox::Trash))
            .unwrap()
            .is_empty()
    );
    assert_eq!(trashed_at(recent), before);
    let long_ago = timestamp(Utc::now() - chrono::Duration::days(TRASH_DAYS + 1));
    store
        .connection
        .execute(
            "UPDATE threads SET trashed_at = ?2 WHERE id = ?1",
            params![thread_of(&store, old), long_ago],
        )
        .unwrap();
    let old_thread = thread_of(&store, old);
    let cutoff = Utc::now() - chrono::Duration::days(TRASH_DAYS);
    assert_eq!(store.destroy_trash(Purge::Before(cutoff)).unwrap(), [old]);
    assert!(store.email(old).unwrap().is_none());
    assert!(
        store.thread_state(old_thread).unwrap().is_none(),
        "its thread with it"
    );
    // The server's told to destroy it, and nothing else about it.
    assert_eq!(store.pending_changes(old).unwrap(), ["destroy=M1"]);
    assert_eq!(store.count(Mailbox::Trash).unwrap(), 1);
    // Emptying it takes the rest; one never on the server leaves nothing to tell it.
    assert_eq!(store.destroy_trash(Purge::All).unwrap(), [recent]);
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
        bcc: String::new(),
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
        bcc: String::new(),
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
fn a_database_opened_to_read_is_left_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    let store = Store::open(&path).unwrap();
    store.set_setting("theme", "dark").unwrap();

    // While Waterway has it open, what's still in the log too.
    let reading = Store::open_read_only(&path).unwrap();
    assert_eq!(reading.setting("theme").unwrap().as_deref(), Some("dark"));
    assert!(reading.set_setting("theme", "light").is_err());
    drop((reading, store));

    // One of another version isn't opened, nor brought up to date.
    let latest = latest_version();
    for (version, said) in [
        (latest - 1, "earlier Waterway"),
        (latest + 1, "newer Waterway"),
    ] {
        let connection = connect(&path).unwrap();
        connection
            .pragma_update(None, "user_version", version)
            .unwrap();
        let error = Store::open_read_only(&path).err().unwrap();
        assert!(error.to_string().contains(said), "{error}");
        let still: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(still, version);
    }
    let none = dir.path().join("none.sqlite");
    assert!(Store::open_read_only(&none).is_err());
    assert!(!none.exists(), "not made");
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
    let refused = store.connection.execute(
        "UPDATE threads SET mailbox = 'folder' WHERE id = ?1",
        [thread_of(&store, new)],
    );
    assert!(refused.is_err());
    // Deleted, the newest's id isn't given to the next.
    move_thread(&store, new, Mailbox::Trash);
    assert_eq!(store.destroy_trash(Purge::All).unwrap(), [new]);
    let next = store
        .insert_incoming(&incoming("a@x.com", "Next", "", 1))
        .unwrap();
    assert!(next > new);
}

#[test]
fn news_s_drawers_list_count_and_take_new_mail_as_the_inbox_s_do() {
    let store = Store::open_in_memory().unwrap();
    let id = store
        .insert_incoming(&Incoming {
            mailbox: Mailbox::News,
            ..incoming("weekly@news.example", "Issue 1", "News.", 0)
        })
        .unwrap();
    let thread = thread_of(&store, id);
    let sender = id_of(&store, "weekly@news.example");
    store.set_sender_news(sender, true).unwrap();
    for mailbox in [Mailbox::ReadLater, Mailbox::NewsArchive] {
        store
            .set_thread_state(thread, ThreadState::at(mailbox))
            .unwrap();
        assert_eq!(subjects(&store.emails(mailbox, 10).unwrap()), ["Issue 1"]);
        assert_eq!(store.count(mailbox).unwrap(), 1);
        assert_eq!(store.count(Mailbox::News).unwrap(), 0);
    }
    // Archived, the next issue in its thread takes it to the latest news; in Read later, it
    // stays there.
    let next = |minutes| {
        store
            .insert_incoming(&Incoming {
                thread: Some(thread),
                ..incoming("weekly@news.example", "Issue 1, again", "", minutes)
            })
            .unwrap()
    };
    next(1);
    assert_eq!(place(&store, id), Mailbox::News);
    store
        .set_thread_state(thread, ThreadState::at(Mailbox::ReadLater))
        .unwrap();
    next(2);
    assert_eq!(place(&store, id), Mailbox::ReadLater);
    assert_eq!(store.pending_changes(id).unwrap(), ["mailbox=read_later"]);
}

#[test]
fn a_version_17_database_has_news_kept_in_get_back_to_in_read_later() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 17;
             INSERT INTO threads (id, mailbox, also_in) VALUES (1, 'later', 'news'),
                                                              (2, 'later', NULL),
                                                              (3, 'news', NULL);
             INSERT INTO emails (id, thread_id, role, subject, received_at)
             VALUES (1, 1, 'received', 'Issue 1', '2026-01-01T09:00:00Z'),
                    (2, 1, 'sent', 'Re: Issue 1', '2026-01-01T10:00:00Z'),
                    (3, 2, 'received', 'Later', '2026-01-01T11:00:00Z'),
                    (4, 3, 'received', 'Issue 2', '2026-01-01T12:00:00Z');
             INSERT INTO pending_changes (email_id, change, created_at)
             VALUES (1, 'mailbox=later', '2026-01-02T09:00:00Z'),
                    (1, 'also=news', '2026-01-02T09:00:00Z'),
                    (3, 'mailbox=later', '2026-01-02T09:00:00Z'),
                    (3, 'also=none', '2026-01-02T09:00:00Z');",
            MIGRATIONS[..16].join(" ")
        ))
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    // News kept in Get back to is in Read later, there alone; the rest stays where it was.
    assert_eq!(
        store.thread_state(ThreadId(1)).unwrap(),
        Some(ThreadState::at(Mailbox::ReadLater))
    );
    assert_eq!(
        store.thread_state(ThreadId(2)).unwrap(),
        Some(ThreadState::at(Mailbox::Later))
    );
    assert_eq!(place(&store, EmailId(4)), Mailbox::News);
    assert_eq!(place(&store, EmailId(2)), Mailbox::Sent);
    // The server's told where what came in went; what was noted of News too goes.
    assert_eq!(
        store.pending_changes(EmailId(1)).unwrap(),
        ["mailbox=later", "mailbox=read_later"]
    );
    assert!(store.pending_changes(EmailId(2)).unwrap().is_empty());
    assert_eq!(
        store.pending_changes(EmailId(3)).unwrap(),
        ["mailbox=later"]
    );
    let also: i64 = store
        .connection
        .query_row(
            "SELECT count(*) FROM threads WHERE also_in IS NOT NULL",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(also, 0);
}

#[test]
fn a_version_18_database_remembers_where_a_thread_in_spam_was_from_now_on() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 18;
             INSERT INTO threads (id, mailbox) VALUES (1, 'junk'), (2, 'archive');
             INSERT INTO emails (id, thread_id, role, subject, received_at)
             VALUES (1, 1, 'received', 'Prize', '2026-01-01T09:00:00Z'),
                    (2, 2, 'received', 'Contract', '2026-01-01T10:00:00Z');",
            MIGRATIONS[..17].join(" ")
        ))
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    // What's in Spam already came in as spam, as far as anyone knows: where new mail goes.
    assert_eq!(
        store.thread_state(ThreadId(1)).unwrap(),
        Some(ThreadState::at(Mailbox::Junk))
    );
    // Moved there now, it remembers where it was; out of it again, it forgets.
    let spam = ThreadState {
        spam_from: Some(Mailbox::Archive),
        ..ThreadState::at(Mailbox::Junk)
    };
    store.set_thread_state(ThreadId(2), spam).unwrap();
    assert_eq!(store.thread_state(ThreadId(2)).unwrap(), Some(spam));
    let spam_from = |store: &Store| -> Option<Mailbox> {
        store
            .connection
            .query_row("SELECT spam_from FROM threads WHERE id = 2", [], |row| {
                row.get(0)
            })
            .unwrap()
    };
    assert_eq!(spam_from(&store), Some(Mailbox::Archive));
    store
        .set_thread_state(ThreadId(2), ThreadState::at(Mailbox::Inbox))
        .unwrap();
    assert_eq!(spam_from(&store), None);
    // Only in Spam: anywhere else it isn't kept.
    let elsewhere = ThreadState {
        spam_from: Some(Mailbox::Archive),
        ..ThreadState::at(Mailbox::Later)
    };
    store.set_thread_state(ThreadId(2), elsewhere).unwrap();
    assert_eq!(spam_from(&store), None);
    // A mailbox there isn't is refused.
    let refused = store
        .connection
        .execute("UPDATE threads SET spam_from = 'folder' WHERE id = 1", []);
    assert!(refused.is_err());
}

#[test]
fn a_version_19_database_has_new_senders_with_mail_in_spam_as_spammers() {
    let connection = Connection::open_in_memory().unwrap();
    // A new sender with mail in Spam, one with mail elsewhere, an approved one and a blocked one
    // with mail in Spam.
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 19;
             INSERT INTO contacts (id, name, approved, blocked)
             VALUES (1, 'Prize', 0, 0), (2, 'Hello', 0, 0), (3, 'Forge', 1, 0), (4, 'Ads', 0, 1);
             INSERT INTO contact_addresses (id, address, contact_id)
             VALUES (1, 'prize@example.com', 1), (2, 'hello@example.com', 2),
                    (3, 'forge@example.com', 3), (4, 'ads@example.com', 4);
             INSERT INTO threads (id, mailbox)
             VALUES (1, 'junk'), (2, 'inbox'), (3, 'junk'), (4, 'junk');
             INSERT INTO emails (id, thread_id, role, subject, received_at, from_address_id)
             VALUES (1, 1, 'received', 'Prize', '2026-01-01T09:00:00Z', 1),
                    (2, 2, 'received', 'Hello', '2026-01-01T10:00:00Z', 2),
                    (3, 3, 'received', 'Build', '2026-01-01T11:00:00Z', 3),
                    (4, 4, 'received', 'Sale', '2026-01-01T12:00:00Z', 4);",
            MIGRATIONS[..18].join(" ")
        ))
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    let status = |id| store.contact(ContactId(id)).unwrap().unwrap().status();
    assert_eq!(status(1), ContactStatus::Spammer);
    assert_eq!(status(2), ContactStatus::New);
    assert_eq!(status(3), ContactStatus::Known);
    assert_eq!(status(4), ContactStatus::Blocked);
    assert_eq!(store.contacts_in(ContactStatus::New).unwrap(), 1);
    assert_eq!(store.contacts_in(ContactStatus::Spammer).unwrap(), 1);
    // Blocked, they're no spammer; let in again, a new sender.
    store.set_sender_blocked(ContactId(1), true).unwrap();
    assert!(!store.contact(ContactId(1)).unwrap().unwrap().spam);
    store.set_sender_blocked(ContactId(1), false).unwrap();
    assert_eq!(status(1), ContactStatus::New);
}

#[test]
fn a_version_20_database_has_me_as_a_contact_from_its_identity() {
    // The identity in the settings; mail came from it once (a contact, a new sender, the
    // address another's secondary), and from someone else.
    let open = |identity: &str| {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(&format!(
                "{SCHEMA} {} PRAGMA user_version = 20;
                 {identity}
                 INSERT INTO contacts (id, name, approved, spam)
                 VALUES (1, 'Old me', 0, 1), (2, 'Jana', 1, 0);
                 INSERT INTO contact_addresses (id, address, contact_id, position)
                 VALUES (1, 'me@old.example', 1, 0), (2, 'robo@example.sk', 1, 1),
                        (3, 'jana@example.sk', 2, 0);
                 INSERT INTO threads (id, mailbox) VALUES (1, 'inbox');
                 INSERT INTO emails (id, thread_id, role, subject, received_at, from_address_id)
                 VALUES (1, 1, 'received', 'Note to self', '2026-01-01T09:00:00Z', 2);",
                MIGRATIONS[..19].join(" ")
            ))
            .unwrap();
        Store::with_connection(connection, None).unwrap()
    };
    // Mine, an address mail came from: that contact is me, known, the address my first.
    let store = open(
        "INSERT INTO settings (key, value)
         VALUES ('identity_name', 'Robo'), ('identity_email', 'Robo@Example.sk');",
    );
    let me = store.me().unwrap().unwrap();
    assert_eq!(me.id, ContactId(1));
    assert_eq!(me.name, "Robo");
    assert_eq!(me.addresses, ["robo@example.sk", "me@old.example"]);
    assert!(me.me && me.approved && !me.spam && !me.blocked && !me.news);
    assert_eq!(me.status(), ContactStatus::Known);
    assert_eq!(store.identity().unwrap().header(), "Robo <robo@example.sk>");
    assert_eq!(store.setting("identity_email").unwrap(), None);
    assert_eq!(store.my_addresses().unwrap(), me.addresses);
    // First in Approved, but not counted there.
    assert_eq!(store.contacts().unwrap()[0].id, me.id);
    assert_eq!(store.contacts_in(ContactStatus::Known).unwrap(), 1);
    assert_eq!(store.contacts_in(ContactStatus::Spammer).unwrap(), 0);
    assert!(store.contact_face(me.id).unwrap().is_some());
    // No identity: Me <me@example.com>, a contact of its own.
    let store = open("");
    let me = store.me().unwrap().unwrap();
    assert_eq!(
        (me.name.as_str(), me.first_address()),
        ("Me", "me@example.com")
    );
    assert_eq!(store.contacts().unwrap().len(), 3);
    assert!(!store.contact(ContactId(1)).unwrap().unwrap().me);
    // Only one is me.
    let twice = store
        .connection
        .execute("UPDATE contacts SET me = 1 WHERE id = 2", []);
    assert!(twice.is_err());
}

#[test]
fn i_am_never_blocked_moved_out_of_approved_or_put_in_the_news_and_merging_makes_them_mine() {
    let store = sample_store();
    let me = store.me().unwrap().unwrap();
    for to in [
        ContactStatus::New,
        ContactStatus::Blocked,
        ContactStatus::Spammer,
    ] {
        let moved = store.in_transaction(|store| crate::mail::move_contact(store, me.id, to));
        assert!(moved.unwrap().is_none(), "{to:?}");
    }
    assert_eq!(store.contact(me.id).unwrap().unwrap(), me);
    // Merged with someone else, I'm who's left, whoever was first: their addresses are mine.
    let jana = id_of(&store, "jana.novakova@zoznam.sk");
    let into = store.merge_contacts(&[jana, me.id]).unwrap();
    assert_eq!(into, me.id);
    let merged = store.me().unwrap().unwrap();
    assert_eq!(merged.name, "Me");
    assert_eq!(merged.addresses[0], "me@example.com");
    assert!(
        merged
            .addresses
            .contains(&"jana.novakova@zoznam.sk".to_string())
    );
    assert!(store.contact(jana).unwrap().is_none());
    assert_eq!(store.identity().unwrap().header(), "Me <me@example.com>");
    // A mail file's identity: my name and first address, the old one gone (no mail from it).
    store
        .set_identity(&Address::new("Robo", "Robo@Example.sk"))
        .unwrap();
    let me = store.me().unwrap().unwrap();
    assert_eq!(me.name, "Robo");
    assert_eq!(me.first_address(), "robo@example.sk");
    assert!(!me.addresses.contains(&"me@example.com".to_string()));
    assert!(store.contact_of("me@example.com").unwrap().is_none());
    // One of mine already comes first, and the rest stay.
    let mine = ["work@example.sk", "robo@example.sk", "me@example.com"];
    store
        .save_contact(&ContactEdit {
            id: Some(me.id),
            name: "Robo".into(),
            addresses: mine.iter().map(ToString::to_string).collect(),
            ..ContactEdit::default()
        })
        .unwrap();
    store
        .set_identity(&Address::new("Me", "me@example.com"))
        .unwrap();
    assert_eq!(
        store.my_addresses().unwrap(),
        ["me@example.com", "work@example.sk", "robo@example.sk"]
    );
}

#[test]
fn a_language_picked_for_a_contact_is_where_mail_to_each_of_their_addresses_starts() {
    let store = Store::open_in_memory().unwrap();
    store.set_language_rule(".sk", Language::Slovak).unwrap();
    store
        .set_language_rule("jana@gmail.com", Language::Slovak)
        .unwrap();
    let id = store
        .save_contact(&ContactEdit {
            name: "Jana".into(),
            addresses: vec!["jana@firma.sk".into(), "jana@gmail.com".into()],
            ..Default::default()
        })
        .unwrap();
    let jana = store.contact(id).unwrap().unwrap();
    // Her first address's, .sk.
    let rule = store.contact_language(&jana).unwrap().unwrap();
    assert_eq!(
        (rule.pattern.as_str(), rule.language),
        (".sk", Language::Slovak)
    );
    assert_eq!(crate::languages::source(Some(&rule)), "for .sk");
    // English picked: a rule for each address, the gmail one's changed.
    let edit = |language| ContactEdit {
        id: Some(id),
        name: "Jana".into(),
        addresses: jana.addresses.clone(),
        language: Some(language),
        ..Default::default()
    };
    store.save_contact(&edit(Language::EnglishUs)).unwrap();
    for address in &jana.addresses {
        assert_eq!(
            store.language_rule_for(address).unwrap(),
            Some(Language::EnglishUs),
            "{address}"
        );
    }
    let rule = store.contact_language(&jana).unwrap().unwrap();
    assert_eq!(crate::languages::source(Some(&rule)), "for their address");
    // Slovak again: the firma.sk address's rule goes (.sk has it), gmail's says Slovak.
    store.save_contact(&edit(Language::Slovak)).unwrap();
    let patterns: Vec<(String, Language)> = (store.language_rules().unwrap().into_iter())
        .map(|rule| (rule.pattern, rule.language))
        .collect();
    assert_eq!(
        patterns,
        [
            (".sk".to_string(), Language::Slovak),
            ("jana@gmail.com".to_string(), Language::Slovak),
        ]
    );
    // None picked, the rules stay as they are.
    let mut kept = edit(Language::EnglishUs);
    kept.language = None;
    store.save_contact(&kept).unwrap();
    assert_eq!(store.language_rules().unwrap().len(), 2);
    // An address no rule has: none, the default.
    let other = ContactEdit {
        name: "Bob".into(),
        addresses: vec!["bob@example.com".into()],
        ..Default::default()
    };
    let bob = store.save_contact(&other).unwrap();
    let bob = store.contact(bob).unwrap().unwrap();
    assert_eq!(store.contact_language(&bob).unwrap(), None);
    assert_eq!(crate::languages::source(None), "the default");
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
    let thread = thread_of(&store, EmailId(1));
    let state = store.thread_state(thread).unwrap().unwrap();
    assert_eq!(state, ThreadState::at(Mailbox::Later));
    // A mailbox there isn't is refused.
    let refused = store.connection.execute(
        "UPDATE threads SET also_in = 'folder' WHERE id = ?1",
        [thread],
    );
    assert!(refused.is_err());
}

#[test]
fn a_version_9_database_has_each_thread_in_one_place() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 9;",
            MIGRATIONS[..8].join(" ")
        ))
        .unwrap();
    // The contract (1–3): the proposal archived, my reply, the contract in the inbox. Q4 (4) and
    // the draft of a reply to it, discarded (5), which joined its thread when it was saved. Mine
    // on its own (6). News kept in Get back to (7). A thread the server named (8, 9), one of it
    // deleted alone. 12 was deleted for good, its destroy still queued. A lookalike's spam in the
    // contract's thread, its newest (13). Bob's thread (14, 15), his newest blocked.
    connection
        .execute_batch(
            "INSERT INTO emails (id, thread_id, mailbox, also_in, trashed_from, trashed_at, seen,
                                 from_address, subject, received_at, in_reply_to)
             VALUES
                 (1, 'local:1', 'archive', NULL, NULL, NULL, 1, 'maria@x.com', 'Proposal',
                  '2026-01-01T09:00:00.000Z', NULL),
                 (2, 'local:1', 'sent', NULL, NULL, NULL, 1, 'me@x.com', 'Re: Proposal',
                  '2026-01-01T10:00:00.000Z', 1),
                 (3, 'local:1', 'inbox', NULL, NULL, NULL, 0, 'maria@x.com', 'Contract',
                  '2026-01-01T11:00:00.000Z', NULL),
                 (4, 'local:4', 'inbox', NULL, NULL, NULL, 1, 'sarah@x.com', 'Q4',
                  '2026-01-01T09:30:00.000Z', NULL),
                 (5, 'local:4', 'trash', NULL, 'drafts', '2026-01-02T09:00:00.000Z', 1,
                  'me@x.com', 'Re: Q4', '2026-01-01T12:00:00.000Z', 4),
                 (6, NULL, 'sent', NULL, NULL, NULL, 1, 'me@x.com', 'Hello',
                  '2026-01-01T13:00:00.000Z', NULL),
                 (7, NULL, 'later', 'news', NULL, NULL, 0, 'weekly@x.com', 'Issue 1',
                  '2026-01-01T14:00:00.000Z', NULL),
                 (8, 'T9', 'trash', NULL, 'inbox', '2026-01-03T09:00:00.000Z', 1, 'tom@x.com',
                  'Deleted', '2026-01-01T15:00:00.000Z', NULL),
                 (9, 'T9', 'archive', NULL, NULL, NULL, 1, 'tom@x.com', 'Kept',
                  '2026-01-01T16:00:00.000Z', NULL),
                 (13, 'local:1', 'junk', NULL, NULL, NULL, 0, 'maria@x.co', 'Invoice',
                  '2026-01-01T12:00:00.000Z', NULL),
                 (14, 'T14', 'inbox', NULL, NULL, NULL, 1, 'bob@x.com', 'Hi',
                  '2026-01-01T09:00:00.000Z', NULL),
                 (15, 'T14', 'blocked', NULL, NULL, NULL, 0, 'Bob@x.com', 'Re: Hi',
                  '2026-01-01T10:00:00.000Z', NULL);
             INSERT INTO pending_changes (email_id, change, created_at)
             VALUES (12, 'destroy=M12', '2026-01-02T09:00:00.000Z');",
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
    let state = |id: i64| {
        store
            .thread_state(thread_of(&store, EmailId(id)))
            .unwrap()
            .unwrap()
    };
    let place = |id: i64| place(&store, EmailId(id));
    // The contract's thread is in Sort through, whole, as its newest that came in was (but the
    // lookalike's, held out of it, in Spam); the server hears the proposal moved.
    assert_eq!(ids(3), [1, 2, 3]);
    assert_eq!(ids(13), [13]);
    let held = store.email(EmailId(13)).unwrap().unwrap();
    assert_eq!(
        (held.mailbox, held.held_out_of),
        (Mailbox::Junk, Some(thread_of(&store, EmailId(1))))
    );
    assert!(store.pending_changes(EmailId(13)).unwrap().is_empty());
    // Bob's own thread is in Blocked, whole.
    assert_eq!(ids(14), [14, 15]);
    assert_eq!(state(14), ThreadState::at(Mailbox::Blocked));
    assert_eq!(store.email(EmailId(15)).unwrap().unwrap().held_out_of, None);
    assert_eq!(
        store.pending_changes(EmailId(14)).unwrap(),
        ["mailbox=blocked"]
    );
    assert_eq!(state(3), ThreadState::at(Mailbox::Inbox));
    assert_eq!(
        [place(1), place(2), place(3)],
        [Mailbox::Inbox, Mailbox::Sent, Mailbox::Inbox]
    );
    assert_eq!(
        store.pending_changes(EmailId(1)).unwrap(),
        ["mailbox=inbox"]
    );
    assert!(store.pending_changes(EmailId(3)).unwrap().is_empty());
    // The discarded draft is in the Trash on its own, a draft, to go back to Drafts.
    assert_eq!(ids(4), [4]);
    assert_eq!(ids(5), [5]);
    let draft = store.email(EmailId(5)).unwrap().unwrap();
    assert_eq!(
        (draft.role, draft.mailbox, draft.trashed_from),
        (Role::Draft, Mailbox::Trash, None)
    );
    assert_eq!(place(4), Mailbox::Inbox);
    // Mine on its own is in no drawer, in Sent.
    assert_eq!(state(6), ThreadState::default());
    assert_eq!(place(6), Mailbox::Sent);
    // News in Get back to is in Read later (version 18).
    assert_eq!(state(7), ThreadState::at(Mailbox::ReadLater));
    // What was deleted alone stays deleted, held out of its thread; the rest keeps the server's
    // id.
    assert_eq!(ids(8), [8]);
    assert_eq!(ids(9), [9]);
    assert_eq!(place(8), Mailbox::Trash);
    let deleted = store.email(EmailId(8)).unwrap().unwrap();
    assert_eq!(
        (deleted.trashed_from, deleted.held_out_of),
        (Some(Mailbox::Inbox), Some(thread_of(&store, EmailId(9))))
    );
    assert_eq!(place(9), Mailbox::Archive);
    let jmap_id = |id: i64| -> Option<String> {
        store
            .connection
            .query_row(
                "SELECT jmap_id FROM threads WHERE id = ?1",
                [thread_of(&store, EmailId(id))],
                |row| row.get(0),
            )
            .unwrap()
    };
    assert_eq!(jmap_id(9), Some("T9".into()));
    assert_eq!((jmap_id(3), jmap_id(6), jmap_id(8)), (None, None, None));
    assert_eq!((jmap_id(13), jmap_id(14)), (None, Some("T14".into())));
    assert_eq!(store.count(Mailbox::Trash).unwrap(), 2);
    // A thread is as new as its newest message.
    let latest_at: String = store
        .connection
        .query_row(
            "SELECT latest_at FROM threads WHERE id = ?1",
            [thread_of(&store, EmailId(1))],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(latest_at, "2026-01-01T11:00:00.000Z");
    // Search still finds what was there; no id is given again, nor a thread's.
    assert_eq!(
        subjects(&store.search("contract", 10).unwrap()),
        ["Contract"]
    );
    let new = store
        .insert_incoming(&incoming("a@x.com", "New", "", 0))
        .unwrap();
    assert!(new > EmailId(15), "{new}");
    assert!(thread_of(&store, new) > ThreadId(14));
    // The Trash empties, threads and all.
    assert_eq!(
        store.destroy_trash(Purge::All).unwrap(),
        [EmailId(5), EmailId(8)]
    );
    assert_eq!(ids(9), [9]);
}

#[test]
fn a_message_waiting_to_be_sent_is_deleted_for_good_from_the_trash_with_its_sending() {
    let store = Store::open_in_memory().unwrap();
    let draft = Draft {
        to: "jana@example.com".into(),
        cc: String::new(),
        bcc: String::new(),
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
    move_thread(&store, sent, Mailbox::Trash);
    move_thread(&store, other, Mailbox::Trash);
    // Its sending is held in the Trash (`store/sync.rs`'s `HELD`): it goes with the rest.
    assert_eq!(store.to_destroy(Purge::All).unwrap(), 2);
    assert_eq!(store.destroy_trash(Purge::All).unwrap(), [sent, other]);
    assert_eq!(store.count(Mailbox::Trash).unwrap(), 0);
    assert_eq!(store.pending_changes(sent).unwrap(), Vec::<String>::new());
}

#[test]
fn a_thread_in_the_trash_is_deleted_for_good_on_its_own() {
    let store = Store::open_in_memory().unwrap();
    let first = store
        .insert_incoming(&incoming("a@x.com", "A", "Hi", 0))
        .unwrap();
    let draft = Draft {
        to: "a@x.com".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Re: A".into(),
        body: "Hello".into(),
        rich: None,
        language: Language::EnglishUs,
        in_reply_to: Some(first),
    };
    let reply = store.save_draft(None, &draft, at(1)).unwrap();
    store.send_draft(reply, "", at(2)).unwrap();
    let answer = store
        .insert_incoming(&incoming("a@x.com", "Re: A", "Thanks", 3))
        .unwrap();
    let thread = thread_of(&store, first);
    store.join_thread(answer, thread).unwrap();
    let other = store
        .insert_incoming(&incoming("b@x.com", "B", "Hi", 4))
        .unwrap();
    let kept = store
        .insert_incoming(&incoming("c@x.com", "C", "Hi", 5))
        .unwrap();
    move_thread(&store, first, Mailbox::Trash);
    move_thread(&store, other, Mailbox::Trash);
    // A thread that isn't in the Trash isn't touched.
    let elsewhere = Purge::Thread(thread_of(&store, kept));
    assert_eq!(store.to_destroy(elsewhere).unwrap(), 0);
    assert!(store.destroy_trash(elsewhere).unwrap().is_empty());
    assert!(store.email(kept).unwrap().is_some());
    // One in the Trash goes, my reply waiting to be sent too, and the thread with them; the
    // rest of the Trash stays.
    let purge = Purge::Thread(thread);
    assert_eq!(store.to_destroy(purge).unwrap(), 3);
    assert_eq!(store.destroy_trash(purge).unwrap(), [first, reply, answer]);
    assert!(store.email(first).unwrap().is_none());
    assert!(store.email(reply).unwrap().is_none());
    assert_eq!(store.thread_state(thread).unwrap(), None);
    assert_eq!(store.to_destroy(purge).unwrap(), 0);
    assert_eq!(store.to_destroy(Purge::All).unwrap(), 1);
    assert_eq!(store.destroy_trash(Purge::All).unwrap(), [other]);
}

/// When message `id`'s thread last came where it is, or had a message come in
/// (`threads.arrived_at`).
fn arrived_at(store: &Store, id: EmailId) -> Option<String> {
    store
        .connection
        .query_row(
            "SELECT arrived_at FROM threads WHERE id = ?1",
            [thread_of(store, id)],
            |row| row.get(0),
        )
        .unwrap()
}

/// Message `id`'s thread came where it is, and had its last message come in, `seconds` ago.
fn arrived(store: &Store, id: EmailId, seconds: i64) {
    let then = timestamp(Utc::now() - chrono::Duration::seconds(seconds));
    store
        .connection
        .execute(
            "UPDATE threads SET arrived_at = ?2 WHERE id = ?1",
            params![thread_of(store, id), then],
        )
        .unwrap();
}

#[test]
fn a_thread_arrives_as_its_made_moved_or_a_message_comes_into_it() {
    let store = Store::open_in_memory().unwrap();
    let id = store
        .insert_incoming(&incoming("a@x.com", "A", "Hi", 0))
        .unwrap();
    let just_now = |store: &Store, id| {
        let at = arrived_at(store, id).expect("a time");
        let at = DateTime::parse_from_rfc3339(&at).unwrap();
        (Utc::now() - at.with_timezone(&Utc)) < chrono::Duration::seconds(5)
    };
    assert!(just_now(&store, id), "made");
    arrived(&store, id, 60);
    // Read, or put where it is already: no.
    store.set_seen(id, true).unwrap();
    move_thread(&store, id, Mailbox::Inbox);
    assert!(!just_now(&store, id));
    move_thread(&store, id, Mailbox::Junk);
    assert!(just_now(&store, id), "moved");
    arrived(&store, id, 60);
    let answer = store
        .insert_incoming(&incoming("a@x.com", "Re: A", "Again", 1))
        .unwrap();
    store.join_thread(answer, thread_of(&store, id)).unwrap();
    assert!(just_now(&store, id), "a message joined it");
    arrived(&store, id, 60);
    let more = store
        .insert_incoming(&Incoming {
            thread: Some(thread_of(&store, id)),
            ..incoming("a@x.com", "Re: A", "And again", 2)
        })
        .unwrap();
    assert_eq!(thread_of(&store, more), thread_of(&store, id));
    assert!(just_now(&store, id), "a message came in it");
}

#[test]
fn spam_is_emptied_but_for_what_came_there_in_the_last_seconds_telling_the_server() {
    let store = Store::open_in_memory().unwrap();
    let spam = |from, subject, minutes| Incoming {
        mailbox: Mailbox::Junk,
        ..incoming(from, subject, "Win", minutes)
    };
    let old = store.insert_incoming(&spam("a@x.com", "Prize", 0)).unwrap();
    store
        .connection
        .execute("UPDATE emails SET jmap_id = 'M1' WHERE id = ?1", [old])
        .unwrap();
    let moved = store
        .insert_incoming(&incoming("b@x.com", "Offer", "Buy", 1))
        .unwrap();
    let answered = store
        .insert_incoming(&spam("c@x.com", "Lottery", 2))
        .unwrap();
    let kept = store
        .insert_incoming(&incoming("d@x.com", "Lunch", "Thursday?", 3))
        .unwrap();
    for id in [old, moved, answered, kept] {
        arrived(&store, id, 60);
    }
    // Moved to Spam just now (`x`, or by the server), and another message come in to a thread
    // in Spam just now: they stay, all of that thread.
    move_thread(&store, moved, Mailbox::Junk);
    let again = store
        .insert_incoming(&Incoming {
            thread: Some(thread_of(&store, answered)),
            ..spam("c@x.com", "Re: Lottery", 4)
        })
        .unwrap();
    let before = Utc::now() - chrono::Duration::seconds(SPAM_GRACE_SECONDS);
    assert_eq!(
        store.spam_to_destroy(before).unwrap(),
        SpamCount { doomed: 1, kept: 3 }
    );
    assert_eq!(store.destroy_spam(before).unwrap(), [old]);
    assert!(store.email(old).unwrap().is_none());
    // The server's told to destroy it, and nothing else about it.
    assert_eq!(store.pending_changes(old).unwrap(), ["destroy=M1"]);
    assert_eq!(store.count(Mailbox::Junk).unwrap(), 2);
    assert_eq!(
        store.spam_to_destroy(before).unwrap(),
        SpamCount { doomed: 0, kept: 3 }
    );
    assert!(store.destroy_spam(before).unwrap().is_empty());
    // Later, they go too; one never on the server leaves nothing to tell it. What isn't in Spam
    // stays.
    let later = Utc::now() + chrono::Duration::seconds(1);
    assert_eq!(store.destroy_spam(later).unwrap(), [moved, answered, again]);
    assert!(store.pending_changes(moved).unwrap().is_empty());
    assert_eq!(store.count(Mailbox::Junk).unwrap(), 0);
    assert_eq!(place(&store, kept), Mailbox::Inbox);
    assert_eq!(
        store.spam_to_destroy(later).unwrap(),
        SpamCount { doomed: 0, kept: 0 }
    );
}

#[test]
fn a_version_32_databases_spam_from_before_its_dates_has_its_days_from_now() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 32;
             INSERT INTO threads (id, mailbox) VALUES (10, 'junk'), (11, 'junk'), (12, 'inbox');
             INSERT INTO contacts (id, name, approved) VALUES (10, 'Parcel', 1);
             INSERT INTO contact_addresses (id, address, contact_id)
             VALUES (10, 'parcel@example.com', 10);
             INSERT INTO emails (id, thread_id, role, subject, received_at, from_address_id)
             VALUES (10, 10, 'received', 'Pay', '2026-01-01T09:00:00Z', 10),
                    (11, 11, 'received', 'Pay', '2026-01-01T09:00:00Z', 10),
                    (12, 12, 'received', 'Hello', '2026-01-01T09:00:00Z', 10);
             UPDATE threads SET arrived_at = NULL WHERE id IN (10, 12);
             UPDATE threads SET arrived_at = '2026-01-01T09:00:00.000Z' WHERE id = 11;",
            MIGRATIONS[..31].join(" ")
        ))
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    let at = arrived_at(&store, EmailId(10)).expect("dated as it's updated");
    let at = DateTime::parse_from_rfc3339(&at).unwrap();
    assert!((Utc::now() - at.with_timezone(&Utc)).num_seconds().abs() < 60);
    // What isn't in Spam is left alone, and what was dated goes by its date.
    assert_eq!(arrived_at(&store, EmailId(12)), None);
    let cutoff = Utc::now() - chrono::Duration::days(TRASH_DAYS);
    assert_eq!(store.destroy_spam(cutoff).unwrap(), [EmailId(11)]);
}

#[test]
fn emptying_spam_leaves_mine_in_sent_its_thread_in_no_drawer() {
    let store = Store::open_in_memory().unwrap();
    let first = store
        .insert_incoming(&incoming("a@x.com", "A", "Hi", 0))
        .unwrap();
    let draft = Draft {
        to: "a@x.com".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Re: A".into(),
        body: "Hello".into(),
        rich: None,
        language: Language::EnglishUs,
        in_reply_to: Some(first),
    };
    let reply = store.save_draft(None, &draft, at(1)).unwrap();
    store.send_draft(reply, "", at(2)).unwrap();
    let thread = thread_of(&store, first);
    assert_eq!(thread_of(&store, reply), thread);
    move_thread(&store, first, Mailbox::Junk);
    let queued = store.pending_changes(reply).unwrap();
    let later = Utc::now() + chrono::Duration::seconds(1);
    assert_eq!(
        store.spam_to_destroy(later).unwrap(),
        SpamCount { doomed: 1, kept: 0 }
    );
    assert_eq!(store.destroy_spam(later).unwrap(), [first]);
    assert_eq!(place(&store, reply), Mailbox::Sent);
    assert_eq!(
        store.thread_state(thread).unwrap(),
        Some(ThreadState::default())
    );
    assert!(store.emails(Mailbox::Junk, 10).unwrap().is_empty());
    assert_eq!(
        subjects(&store.emails(Mailbox::Sent, 10).unwrap()),
        ["Re: A"]
    );
    // Nothing more for the server about mine: it was in Sent, and is.
    assert_eq!(store.pending_changes(reply).unwrap(), queued);
}

#[test]
fn a_spammer_stays_one_once_their_spam_is_deleted_for_good() {
    let store = Store::open_in_memory().unwrap();
    let prize = "prize@lottery.example";
    let won = store
        .insert_incoming(&Incoming {
            mailbox: Mailbox::Junk,
            ..incoming(prize, "You have won", "Claim it", 0)
        })
        .unwrap();
    let contact = store.sender(prize).unwrap().unwrap().contact_id;
    // Still a spammer, in Spammers with a record on the server (no tombstone), with none of
    // their mail left.
    let still_a_spammer = |store: &Store| {
        let status = store.contact(contact).unwrap().unwrap().status();
        assert_eq!(status, ContactStatus::Spammer);
        assert_eq!(store.contacts_in(ContactStatus::Spammer).unwrap(), 1);
        assert!(store.spammers().unwrap().contains(&contact));
        let kind: String = store
            .connection
            .query_row(
                "SELECT kind FROM records WHERE contact_id = ?1",
                [contact],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(kind, "contact");
    };
    still_a_spammer(&store);
    // Spam emptied: their mail goes for good, they stay; their next comes in to Spam.
    let later = Utc::now() + chrono::Duration::seconds(1);
    assert_eq!(store.destroy_spam(later).unwrap(), [won]);
    assert!(store.email(won).unwrap().is_none());
    still_a_spammer(&store);
    let again = store
        .insert_incoming(&incoming(prize, "Last chance", "Claim it", 1))
        .unwrap();
    assert_eq!(place(&store, again), Mailbox::Junk);
    // Deleted to the Trash and the Trash emptied: the same.
    move_thread(&store, again, Mailbox::Trash);
    assert_eq!(store.destroy_trash(Purge::All).unwrap(), [again]);
    assert!(store.email(again).unwrap().is_none());
    still_a_spammer(&store);
    let next = store
        .insert_incoming(&incoming(prize, "Final notice", "Claim it", 2))
        .unwrap();
    assert_eq!(place(&store, next), Mailbox::Junk);
}

#[test]
fn a_version_29_database_dates_its_threads_from_now_on() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 29;
             INSERT INTO threads (id, mailbox) VALUES (1, 'junk'), (2, 'inbox');
             INSERT INTO emails (id, thread_id, role, subject, received_at)
             VALUES (1, 1, 'received', 'Prize', '2026-01-01T09:00:00Z'),
                    (2, 2, 'received', 'Lunch', '2026-01-01T10:00:00Z');",
            MIGRATIONS[..28].join(" ")
        ))
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    // Spam from before counts from the update (33); what isn't in Spam has no date yet.
    assert!(arrived_at(&store, EmailId(1)).is_some());
    assert_eq!(arrived_at(&store, EmailId(2)), None);
    arrived(&store, EmailId(1), 60);
    let new = store
        .insert_incoming(&Incoming {
            mailbox: Mailbox::Junk,
            ..incoming("a@x.com", "Win", "Now", 0)
        })
        .unwrap();
    assert!(arrived_at(&store, new).is_some());
    let before = Utc::now() - chrono::Duration::seconds(SPAM_GRACE_SECONDS);
    assert_eq!(
        store.spam_to_destroy(before).unwrap(),
        SpamCount { doomed: 1, kept: 1 }
    );
    assert_eq!(store.destroy_spam(before).unwrap(), [EmailId(1)]);
    assert_eq!(place(&store, EmailId(2)), Mailbox::Inbox);
}

#[test]
fn a_version_30_database_has_new_senders_with_mail_in_spam_as_spammers() {
    let connection = Connection::open_in_memory().unwrap();
    // A new sender with mail in Spam, in Sort through and in the archive; one with mail in Sort
    // through alone; an approved one and a blocked one with mail in Spam; and mine in Spam.
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 30;
             INSERT INTO contacts (id, name, approved, blocked)
             VALUES (10, 'Parcel', 0, 0), (11, 'Hello', 0, 0), (12, 'Forge', 1, 0),
                    (13, 'Ads', 0, 1);
             INSERT INTO contact_addresses (id, address, contact_id)
             VALUES (10, 'parcel@example.com', 10), (11, 'hello@example.com', 11),
                    (12, 'forge@example.com', 12), (13, 'ads@example.com', 13);
             INSERT INTO threads (id, mailbox)
             VALUES (10, 'junk'), (11, 'inbox'), (12, 'archive'), (13, 'inbox'), (14, 'junk'),
                    (15, 'junk'), (16, 'junk');
             INSERT INTO emails (id, thread_id, role, subject, received_at, from_address_id)
             VALUES (10, 10, 'received', 'Pay', '2026-01-01T09:00:00Z', 10),
                    (11, 11, 'received', 'Waiting', '2026-01-01T08:00:00Z', 10),
                    (12, 12, 'received', 'Receipt', '2026-01-01T07:00:00Z', 10),
                    (13, 13, 'received', 'Hello', '2026-01-01T10:00:00Z', 11),
                    (14, 14, 'received', 'Build', '2026-01-01T11:00:00Z', 12),
                    (15, 15, 'received', 'Sale', '2026-01-01T12:00:00Z', 13),
                    (16, 16, 'received', 'Me', '2026-01-01T13:00:00Z',
                     (SELECT id FROM contact_addresses WHERE address = 'me@example.com'));",
            MIGRATIONS[..29].join(" ")
        ))
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    let status = |id| store.contact(ContactId(id)).unwrap().unwrap().status();
    assert_eq!(status(10), ContactStatus::Spammer);
    assert_eq!(status(11), ContactStatus::New);
    assert_eq!(status(12), ContactStatus::Known);
    assert_eq!(status(13), ContactStatus::Blocked);
    let me = store.sender("me@example.com").unwrap().unwrap();
    assert!(me.me && !me.spam);
    // The spammer's mail in Sort through went to Spam as it opened, the server told; theirs in
    // the archive, and anyone else's, stayed.
    assert_eq!(
        store.thread_state(ThreadId(11)).unwrap(),
        Some(ThreadState {
            spam_from: Some(Mailbox::Inbox),
            ..ThreadState::at(Mailbox::Junk)
        })
    );
    assert_eq!(
        store.pending_changes(EmailId(11)).unwrap(),
        ["mailbox=junk"]
    );
    assert_eq!(place(&store, EmailId(12)), Mailbox::Archive);
    assert_eq!(place(&store, EmailId(13)), Mailbox::Inbox);
    assert_eq!(store.pending_count().unwrap(), 1);
    // A spammer is a contact the server keeps a record of.
    let records: i64 = store
        .connection
        .query_row(
            "SELECT count(*) FROM records WHERE contact_id = 10 AND changed > 0",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(records, 1);
    // Done, so it isn't done again.
    assert_eq!(store.setting(FILE_SPAMMERS).unwrap(), None);
}

#[test]
fn a_database_updated_as_the_app_quit_has_its_spammers_mail_filed_as_it_opens_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    // From version 30, the schema brought up to date and nothing more done.
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 30;
             INSERT INTO contacts (id, name) VALUES (10, 'Parcel');
             INSERT INTO contact_addresses (id, address, contact_id)
             VALUES (10, 'parcel@example.com', 10);
             INSERT INTO threads (id, mailbox) VALUES (10, 'junk'), (11, 'inbox');
             INSERT INTO emails (id, thread_id, role, subject, received_at, from_address_id)
             VALUES (10, 10, 'received', 'Pay', '2026-01-01T09:00:00Z', 10),
                    (11, 11, 'received', 'Waiting', '2026-01-01T08:00:00Z', 10);",
            MIGRATIONS[..29].join(" ")
        ))
        .unwrap();
    for to in 31..=latest_version() {
        migrate(&connection, MIGRATIONS[to as usize - 2], to).unwrap();
    }
    drop(connection);
    let store = Store::open(&path).unwrap();
    assert_eq!(place(&store, EmailId(11)), Mailbox::Junk);
    assert_eq!(store.setting(FILE_SPAMMERS).unwrap(), None);
}

#[test]
fn a_version_31_database_gets_its_indexes_and_forgets_dates_of_mail_out_of_the_trash() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 31;
             INSERT INTO threads (id, mailbox) VALUES (10, 'inbox'), (11, 'trash');
             INSERT INTO emails (id, thread_id, role, received_at, jmap_thread_id)
             VALUES (10, 10, 'received', '2026-01-01T09:00:00Z', 'T1'),
                    (11, 11, 'received', '2026-01-01T09:00:00Z', 'T2'),
                    (12, 10, 'received', '2026-01-01T09:00:00Z', NULL);
             INSERT INTO trash_dates (jmap_thread_id, trashed_at)
             VALUES ('T1', '2026-01-02T00:00:00.000Z'), ('T2', '2026-01-02T00:00:00.000Z'),
                    ('T3', '2026-01-02T00:00:00.000Z');",
            MIGRATIONS[..30].join(" ")
        ))
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    let indexes: i64 = store
        .connection
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type = 'index' AND name IN (
                 'emails_by_thread_role', 'emails_by_in_reply_to', 'threads_by_held_out_of',
                 'emails_without_headers')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(indexes, 4);
    assert_eq!(store.trash_date_of("T1").unwrap(), None);
    assert!(store.trash_date_of("T2").unwrap().is_some());
    assert!(
        store.trash_date_of("T3").unwrap().is_some(),
        "its mail still to come"
    );
}

/// How SQLite goes through `sql`, a line for each step.
fn plan(store: &Store, sql: &str) -> String {
    let mut statement = store
        .connection
        .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
        .unwrap();
    let mut rows = statement.raw_query();
    let mut steps = Vec::new();
    while let Some(row) = rows.next().unwrap() {
        steps.push(row.get::<_, String>("detail").unwrap());
    }
    steps.join("\n")
}

#[test]
fn queries_over_a_large_mailbox_go_by_the_threads_or_senders_not_all_the_mail() {
    let store = Store::open_in_memory().unwrap();
    for (sql, by) in [
        (
            THREADS_OF.as_str(),
            "emails_by_thread_role (thread_id=? AND role=?)",
        ),
        (
            held::OTHERS_THREADS_WITH.as_str(),
            "emails_by_thread_role (thread_id=? AND role=?)",
        ),
        (contacts::CONTACT_EMAILS.as_str(), "(from_address_id=?)"),
        (
            UNREAD_TO_SORT,
            "emails_by_thread_role (thread_id=? AND role=?)",
        ),
        (
            changes::SPAM_DOOMED,
            "emails_by_thread_role (thread_id=? AND role=?)",
        ),
        (sync::WITHOUT_HEADERS, "emails_without_headers"),
        // What a deleted message's and thread's foreign keys look for.
        (
            "SELECT id FROM emails WHERE in_reply_to = ?1",
            "emails_by_in_reply_to",
        ),
        (
            "SELECT id FROM threads WHERE held_out_of = ?1",
            "threads_by_held_out_of",
        ),
    ] {
        let plan = plan(&store, sql);
        assert!(plan.contains(by), "{sql}\n{plan}");
        assert!(!plan.contains("emails_by_role"), "{sql}\n{plan}");
        for line in plan.lines().filter(|line| line.starts_with("SCAN")) {
            assert!(line.contains("emails_without_headers"), "{sql}\n{plan}");
        }
    }
}

#[test]
fn the_queries_by_a_contacts_mail_find_what_going_through_all_of_it_does() {
    let store = sample_store();
    // Someone blocked, so Blocked has threads too, some held out of others'.
    let sarah = id_of(&store, "sarah@millerlabs.io");
    let hers = store.contact_emails_after(sarah, None, 1).unwrap()[0].id;
    store
        .insert_incoming(&Incoming {
            thread: Some(thread_of(&store, hers)),
            ..incoming("tom@millerlabs.io", "Re: Roadmap", "Me too.", 0)
        })
        .unwrap();
    let theirs = |email: &str| contacts::theirs(email, "?1");
    let threads_of = format!(
        "SELECT t.id FROM threads t
         WHERE t.mailbox = ?2
           AND EXISTS (SELECT 1 FROM emails e WHERE e.thread_id = t.id AND e.role = 'received')
           AND NOT EXISTS (SELECT 1 FROM emails e
                           WHERE e.thread_id = t.id AND e.role = 'received' AND NOT {})
         ORDER BY t.id",
        theirs("e")
    );
    let others = format!(
        "SELECT t.id FROM threads t
         WHERE t.mailbox = ?2
           AND EXISTS (SELECT 1 FROM emails e
                       WHERE e.thread_id = t.id AND e.role = 'received' AND {0})
           AND EXISTS (SELECT 1 FROM emails e
                       WHERE e.thread_id = t.id AND e.role = 'received' AND NOT {0})
         ORDER BY t.id",
        theirs("e")
    );
    let emails = format!(
        "SELECT e.id FROM emails e
         WHERE {} AND NOT EXISTS (SELECT 1 FROM emails n
                                  WHERE n.thread_id = e.thread_id AND {}
                                    AND (n.received_at, n.id) > (e.received_at, e.id))
         ORDER BY e.received_at DESC, e.id DESC",
        theirs("e"),
        theirs("n")
    );
    let (mut threads, mut shared, mut messages) = (0, 0, 0);
    for blocked in [false, true] {
        if blocked {
            store.set_sender_blocked(sarah, true).unwrap();
        }
        let ids = |sql: &str, params: &[&dyn rusqlite::ToSql]| -> Vec<i64> {
            let mut statement = store.connection.prepare(sql).unwrap();
            let rows = statement.query_map(params, |row| row.get(0)).unwrap();
            rows.collect::<rusqlite::Result<_>>().unwrap()
        };
        for contact in ids("SELECT id FROM contacts ORDER BY id", &[]) {
            for mailbox in drawers() {
                let old = ids(&threads_of, &[&contact, &mailbox]);
                let new = store.threads_of(ContactId(contact), mailbox).unwrap();
                assert_eq!(new, old.iter().map(|&id| ThreadId(id)).collect::<Vec<_>>());
                threads += new.len();
                let old = ids(&others, &[&contact, &mailbox]);
                let new = store.others_threads_with(ContactId(contact), mailbox);
                let new = new.unwrap();
                assert_eq!(new, old.iter().map(|&id| ThreadId(id)).collect::<Vec<_>>());
                shared += new.len();
            }
            let old = ids(&emails, &[&contact]);
            let new = store.contact_emails_after(ContactId(contact), None, 1000);
            let new: Vec<i64> = new.unwrap().iter().map(|email| email.id.0).collect();
            assert_eq!(new, old);
            messages += new.len();
        }
        let unread = ids(
            "SELECT count(*) FROM threads t JOIN emails e ON e.thread_id = t.id
             WHERE t.mailbox = 'inbox' AND e.role = 'received' AND NOT e.seen
               AND coalesce((SELECT c.approved FROM contact_addresses ca
                             JOIN contacts c ON c.id = ca.contact_id
                             WHERE ca.id = e.from_address_id), 1)",
            &[],
        );
        assert_eq!(store.unread_to_sort().unwrap() as i64, unread[0]);
        assert!(unread[0] > 0);
        let spam = ids(
            "SELECT e.id FROM emails e JOIN threads t ON t.id = e.thread_id
             WHERE t.mailbox = 'junk' AND e.role = 'received' ORDER BY e.id",
            &[],
        );
        let far = Utc::now() + Duration::days(1);
        let count = store.spam_to_destroy(far).unwrap();
        assert_eq!((count.doomed, count.kept), (spam.len(), 0));
        assert!(count.doomed > 0);
    }
    assert!(threads > 0 && shared > 0 && messages > 0);
}

fn drawers() -> [Mailbox; 8] {
    [
        Mailbox::Inbox,
        Mailbox::Archive,
        Mailbox::Later,
        Mailbox::News,
        Mailbox::ReadLater,
        Mailbox::Junk,
        Mailbox::Trash,
        Mailbox::Blocked,
    ]
}

#[test]
fn a_reply_takes_mail_that_came_in_to_the_trash_to_sort_through_or_the_news() {
    let store = Store::open_in_memory().unwrap();
    let into_trash = |from, minutes| {
        store
            .insert_incoming(&Incoming {
                mailbox: Mailbox::Trash,
                ..incoming(from, "Hello", "Hi.", minutes)
            })
            .unwrap()
    };
    let reply = |to: EmailId| {
        let draft = Draft {
            to: "someone@example.com".into(),
            cc: String::new(),
            bcc: String::new(),
            subject: "Re: Hello".into(),
            body: "Hello.".into(),
            rich: None,
            language: Language::EnglishUs,
            in_reply_to: Some(to),
        };
        let id = store.save_draft(None, &draft, at(10)).unwrap();
        store.send_draft(id, "", at(11)).unwrap();
        id
    };
    let jana = into_trash("jana@example.com", 0);
    let mine = reply(jana);
    assert_eq!(thread_of(&store, mine), thread_of(&store, jana));
    assert_eq!(place(&store, jana), Mailbox::Inbox);
    let listed = store.emails(Mailbox::Inbox, 10).unwrap();
    assert_eq!(listed.len(), 1);
    let weekly = into_trash("weekly@example.com", 1);
    let sender = store.contact_of("weekly@example.com").unwrap().unwrap();
    store.set_sender_news(sender, true).unwrap();
    reply(weekly);
    assert_eq!(place(&store, weekly), Mailbox::News);
}

#[test]
fn mail_held_out_of_a_thread_now_in_the_trash_isnt_put_back_in_it() {
    let store = Store::open_in_memory().unwrap();
    let jana = store
        .insert_incoming(&incoming("jana@example.com", "Plan", "Hi.", 0))
        .unwrap();
    let thread = thread_of(&store, jana);
    let ivan = store
        .insert_incoming(&Incoming {
            thread: Some(thread),
            ..incoming("ivan@example.com", "Re: Plan", "Hello.", 1)
        })
        .unwrap();
    let sender = store.contact_of("ivan@example.com").unwrap().unwrap();
    store.set_sender_blocked(sender, true).unwrap();
    let held = thread_of(&store, ivan);
    assert_ne!(held, thread);

    let trash = ThreadState {
        trash: Some(TrashEntry {
            from: Some(Mailbox::Inbox),
            at: at(0),
        }),
        ..ThreadState::at(Mailbox::Trash)
    };
    store.set_thread_state(thread, trash).unwrap();
    let before = store.thread_state(held).unwrap().unwrap();
    assert!(store.put_back(held).unwrap().is_none());
    let moved = store.set_sender_blocked(sender, false).unwrap();
    assert_eq!(moved, [Refiled::Moved(held, before)]);
    assert_eq!(thread_of(&store, ivan), held);
    assert_eq!(place(&store, ivan), Mailbox::Inbox);
    assert_eq!(place(&store, jana), Mailbox::Trash);
    // Undone, it's in Blocked, still held out of it.
    store.set_thread_state(held, before).unwrap();
    assert_eq!(place(&store, ivan), Mailbox::Blocked);
    // That thread out of the Trash again, it goes back in it.
    store
        .set_thread_state(thread, ThreadState::at(Mailbox::Inbox))
        .unwrap();
    store.set_sender_blocked(sender, false).unwrap();
    assert_eq!(thread_of(&store, ivan), thread);
}

#[test]
fn a_drafts_file_is_kept_as_the_database_opens_in_another_folder() {
    let old = tempfile::tempdir().unwrap();
    let store = Store::open(&old.path().join("mail.sqlite")).unwrap();
    let draft = Draft {
        to: "jana@example.com".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Plan".into(),
        body: "Here.".into(),
        rich: None,
        language: Language::EnglishUs,
        in_reply_to: None,
    };
    let id = store.save_draft(None, &draft, at(1)).unwrap();
    let file = store
        .attach_data(id, "plan.pdf", "application/pdf", b"%PDF")
        .unwrap();
    let copy = file.path.unwrap();
    let kept = copy.strip_prefix(old.path().canonicalize().unwrap());
    let kept = kept.unwrap().to_path_buf();
    drop(store);
    let new = tempfile::tempdir().unwrap();
    let moved = new.path().join("Waterway");
    std::fs::rename(old.path(), &moved).unwrap();
    let store = Store::open(&moved.join("mail.sqlite")).unwrap();
    assert_eq!(store.sweep_attachments().unwrap(), 0);
    assert!(moved.join(kept).exists());
}

#[test]
fn someone_merged_into_a_spammer_has_their_mail_in_spam() {
    let store = Store::open_in_memory().unwrap();
    let mail = |from, minutes| {
        let id = store.insert_incoming(&incoming(from, "Hello", "Hi.", minutes));
        id.unwrap()
    };
    mail("prize@example.com", 0);
    let theirs = mail("winner@example.com", 1);
    let spammer = store.contact_of("prize@example.com").unwrap().unwrap();
    let other = store.contact_of("winner@example.com").unwrap().unwrap();
    store.set_sender_spam(spammer, true).unwrap();
    store.file_spammer(spammer).unwrap();
    assert_eq!(place(&store, theirs), Mailbox::Inbox);
    store.merge_contacts(&[spammer, other]).unwrap();
    assert_eq!(place(&store, theirs), Mailbox::Junk);
    let state = store.thread_state(thread_of(&store, theirs)).unwrap();
    assert_eq!(state.unwrap().spam_from, Some(Mailbox::Inbox));
}

#[test]
fn a_spam_thread_with_mine_in_it_is_mine_alone_once_spam_is_emptied() {
    let store = Store::open_in_memory().unwrap();
    let first = store
        .insert_incoming(&incoming("prize@example.com", "Prize", "Claim it", 0))
        .unwrap();
    let thread = thread_of(&store, first);
    let mine = store
        .insert_incoming(&Incoming {
            mailbox: Mailbox::Sent,
            thread: Some(thread),
            ..incoming("me@example.com", "Re: Prize", "No.", 1)
        })
        .unwrap();
    let second = store
        .insert_incoming(&Incoming {
            thread: Some(thread),
            ..incoming("prize@example.com", "Prize", "Claim it", 2)
        })
        .unwrap();
    move_thread(&store, first, Mailbox::Junk);
    let far = Utc::now() + Duration::days(1);
    assert_eq!(store.destroy_spam(far).unwrap(), [first, second]);
    let state = store.thread_state(thread).unwrap();
    assert_eq!(state, Some(ThreadState::default()));
    assert_eq!(place(&store, mine), Mailbox::Sent);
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
        bcc: String::new(),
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
    // A reply still has its References if its parent is purged while editing.
    let saved = store.save_draft(None, &reply, at(2)).unwrap();
    move_thread(&store, original, Mailbox::Trash);
    store.destroy_trash(Purge::All).unwrap();
    assert!(store.email(original).unwrap().is_none());
    store.send_draft(saved, "", at(3)).unwrap();
    let preserved: String = store
        .connection
        .query_row(
            "SELECT references_header FROM emails WHERE id = ?1",
            [saved],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(preserved, references);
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
    // My address is mine, as it was: my own mail makes no contact.
    assert!(store.sender("me@example.com").unwrap().unwrap().me);
    assert_eq!(store.contacts().unwrap().len(), 1);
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
        Change::Draft,
        Change::Send,
        Change::Destroy("M123".parse().unwrap()),
    ];
    for change in changes {
        assert_eq!(change.code().parse::<Change>().unwrap(), change);
    }
    for bad in [
        "mailbox=folder",
        "also=sent",
        "seen=2",
        "destroy=",
        "sent",
        "",
    ] {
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
            "inbox",
            "sent",
            "news",
            "archive",
            "junk",
            "drafts",
            "trash",
            "blocked",
            "later",
            "news_archive",
            "read_later"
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
fn signature_separator_only_with_a_signature_and_once() {
    assert_eq!(with_signature("Hi\n\n", ""), "Hi");
    assert_eq!(with_signature("Hi", "Bob\n"), "Hi\n\n-- \nBob");
    // A signature written with the separator in it: not twice.
    assert_eq!(with_signature("Hi", "--\nBob"), "Hi\n\n-- \nBob");
    assert_eq!(with_signature("Hi", "\n-- \nBob\n"), "Hi\n\n-- \nBob");
    assert_eq!(with_signature("Hi", "--"), "Hi");
    let rich = |signature| Rich::plain("Hi").with_signature(signature).to_text();
    assert_eq!(rich("--\nBob"), rich("Bob"));
    // A dash line further down is the signature's own.
    assert_eq!(signature_block("Bob\n--\nCEO"), "-- \nBob\n--\nCEO");
    // A sign-off, starting with a dash, needs none; one under a `--` line written into it keeps
    // the one.
    assert_eq!(with_signature("Hi", "—Bob Smith\n"), "Hi\n\n—Bob Smith");
    assert_eq!(with_signature("Hi", "- Bob\nACME"), "Hi\n\n- Bob\nACME");
    assert_eq!(with_signature("Hi", "-- Bob"), "Hi\n\n-- Bob");
    assert_eq!(with_signature("Hi", "~Bob"), "Hi\n\n~Bob");
    assert_eq!(with_signature("Hi", "--\n—Bob"), "Hi\n\n-- \n—Bob");
    assert_eq!(rich("—Bob"), "Hi\n\n—Bob");
    assert_eq!(signature_block("—Bob"), "—Bob");
    assert_eq!(signature_block(" \n"), "");
}

#[test]
fn a_version_10_database_has_a_contact_for_each_sender() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 10;",
            MIGRATIONS[..9].join(" ")
        ))
        .unwrap();
    connection
        .execute_batch(
            "INSERT INTO senders (address, name, approved, news, blocked, first_seen_at)
             VALUES ('maria@x.com', 'Maria', 1, 0, 0, '2026-01-01T09:00:00.000Z'),
                    ('weekly@x.com', 'Weekly', 1, 1, 0, '2026-01-02T09:00:00.000Z'),
                    ('bob@x.com', '', 0, 0, 1, NULL),
                    ('new@x.com', 'New', 0, 0, 0, '2026-01-03T09:00:00.000Z');",
        )
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    let contacts = store.contacts().unwrap();
    let summary: Vec<_> = contacts
        .iter()
        .map(|contact| {
            (
                contact.shown_name(),
                contact.first_address(),
                contact.status(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            // Me first (`schema.rs`, 21).
            ("Me", "me@example.com", ContactStatus::Known),
            ("bob@x.com", "bob@x.com", ContactStatus::Blocked),
            ("Maria", "maria@x.com", ContactStatus::Known),
            ("New", "new@x.com", ContactStatus::New),
            ("Weekly", "weekly@x.com", ContactStatus::Known),
        ]
    );
    assert!(contacts[4].news);
    // A sender is read by any case of the address, as before, with its contact.
    let maria = store.sender("Maria@X.com").unwrap().unwrap();
    assert!(maria.approved);
    assert_eq!(
        Some(maria.contact_id),
        store.contact_of("maria@x.com").unwrap()
    );
    assert_eq!(
        maria.first_seen_at,
        Some(Utc.with_ymd_and_hms(2026, 1, 1, 9, 0, 0).unwrap())
    );
}

#[test]
fn mail_from_a_new_address_makes_a_contact_and_keeps_a_name_given_it() {
    let store = Store::open_in_memory().unwrap();
    let mut first = incoming("ana@example.com", "Hello", "Hi", 0);
    first.from = Address::new("Ana", "ana@example.com");
    store.insert_incoming(&first).unwrap();
    let id = store.contact_of("ANA@example.com").unwrap().unwrap();
    let contact = |id| {
        store
            .contacts()
            .unwrap()
            .into_iter()
            .find(|contact| contact.id == id)
            .unwrap()
    };
    let ana = contact(id);
    assert_eq!(
        (ana.name.as_str(), ana.addresses.clone()),
        ("Ana", vec!["ana@example.com".to_string()])
    );
    assert_eq!(ana.status(), ContactStatus::New);
    assert_eq!(ana.first_seen_at, Some(at(0)));
    // Another message, with another name: the contact keeps the one it has.
    let mut second = incoming("ana@example.com", "Again", "Hi", 5);
    second.from = Address::new("Ana Nováková", "ana@example.com");
    store.insert_incoming(&second).unwrap();
    assert_eq!(contact(id).name, "Ana");
    let others = store.contacts().unwrap().into_iter().filter(|c| !c.me);
    assert_eq!(others.count(), 1);
}

#[test]
fn a_sender_imported_from_an_export_is_approved_or_in_the_news_and_one_here_stays() {
    let store = Store::open_in_memory().unwrap();
    let ann = store
        .add_imported_sender("Ann@Example.com", "Ann", Some(at(0)), false)
        .unwrap()
        .expect("made");
    let letters = (store.add_imported_sender("letters@example.com", "", None, true))
        .unwrap()
        .expect("made");
    let sender = |address: &str| store.sender(address).unwrap().unwrap();
    let her = sender("ann@example.com");
    assert!(her.approved && !her.news && !her.blocked);
    assert_eq!((her.name.as_str(), her.first_seen_at), ("Ann", Some(at(0))));
    assert!(sender("letters@example.com").news && sender("letters@example.com").approved);
    // Their records, to be written to the server: what mail can't give again.
    assert!(store.record_of(ann).unwrap().is_some());
    assert!(store.record_of(letters).unwrap().is_some());

    // Someone here already stays as they are, a new sender by their mail too.
    assert_eq!(
        store
            .add_imported_sender("ann@example.com", "Ann B", None, true)
            .unwrap(),
        None
    );
    store
        .insert_incoming(&incoming("new@example.com", "Hi", "Hi", 5))
        .unwrap();
    assert_eq!(
        store
            .add_imported_sender("NEW@example.com", "New", None, false)
            .unwrap(),
        None
    );
    assert!(!sender("new@example.com").approved);

    // Their mail as it comes: a name they have stays, one they haven't is filled.
    let mut mail = incoming("ann@example.com", "Hello", "Hi", 10);
    mail.from = Address::new("Ann Other", "ann@example.com");
    store.insert_incoming(&mail).unwrap();
    let mut mail = incoming("letters@example.com", "Issue 1", "Read", 10);
    mail.from = Address::new("Letters", "letters@example.com");
    mail.mailbox = Mailbox::NewsArchive;
    store.insert_incoming(&mail).unwrap();
    assert_eq!(sender("ann@example.com").name, "Ann");
    assert_eq!(sender("letters@example.com").name, "Letters");
    assert_eq!(
        sender("ann@example.com").first_seen_at,
        Some(at(0)),
        "the earliest"
    );
}

#[test]
fn a_contacts_mail_is_each_thread_they_wrote_in_by_their_latest_message_paged() {
    let store = Store::open_in_memory().unwrap();
    crate::sample::seed_at(&store, Utc::now()).unwrap();
    let maria = store.contact_of("maria@acme-design.com").unwrap().unwrap();
    let subjects = |emails: &[EmailSummary]| -> Vec<String> {
        emails.iter().map(|email| email.subject.clone()).collect()
    };
    let all = store.contact_emails_after(maria, None, 100).unwrap();
    // The proposal and the contract are one thread (with my reply in it): the contract, her
    // latest, under the thread's subject; the moodboard on its own. Not the lookalike's invoice,
    // another address's.
    assert_eq!(all.len(), 2);
    assert!(
        all.iter()
            .all(|email| email.from.email == "maria@acme-design.com")
    );
    assert_eq!(all[0].thread_size, 3);
    assert!(all[0].received_at > all[1].received_at);
    let first = store.contact_emails_after(maria, None, 1).unwrap();
    let next = store.contact_emails_after(maria, first.last(), 1).unwrap();
    assert_eq!(
        [subjects(&first), subjects(&next)].concat(),
        subjects(&all),
        "page by page, the same"
    );
    // Wherever it is: archived, it's still hers.
    let thread = all[1].thread_id;
    store
        .set_thread_state(thread, ThreadState::at(Mailbox::Archive))
        .unwrap();
    assert_eq!(
        store.contact_emails_after(maria, None, 100).unwrap().len(),
        2
    );
}

/// The sample mail, and the id of the contact an address is one of.
fn sample_store() -> Store {
    let store = Store::open_in_memory().unwrap();
    crate::sample::seed_at(&store, Utc::now()).unwrap();
    store
}

fn contact_of(store: &Store, address: &str) -> Contact {
    store.contact(id_of(store, address)).unwrap().unwrap()
}

/// The contact `address` is one of.
fn id_of(store: &Store, address: &str) -> ContactId {
    store.contact_of(address).unwrap().expect("a contact")
}

fn edit_of(contact: &Contact) -> ContactEdit {
    ContactEdit {
        id: Some(contact.id),
        name: contact.name.clone(),
        company: contact.company.clone(),
        addresses: contact.addresses.clone(),
        ..Default::default()
    }
}

#[test]
fn a_contact_edited_keeps_its_name_and_its_addresses_in_their_order() {
    let store = sample_store();
    let jana = contact_of(&store, "jana.novakova@zoznam.sk");
    let mut edit = edit_of(&jana);
    edit.name = " Jana N. ".into();
    edit.addresses = vec![
        " Jana@Work.example ".into(),
        "jana.novakova@zoznam.sk".into(),
    ];
    assert_eq!(store.save_contact(&edit).unwrap(), jana.id);
    let saved = store.contact(jana.id).unwrap().unwrap();
    assert_eq!(saved.name, "Jana N.");
    assert_eq!(
        saved.addresses,
        ["jana@work.example", "jana.novakova@zoznam.sk"]
    );
    assert_eq!(saved.first_address(), "jana@work.example");
    // Her mail goes by her name now, wherever it is; mail coming in doesn't rename her.
    let dinner = store.contact_emails_after(jana.id, None, 10).unwrap()[0].id;
    assert_eq!(store.email(dinner).unwrap().unwrap().from.name, "Jana N.");
    store
        .insert_incoming(&incoming("jana@work.example", "Hi", "From work", 1))
        .unwrap();
    assert_eq!(store.contact(jana.id).unwrap().unwrap().name, "Jana N.");
    assert_eq!(
        store.contact_emails_after(jana.id, None, 10).unwrap().len(),
        3
    );

    // What's wrong is said, and nothing changes.
    edit.addresses = vec!["jana@".into()];
    let error = store.save_contact(&edit).unwrap_err().to_string();
    assert_eq!(error, "jana@ isn't an e-mail address.");
    edit.addresses = vec![" ".into()];
    let error = store.save_contact(&edit).unwrap_err().to_string();
    assert_eq!(error, "A contact needs an address.");
    assert_eq!(store.contact(jana.id).unwrap().unwrap().addresses.len(), 2);
}

#[test]
fn an_address_is_one_contacts_another_cant_have_it_too() {
    let store = sample_store();
    let jana = contact_of(&store, "jana.novakova@zoznam.sk");
    let digest = contact_of(&store, "digest@rustdigest.org");
    let issue = store.contact_emails_after(digest.id, None, 10).unwrap()[0].id;

    // Rust Digest's address on Jana: refused, and nothing changes.
    let mut edit = edit_of(&jana);
    edit.name = "Jana N.".into();
    edit.addresses.push(" Digest@RustDigest.org ".into());
    let error = store.save_contact(&edit).unwrap_err().to_string();
    assert_eq!(
        error,
        "digest@rustdigest.org is Rust Digest's already. To make them one, merge them on the \
         index."
    );
    assert_eq!(store.contact(jana.id).unwrap().unwrap(), jana);
    assert_eq!(store.contact(digest.id).unwrap().unwrap(), digest);
    assert_eq!(place(&store, issue), Mailbox::News);
    // Nor on a contact added by hand.
    let added = store.save_contact(&ContactEdit {
        name: "Digest".into(),
        addresses: vec!["digest@rustdigest.org".into()],
        ..Default::default()
    });
    assert!(added.is_err());
    assert_eq!(store.contacts().unwrap().len(), 18, "17, and me");

    // An address that never wrote, added and taken off again, is just gone.
    let mut edit = edit_of(&jana);
    edit.addresses.push("jana@nowhere.example".into());
    store.save_contact(&edit).unwrap();
    store.save_contact(&edit_of(&jana)).unwrap();
    assert_eq!(store.contact_of("jana@nowhere.example").unwrap(), None);
}

#[test]
fn contacts_merged_are_the_first_with_all_their_addresses_and_mail() {
    let store = sample_store();
    let jana = contact_of(&store, "jana.novakova@zoznam.sk");
    let digest = contact_of(&store, "digest@rustdigest.org");
    let kevin = contact_of(&store, "kevin@growthloop-mail.com");
    let issue = store.contact_emails_after(digest.id, None, 10).unwrap()[0].id;
    let pitch = store.contact_emails_after(kevin.id, None, 10).unwrap()[0].id;
    assert_eq!(place(&store, issue), Mailbox::News);
    assert_eq!(place(&store, pitch), Mailbox::Blocked);
    let mut edit = edit_of(&digest);
    edit.picture = PictureEdit::Set(vec![1, 2, 3]);
    edit.company = "Rust Digest Ltd.".into();
    store.save_contact(&edit).unwrap();

    // One alone, or none, is nothing to merge.
    assert!(store.merge_contacts(&[jana.id]).is_err());
    assert!(store.merge_contacts(&[jana.id, jana.id]).is_err());
    assert!(store.merge_contacts(&[]).is_err());

    // Into Jana, the first: her name and her addresses first, the others' after hers in
    // their order, and what she has none of (a picture, a company) theirs.
    let into = store
        .merge_contacts(&[jana.id, digest.id, kevin.id])
        .unwrap();
    assert_eq!(into, jana.id);
    let merged = store.contact(jana.id).unwrap().unwrap();
    assert_eq!(merged.name, jana.name);
    assert_eq!(
        merged.addresses,
        [
            "jana.novakova@zoznam.sk",
            "digest@rustdigest.org",
            "kevin@growthloop-mail.com"
        ]
    );
    assert_eq!(merged.company, "Rust Digest Ltd.");
    assert_eq!(store.contact_picture(jana.id).unwrap(), Some(vec![1, 2, 3]));
    assert!(merged.approved && !merged.news && !merged.blocked);
    let first_seen = [&jana, &digest, &kevin]
        .iter()
        .filter_map(|contact| contact.first_seen_at)
        .min();
    assert_eq!(merged.first_seen_at, first_seen);
    // The others are gone.
    assert_eq!(store.contact(digest.id).unwrap(), None);
    assert_eq!(store.contact(kevin.id).unwrap(), None);
    assert!(!(store.contacts().unwrap().iter()).any(|c| c.id == digest.id || c.id == kevin.id));
    // Their mail is hers, filed as hers is: out of News and Blocked, into Sort through.
    assert_eq!(place(&store, issue), Mailbox::Inbox);
    assert_eq!(place(&store, pitch), Mailbox::Inbox);
    assert_eq!(
        store.contact_emails_after(jana.id, None, 10).unwrap().len(),
        4
    );
    let remote = store.remote_content(&store.email(pitch).unwrap().unwrap());
    assert_eq!(remote, RemoteContent::Allowed, "hers: known");
    // Their mail goes by her name.
    assert_eq!(store.email(issue).unwrap().unwrap().from.name, jana.name);

    // Taken off in the editor, an address that has written is a contact of its own again.
    let mut edit = edit_of(&merged);
    edit.addresses
        .retain(|address| address != "digest@rustdigest.org");
    store.save_contact(&edit).unwrap();
    let again = contact_of(&store, "digest@rustdigest.org");
    assert_ne!(again.id, jana.id);
    assert_eq!(again.name, "Rust Digest");
}

#[test]
fn a_contact_merged_into_one_with_no_name_names_it_and_takes_its_flags() {
    let store = sample_store();
    let nameless = store
        .save_contact(&ContactEdit {
            addresses: vec!["someone@example.org".into()],
            ..Default::default()
        })
        .unwrap();
    let digest = contact_of(&store, "digest@rustdigest.org");
    let issue = store.contact_emails_after(digest.id, None, 10).unwrap()[0].id;
    store.merge_contacts(&[nameless, digest.id]).unwrap();
    let merged = store.contact(nameless).unwrap().unwrap();
    assert_eq!(merged.name, "Rust Digest");
    assert_eq!(merged.first_address(), "someone@example.org");
    // Known, not in the news (the first's): Rust Digest's issue out of News.
    assert!(merged.approved && !merged.news);
    assert_eq!(place(&store, issue), Mailbox::Inbox);
}

#[test]
fn a_contact_added_by_hand_is_known_and_has_no_mail_yet() {
    let store = sample_store();
    let id = store
        .save_contact(&ContactEdit {
            id: None,
            name: "Zuzana".into(),
            addresses: vec!["zuzana@example.sk".into()],
            ..Default::default()
        })
        .unwrap();
    let zuzana = store.contact(id).unwrap().unwrap();
    assert_eq!(zuzana.status(), ContactStatus::Known);
    assert_eq!(zuzana.first_seen_at, None);
    assert!(store.contact_emails_after(id, None, 10).unwrap().is_empty());
    assert_eq!(store.contacts().unwrap().last().unwrap().id, id, "Z, last");
    // Her first message: from someone known.
    store
        .insert_incoming(&incoming("zuzana@example.sk", "Ahoj", "Text", 1))
        .unwrap();
    let first = store.contact_emails_after(id, None, 10).unwrap()[0].id;
    assert_eq!(place(&store, first), Mailbox::Inbox);
    assert!(store.contact(id).unwrap().unwrap().first_seen_at.is_some());
    let error = store
        .save_contact(&ContactEdit {
            id: None,
            name: "Nobody".into(),
            addresses: Vec::new(),
            ..Default::default()
        })
        .unwrap_err();
    assert_eq!(error.to_string(), "A contact needs an address.");
}

#[test]
fn each_group_of_contacts_counts_those_its_list_shows() {
    let store = sample_store();
    let counts = |store: &Store| {
        ContactStatus::DRAWERS.map(|group| {
            let listed = store.contacts().unwrap();
            // Me in Approved, but not counted.
            let listed = (listed.iter())
                .filter(|c| c.status() == group && !c.me)
                .count();
            let counted = store.contacts_in(group).unwrap();
            assert_eq!(counted, listed, "{group:?}");
            counted
        })
    };
    let [known, new, blocked, spammers] = counts(&store);
    assert!(known > 0 && new > 0 && blocked > 0 && spammers > 0);
    // Blocking a known one: one fewer known, one more blocked.
    let jana = id_of(&store, "jana.novakova@zoznam.sk");
    store.set_sender_blocked(jana, true).unwrap();
    assert_eq!(counts(&store), [known - 1, new, blocked + 1, spammers]);
    // A new sender made a spammer: one fewer new sender, one more spammer; approved, known.
    let new_sender = (store.contacts().unwrap().into_iter())
        .find(|contact| contact.status() == ContactStatus::New)
        .unwrap()
        .id;
    store.set_sender_spam(new_sender, true).unwrap();
    assert_eq!(
        counts(&store),
        [known - 1, new - 1, blocked + 1, spammers + 1]
    );
    store.set_sender_approved(new_sender, true).unwrap();
    assert_eq!(counts(&store), [known, new - 1, blocked + 1, spammers]);
    assert!(!store.contact(new_sender).unwrap().unwrap().spam);
}

#[test]
fn a_contacts_picture_is_saved_with_it_and_taken_off() {
    let store = sample_store();
    let jana = contact_of(&store, "jana.novakova@zoznam.sk");
    assert!(!jana.has_picture);
    assert_eq!(store.contact_picture(jana.id).unwrap(), None);
    let mut edit = edit_of(&jana);
    edit.picture = PictureEdit::Set(vec![1, 2, 3]);
    store.save_contact(&edit).unwrap();
    assert!(store.contact(jana.id).unwrap().unwrap().has_picture);
    assert_eq!(store.contact_picture(jana.id).unwrap(), Some(vec![1, 2, 3]));
    // Saved again without a change to it: it stays.
    store.save_contact(&edit_of(&jana)).unwrap();
    assert_eq!(store.contact_picture(jana.id).unwrap(), Some(vec![1, 2, 3]));
    let mut edit = edit_of(&jana);
    edit.picture = PictureEdit::Remove;
    store.save_contact(&edit).unwrap();
    assert!(!store.contact(jana.id).unwrap().unwrap().has_picture);
    assert_eq!(store.contact_picture(jana.id).unwrap(), None);
}

#[test]
fn a_drafts_bcc_is_kept_as_its_written_and_as_its_sent() {
    let store = Store::open_in_memory().unwrap();
    let mut draft = Draft {
        to: "a@x.com".into(),
        cc: String::new(),
        bcc: "Boss <boss@x.com>".into(),
        subject: "Plans".into(),
        body: "First go.".into(),
        rich: None,
        language: Language::EnglishUs,
        in_reply_to: None,
    };
    let id = store.save_draft(None, &draft, at(0)).unwrap();
    assert_eq!(store.email(id).unwrap().unwrap().bcc, "Boss <boss@x.com>");
    draft.bcc = "Boss <boss@x.com>, Eva <eva@x.com>".into();
    store.save_draft(Some(id), &draft, at(1)).unwrap();
    store.send_draft(id, "Me", at(2)).unwrap();
    let sent = store.email(id).unwrap().unwrap();
    assert_eq!(sent.role, Role::Sent);
    assert_eq!(sent.bcc, "Boss <boss@x.com>, Eva <eva@x.com>");
}

#[test]
fn a_version_11_database_gets_bcc_its_messages_with_none() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 11;",
            MIGRATIONS[..10].join(" ")
        ))
        .unwrap();
    connection
        .execute_batch(
            "INSERT INTO threads (id) VALUES (1);
             INSERT INTO emails (id, thread_id, role, seen, from_name, from_address,
                                 to_addresses, cc_addresses, subject, body, received_at)
             VALUES (1, 1, 'draft', 1, 'Me', 'me@example.com', 'a@x.com', 'b@x.com',
                     'Plans', 'Hi', '2026-01-01T09:00:00.000Z');",
        )
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    let draft = store.email(EmailId(1)).unwrap().unwrap();
    assert_eq!((draft.cc.as_str(), draft.bcc.as_str()), ("b@x.com", ""));
}

#[test]
fn a_contacts_company_is_kept_as_its_written_and_taken_off_empty() {
    let store = sample_store();
    let jana = contact_of(&store, "jana.novakova@zoznam.sk");
    assert_eq!(jana.company, "", "none, as she wrote");
    let mut edit = edit_of(&jana);
    edit.company = "  Acme s.r.o. ".into();
    store.save_contact(&edit).unwrap();
    let jana = store.contact(jana.id).unwrap().unwrap();
    assert_eq!(jana.company, "Acme s.r.o.", "trimmed");
    assert!(crate::contacts::matches(&jana, "acme"), "found by it");
    edit.company = String::new();
    store.save_contact(&edit).unwrap();
    assert_eq!(store.contact(jana.id).unwrap().unwrap().company, "");
    let id = store
        .save_contact(&ContactEdit {
            id: None,
            name: "Zuzana".into(),
            company: "Example".into(),
            addresses: vec!["zuzana@example.sk".into()],
            ..Default::default()
        })
        .unwrap();
    assert_eq!(store.contact(id).unwrap().unwrap().company, "Example");
}

#[test]
fn a_blocked_senders_mail_is_all_in_blocked_and_goes_back_where_it_was_as_theyre_let_in() {
    let store = Store::open_in_memory().unwrap();
    let address = "offers@spammy.biz";
    let mail = |subject: &'static str, minutes| {
        store
            .insert_incoming(&incoming(address, subject, "", minutes))
            .unwrap()
    };
    let (inbox, archived, later, junk, trashed) = (
        mail("Deal", 0),
        mail("Old deal", 1),
        mail("Coupon", 2),
        mail("Win", 3),
        mail("Gone", 4),
    );
    for (id, mailbox) in [
        (archived, Mailbox::Archive),
        (later, Mailbox::Later),
        (junk, Mailbox::Junk),
        (trashed, Mailbox::Trash),
    ] {
        move_thread(&store, id, mailbox);
    }
    // Someone else's thread in the archive, with one of theirs in it: held out of it.
    let friend = store
        .insert_incoming(&incoming("friend@x.com", "Lunch", "", 5))
        .unwrap();
    let theirs_in_it = store
        .insert_incoming(&Incoming {
            thread: Some(thread_of(&store, friend)),
            ..incoming(address, "Re: Lunch", "", 6)
        })
        .unwrap();
    assert_eq!(thread_of(&store, theirs_in_it), thread_of(&store, friend));
    move_thread(&store, friend, Mailbox::Archive);
    // And another's, where they write again while they're blocked.
    let other = store
        .insert_incoming(&incoming("other@x.com", "Trip", "", 5))
        .unwrap();
    let first_in_other = store
        .insert_incoming(&Incoming {
            thread: Some(thread_of(&store, other)),
            ..incoming(address, "Re: Trip", "", 6)
        })
        .unwrap();
    move_thread(&store, other, Mailbox::Archive);

    // Blocked: all of it in Blocked, from every drawer but the Trash, each thread remembering
    // where it goes back to; theirs held out of the friend's, which stays in the archive.
    store
        .set_sender_blocked(id_of(&store, address), true)
        .unwrap();
    for id in [inbox, archived, later, junk, theirs_in_it] {
        assert_eq!(place(&store, id), Mailbox::Blocked, "{id}");
    }
    assert_eq!(place(&store, trashed), Mailbox::Trash);
    assert_eq!(place(&store, friend), Mailbox::Archive);
    let blocked_from = |id| {
        store
            .thread_state(thread_of(&store, id))
            .unwrap()
            .unwrap()
            .blocked_from
    };
    assert_eq!(blocked_from(inbox), None);
    assert_eq!(blocked_from(archived), Some(Mailbox::Archive));
    assert_eq!(blocked_from(later), Some(Mailbox::Later));
    assert_eq!(blocked_from(junk), Some(Mailbox::Junk));
    assert!(
        store
            .emails(Mailbox::Archive, 10)
            .unwrap()
            .iter()
            .all(|email| email.from.email != address),
        "none of theirs in the archive"
    );

    // Their mail coming in goes there too, wherever it came: found in the archive, it goes back
    // there; new mail in a thread of theirs, to Sort through.
    let found = store
        .insert_incoming(&Incoming {
            mailbox: Mailbox::Archive,
            ..incoming(address, "Older deal", "", 7)
        })
        .unwrap();
    assert_eq!(place(&store, found), Mailbox::Blocked);
    assert_eq!(blocked_from(found), Some(Mailbox::Archive));
    let new = store
        .insert_incoming(&Incoming {
            thread: Some(thread_of(&store, archived)),
            ..incoming(address, "Re: Old deal", "", 8)
        })
        .unwrap();
    assert_eq!(thread_of(&store, new), thread_of(&store, archived));
    assert_eq!(blocked_from(archived), None);
    let waiting = store
        .insert_incoming(&Incoming {
            thread: Some(thread_of(&store, later)),
            ..incoming(address, "Re: Coupon", "", 9)
        })
        .unwrap();
    assert_eq!(place(&store, waiting), Mailbox::Blocked);
    assert_eq!(blocked_from(later), Some(Mailbox::Later));
    let again_in_other = store
        .insert_incoming(&Incoming {
            thread: Some(thread_of(&store, other)),
            ..incoming(address, "Re: Re: Trip", "", 10)
        })
        .unwrap();
    assert_eq!(
        thread_of(&store, again_in_other),
        thread_of(&store, first_in_other),
        "held out with what of theirs is held out of it"
    );
    assert_eq!(place(&store, other), Mailbox::Archive);

    // Let in: each back where it was, new mail to Sort through, theirs back in the friend's.
    store
        .set_sender_blocked(id_of(&store, address), false)
        .unwrap();
    assert_eq!(place(&store, inbox), Mailbox::Inbox);
    assert_eq!(
        place(&store, archived),
        Mailbox::Inbox,
        "new mail came in it"
    );
    assert_eq!(place(&store, found), Mailbox::Archive);
    assert_eq!(place(&store, later), Mailbox::Later);
    assert_eq!(place(&store, junk), Mailbox::Junk);
    assert_eq!(place(&store, trashed), Mailbox::Trash);
    assert_eq!(thread_of(&store, theirs_in_it), thread_of(&store, friend));
    assert_eq!(
        place(&store, theirs_in_it),
        Mailbox::Archive,
        "read already"
    );
    assert_eq!(thread_of(&store, again_in_other), thread_of(&store, other));
    assert_eq!(place(&store, other), Mailbox::Inbox, "new mail came in it");
    assert_eq!(store.count(Mailbox::Blocked).unwrap(), 0);
}

#[test]
fn where_a_blocked_senders_thread_goes_back_to() {
    use Mailbox::*;
    // Found where it is, new: back there (the archive, Get back to, Spam), or Sort through.
    assert_eq!(unblocked_place(None, Archive), Some(Archive));
    assert_eq!(unblocked_place(None, Later), Some(Later));
    assert_eq!(unblocked_place(None, Junk), Some(Junk));
    assert_eq!(unblocked_place(None, Inbox), None);
    assert_eq!(unblocked_place(None, News), None);
    // New mail in a thread: as it would have gone, but for being blocked.
    assert_eq!(unblocked_place(Some(Archive), Inbox), None);
    assert_eq!(unblocked_place(Some(Later), Inbox), Some(Later));
    assert_eq!(unblocked_place(Some(Junk), Inbox), Some(Junk));
    assert_eq!(unblocked_place(Some(Trash), Inbox), None);
    assert_eq!(unblocked_place(Some(Archive), Archive), Some(Archive));
}

#[test]
fn a_version_13_database_has_no_thread_waiting_to_go_back_from_blocked() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 13;",
            MIGRATIONS[..12].join(" ")
        ))
        .unwrap();
    connection
        .execute_batch("INSERT INTO threads (id, mailbox) VALUES (1, 'blocked');")
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    assert_eq!(
        store.thread_state(ThreadId(1)).unwrap(),
        Some(ThreadState::at(Mailbox::Blocked))
    );
}

#[test]
fn a_version_12_database_gets_its_contacts_no_company() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 12;",
            MIGRATIONS[..11].join(" ")
        ))
        .unwrap();
    connection
        .execute_batch(
            "INSERT INTO contacts (id, name, approved) VALUES (1, 'Jana', 1);
             INSERT INTO contact_addresses (address, contact_id) VALUES ('jana@example.sk', 1);",
        )
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    let jana = store.contact(ContactId(1)).unwrap().unwrap();
    assert_eq!((jana.name.as_str(), jana.company.as_str()), ("Jana", ""));
}

#[test]
fn the_known_contacts_whose_mail_came_most_come_first() {
    let store = Store::open_in_memory().unwrap();
    let mut minutes = 0;
    let mut write = |from: &str, times: usize| {
        for _ in 0..times {
            minutes += 1;
            store
                .insert_incoming(&incoming(from, "Hello", "Text", minutes))
                .unwrap();
        }
    };
    write("one@example.sk", 1);
    write("three@example.sk", 3);
    write("two@example.sk", 2);
    write("news@example.sk", 5);
    write("blocked@example.sk", 5);
    write("new@example.sk", 5);
    for address in ["one@example.sk", "two@example.sk", "three@example.sk"] {
        store
            .set_sender_flags(id_of(&store, address), true, false, false)
            .unwrap();
    }
    store
        .set_sender_flags(id_of(&store, "news@example.sk"), true, true, false)
        .unwrap();
    store
        .set_sender_flags(id_of(&store, "blocked@example.sk"), false, false, true)
        .unwrap();
    let zuzana = store
        .save_contact(&ContactEdit {
            id: None,
            name: "Zuzana".into(),
            addresses: vec!["zuzana@example.sk".into()],
            ..Default::default()
        })
        .unwrap();
    let id = |address: &str| store.contact_of(address).unwrap().unwrap();
    assert_eq!(
        store.known_contacts_by_mail().unwrap(),
        vec![
            id("three@example.sk"),
            id("two@example.sk"),
            id("one@example.sk"),
            zuzana,
        ],
        "known contacts only (not in the news, blocked or new), most mail first, none last"
    );
}

#[test]
fn every_contact_has_a_face_of_its_own() {
    let store = sample_store();
    let faces: Vec<(i64, Option<i64>, Option<i64>)> = store
        .connection
        .prepare("SELECT id, face_background, face_shirt FROM contacts")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert!(faces.len() > 10);
    let mut seen = std::collections::HashSet::new();
    for (id, background, shirt) in &faces {
        let face = (background.expect("a face"), shirt.expect("a face"));
        assert!(seen.insert(face), "contact {id}'s face is someone else's");
    }
    // Theirs in the sequence, each by their id.
    let jana = contact_of(&store, "jana.novakova@zoznam.sk");
    let face = store.contact_face(jana.id).unwrap().unwrap();
    assert_eq!(face, crate::faces::Face::candidate(jana.id.0, 0));
    // Added by hand, or split off another: a face too, someone else's never.
    let zuzana = store
        .save_contact(&ContactEdit {
            id: None,
            name: "Zuzana".into(),
            addresses: vec!["zuzana@example.sk".into()],
            ..Default::default()
        })
        .unwrap();
    assert!(store.contact_face(zuzana).unwrap().is_some());
    let digest = contact_of(&store, "digest@rustdigest.org").id;
    store.merge_contacts(&[jana.id, digest]).unwrap();
    store.save_contact(&edit_of(&jana)).unwrap();
    let digest = store.contact_of("digest@rustdigest.org").unwrap().unwrap();
    let digest_face = store.contact_face(digest).unwrap().unwrap();
    assert_ne!(digest_face, face, "split off Jana: a face of its own again");
    // Two can't have the same: the database refuses it.
    let same = store.connection.execute(
        "UPDATE contacts SET face_background = ?2, face_shirt = ?3 WHERE id = ?1",
        params![zuzana, face.background, face.shirt],
    );
    assert!(same.is_err());
}

#[test]
fn a_face_taken_goes_to_the_next_one_tried() {
    let store = Store::open_in_memory().unwrap();
    let first = store
        .save_contact(&ContactEdit {
            id: None,
            name: "First".into(),
            addresses: vec!["first@example.sk".into()],
            ..Default::default()
        })
        .unwrap();
    // The next contact's face in the sequence, taken by the first.
    let next = ContactId(first.0 + 1);
    let theirs = crate::faces::Face::candidate(next.0, 0);
    store
        .connection
        .execute(
            "UPDATE contacts SET face_background = ?2, face_shirt = ?3 WHERE id = ?1",
            params![first, theirs.background, theirs.shirt],
        )
        .unwrap();
    let second = store
        .save_contact(&ContactEdit {
            id: None,
            name: "Second".into(),
            addresses: vec!["second@example.sk".into()],
            ..Default::default()
        })
        .unwrap();
    assert_eq!(second, next);
    assert_eq!(
        store.contact_face(second).unwrap(),
        Some(crate::faces::Face::candidate(next.0, 1))
    );
}

#[test]
fn a_version_15_database_names_the_address_each_message_came_from() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 15;",
            MIGRATIONS[..14].join(" ")
        ))
        .unwrap();
    connection
        .execute_batch(
            "INSERT INTO contacts (id, name, approved) VALUES (1, 'Jana', 1), (2, 'Peter', 0);
             INSERT INTO contact_addresses (address, contact_id, position)
             VALUES ('jana@work.example', 1, 1), ('jana@example.sk', 1, 0),
                    ('peter@example.sk', 2, 0);
             INSERT INTO threads (id, mailbox) VALUES (1, 'inbox'), (2, 'inbox'), (3, NULL);
             INSERT INTO emails (id, thread_id, role, from_name, from_address, received_at)
             VALUES (1, 1, 'received', 'Jana', 'Jana@Example.SK', '2026-01-01T10:00:00Z'),
                    (2, 1, 'received', 'Jana', 'jana@work.example', '2026-01-02T10:00:00Z'),
                    (3, 2, 'received', 'Peter', ' peter@example.sk', '2026-01-03T10:00:00Z'),
                    (4, 3, 'sent', 'Me', 'me@example.com', '2026-01-04T10:00:00Z');",
        )
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    let sender = |id: i64| store.sender_of(EmailId(id)).unwrap();
    // Each from its address, ignoring case and spaces; that address's contact its sender.
    let jana = sender(1).unwrap();
    assert_eq!(
        (jana.address.as_str(), jana.contact_id),
        ("jana@example.sk", ContactId(1))
    );
    let work = sender(2).unwrap();
    assert_eq!(
        (work.address.as_str(), work.contact_id),
        ("jana@work.example", ContactId(1))
    );
    assert_ne!(work.address_id, jana.address_id);
    assert_eq!(sender(3).unwrap().contact_id, ContactId(2));
    assert_eq!(sender(4), None, "mine is from no contact");
    assert!(store.is_senders_thread(ThreadId(1), ContactId(1)).unwrap());
    // Her addresses as they were, in their order.
    let addresses = store.contact(ContactId(1)).unwrap().unwrap().addresses;
    assert_eq!(addresses, ["jana@example.sk", "jana@work.example"]);
    let views: i64 = store
        .connection
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 'senders'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(views, 0, "the senders view is gone");
}

#[test]
fn the_database_keeps_an_address_one_contacts_and_its_mail_with_it() {
    let store = sample_store();
    let count = |sql: &str| -> i64 {
        store
            .connection
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    };
    // Every message that came in names its address; mine names none.
    assert_eq!(
        count(
            "SELECT count(*) FROM emails
             WHERE (role = 'received') != (from_address_id IS NOT NULL)"
        ),
        0
    );
    let jana = id_of(&store, "jana.novakova@zoznam.sk");
    let digest = id_of(&store, "digest@rustdigest.org");
    // Another contact can't have her address, in any case.
    let theirs = store.connection.execute(
        "INSERT INTO contact_addresses (address, contact_id) VALUES ('Jana.Novakova@Zoznam.sk', ?1)",
        [digest],
    );
    assert!(theirs.is_err());
    // An address mail came from can't go: its mail names it.
    let gone = store.connection.execute(
        "DELETE FROM contact_addresses WHERE address = 'jana.novakova@zoznam.sk'",
        [],
    );
    assert!(gone.is_err());
    assert_eq!(
        store.contact_of("jana.novakova@zoznam.sk").unwrap(),
        Some(jana)
    );
    // Merged, then split off again: the issue goes with its address, to Jana and back out.
    let issue = store.contact_emails_after(digest, None, 10).unwrap()[0].id;
    let address = store.sender_of(issue).unwrap().unwrap().address_id;
    store.merge_contacts(&[jana, digest]).unwrap();
    let merged = store.sender_of(issue).unwrap().unwrap();
    assert_eq!((merged.address_id, merged.contact_id), (address, jana));
    let jana_contact = store.contact(jana).unwrap().unwrap();
    store
        .save_contact(&ContactEdit {
            addresses: vec!["jana.novakova@zoznam.sk".into()],
            ..edit_of(&jana_contact)
        })
        .unwrap();
    let split = store.sender_of(issue).unwrap().unwrap();
    assert_eq!(split.address_id, address);
    assert_ne!(split.contact_id, jana);
    assert_eq!(
        store.contact_of("digest@rustdigest.org").unwrap(),
        Some(split.contact_id)
    );
}

#[test]
fn a_version_14_database_gets_a_face_for_each_contact() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 14;",
            MIGRATIONS[..13].join(" ")
        ))
        .unwrap();
    connection
        .execute_batch(
            "INSERT INTO contacts (id, name, approved) VALUES (1, 'Jana', 1), (2, 'Peter', 1);
             INSERT INTO contact_addresses (address, contact_id)
             VALUES ('jana@example.sk', 1), ('peter@example.sk', 2);",
        )
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    let jana = store.contact_face(ContactId(1)).unwrap().unwrap();
    let peter = store.contact_face(ContactId(2)).unwrap().unwrap();
    assert_eq!(jana, crate::faces::Face::candidate(1, 0));
    assert_ne!(jana, peter);
}

#[test]
fn unwinding_rolls_back_the_current_transaction_or_savepoint() {
    let store = Store::open_in_memory().unwrap();
    let interrupted = || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            store.in_transaction::<()>(|store| {
                store.set_setting("test", "partial")?;
                panic!("interrupted");
            })
        }));
        assert!(result.is_err());
    };
    interrupted();
    assert!(store.connection.is_autocommit());
    assert_eq!(store.setting("test").unwrap(), None);
    store
        .in_transaction(|store| {
            store.set_setting("test", "outer")?;
            interrupted();
            Ok(())
        })
        .unwrap();
    assert_eq!(store.setting("test").unwrap().as_deref(), Some("outer"));
}

#[test]
fn version_16_keeps_attachments_and_queue_order_and_never_recycles_their_ids() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 16;
         INSERT INTO threads (id, mailbox) VALUES (1, 'inbox');
         INSERT INTO emails (id, thread_id, role, received_at)
         VALUES (1, 1, 'received', '2026-01-01T10:00:00Z');
         INSERT INTO attachments (id, email_id, name, mime_type, size, blob_id, path, content_id)
         VALUES (42, 1, 'logo.png', 'image/png', 123, 'B1', 'cache', 'cid1');
         INSERT INTO pending_changes (id, email_id, change, created_at)
         VALUES (15, 1, 'seen=1', '2026-01-01T10:00:00Z'),
                (17, 1, 'seen=0', '2026-01-01T10:00:00Z');",
            MIGRATIONS[..15].join(" ")
        ))
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    let id = EmailId(1);
    let attachment = store.attachment(42).unwrap().unwrap();
    assert_eq!(attachment.content_id.as_deref(), Some("cid1"));
    assert_eq!(attachment.path, Some("cache".into()));
    assert_eq!(attachment.blob_id.as_deref(), Some("B1"));
    assert_eq!(store.pending_changes(id).unwrap(), ["seen=1", "seen=0"]);
    store
        .connection
        .execute_batch("DELETE FROM attachments; DELETE FROM pending_changes;")
        .unwrap();
    assert!(
        store
            .add_attachment(id, "new", "text/plain", 5, None)
            .unwrap()
            > 42
    );
    assert!(
        store
            .add_attachment(id, "huge", "text/plain", u64::MAX, None)
            .is_err()
    );
    store.set_seen(id, true).unwrap();
    assert!(store.connection.last_insert_rowid() > 17);
}

#[test]
fn arriving_mail_queues_only_filing_differences_and_keeps_its_server_id() {
    let store = Store::open_in_memory().unwrap();
    let first = store
        .insert_incoming(&incoming("ŽOFA@example.com", "First", "", 0))
        .unwrap();
    let sender = id_of(&store, "žofa@example.com");
    store.set_sender_news(sender, true).unwrap();
    let next = store
        .insert_incoming(&Incoming {
            jmap_id: Some("M99".parse().unwrap()),
            ..incoming("Žofa@example.com", "Next", "", 1)
        })
        .unwrap();
    assert_eq!(store.pending_changes(next).unwrap(), ["mailbox=news"]);
    let thread = thread_of(&store, first);
    store
        .set_thread_state(thread, ThreadState::at(Mailbox::ReadLater))
        .unwrap();
    let reply = store
        .insert_incoming(&Incoming {
            thread: Some(thread),
            ..incoming("a@example.com", "Reply", "", 2)
        })
        .unwrap();
    assert_eq!(
        store.pending_changes(reply).unwrap(),
        ["mailbox=read_later"]
    );
    assert_eq!(
        store.emails_after(Mailbox::ReadLater, None, 10).unwrap()[0].thread_size,
        2
    );
    // A duplicate must also roll back changes to an existing thread and contact.
    assert!(
        store
            .insert_incoming(&Incoming {
                jmap_id: Some("M99".parse().unwrap()),
                thread: Some(thread_of(&store, next)),
                ..incoming("new@example.com", "Duplicate", "", 3)
            })
            .is_err()
    );
    assert_eq!(store.contact_of("new@example.com").unwrap(), None);
    assert_eq!(place(&store, next), Mailbox::News);
    move_thread(&store, next, Mailbox::Trash);
    store.destroy_trash(Purge::All).unwrap();
    assert_eq!(store.pending_changes(next).unwrap(), ["destroy=M99"]);
}

#[test]
fn an_imported_draft_restores_its_original_attachments_headers_and_pending_edits() {
    let store = Store::open_in_memory().unwrap();
    let id = store
        .insert_incoming(&Incoming {
            mailbox: Mailbox::Drafts,
            jmap_id: Some("D1".parse().unwrap()),
            bcc: "b@example.com",
            html: "<b>hi</b>",
            message_id: Some("<draft@example.com>"),
            references: "<parent@example.com>",
            ..incoming("me@example.com", "Draft", "", 0)
        })
        .unwrap();
    let file = store
        .add_attachment(id, "a.txt", "text/plain", 10, Some("B1"))
        .unwrap();
    store.set_content_id(file, "inline").unwrap();
    store.set_seen(id, true).unwrap();
    let before = store.email(id).unwrap();
    let gone = store.delete_draft(id).unwrap().unwrap();
    assert_eq!(store.pending_changes(id).unwrap(), ["destroy=D1"]);
    store.restore_draft(&gone).unwrap();
    assert_eq!(store.email(id).unwrap(), before);
    assert_eq!(store.html(id).unwrap().as_deref(), Some("<b>hi</b>"));
    assert_eq!(store.pending_changes(id).unwrap(), ["seen=1", "draft"]);
    let mut edit = Draft {
        to: "a@example.com".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Edited".into(),
        body: "hi".into(),
        rich: None,
        language: Language::EnglishUs,
        in_reply_to: None,
    };
    store.save_draft(Some(id), &edit, at(1)).unwrap();
    assert_eq!(store.html(id).unwrap(), None);
    edit.subject.push_str("\r\nBcc: extra@example.com");
    store.save_draft(Some(id), &edit, at(2)).unwrap();
    assert!(store.send_draft(id, "", at(3)).is_err());
    assert_eq!(store.pending_changes(id).unwrap(), ["seen=1", "draft"]);
    edit.subject = "Safe".into();
    edit.bcc = "broken@@example.com".into();
    store.save_draft(Some(id), &edit, at(4)).unwrap();
    assert!(store.send_draft(id, "", at(5)).is_err());
    assert_eq!(store.pending_changes(id).unwrap(), ["seen=1", "draft"]);
    edit.bcc.clear();
    store.save_draft(Some(id), &edit, at(4)).unwrap();
    store.send_draft(id, "", at(5)).unwrap();
    assert_eq!(store.pending_changes(id).unwrap(), ["seen=1", "send"]);
    assert_eq!(
        store
            .connection
            .query_row(
                "SELECT references_header FROM emails WHERE id = ?1",
                [id],
                |row| row.get::<_, String>(0)
            )
            .unwrap(),
        "<parent@example.com>"
    );
}

#[test]
fn incoming_mail_cannot_name_my_identity_or_supply_multiple_from_addresses() {
    let store = Store::open_in_memory().unwrap();
    let me = Address::new("", "me@example.com");
    store.set_identity(&me).unwrap();
    let id = store
        .insert_incoming(&Incoming {
            from: Address::new("Forged", &me.email),
            ..incoming("", "Hello", "", 0)
        })
        .unwrap();
    assert_eq!(store.identity().unwrap(), me);
    assert_eq!(
        store.remote_content(&store.email(id).unwrap().unwrap()),
        RemoteContent::Blocked
    );
    for bad in [
        "a@example.com,b@example.com",
        "a@example.com\nb@example.com",
    ] {
        let id = store.insert_incoming(&incoming(bad, "", "", 1)).unwrap();
        assert_eq!(
            store.remote_content(&store.email(id).unwrap().unwrap()),
            RemoteContent::Blocked
        );
        assert_eq!(store.contact_of(bad).unwrap(), None);
    }
}

#[test]
fn server_ids_follow_the_jmap_id_alphabet_and_octet_limit() {
    for id in ["M_0-a", &"Z".repeat(255)] {
        assert_eq!(id.parse::<JmapEmailId>().unwrap().to_string(), id);
    }
    for id in ["", "a b", "a/b", "bé", "x=", &"x".repeat(256)] {
        assert!(id.parse::<JmapEmailId>().is_err());
        assert!(format!("destroy={id}").parse::<Change>().is_err());
    }
}

#[test]
fn version_21_pending_deletes_prevent_reimport_until_acknowledged() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 21;
         INSERT INTO pending_changes (email_id, change, created_at)
         VALUES (1, 'destroy=M1', '2026-01-01T10:00:00Z');",
            MIGRATIONS[..20].join(" ")
        ))
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    let message = Incoming {
        jmap_id: Some("M1".parse().unwrap()),
        ..incoming("a@example.com", "Deleted", "", 0)
    };
    assert!(store.insert_incoming(&message).is_err());
    assert!(store.is_empty().unwrap());
    assert_eq!(store.contact_of("a@example.com").unwrap(), None);
    assert_eq!(store.pending_changes(EmailId(1)).unwrap(), ["destroy=M1"]);
    store
        .connection
        .execute("DELETE FROM pending_changes WHERE email_id = 1", [])
        .unwrap();
    store.insert_incoming(&message).unwrap();
}

#[test]
fn joining_a_kept_thread_queues_the_final_mailbox_and_drafts_stay_alone() {
    let store = Store::open_in_memory().unwrap();
    let first = store
        .insert_incoming(&incoming("a@example.com", "First", "", 0))
        .unwrap();
    move_thread(&store, first, Mailbox::Later);
    let thread = thread_of(&store, first);
    let reply = store
        .insert_incoming(&incoming("b@example.com", "Reply", "", 1))
        .unwrap();
    store.join_thread(reply, thread).unwrap();
    assert_eq!(place(&store, reply), Mailbox::Later);
    assert_eq!(store.pending_changes(reply).unwrap(), ["mailbox=later"]);
    let draft = store
        .insert_incoming(&Incoming {
            mailbox: Mailbox::Drafts,
            ..incoming("me@example.com", "Draft", "", 2)
        })
        .unwrap();
    let own = thread_of(&store, draft);
    assert!(store.join_thread(draft, thread).is_err());
    assert!(store.join_thread(reply, own).is_err());
    assert!(
        store
            .insert_incoming(&Incoming {
                thread: Some(own),
                ..incoming("a@example.com", "Reply", "", 3)
            })
            .is_err()
    );
    let other = store
        .insert_incoming(&incoming("a@example.com", "Other", "", 4))
        .unwrap();
    let before = thread_of(&store, other);
    assert!(store.move_emails(&[other, draft], thread).is_err());
    assert_eq!(thread_of(&store, other), before);
    assert!(store.pending_changes(other).unwrap().is_empty());
    assert_eq!(thread_of(&store, draft), own);
    assert_eq!(store.thread_emails(own).unwrap().len(), 1);
}

#[test]
fn late_acknowledgements_cannot_clear_replacement_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    let store = Store::open(&path).unwrap();
    let sync = Store::open(&path).unwrap();
    let id = store
        .insert_incoming(&incoming("a@example.com", "Hi", "", 0))
        .unwrap();
    store.set_seen(id, true).unwrap();
    move_thread(&store, id, Mailbox::Archive);
    let through: i64 = sync
        .connection
        .query_row(
            "SELECT max(id) FROM pending_changes WHERE email_id = ?1",
            [id],
            |row| row.get(0),
        )
        .unwrap();
    store
        .in_transaction(|store| {
            store.set_seen(id, false)?;
            store.set_thread_state(thread_of(store, id), ThreadState::at(Mailbox::Inbox))?;
            // A reader sees the previous committed state throughout this write.
            assert_eq!(place(&sync, id), Mailbox::Archive);
            assert_eq!(sync.pending_changes(id)?, ["seen=1", "mailbox=archive"]);
            Ok(())
        })
        .unwrap();
    assert_eq!(
        sync.connection
            .execute(
                "DELETE FROM pending_changes WHERE email_id = ?1 AND id <= ?2",
                params![id, through]
            )
            .unwrap(),
        0
    );
    assert_eq!(place(&sync, id), Mailbox::Inbox);
    assert_eq!(
        sync.pending_changes(id).unwrap(),
        ["seen=0", "mailbox=inbox"]
    );
}

#[test]
fn connecting_an_account_replaces_the_mail_here_and_keeps_me_and_my_settings() {
    let store = sample_store();
    let sample = store.mail_here().unwrap();
    assert!(sample.messages > 0 && sample.contacts > 0, "{sample:?}");
    let last = store
        .insert_incoming(&incoming("a@example.org", "Last", "", 0))
        .unwrap();
    store.set_seen(last, true).unwrap();
    assert!(store.pending_count().unwrap() > 0);
    store
        .set_language_rule("example.org", Language::Slovak)
        .unwrap();
    store.set_signature(Language::EnglishUs, "--\nMe").unwrap();
    store.set_setting("theme", "dark").unwrap();
    let me = store.me().unwrap().unwrap();
    let account = SyncAccount::new("https://api.example.com/ ", " me@example.com");
    assert!(store.set_sync_account(&account).is_err(), "mail of its own");

    store.replace_account(&account).unwrap();
    assert_eq!(store.mail_here().unwrap(), MailHere::default());
    assert!(store.mail_here().unwrap().is_empty());
    assert_eq!(store.count(Mailbox::Inbox).unwrap(), 0);
    let kept = SyncAccount::new("https://api.example.com", "me@example.com");
    assert_eq!(store.sync_account().unwrap(), Some(kept.clone()));
    assert_eq!(store.me().unwrap().unwrap(), me, "my card");
    assert!(store.contact_of("a@example.org").unwrap().is_none());
    assert!(
        store
            .language_rules()
            .unwrap()
            .iter()
            .any(|rule| rule.pattern == "example.org")
    );
    assert_eq!(store.signature(Language::EnglishUs).unwrap(), "--\nMe");
    assert_eq!(store.setting("theme").unwrap().as_deref(), Some("dark"));
    let mapped: i64 = (store.connection)
        .query_row(
            "SELECT count(*) FROM mailboxes WHERE jmap_id IS NOT NULL",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(mapped, 0);
    // A message's id is never given to another.
    let next = store
        .insert_incoming(&incoming("b@example.org", "Next", "", 1))
        .unwrap();
    assert!(next.0 > last.0, "{next:?} after {last:?}");

    // Another account replaces this one's mail, and the sync's state with it.
    store.set_sync_value("email_state", "s1").unwrap();
    let other = SyncAccount::new("https://api.example.com", "other@example.com");
    assert!(store.set_sync_account(&other).is_err(), "syncs with me@");
    store.replace_account(&other).unwrap();
    assert_eq!(store.sync_account().unwrap(), Some(other));
    assert_eq!(store.sync_value("email_state").unwrap(), None);
    assert_eq!(store.mail_here().unwrap(), MailHere::default());
    assert!(
        store
            .replace_account(&SyncAccount::new("ftp://x", "a"))
            .is_err(),
        "a server checked as set_sync_account checks it"
    );
}

#[test]
fn a_version_24_database_asks_the_server_for_its_mails_headers() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 24;
             INSERT INTO sync_state (key, value) VALUES ('server', 'https://api.fastmail.com');
             INSERT INTO contacts (id, name, approved) VALUES (10, 'Jana', 1);
             INSERT INTO contact_addresses (id, address, contact_id, position)
             VALUES (10, 'jana@example.sk', 10, 0);
             INSERT INTO threads (id, mailbox) VALUES (1, 'inbox');
             INSERT INTO emails (id, thread_id, role, subject, received_at, from_address,
                                 from_address_id, jmap_id, dmarc_pass)
             VALUES (1, 1, 'received', 'Hi', '2026-01-01T10:00:00Z', 'jana@example.sk', 10,
                     'M2', NULL),
                    (2, 1, 'received', 'Note to self', '2026-01-01T09:00:00Z', 'me@example.com',
                     (SELECT id FROM contact_addresses WHERE address = 'me@example.com'), 'M1',
                     0);",
            MIGRATIONS[..23].join(" ")
        ))
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    let remote = |id: i64| store.remote_content(&store.email(EmailId(id)).unwrap().unwrap());
    // Nothing loads till their headers are here, mine or Jana's: either may be forged.
    assert_eq!(remote(2), RemoteContent::Blocked);
    assert_eq!(remote(1), RemoteContent::Blocked);
    // Asked for, mine first.
    assert_eq!(
        store.without_headers(10).unwrap(),
        [
            (EmailId(2), "M1".parse().unwrap()),
            (EmailId(1), "M2".parse().unwrap())
        ]
    );
    store
        .set_headers(
            EmailId(2),
            "Authentication-Results: phl-mx-02.messagingengine.com; dmarc=pass \
             header.from=example.com\r\n",
        )
        .unwrap();
    assert_eq!(remote(2), RemoteContent::Allowed);
    // Jana's was brought in from elsewhere: Fastmail has no word on it, and it loads.
    store.set_headers(EmailId(1), "Subject: Hi\r\n").unwrap();
    assert_eq!(remote(1), RemoteContent::Allowed);
}
