//! Recipients in To, Cc and Bcc, as the Mac app's `pills.rs` and `contacts.rs` have them. Here a
//! field is one of Rune's text fields with pills in its text (`Mark::Pill`), so the cursor, the
//! selection, ⌫ and undo come with the field; the id of a pill is the address it's for.

use std::ops::Range;

use rune::TextEdit;

use crate::address::{self, Address};

/// Someone known, as much of them as writing to them takes.
#[derive(Clone, Debug)]
pub struct Contact {
    pub name: &'static str,
    pub address: &'static str,
    pub approved: bool,
    pub blocked: bool,
}

const fn contact(name: &'static str, address: &'static str) -> Contact {
    Contact {
        name,
        address,
        approved: true,
        blocked: false,
    }
}

/// The sample contacts: made up, as in the Mac app's sample mail.
pub const CONTACTS: [Contact; 6] = [
    contact("Emma Clarke", "emma@example.com"),
    contact("Jana Nováková", "jana.novakova@example.sk"),
    contact("Jana Nováková", "jana@example.com"),
    contact("Peter Kováč", "peter@example.sk"),
    Contact {
        blocked: true,
        ..contact("Loud Deals", "deals@example.net")
    },
    Contact {
        approved: false,
        ..contact("Janek New", "janek@example.org")
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A contact's address: their name.
    Contact,
    /// An address no contact has: gray, the address.
    Unknown,
    /// Not an address at all: red, to fix before sending.
    Invalid,
    /// A blocked contact's address: red; nothing's sent to them.
    Blocked,
}

/// What a pill for `address` is, and what it says.
pub fn label(address: &Address) -> (Kind, String) {
    if !address::is_valid(&address.email) {
        return (Kind::Invalid, address.email.clone());
    }
    let contact = (CONTACTS.iter()).find(|c| c.address.eq_ignore_ascii_case(&address.email));
    match contact {
        Some(contact) if contact.blocked => (Kind::Blocked, contact.name.to_string()),
        Some(contact) => (Kind::Contact, contact.name.to_string()),
        None => (Kind::Unknown, address.email.clone()),
    }
}

/// The address a pill's id is.
pub fn of_id(id: &str) -> Address {
    address::parse_list(id)
        .into_iter()
        .next()
        .unwrap_or_else(|| Address::new("", id))
}

/// Everyone in a field, in order.
pub fn of(field: &TextEdit) -> Vec<Address> {
    field.pills().map(|(_, id)| of_id(id)).collect()
}

/// A field with these in it.
pub fn field_of(addresses: &[Address]) -> TextEdit {
    let mut field = TextEdit::new("");
    for address in addresses {
        field.insert_pill(address.header(), &label(address).1);
    }
    field.clear_history();
    field
}

/// What's typed between a field's pills, not one yet: each stretch of it.
pub fn typed(field: &TextEdit) -> Vec<Range<usize>> {
    let mut gaps = Vec::new();
    let mut from = 0;
    for (pill, _) in field.pills() {
        gaps.push(from..pill.start);
        from = pill.end;
    }
    gaps.push(from..field.text.len());
    gaps.retain(|gap| !field.text[gap.clone()].trim().is_empty());
    gaps
}

/// The stretch of typed text the cursor's in or at the end of.
pub fn typing(field: &TextEdit) -> Option<Range<usize>> {
    let (from, to) = field.range();
    (from == to)
        .then(|| {
            typed(field)
                .into_iter()
                .find(|gap| gap.start <= to && to <= gap.end)
        })
        .flatten()
}

/// Puts `address` in place of `range`, as its pill.
pub fn put(field: &mut TextEdit, range: Range<usize>, address: &Address) {
    field.replace_with_pill(range, address.header(), &label(address).1);
}

/// Makes pills of what's typed: all of it (`whole`: Tab, Return, the cursor leaving), or what a
/// comma or semicolon has finished. One undo step. Whether it did anything.
pub fn finish(field: &mut TextEdit, whole: bool) -> bool {
    let mut changes = Vec::new();
    for gap in typed(field) {
        let text = field.text[gap.clone()].to_string();
        let (done, rest) = match whole {
            true => (address::parse_list(&text), ""),
            false => address::finished(&text),
        };
        if !done.is_empty() {
            changes.push((gap.start..gap.end - rest.len(), done));
        }
    }
    if changes.is_empty() {
        return false;
    }
    field.undo_group(|field| {
        // From the last, so those before stay where they are.
        for (range, addresses) in changes.into_iter().rev() {
            let mut at = range;
            for address in &addresses {
                let before = field.text.len() - at.len();
                put(field, at.clone(), address);
                let end = at.start + field.text.len() - before;
                at = end..end;
            }
        }
        field.set_caret(field.text.len());
    });
    true
}

/// A name or address without its diacritics and case, to look for it by.
fn fold(text: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    (text.nfd())
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

/// The addresses to suggest for `query`: approved contacts' whose name, or address, has every
/// word of it, those starting with what's typed first; not those `taken` already.
pub fn suggest(query: &str, taken: &[Address]) -> Vec<Address> {
    let words: Vec<String> = fold(query).split_whitespace().map(String::from).collect();
    let Some(first) = words.first() else {
        return Vec::new();
    };
    let is_taken = |at: &str| taken.iter().any(|t| t.email.eq_ignore_ascii_case(at));
    let mut found: Vec<(bool, Address)> = (CONTACTS.iter())
        .filter(|c| c.approved && !c.blocked && !is_taken(c.address))
        .filter_map(|c| {
            let (name, at) = (fold(c.name), fold(c.address));
            let hit = |word: &String| name.contains(word) || at.contains(word);
            let starts = at.starts_with(first) || {
                let mut words = name.split(|c: char| !c.is_alphanumeric());
                words.any(|word| word.starts_with(first))
            };
            (words.iter().all(hit)).then(|| (!starts, Address::new(c.name, c.address)))
        })
        .collect();
    found.sort_by_key(|(later, _)| *later);
    found.into_iter().map(|(_, address)| address).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions_are_known_contacts_whatever_the_diacritics() {
        let found = |query| {
            let found = suggest(query, &[]);
            found.into_iter().map(|a| a.email).collect::<Vec<_>>()
        };
        assert_eq!(
            found("novak"),
            ["jana.novakova@example.sk", "jana@example.com"]
        );
        assert_eq!(found("kovac pet"), ["peter@example.sk"]);
        // Not a new sender, nor a blocked one.
        assert!(found("janek").is_empty() && found("deals").is_empty());
        let taken = [Address::new("", "Jana@example.com")];
        assert_eq!(suggest("jana", &taken).len(), 1);
    }

    #[test]
    fn whats_typed_becomes_pills_in_one_step() {
        let mut field = TextEdit::new("Emma <emma@example.com>, nobody@example.org, pet");
        assert!(finish(&mut field, false));
        let emails =
            |field: &TextEdit| -> Vec<String> { of(field).into_iter().map(|a| a.email).collect() };
        assert_eq!(emails(&field), ["emma@example.com", "nobody@example.org"]);
        assert_eq!(field.text[typed(&field)[0].clone()].trim(), "pet");
        field.undo();
        assert_eq!(
            field.text,
            "Emma <emma@example.com>, nobody@example.org, pet"
        );
        field.redo();
        assert!(finish(&mut field, true));
        assert_eq!(emails(&field).len(), 3);
        assert_eq!(label(&of(&field)[2]).0, Kind::Invalid);
    }
}
