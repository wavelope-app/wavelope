//! Records without a server: which contacts have one, what's written and when, and what another
//! database's records do here (`sync/tests.rs` runs them against a real one).

use chrono::{Duration, TimeZone};

use super::*;
use crate::address::Address;
use crate::rich::TextFormat;
use crate::store::{ContactEdit, Incoming, Mailbox, MergeField, PictureEdit};

fn at(minutes: i64) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 1, 9, 0, 0).unwrap() + Duration::minutes(minutes)
}

/// Mail from `from`, come in: they're a new sender if they weren't anyone.
fn mail_from(store: &Store, from: &str, minutes: i64) -> ContactId {
    store
        .insert_incoming(&Incoming {
            mailbox: Mailbox::Inbox,
            seen: false,
            from: Address::new("", from),
            reply_to: "",
            to: "me@example.com",
            cc: "",
            subject: "Hello",
            text: "Hi.",
            html: "",
            format: TextFormat::default(),
            remote_images: 0,
            received_at: at(minutes),
            jmap_id: None,
            bcc: "",
            message_id: None,
            references: "",
            thread: None,
        })
        .unwrap();
    store.contact_of(from).unwrap().unwrap()
}

fn uid_of(store: &Store, id: ContactId) -> String {
    store.record_of(id).unwrap().unwrap().uid
}

/// Everything `records_to_write` gives, written as the server would take it (each its message
/// `m<n>`), returned as the server then has them.
fn write_all(store: &Store, server: &mut Vec<(RecordFile, String)>, now: DateTime<Utc>) -> usize {
    let database = store.database_id().unwrap();
    let writes = store.records_to_write(&database, now).unwrap();
    for write in &writes {
        if let Some(old) = &write.row.jmap_id {
            server.retain(|(_, id)| id != old);
        }
        if write.expired {
            store.record_expired(&write.row.uid).unwrap();
            continue;
        }
        let id = format!("m{}", server.len() + 1000 * write.file.revision as usize);
        store
            .record_written(write, &id, Some("picture-blob"))
            .unwrap();
        server.push((write.file.clone(), id));
    }
    writes.len()
}

fn the_contact<'a>(server: &'a [(RecordFile, String)], uid: &str) -> &'a RecordFile {
    &server.iter().find(|(file, _)| file.uid == uid).unwrap().0
}

#[test]
fn a_contact_has_a_record_once_it_has_something_mail_cant_give_again() {
    let store = Store::open_in_memory().unwrap();
    let kinds: Vec<RecordKind> = store
        .record_rows()
        .unwrap()
        .iter()
        .map(|row| row.kind)
        .collect();
    // Mine, and one each of the rest.
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| **kind == RecordKind::Contact)
            .count(),
        1
    );
    for kind in [
        RecordKind::Signatures,
        RecordKind::LanguageRules,
        RecordKind::Words,
        RecordKind::Settings,
        RecordKind::Trash,
    ] {
        assert!(kinds.contains(&kind), "{kind:?}");
    }
    let me = store.me().unwrap().unwrap().id;
    assert!(
        store
            .record_of(me)
            .unwrap()
            .unwrap()
            .uid
            .starts_with("urn:uuid:")
    );

    // A new sender has none: their mail gives them again.
    let jana = mail_from(&store, "jana@example.com", 0);
    let ivan = mail_from(&store, "ivan@example.com", 1);
    let eva = mail_from(&store, "eva@example.com", 2);
    let otto = mail_from(&store, "otto@example.com", 3);
    assert_eq!(store.record_of(jana).unwrap(), None);
    // Approved, blocked, in the news, edited: they have one.
    store.set_sender_approved(jana, true).unwrap();
    store.set_sender_blocked(ivan, true).unwrap();
    store.set_sender_news(eva, true).unwrap();
    let edit = ContactEdit {
        id: Some(otto),
        name: "Otto".into(),
        addresses: vec!["otto@example.com".into()],
        ..ContactEdit::default()
    };
    store.save_contact(&edit).unwrap();
    for id in [jana, ivan, eva, otto] {
        let row = store.record_of(id).unwrap().unwrap();
        assert_eq!(row.kind, RecordKind::Contact);
        assert!(row.uid.starts_with("urn:uuid:"), "{}", row.uid);
        assert_eq!(row.uid.len(), "urn:uuid:".len() + 36);
    }
    // Taken back to New senders, she keeps it: it says she's new.
    let uid = uid_of(&store, jana);
    store.set_sender_approved(jana, false).unwrap();
    assert_eq!(uid_of(&store, jana), uid);
    let current = store
        .current_record(&store.record_of(jana).unwrap().unwrap())
        .unwrap();
    assert_eq!(current.fields["approved"], json!(false));
    assert_eq!(current.fields["addresses"], json!(["jana@example.com"]));
}

#[test]
fn what_changed_is_written_once_and_what_came_out_the_same_not_at_all() {
    let store = Store::open_in_memory().unwrap();
    let mut server = Vec::new();
    // A new database's records have never been written: all of them are.
    assert_eq!(write_all(&store, &mut server, at(0)), 6);
    assert_eq!(write_all(&store, &mut server, at(1)), 0);
    assert!(server.iter().all(|(file, _)| file.revision == 1));

    let jana = mail_from(&store, "jana@example.com", 0);
    assert_eq!(
        write_all(&store, &mut server, at(2)),
        0,
        "a new sender writes nothing"
    );
    store.set_sender_approved(jana, true).unwrap();
    let uid = uid_of(&store, jana);
    assert_eq!(write_all(&store, &mut server, at(3)), 1);
    let file = the_contact(&server, &uid);
    assert_eq!(file.kind, "contact");
    assert_eq!(file.revision, 1);
    assert_eq!(file.fields["approved"], json!(true));
    assert_eq!(file.fields["name"], json!(""));
    assert_eq!(file.database, store.database_id().unwrap());
    assert_eq!(file.updated, at(3));

    // Two changes before the sync are one revision; a change undone before it is none.
    store.set_sender_news(jana, true).unwrap();
    store.set_setting("full_dates", "1").unwrap();
    store.set_setting("theme", "dark").unwrap();
    assert_eq!(write_all(&store, &mut server, at(4)), 2);
    assert_eq!(the_contact(&server, &uid).revision, 2);
    assert_eq!(
        the_contact(&server, "settings").fields,
        json!({"full_dates": "1"})
    );
    store.set_sender_news(jana, false).unwrap();
    store.set_sender_news(jana, true).unwrap();
    assert_eq!(write_all(&store, &mut server, at(5)), 0);
    assert_eq!(store.record_of(jana).unwrap().unwrap().changed, 0);
    // The theme is the Mac's: nothing.
    store.set_setting("theme", "light").unwrap();
    assert_eq!(write_all(&store, &mut server, at(6)), 0);

    // Every kind of what they're made of.
    store
        .set_signature(Language::Slovak, "S pozdravom")
        .unwrap();
    store
        .set_language_rule("example.sk", Language::Slovak)
        .unwrap();
    store
        .add_word(
            crate::spelling::WordList::Learned(Language::EnglishUs),
            "Waterway",
        )
        .unwrap();
    store
        .add_word(crate::spelling::WordList::Ignored, "jmap")
        .unwrap();
    assert_eq!(write_all(&store, &mut server, at(7)), 3);
    assert_eq!(
        the_contact(&server, "signatures").fields,
        json!({"signatures": {"sk_SK": "S pozdravom"}})
    );
    assert_eq!(
        the_contact(&server, "language_rules").fields["rules"]["example.sk"],
        json!("sk_SK")
    );
    assert_eq!(
        the_contact(&server, "words").fields,
        json!({"learned": {"en_US": ["Waterway"]}, "ignored": ["jmap"]})
    );
    // An address, a picture.
    let edit = ContactEdit {
        id: Some(jana),
        name: "Jana".into(),
        addresses: vec!["jana@work.example.com".into(), "jana@example.com".into()],
        picture: PictureEdit::Set(vec![1, 2, 3]),
        ..ContactEdit::default()
    };
    store.save_contact(&edit).unwrap();
    assert_eq!(write_all(&store, &mut server, at(8)), 1);
    let file = the_contact(&server, &uid);
    assert_eq!(
        file.fields["addresses"],
        json!(["jana@work.example.com", "jana@example.com"])
    );
    assert_eq!(file.fields["picture"], json!(digest(&[1, 2, 3])));
    // Written, the picture's blob is kept to reuse.
    let row = store.record_of(jana).unwrap().unwrap();
    assert_eq!(
        row.picture,
        Some((digest(&[1, 2, 3]), "picture-blob".to_string()))
    );
}

#[test]
fn a_change_made_while_a_record_is_being_written_is_written_after_it() {
    let store = Store::open_in_memory().unwrap();
    let mut server = Vec::new();
    write_all(&store, &mut server, at(0));
    store.set_signature(Language::EnglishUs, "Best").unwrap();
    let database = store.database_id().unwrap();
    let writes = store.records_to_write(&database, at(1)).unwrap();
    assert_eq!(writes.len(), 1);
    // While it's on its way.
    store
        .set_signature(Language::EnglishUs, "Best,\nMe")
        .unwrap();
    store.record_written(&writes[0], "m1", None).unwrap();
    let writes = store.records_to_write(&database, at(2)).unwrap();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].file.revision, 3);
    assert_eq!(
        writes[0].file.fields,
        json!({"signatures": {"en_US": "Best,\nMe"}})
    );
}

#[test]
fn a_merge_leaves_a_tombstone_merged_into_the_contact_kept() {
    let store = Store::open_in_memory().unwrap();
    let mut server = Vec::new();
    let jana = mail_from(&store, "jana@example.com", 0);
    let work = mail_from(&store, "jana@work.example.com", 1);
    let other = mail_from(&store, "other@example.com", 2);
    store.set_sender_approved(work, true).unwrap();
    write_all(&store, &mut server, at(3));
    let work_uid = uid_of(&store, work);
    // Two new senders merged: kept from now on, as merged.
    store.merge_contacts(&[jana, work]).unwrap();
    let jana_uid = uid_of(&store, jana);
    let tombstone = store.record_row(&work_uid).unwrap().unwrap();
    assert_eq!(tombstone.kind, RecordKind::Tombstone);
    assert_eq!(tombstone.contact_id, None);
    assert_eq!(tombstone.merged_into.as_deref(), Some(jana_uid.as_str()));
    assert_eq!(write_all(&store, &mut server, at(4)), 2);
    let file = the_contact(&server, &work_uid);
    assert_eq!(file.kind, "tombstone");
    assert_eq!(file.revision, 2);
    assert_eq!(file.fields["merged_into"], json!(jana_uid));
    // A new sender merged into a new sender who has none: no tombstone needed.
    assert_eq!(store.record_of(other).unwrap(), None);
    // Kept 90 days, then gone from the server and here.
    assert_eq!(
        write_all(&store, &mut server, Utc::now() + Duration::days(89)),
        0
    );
    assert_eq!(
        write_all(&store, &mut server, Utc::now() + Duration::days(91)),
        1
    );
    assert_eq!(store.record_row(&work_uid).unwrap(), None);
    assert!(server.iter().all(|(file, _)| file.uid != work_uid));
}

#[test]
fn another_databases_records_make_a_new_one_as_it_was() {
    let a = Store::open_in_memory().unwrap();
    let mut server = Vec::new();
    let jana = mail_from(&a, "jana@example.com", 0);
    let ivan = mail_from(&a, "ivan@example.com", 1);
    a.save_contact(&ContactEdit {
        id: Some(jana),
        name: "Jana Nováková".into(),
        company: "Acme".into(),
        addresses: vec!["jana@example.com".into(), "jana@work.example.com".into()],
        picture: PictureEdit::Set(vec![9, 9, 9]),
        ..ContactEdit::default()
    })
    .unwrap();
    a.set_sender_approved(jana, true).unwrap();
    a.set_sender_blocked(ivan, true).unwrap();
    a.set_signature(Language::Slovak, "S pozdravom").unwrap();
    a.set_language_rule("jana@example.com", Language::Slovak)
        .unwrap();
    a.set_setting("add_diacritics", "off").unwrap();
    write_all(&a, &mut server, at(2));

    // A new database takes them all, mine too, before any mail.
    let b = Store::open_in_memory().unwrap();
    let my_uid_here = uid_of(&b, b.me().unwrap().unwrap().id);
    let mut files: Vec<&(RecordFile, String)> = server.iter().collect();
    files.sort_by_key(|(file, _)| file.kind != "tombstone");
    for (file, id) in &files {
        let header = file.header().unwrap();
        assert_eq!(b.judge_record(&header, id).unwrap(), Verdict::Apply);
        let picture = (file.fields.get("picture").and_then(Value::as_str)).map(|_| vec![9, 9, 9]);
        b.apply_record(file, id, picture.as_deref(), Some("picture-blob"))
            .unwrap();
        assert_eq!(b.judge_record(&header, id).unwrap(), Verdict::Current);
    }
    let jana_here = b.contact_of("jana@work.example.com").unwrap().unwrap();
    let contact = b.contact(jana_here).unwrap().unwrap();
    assert_eq!(contact.name, "Jana Nováková");
    assert_eq!(contact.company, "Acme");
    assert_eq!(
        contact.addresses,
        vec![
            "jana@example.com".to_string(),
            "jana@work.example.com".into()
        ]
    );
    assert!(contact.approved && !contact.blocked);
    assert_eq!(b.contact_picture(jana_here).unwrap(), Some(vec![9, 9, 9]));
    assert_eq!(uid_of(&b, jana_here), uid_of(&a, jana));
    assert_eq!(
        b.contact_face(jana_here).unwrap(),
        a.contact_face(jana).unwrap()
    );
    let ivan_here = b.contact_of("ivan@example.com").unwrap().unwrap();
    assert!(b.contact(ivan_here).unwrap().unwrap().blocked);
    assert_eq!(b.signature(Language::Slovak).unwrap(), "S pozdravom");
    assert_eq!(
        b.language_rule_for("jana@example.com").unwrap(),
        Some(Language::Slovak)
    );
    assert_eq!(b.setting("add_diacritics").unwrap().as_deref(), Some("off"));
    // Mine is the account's, not this database's own.
    let me = b.me().unwrap().unwrap().id;
    assert_eq!(uid_of(&b, me), uid_of(&a, a.me().unwrap().unwrap().id));
    assert_ne!(uid_of(&b, me), my_uid_here);
    // Nothing to write back: it's as the server has it.
    assert_eq!(write_all(&b, &mut server.clone(), at(3)), 0);
    // Her mail, coming in, is hers: no new sender.
    assert_eq!(mail_from(&b, "jana@work.example.com", 4), jana_here);
}

#[test]
fn what_a_record_from_the_server_is_to_this_database() {
    let store = Store::open_in_memory().unwrap();
    let mut server = Vec::new();
    write_all(&store, &mut server, at(0));
    let (file, id) = server
        .iter()
        .find(|(file, _)| file.uid == "signatures")
        .cloned()
        .unwrap();
    let header = |revision| RecordHeader {
        revision,
        ..file.header().unwrap()
    };
    assert_eq!(
        store.judge_record(&header(1), &id).unwrap(),
        Verdict::Current
    );
    assert_eq!(
        store.judge_record(&header(1), "other").unwrap(),
        Verdict::Tie
    );
    assert_eq!(
        store.judge_record(&header(0), "old").unwrap(),
        Verdict::Stale
    );
    assert_eq!(
        store.judge_record(&header(2), "next").unwrap(),
        Verdict::Apply
    );
    // A change here not written yet goes after the server's next one, replacing it.
    store.set_signature(Language::EnglishUs, "Mine").unwrap();
    assert_eq!(
        store.judge_record(&header(2), "next").unwrap(),
        Verdict::Superseded
    );
    store.supersede_record(&header(2), "next").unwrap();
    assert_eq!(store.stale_records().unwrap(), vec![id.clone()]);
    let database = store.database_id().unwrap();
    let writes = store.records_to_write(&database, at(1)).unwrap();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].file.revision, 3);
    assert_eq!(writes[0].row.jmap_id.as_deref(), Some("next"));
    // The same revision, at once: the later wins, then the greater database id.
    let mut later = file.clone();
    later.updated = at(5);
    later.database = "a".into();
    assert!(store.record_wins_tie(&later).unwrap());
    let mut earlier = file.clone();
    earlier.updated = at(-5);
    earlier.database = "z".into();
    assert!(!store.record_wins_tie(&earlier).unwrap());
}

#[test]
fn a_new_databases_record_takes_the_accounts_and_one_never_written_loses() {
    let a = Store::open_in_memory().unwrap();
    let mut server = Vec::new();
    a.set_signature(Language::EnglishUs, "From the first Mac")
        .unwrap();
    write_all(&a, &mut server, at(0));
    let b = Store::open_in_memory().unwrap();
    b.set_signature(Language::EnglishUs, "A new Mac's").unwrap();
    let (file, id) = server
        .iter()
        .find(|(file, _)| file.uid == "signatures")
        .unwrap();
    assert_eq!(
        b.judge_record(&file.header().unwrap(), id).unwrap(),
        Verdict::Apply
    );
    b.apply_record(file, id, None, None).unwrap();
    assert_eq!(
        b.signature(Language::EnglishUs).unwrap(),
        "From the first Mac"
    );
    let database = b.database_id().unwrap();
    let writes = b.records_to_write(&database, at(1)).unwrap();
    assert!(writes.iter().all(|write| write.row.uid != "signatures"));
}

#[test]
fn the_same_person_twice_is_the_lower_uids() {
    // Two databases approved the same new sender before either synced.
    let make = || {
        let store = Store::open_in_memory().unwrap();
        let id = mail_from(&store, "jana@example.com", 0);
        store.set_sender_approved(id, true).unwrap();
        let mut server = Vec::new();
        write_all(&store, &mut server, at(1));
        (store, id, server)
    };
    let (a, a_jana, a_server) = make();
    let (b, b_jana, b_server) = make();
    let a_uid = uid_of(&a, a_jana);
    let b_uid = uid_of(&b, b_jana);
    let (lower, higher) = if a_uid < b_uid {
        (a_uid.clone(), b_uid.clone())
    } else {
        (b_uid.clone(), a_uid.clone())
    };
    let theirs = |server: &[(RecordFile, String)], uid: &str| {
        server
            .iter()
            .find(|(file, _)| file.uid == uid)
            .cloned()
            .unwrap()
    };
    // Each reads the other's.
    let (a_file, a_id) = theirs(&a_server, &a_uid);
    let (b_file, b_id) = theirs(&b_server, &b_uid);
    b.apply_record(&a_file, &a_id, None, None).unwrap();
    a.apply_record(&b_file, &b_id, None, None).unwrap();
    for (store, jana) in [(&a, a_jana), (&b, b_jana)] {
        // One contact, the lower uid's, and a tombstone of the other merged into it.
        assert_eq!(store.contact_of("jana@example.com").unwrap(), Some(jana));
        assert_eq!(uid_of(store, jana), lower);
        let tombstone = store.record_row(&higher).unwrap().unwrap();
        assert_eq!(tombstone.kind, RecordKind::Tombstone);
        assert_eq!(tombstone.merged_into.as_deref(), Some(lower.as_str()));
    }
}

#[test]
fn a_tombstone_from_another_database_merges_the_contact_here() {
    let a = Store::open_in_memory().unwrap();
    let mut server = Vec::new();
    let jana = mail_from(&a, "jana@example.com", 0);
    let work = mail_from(&a, "jana@work.example.com", 1);
    a.set_sender_approved(jana, true).unwrap();
    a.set_sender_approved(work, true).unwrap();
    for (id, address, name) in [
        (jana, "jana@example.com", "Jana"),
        (work, "jana@work.example.com", "Jana Nováková"),
    ] {
        a.save_contact(&ContactEdit {
            id: Some(id),
            name: name.into(),
            addresses: vec![address.into()],
            ..Default::default()
        })
        .unwrap();
    }
    write_all(&a, &mut server, at(2));
    let b = Store::open_in_memory().unwrap();
    for (file, id) in &server {
        b.apply_record(file, id, None, None).unwrap();
    }
    mail_from(&b, "jana@work.example.com", 3);
    let b_work = b.contact_of("jana@work.example.com").unwrap().unwrap();
    let work_uid = uid_of(&a, work);
    // The name's picked from the one that goes: it's hers on both.
    a.merge_contacts_keeping(&[jana, work], &[(MergeField::Name, work)])
        .unwrap();
    let mut changes = Vec::new();
    write_all(&a, &mut changes, at(4));
    // As the sync reads them: tombstones first.
    let mut files: Vec<&(RecordFile, String)> = changes.iter().collect();
    files.sort_by_key(|(file, _)| file.kind != "tombstone");
    for (file, id) in files {
        // Her record, after the tombstone merged her here as there: a change not written,
        // the same as the server's.
        match b.judge_record(&file.header().unwrap(), id).unwrap() {
            Verdict::Apply => {}
            Verdict::Superseded => assert!(b.record_agrees(file).unwrap()),
            verdict => panic!("{verdict:?}"),
        }
        b.apply_record(file, id, None, None).unwrap();
    }
    let b_jana = b.contact_of("jana@example.com").unwrap().unwrap();
    assert_eq!(b.contact_of("jana@work.example.com").unwrap(), Some(b_jana));
    assert_eq!(b.contact(b_jana).unwrap().unwrap().name, "Jana Nováková");
    assert!(b.contact(b_work).unwrap().is_none() || b_work == b_jana);
    let tombstone = b.record_row(&work_uid).unwrap().unwrap();
    assert_eq!(tombstone.kind, RecordKind::Tombstone);
    assert_eq!(b.records_to_write("b", at(5)).unwrap().len(), 0);
}

#[test]
fn the_headers_and_the_file_read_back_as_written() {
    for text in [
        "contact urn:uuid:0b1f8a4e-5c2d-4e8a-9f3b-2a1c4d5e6f70; rev=7",
        "signatures; rev=3",
        "tombstone urn:uuid:x; rev=12",
    ] {
        let header = RecordHeader::parse(text).unwrap();
        assert_eq!(header.format(), text);
    }
    assert_eq!(
        RecordHeader::parse("  contact  urn:uuid:a ;  rev=2 "),
        Some(RecordHeader {
            kind: RecordKind::Contact,
            uid: "urn:uuid:a".into(),
            revision: 2
        })
    );
    for wrong in [
        "contact; rev=1",
        "signatures x; rev=1",
        "nonsense; rev=1",
        "contact a",
        // No Mac writes so many: the next would overflow, or go back.
        "signatures; rev=0",
        "signatures; rev=-1",
        "signatures; rev=9223372036854775807",
    ] {
        assert_eq!(RecordHeader::parse(wrong), None, "{wrong}");
    }
    let header = RecordHeader::parse("contact urn:uuid:abc; rev=7").unwrap();
    assert_eq!(header.message_id(), "contact-abc-7@waterway.invalid");
    let file = RecordFile {
        waterway: FORMAT,
        kind: "contact".into(),
        uid: "urn:uuid:abc".into(),
        revision: 7,
        updated: at(0),
        database: "d".into(),
        fields: json!({"name": "Jana Nováková"}),
    };
    let packed = file.pack().unwrap();
    assert_eq!(&packed[..2], &[0x1f, 0x8b], "gzipped");
    assert!(!packed.windows(4).any(|window| window == b"Jana"));
    assert_eq!(RecordFile::unpack(&packed).unwrap(), file);
    let later = RecordFile {
        waterway: FORMAT + 1,
        ..file
    };
    assert!(RecordFile::unpack(&later.pack().unwrap()).is_err());
}

#[test]
fn the_trashs_dates_go_with_the_threads_on_the_server() {
    let a = Store::open_in_memory().unwrap();
    let mut server = Vec::new();
    write_all(&a, &mut server, at(0));
    let trash = |fields: Value| RecordFile {
        waterway: FORMAT,
        kind: "trash".into(),
        uid: "trash".into(),
        revision: 5,
        updated: at(0),
        database: "other".into(),
        fields,
    };
    a.apply_record(
        &trash(json!({"threads": {"T1": "2026-01-02T03:04:05.000Z"}})),
        "t5",
        None,
        None,
    )
    .unwrap();
    assert_eq!(
        a.trash_date_of("T1").unwrap().as_deref(),
        Some("2026-01-02T03:04:05.000Z")
    );
    assert_eq!(a.trash_date_of("T2").unwrap(), None);
    // Its mail not here yet, the dates are what this database has of the Trash: nothing to
    // write back.
    let database = a.database_id().unwrap();
    let writes = a.records_to_write(&database, at(1)).unwrap();
    assert!(
        writes.iter().all(|write| write.row.uid != "trash"),
        "{writes:?}"
    );
}

#[test]
fn the_trashs_dates_read_go_once_the_record_written_hasnt_them() {
    let store = Store::open_in_memory().unwrap();
    store
        .connection
        .execute_batch(
            "INSERT INTO trash_dates (jmap_thread_id, trashed_at)
             VALUES ('T1', '2026-01-02T00:00:00.000Z'), ('T2', '2026-01-03T00:00:00.000Z');",
        )
        .unwrap();
    // T1's mail comes in, out of the Trash by now; T2's hasn't yet.
    mail_from(&store, "jana@example.com", 0);
    store
        .connection
        .execute("UPDATE emails SET jmap_thread_id = 'T1'", [])
        .unwrap();
    let mut server = Vec::new();
    write_all(&store, &mut server, at(1));
    let trash = &the_contact(&server, "trash").fields;
    assert_eq!(
        trash,
        &json!({"threads": {"T2": "2026-01-03T00:00:00.000Z"}})
    );
    assert_eq!(store.trash_date_of("T1").unwrap(), None);
    assert!(store.trash_date_of("T2").unwrap().is_some());
}

#[test]
fn a_record_says_when_it_was_written_as_exactly_as_the_database_keeps_it() {
    let store = Store::open_in_memory().unwrap();
    let mut server = Vec::new();
    write_all(
        &store,
        &mut server,
        at(0) + Duration::nanoseconds(1_234_567),
    );
    let (file, _) = &server[0];
    assert_eq!(file.updated, at(0) + Duration::milliseconds(1));
    let row = store.record_row(&file.uid).unwrap().unwrap();
    assert_eq!(row.updated_at, Some(file.updated));
}

#[test]
fn a_database_given_another_account_writes_its_records_anew_with_no_tombstones() {
    let store = Store::open_in_memory().unwrap();
    let mut server = Vec::new();
    let jana = mail_from(&store, "jana@example.com", 0);
    store.set_sender_approved(jana, true).unwrap();
    write_all(&store, &mut server, at(1));
    store
        .replace_account(&crate::store::SyncAccount {
            server: "https://example.com".into(),
            username: "me@example.com".into(),
        })
        .unwrap();
    let rows = store.record_rows().unwrap();
    assert!(rows.iter().all(|row| row.kind != RecordKind::Tombstone));
    assert!(rows.iter().all(|row| !row.synced() && row.changed > 0));
    assert_eq!(rows.len(), 6, "mine and the five of a kind");
}

#[test]
fn a_version_25_database_has_records_for_whats_worth_keeping() {
    use super::super::schema::{MIGRATIONS, SCHEMA};
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 25;
             INSERT INTO contacts (id, name, approved, news, blocked, spam, picture)
             VALUES (10, 'Jana', 1, 0, 0, 0, NULL), (11, 'New', 0, 0, 0, 0, NULL),
                    (12, 'Ads', 0, 0, 1, 0, NULL), (13, 'Digest', 1, 1, 0, 0, NULL),
                    (14, 'Prize', 0, 0, 0, 1, NULL), (15, 'Pictured', 0, 0, 0, 0, x'0102');
             INSERT INTO contact_addresses (id, address, contact_id, position)
             VALUES (10, 'jana@example.sk', 10, 0), (11, 'new@example.com', 11, 0),
                    (12, 'ads@example.com', 12, 0), (13, 'digest@example.com', 13, 0),
                    (14, 'prize@example.com', 14, 0), (15, 'pictured@example.com', 15, 0);",
            MIGRATIONS[..24].join(" ")
        ))
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    let me = store.me().unwrap().unwrap().id;
    let rows = store.record_rows().unwrap();
    let mut contacts: Vec<ContactId> = rows.iter().filter_map(|row| row.contact_id).collect();
    contacts.sort();
    let mut expected = vec![
        ContactId(10),
        ContactId(12),
        ContactId(13),
        ContactId(14),
        ContactId(15),
        me,
    ];
    expected.sort();
    assert_eq!(contacts, expected, "not the new sender");
    assert_eq!(rows.len(), expected.len() + 5);
    assert!(rows.iter().all(|row| !row.synced() && row.changed > 0));
    // Its triggers go on from there.
    store.set_sender_approved(ContactId(11), true).unwrap();
    assert!(store.record_of(ContactId(11)).unwrap().is_some());
}

#[test]
fn a_version_28_database_keeps_up_to_how_big_square_images_go_in_the_settings_record() {
    use super::super::schema::{MIGRATIONS, SCHEMA};
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 28;",
            MIGRATIONS[..27].join(" ")
        ))
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    let mut server = Vec::new();
    write_all(&store, &mut server, at(0));
    store.set_setting("small_squares", "40").unwrap();
    store.set_setting("full_dates", "1").unwrap();
    assert_eq!(write_all(&store, &mut server, at(1)), 1);
    assert_eq!(
        the_contact(&server, "settings").fields,
        json!({"full_dates": "1", "small_squares": "40"})
    );
    // The same again: nothing; gone, written.
    store.set_setting("small_squares", "40").unwrap();
    assert_eq!(write_all(&store, &mut server, at(2)), 0);
    (store.connection)
        .execute("DELETE FROM settings WHERE key = 'small_squares'", [])
        .unwrap();
    assert_eq!(write_all(&store, &mut server, at(3)), 1);
    assert_eq!(
        the_contact(&server, "settings").fields,
        json!({"full_dates": "1"})
    );
}

#[test]
fn a_record_destroyed_elsewhere_is_written_again_unless_another_mac_replaced_it() {
    let store = Store::open_in_memory().unwrap();
    let mut server = Vec::new();
    store.set_signature(Language::EnglishUs, "Best").unwrap();
    write_all(&store, &mut server, at(0));
    let (file, id) = server
        .iter()
        .find(|(file, _)| file.uid == "signatures")
        .cloned()
        .unwrap();
    // Deleted by another app: written again, the next revision, nothing to destroy.
    assert!(store.record_message_gone(&id).unwrap());
    assert!(!store.record_message_gone("mail-1").unwrap(), "mail");
    let database = store.database_id().unwrap();
    let writes = store.records_to_write(&database, at(1)).unwrap();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].row.uid, "signatures");
    assert_eq!(writes[0].file.revision, 2);
    assert_eq!(writes[0].row.jmap_id, None);
    // Replaced by another Mac's revision, that one destroyed with it: theirs is applied.
    let theirs = RecordFile {
        revision: 2,
        database: "other".into(),
        fields: json!({"signatures": {"en_US": "Theirs"}}),
        ..file
    };
    assert_eq!(
        store
            .judge_record(&theirs.header().unwrap(), "m-2")
            .unwrap(),
        Verdict::Apply
    );
    store.apply_record(&theirs, "m-2", None, None).unwrap();
    assert_eq!(store.signature(Language::EnglishUs).unwrap(), "Theirs");
    assert!(store.records_to_write(&database, at(2)).unwrap().is_empty());
}
