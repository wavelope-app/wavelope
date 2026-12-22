//! The words a message written into another's text goes by, in the languages mail comes in here
//! and a few more: its headers' names, the lines over them, and the prefixes a forward's subject
//! has. One table of each, for the text part (`from_text`), the HTML (`from_html`) and the
//! forwards shown on sheets of their own (`forward`).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Field {
    From,
    Date,
    Subject,
    To,
    Cc,
    /// Reply-To: in the header, not shown.
    Other,
}

/// What a header's subject is called.
pub(super) const SUBJECT: &[&str] = &[
    "subject",
    "predmet",
    "předmět",
    "betreff",
    "objet",
    "asunto",
    "oggetto",
    "onderwerp",
    "ämne",
    "emne",
];

/// A header's field, `Name: value`, by its name, and its value.
pub(super) fn field(line: &str) -> Option<(Field, &str)> {
    let (name, value) = line.split_once(':')?;
    let name = name.trim().trim_matches('*').trim().to_lowercase();
    let value = value.trim().trim_start_matches('*').trim();
    let field = match name.as_str() {
        "from" | "od" | "von" | "de" | "van" | "från" | "fra" => Field::From,
        "date" | "sent" | "dátum" | "datum" | "odoslané" | "odoslane" | "odesláno" | "odeslano"
        | "gesendet" | "envoyé" | "enviado" | "verzonden" | "skickat" => Field::Date,
        "to" | "komu" | "pre" | "an" | "à" | "para" | "aan" | "till" | "til" => Field::To,
        "cc" | "kópia" | "kopie" | "kopia" | "copie" => Field::Cc,
        "reply-to" => Field::Other,
        name if SUBJECT.contains(&name) => Field::Subject,
        _ => return None,
    };
    Some((field, value))
}

/// What a forward's subject starts with, before a colon: `Fwd:`, `Fw:`, and Outlook's in other
/// languages (`PD:` in Slovak, `TR:` in French, `WG:` in German).
pub const FORWARD_PREFIXES: &[&str] = &["fwd", "fw", "pd", "tr", "wg"];

/// Whether a subject says its message is a forward.
pub(super) fn says_forward(subject: &str) -> bool {
    without_prefix(subject, FORWARD_PREFIXES).is_some()
}

/// A subject without the one of `prefixes` it starts with, in any case, and its colon.
pub fn without_prefix<'a>(subject: &'a str, prefixes: &[&str]) -> Option<&'a str> {
    let subject = subject.trim_start();
    prefixes.iter().find_map(|prefix| {
        // On the subject as it's written: in lowercase a letter may take more bytes (`İ`).
        let start = subject.get(..prefix.len())?;
        let rest = &subject[prefix.len()..];
        (start.eq_ignore_ascii_case(prefix))
            .then(|| rest.trim_start().strip_prefix(':'))
            .flatten()
    })
}

/// What a forward's first line says, by mail program and language, longest first (each is
/// taken out of the line as it's found).
const FORWARDED: &[&str] = &[
    "začiatok preposlanej správy",
    "začátek přeposílané zprávy",
    "begin forwarded message",
    "weitergeleitete nachricht",
    "forwarded message",
    "preposlaná správa",
    "preposlana sprava",
    "přeposlaná zpráva",
    "preposlaný e-mail",
];

/// Whether a line says what's under it was forwarded: Gmail's, Apple Mail's, Outlook's. A
/// forward is never a quote to hide.
pub(super) fn is_forward_marker(line: &str) -> bool {
    let line = line.to_lowercase();
    FORWARDED.iter().any(|words| line.contains(words))
}

/// The line a forward starts with, and nothing else: the words, and the dashes or colon around
/// them. ("Forwarded this email? Subscribe" isn't one, nor slovensko.sk's "Preposlaná správa z
/// elektronickej schránky", the heading of a notice.)
pub(super) fn is_marker(line: &str) -> bool {
    let mut line = line.to_lowercase();
    let mut found = false;
    for words in FORWARDED {
        if let Some(at) = line.find(words) {
            line.replace_range(at..at + words.len(), "");
            found = true;
        }
    }
    found
        && line
            .chars()
            .all(|c| c.is_whitespace() || matches!(c, '-' | '_' | '=' | ':' | '*'))
}

/// A rule over Outlook's header: a line of underscores, or `-----Original Message-----`.
pub(super) fn is_rule(line: &str) -> bool {
    let lower = line.to_lowercase();
    (line.chars().count() >= 8 && line.chars().all(|c| c == '_'))
        || lower.starts_with("-----")
            && [
                "original message",
                "pôvodná správa",
                "povodna sprava",
                "původní zpráva",
                "puvodni zprava",
            ]
            .iter()
            .any(|words| lower.contains(words))
}
