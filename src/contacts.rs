//! Contacts in order and under their letters, as the Contacts tab lists them (`contact_list.rs`):
//! alphabetical by name, or by address without one, ignoring case and diacritics (Čapek with the
//! Cs). No gpui: unit tested.

use crate::store::Contact;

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
    for letter in text.chars().flat_map(char::to_lowercase) {
        match letter {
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
    folded
}

/// What a contact is ordered by: its name (or address) folded, then as it's written.
fn sort_key(contact: &Contact) -> (String, String, i64) {
    let name = contact.shown_name();
    (fold(name), name.to_string(), contact.id.0)
}

/// Puts contacts in alphabetical order: by name, or by address without one, ignoring case and
/// diacritics.
pub fn sort(contacts: &mut [Contact]) {
    contacts.sort_by_cached_key(sort_key);
}

/// The letter a contact is listed under: its name's first (or its address's), without
/// diacritics, in capitals; `#` for anything but a letter.
pub fn letter(contact: &Contact) -> String {
    match fold(contact.shown_name())
        .chars()
        .find(|c| !c.is_whitespace())
    {
        Some(first) if first.is_alphabetic() => first.to_uppercase().collect(),
        _ => "#".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::ContactId;

    fn contact(id: i64, name: &str, address: &str) -> Contact {
        Contact {
            id: ContactId(id),
            name: name.into(),
            addresses: vec![address.into()],
            approved: true,
            news: false,
            blocked: false,
            first_seen_at: None,
            has_picture: false,
        }
    }

    #[test]
    fn folding_leaves_out_case_and_diacritics() {
        assert_eq!(fold("Čapek"), "capek");
        assert_eq!(fold("Tomáš Kováč"), "tomas kovac");
        assert_eq!(fold("Ľudovít Štúr"), "ludovit stur");
        assert_eq!(fold("Straße"), "strasse");
        assert_eq!(fold("jana@zoznam.sk"), "jana@zoznam.sk");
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
    }
}
