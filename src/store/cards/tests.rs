//! The address book without a server: what a card read does here (decisions 4a and 4b in
//! doc/remote-sync.md), and what's written there (`sync/tests.rs` runs it against Stalwart).

use chrono::Utc;

use super::*;
use crate::address::Address;
use crate::rich::TextFormat;
use crate::store::{Incoming, Mailbox};

fn mail_from(store: &Store, from: &str, name: &str) -> ContactId {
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
            received_at: Utc::now(),
            jmap_id: None,
            bcc: "",
            message_id: None,
            references: "",
            thread: None,
        })
        .unwrap();
    store.contact_of(from).unwrap().unwrap()
}

fn card(id: &str, uid: &str, name: &str, emails: &[&str]) -> ServerCard {
    ServerCard {
        id: id.into(),
        uid: uid.into(),
        group: false,
        name: name.into(),
        company: String::new(),
        emails: emails.iter().map(ToString::to_string).collect(),
        photo: None,
    }
}

/// Everything `cards_to_write` gives, written as the server would take it: the cards made as
/// `c<n>`, the group as `g`.
fn write_all(store: &Store) -> CardPlan {
    let plan = store.cards_to_write().unwrap();
    for (n, write) in plan.write.iter().enumerate() {
        let id = write
            .card
            .clone()
            .unwrap_or_else(|| format!("c{n}-{}", write.uid));
        store.card_written(write, &id, Some("blob")).unwrap();
    }
    for id in &plan.destroy {
        store.card_destroyed(id).unwrap();
    }
    if let Some(group) = &plan.group {
        let id = group.card.clone().unwrap_or_else(|| "g".into());
        store.group_written(&id, &group.members).unwrap();
    }
    plan
}

#[test]
fn a_card_made_elsewhere_approves_them_and_one_deleted_makes_them_new_again() {
    let store = Store::open_in_memory().unwrap();
    let jana = mail_from(&store, "jana@example.sk", "Jana");
    let ads = mail_from(&store, "ads@example.com", "Ads");
    let prize = mail_from(&store, "prize@example.com", "Prize");
    store.set_sender_blocked(ads, true).unwrap();
    store.set_sender_spam(prize, true).unwrap();
    // On the phone: Jana, the blocked sender, the spammer, and someone who hasn't written.
    assert!(
        store
            .card_seen(&card("1", "phone-1", "Jana N.", &["Jana@example.sk"]), None)
            .unwrap()
    );
    store
        .card_seen(&card("2", "phone-2", "Ads", &["ads@example.com"]), None)
        .unwrap();
    store
        .card_seen(&card("3", "phone-3", "Prize", &["prize@example.com"]), None)
        .unwrap();
    store
        .card_seen(
            &card(
                "4",
                "phone-4",
                "Otto Novák",
                &["otto@example.com", "otto@work.example"],
            ),
            None,
        )
        .unwrap();
    let contact = |id| store.contact(id).unwrap().unwrap();
    assert!(contact(jana).approved);
    assert_eq!(contact(jana).name, "Jana", "the name mail gave stays");
    assert!(
        contact(ads).blocked && !contact(ads).approved,
        "stays as they are"
    );
    assert!(contact(prize).spam && !contact(prize).approved);
    let otto = store.contact_of("otto@work.example").unwrap().unwrap();
    assert_eq!(contact(otto).name, "Otto Novák");
    assert_eq!(
        contact(otto).addresses,
        ["otto@example.com", "otto@work.example"]
    );
    assert!(contact(otto).approved);
    // Read again, unchanged: nothing.
    assert!(
        !store
            .card_seen(&card("1", "phone-1", "Jana N.", &["jana@example.sk"]), None)
            .unwrap()
    );
    // Taken back to New senders here, her card stays and doesn't approve her again.
    store.set_sender_approved(jana, false).unwrap();
    assert!(
        !store
            .card_seen(&card("1", "phone-1", "Jana", &["jana@example.sk"]), None)
            .unwrap()
    );
    assert!(!contact(jana).approved);
    // An address added to it does.
    let work = mail_from(&store, "jana@work.example", "Jana");
    store
        .card_seen(
            &card(
                "1",
                "phone-1",
                "Jana",
                &["jana@example.sk", "jana@work.example"],
            ),
            None,
        )
        .unwrap();
    assert!(contact(work).approved);
    assert!(!contact(jana).approved, "only whoever was added");

    // Otto's card deleted on the phone: a new sender again.
    assert!(store.card_gone("4").unwrap());
    assert!(!contact(otto).approved);
    // Jana's work address on another card too: hers stays.
    store.set_sender_approved(jana, true).unwrap();
    store
        .card_seen(&card("5", "phone-5", "Jana", &["jana@example.sk"]), None)
        .unwrap();
    store.card_gone("1").unwrap();
    assert!(contact(jana).approved);
    assert!(!contact(work).approved, "on no other card");
    // Me never.
    let me = store.me().unwrap().unwrap();
    store
        .card_seen(&card("6", "phone-6", "Me", &[&me.addresses[0]]), None)
        .unwrap();
    store.card_gone("6").unwrap();
    assert!(contact(me.id).approved && contact(me.id).me);
}

#[test]
fn approved_contacts_and_me_are_cards_and_those_in_the_news_the_groups() {
    let store = Store::open_in_memory().unwrap();
    let jana = mail_from(&store, "jana@example.sk", "Jana Nováková");
    let digest = mail_from(&store, "digest@example.com", "Digest");
    let stranger = mail_from(&store, "stranger@example.com", "Stranger");
    let maria = mail_from(&store, "maria@example.com", "Maria");
    store.set_sender_approved(jana, true).unwrap();
    // ⇧N approves them as it puts them in the news (`mail::news`).
    store.set_sender_approved(digest, true).unwrap();
    store.set_sender_news(digest, true).unwrap();
    store.set_sender_approved(maria, true).unwrap();
    store
        .set_language_rule("jana@example.sk", crate::spelling::Language::Slovak)
        .unwrap();
    // Maria has a card of her own, made on the phone: none is made for her.
    store
        .card_seen(&card("m", "phone-m", "Maria", &["maria@example.com"]), None)
        .unwrap();
    let plan = write_all(&store);
    let me = store.me().unwrap().unwrap().id;
    let written: Vec<ContactId> = plan.write.iter().map(|write| write.contact).collect();
    assert!(written.contains(&jana) && written.contains(&digest) && written.contains(&me));
    assert!(!written.contains(&maria) && !written.contains(&stranger));
    let janas = plan
        .write
        .iter()
        .find(|write| write.contact == jana)
        .unwrap();
    assert_eq!(
        janas.uid,
        store.record_of(jana).unwrap().unwrap().uid,
        "her record's"
    );
    assert_eq!(
        janas.fields,
        CardFields {
            name: "Jana Nováková".into(),
            company: String::new(),
            emails: vec!["jana@example.sk".into()],
            language: Some("sk".into()),
            photo: None,
        }
    );
    let group = plan.group.unwrap();
    let digests = plan
        .write
        .iter()
        .find(|write| write.contact == digest)
        .unwrap();
    assert_eq!(group.members, BTreeSet::from([digests.uid.clone()]));
    // Written: nothing more.
    assert!(store.cards_to_write().unwrap().is_empty());

    // Renamed here, a picture: her card again, the picture uploaded once.
    store
        .save_contact(&ContactEdit {
            id: Some(jana),
            name: "Jana N.".into(),
            addresses: vec!["jana@example.sk".into()],
            picture: PictureEdit::Set(vec![1, 2, 3]),
            ..ContactEdit::default()
        })
        .unwrap();
    let plan = write_all(&store);
    assert_eq!(plan.write.len(), 1);
    assert_eq!(plan.write[0].picture.as_deref(), Some(&[1u8, 2, 3][..]));
    store
        .save_contact(&ContactEdit {
            id: Some(jana),
            name: "Jana Nováková".into(),
            addresses: vec!["jana@example.sk".into()],
            ..ContactEdit::default()
        })
        .unwrap();
    let plan = write_all(&store);
    assert_eq!(plan.write[0].picture, None, "the same picture");
    assert_eq!(plan.write[0].blob.as_deref(), Some("blob"));

    // Maria in the news: her card, the phone's, is the group's member.
    store.set_sender_news(maria, true).unwrap();
    let plan = write_all(&store);
    assert!(plan.write.is_empty());
    assert!(plan.group.unwrap().members.contains("phone-m"));

    // Back to New senders, and blocked: Waterway's cards go, the phone's stays.
    let janas_card = (store.card_rows().unwrap().into_iter())
        .find(|row| row.ours && row.contact_id == Some(jana))
        .unwrap()
        .id;
    store.set_sender_approved(jana, false).unwrap();
    store.set_sender_blocked(maria, true).unwrap();
    let plan = write_all(&store);
    assert_eq!(plan.destroy, [janas_card]);
    assert!(store.card_rows().unwrap().iter().any(|row| row.id == "m"));
    assert!(!plan.group.unwrap().members.contains("phone-m"));
}

#[test]
fn a_name_changed_on_waterways_card_is_the_contacts() {
    let store = Store::open_in_memory().unwrap();
    let jana = mail_from(&store, "jana@example.sk", "Jana");
    store.set_sender_approved(jana, true).unwrap();
    let plan = write_all(&store);
    let write = plan
        .write
        .iter()
        .find(|write| write.contact == jana)
        .unwrap();
    let id = format!(
        "c{}-{}",
        plan.write.iter().position(|w| w.contact == jana).unwrap(),
        write.uid
    );
    // Read back as written: nothing.
    let mut seen = card(&id, &write.uid, "Jana", &["jana@example.sk"]);
    assert!(!store.card_seen(&seen, None).unwrap());
    // Fixed on the phone: a name, a company, an address no one has.
    seen.name = "Jana Nováková".into();
    seen.company = "Acme".into();
    seen.emails.push("jana@acme.example".into());
    assert!(store.card_seen(&seen, None).unwrap());
    let contact = store.contact(jana).unwrap().unwrap();
    assert_eq!(contact.name, "Jana Nováková");
    assert_eq!(contact.company, "Acme");
    assert_eq!(contact.addresses, ["jana@example.sk", "jana@acme.example"]);
    // Which is written back as it is now.
    let plan = write_all(&store);
    assert_eq!(plan.write.len(), 1);
    assert_eq!(
        plan.write[0].fields.emails,
        ["jana@example.sk", "jana@acme.example"]
    );
    // A photo put on it there.
    assert!(store.card_seen(&seen, Some(&[7, 7, 7])).unwrap());
    assert_eq!(store.contact_picture(jana).unwrap(), Some(vec![7, 7, 7]));
}

#[test]
fn the_rule_names_the_group() {
    let rule = news_rule();
    assert!(rule.contains(NEWS_GROUP));
    assert!(
        rule.contains("fileinto \"INBOX.News\";"),
        "Fastmail's folder names"
    );
    assert!(rule.starts_with("require [\"fileinto\", \"vnd.cyrus.jmapquery\"];"));
}

#[test]
fn a_version_26_database_has_no_cards_yet_and_isnt_asked_about_them() {
    use super::super::schema::{MIGRATIONS, SCHEMA};
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "{SCHEMA} {} PRAGMA user_version = 26;
             INSERT INTO contacts (id, name, approved) VALUES (10, 'Jana', 1);
             INSERT INTO contact_addresses (id, address, contact_id, position)
             VALUES (10, 'jana@example.sk', 10, 0);",
            MIGRATIONS[..25].join(" ")
        ))
        .unwrap();
    let store = Store::with_connection(connection, None).unwrap();
    assert!(store.card_rows().unwrap().is_empty());
    assert_eq!(store.cards_wanted().unwrap(), None);
    // Asked, and allowed: her card's to write.
    store.set_cards_wanted(true).unwrap();
    let plan = store.cards_to_write().unwrap();
    assert!(
        plan.write
            .iter()
            .any(|write| write.contact == ContactId(10))
    );
}
