//! The sync against a real JMAP server: the local Stalwart (`script/stalwart`), as
//! test@example.com, its mail the fixtures in `script/jmap-mail/` (`script/stalwart seed test`)
//! before each test. They're ignored without one: `script/stalwart test` starts the server, then
//! runs them one at a time (they share the account), with WAVELOPE_JMAP_SERVER and the tokens
//! for test@ and friend@ (WAVELOPE_JMAP_TOKEN, WAVELOPE_JMAP_FRIEND_TOKEN).

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::AtomicI64;

use chrono::Utc;
use rusqlite::{Connection, params};
use serde_json::{Map, Value, json};

use super::backfill::{Backfill, Pass};
use super::fake::{BAD_BYTE, Fake};
use super::outgoing::{body_structure, identity_for};
use super::push::{PING, POLL, POLL_WITH_PUSH};
use super::*;
use crate::spelling::Language;
use crate::store::{Change, Draft, Purge, RemoteContent, ThreadState, Unsent};

struct Live {
    _dir: tempfile::TempDir,
    path: PathBuf,
    engine: Engine,
    /// The app's connection.
    store: Store,
    /// Another client: the server, as another app changes it.
    other: Client,
    token: String,
}

/// The server and the test account's token, if they're given (else the test is skipped).
fn server() -> Option<(String, String)> {
    let server = std::env::var("WAVELOPE_JMAP_SERVER").ok()?;
    let token = std::env::var("WAVELOPE_JMAP_TOKEN").ok()?;
    Some((server, token))
}

/// test@example.com with the fixtures' mail, and a database synced with it once, all its mail
/// brought in.
fn live() -> Option<Live> {
    let mut live = seeded()?;
    live.cycle();
    Some(live)
}

/// test@example.com with the fixtures' mail, and a new database that's to sync with it.
fn seeded() -> Option<Live> {
    let (server, token) = server()?;
    let status = Command::new("script/stalwart")
        .args(["seed", "test"])
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
        .status()
        .expect("script/stalwart");
    assert!(status.success(), "seeding test@example.com");
    Some(another(server, token))
}

/// A new database that's to sync with test@example.com, as it is: another Mac's.
fn another(server: String, token: String) -> Live {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    let store = Store::open(&path).unwrap();
    let account = SyncAccount {
        server: server.clone(),
        username: "test@example.com".into(),
    };
    store.set_sync_account(&account).unwrap();
    let (mut engine, _heard) = Engine::new(path.clone(), account, token.clone());
    engine.store = Some(Store::open(&path).unwrap());
    let other = Client::connect(&server, &token).unwrap();
    Live {
        _dir: dir,
        path,
        engine,
        store,
        other,
        token,
    }
}

impl Live {
    /// A pass of the sync, as a push or a poll starts one, then all of the server's mail that
    /// isn't here yet, as the sync brings it in between passes.
    fn cycle(&mut self) {
        self.pass();
        self.rest();
    }

    /// The rest of the server's mail, a step at a time till it's all here: how many steps.
    fn rest(&mut self) -> usize {
        let mut steps = 0;
        while self.engine.backfilling().unwrap().is_some() {
            self.engine.backfill().unwrap();
            steps += 1;
            assert!(steps < 200, "it ends");
        }
        steps
    }

    /// The app quit and opened again: a new sync of the same database, as large in its steps.
    fn restart(&mut self) {
        let account = self.store.sync_account().unwrap().unwrap();
        let (mut engine, _heard) = Engine::new(self.path.clone(), account, self.token.clone());
        engine.store = Some(Store::open(&self.path).unwrap());
        (engine.listing, engine.batch) = (self.engine.listing, self.engine.batch);
        self.engine = engine;
    }

    /// The subjects of the server's messages here, newest first.
    fn subjects(&self) -> Vec<String> {
        let db = self.db();
        let mut statement = db
            .prepare(
                "SELECT subject FROM emails WHERE jmap_id IS NOT NULL
                 ORDER BY received_at DESC, id DESC",
            )
            .unwrap();
        let rows = statement.query_map([], |row| row.get(0)).unwrap();
        rows.map(Result::unwrap).collect()
    }

    /// A pass of the sync alone, as a push or a poll starts one.
    fn pass(&mut self) {
        let client = self.engine.connect().unwrap();
        if self.engine.mailboxes.is_empty() {
            self.engine.refresh_mailboxes(&client).unwrap();
        }
        if self.store.sync_value("email_state").unwrap().is_none() {
            self.engine.initial(&client).unwrap();
        }
        if self.store.sync_value(RECORDS_READ).unwrap().is_none() {
            self.engine.read_records(&client).unwrap();
        }
        self.engine.read_cards(&client).unwrap();
        self.engine.fetch_threads(&client).unwrap();
        self.engine.pull(&client).unwrap();
        self.engine.fetch_headers(&client).unwrap();
        self.engine.send_changes().unwrap();
    }

    fn db(&self) -> Connection {
        Connection::open(&self.path).unwrap()
    }

    /// The message here with this subject (the first, oldest, with several).
    #[track_caller]
    fn email(&self, subject: &str, role: &str) -> EmailId {
        self.db()
            .query_row(
                "SELECT id FROM emails WHERE subject = ?1 AND role = ?2 ORDER BY received_at",
                params![subject, role],
                |row| row.get(0),
            )
            .unwrap_or_else(|_| panic!("no {role} {subject:?} here"))
    }

    #[track_caller]
    fn place(&self, id: EmailId) -> Mailbox {
        self.store.email(id).unwrap().expect("here").mailbox
    }

    fn call(&self, name: &str, arguments: Value) -> Value {
        let mut arguments = arguments;
        arguments["accountId"] = json!(self.other.account);
        let responses = self
            .other
            .request(vec![call(name, arguments, "0")])
            .unwrap();
        responses.value("0").unwrap().clone()
    }

    /// The server's mailbox with this role, or this name.
    fn mailbox(&self, wanted: &str) -> String {
        let got = self.call("Mailbox/get", json!({}));
        (got["list"].as_array().unwrap().iter())
            .find(|mailbox| mailbox["role"] == wanted || mailbox["name"] == wanted)
            .and_then(|mailbox| mailbox["id"].as_str())
            .unwrap_or_else(|| panic!("no mailbox {wanted}"))
            .to_string()
    }

    /// The server's messages with this subject: their ids, mailboxes and keywords. (Not by a
    /// filter: Stalwart indexes what's searched for a while after.)
    fn on_server(&self, subject: &str) -> Vec<Value> {
        let queried = self.call("Email/query", json!({"limit": 100}));
        let got = self.call(
            "Email/get",
            json!({"ids": queried["ids"],
                   "properties": ["id", "subject", "mailboxIds", "keywords", "messageId",
                                  "inReplyTo", "references", "threadId"]}),
        );
        (got["list"].as_array().unwrap().iter())
            .filter(|email| email["subject"] == subject)
            .cloned()
            .collect()
    }

    #[track_caller]
    fn only_on_server(&self, subject: &str) -> Value {
        let found = self.on_server(subject);
        assert_eq!(found.len(), 1, "one {subject:?} on the server: {found:?}");
        found.into_iter().next().unwrap()
    }

    fn jmap_id(&self, id: EmailId) -> String {
        self.db()
            .query_row("SELECT jmap_id FROM emails WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .unwrap()
    }

    /// Updates a message on the server, as another app does.
    fn update(&self, jmap_id: &str, patch: Value) {
        let set = self.call("Email/set", json!({"update": {jmap_id: patch}}));
        assert!(set["notUpdated"].is_null(), "{set}");
    }

    /// Delivers a message to the account, as mail comes in.
    fn deliver(&self, message: &str, mailbox: &str) -> String {
        let raw = message.replace('\n', "\r\n");
        let blob = self.other.upload(raw.as_bytes(), "message/rfc822").unwrap();
        let imported = self.call(
            "Email/import",
            json!({"emails": {"m": {"blobId": blob, "mailboxIds": {mailbox: true},
                                    "receivedAt": Utc::now().to_rfc3339_opts(
                                        chrono::SecondsFormat::Secs, true)}}}),
        );
        imported["created"]["m"]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("{imported}"))
            .to_string()
    }
}

fn has(email: &Value, field: &str, id: &str) -> bool {
    email[field][id] == true
}

#[test]
#[ignore = "needs the local JMAP server: script/stalwart test"]
fn the_first_sync_brings_in_the_mail_its_threads_and_places() {
    let Some(live) = live() else { return };
    let db = live.db();
    let count: i64 = db
        .query_row("SELECT count(*) FROM emails", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 9, "every message");
    let state = |key: &str| live.store.sync_value(key).unwrap();
    for key in ["email_state", "mailbox_state", "account", "identity"] {
        assert!(state(key).is_some(), "{key} kept");
    }

    // Jana's thread: hers, my answer, hers again, in one thread, the server's.
    let chata = live.email("Chata cez víkend", "received");
    let thread = live.store.thread_of(chata).unwrap().unwrap();
    let in_thread: Vec<(String, String)> = {
        let mut statement = db
            .prepare("SELECT role, subject FROM emails WHERE thread_id = ?1 ORDER BY received_at")
            .unwrap();
        statement
            .query_map([thread], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    assert_eq!(
        in_thread,
        [
            ("received".into(), "Chata cez víkend".into()),
            ("sent".into(), "Re: Chata cez víkend".into()),
            ("received".into(), "Re: Chata cez víkend".into()),
        ]
    );
    let server_thread: Option<String> = db
        .query_row(
            "SELECT jmap_id FROM threads WHERE id = ?1",
            [thread],
            |row| row.get(0),
        )
        .unwrap();
    assert!(server_thread.is_some(), "the thread is the server's");
    assert_eq!(live.place(chata), Mailbox::Inbox);
    let jana = live.store.sender("jana@example.sk").unwrap().unwrap();
    assert!(jana.approved, "I wrote to her: she's known");

    assert_eq!(
        live.place(live.email("Contract signed", "received")),
        Mailbox::Archive
    );
    assert_eq!(
        live.place(live.email("Lunch next week?", "draft")),
        Mailbox::Drafts
    );
    let prize = live.email("You won a prize", "received");
    assert_eq!(live.place(prize), Mailbox::Junk);
    let sender = live.store.sender_of(prize).unwrap().unwrap();
    assert!(
        sender.spam && !sender.approved,
        "a new sender's mail come in as spam makes them a spammer"
    );

    // The flowed text is joined; the HTML-only newsletter has its HTML, its remote images
    // counted; the inline image and the attachment are the server's blobs.
    let lukas = live
        .store
        .email(live.email("Hello from a stranger", "received"))
        .unwrap()
        .unwrap();
    assert!(
        lukas.body.contains("wrapped by my mail program"),
        "{:?}",
        lukas.body
    );
    let digest = live
        .store
        .email(live.email("This week in Rust: 3 new crates", "received"))
        .unwrap()
        .unwrap();
    assert!(digest.has_html && digest.remote_images >= 1);
    assert!(!digest.seen);
    let plan = live
        .store
        .email(live.email("The plan, attached", "received"))
        .unwrap()
        .unwrap();
    let names: Vec<(&str, Option<&str>)> = (plan.attachments.iter())
        .map(|attachment| (attachment.name.as_str(), attachment.content_id.as_deref()))
        .collect();
    assert!(names.contains(&("plan.pdf", None)), "{names:?}");
    assert!(
        names
            .iter()
            .any(|(_, cid)| *cid == Some("logo@example.org")),
        "{names:?}"
    );
    assert!(
        plan.attachments
            .iter()
            .all(|attachment| attachment.blob_id.is_some())
    );
    assert_eq!(
        live.store.pending_count().unwrap(),
        0,
        "nothing to tell the server"
    );
}

#[test]
#[ignore = "needs the local JMAP server: script/stalwart test"]
fn all_the_mail_comes_in_a_batch_at_a_time_the_front_drawers_first_and_goes_on_after_a_quit() {
    let Some(mut live) = seeded() else { return };
    (live.engine.listing, live.engine.batch) = (4, 2);
    // The first pass keeps the server's state and how much mail it has, and brings in none.
    live.pass();
    assert!(live.store.sync_value("email_state").unwrap().is_some());
    assert_eq!(live.subjects(), [""; 0]);
    assert_eq!(
        Backfill::read(&live.store).unwrap(),
        Backfill::start(Some(9))
    );
    let status = live.engine.bringing_in().unwrap();
    assert_eq!(status.describe(), "Bringing in mail: 0 of 9 messages");

    // The front drawers' first (the inbox's and the drafts), newest first, two to a step.
    live.engine.backfill().unwrap();
    assert_eq!(
        live.subjects(),
        ["Lunch next week?", "Hello from a stranger"],
        "the newest two"
    );
    live.engine.backfill().unwrap();
    live.engine.backfill().unwrap();
    assert_eq!(
        live.subjects(),
        [
            "Lunch next week?",
            "Hello from a stranger",
            "The plan, attached",
            "Re: Chata cez víkend",
            "This week in Rust: 3 new crates",
            "Chata cez víkend",
        ]
    );
    let at = |pass, position, found| Backfill {
        pass,
        position,
        found,
        total: Some(9),
        done: false,
    };
    assert_eq!(
        Backfill::read(&live.store).unwrap(),
        at(Pass::Front, 6, true)
    );
    // Its end found (an empty page): all of the mail next, from its newest.
    live.engine.backfill().unwrap();
    assert_eq!(
        Backfill::read(&live.store).unwrap(),
        at(Pass::All, 0, false)
    );
    // A page of four, three of them here already: the one that isn't comes in.
    live.engine.backfill().unwrap();
    assert_eq!(Backfill::read(&live.store).unwrap(), at(Pass::All, 4, true));
    assert_eq!(live.subjects().len(), 7);
    assert!(live.subjects().contains(&"You won a prize".to_string()));
    let status = live.engine.bringing_in().unwrap();
    assert_eq!(status.describe(), "Bringing in mail: 7 of 9 messages");

    // Quit, and opened again: it goes on from where it had got to.
    live.restart();
    assert_eq!(Backfill::read(&live.store).unwrap(), at(Pass::All, 4, true));
    live.engine.backfill().unwrap();
    assert_eq!(Backfill::read(&live.store).unwrap(), at(Pass::All, 8, true));
    assert_eq!(live.subjects().len(), 8, "my answer to Jana, from Sent");
    live.engine.backfill().unwrap();
    assert_eq!(live.subjects().len(), 9, "the oldest, from the archive");
    // The end of it all, then all of it gone through again: nothing was passed over.
    live.engine.backfill().unwrap();
    assert_eq!(
        Backfill::read(&live.store).unwrap(),
        at(Pass::Check, 0, false)
    );
    let status = live.engine.bringing_in().unwrap();
    assert_eq!(status.describe(), "Checking that all the mail is here…");
    assert_eq!(live.rest(), 4, "three pages and their end");
    assert!(Backfill::read(&live.store).unwrap().done);
    assert_eq!(live.engine.bringing_in(), None);
    assert_eq!(live.subjects().len(), 9);

    // As the first sync had it at once before: my answer in Jana's thread, she known for it,
    // and nothing to tell the server.
    let chata = live.email("Chata cez víkend", "received");
    let mine = live.email("Re: Chata cez víkend", "sent");
    assert_eq!(
        live.store.thread_of(mine).unwrap(),
        live.store.thread_of(chata).unwrap()
    );
    assert_eq!(live.place(chata), Mailbox::Inbox);
    assert!(
        live.store
            .sender("jana@example.sk")
            .unwrap()
            .unwrap()
            .approved
    );
    assert_eq!(live.store.pending_count().unwrap(), 0);
    // A pass of the sync after it's done begins none of it again.
    live.pass();
    assert_eq!(live.engine.backfilling().unwrap(), None);
}

#[test]
#[ignore = "needs the local JMAP server: script/stalwart test"]
fn mail_passed_over_as_the_server_deletes_some_is_found_by_the_check() {
    let Some(mut live) = seeded() else { return };
    (live.engine.listing, live.engine.batch) = (2, 2);
    live.pass();
    // The front drawers' mail, then the first six of all of it: the prize among them, my
    // answer to Jana and the oldest still to come.
    let through = |live: &mut Live, pass: Pass, position: usize| {
        for _ in 0..50 {
            let progress = live
                .engine
                .backfilling()
                .unwrap()
                .expect("more to bring in");
            if progress.pass == pass && progress.position == position {
                return;
            }
            live.engine.backfill().unwrap();
        }
        panic!("never at {pass:?} {position}");
    };
    through(&mut live, Pass::All, 6);
    assert_eq!(live.subjects().len(), 7);
    let prize = live.email("You won a prize", "received");
    // Deleted on the server, the prize moves every message after it up a place: my answer, the
    // next to come, to where the pass has been.
    live.call("Email/set", json!({"destroy": [live.jmap_id(prize)]}));
    through(&mut live, Pass::Check, 0);
    let sent = |live: &Live| {
        let count: i64 = live
            .db()
            .query_row(
                "SELECT count(*) FROM emails WHERE role = 'sent'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        count
    };
    assert_eq!(sent(&live), 0, "passed over");
    assert!(
        live.subjects().contains(&"Contract signed".to_string()),
        "the oldest came"
    );
    // The check finds it, and is done again, finding no more.
    live.rest();
    assert_eq!(sent(&live), 1, "found by the check");
    assert!(Backfill::read(&live.store).unwrap().done);
    // What the server deleted goes with its changes, as ever.
    live.pass();
    assert!(live.store.email(prize).unwrap().is_none());
    assert_eq!(live.subjects().len(), 8);
}

#[test]
fn how_far_the_mail_has_come_in_is_kept_and_a_database_without_it_begins() {
    let (_dir, store, engine, _heard) =
        offline(jmap::test_session(&[jmap::CORE, jmap::MAIL], false));
    // Before the first sync has kept its state, there's nothing to go on from.
    assert_eq!(engine.backfilling().unwrap(), None);
    assert_eq!(engine.bringing_in(), None);
    // Synced before all of the mail was brought in (the newest 1,000 then): it begins.
    store.set_sync_value("email_state", "s1").unwrap();
    assert_eq!(engine.backfilling().unwrap(), Some(Backfill::start(None)));
    assert_eq!(
        engine.bringing_in().unwrap().describe(),
        "Bringing in mail: 0 messages so far"
    );

    // Kept as it goes, and read back.
    let mut progress = Backfill::start(Some(2255));
    progress.position = 500;
    progress.found = true;
    progress.save(&store).unwrap();
    assert_eq!(
        store.sync_value("backfill").unwrap().unwrap(),
        r#"{"pass":"front","position":500,"found":true,"total":2255,"done":false}"#
    );
    assert_eq!(engine.backfilling().unwrap(), Some(progress.clone()));
    // What can't be read begins again (everything here is passed by, not fetched again), and
    // is kept so.
    store.set_sync_value("backfill", "half").unwrap();
    assert_eq!(engine.backfilling().unwrap(), Some(Backfill::start(None)));
    assert_eq!(
        store.sync_value("backfill").unwrap().unwrap(),
        r#"{"pass":"front","position":0,"found":false,"total":null,"done":false}"#
    );

    // The front drawers' pass is followed by all of it, whatever it found.
    progress.pass_done();
    let at = |pass, found| Backfill {
        pass,
        position: 0,
        found,
        total: Some(2255),
        done: false,
    };
    assert_eq!(progress, at(Pass::All, false));
    // All of it, having brought some in, is checked; a check that finds more is done again.
    progress.found = true;
    progress.position = 2255;
    progress.pass_done();
    assert_eq!(progress, at(Pass::Check, false));
    progress.found = true;
    progress.pass_done();
    assert_eq!(progress, at(Pass::Check, false));
    // A check that finds nothing ends it.
    progress.pass_done();
    assert!(progress.done);
    progress.save(&store).unwrap();
    assert_eq!(engine.backfilling().unwrap(), None);
    assert_eq!(engine.bringing_in(), None, "up to date from then on");
    // With everything here already (the server had no more), all of it gone through once is
    // enough.
    let mut progress = at(Pass::All, false);
    progress.pass_done();
    assert!(progress.done);
}

#[test]
fn what_settings_says_while_the_mail_comes_in() {
    let bringing = |here, total, checking| Status::BringingIn {
        here,
        total,
        checking,
    };
    assert_eq!(
        bringing(1250, Some(2255), false).describe(),
        "Bringing in mail: 1,250 of 2,255 messages"
    );
    // More here than the server said (mail come in since): never more than there is.
    assert_eq!(
        bringing(12, Some(9), false).describe(),
        "Bringing in mail: 9 of 9 messages"
    );
    assert_eq!(
        bringing(50, None, false).describe(),
        "Bringing in mail: 50 messages so far"
    );
    assert_eq!(
        bringing(2255, Some(2255), true).describe(),
        "Checking that all the mail is here…"
    );
}

#[test]
fn the_front_drawers_mail_is_asked_for_by_the_mailboxes_the_server_has() {
    let (_dir, _store, mut engine, _heard) =
        offline(jmap::test_session(&[jmap::CORE, jmap::MAIL], false));
    assert_eq!(engine.front_filter(), None, "a server with none of them");
    engine.ours.insert(Mailbox::Archive, "a".into());
    engine.ours.insert(Mailbox::Inbox, "i".into());
    assert_eq!(engine.front_filter(), Some(json!({"inMailbox": "i"})));
    engine.ours.insert(Mailbox::Drafts, "d".into());
    engine.ours.insert(Mailbox::Later, "l".into());
    engine.ours.insert(Mailbox::Junk, "j".into());
    assert_eq!(
        engine.front_filter(),
        Some(json!({"operator": "OR", "conditions": [
            {"inMailbox": "i"}, {"inMailbox": "l"}, {"inMailbox": "d"}]}))
    );
}

#[test]
#[ignore = "needs the local JMAP server: script/stalwart test"]
fn changes_here_go_to_the_server_keeping_its_other_mailboxes() {
    let Some(mut live) = live() else { return };
    let plan = live.email("The plan, attached", "received");
    let jmap_id = live.jmap_id(plan);
    // Another app filed it in a folder of its own too: that stays.
    let projects = {
        let made = live.call(
            "Mailbox/set",
            json!({"create": {"p": {"name": "Projects", "parentId": null}}}),
        );
        made["created"]["p"]["id"].as_str().unwrap().to_string()
    };
    live.update(&jmap_id, json!({format!("mailboxIds/{projects}"): true}));
    live.cycle();

    let thread = live.store.thread_of(plan).unwrap().unwrap();
    live.store
        .set_thread_state(thread, ThreadState::at(Mailbox::Archive))
        .unwrap();
    live.store.set_seen(plan, true).unwrap();
    assert!(live.store.pending_count().unwrap() > 0);
    live.cycle();
    assert_eq!(live.store.pending_count().unwrap(), 0, "acknowledged");
    let on_server = live.only_on_server("The plan, attached");
    let archive = live.mailbox("archive");
    let inbox = live.mailbox("inbox");
    assert!(has(&on_server, "mailboxIds", &archive), "{on_server}");
    assert!(has(&on_server, "mailboxIds", &projects), "{on_server}");
    assert!(!has(&on_server, "mailboxIds", &inbox), "{on_server}");
    assert!(has(&on_server, "keywords", "$seen"), "{on_server}");

    // Spam, then not: $junk, then $notjunk.
    live.store
        .set_thread_state(thread, ThreadState::at(Mailbox::Junk))
        .unwrap();
    live.cycle();
    let on_server = live.only_on_server("The plan, attached");
    assert!(
        has(&on_server, "mailboxIds", &live.mailbox("junk")),
        "{on_server}"
    );
    assert!(has(&on_server, "keywords", "$junk"), "{on_server}");
    live.store
        .set_thread_state(thread, ThreadState::at(Mailbox::Inbox))
        .unwrap();
    live.cycle();
    let on_server = live.only_on_server("The plan, attached");
    assert!(has(&on_server, "mailboxIds", &inbox), "{on_server}");
    assert!(has(&on_server, "keywords", "$notjunk"), "{on_server}");
    assert!(!has(&on_server, "keywords", "$junk"), "{on_server}");

    // A mailbox of ours the server hasn't got is made there: Get back to.
    live.store
        .set_thread_state(thread, ThreadState::at(Mailbox::Later))
        .unwrap();
    live.cycle();
    let on_server = live.only_on_server("The plan, attached");
    assert!(
        has(&on_server, "mailboxIds", &live.mailbox("Get back to")),
        "{on_server}"
    );
    assert_eq!(live.place(plan), Mailbox::Later);
}

#[test]
#[ignore = "needs the local JMAP server: script/stalwart test"]
fn changes_on_the_server_come_here() {
    let Some(mut live) = live() else { return };
    let lukas = live.email("Hello from a stranger", "received");
    let digest = live.email("This week in Rust: 3 new crates", "received");
    let archive = live.mailbox("archive");
    let inbox = live.mailbox("inbox");
    // Another app archives and reads Lukas's, deletes the digest, and new mail comes.
    live.update(
        &live.jmap_id(lukas),
        json!({format!("mailboxIds/{inbox}"): null, format!("mailboxIds/{archive}"): true,
               "keywords/$seen": true}),
    );
    let set = live.call("Email/set", json!({"destroy": [live.jmap_id(digest)]}));
    assert!(set["notDestroyed"].is_null(), "{set}");
    live.deliver(
        "From: Nina Novak <nina@example.org>\nTo: test@example.com\nSubject: Hello there\n\
         Message-ID: <nina-1@example.org>\nDate: Mon, 14 Dec 2026 09:00:00 +0000\n\n\
         Just saying hello.\n",
        &inbox,
    );
    live.cycle();
    assert_eq!(live.place(lukas), Mailbox::Archive);
    assert!(live.store.email(lukas).unwrap().unwrap().seen);
    assert!(
        live.store.email(digest).unwrap().is_none(),
        "deleted elsewhere: gone here"
    );
    let hello = live.email("Hello there", "received");
    assert_eq!(live.place(hello), Mailbox::Inbox);

    // An older message of a thread moved elsewhere is put back with its thread: the newest
    // says where a thread is.
    let first = live.email("Chata cez víkend", "received");
    let trash = live.mailbox("trash");
    live.update(
        &live.jmap_id(first),
        json!({format!("mailboxIds/{inbox}"): null, format!("mailboxIds/{trash}"): true}),
    );
    live.cycle();
    assert_eq!(live.place(first), Mailbox::Inbox, "with its thread");
    let on_server = live.on_server("Chata cez víkend");
    assert!(
        has(&on_server[0], "mailboxIds", &inbox),
        "put back: {on_server:?}"
    );
    assert!(!has(&on_server[0], "mailboxIds", &trash), "{on_server:?}");

    // The newest moved moves the thread.
    let newest = live.email("Re: Chata cez víkend", "received");
    live.update(
        &live.jmap_id(newest),
        json!({format!("mailboxIds/{inbox}"): null, format!("mailboxIds/{archive}"): true}),
    );
    live.cycle();
    assert_eq!(live.place(newest), Mailbox::Archive);
    assert_eq!(
        live.place(first),
        Mailbox::Archive,
        "the thread went with it"
    );
    let first_there = live.on_server("Chata cez víkend");
    assert!(
        has(&first_there[0], "mailboxIds", &archive),
        "{first_there:?}"
    );

    // Moved to Junk by another app (Nina's hello): in Spam here, and she's a spammer, as `x`
    // makes her. Her other mail in Sort through goes to Spam too, here and on the server.
    live.deliver(
        "From: Nina Novak <nina@example.org>\nTo: test@example.com\nSubject: Hello again\n\
         Message-ID: <nina-2@example.org>\nDate: Mon, 14 Dec 2026 09:30:00 +0000\n\n\
         Saying hello again.\n",
        &inbox,
    );
    live.cycle();
    let again = live.email("Hello again", "received");
    let junk = live.mailbox("junk");
    live.update(
        &live.jmap_id(hello),
        json!({format!("mailboxIds/{inbox}"): null, format!("mailboxIds/{junk}"): true}),
    );
    live.cycle();
    assert_eq!(live.place(hello), Mailbox::Junk);
    let nina = live.store.sender_of(hello).unwrap().unwrap();
    assert!(nina.spam && !nina.approved, "a spammer");
    assert_eq!(
        live.place(again),
        Mailbox::Junk,
        "her other mail goes along"
    );
    assert_eq!(live.store.pending_count().unwrap(), 0, "the server told");
    let again_there = live.only_on_server("Hello again");
    assert!(has(&again_there, "mailboxIds", &junk), "{again_there}");
    assert!(!has(&again_there, "mailboxIds", &inbox), "{again_there}");
}

#[test]
#[ignore = "needs the local JMAP server: script/stalwart test"]
fn what_changed_here_and_isnt_sent_yet_stays() {
    let Some(mut live) = live() else { return };
    let lukas = live.email("Hello from a stranger", "received");
    let thread = live.store.thread_of(lukas).unwrap().unwrap();
    // Read and archived here, not sent yet; another app moves it to the Trash, unread.
    live.store.set_seen(lukas, true).unwrap();
    live.store
        .set_thread_state(thread, ThreadState::at(Mailbox::Archive))
        .unwrap();
    let (inbox, trash) = (live.mailbox("inbox"), live.mailbox("trash"));
    live.update(
        &live.jmap_id(lukas),
        json!({format!("mailboxIds/{inbox}"): null, format!("mailboxIds/{trash}"): true,
               "keywords/$seen": null}),
    );
    let client = live.engine.connect().unwrap();
    live.engine.pull(&client).unwrap();
    let email = live.store.email(lukas).unwrap().unwrap();
    assert!(email.seen, "read here stays read");
    assert_eq!(
        email.mailbox,
        Mailbox::Archive,
        "archived here stays archived"
    );
    live.engine.send_changes().unwrap();
    let on_server = live.only_on_server("Hello from a stranger");
    assert!(
        has(&on_server, "mailboxIds", &live.mailbox("archive")),
        "{on_server}"
    );
    assert!(!has(&on_server, "mailboxIds", &trash), "{on_server}");
    assert!(has(&on_server, "keywords", "$seen"), "{on_server}");
}

fn draft(to: &str, subject: &str, body: &str, in_reply_to: Option<EmailId>) -> Draft {
    Draft {
        to: to.into(),
        cc: String::new(),
        bcc: String::new(),
        subject: subject.into(),
        body: body.into(),
        rich: None,
        language: Language::EnglishUs,
        in_reply_to,
    }
}

#[test]
#[ignore = "needs the local JMAP server: script/stalwart test"]
fn drafts_are_saved_replaced_deleted_and_put_back() {
    let Some(mut live) = live() else { return };
    let to = "Friend <friend@example.com>";
    let id = live
        .store
        .save_draft(None, &draft(to, "Plans", "First go.", None), Utc::now())
        .unwrap();
    live.cycle();
    let first = live.only_on_server("Plans");
    assert!(has(&first, "keywords", "$draft"), "{first}");
    assert!(
        has(&first, "mailboxIds", &live.mailbox("drafts")),
        "{first}"
    );

    live.store
        .save_draft(
            Some(id),
            &draft(to, "Plans", "Second go.", None),
            Utc::now(),
        )
        .unwrap();
    live.cycle();
    let second = live.only_on_server("Plans");
    assert_ne!(
        first["id"], second["id"],
        "a new revision replaces the last"
    );
    assert_eq!(first["messageId"], second["messageId"], "the same message");

    let gone = live.store.delete_draft(id).unwrap().unwrap();
    live.cycle();
    assert!(live.on_server("Plans").is_empty(), "deleted there too");
    live.store.restore_draft(&gone).unwrap();
    live.cycle();
    let back = live.only_on_server("Plans");
    assert!(
        has(&back, "keywords", "$draft"),
        "put back there too: {back}"
    );

    // Deleted here, and by another app before the sync told it: put back, it's made again.
    let gone = live.store.delete_draft(id).unwrap().unwrap();
    let set = live.call("Email/set", json!({"destroy": [back["id"]]}));
    assert!(set["notDestroyed"].is_null(), "{set}");
    let client = live.engine.connect().unwrap();
    live.engine.pull(&client).unwrap();
    live.store.restore_draft(&gone).unwrap();
    live.cycle();
    assert!(live.store.email(id).unwrap().is_some());
    let again = live.only_on_server("Plans");
    assert!(has(&again, "keywords", "$draft"), "{again}");
    assert_eq!(live.jmap_id(id), again["id"].as_str().unwrap());
}

#[test]
#[ignore = "needs the local JMAP server: script/stalwart test"]
fn mail_sent_here_is_sent_once_with_its_reply_headers() {
    let Some(mut live) = live() else { return };
    let jana = live.email("Re: Chata cez víkend", "received");
    let id = live
        .store
        .save_draft(
            None,
            &draft(
                "Friend <friend@example.com>",
                "Re: Chata cez víkend",
                "Sounds good.",
                Some(jana),
            ),
            Utc::now(),
        )
        .unwrap();
    live.store.send_draft(id, "", Utc::now()).unwrap();
    live.cycle();
    assert_eq!(live.store.pending_count().unwrap(), 0);
    let sent: Vec<Value> = (live.on_server("Re: Chata cez víkend").into_iter())
        .filter(|email| has(email, "mailboxIds", &live.mailbox("sent")))
        .filter(|email| email["keywords"]["$draft"].is_null())
        .collect();
    assert_eq!(sent.len(), 2, "mine before, and this one: {sent:?}");
    let mine = (sent.iter())
        .find(|email| email["id"].as_str() == Some(live.jmap_id(id).as_str()))
        .expect("the one sent here");
    assert_eq!(mine["inReplyTo"], json!(["chata-3@example.sk"]), "{mine}");
    let references = mine["references"].to_string();
    assert!(references.contains("chata-1@example.sk"), "{references}");
    assert!(references.contains("chata-3@example.sk"), "{references}");
    assert_eq!(live.place(id), Mailbox::Sent);
    assert_eq!(
        live.store.thread_of(id).unwrap(),
        live.store.thread_of(jana).unwrap(),
        "in the thread it answers"
    );
    assert_eq!(delivered_to_friend(&mine["messageId"]), 1);
    let answered = (live.on_server("Re: Chata cez víkend").into_iter())
        .find(|email| email["messageId"] == json!(["chata-3@example.sk"]))
        .unwrap();
    assert!(has(&answered, "keywords", "$answered"), "{answered}");

    // Sent, and the answer lost: tried again, the server has it already, and it isn't sent
    // twice.
    let id = live
        .store
        .save_draft(
            None,
            &draft("friend@example.com", "Once only", "One copy.", None),
            Utc::now(),
        )
        .unwrap();
    // Its draft is there first: the message sent replaces it.
    live.cycle();
    let drafted = live.jmap_id(id);
    live.store.send_draft(id, "", Utc::now()).unwrap();
    let pending = live.store.due_changes(Utc::now(), 10).unwrap();
    let send = pending
        .iter()
        .find(|pending| pending.change == Change::Send)
        .unwrap()
        .clone();
    let client = live.engine.connect().unwrap();
    live.engine.send_mail(&client, &send).unwrap();
    // As if the answer never came: the change is still there, tried once.
    live.db()
        .execute(
            "INSERT INTO pending_changes (id, email_id, change, created_at, attempts)
             VALUES (?1, ?2, 'send', '2026-01-01T00:00:00.000Z', 1)",
            params![send.id, id],
        )
        .unwrap();
    live.db()
        .execute(
            "UPDATE emails SET jmap_id = ?2, keywords = '$draft $seen' WHERE id = ?1",
            params![id, drafted],
        )
        .unwrap();
    // And another app has archived it since.
    let sent = (live.on_server("Once only").into_iter())
        .find(|email| email["keywords"]["$draft"].is_null())
        .expect("sent");
    let archive = live.mailbox("archive");
    live.update(
        sent["id"].as_str().unwrap(),
        json!({"mailboxIds": {archive: true}}),
    );
    live.cycle();
    live.cycle();
    assert_eq!(live.store.pending_count().unwrap(), 0);
    let here: i64 = (live.db())
        .query_row(
            "SELECT count(*) FROM emails WHERE subject = 'Once only'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(here, 1, "not mail of its own as well");
    let once = live.only_on_server("Once only");
    assert_eq!(live.jmap_id(id), once["id"].as_str().unwrap(), "adopted");
    assert_eq!(delivered_to_friend(&once["messageId"]), 1, "sent once");
}

#[test]
#[ignore = "needs the local JMAP server: script/stalwart test"]
fn a_reply_to_mail_started_here_comes_in_to_its_thread() {
    let Some(mut live) = live() else { return };
    let inbox = live.mailbox("inbox");
    let send = |live: &mut Live, subject: &str| -> EmailId {
        let draft = draft("Friend <friend@example.com>", subject, "Shall we?", None);
        let id = live.store.save_draft(None, &draft, Utc::now()).unwrap();
        live.store.send_draft(id, "", Utc::now()).unwrap();
        live.pass();
        assert_eq!(live.store.pending_count().unwrap(), 0, "{subject} sent");
        id
    };
    // Answered as HEY answers, with In-Reply-To alone.
    let reply = |live: &Live, subject: &str, answers: EmailId| {
        let message_id: String = live
            .db()
            .query_row(
                "SELECT message_id FROM emails WHERE id = ?1",
                [answers],
                |row| row.get(0),
            )
            .unwrap();
        live.deliver(
            &format!(
                "From: Friend <friend@example.com>\nTo: test@example.com\n\
                 Subject: Re: {subject}\nMessage-ID: <re-{answers}@example.com>\n\
                 In-Reply-To: {message_id}\nDate: Mon, 14 Dec 2026 10:00:00 +0000\n\nYes.\n"
            ),
            &inbox,
        );
    };
    let server_thread = |live: &Live, id: EmailId| -> Option<String> {
        live.db()
            .query_row(
                "SELECT jmap_thread_id FROM emails WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .unwrap()
    };

    // The server's thread is kept as it's sent, and the reply comes in to it.
    let plans = send(&mut live, "Plans for spring");
    let on_server = live.only_on_server("Plans for spring");
    assert_eq!(
        server_thread(&live, plans).as_deref(),
        on_server["threadId"].as_str()
    );
    reply(&live, "Plans for spring", plans);
    live.pass();
    let answer = live.email("Re: Plans for spring", "received");
    assert_eq!(
        live.store.thread_of(answer).unwrap(),
        live.store.thread_of(plans).unwrap(),
        "in the thread it answers"
    );

    // Sent by an older Wavelope, which didn't keep it: the reply came in to a thread of its own.
    // The sync asks the server, and mine joins the reply's.
    let lunch = send(&mut live, "Lunch on Friday");
    let alone = live.store.thread_of(lunch).unwrap().unwrap();
    live.db()
        .execute(
            "UPDATE emails SET jmap_thread_id = NULL WHERE id = ?1",
            [lunch],
        )
        .unwrap();
    live.db()
        .execute("UPDATE threads SET jmap_id = NULL WHERE id = ?1", [alone])
        .unwrap();
    reply(&live, "Lunch on Friday", lunch);
    let client = live.engine.connect().unwrap();
    live.engine.pull(&client).unwrap();
    let answer = live.email("Re: Lunch on Friday", "received");
    let theirs = live.store.thread_of(answer).unwrap().unwrap();
    assert_ne!(theirs, alone, "a thread of its own");
    assert_eq!(
        live.store.sent_without_server_thread().unwrap(),
        [(lunch, live.jmap_id(lunch).parse().unwrap())]
    );
    live.pass();
    assert_eq!(live.store.thread_of(lunch).unwrap(), Some(theirs));
    assert_eq!(live.store.sent_without_server_thread().unwrap(), []);
    assert_eq!(live.place(answer), Mailbox::Inbox);
}

#[test]
#[ignore = "needs the local JMAP server: script/stalwart test"]
fn a_message_the_server_refuses_says_why_till_its_sent() {
    let Some(mut live) = live() else { return };
    // Sent as an identity the account hasn't: the server won't send it.
    live.store.set_sync_value("identity", "nobody").unwrap();
    let id = live
        .store
        .save_draft(
            None,
            &draft("friend@example.com", "Not yet", "Held up.", None),
            Utc::now(),
        )
        .unwrap();
    live.store.send_draft(id, "", Utc::now()).unwrap();
    let unsent = |live: &Live| live.store.email(id).unwrap().unwrap().unsent;
    assert_eq!(unsent(&live), Some(Unsent::Waiting));
    live.cycle();
    let Some(Unsent::Refused { reason, retry_at }) = unsent(&live) else {
        panic!("not sent: {:?}", unsent(&live));
    };
    assert!(!reason.is_empty());
    assert!(
        retry_at.is_some_and(|at| at > Utc::now()),
        "tried again later"
    );
    assert_eq!(live.store.refused_sends().unwrap(), 1);
    assert_eq!(live.place(id), Mailbox::Sent, "in Sent here still");

    // Its identity put right, and tried again now: sent, once, and it says nothing more.
    live.db()
        .execute("DELETE FROM sync_state WHERE key = 'identity'", [])
        .unwrap();
    assert_eq!(live.store.retry_now().unwrap(), 1);
    live.cycle();
    assert_eq!(unsent(&live), None);
    assert_eq!(live.store.pending_count().unwrap(), 0);
    let sent = live.only_on_server("Not yet");
    assert!(has(&sent, "mailboxIds", &live.mailbox("sent")), "{sent}");
    assert_eq!(delivered_to_friend(&sent["messageId"]), 1, "sent once");
}

#[test]
#[ignore = "needs the local JMAP server: script/stalwart test"]
fn a_message_refused_and_put_in_the_trash_isnt_tried_again_and_goes_for_good() {
    let Some(mut live) = live() else { return };
    // Sent as an identity the account hasn't: refused, made on the server as a draft.
    live.store.set_sync_value("identity", "nobody").unwrap();
    let subject = "Second thoughts";
    let id = live
        .store
        .save_draft(
            None,
            &draft("friend@example.com", subject, "Never mind.", None),
            Utc::now(),
        )
        .unwrap();
    live.store.send_draft(id, "", Utc::now()).unwrap();
    live.cycle();
    let unsent = |live: &Live| live.store.email(id).unwrap().unwrap().unsent;
    assert!(
        matches!(unsent(&live), Some(Unsent::Refused { .. })),
        "{:?}",
        unsent(&live)
    );
    let made = live.only_on_server(subject);
    let attempts = |live: &Live| -> u32 {
        live.db()
            .query_row(
                "SELECT attempts FROM pending_changes WHERE email_id = ?1 AND change = 'send'",
                [id],
                |row| row.get(0),
            )
            .unwrap()
    };
    assert_eq!(attempts(&live), 1);

    // In the Trash: there on the server too, and not tried again, even once it's due.
    let thread = live.store.thread_of(id).unwrap().unwrap();
    live.store
        .set_thread_state(thread, ThreadState::at(Mailbox::Trash))
        .unwrap();
    live.store.retry_now().unwrap();
    live.cycle();
    assert_eq!(attempts(&live), 1, "not tried from the Trash");
    let there = live.only_on_server(subject);
    assert!(has(&there, "mailboxIds", &live.mailbox("trash")), "{there}");
    assert!(matches!(
        unsent(&live),
        Some(Unsent::Trashed { reason: Some(_) })
    ));
    assert_eq!(
        live.store.changes_to_send().unwrap(),
        0,
        "nothing more to send"
    );

    // Deleted for good: gone from the server too, never sent.
    assert_eq!(
        live.store.destroy_trash(Purge::Thread(thread)).unwrap(),
        [id]
    );
    live.cycle();
    assert_eq!(live.on_server(subject), Vec::<Value>::new());
    assert_eq!(live.store.pending_count().unwrap(), 0);
    assert_eq!(delivered_to_friend(&made["messageId"]), 0, "never sent");
}

/// Wavelope archiving the database as it runs (`recovery`), till it's dropped, as the app quits.
fn archiving(path: &std::path::Path) -> Archiving {
    let prepared = crate::recovery::prepare(path).expect("no one else's");
    crate::recovery::start(prepared.expect("archiving it"));
    Archiving
}

struct Archiving;

impl Drop for Archiving {
    fn drop(&mut self) {
        crate::recovery::stop();
    }
}

#[test]
#[ignore = "needs the local JMAP server: script/stalwart test"]
fn restored_in_place_the_mail_is_where_the_server_has_it_and_nothing_is_sent_twice() {
    let Some(mut live) = live() else { return };
    let running = archiving(&live.path);
    // Written and sent with no way to the server yet, and the app quit: the restore point.
    let id = live
        .store
        .save_draft(
            None,
            &draft("friend@example.com", "Before the restore", "Once.", None),
            Utc::now(),
        )
        .unwrap();
    live.store.send_draft(id, "", Utc::now()).unwrap();
    drop(running);
    let restore_point = Utc::now();
    std::thread::sleep(std::time::Duration::from_millis(10));

    // Opened again: it's sent; a thread is archived here, and its sender approved; another app
    // archives the digest.
    let running = archiving(&live.path);
    live.cycle();
    let sent = live.only_on_server("Before the restore");
    assert_eq!(delivered_to_friend(&sent["messageId"]), 1);
    let lukas = live.email("Hello from a stranger", "received");
    let thread = live.store.thread_of(lukas).unwrap().unwrap();
    live.store
        .set_thread_state(thread, ThreadState::at(Mailbox::Archive))
        .unwrap();
    let sender = live.store.sender_of(lukas).unwrap().unwrap();
    live.store
        .set_sender_approved(sender.contact_id, true)
        .unwrap();
    let digest = live.email("This week in Rust: 3 new crates", "received");
    let (inbox, archive) = (live.mailbox("inbox"), live.mailbox("archive"));
    live.update(
        &live.jmap_id(digest),
        json!({format!("mailboxIds/{inbox}"): null, format!("mailboxIds/{archive}"): true}),
    );
    live.cycle();
    assert_eq!(live.store.pending_count().unwrap(), 0);
    assert!(has(
        &live.only_on_server("Hello from a stranger"),
        "mailboxIds",
        &archive
    ));
    drop(running);

    // Quit, and put back as it was at the restore point.
    live.engine.store = None;
    live.store = Store::open_in_memory().unwrap();
    let said =
        crate::recovery::restore_to(&live.path, restore_point, crate::recovery::system_clock())
            .unwrap();
    assert!(said.contains("To undo it"), "{said}");
    live.store = Store::open(&live.path).unwrap();
    assert_eq!(live.place(lukas), Mailbox::Inbox, "as it was");
    assert_eq!(live.place(digest), Mailbox::Inbox, "as it was");
    assert!(!live.store.sender_of(lukas).unwrap().unwrap().approved);
    let restored = live.store.email(id).unwrap().unwrap();
    assert_eq!(restored.unsent, None, "sent since: not queued again");
    assert_eq!(live.store.pending_count().unwrap(), 0);

    // Opened again: the mail is where the server has it, mine sent once and here once, and who's
    // approved as it was, here and in the records (written again, after the server's).
    let _running = archiving(&live.path);
    live.restart();
    live.cycle();
    assert_eq!(live.place(lukas), Mailbox::Archive, "the server's");
    assert_eq!(live.place(digest), Mailbox::Archive, "the server's");
    assert!(!live.store.sender_of(lukas).unwrap().unwrap().approved);
    assert_eq!(live.jmap_id(id), sent["id"].as_str().unwrap(), "adopted");
    let mine: usize = live
        .db()
        .query_row(
            "SELECT count(*) FROM emails WHERE subject = 'Before the restore'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(mine, 1, "here once");
    assert_eq!(live.place(id), Mailbox::Sent);
    assert_eq!(live.store.pending_count().unwrap(), 0);
    assert_eq!(live.only_on_server("Before the restore")["id"], sent["id"]);
    assert_eq!(delivered_to_friend(&sent["messageId"]), 1, "sent once");
    // Another Mac reads them as they were restored to.
    let (server, token) = server().unwrap();
    let mut other = another(server, token);
    other.cycle();
    let lukas = other.email("Hello from a stranger", "received");
    assert!(!other.store.sender_of(lukas).unwrap().unwrap().approved);
}

/// How many messages friend@example.com has with this Message-ID, once one has come (by a
/// listing: Stalwart indexes headers for search a while after).
fn delivered_to_friend(message_id: &Value) -> usize {
    let friend = friend();
    let count = || {
        let responses = friend
            .request(vec![
                // The newest first: friend's mail isn't cleared between runs.
                call(
                    "Email/query",
                    json!({"accountId": friend.account, "limit": 200,
                           "sort": [{"property": "receivedAt", "isAscending": false}]}),
                    "q",
                ),
                call(
                    "Email/get",
                    json!({"accountId": friend.account,
                           "#ids": {"resultOf": "q", "name": "Email/query", "path": "/ids"},
                           "properties": ["messageId"]}),
                    "g",
                ),
            ])
            .unwrap();
        let got = responses.value("g").unwrap()["list"]
            .as_array()
            .unwrap()
            .clone();
        got.iter()
            .filter(|email| email["messageId"] == *message_id)
            .count()
    };
    for _ in 0..50 {
        if count() > 0 {
            // Time for a second copy to come too.
            std::thread::sleep(std::time::Duration::from_secs(1));
            return count();
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    0
}

fn file(
    id: i64,
    name: &str,
    mime_type: &str,
    content_id: Option<&str>,
) -> crate::store::Attachment {
    crate::store::Attachment {
        id,
        email_id: EmailId(1),
        name: name.into(),
        mime_type: mime_type.into(),
        size: 10,
        blob_id: Some(format!("B{id}")),
        path: None,
        content_id: content_id.map(String::from),
    }
}

#[test]
fn a_message_with_attachments_is_given_whole() {
    let none = HashSet::new();
    // Nothing attached: textBody and htmlBody.
    assert_eq!(body_structure(true, &[], &none), None);
    let pdf = file(1, "plan.pdf", "application/pdf", None);
    let photo = file(2, "photo.png", "image/png", Some("photo@here"));
    let shown = HashSet::from(["photo@here".to_string()]);
    // A file: the text and its HTML as alternatives, with it.
    assert_eq!(
        body_structure(true, std::slice::from_ref(&pdf), &none),
        Some(json!({"type": "multipart/mixed", "subParts": [
            {"type": "multipart/alternative", "subParts": [
                {"partId": "t", "type": "text/plain"},
                {"partId": "h", "type": "text/html"}]},
            {"blobId": "B1", "type": "application/pdf", "name": "plan.pdf",
             "disposition": "attachment"}]}))
    );
    // An inline image the HTML shows: with it, related.
    assert_eq!(
        body_structure(true, std::slice::from_ref(&photo), &shown),
        Some(json!({"type": "multipart/alternative", "subParts": [
            {"partId": "t", "type": "text/plain"},
            {"type": "multipart/related", "subParts": [
                {"partId": "h", "type": "text/html"},
                {"blobId": "B2", "type": "image/png", "name": "photo.png",
                 "disposition": "inline", "cid": "photo@here"}]}]}))
    );
    // Both.
    let both = body_structure(true, &[pdf.clone(), photo.clone()], &shown).unwrap();
    assert_eq!(both["type"], "multipart/mixed");
    assert_eq!(
        both["subParts"][0]["subParts"][1]["type"],
        "multipart/related"
    );
    assert_eq!(both["subParts"][1]["name"], "plan.pdf");
    // An inline image the text doesn't show (taken out of a forward's) doesn't go, nor one
    // not on the server yet; text alone, no alternatives.
    assert_eq!(
        body_structure(true, std::slice::from_ref(&photo), &none),
        None
    );
    let mut waiting = pdf.clone();
    waiting.blob_id = None;
    assert_eq!(body_structure(true, &[waiting], &none), None);
    assert_eq!(
        body_structure(false, &[pdf], &none),
        Some(json!({"type": "multipart/mixed", "subParts": [
            {"partId": "t", "type": "text/plain"},
            {"blobId": "B1", "type": "application/pdf", "name": "plan.pdf",
             "disposition": "attachment"}]}))
    );
}

#[test]
#[ignore = "needs the local JMAP server: script/stalwart test"]
fn files_attached_here_are_uploaded_once_and_a_forward_refers_to_the_originals() {
    let Some(mut live) = live() else { return };
    let dir = tempfile::tempdir().unwrap();
    let to = "Friend <friend@example.com>";
    let rich = crate::rich::from_html(
        r#"<p>The plan, and the site:</p><p><img src="cid:site@here" alt="site.png"></p>"#,
    );
    let mut written = draft(to, "Site visit", &rich.to_text(), None);
    written.rich = Some(rich.to_json());
    let id = live.store.save_draft(None, &written, Utc::now()).unwrap();
    let source = dir.path().join("plan.pdf");
    std::fs::write(&source, b"%PDF-1.4 the plan").unwrap();
    let plan = live.store.attach_file(id, &source).unwrap();
    let png = include_bytes!("../../../assets/sample/weekly-byte-logo.png");
    let site = live
        .store
        .attach_data(id, "site.png", "image/png", png)
        .unwrap();
    live.store.set_content_id(site.id, "site@here").unwrap();
    live.cycle();
    let blob = |live: &Live, attachment: i64| live.store.attachment(attachment).unwrap().unwrap();
    let (plan_blob, site_blob) = (blob(&live, plan.id).blob_id, blob(&live, site.id).blob_id);
    assert!(plan_blob.is_some() && site_blob.is_some(), "uploaded");
    let parts = |live: &Live, jmap_id: &str| {
        let got = live.call(
            "Email/get",
            json!({"ids": [jmap_id], "properties": ["attachments", "bodyStructure"],
                   "bodyProperties": ["blobId", "type", "name", "cid", "disposition", "subParts"]}),
        );
        got["list"][0].clone()
    };
    let first = live.only_on_server("Site visit");
    let draft_parts = parts(&live, first["id"].as_str().unwrap());
    assert_eq!(
        draft_parts["bodyStructure"]["type"], "multipart/mixed",
        "{draft_parts}"
    );
    // A revision refers to the same blobs: nothing's uploaded again.
    written.body = "The plan, and the site, again.".into();
    live.store
        .save_draft(Some(id), &written, Utc::now())
        .unwrap();
    live.cycle();
    assert_eq!(blob(&live, plan.id).blob_id, plan_blob);
    let second = live.only_on_server("Site visit");
    assert_ne!(first["id"], second["id"]);
    assert_eq!(blob(&live, site.id).blob_id, site_blob);
    // (A server names a stored message's parts' blobs as it likes: Stalwart by the message.)
    let names = |parts: &Value| -> Vec<String> {
        let list = parts["attachments"].as_array().unwrap();
        let mut names: Vec<String> = list
            .iter()
            .map(|part| part["name"].as_str().unwrap().to_string())
            .collect();
        names.sort();
        names
    };
    assert_eq!(
        names(&parts(&live, second["id"].as_str().unwrap())),
        ["plan.pdf", "site.png"]
    );

    // Sent: the file and the photo with it, the photo inline in the HTML.
    live.store.send_draft(id, "", Utc::now()).unwrap();
    live.cycle();
    assert_eq!(live.store.pending_count().unwrap(), 0);
    let sent = parts(&live, &live.jmap_id(id));
    let structure = &sent["bodyStructure"];
    assert_eq!(structure["type"], "multipart/mixed", "{sent}");
    let related = &structure["subParts"][0]["subParts"][1];
    assert_eq!(related["type"], "multipart/related", "{sent}");
    assert_eq!(related["subParts"][1]["cid"], "site@here", "{sent}");
    assert_eq!(structure["subParts"][1]["name"], "plan.pdf", "{sent}");
    let message_id = live.only_on_server("Site visit")["messageId"].clone();
    assert_eq!(delivered_to_friend(&message_id), 1);

    // A forward of the plan's message: its files are the original's blobs, none uploaded.
    let original = live
        .store
        .email(live.email("The plan, attached", "received"))
        .unwrap()
        .unwrap();
    let forward = live
        .store
        .save_draft(
            None,
            &draft(to, "Fwd: The plan, attached", "See below.", None),
            Utc::now(),
        )
        .unwrap();
    let carried = live
        .store
        .carry_attachments(forward, &original.attachments)
        .unwrap();
    live.store.send_draft(forward, "", Utc::now()).unwrap();
    live.cycle();
    assert_eq!(live.store.pending_count().unwrap(), 0);
    let forwarded = parts(&live, &live.jmap_id(forward));
    let theirs: Vec<String> = (carried.iter())
        .filter(|row| row.content_id.is_none())
        .map(|row| row.name.clone())
        .collect();
    assert!(!theirs.is_empty());
    assert!(
        theirs.iter().all(|name| names(&forwarded).contains(name)),
        "{forwarded}"
    );

    // A blob the server hasn't got, and nothing here: it says which, and isn't sent.
    let lost = live
        .store
        .save_draft(None, &draft(to, "Lost", "Gone.", None), Utc::now())
        .unwrap();
    let mut gone = file(0, "gone.pdf", "application/pdf", None);
    gone.blob_id = Some("Gnothere".into());
    live.store.carry_attachments(lost, &[gone]).unwrap();
    live.store.send_draft(lost, "", Utc::now()).unwrap();
    live.cycle();
    let errors: Vec<Option<String>> = (queue(&live.path).into_iter())
        .filter(|(change, ..)| change == "send")
        .map(|(_, _, error, _)| error)
        .collect();
    assert_eq!(errors.len(), 1, "still to send");
    let error = errors[0].clone().unwrap_or_default();
    assert!(error.contains("gone.pdf"), "{error}");
}

#[test]
#[ignore = "needs the local JMAP server: script/stalwart test"]
fn attachments_download_from_the_server_and_are_kept() {
    let Some(mut live) = live() else { return };
    let plan = live
        .store
        .email(live.email("The plan, attached", "received"))
        .unwrap()
        .unwrap();
    let client = live.engine.connect().unwrap();
    for attachment in &plan.attachments {
        assert_eq!(live.store.downloaded(attachment), None);
        let progress = std::sync::atomic::AtomicU64::new(0);
        let blob = attachment.blob_id.as_deref().unwrap();
        let data =
            (client.download(blob, &attachment.name, &attachment.mime_type, &progress)).unwrap();
        assert_eq!(progress.into_inner(), data.len() as u64);
        let path = live.store.save_download(attachment, &data).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), data);
        assert_eq!(live.store.downloaded(attachment), Some(path));
    }
    let logo = (plan.attachments.iter())
        .find(|attachment| attachment.content_id.as_deref() == Some("logo@example.org"))
        .unwrap();
    let png = std::fs::read(live.store.downloaded(logo).unwrap()).unwrap();
    assert!(png.starts_with(b"\x89PNG"), "the inline image, decoded");
    live.cycle();
}

#[test]
#[ignore = "needs the local JMAP server: script/stalwart test"]
fn the_server_pushes_its_changes() {
    let Some(mut live) = live() else { return };
    let client = live.engine.connect().unwrap();
    let mut events = client.events("Email,Mailbox", 5).unwrap().expect("push");
    live.deliver(
        "From: Nina Novak <nina@example.org>\nTo: test@example.com\nSubject: Pushed\n\
         Message-ID: <pushed-1@example.org>\n\nHello.\n",
        &live.mailbox("inbox"),
    );
    // A ping every 5 s otherwise: six events, half a minute at most.
    for _ in 0..6 {
        let event = events.next().unwrap().expect("the stream goes on");
        if let Some(change) = event
            && change.changed.contains_key(&client.account)
        {
            assert!(change.changed[&client.account].contains_key("Email"));
            return;
        }
    }
    panic!("no change pushed");
}

#[test]
fn a_failed_push_stream_waits_for_the_next_poll() {
    let push = Push {
        running: Arc::new(AtomicBool::new(false)),
        heard: Arc::new(AtomicI64::new(100)),
        changed: Arc::new(AtomicI64::new(100)),
        retired: Arc::new(AtomicBool::new(false)),
    };
    assert!(push.should_wait(101));
    assert!(!push.should_wait(100 + POLL.as_secs() as i64));
    push.running.store(true, Ordering::Relaxed);
    assert!(push.should_wait(100 + POLL.as_secs() as i64));
    assert!(!push.should_wait(100 + 3 * i64::from(PING)));
}

#[test]
fn incomplete_or_unrelated_get_results_cannot_remove_mail() {
    let ids = ["M1".to_string(), "M2".to_string()];
    assert!(check_results(&ids, ids[..1].iter(), &ids[1..]).is_ok());
    assert!(check_results(&ids, ids[..1].iter(), &[]).is_err());
    assert!(check_results(&ids, ids.iter(), &ids[..1]).is_err());
    assert!(check_results(&ids, ids.iter(), &["M3".into()]).is_err());
}

#[test]
fn malformed_structured_addresses_cannot_add_recipients() {
    let list = Some(vec![jmap::EmailAddress {
        name: None,
        email: Some("first@example.com, second@example.com".into()),
    }]);
    let header = header_list(&list);
    assert_eq!(address::parse_list(&header).len(), 1);
    assert!(address::validate_recipients(&header, "", "").is_err());
}

#[test]
#[ignore = "needs the local JMAP server: script/stalwart test"]
fn restarting_sync_rechecks_the_messages_already_here() {
    let Some(mut live) = live() else { return };
    let gone = live.email("This week in Rust: 3 new crates", "received");
    let kept = live.email("Hello from a stranger", "received");
    live.call("Email/set", json!({"destroy": [live.jmap_id(gone)]}));
    live.update(&live.jmap_id(kept), json!({"keywords/$seen": true}));
    let client = live.engine.connect().unwrap();
    live.engine.initial(&client).unwrap();
    assert!(live.store.email(gone).unwrap().is_none());
    assert!(live.store.email(kept).unwrap().unwrap().seen);
}

/// A new database syncing with me@example.com, and a sync of it signed in to nothing with
/// `session`: for what it decides before a request (one that went would fail). And what it
/// tells the app.
fn offline(
    session: jmap::Session,
) -> (
    tempfile::TempDir,
    Store,
    Engine,
    async_channel::Receiver<Event>,
) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    let store = Store::open(&path).unwrap();
    let account = SyncAccount::new("http://127.0.0.1:9", "me@example.com");
    store.set_sync_account(&account).unwrap();
    // Its records are on the server already: only the queue is sent.
    store.records_on_the_server_already();
    let (mut engine, heard) = Engine::new(path.clone(), account, String::new());
    engine.store = Some(Store::open(&path).unwrap());
    engine.client = Some(Arc::new(Client::offline(session)));
    (dir, store, engine, heard)
}

/// Whether the sync told the app its messages changed (and nothing else) since it was asked
/// last.
fn told_changed(heard: &async_channel::Receiver<Event>) -> bool {
    let mut changed = false;
    while let Ok(event) = heard.try_recv() {
        changed |= matches!(event, Event::Changed);
    }
    changed
}

/// A message written here and sent to friend@example.com: what's queued for the server.
fn sent_here(store: &Store) -> EmailId {
    let to = "Friend <friend@example.com>";
    let id = store
        .save_draft(None, &draft(to, "Plans", "Saturday?", None), Utc::now())
        .unwrap();
    store.send_draft(id, "", Utc::now()).unwrap();
    id
}

/// The queue's rows: their attempts, errors and next tries.
fn queue(path: &std::path::Path) -> Vec<(String, u32, Option<String>, bool)> {
    let db = Connection::open(path).unwrap();
    let mut statement = db
        .prepare("SELECT change, attempts, last_error, retry_at IS NOT NULL FROM pending_changes")
        .unwrap();
    let rows = statement
        .query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .unwrap();
    rows.map(Result::unwrap).collect()
}

#[test]
fn a_read_only_account_tries_none_of_the_changes_made_here() {
    let (dir, store, mut engine, heard) = offline(jmap::test_session(
        &[jmap::CORE, jmap::MAIL, jmap::SUBMISSION],
        true,
    ));
    let id = sent_here(&store);
    let before = queue(&dir.path().join("mail.sqlite"));
    assert!(!before.is_empty());
    assert_eq!(
        store.email(id).unwrap().unwrap().unsent,
        Some(Unsent::Waiting)
    );
    // A request would fail (nothing's on loopback's port 9): none goes.
    engine.send_changes().unwrap();
    let after = queue(&dir.path().join("mail.sqlite"));
    assert_eq!(after.len(), before.len(), "all still queued");
    for (change, attempts, error, retry) in &after {
        assert_eq!((*attempts, *retry), (0, false), "{change}: untried");
        let held = (change == "send").then_some("the token is read-only");
        assert_eq!(error.as_deref(), held, "{change}");
    }
    assert_eq!(store.next_retry().unwrap(), None, "nothing to wake it");
    // The message says it isn't sent, and why; the views are told, once.
    assert_eq!(
        store.email(id).unwrap().unwrap().unsent,
        Some(Unsent::Refused {
            reason: "the token is read-only".into(),
            retry_at: None
        })
    );
    assert_eq!(store.refused_sends().unwrap(), 1);
    assert!(told_changed(&heard));
    engine.send_changes().unwrap();
    assert!(!told_changed(&heard), "nothing new to say");
}

#[test]
fn mine_in_the_trash_isnt_sent_from_there() {
    let (dir, store, mut engine, _) = offline(jmap::test_session(
        &[jmap::CORE, jmap::MAIL, jmap::SUBMISSION],
        false,
    ));
    let id = sent_here(&store);
    let send = (store.due_changes(Utc::now(), 10).unwrap().into_iter())
        .find(|pending| pending.change == Change::Send)
        .expect("due");
    let thread = store.thread_of(id).unwrap().unwrap();
    store
        .set_thread_state(thread, ThreadState::at(Mailbox::Trash))
        .unwrap();
    // The Trash's dates, a record, written already.
    store.records_on_the_server_already();
    // Taken as it was due, before it went there, and with the rest of the queue: not sent (a
    // request would fail: nothing's on loopback's port 9), nor tried.
    let client = engine.client.clone().unwrap();
    engine.send_mail(&client, &send).unwrap();
    engine.send_changes().unwrap();
    // Its move to the Trash is done (not on the server: nothing to tell it); its sending waits.
    let path = dir.path().join("mail.sqlite");
    assert_eq!(queue(&path), [("send".to_string(), 0, None, false)]);
    assert_eq!(store.next_retry().unwrap(), None, "nothing to wake it");
    assert_eq!(
        store.email(id).unwrap().unwrap().unsent,
        Some(Unsent::Trashed { reason: None })
    );
}

#[test]
fn a_token_that_cant_send_keeps_the_message_saying_why() {
    let (dir, store, mut engine, heard) =
        offline(jmap::test_session(&[jmap::CORE, jmap::MAIL], false));
    let id = sent_here(&store);
    engine.send_changes().unwrap();
    let queued = queue(&dir.path().join("mail.sqlite"));
    let send = (queued.iter())
        .find(|(change, ..)| change == "send")
        .expect("the send still queued");
    assert_eq!(send.2.as_deref(), Some("the token can't send mail"));
    assert!(send.3, "tried again later");
    let retry = store.next_retry().unwrap().expect("a next try");
    assert!(
        retry > Utc::now() + chrono::Duration::minutes(59),
        "in an hour"
    );
    // The message reads as not sent, saying why and when it's tried again; the views are told.
    let Some(Unsent::Refused { reason, retry_at }) = store.email(id).unwrap().unwrap().unsent
    else {
        panic!("not sent");
    };
    assert_eq!(reason, "the token can't send mail");
    assert_eq!(retry_at, Some(retry));
    assert!(told_changed(&heard));
    // A new token may: it's due now.
    assert_eq!(store.retry_now().unwrap(), 1);
    assert_eq!(store.next_retry().unwrap(), None);
    assert_eq!(store.due_changes(Utc::now(), 10).unwrap().len(), 1);
}

#[test]
fn without_an_identity_to_read_the_username_is_my_address() {
    let mut session = jmap::test_session(&[jmap::CORE, jmap::MAIL], false);
    session.username = "test@example.com".into();
    let (_dir, store, engine, _heard) = offline(session.clone());
    let client = Client::offline(session);
    let me = store.identity().unwrap();
    assert_eq!(me.email, "me@example.com");
    // A token that can't send asks for none (`Identity/get` is sending's).
    engine
        .who_i_am(&client, &jmap::Responses::of(Vec::new()))
        .unwrap();
    let me = store.identity().unwrap();
    assert_eq!(me.email, "test@example.com", "mine: my own mail is");
    assert_eq!(engine.store().sync_value("identity").unwrap(), None);

    // A username that isn't an address leaves me as I am.
    let mut session = jmap::test_session(&[jmap::CORE, jmap::MAIL], false);
    session.username = "test".into();
    engine
        .who_i_am(&Client::offline(session), &jmap::Responses::of(Vec::new()))
        .unwrap();
    assert_eq!(store.identity().unwrap().email, "test@example.com");

    // An identity read is who I am, its name too.
    let identities = json!({"state": "1", "list": [
        {"id": "i1", "name": "Me", "email": "me@example.com"}]});
    let answers = jmap::Responses::of(vec![("Identity/get".into(), identities, "i".into())]);
    engine.who_i_am(&client, &answers).unwrap();
    let me = store.identity().unwrap();
    assert_eq!(
        (me.name.as_str(), me.email.as_str()),
        ("Me", "me@example.com")
    );
    assert_eq!(
        engine.store().sync_value("identity").unwrap().as_deref(),
        Some("i1")
    );

    // With two addresses, the one I put first stays first as the sync starts over.
    let mine = store.me().unwrap().unwrap();
    let with = |addresses: &[&str]| crate::store::ContactEdit {
        id: Some(mine.id),
        name: "Me".into(),
        addresses: addresses.iter().map(ToString::to_string).collect(),
        ..Default::default()
    };
    store
        .save_contact(&with(&["work@example.com", "me@example.com"]))
        .unwrap();
    engine.who_i_am(&client, &answers).unwrap();
    assert_eq!(
        store.my_addresses().unwrap(),
        ["work@example.com", "me@example.com"]
    );

    // An identity for a whole domain is no address of mine.
    let identities = json!({"state": "1", "list": [
        {"id": "i2", "name": "Me", "email": "*@example.org"}]});
    let answers = jmap::Responses::of(vec![("Identity/get".into(), identities, "i".into())]);
    engine.who_i_am(&client, &answers).unwrap();
    let mine = store.my_addresses().unwrap();
    assert!(
        !mine.iter().any(|address| address.contains('*')),
        "{mine:?}"
    );
}

#[test]
fn mail_is_sent_as_the_identity_of_the_address_its_from() {
    let identity = |id: &str, email: &str| jmap::Identity {
        id: id.into(),
        name: String::new(),
        email: email.into(),
    };
    let identities = [
        identity("i1", "me@example.com"),
        identity("i2", "Work@example.com"),
        identity("i3", "*@example.org"),
    ];
    let sent_as = |from: &str| identity_for(&identities, from).map(|it| it.id.as_str());
    assert_eq!(sent_as("me@example.com"), Some("i1"));
    assert_eq!(sent_as("work@example.com"), Some("i2"));
    assert_eq!(sent_as("shop@example.org"), Some("i3"), "any at its domain");
    assert_eq!(sent_as("me@example.net"), Some("i1"), "none: the first");
    assert!(identity_for(&[], "me@example.com").is_none());
}

/// A new database syncing with a server that answers as `answer` does (`Fake`), whose mailboxes
/// are I(nbox), A(rchive), S(ent), D(rafts), T(rash) and W, the records'.
fn with_fake(
    answer: impl Fn(&str, &Value) -> Result<Value, &'static str> + Send + 'static,
) -> (tempfile::TempDir, Store, Engine, Fake) {
    let mailboxes = json!({"state": "m1", "list": [
        {"id": "I", "name": "Inbox", "role": "inbox"},
        {"id": "A", "name": "Archive", "role": "archive"},
        {"id": "S", "name": "Sent", "role": "sent"},
        {"id": "D", "name": "Drafts", "role": "drafts"},
        {"id": "T", "name": "Trash", "role": "trash"},
        {"id": "W", "name": records::MAILBOX}]});
    let fake = Fake::start(move |method, arguments| match method {
        "Mailbox/get" => Ok(mailboxes.clone()),
        _ => answer(method, arguments),
    });
    let capabilities = [jmap::CORE, jmap::MAIL, jmap::SUBMISSION];
    let (dir, store, mut engine, _heard) = offline(jmap::test_session(&capabilities, false));
    let client = Arc::new(fake.client(&capabilities));
    engine.client = Some(client.clone());
    engine.refresh_mailboxes(&client).unwrap();
    (dir, store, engine, fake)
}

/// A message in the Inbox as `Email/get` gives it, whole.
fn fake_email(id: &str, text: &str) -> Value {
    json!({"id": id, "blobId": format!("B{id}"), "threadId": format!("T{id}"),
           "mailboxIds": {"I": true}, "keywords": {}, "receivedAt": "2026-12-01T10:00:00Z",
           "messageId": [format!("{id}@example.org")],
           "from": [{"name": "Nina", "email": "nina@example.org"}],
           "to": [{"name": "Me", "email": "me@example.com"}], "subject": id,
           "bodyValues": {"t": {"value": text}},
           "textBody": [{"partId": "t", "type": "text/plain"}], "htmlBody": [],
           "attachments": [], "headers": []})
}

/// `Email/get`'s answer for the ids it's asked, each as `email` gives it.
fn got(arguments: &Value, email: impl Fn(&str) -> Value) -> Value {
    let list: Vec<Value> = (arguments["ids"].as_array().unwrap().iter())
        .map(|id| email(id.as_str().unwrap()))
        .collect();
    json!({"state": "e1", "list": list, "notFound": []})
}

/// `Email/set`'s answer that did all it was asked.
fn all_set(arguments: &Value) -> Value {
    let keys = |field: &str| arguments[field].as_object().into_iter().flatten();
    let created: Map<String, Value> = keys("create")
        .map(|(key, _)| (key.clone(), json!({"id": format!("made-{key}")})))
        .collect();
    let updated: Map<String, Value> = keys("update")
        .map(|(id, _)| (id.clone(), Value::Null))
        .collect();
    json!({"created": created, "updated": updated, "destroyed": arguments["destroy"]})
}

fn strings(ids: &[&str]) -> Vec<String> {
    ids.iter().map(ToString::to_string).collect()
}

/// The thread of the server's message `id`, moved here to the archive.
fn archive(store: &Store, id: &str) {
    let email = store.email_by_jmap_id(&id.parse().unwrap()).unwrap();
    let thread = store.thread_of(email.unwrap()).unwrap().unwrap();
    store
        .set_thread_state(thread, ThreadState::at(Mailbox::Archive))
        .unwrap();
}

#[test]
fn a_batch_too_large_for_one_answer_comes_in_by_halves() {
    let (_dir, store, mut engine, fake) = with_fake(|_, arguments| {
        Ok(got(arguments, |id| match id {
            "M3" => fake_email(id, &"x".repeat(10_000)),
            _ => fake_email(id, &format!("{}{BAD_BYTE}", "y".repeat(1000))),
        }))
    });
    let client = (fake.client(&[jmap::CORE, jmap::MAIL])).answers_up_to(6000);
    let ids = strings(&["M1", "M2", "M3", "M4", "M5"]);
    assert_eq!(engine.bring_in(&client, &ids, &[]).unwrap(), 4);
    let here = |id: &str| store.email_by_jmap_id(&id.parse().unwrap()).unwrap();
    assert_eq!(here("M3"), None, "too large by itself: left out");
    for id in ["M1", "M2", "M4", "M5"] {
        let email = store.email(here(id).expect("here")).unwrap().unwrap();
        assert!(email.body.len() > 1000, "{id} whole");
    }
}

#[test]
fn a_change_that_fails_by_itself_doesnt_hold_up_the_rest() {
    let (dir, store, mut engine, fake) = with_fake(|method, arguments| match method {
        "Email/get" => Ok(got(arguments, |id| fake_email(id, "Hello."))),
        "upload" => Err("413"),
        // Refused whole, whenever M2 is among them.
        "Email/set" if !arguments["update"]["M2"].is_null() => Err("invalidArguments"),
        _ => Ok(all_set(arguments)),
    });
    let client = engine.client.clone().unwrap();
    let ids = strings(&["M1", "M2", "M3"]);
    engine.bring_in(&client, &ids, &[]).unwrap();
    store.records_on_the_server_already();
    // A draft whose file the server doesn't take, and three moves after it.
    let written = draft("friend@example.com", "Plans", "Attached.", None);
    let id = store.save_draft(None, &written, Utc::now()).unwrap();
    store
        .attach_data(id, "plan.pdf", "application/pdf", b"%PDF")
        .unwrap();
    for id in &ids {
        archive(&store, id);
    }
    engine.send_changes().unwrap();
    let left = queue(&dir.path().join("mail.sqlite"));
    assert_eq!(left.len(), 2, "{left:?}");
    let (change, attempts, error, later) = &left[0];
    assert_eq!((change.as_str(), *attempts, *later), ("draft", 1, true));
    assert!(error.as_ref().unwrap().contains("413"), "{error:?}");
    let (change, attempts, error, later) = &left[1];
    assert_eq!(change, "mailbox=archive", "M2's");
    assert_eq!((*attempts, *later), (1, true));
    assert_eq!(error.as_deref(), Some("invalidArguments"));
    assert!(fake.asked("Email/set").len() > 1, "by halves");
}

#[test]
fn a_server_thats_down_ends_the_pass_with_nothing_put_off() {
    let (dir, store, mut engine, _fake) = with_fake(|_, _| Err("503"));
    let written = draft("friend@example.com", "Plans", "Attached.", None);
    let id = store.save_draft(None, &written, Utc::now()).unwrap();
    store
        .attach_data(id, "plan.pdf", "application/pdf", b"%PDF")
        .unwrap();
    assert!(engine.send_changes().is_err());
    let left = queue(&dir.path().join("mail.sqlite"));
    assert_eq!(left, [("draft".to_string(), 0, None, false)]);
}

#[test]
fn only_what_the_server_took_is_the_push_streams_to_tell_of() {
    let (_dir, store, mut engine, _fake) = with_fake(|method, arguments| match method {
        "Email/get" => Ok(got(arguments, |id| fake_email(id, "Hello."))),
        _ if !arguments["update"]["M1"].is_null() => {
            Ok(json!({"notUpdated": {"M1": {"type": "forbidden"}}}))
        }
        _ => Ok(all_set(arguments)),
    });
    let client = engine.client.clone().unwrap();
    engine
        .bring_in(&client, &strings(&["M1", "M2"]), &[])
        .unwrap();
    store.records_on_the_server_already();
    let retired = Arc::new(AtomicBool::new(false));
    engine.push = Some(Push {
        running: Arc::new(AtomicBool::new(true)),
        heard: Arc::new(AtomicI64::new(0)),
        changed: Arc::new(AtomicI64::new(0)),
        retired: retired.clone(),
    });
    archive(&store, "M1");
    engine.send_changes().unwrap();
    assert_eq!(engine.echo, None, "refused: nothing to tell of");
    archive(&store, "M2");
    engine.send_changes().unwrap();
    assert!(engine.echo.is_some());

    // Silent for long: another stream takes its place, and it's let go.
    engine.echo = None;
    let mut session = jmap::test_session(&[jmap::CORE, jmap::MAIL], false);
    session.event_source_url = "http://127.0.0.1:9/events".into();
    engine.listen(&Arc::new(Client::offline(session)));
    assert!(retired.load(Ordering::Relaxed));
}

#[test]
fn mine_put_back_in_sent_is_no_draft_there() {
    let (_dir, store, mut engine, fake) = with_fake(|method, arguments| match method {
        "Email/get" => Ok(got(arguments, |id| {
            let mut email = fake_email(id, "Hello.");
            email["mailboxIds"] = json!({"S": true});
            email["from"] = json!([{"email": "me@example.com"}]);
            email
        })),
        _ => Ok(all_set(arguments)),
    });
    let client = engine.client.clone().unwrap();
    engine.bring_in(&client, &strings(&["M1"]), &[]).unwrap();
    store.records_on_the_server_already();
    let id = (store.email_by_jmap_id(&"M1".parse().unwrap()).unwrap()).unwrap();
    // Another app makes a draft of it: it's put back.
    let (drafts, keywords) = (strings(&["D"]), strings(&["$draft"]));
    store
        .update_from_server(&engine.map, id, &drafts, &keywords)
        .unwrap();
    engine.send_changes().unwrap();
    let asked = fake.asked("Email/set");
    let patch = &asked.last().unwrap()["update"]["M1"];
    assert_eq!(patch["mailboxIds/S"], true, "{patch}");
    assert!(patch.as_object().unwrap().contains_key("keywords/$draft"));
    assert_eq!(patch["keywords/$draft"], Value::Null);
}

/// A record's message as `Email/get` gives it, in their mailbox, its JSON the blob `blob`.
fn fake_record(id: &str, header: &str, blob: Option<&str>) -> Value {
    let mut email = fake_email(id, "A record.");
    email["mailboxIds"] = json!({"W": true});
    email["headers"] =
        json!([{"name": crate::store::records::HEADER, "value": format!(" {header}")}]);
    if let Some(blob) = blob {
        email["attachments"] = json!([{"blobId": blob, "type": crate::store::records::FILE_TYPE,
                                       "name": crate::store::records::FILE_NAME}]);
    }
    email
}

#[test]
fn the_records_mailbox_waterway_made_is_renamed_if_its_records_are_known() {
    let refuses = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let refusing = refuses.clone();
    let fake = Fake::start(move |method, arguments| match method {
        "Mailbox/get" => Ok(json!({"state": "m1", "list": [
            {"id": "I", "name": "Inbox", "role": "inbox"},
            {"id": "C", "name": crate::store::records::EARLIER_MAILBOX, "parentId": "I"},
            {"id": "W", "name": crate::store::records::EARLIER_MAILBOX}]})),
        _ if refusing.load(std::sync::atomic::Ordering::Relaxed) => {
            Ok(json!({"notUpdated": {"W": {"type": "forbidden"}}}))
        }
        _ => Ok(all_set(arguments)),
    });
    let capabilities = [jmap::CORE, jmap::MAIL, jmap::SUBMISSION];
    let (_dir, store, mut engine, _heard) = offline(jmap::test_session(&capabilities, false));
    let client = fake.client(&capabilities);

    // No record of this database's is on the server: a folder of that name is someone's own.
    store.no_records_on_the_server();
    engine.refresh_mailboxes(&client).unwrap();
    assert_eq!(engine.records_mailbox, None);
    assert_eq!(fake.asked("Mailbox/set"), Vec::<Value>::new());

    store.records_on_the_server_already();
    engine.refresh_mailboxes(&client).unwrap();
    assert_eq!(engine.records_mailbox.as_deref(), Some("W"));
    let asked = fake.asked("Mailbox/set");
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["update"], json!({"W": {"name": records::MAILBOX}}));

    // Refused, it's used by its earlier name.
    refuses.store(true, std::sync::atomic::Ordering::Relaxed);
    engine.refresh_mailboxes(&client).unwrap();
    assert_eq!(engine.records_mailbox.as_deref(), Some("W"));
}

#[test]
fn a_record_that_cant_be_read_is_left_and_the_mail_comes_in() {
    let (_dir, store, mut engine, _fake) = with_fake(|method, arguments| match method {
        "download" => Ok(json!({"bytes": b"not a record".to_vec()})),
        _ => Ok(got(arguments, |id| match id {
            "R1" => fake_record(id, "contact urn:uuid:1; rev=1", None),
            "R2" => fake_record(id, "contact urn:uuid:2; rev=1", Some("B2")),
            _ => fake_email(id, "Hello."),
        })),
    });
    let client = engine.client.clone().unwrap();
    let ids = strings(&["R1", "M1", "R2"]);
    assert_eq!(engine.bring_in(&client, &ids, &[]).unwrap(), 1);
    assert_eq!(store.server_messages().unwrap(), 1, "the mail, no record");
}

#[test]
fn starting_over_reads_the_records_again() {
    let file = crate::store::records::RecordFile {
        wavelope: crate::store::records::FORMAT,
        kind: "contact".into(),
        uid: "urn:uuid:nina".into(),
        revision: 3,
        updated: Utc::now(),
        database: "another".into(),
        fields: json!({"name": "Nina", "addresses": ["nina@example.org"], "approved": true}),
    };
    let packed = file.pack().unwrap();
    let (_dir, store, mut engine, fake) = with_fake(move |method, arguments| match method {
        "Email/changes" | "Mailbox/changes" => Err("cannotCalculateChanges"),
        "Email/query" if arguments["filter"]["inMailbox"] == "W" => {
            let ids = match arguments["position"].as_u64() {
                Some(0) => vec!["R1"],
                _ => Vec::new(),
            };
            Ok(json!({"ids": ids, "queryState": "q1"}))
        }
        "Email/query" => Ok(json!({"ids": [], "queryState": "q1", "total": 0})),
        "Identity/get" => Ok(json!({"state": "i", "list": []})),
        "download" => Ok(json!({"bytes": packed})),
        _ => Ok(got(arguments, |id| {
            fake_record(id, "contact urn:uuid:nina; rev=3", Some("B1"))
        })),
    });
    store.set_sync_value("email_state", "long ago").unwrap();
    engine
        .read_records(&engine.client.clone().unwrap())
        .unwrap();
    let nina = store.contact_of("nina@example.org").unwrap().unwrap();
    assert!(store.contact(nina).unwrap().unwrap().approved);
    let before = fake.asked("download").len();
    // Another Mac's change while the server's changes were lost: read as it starts over.
    store
        .set_sync_value("records_read", &crate::store::records::FORMAT.to_string())
        .unwrap();
    assert!(!engine.records_to_read().unwrap());
    let listed = |fake: &Fake| {
        (fake.asked("Email/query").iter())
            .filter(|query| query["filter"]["inMailbox"] == "W" && query["position"] == 0)
            .count()
    };
    let lists = listed(&fake);
    engine.pull(&engine.client.clone().unwrap()).unwrap();
    assert_eq!(listed(&fake), lists + 1);
    assert_eq!(fake.asked("download").len(), before, "the one it has");
    assert_eq!(
        store.sync_value("email_state").unwrap().as_deref(),
        Some("e1")
    );
    assert!(!engine.records_to_read().unwrap());
}

#[test]
fn a_list_is_gone_through_to_its_end_however_few_the_server_gives_at_once() {
    let changed = AtomicBool::new(false);
    let (_dir, _store, engine, fake) = with_fake(move |_, arguments| {
        let position = arguments["position"].as_u64().unwrap() as usize;
        // It changes once, after the first page.
        let state = match position == 0 && !changed.swap(true, Ordering::Relaxed) {
            true => "q1",
            false => "q2",
        };
        let ids: Vec<String> = (position..5).take(2).map(|n| format!("C{n}")).collect();
        Ok(json!({"ids": ids, "queryState": state}))
    });
    let client = engine.client.clone().unwrap();
    let ids = (engine.list_all(&client, "ContactCard/query", &json!({"accountId": "u1"}))).unwrap();
    assert_eq!(ids, ["C0", "C1", "C2", "C3", "C4"]);
    let positions: Vec<Value> = (fake.asked("ContactCard/query").iter())
        .map(|query| query["position"].clone())
        .collect();
    assert_eq!(positions, [0, 2, 0, 2, 4, 5], "begun again");
}

#[test]
fn records_are_written_in_batches_the_server_takes() {
    let (dir, store, mut engine, fake) = with_fake(|method, arguments| match method {
        "upload" => Ok(json!({"blobId": "B1"})),
        _ => {
            let mut set = all_set(arguments);
            // Each made has an id of its own.
            for (key, made) in set["created"].as_object_mut().unwrap() {
                let header = &arguments["create"][key]["messageId"][0];
                made["id"] = json!(header.as_str().unwrap().replace(['@', '.'], "-"));
            }
            Ok(set)
        }
    });
    let mut session = jmap::test_session(&[jmap::CORE, jmap::MAIL], false);
    session.capabilities.insert(
        jmap::CORE.into(),
        json!({"maxObjectsInSet": 4, "maxObjectsInGet": 4}),
    );
    let mut client = fake.client(&[jmap::CORE, jmap::MAIL]);
    client.session.capabilities = session.capabilities;
    for n in 0..5 {
        let edit = crate::store::ContactEdit {
            name: format!("Friend {n}"),
            addresses: vec![format!("friend{n}@example.com")],
            ..Default::default()
        };
        store.save_contact(&edit).unwrap();
    }
    let db = Connection::open(dir.path().join("mail.sqlite")).unwrap();
    for n in 0..9 {
        db.execute(
            "INSERT INTO stale_records (jmap_id) VALUES (?1)",
            [format!("old-{n}")],
        )
        .unwrap();
    }
    engine.write_records(&client).unwrap();
    let asked = fake.asked("Email/set");
    for set in &asked {
        let objects =
            set["create"].as_object().unwrap().len() + set["destroy"].as_array().unwrap().len();
        assert!((1..=4).contains(&objects), "{objects}");
    }
    assert_eq!(store.stale_records().unwrap(), Vec::<String>::new());
    let written: i64 = db
        .query_row(
            "SELECT count(*) FROM records WHERE kind = 'contact' AND jmap_id IS NULL",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(written, 0, "all of them written");
}

#[test]
fn a_mailbox_with_a_role_is_that_whatever_its_name() {
    let mailbox = |id: &str, name: &str, role: Option<&str>| jmap::Mailbox {
        id: id.into(),
        name: name.into(),
        parent_id: None,
        role: role.map(String::from),
    };
    let ours = map_mailboxes(&[
        mailbox("a", "News", Some("archive")),
        mailbox("b", "news", None),
        mailbox("c", "Blocked", Some("junk")),
    ]);
    assert_eq!(ours[&Mailbox::Archive], "a");
    assert_eq!(ours[&Mailbox::News], "b");
    assert_eq!(ours[&Mailbox::Junk], "c");
    assert!(!ours.contains_key(&Mailbox::Blocked), "not two in one");
}

#[test]
#[ignore = "needs the local JMAP server: script/stalwart test"]
fn each_messages_headers_are_kept_and_asked_for_where_theyre_missing() {
    let Some(mut live) = live() else { return };
    let inbox = live.mailbox("inbox");
    // Mail from me, with Fastmail's word that it passed at the top, a sender's own under it.
    live.deliver(
        "Authentication-Results: phl-mx-02.messagingengine.com;\n    dkim=pass \
         header.d=example.com;\n    dmarc=pass (p=none) header.from=example.com\n\
         Authentication-Results: mx.example.org; dmarc=fail header.from=example.com\n\
         From: Test <test@example.com>\nTo: test@example.com\nSubject: Passed\n\
         Message-ID: <passed@example.com>\nDate: Mon, 14 Dec 2026 09:00:00 +0000\n\n\
         A note to myself.\n",
        &inbox,
    );
    live.pass();
    let passed = live.email("Passed", "received");
    let headers = |live: &Live| -> Option<String> {
        live.db()
            .query_row(
                "SELECT headers FROM emails WHERE id = ?1",
                [passed],
                |row| row.get(0),
            )
            .unwrap()
    };
    // Kept as the server gave them, in order, folded as they were.
    let kept = headers(&live).expect("kept");
    assert_eq!(
        crate::headers::values(&kept, "Authentication-Results"),
        [
            " phl-mx-02.messagingengine.com;\r\n    dkim=pass header.d=example.com;\r\n    \
             dmarc=pass (p=none) header.from=example.com",
            " mx.example.org; dmarc=fail header.from=example.com",
        ]
    );
    assert_eq!(crate::headers::values(&kept, "Subject"), [" Passed"]);
    // This server's word isn't taken, Fastmail's name at the top or not: nothing loads.
    let remote = |live: &Live| {
        let email = live.store.email(passed).unwrap().unwrap();
        live.store.remote_content(&email)
    };
    assert_eq!(remote(&live), RemoteContent::Blocked);
    // Brought in by an older Wavelope, none kept: the sync asks for them as it goes on, the
    // fixtures' too.
    live.db()
        .execute("UPDATE emails SET headers = NULL", [])
        .unwrap();
    assert!(!live.store.without_headers(100).unwrap().is_empty());
    live.pass();
    assert_eq!(headers(&live), Some(kept));
    assert_eq!(live.store.without_headers(100).unwrap(), []);
}

impl Live {
    /// The server's records: each message's header and mailboxes, by its id.
    fn records_on_server(&self) -> Vec<(String, String, Value)> {
        let mailbox = self.mailbox(records::MAILBOX);
        let queried = self.call(
            "Email/query",
            json!({"filter": {"inMailbox": mailbox}, "limit": 100}),
        );
        let got = self.call(
            "Email/get",
            json!({"ids": queried["ids"],
                   "properties": ["id", "mailboxIds", "keywords", "subject",
                                  format!("header:{}:asText", crate::store::records::HEADER)]}),
        );
        let header = format!("header:{}:asText", crate::store::records::HEADER);
        let mut records: Vec<(String, String, Value)> = (got["list"].as_array().unwrap().iter())
            .map(|email| {
                let text = email[&header]
                    .as_str()
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                (
                    email["id"].as_str().unwrap().to_string(),
                    text,
                    email.clone(),
                )
            })
            .collect();
        records.sort_by(|a, b| a.1.cmp(&b.1));
        records
    }

    fn uid_of(&self, contact: crate::store::ContactId) -> String {
        self.store
            .record_of(contact)
            .unwrap()
            .expect("a record")
            .uid
    }
}

#[test]
#[ignore = "needs the local JMAP server: script/stalwart test"]
fn records_go_from_one_mac_to_another_in_a_mailbox_of_their_own() {
    let Some(mut a) = live() else { return };
    let (server, token) = server().unwrap();
    // Jana, whom the mail brought in approved (I wrote to her), is written with the next pass.
    a.pass();
    // This database's records: mine, Jana's, the prize's sender's (a spammer, as their mail
    // came in as spam) and one of each kind, in a mailbox of their own that isn't subscribed,
    // read, none of them mail.
    let mailbox = a.mailbox(records::MAILBOX);
    let got = a.call("Mailbox/get", json!({"ids": [mailbox]}));
    assert_eq!(got["list"][0]["isSubscribed"], false, "{got}");
    assert_eq!(got["list"][0]["parentId"], Value::Null);
    let first = a.records_on_server();
    let headers: Vec<&str> = first.iter().map(|(_, header, _)| header.as_str()).collect();
    assert_eq!(headers.len(), 8, "{headers:?}");
    let jana = a.store.contact_of("jana@example.sk").unwrap().unwrap();
    assert!(headers.contains(&&*format!("contact {}; rev=1", a.uid_of(jana))));
    let prize = a
        .store
        .contact_of("winner@prizes.example")
        .unwrap()
        .unwrap();
    assert!(headers.contains(&&*format!("contact {}; rev=1", a.uid_of(prize))));
    for kind in ["signatures", "language_rules", "words", "settings", "trash"] {
        assert!(headers.contains(&&*format!("{kind}; rev=1")), "{headers:?}");
    }
    let me = a.store.me().unwrap().unwrap().id;
    assert!(headers.contains(&&*format!("contact {}; rev=1", a.uid_of(me))));
    for (_, _, email) in &first {
        assert_eq!(email["keywords"]["$seen"], true);
        assert_eq!(email["subject"], crate::store::records::SUBJECT);
    }
    let not_mail = |live: &Live| {
        (live.subjects().iter()).all(|subject| subject != crate::store::records::SUBJECT)
    };
    assert!(not_mail(&a));

    // Approved, a signature, a thread trashed from the inbox: written as each next revision,
    // the one before gone; the thread's messages say where it came from.
    let lukas = a.email("Hello from a stranger", "received");
    let sender = a.store.sender_of(lukas).unwrap().unwrap().contact_id;
    a.store.set_sender_approved(sender, true).unwrap();
    a.store
        .set_signature(Language::EnglishUs, "Best,\nTest")
        .unwrap();
    let digest = a.email("This week in Rust: 3 new crates", "received");
    let trashed_at = Utc::now() - chrono::Duration::days(3);
    a.store
        .set_thread_state(
            a.store.thread_of(digest).unwrap().unwrap(),
            ThreadState {
                trash: Some(crate::store::TrashEntry {
                    from: Some(Mailbox::Inbox),
                    at: trashed_at,
                }),
                ..ThreadState::at(Mailbox::Trash)
            },
        )
        .unwrap();
    a.pass();
    let records = a.records_on_server();
    let headers: Vec<&str> = records
        .iter()
        .map(|(_, header, _)| header.as_str())
        .collect();
    assert_eq!(headers.len(), 9, "{headers:?}");
    assert!(headers.contains(&"signatures; rev=2"), "{headers:?}");
    assert!(headers.contains(&"trash; rev=2"), "{headers:?}");
    assert!(headers.contains(&&*format!("contact {}; rev=1", a.uid_of(sender))));
    let trashed = a.only_on_server("This week in Rust: 3 new crates");
    assert_eq!(
        trashed["keywords"]["wavelope_trashed_from_inbox"], true,
        "{trashed}"
    );
    assert!(has(&trashed, "mailboxIds", &a.mailbox("trash")));

    // Another Mac: all of it, before its mail, and none of it mail.
    let mut b = another(server.clone(), token.clone());
    b.cycle();
    assert!(not_mail(&b));
    let lukas_b = b.email("Hello from a stranger", "received");
    let sender_b = b.store.sender_of(lukas_b).unwrap().unwrap();
    assert!(sender_b.approved);
    assert_eq!(b.uid_of(sender_b.contact_id), a.uid_of(sender));
    assert_eq!(
        b.store.signature(Language::EnglishUs).unwrap(),
        "Best,\nTest"
    );
    let digest_b = b.email("This week in Rust: 3 new crates", "received");
    let state = b
        .store
        .thread_state(b.store.thread_of(digest_b).unwrap().unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(state.mailbox, Some(Mailbox::Trash));
    let trash = state.trash.expect("trashed, from somewhere");
    assert_eq!(trash.from, Some(Mailbox::Inbox));
    assert_eq!(
        trash.at.timestamp_millis(),
        trashed_at.timestamp_millis(),
        "when, as the first Mac had it"
    );
    let me_b = b.store.me().unwrap().unwrap().id;
    assert_eq!(b.uid_of(me_b), a.uid_of(me), "mine is the account's");
    // Nothing written back: it's as the server has it.
    b.pass();
    assert_eq!(b.records_on_server(), records);

    // Blocked there: here too, as the next pass brings it.
    b.store
        .set_sender_blocked(sender_b.contact_id, true)
        .unwrap();
    b.pass();
    a.pass();
    let here = a.store.sender_of(lukas).unwrap().unwrap();
    assert!(here.blocked && !here.approved);
    assert_eq!(a.place(lukas), Mailbox::Blocked);
    let contact = format!("contact {}; rev=2", a.uid_of(sender));
    assert!(
        a.records_on_server()
            .iter()
            .any(|(_, header, _)| *header == contact)
    );
    assert_eq!(a.records_on_server().len(), 9, "the revision before gone");

    // A record another app moves to the Inbox is moved back.
    let (id, ..) = a.records_on_server().into_iter().next().unwrap();
    a.update(&id, json!({"mailboxIds": {a.mailbox("inbox"): true}}));
    a.pass();
    let (_, _, email) = (a.records_on_server().into_iter())
        .find(|(other, ..)| *other == id)
        .expect("back in its mailbox");
    assert_eq!(email["mailboxIds"].as_object().unwrap().len(), 1);
    assert!(not_mail(&a));

    // One deleted by another app is written again, the next revision.
    let signatures = |live: &Live| {
        (live.records_on_server().into_iter())
            .find(|(_, header, _)| header.starts_with("signatures;"))
    };
    let (id, header, _) = signatures(&a).unwrap();
    let set = a.call("Email/set", json!({"destroy": [id]}));
    assert!(set["notDestroyed"].is_null(), "{set}");
    a.pass();
    let (again, written, _) = signatures(&a).expect("written again");
    assert_ne!(again, id);
    assert_eq!(header, "signatures; rev=2");
    assert_eq!(written, "signatures; rev=3");
}

/// friend@example.com, whose mail to test@example.com the server delivers.
fn friend() -> Client {
    let (server, _) = server().unwrap();
    let token = std::env::var("WAVELOPE_JMAP_FRIEND_TOKEN").expect("friend's token");
    Client::connect(&server, &token).unwrap()
}

/// friend@example.com sends test@example.com a message that says it's `file`'s record, with its
/// JSON attached as a record's is, called `subject`.
fn send_forged(friend: &Client, file: &crate::store::records::RecordFile, subject: &str) {
    use crate::store::records::{FILE_NAME, FILE_TYPE, HEADER};
    let blob = friend.upload(&file.pack().unwrap(), FILE_TYPE).unwrap();
    let mailboxes = friend
        .request(vec![
            call("Mailbox/get", json!({"accountId": friend.account}), "m"),
            call("Identity/get", json!({"accountId": friend.account}), "i"),
        ])
        .unwrap();
    let got: jmap::Got<jmap::Mailbox> = mailboxes.get("m").unwrap();
    let drafts = (got.list.iter())
        .find(|mailbox| mailbox.role.as_deref() == Some("drafts"))
        .expect("friend's drafts");
    let identities: jmap::Got<jmap::Identity> = mailboxes.get("i").unwrap();
    let email = json!({
        "mailboxIds": {&drafts.id: true},
        "from": [{"name": "Friend", "email": "friend@example.com"}],
        "to": [{"email": "test@example.com"}],
        "subject": subject,
        format!("header:{HEADER}:asText"): file.header().unwrap().format(),
        "bodyValues": {"t": {"value": "Hello."}},
        "textBody": [{"partId": "t", "type": "text/plain"}],
        "attachments": [{"blobId": blob, "type": FILE_TYPE, "name": FILE_NAME,
                         "disposition": "attachment"}],
    });
    let sent = friend
        .request(vec![
            call(
                "Email/set",
                json!({"accountId": friend.account, "create": {"m": email}}),
                "e",
            ),
            call(
                "EmailSubmission/set",
                json!({"accountId": friend.account,
                       "create": {"s": {"identityId": identities.list[0].id, "emailId": "#m"}},
                       "onSuccessDestroyEmail": ["#s"]}),
                "s",
            ),
        ])
        .unwrap();
    let submitted: jmap::Set = sent.get("s").unwrap();
    assert!(submitted.created.contains_key("s"), "{submitted:?}");
}

#[test]
#[ignore = "needs the local JMAP server: script/stalwart test"]
fn mail_delivered_with_a_records_header_is_mail_and_changes_nothing() {
    use crate::store::records::RecordFile;
    let Some(mut live) = live() else { return };
    live.pass();
    let (records, inbox) = (live.mailbox(records::MAILBOX), live.mailbox("inbox"));
    let before = live.records_on_server();
    let forged = |kind: &str, uid: &str, fields: Value| RecordFile {
        wavelope: 1,
        kind: kind.into(),
        uid: uid.into(),
        revision: 100,
        updated: Utc::now() + chrono::Duration::days(365),
        database: "zzz".into(),
        fields,
    };
    let approves = forged(
        "contact",
        "urn:uuid:00000000-0000-4000-8000-000000000000",
        json!({"name": "Eve", "addresses": ["eve@example.org"], "approved": true}),
    );
    let signs = forged(
        "signatures",
        "signatures",
        json!({"signatures": {"en_US": "Buy now"}}),
    );
    let friend = friend();
    send_forged(&friend, &approves, "Approve me");
    send_forged(&friend, &signs, "Sign this");
    for _ in 0..100 {
        if live.on_server("Approve me").len() + live.on_server("Sign this").len() == 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    // As the server files `test+wavelope@`: straight in the records' mailbox.
    let signs = live.only_on_server("Sign this")["id"].clone();
    let in_records = json!({"mailboxIds": {&records: true}});
    live.update(signs.as_str().unwrap(), in_records.clone());

    live.cycle();
    let not_changed = |live: &Live| {
        assert_eq!(live.store.contact_of("eve@example.org").unwrap(), None);
        assert_eq!(live.store.signature(Language::EnglishUs).unwrap(), "");
    };
    not_changed(&live);
    assert_eq!(
        live.place(live.email("Approve me", "received")),
        Mailbox::Inbox
    );
    live.email("Sign this", "received");
    let there = live.only_on_server("Approve me");
    assert!(has(&there, "mailboxIds", &inbox), "left there: {there}");
    let mut ours = live.records_on_server();
    ours.retain(|(id, ..)| *id != signs);
    assert_eq!(ours, before, "none written, destroyed or replaced");

    // A database new to the account, which reads the records' mailbox whole, does the same.
    let (server, token) = server().unwrap();
    let mut other = another(server, token);
    other.cycle();
    not_changed(&other);
    other.email("Approve me", "received");
    other.email("Sign this", "received");
}

impl Live {
    /// The address book's cards, as another app sees them: by their uid.
    fn cards(&self) -> HashMap<String, Value> {
        let got = self.call("ContactCard/get", json!({"ids": null}));
        (got["list"].as_array().unwrap().iter())
            .map(|card| (card["uid"].as_str().unwrap().to_string(), card.clone()))
            .collect()
    }

    /// Every card deleted, as a test starts.
    fn clear_cards(&self) {
        let ids: Vec<Value> = self
            .cards()
            .values()
            .map(|card| card["id"].clone())
            .collect();
        if !ids.is_empty() {
            let set = self.call("ContactCard/set", json!({"destroy": ids}));
            assert!(set["notDestroyed"].is_null(), "{set}");
        }
    }

    /// A card made on the phone: its id.
    fn phone_card(&self, uid: &str, name: &str, email: &str) -> String {
        let books = self.call("AddressBook/get", json!({}));
        let book = (books["list"].as_array().unwrap().iter())
            .find(|book| book["isDefault"] == true)
            .unwrap_or(&books["list"][0])["id"]
            .clone();
        let set = self.call(
            "ContactCard/set",
            json!({"create": {"p": {"@type": "Card", "version": "1.0", "uid": uid,
                                    "kind": "individual", "addressBookIds": {book.as_str().unwrap(): true},
                                    "name": {"full": name},
                                    "emails": {"e": {"address": email}}}}}),
        );
        set["created"]["p"]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("{set}"))
            .to_string()
    }
}

#[test]
#[ignore = "needs the local JMAP server: script/stalwart test"]
fn approved_contacts_are_cards_and_cards_made_elsewhere_approve_them() {
    use crate::store::cards::NEWS_GROUP;
    // Seeding clears the address book. A card made on the phone for the stranger, before
    // Wavelope first reads it.
    let Some(mut a) = seeded() else { return };
    assert!(a.cards().is_empty());
    let phone = a.phone_card("phone-lukas", "Lukas B.", "lukas@example.net");
    a.cycle();
    a.pass();
    let lukas = a.email("Hello from a stranger", "received");
    let lukas = a.store.sender_of(lukas).unwrap().unwrap().contact_id;
    assert!(
        a.store.contact(lukas).unwrap().unwrap().approved,
        "approved by the card"
    );
    // Approved contacts and me: a card each, their record's uid. Lukas has one: no second.
    let cards = a.cards();
    let me = a.store.me().unwrap().unwrap().id;
    let jana = a.store.contact_of("jana@example.sk").unwrap().unwrap();
    for contact in [me, jana] {
        let uid = a.uid_of(contact);
        assert!(cards.contains_key(&uid), "{contact}'s card: {cards:?}");
    }
    let janas = &cards[&a.uid_of(jana)];
    assert_eq!(janas["name"]["full"], "Jana Nováková", "{janas}");
    assert_eq!(janas["emails"]["e1"]["address"], "jana@example.sk");
    assert_eq!(
        cards.len(),
        4,
        "me, Jana, Lukas's from the phone, the group: {cards:?}"
    );
    let group = &cards[NEWS_GROUP];
    assert_eq!(group["kind"], "group");
    assert_eq!(group["name"]["full"], "News");

    // In the news here: the group's member.
    a.store.set_sender_news(jana, true).unwrap();
    a.store.set_sender_news(lukas, true).unwrap();
    a.pass();
    let members = &a.cards()[NEWS_GROUP]["members"];
    assert_eq!(members[a.uid_of(jana)], true, "{members}");
    assert_eq!(members["phone-lukas"], true, "{members}");

    // Her name fixed on the phone: hers here.
    let janas_id = janas["id"].as_str().unwrap().to_string();
    let set = a.call(
        "ContactCard/set",
        json!({"update": {&janas_id: {"name": {"@type": "Name", "full": "Jana N."}}}}),
    );
    assert!(set["notUpdated"].is_null(), "{set}");
    a.pass();
    assert_eq!(a.store.contact(jana).unwrap().unwrap().name, "Jana N.");
    // Her picture here: on her card.
    let picture = {
        let image = image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 30, 30, 255]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        png
    };
    let contact = a.store.contact(jana).unwrap().unwrap();
    a.store
        .save_contact(&crate::store::ContactEdit {
            id: Some(jana),
            name: contact.name,
            addresses: contact.addresses,
            picture: crate::store::PictureEdit::Set(picture.clone()),
            ..crate::store::ContactEdit::default()
        })
        .unwrap();
    a.pass();
    let card = &a.cards()[&a.uid_of(jana)];
    let blob = card["media"]["photo"]["blobId"]
        .as_str()
        .unwrap_or_else(|| panic!("{card}"));
    let downloaded = a
        .other
        .download(
            blob,
            "photo",
            "image/png",
            &std::sync::atomic::AtomicU64::new(0),
        )
        .unwrap();
    assert_eq!(downloaded, picture);
    // Read back, it's the picture she has: not written again.
    a.pass();
    assert_eq!(a.store.cards_to_write().unwrap().write.len(), 0);

    // A second address of Lukas's here: on the phone's card, which is his, its entry kept;
    // no second card.
    let contact = a.store.contact(lukas).unwrap().unwrap();
    a.store
        .save_contact(&crate::store::ContactEdit {
            id: Some(lukas),
            name: contact.name,
            addresses: vec!["lukas@example.net".into(), "lukas@work.example".into()],
            ..crate::store::ContactEdit::default()
        })
        .unwrap();
    a.pass();
    let cards = a.cards();
    let phones = &cards["phone-lukas"];
    assert_eq!(
        phones["emails"]["e"]["address"], "lukas@example.net",
        "{phones}"
    );
    assert_eq!(
        phones["emails"]["w2"]["address"], "lukas@work.example",
        "{phones}"
    );
    assert_eq!(phones["emails"]["w2"]["pref"], 2, "{phones}");
    assert_eq!(phones["name"]["full"], "Lukas B.");
    assert_eq!(cards.len(), 4, "{cards:?}");

    // Lukas's card deleted on the phone (or by Fastmail's Block): a new sender again.
    let set = a.call("ContactCard/set", json!({"destroy": [phone]}));
    assert!(set["notDestroyed"].is_null(), "{set}");
    a.pass();
    assert!(!a.store.contact(lukas).unwrap().unwrap().approved);
    // Jana taken back to New senders here: Wavelope's card of hers goes, and from the group.
    a.store.set_sender_approved(jana, false).unwrap();
    a.pass();
    let cards = a.cards();
    assert!(!cards.contains_key(&a.uid_of(jana)), "{cards:?}");
    assert!(
        cards[NEWS_GROUP]["members"]
            .as_object()
            .is_none_or(|members| members.is_empty())
    );
    // And the next read doesn't approve her again.
    a.pass();
    assert!(!a.store.contact(jana).unwrap().unwrap().approved);
    a.clear_cards();
}

/// An mbox of `messages` (a `From ` line's time, the message with LF line ends), as HEY's export
/// is written: CRLF, an empty line after each.
fn export(messages: &[(&str, String)]) -> crate::import::Mbox {
    let mut file = String::new();
    for (time, message) in messages {
        file.push_str(&format!("From \"someone@example.com\" {time}\n"));
        file.push_str(&message.replace('\n', "\r\n"));
        file.push('\n');
    }
    crate::import::Mbox::read(file.into_bytes()).unwrap()
}

#[test]
#[ignore = "needs the local JMAP server: script/stalwart test"]
fn an_export_is_imported_where_its_mail_goes_once_and_its_senders_made_contacts() {
    let Some(mut live) = live() else { return };
    let delivered = "Delivered-To: test@example.com\n";
    let list = "List-Unsubscribe: <https://letters.example/u>\n";
    let messages = vec![
        (
            "Mon Jan  5 10:00:00 2026",
            "From: Test <test@example.com>\nTo: Ann <ann@import.example>\n\
             Message-ID: <imp-1@import.example>\nSubject: Imported: lunch?\n\nLunch on Friday?\n"
                .to_string(),
        ),
        (
            "Mon Jan  5 11:00:00 2026",
            format!(
                "{delivered}From: =?UTF-8?Q?Ann_Nov=C3=A1kov=C3=A1?= <ann@import.example>\n\
                 To: test@example.com\nMessage-ID: <imp-2@import.example>\n\
                 In-Reply-To: <imp-1@import.example>\nSubject: Re: Imported: lunch?\n\nYes!\n"
            ),
        ),
        (
            "Mon Feb  2 08:00:00 2026",
            format!(
                "{delivered}{list}From: Weekly Letters <letters@import.example>\n\
                 To: test@example.com\nMessage-ID: <imp-3@import.example>\n\
                 Subject: Imported issue 1\n\nIssue one\n"
            ),
        ),
        // The same issue, delivered to another of my addresses too.
        (
            "Mon Feb  2 08:00:01 2026",
            format!(
                "Delivered-To: test+hey@example.com\n{list}\
                 From: Weekly Letters <letters@import.example>\nTo: test@example.com\n\
                 Message-ID: <imp-3@import.example>\nSubject: Imported issue 1\n\nIssue one\n"
            ),
        ),
        (
            "Mon Mar  2 08:00:00 2026",
            format!(
                "{delivered}{list}From: Weekly Letters <letters@import.example>\n\
                 To: test@example.com\nMessage-ID: <imp-4@import.example>\n\
                 Subject: Imported issue 2\n\nIssue two\n"
            ),
        ),
        (
            "Mon Jan  6 10:00:00 2025",
            format!(
                "{delivered}From: Old Friend <old@import.example>\nTo: test@example.com\n\
                 Message-ID: <imp-5@import.example>\nSubject: Imported: hello\n\nHello\n"
            ),
        ),
        // New in the export's last 30 days: still in HEY's Screener.
        (
            "Mon Nov 30 09:00:00 2026",
            format!(
                "{delivered}From: Newcomer <new@import.example>\nTo: test@example.com\n\
                 Message-ID: <imp-6@import.example>\nSubject: Imported: hi\n\nHi\n"
            ),
        ),
    ];
    let mbox = export(&messages);
    let server_count = |live: &Live| {
        let queried = live.call("Email/query", json!({"calculateTotal": true, "limit": 1}));
        queried["total"].as_u64().unwrap()
    };
    let before = server_count(&live);

    // A dry run imports nothing and makes no one.
    let said = live.engine.import(&mbox, true, &mut |_| {}).unwrap();
    assert_eq!(said.imported.values().sum::<usize>(), 6);
    assert_eq!(server_count(&live), before);
    assert!(live.store.sender("ann@import.example").unwrap().is_none());

    let report = live.engine.import(&mbox, false, &mut |_| {}).unwrap();
    let imported = |mailbox| report.imported.get(&mailbox).copied().unwrap_or(0);
    assert_eq!(imported(Mailbox::Sent), 1);
    assert_eq!(
        imported(Mailbox::Archive),
        2,
        "Ann's answer and the old friend's"
    );
    assert_eq!(imported(Mailbox::NewsArchive), 2);
    assert_eq!(imported(Mailbox::Inbox), 1);
    assert_eq!(report.unread, 1);
    assert!(
        report.to_string().contains("1 to Inbox, unread."),
        "{report}"
    );
    assert_eq!((report.again, report.on_server, report.made), (1, 0, 3));
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(report.new, ["new@import.example"]);
    assert_eq!(server_count(&live), before + 6);

    // On the server, each where it goes, read or not.
    let news_archive = live.mailbox("News archive");
    let lunch = live.only_on_server("Imported: lunch?");
    assert!(has(&lunch, "mailboxIds", &live.mailbox("sent")));
    assert!(has(&lunch, "keywords", "$seen"));
    let answer = live.only_on_server("Re: Imported: lunch?");
    assert!(has(&answer, "mailboxIds", &live.mailbox("archive")));
    assert_eq!(answer["threadId"], lunch["threadId"], "the server's thread");
    let issue = live.only_on_server("Imported issue 1");
    assert!(has(&issue, "mailboxIds", &news_archive) && has(&issue, "keywords", "$seen"));
    let hi = live.only_on_server("Imported: hi");
    assert!(has(&hi, "mailboxIds", &live.mailbox("inbox")));
    assert!(!has(&hi, "keywords", "$seen"), "unread in Sort through");
    let got = live.call(
        "Email/get",
        json!({"ids": [hi["id"]], "properties": ["receivedAt"]}),
    );
    assert_eq!(
        got["list"][0]["receivedAt"], "2026-11-30T09:00:00Z",
        "when it came"
    );

    // The senders new here made contacts, named as the server reads them.
    let ann = live.store.sender("ann@import.example").unwrap().unwrap();
    assert!(ann.approved && !ann.news, "I wrote to her");
    assert_eq!(ann.name, "Ann Nováková");
    let letters = live
        .store
        .sender("letters@import.example")
        .unwrap()
        .unwrap();
    assert!(letters.approved && letters.news);
    assert_eq!(letters.name, "Weekly Letters");
    let old = live.store.sender("old@import.example").unwrap().unwrap();
    assert!(old.approved && !old.news, "screened in");
    assert_eq!(
        old.first_seen_at.unwrap().to_rfc3339(),
        "2025-01-06T10:00:00+00:00"
    );
    assert!(
        live.store.sender("new@import.example").unwrap().is_none(),
        "a new sender is made by their mail, as it comes"
    );

    // Again: nothing new.
    let again = live.engine.import(&mbox, false, &mut |_| {}).unwrap();
    assert_eq!(again.imported.values().sum::<usize>(), 0);
    assert_eq!((again.on_server, again.made), (6, 0));
    assert_eq!(server_count(&live), before + 6);

    // A newer export over it: only what's new.
    let mut newer = messages.clone();
    newer.push((
        "Mon Dec  7 08:00:00 2026",
        format!(
            "{delivered}{list}From: Weekly Letters <letters@import.example>\n\
             To: test@example.com\nMessage-ID: <imp-7@import.example>\n\
             Subject: Imported issue 3\n\nIssue three\n"
        ),
    ));
    let newer = live
        .engine
        .import(&export(&newer), false, &mut |_| {})
        .unwrap();
    assert_eq!(newer.imported.get(&Mailbox::NewsArchive), Some(&1));
    assert_eq!(newer.imported.values().sum::<usize>(), 1);
    assert_eq!(server_count(&live), before + 7);

    // The sync brings it in, where it went.
    live.cycle();
    let lunch = live.email("Imported: lunch?", "sent");
    let answer = live.email("Re: Imported: lunch?", "received");
    assert_eq!(
        live.store.thread_of(lunch).unwrap(),
        live.store.thread_of(answer).unwrap()
    );
    assert_eq!(live.place(answer), Mailbox::Archive);
    let issue = live.email("Imported issue 3", "received");
    assert_eq!(live.place(issue), Mailbox::NewsArchive);
    let hi = live.email("Imported: hi", "received");
    assert_eq!(live.place(hi), Mailbox::Inbox);
    assert!(!live.store.email(hi).unwrap().unwrap().seen);
    let newcomer = live.store.sender_of(hi).unwrap().unwrap();
    assert!(!newcomer.approved, "a new sender");
    assert_eq!(newcomer.name, "Newcomer");
    assert!(live.store.email(issue).unwrap().unwrap().seen);
}

#[test]
fn an_imports_report_says_what_went_where_and_what_of_sort_through_is_unread() {
    let report = |inbox, unread| super::import::Report {
        account: Some(SyncAccount {
            server: "http://127.0.0.1:18080".into(),
            username: "me@example.com".into(),
        }),
        messages: 120,
        imported: HashMap::from([(Mailbox::Archive, 100), (Mailbox::Inbox, inbox)]),
        unread,
        ..Default::default()
    };
    let first =
        |report: super::import::Report| report.to_string().lines().next().unwrap().to_string();
    let into = "me@example.com's account at http://127.0.0.1:18080";
    assert_eq!(
        first(report(3, 2)),
        format!(
            "Imported 103 of the export's 120 messages into {into}: 100 to Archive, 3 to Inbox (2 unread)."
        )
    );
    assert!(first(report(3, 3)).ends_with("3 to Inbox, unread."));
    assert!(first(report(3, 0)).ends_with("100 to Archive, 3 to Inbox."));
}

#[test]
fn the_server_is_asked_what_changed_by_the_poll_since_it_last_was_however_much_is_done_here() {
    let cycled = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
    let after = |seconds: i64| cycled + chrono::Duration::seconds(seconds);
    let poll = POLL_WITH_PUSH;
    let wait = |now, retry, echo| super::idle_wait(now, cycled, poll, retry, echo);
    assert_eq!(wait(cycled, None, None), poll, "just asked: the whole poll");
    // Something done here four minutes on doesn't put it off: a minute's left.
    assert_eq!(wait(after(240), None, None), Duration::from_secs(60));
    assert_eq!(
        wait(after(400), None, None),
        Duration::from_secs(1),
        "overdue: at once"
    );
    assert_eq!(
        wait(after(10), Some(after(40)), None),
        Duration::from_secs(30),
        "a change to try again sooner"
    );
    // A change sent ten seconds ago: the push stream has fifty more to tell of it.
    let sent = after(100).timestamp();
    assert_eq!(wait(after(110), None, Some(sent)), Duration::from_secs(50));
    assert_eq!(wait(after(200), None, Some(sent)), Duration::from_secs(1));
}

#[test]
fn a_push_stream_that_tells_of_no_change_sent_from_here_is_deaf() {
    let push = |running: bool, changed: i64| super::Push {
        running: Arc::new(AtomicBool::new(running)),
        heard: Arc::new(AtomicI64::new(changed)),
        changed: Arc::new(AtomicI64::new(changed)),
        retired: Arc::new(AtomicBool::new(false)),
    };
    let sent = 1_000;
    // It told of a change before the one sent, and pinged since.
    let quiet = push(true, sent - 5);
    assert!(
        !quiet.deaf(Some(sent), sent + super::ECHO - 1),
        "it has a minute"
    );
    assert!(quiet.deaf(Some(sent), sent + super::ECHO));
    assert!(
        !push(true, sent).deaf(Some(sent), sent + 600),
        "it told of it"
    );
    assert!(!quiet.deaf(None, sent + 600), "nothing sent");
    assert!(
        !push(false, sent - 5).deaf(Some(sent), sent + 600),
        "ended: not deaf"
    );
}

#[test]
#[ignore = "needs the local JMAP server: script/stalwart test"]
fn a_push_stream_deaf_to_a_change_sent_from_here_is_started_again() {
    let Some(mut live) = live() else { return };
    // A stream that pings and tells of nothing: a change went from here a minute ago.
    let now = Utc::now().timestamp();
    let retired = Arc::new(AtomicBool::new(false));
    live.engine.push = Some(Push {
        running: Arc::new(AtomicBool::new(true)),
        heard: Arc::new(AtomicI64::new(now)),
        changed: Arc::new(AtomicI64::new(now - 2 * ECHO)),
        retired: retired.clone(),
    });
    live.engine.echo = Some(now - ECHO);
    assert!(live.engine.deaf());
    assert_eq!(
        live.engine.poll(),
        POLL,
        "not trusted: asked as often as without one"
    );
    // The sync's own pass, which starts the push stream (`Live::pass` doesn't).
    live.engine.cycle().unwrap();
    assert!(retired.load(Ordering::Relaxed), "the deaf one let go");
    assert_eq!(live.engine.echo, None);
    assert!(!live.engine.deaf());

    // The new one tells of mail that comes.
    let push = live.engine.push.as_ref().expect("a new stream");
    let (started, changed) = (now, push.changed.clone());
    std::thread::sleep(Duration::from_secs(2));
    live.deliver(
        "From: Nina Novak <nina@example.org>\nTo: test@example.com\nSubject: Heard\n\
         Message-ID: <heard-1@example.org>\n\nHello.\n",
        &live.mailbox("inbox"),
    );
    for _ in 0..60 {
        if changed.load(Ordering::Relaxed) > started {
            return;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    panic!("the new stream told of no change");
}

#[test]
fn a_sender_whose_address_hides_something_is_no_ones() {
    let read = |name: &str, address: &str| {
        let email = json!({
            "id": "M1",
            "threadId": "T1",
            "from": [{"name": name, "email": address}],
            "to": [{"name": name, "email": address}, {"name": "Me", "email": "me@example.com"}],
        });
        server_email(serde_json::from_value(email).unwrap()).unwrap()
    };
    let email = read("Jana\u{202e}", "jana@example.sk");
    assert_eq!(email.from, Address::new("Jana", "jana@example.sk"));
    assert_eq!(email.to, "Jana <jana@example.sk>, Me <me@example.com>");
    // It looks like Jana's, and isn't: no sender to approve (`Store::insert_incoming`), nor
    // anyone to answer.
    for hidden in ["ja\u{200b}na@example.sk", "\u{202e}jana@example.sk"] {
        let email = read("Jana", hidden);
        assert_eq!(email.from, Address::new("Jana", INVALID_ADDRESS));
        assert!(!address::is_valid(&email.from.email));
        assert!(!email.to.contains(hidden));
    }
    // One we wouldn't write to, but as it's seen, stays who it's from.
    assert_eq!(read("", "root@localhost").from.email, "root@localhost");
}
