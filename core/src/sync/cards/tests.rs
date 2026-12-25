//! A card as JSContact has it, read and written around (`server_card`, `in_step`): Fastmail's
//! cards as it makes them (an Autosaved one: a name in parts, surname first; an address's
//! labels). `sync/tests.rs` runs the rest against Stalwart.

use super::*;

/// A card as Fastmail's Autosaved group makes one.
fn autosaved() -> Value {
    json!({
        "id": "D-1", "uid": "2d3f0f3b", "kind": "individual",
        "name": {"components": [{"value": "Nováková", "kind": "surname"},
                                {"value": "Jana", "kind": "given"}]},
        "emails": {"2983b1": {"pref": 1, "contexts": {"private": true},
                              "address": "jana@example.sk"}},
    })
}

fn write(fields: CardFields, before: Option<CardFields>) -> CardWrite {
    CardWrite {
        card: Some("D-1".into()),
        ours: false,
        before,
        uid: "2d3f0f3b".into(),
        contact: crate::store::ContactId(1),
        fields,
        picture: None,
        blob: None,
    }
}

fn janas() -> CardFields {
    CardFields {
        name: "Jana Nováková".into(),
        company: String::new(),
        emails: vec!["jana@example.sk".into(), "jana@work.sk".into()],
        language: Some("sk".into()),
        photo: Some("digest".into()),
    }
}

#[test]
fn a_name_in_parts_reads_as_its_shown() {
    let card = server_card(&autosaved()).unwrap();
    assert_eq!(card.name, "Jana Nováková", "given name first");
    let mut ordered = autosaved();
    ordered["name"]["isOrdered"] = json!(true);
    assert_eq!(server_card(&ordered).unwrap().name, "Nováková Jana");
}

#[test]
fn a_card_made_elsewhere_is_written_around_whats_on_it() {
    let card = autosaved();
    let patch = in_step(&write(janas(), None), &card, Some("blob-1"));
    assert!(!patch.contains_key("name"), "the same name: its parts stay");
    assert!(
        !patch.contains_key("organizations"),
        "nothing taken that Wavelope didn't have there"
    );
    // Her first address keeps its entry and labels; the second is new, after it.
    assert_eq!(
        patch["emails"],
        json!({"2983b1": {"pref": 1, "contexts": {"private": true},
                          "address": "jana@example.sk"},
               "w2": {"@type": "EmailAddress", "address": "jana@work.sk", "pref": 2}})
    );
    assert_eq!(patch["preferredLanguages"]["l1"]["language"], "sk");
    assert_eq!(patch["media"]["photo"]["blobId"], "blob-1");

    // As written, nothing differs.
    let mut after = card.clone();
    after["emails"] = patch["emails"].clone();
    after["preferredLanguages"] = patch["preferredLanguages"].clone();
    after["media"] = patch["media"].clone();
    assert!(in_step(&write(janas(), Some(janas())), &after, Some("blob-1")).is_empty());

    // What's no address isn't read, and stays as it was when the others are written.
    let mut with_bad = after.clone();
    with_bad["emails"]["x"] = json!({"address": "jana@"});
    assert!(in_step(&write(janas(), Some(janas())), &with_bad, Some("blob-1")).is_empty());
    let moved = CardFields {
        emails: vec!["jana@work.sk".into()],
        ..janas()
    };
    let patch = in_step(&write(moved, Some(janas())), &with_bad, Some("blob-1"));
    assert_eq!(patch["emails"]["x"], json!({"address": "jana@"}));
    assert_eq!(patch["emails"].as_object().unwrap().len(), 2);

    // Renamed here: the name whole. A company cleared here and the picture taken off: only
    // what Wavelope had there goes, the card's other media stay.
    after["organizations"] = json!({"o1": {"name": "Acme"}});
    after["media"]["logo"] = json!({"kind": "logo", "uri": "https://example.com/logo.png"});
    let before = CardFields {
        company: "Acme".into(),
        ..janas()
    };
    let now = CardFields {
        name: "Jana Nová".into(),
        photo: None,
        ..janas()
    };
    let patch = in_step(&write(now, Some(before)), &after, None);
    assert_eq!(patch["name"], json!({"@type": "Name", "full": "Jana Nová"}));
    assert_eq!(patch["organizations"], Value::Null);
    assert_eq!(patch["media/photo"], Value::Null);
    assert!(!patch.contains_key("media/logo"));
    assert!(!patch.contains_key("emails"));
}
