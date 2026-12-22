//! What contacts being merged differ in, and the merge keeping what's picked. (Merging with
//! nothing picked is in `store/tests.rs`.)

use chrono::{Duration, TimeZone, Utc};

use super::*;
use crate::address::Address;
use crate::rich::TextFormat;
use crate::store::{ContactEdit, Incoming, Mailbox, PictureEdit};

/// Mail from `name` at `from`, come in: they're a new sender.
fn mail_from(store: &Store, name: &str, from: &str) -> ContactId {
    store
        .insert_incoming(&Incoming {
            mailbox: Mailbox::Inbox,
            seen: false,
            from: Address::new(name, from),
            reply_to: "",
            to: "me@example.com",
            cc: "",
            subject: "Hello",
            text: "Hi.",
            html: "",
            format: TextFormat::default(),
            remote_images: 0,
            received_at: Utc.with_ymd_and_hms(2026, 1, 1, 9, 0, 0).unwrap()
                + Duration::minutes(from.len() as i64),
            jmap_id: None,
            bcc: "",
            message_id: None,
            references: "",
            thread: None,
        })
        .unwrap();
    store.contact_of(from).unwrap().unwrap()
}

/// Contact `id` given a company and a picture, its name and address as they are.
fn edit(store: &Store, id: ContactId, company: &str, picture: Option<&[u8]>) {
    let contact = store.contact(id).unwrap().unwrap();
    let edit = ContactEdit {
        id: Some(id),
        name: contact.name,
        company: company.into(),
        addresses: contact.addresses,
        picture: picture.map_or(PictureEdit::Keep, |png| PictureEdit::Set(png.to_vec())),
        ..Default::default()
    };
    store.save_contact(&edit).unwrap();
}

fn asked(merging: &Merging) -> Vec<MergeField> {
    merging.choices.iter().map(|choice| choice.field).collect()
}

fn says(merging: &Merging, field: MergeField) -> Vec<(ContactId, &str)> {
    let choice = (merging.choices.iter()).find(|choice| choice.field == field);
    (choice.unwrap().options.iter())
        .map(|option| (option.of, option.says.as_str()))
        .collect()
}

/// Where the mail that came from `address` is.
fn place(store: &Store, address: &str) -> String {
    (store.connection)
        .query_row(
            "SELECT t.mailbox FROM emails e JOIN threads t ON t.id = e.thread_id
             JOIN contact_addresses a ON a.id = e.from_address_id WHERE a.address = ?1",
            [address],
            |row| row.get(0),
        )
        .unwrap()
}

#[test]
fn contacts_that_agree_have_nothing_to_pick() {
    let store = Store::open_in_memory().unwrap();
    let jana = mail_from(&store, "Jana", "jana@example.com");
    let work = mail_from(&store, "Jana", "jana@work.example.com");
    // A name, a company or a picture only one of them has is no choice: it's kept.
    let nameless = mail_from(&store, "", "j@example.com");
    edit(&store, work, "Acme", Some(&[1]));
    let merging = store.merging(&[jana, work, nameless]).unwrap();
    assert_eq!(merging.into.id, jana);
    assert_eq!(merging.others.len(), 2);
    assert_eq!(merging.choices, []);
    assert!(store.merging(&[jana, jana]).is_err(), "one alone");
}

#[test]
fn what_contacts_differ_in_is_a_choice_each_value_once_the_first_s_first() {
    let store = Store::open_in_memory().unwrap();
    let jana = mail_from(&store, "Jana", "jana@example.com");
    let work = mail_from(&store, "J. Nováková", "jana@work.example.com");
    let again = mail_from(&store, "Jana", "jana@home.example.com");
    edit(&store, jana, "Acme", Some(&[1]));
    edit(&store, work, "Globex", Some(&[2]));
    edit(&store, again, "Acme", Some(&[2]));
    store.set_sender_news(work, true).unwrap();
    store.set_sender_approved(work, true).unwrap();
    store
        .set_language_rule("work.example.com", Language::Slovak)
        .unwrap();

    let merging = store.merging(&[jana, work, again]).unwrap();
    assert_eq!(asked(&merging), MergeField::ALL);
    assert_eq!(
        says(&merging, MergeField::Name),
        [(jana, "Jana"), (work, "J. Nováková")]
    );
    assert_eq!(
        says(&merging, MergeField::Picture),
        [(jana, "Jana"), (work, "J. Nováková")],
        "the same picture once"
    );
    assert_eq!(
        says(&merging, MergeField::Company),
        [(jana, "Acme"), (work, "Globex")]
    );
    assert_eq!(
        says(&merging, MergeField::Mail),
        [(jana, "Inbox, as a new sender"), (work, "News")]
    );
    assert_eq!(
        says(&merging, MergeField::Language),
        [(jana, "English"), (work, "Slovenčina")]
    );
    // In the order given, the first's values first.
    let merging = store.merging(&[work, jana]).unwrap();
    assert_eq!(
        says(&merging, MergeField::Name),
        [(work, "J. Nováková"), (jana, "Jana")]
    );
}

#[test]
fn a_merge_keeps_what_s_picked() {
    let store = Store::open_in_memory().unwrap();
    let jana = mail_from(&store, "Jana", "jana@example.com");
    let work = mail_from(&store, "J. Nováková", "jana@work.example.com");
    edit(&store, jana, "Acme", Some(&[1]));
    edit(&store, work, "Globex", Some(&[2]));
    store.set_sender_news(work, true).unwrap();
    store.set_sender_approved(work, true).unwrap();
    store
        .set_language_rule("jana@work.example.com", Language::Slovak)
        .unwrap();

    let picks = [
        (MergeField::Name, work),
        (MergeField::Picture, work),
        (MergeField::Company, jana),
        (MergeField::Mail, work),
        (MergeField::Language, work),
    ];
    let into = store.merge_contacts_keeping(&[jana, work], &picks).unwrap();
    assert_eq!(into, jana, "still into the first, its addresses first");
    let merged = store.contact(jana).unwrap().unwrap();
    assert_eq!(merged.name, "J. Nováková");
    assert_eq!(merged.company, "Acme");
    assert_eq!(
        merged.addresses,
        ["jana@example.com", "jana@work.example.com"]
    );
    assert_eq!(store.contact_picture(jana).unwrap(), Some(vec![2]));
    assert!(merged.approved && merged.news);
    // All their mail is filed as picked, and starts in the language picked.
    for address in &merged.addresses {
        assert_eq!(place(&store, address), "news");
        let language = store.language_rule_for(address).unwrap();
        assert_eq!(language, Some(Language::Slovak));
    }
    assert_eq!(store.contact(work).unwrap(), None);
}

#[test]
fn a_blocked_contact_let_in_by_the_pick_has_their_mail_back() {
    let store = Store::open_in_memory().unwrap();
    let blocked = mail_from(&store, "Jana", "jana@example.com");
    let known = mail_from(&store, "Jana", "jana@work.example.com");
    store.set_sender_blocked(blocked, true).unwrap();
    store.set_sender_approved(known, true).unwrap();
    assert_eq!(place(&store, "jana@example.com"), "blocked");
    let merging = store.merging(&[blocked, known]).unwrap();
    assert_eq!(
        says(&merging, MergeField::Mail),
        [(blocked, "Blocked"), (known, "Inbox")]
    );
    store
        .merge_contacts_keeping(&[blocked, known], &[(MergeField::Mail, known)])
        .unwrap();
    let merged = store.contact(blocked).unwrap().unwrap();
    assert_eq!(merged.status(), ContactStatus::Known);
    assert_eq!(place(&store, "jana@example.com"), "inbox");
    assert_eq!(place(&store, "jana@work.example.com"), "inbox");
}

#[test]
fn merged_into_me_my_mail_and_language_aren_t_asked_about() {
    let store = Store::open_in_memory().unwrap();
    store
        .set_identity(&Address::new("Me", "me@example.com"))
        .unwrap();
    let me = store.me().unwrap().unwrap();
    let old = mail_from(&store, "My old self", "old@example.sk");
    store.set_language_rule(".sk", Language::Slovak).unwrap();
    let merging = store.merging(&[old, me.id]).unwrap();
    assert_eq!(merging.into.id, me.id);
    assert_eq!(asked(&merging), [MergeField::Name]);
    // Picked all the same, they change nothing.
    let picks = [
        (MergeField::Name, old),
        (MergeField::Mail, old),
        (MergeField::Language, old),
    ];
    store.merge_contacts_keeping(&[old, me.id], &picks).unwrap();
    let merged = store.me().unwrap().unwrap();
    assert_eq!(merged.name, "My old self");
    assert!(merged.approved);
    assert_eq!(store.language_rule_for("me@example.com").unwrap(), None);
}

#[test]
fn a_pick_from_someone_not_merged_is_refused_and_nothing_merged() {
    let store = Store::open_in_memory().unwrap();
    let jana = mail_from(&store, "Jana", "jana@example.com");
    let work = mail_from(&store, "Jana N.", "jana@work.example.com");
    let other = mail_from(&store, "Other", "other@example.com");
    let picks = [(MergeField::Name, work), (MergeField::Company, other)];
    let merged = store.merge_contacts_keeping(&[jana, work], &picks);
    assert!(merged.is_err());
    assert_eq!(store.contact(jana).unwrap().unwrap().name, "Jana");
    assert!(store.contact(work).unwrap().is_some());
}
