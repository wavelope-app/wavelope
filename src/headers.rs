//! A message's header section, as the database keeps it (`emails.headers`): each field as the
//! server gave it (JMAP's `headers`, raw: folded as it was), `Name:value`, a CRLF after each, in
//! the order they're in the message. What's read from it (`dmarc.rs`) is read again from here
//! as it's needed, so a rule that changes needs nothing asked of the server.

/// The section of a message whose fields are these, names and raw values, in order.
pub fn section<'a>(fields: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    let mut section = String::new();
    for (name, value) in fields {
        section.push_str(name);
        section.push(':');
        section.push_str(value);
        section.push_str("\r\n");
    }
    section
}

/// The raw values of the fields named `name` (case aside) in `section`, in order: the topmost
/// first.
#[cfg(test)]
pub fn values<'a>(section: &'a str, name: &str) -> Vec<&'a str> {
    fields(section)
        .filter(|(field, _)| field.trim().eq_ignore_ascii_case(name))
        .map(|(_, value)| value)
        .collect()
}

/// The fields a server writes on mail as it delivers it, which whoever sent it can't take off.
pub const DELIVERED: [&str; 4] = [
    "Return-Path",
    "Delivered-To",
    "X-Delivered-To",
    "Authentication-Results",
];

/// Whether a message with fields of these names was delivered: someone sent it. One made on the
/// server (`Email/set`: a record, a draft, mine as it's sent) has none of `DELIVERED`.
pub fn delivered<'a>(mut names: impl Iterator<Item = &'a str>) -> bool {
    names.any(|name| (DELIVERED.iter()).any(|field| name.trim().eq_ignore_ascii_case(field)))
}

/// Each field in `section`, in order: its name and its raw value (a line of its own, and the
/// lines that fold it, starting with white space).
pub fn fields(section: &str) -> impl Iterator<Item = (&str, &str)> {
    // Where each field starts: the first line, and each line that doesn't fold the one before.
    let starts: Vec<usize> = (section.match_indices('\n'))
        .map(|(at, _)| at + 1)
        .filter(|&at| at < section.len() && !section[at..].starts_with([' ', '\t']))
        .collect();
    let starts = std::iter::once(0).chain(starts);
    let ends = starts.clone().skip(1).chain(std::iter::once(section.len()));
    starts.zip(ends).filter_map(move |(start, end)| {
        let field = section[start..end]
            .strip_suffix('\n')
            .unwrap_or(&section[start..end]);
        let field = field.strip_suffix('\r').unwrap_or(field);
        field.split_once(':')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_section_keeps_its_fields_in_order_folded_as_they_were() {
        let section = section([
            (
                "Authentication-Results",
                " mx2.example.com;\r\n    dmarc=pass",
            ),
            ("Received", " from a by b;\r\n\tMon, 14 Dec 2026"),
            ("authentication-results", " mx.example.org; dmarc=none"),
            ("Subject", " Hello: there"),
        ]);
        assert_eq!(
            values(&section, "Authentication-Results"),
            [
                " mx2.example.com;\r\n    dmarc=pass",
                " mx.example.org; dmarc=none"
            ]
        );
        assert_eq!(values(&section, "subject"), [" Hello: there"]);
        assert_eq!(
            values(&section, "Received"),
            [" from a by b;\r\n\tMon, 14 Dec 2026"]
        );
        assert!(values(&section, "To").is_empty());
        assert!(values("", "Subject").is_empty());
        // As a message has it, its lines ended either way.
        let lf = "Subject: Hi\nAuthentication-Results: a;\n dmarc=pass\nTo: me\n";
        assert_eq!(values(lf, "authentication-results"), [" a;\n dmarc=pass"]);
        assert_eq!(values(lf, "To"), [" me"]);
    }
}
