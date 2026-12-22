//! Contacts in order and under their letters, as the Contacts tab lists them (`contact_list.rs`):
//! alphabetical by name, or by address without one, ignoring case and diacritics (Čapek with the
//! Cs); a contact's addresses as they're saved (`clean_addresses`); and those suggested as a
//! recipient is typed (`suggest`). No gpui: unit tested.

use crate::address::{self, Address};
use crate::query;
use crate::store::{Contact, ContactId};

/// Latin letters with diacritics, each with the letter it is without them.
const MARKED: &[(&str, char)] = &[
    ("áàâäãåāąă", 'a'),
    ("čćçĉ", 'c'),
    ("ďđ", 'd'),
    ("éèêëěēęė", 'e'),
    ("ğĝ", 'g'),
    ("íìîïīı", 'i'),
    ("ĺľłļ", 'l'),
    ("ňñńņ", 'n'),
    ("óòôöõőøō", 'o'),
    ("ŕř", 'r'),
    ("šśşș", 's'),
    ("ťţț", 't'),
    ("úùûüůűū", 'u'),
    ("ýÿ", 'y'),
    ("žźż", 'z'),
];

/// `text` in lowercase, without diacritics: what ordering and matching go by (`Čapek` → `capek`,
/// `Straße` → `strasse`).
pub fn fold(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    for letter in text.chars() {
        fold_char(letter, &mut folded);
    }
    folded
}

/// `letter` folded as `fold` folds it, onto the end of `folded`.
pub fn fold_char(letter: char, folded: &mut String) {
    for letter in letter.to_lowercase() {
        match letter {
            // A mark on the letter before it: decomposed (`a` and `\u{301}`), as macOS names
            // files, or left by a capital's lowercase (`İ`).
            '\u{300}'..='\u{36f}' => {}
            'ß' => folded.push_str("ss"),
            'æ' => folded.push_str("ae"),
            'œ' => folded.push_str("oe"),
            letter => folded.push(
                MARKED
                    .iter()
                    .find(|(marked, _)| marked.contains(letter))
                    .map_or(letter, |(_, bare)| *bare),
            ),
        }
    }
}

/// What a contact is ordered by: me first, then those with no letter to be under (all of `#`
/// together, `(Acme)`, `1&1` and an emoji alike), then its name (or address) folded, then as
/// it's written.
fn sort_key(contact: &Contact) -> (bool, bool, String, String, i64) {
    let name = contact.shown_name();
    (
        !contact.me,
        letter(contact) != "#",
        fold(name),
        name.to_string(),
        contact.id.0,
    )
}

/// Puts contacts in alphabetical order: by name, or by address without one, ignoring case and
/// diacritics; me first, under Me (`letter`).
pub fn sort(contacts: &mut [Contact]) {
    contacts.sort_by_cached_key(sort_key);
}

/// The contact after `contact` in `sorted` (in `sort`'s order), or before it: `h` and `l` on a
/// contact's page. Whether or not they're among them: one moved to another drawer on their page
/// still has their place, between those who were either side.
pub fn neighbor(sorted: &[Contact], contact: &Contact, forward: bool) -> Option<ContactId> {
    let key = sort_key(contact);
    let mut others = (sorted.iter()).filter(|other| other.id != contact.id);
    let found = match forward {
        true => others.find(|other| sort_key(other) > key),
        false => others.rfind(|other| sort_key(other) < key),
    };
    found.map(|other| other.id)
}

/// The letter a contact is listed under: its name's first (or its address's), without
/// diacritics, in capitals; `#` for anything but a letter. Me, Me.
pub fn letter(contact: &Contact) -> String {
    if contact.me {
        return "Me".to_string();
    }
    match fold(contact.shown_name())
        .chars()
        .find(|c| !c.is_whitespace())
    {
        Some(first) if first.is_alphabetic() => first.to_uppercase().collect(),
        _ => "#".to_string(),
    }
}

/// Whether `contact` is one searched for (`query::parse`): every word of `query` (or phrase, in
/// quotes) is in their name, their company or one of their addresses, case and diacritics aside
/// (`novak` finds Nováková), or with `OR` any of them, brackets grouping. An empty query finds
/// everyone; one with nothing to look for in it (`OR` alone), no one.
pub fn matches(contact: &Contact, query: &str) -> bool {
    if query.trim().is_empty() {
        return true;
    }
    let Some(query) = query::parse(query) else {
        return false;
    };
    let (name, company) = (fold(&contact.name), fold(&contact.company));
    let addresses: Vec<String> = contact.addresses.iter().map(|a| fold(a)).collect();
    query.matches(&|part: &str| {
        let part = fold(part);
        name.contains(&part)
            || company.contains(&part)
            || addresses.iter().any(|address| address.contains(&part))
    })
}

/// An address suggested as a recipient is written (`suggest`).
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub contact: ContactId,
    pub name: String,
    pub address: String,
}

impl Suggestion {
    pub fn recipient(&self) -> Address {
        Address::new(self.name.clone(), self.address.clone())
    }
}

/// How many addresses are suggested at most.
pub const SUGGESTIONS: usize = 8;

/// The addresses to suggest for `query`, what's typed where a recipient goes: known contacts'
/// (not a new sender's, nor a blocked one's) whose name, or this address, has every word of it,
/// case and diacritics aside. Each contact's in their order (as the editor has them); first those
/// whose name has a word, or an address, starting with what's typed, then in `contacts`' order
/// (alphabetical). An address `taken` (in the field already) isn't suggested.
pub fn suggest(contacts: &[Contact], query: &str, taken: &[String]) -> Vec<Suggestion> {
    let words: Vec<String> = fold(query).split_whitespace().map(String::from).collect();
    let Some(first) = words.first() else {
        return Vec::new();
    };
    let is_taken = |address: &str| taken.iter().any(|t| t.eq_ignore_ascii_case(address));
    let mut found: Vec<(bool, &Contact, Vec<&String>)> = Vec::new();
    for contact in contacts.iter().filter(|c| c.approved && !c.blocked) {
        let name = fold(&contact.name);
        let hits = |address: &str| {
            let address = fold(address);
            words
                .iter()
                .all(|word| name.contains(word.as_str()) || address.contains(word.as_str()))
        };
        let addresses: Vec<&String> = (contact.addresses.iter())
            .filter(|address| hits(address) && !is_taken(address))
            .collect();
        if addresses.is_empty() {
            continue;
        }
        let starts = name
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| word.starts_with(first.as_str()))
            || contact
                .addresses
                .iter()
                .any(|address| fold(address).starts_with(first.as_str()));
        found.push((!starts, contact, addresses));
    }
    found.sort_by_key(|(later, _, _)| *later);
    found
        .into_iter()
        .flat_map(|(_, contact, addresses)| {
            addresses.into_iter().map(|address| Suggestion {
                contact: contact.id,
                name: contact.name.clone(),
                address: address.clone(),
            })
        })
        .take(SUGGESTIONS)
        .collect()
}

/// Why `address` can't be a contact's: it's another's, `name`'s (an address is one contact's).
pub fn someone_elses(address: &str, name: &str) -> String {
    format!("{address} is {name}'s already. To make them one, merge them on the index.")
}

/// A contact's addresses as typed, as they're saved: trimmed, in lowercase, each once (where it's
/// first), the empty ones dropped, in their order. Or what's wrong with them,
/// to say: one that isn't an address, or none at all.
pub fn clean_addresses(typed: &[String]) -> Result<Vec<String>, String> {
    let mut addresses: Vec<String> = Vec::new();
    for address in typed {
        let address = address.trim().to_lowercase();
        if address.is_empty() || addresses.contains(&address) {
            continue;
        }
        if !address::is_valid(&address) {
            return Err(format!("{address} isn't an e-mail address."));
        }
        addresses.push(address);
    }
    if addresses.is_empty() {
        return Err("A contact needs an address.".into());
    }
    Ok(addresses)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::ContactId;

    fn contact(id: i64, name: &str, address: &str) -> Contact {
        Contact {
            id: ContactId(id),
            name: name.into(),
            company: String::new(),
            addresses: vec![address.into()],
            approved: true,
            news: false,
            blocked: false,
            spam: false,
            first_seen_at: None,
            has_picture: false,
            me: false,
        }
    }

    #[test]
    fn folding_leaves_out_case_and_diacritics() {
        assert_eq!(fold("Čapek"), "capek");
        assert_eq!(fold("Tomáš Kováč"), "tomas kovac");
        assert_eq!(fold("Ľudovít Štúr"), "ludovit stur");
        assert_eq!(fold("Straße"), "strasse");
        assert_eq!(fold("jana@zoznam.sk"), "jana@zoznam.sk");
        // Decomposed, as macOS names files; and a capital whose lowercase is.
        assert_eq!(fold("Nova\u{301}kova\u{301}"), "novakova");
        assert_eq!(fold("İstanbul"), "istanbul");
    }

    #[test]
    fn contacts_go_alphabetically_by_name_or_address_ignoring_case_and_diacritics() {
        let mut contacts = vec![
            contact(1, "Zuzana", "z@example.sk"),
            contact(2, "Čestmír", "c@example.cz"),
            contact(3, "", "bob@example.com"),
            contact(4, "anna", "anna@example.com"),
            contact(5, "Cyril", "cyril@example.com"),
            contact(6, "Dana", "d@example.com"),
        ];
        sort(&mut contacts);
        let names: Vec<_> = contacts.iter().map(Contact::shown_name).collect();
        assert_eq!(
            names,
            [
                "anna",
                "bob@example.com",
                "Čestmír",
                "Cyril",
                "Dana",
                "Zuzana"
            ]
        );
        let letters: Vec<_> = contacts.iter().map(letter).collect();
        assert_eq!(letters, ["A", "B", "C", "C", "D", "Z"]);
        assert_eq!(letter(&contact(7, "", "1password@example.com")), "#");
        assert_eq!(letter(&contact(8, "Ľubo", "l@example.sk")), "L");
        // What has no letter to be under is all in one place, before `A`.
        let mut contacts = vec![
            contact(1, "Anna", "anna@example.com"),
            contact(2, "🌊 Surf", "surf@example.com"),
            contact(3, "1&1", "info@example.de"),
            contact(4, "(Acme)", "acme@example.com"),
            contact(5, "Žofia", "z@example.sk"),
        ];
        sort(&mut contacts);
        let letters: Vec<_> = contacts.iter().map(letter).collect();
        assert_eq!(letters, ["#", "#", "#", "A", "Z"]);
    }

    #[test]
    fn a_contacts_neighbors_are_either_side_of_where_they_are_or_would_be() {
        let mut contacts = vec![
            contact(1, "Anna", "anna@example.com"),
            contact(2, "Čestmír", "c@example.cz"),
            contact(3, "Dana", "d@example.com"),
        ];
        sort(&mut contacts);
        let next = |of: &Contact, forward| neighbor(&contacts, of, forward).map(|id| id.0);
        assert_eq!(next(&contacts[1], true), Some(3));
        assert_eq!(next(&contacts[1], false), Some(1));
        assert_eq!(next(&contacts[2], true), None, "nothing after the last");
        assert_eq!(next(&contacts[0], false), None, "nothing before the first");
        // Moved out of the group on their page, Bob still has his place, between Anna and
        // Čestmír; renamed there, he has the new name's.
        let bob = contact(4, "Bob", "bob@example.com");
        assert_eq!(next(&bob, true), Some(2));
        assert_eq!(next(&bob, false), Some(1));
        let renamed = contact(2, "Eva", "c@example.cz");
        assert_eq!(next(&renamed, false), Some(3), "not their own old place");
        assert_eq!(next(&renamed, true), None);
        // The same name, in the order of their ids.
        let twin = contact(5, "Dana", "dana@example.com");
        assert_eq!(next(&twin, false), Some(3));
    }

    #[test]
    fn addresses_are_saved_trimmed_in_lowercase_each_once_in_their_order() {
        let typed = |list: &[&str]| -> Vec<String> { list.iter().map(|a| a.to_string()).collect() };
        assert_eq!(
            clean_addresses(&typed(&[
                " Jana@Example.sk ",
                "",
                "jana@work.sk",
                "jana@example.sk"
            ])),
            Ok(typed(&["jana@example.sk", "jana@work.sk"]))
        );
        assert_eq!(
            clean_addresses(&typed(&["jana@example.sk", "jana@"])),
            Err("jana@ isn't an e-mail address.".into())
        );
        assert_eq!(
            clean_addresses(&typed(&["", "  "])),
            Err("A contact needs an address.".into())
        );
    }

    #[test]
    fn a_search_finds_a_name_or_an_address_case_and_diacritics_aside() {
        let jana = Contact {
            id: crate::store::ContactId(1),
            name: "Jana Nováková".into(),
            company: String::new(),
            addresses: vec!["jana@zoznam.sk".into(), "jana@praca.example".into()],
            approved: true,
            news: false,
            blocked: false,
            spam: false,
            first_seen_at: None,
            has_picture: false,
            me: false,
        };
        assert!(matches(&jana, ""));
        assert!(matches(&jana, "novak"));
        assert!(matches(&jana, "NOVÁK jana"));
        assert!(matches(&jana, "praca"), "a secondary address");
        assert!(matches(&jana, "zoznam.sk"));
        assert!(!matches(&jana, "peter"));
        assert!(!matches(&jana, "jana peter"), "every word");
    }

    #[test]
    fn a_search_takes_or_brackets_and_phrases() {
        let jana = Contact {
            id: crate::store::ContactId(1),
            name: "Jana Nováková".into(),
            company: "Acme".into(),
            addresses: vec!["jana@zoznam.sk".into()],
            approved: true,
            news: false,
            blocked: false,
            spam: false,
            first_seen_at: None,
            has_picture: false,
            me: false,
        };
        assert!(matches(&jana, "peter OR novak"));
        assert!(matches(&jana, "peter OR paul OR acme"));
        assert!(!matches(&jana, "peter OR paul"));
        assert!(matches(&jana, "zoznam (peter OR jana)"));
        assert!(!matches(&jana, "praca (peter OR jana)"));
        assert!(
            matches(&jana, "\"jana novakova\""),
            "a phrase, diacritics aside"
        );
        assert!(!matches(&jana, "\"novakova jana\""), "its words in order");
        assert!(matches(&jana, "\"jana nov"), "a phrase still being typed");
        // `or` in lowercase is a word, which she hasn't.
        assert!(!matches(&jana, "peter or novak"));
        assert!(!matches(&jana, "OR"), "nothing to look for");
    }

    #[test]
    fn known_contacts_are_suggested_each_address_that_matches_in_their_order() {
        let person = |id, name: &str, addresses: &[&str], approved, blocked| Contact {
            id: crate::store::ContactId(id),
            name: name.into(),
            company: String::new(),
            addresses: addresses.iter().map(|a| a.to_string()).collect(),
            approved,
            news: false,
            blocked,
            spam: false,
            first_seen_at: None,
            has_picture: false,
            me: false,
        };
        let contacts = [
            person(1, "Adam Janík", &["adam@x.sk"], true, false),
            person(2, "Bob", &["bob@janko.example"], true, false),
            person(
                3,
                "Jana Nováková",
                &["jana@zoznam.sk", "jana@praca.example"],
                true,
                false,
            ),
            person(4, "Jana Spammer", &["jana@spam.example"], false, false),
            person(5, "Janet Blocked", &["janet@x.com"], true, true),
            person(
                6,
                "Maria",
                &["maria@x.com", "m@home.example", "m@old.example"],
                true,
                false,
            ),
        ];
        let addresses = |query, taken: &[&str]| -> Vec<String> {
            let taken: Vec<String> = taken.iter().map(|a| a.to_string()).collect();
            suggest(&contacts, query, &taken)
                .into_iter()
                .map(|s| s.address)
                .collect()
        };
        // A name's word starting with it first (Jana, then Janík), then one that has it inside
        // (bob@janko); the new sender and the blocked one never.
        assert_eq!(
            addresses("jan", &[]),
            [
                "adam@x.sk",
                "jana@zoznam.sk",
                "jana@praca.example",
                "bob@janko.example"
            ]
        );
        assert_eq!(
            addresses("NOVÁK", &[]),
            ["jana@zoznam.sk", "jana@praca.example"]
        );
        // An address matching alone: that one, not the others before it.
        assert_eq!(addresses("home", &[]), ["m@home.example"]);
        // Her name matching: all of hers, in her order.
        assert_eq!(
            addresses("maria", &[]),
            ["maria@x.com", "m@home.example", "m@old.example"]
        );
        // One in the field already isn't suggested again.
        assert_eq!(
            addresses("praca", &["jana@zoznam.sk"]),
            ["jana@praca.example"]
        );
        assert!(addresses("spam", &[]).is_empty());
        assert!(addresses("  ", &[]).is_empty());
        let jana = &suggest(&contacts, "nov", &[])[0];
        assert_eq!(jana.recipient().header(), "Jana Nováková <jana@zoznam.sk>");
    }
}
