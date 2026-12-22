//! Mail from another service's export, an mbox file (HEY's: `--import FILE`, Phase 7.8): its
//! messages as they came, each read for what decides where it goes, and a plan of where each
//! goes and what its sender becomes here. No network and no database (unit tested): the sync
//! puts the plan on the account's server (`sync/import.rs`), and the mail comes in from there as
//! any does.
//!
//! An export says nothing of where mail was (HEY's has no boxes, no read state, no labels:
//! doc/hey-import.md), so it's worked out from the mail itself:
//! - Mine (from one of my addresses, and delivered to no one: HEY's copy of what I sent) goes to
//!   Sent, and whoever I wrote to is approved.
//! - A sender of newsletters (`is_news`) is in the news, their mail in News's archive.
//! - A sender whose first message came in the export's last `SCREENER_DAYS`, whom I never wrote
//!   to, is taken as still in HEY's Screener: a new sender, their mail in Sort through, unread.
//! - Anyone else was screened in: approved, their mail in the archive.
//! - All of it is read but a Screener's sender's.
//!
//! A sender Waterway knows already stays as they are, and their mail goes where it goes for them:
//! a new sender's to Sort through.
//! A message is the same as another by its Message-ID: one in the export twice (delivered to two
//! of my addresses) is imported once, mine if one is, and one the server has is left out. So an
//! export imported again, or a newer one over it, brings only what's new.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

use anyhow::{Result, ensure};
use chrono::{DateTime, Duration, NaiveDateTime, Utc};

use crate::address::{self, Address};
use crate::contacts::fold;
use crate::headers;
use crate::store::{Mailbox, Origin};

/// How many days before the export's newest message a sender's first one came, at most, for them
/// to be taken as still in HEY's Screener.
pub const SCREENER_DAYS: i64 = 30;

/// An mbox file read: its bytes, and each message in it.
pub struct Mbox {
    bytes: Vec<u8>,
    pub messages: Vec<Message>,
}

/// A message in an mbox, as far as where it goes is concerned.
#[derive(Clone, Debug)]
pub struct Message {
    /// Its bytes in the file: from the line after its `From ` line to the end of its last line.
    range: Range<usize>,
    /// When it came: its `From ` line's time (UTC, as mbox files write it), else its Date.
    pub received: Option<DateTime<Utc>>,
    /// Its Message-ID as written (`<a@b>`), unfolded: what tells it from another (`key`).
    pub message_id: Option<String>,
    /// Its sender, the address in lowercase.
    pub from: Option<Address>,
    /// Who it went to (To, Cc and Bcc), in lowercase.
    pub recipients: Vec<String>,
    /// Who it was delivered to (Delivered-To, X-Original-To): mine, in lowercase. None for mine
    /// sent.
    pub delivered_to: Vec<String>,
    /// It has a List-Unsubscribe field: mail sent in bulk.
    pub bulk: bool,
    /// Its subject, its encoded words decoded.
    pub subject: String,
}

impl Mbox {
    /// The messages in `bytes`, an mbox file: each after a line starting `From ` that starts the
    /// file or follows an empty line, up to the empty line before the next.
    pub fn read(bytes: Vec<u8>) -> Result<Self> {
        ensure!(
            bytes.starts_with(b"From "),
            "it isn't an mbox file: it doesn't start with a From line"
        );
        let starts = separators(&bytes);
        let mut messages = Vec::with_capacity(starts.len());
        for (number, &start) in starts.iter().enumerate() {
            let next = starts.get(number + 1).copied().unwrap_or(bytes.len());
            let line_end = (bytes[start..next].iter())
                .position(|&byte| byte == b'\n')
                .map_or(next, |at| start + at + 1);
            let mut end = next;
            // The empty line that ends it is the file's, not the message's.
            if end >= line_end + 2 && bytes[end - 1] == b'\n' && bytes[end - 2] == b'\n' {
                end -= 1;
            } else if end >= line_end + 3 && bytes[end - 3..end] == *b"\n\r\n" {
                end -= 2;
            }
            let separator = String::from_utf8_lossy(&bytes[start..line_end]);
            messages.push(Message::read(&bytes, line_end..end, &separator));
        }
        Ok(Self { bytes, messages })
    }

    /// `message` as a mail server takes it (RFC 5322): its lines ended with CRLF, and a line
    /// the mbox escaped (`>From `) as it was.
    pub fn rfc5322(&self, message: &Message) -> Vec<u8> {
        let bytes = &self.bytes[message.range.clone()];
        let mut out = Vec::with_capacity(bytes.len() + bytes.len() / 40);
        for line in bytes.split_inclusive(|&byte| byte == b'\n') {
            let line = match line.iter().position(|&byte| byte != b'>') {
                Some(at) if at > 0 && line[at..].starts_with(b"From ") => &line[1..],
                _ => line,
            };
            match line.strip_suffix(b"\n") {
                Some(text) => {
                    out.extend_from_slice(text.strip_suffix(b"\r").unwrap_or(text));
                    out.extend_from_slice(b"\r\n");
                }
                None => out.extend_from_slice(line),
            }
        }
        out
    }
}

/// Where each message's `From ` line starts in an mbox file.
fn separators(bytes: &[u8]) -> Vec<usize> {
    let mut starts = vec![0];
    let mut from = 0;
    while let Some(found) = find(&bytes[from..], b"\nFrom ") {
        let start = from + found + 1;
        // The line before it is empty: a LF alone, or a CRLF.
        if start >= 2
            && (bytes[start - 2] == b'\n'
                || (start >= 3 && bytes[start - 3..start - 1] == *b"\n\r"))
        {
            starts.push(start);
        }
        from = start;
    }
    starts
}

impl Message {
    fn read(bytes: &[u8], range: Range<usize>, separator: &str) -> Self {
        let text = &bytes[range.clone()];
        // The first empty line, however the lines end: a text in LF may quote one in CRLF.
        let crlf = find(text, b"\r\n\r\n").map(|at| at + 2);
        let lf = find(text, b"\n\n").map(|at| at + 1);
        let end = crlf.into_iter().chain(lf).min().unwrap_or(text.len());
        let section = String::from_utf8_lossy(&text[..end]);
        let fields: Vec<(&str, String)> = headers::fields(&section)
            .map(|(name, value)| (name.trim(), unfold(value)))
            .collect();
        let first = |name: &str| {
            (fields.iter())
                .find(|(field, _)| field.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
        };
        let all = |names: &[&str]| -> Vec<String> {
            (fields.iter())
                .filter(|(field, _)| names.iter().any(|name| field.eq_ignore_ascii_case(name)))
                .flat_map(|(_, value)| address::parse_list(value))
                .map(|address| address.email.trim().to_lowercase())
                .filter(|email| address::is_valid(email))
                .collect()
        };
        // The topmost of each: my server's own, the last to add one. One below came with the
        // message, from the servers before it or from whoever sent it, and isn't mine.
        let delivered_to = ["Delivered-To", "X-Original-To"]
            .into_iter()
            .filter_map(first)
            .flat_map(address::parse_list)
            .map(|address| address.email.trim().to_lowercase())
            .filter(|email| address::is_valid(email))
            .collect();
        let from = first("From")
            .and_then(|from| address::parse_list(from).into_iter().next())
            .map(|from| Address::new(decode_words(&from.name), from.email.trim().to_lowercase()))
            .filter(|from| address::is_valid(&from.email));
        let received = separator_time(separator).or_else(|| first("Date").and_then(date));
        Self {
            range,
            received,
            message_id: first("Message-ID")
                .map(str::to_string)
                .filter(|id| !id.is_empty()),
            from,
            recipients: all(&["To", "Cc", "Bcc"]),
            delivered_to,
            bulk: first("List-Unsubscribe").is_some(),
            subject: decode_words(first("Subject").unwrap_or_default()),
        }
    }

    /// What tells it from another message: its Message-ID, unfolded (none without one).
    pub fn key(&self) -> Option<&str> {
        self.message_id.as_deref()
    }
}

/// A Message-ID field's raw value as a server gives it (`header:Message-ID`) and as
/// `Message::key` has it: unfolded, without the white space around it.
pub fn key(message_id: &str) -> String {
    unfold(message_id)
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// A field's value on one line, without the white space around it.
fn unfold(value: &str) -> String {
    value.replace(['\r', '\n'], "").trim().to_string()
}

/// The time on an mbox's `From ` line: its last five words, as C's `asctime` writes it
/// (`Fri Feb 28 12:46:30 2025`), in UTC.
fn separator_time(line: &str) -> Option<DateTime<Utc>> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let tail = words.get(words.len().checked_sub(5)?..)?.join(" ");
    NaiveDateTime::parse_from_str(&tail, "%a %b %d %H:%M:%S %Y")
        .ok()
        .map(|time| time.and_utc())
}

/// A Date field's time (RFC 5322), a comment after it aside.
fn date(value: &str) -> Option<DateTime<Utc>> {
    let value = value.split('(').next().unwrap_or(value).trim();
    DateTime::parse_from_rfc2822(value)
        .ok()
        .map(|time| time.with_timezone(&Utc))
}

/// `text` with its encoded words (RFC 2047: `=?UTF-8?B?…?=`, `=?ISO-8859-2?Q?…?=`) decoded, white
/// space between two of them dropped. UTF-8's and US-ASCII's are read as they are; another
/// charset's bytes as Latin-1, enough for what's read of a subject here (folded to ASCII, the
/// letters without their marks). A sender's name is the server's (`sync/import.rs`).
pub fn decode_words(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    // The bytes of encoded words in a row, in one charset: a character may be split between two.
    let mut run: Option<(String, Vec<u8>)> = None;
    let flush = |run: &mut Option<(String, Vec<u8>)>, out: &mut String| {
        if let Some((charset, bytes)) = run.take() {
            if charset == "utf-8" || charset == "us-ascii" {
                out.push_str(&String::from_utf8_lossy(&bytes));
            } else {
                out.extend(bytes.iter().map(|&byte| byte as char));
            }
        }
    };
    // Past the last `?=`, no word ends: nothing there is one.
    let last = text.rfind("?=").unwrap_or(0);
    let ends = |rest: &str, at: usize| text.len() - rest.len() + at < last;
    while let Some(at) = rest.find("=?").filter(|&at| ends(rest, at)) {
        let Some((charset, encoding, payload, length)) = encoded_word(&rest[at..]) else {
            flush(&mut run, &mut out);
            out.push_str(&rest[..at + 2]);
            rest = &rest[at + 2..];
            continue;
        };
        let between = &rest[..at];
        if !(run.is_some() && between.trim().is_empty()) {
            flush(&mut run, &mut out);
            out.push_str(between);
        }
        let bytes = match encoding {
            'b' => {
                data_url::forgiving_base64::decode_to_vec(payload.as_bytes()).unwrap_or_default()
            }
            _ => quoted(payload),
        };
        match &mut run {
            Some((same, run_bytes)) if *same == charset => run_bytes.extend(bytes),
            _ => {
                flush(&mut run, &mut out);
                run = Some((charset, bytes));
            }
        }
        rest = &rest[at + length..];
    }
    flush(&mut run, &mut out);
    out.push_str(rest);
    out
}

/// The encoded word `text` starts with: its charset (lowercase, a language after `*` aside),
/// `b` or `q`, what it encodes, and how long it is.
fn encoded_word(text: &str) -> Option<(String, char, &str, usize)> {
    let inner = text.strip_prefix("=?")?;
    let (charset, inner) = inner.split_once('?')?;
    let (encoding, inner) = inner.split_once('?')?;
    let encoding = match encoding {
        "b" | "B" => 'b',
        "q" | "Q" => 'q',
        _ => return None,
    };
    // Without white space in it: it's looked for no further than that.
    let word = inner.split(char::is_whitespace).next()?;
    let end = word.find("?=")?;
    let payload = &word[..end];
    if charset.is_empty() {
        return None;
    }
    let length = text.len() - inner.len() + end + 2;
    let charset = charset.split('*').next().unwrap_or(charset);
    Some((charset.to_ascii_lowercase(), encoding, payload, length))
}

/// A Q-encoded word's bytes: `_` a space, `=XX` a byte.
fn quoted(payload: &str) -> Vec<u8> {
    let bytes = payload.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = (bytes.get(at + 1..at + 3))
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .filter(|hex| hex.chars().all(|digit| digit.is_ascii_hexdigit()))
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match (bytes[at], hex) {
            (b'_', _) => out.push(b' '),
            (b'=', Some(byte)) => {
                out.push(byte);
                at += 3;
                continue;
            }
            (byte, _) => out.push(byte),
        }
        at += 1;
    }
    out
}

// MARK: Where it goes

/// What a sender Waterway knows already is: their contact's flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Known {
    pub approved: bool,
    pub news: bool,
    pub blocked: bool,
    pub spam: bool,
}

/// What a sender becomes here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// Screened in: approved.
    Approved,
    /// In the news: approved, their mail in News.
    News,
    /// Still in HEY's Screener, as far as can be told: a new sender.
    New,
}

/// A sender of the export's: what they become, if they're new here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sender {
    pub kind: Kind,
    /// Whether Waterway knows them already: they stay as they are.
    pub known: bool,
    /// When their first message came.
    pub first: Option<DateTime<Utc>>,
    /// Their messages, by their place in the export, oldest first.
    pub messages: Vec<usize>,
}

/// A message to import, and where it goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    /// Its place in the export (`Mbox::messages`).
    pub message: usize,
    pub mailbox: Mailbox,
    pub seen: bool,
    /// Where a thread in Blocked or Spam goes back to (`Origin`): the archive.
    pub keywords: Vec<String>,
}

/// Where each of an export's messages goes, and what its senders become.
#[derive(Debug, Default)]
pub struct Plan {
    /// The messages to import, in the export's order.
    pub placed: Vec<Placed>,
    /// Those the server has already.
    pub on_server: usize,
    /// Those that are another's again: the same Message-ID.
    pub again: usize,
    /// Everyone who sent one, by their address, but me.
    pub senders: BTreeMap<String, Sender>,
}

impl Plan {
    /// How many go to `mailbox`.
    #[cfg(test)]
    pub fn count(&self, mailbox: Mailbox) -> usize {
        (self.placed.iter())
            .filter(|placed| placed.mailbox == mailbox)
            .count()
    }

    /// The senders new here who become `kind`.
    pub fn new_senders(&self, kind: Kind) -> Vec<&str> {
        (self.senders.iter())
            .filter(|(_, sender)| !sender.known && sender.kind == kind)
            .map(|(address, _)| address.as_str())
            .collect()
    }
}

/// Where each of `mbox`'s messages goes, and what its senders become: `mine`, my addresses
/// (lowercase; those it was delivered to are mine too), `known`, the senders Waterway knows
/// already, and `on_server`, the Message-IDs the server has (`key`).
pub fn plan(
    mbox: &Mbox,
    mine: &HashSet<String>,
    known: &HashMap<String, Known>,
    on_server: &HashSet<String>,
) -> Plan {
    let messages = &mbox.messages;
    let mut my_addresses = mine.clone();
    my_addresses.extend(
        messages
            .iter()
            .flat_map(|message| message.delivered_to.clone()),
    );
    let is_mine = |message: &Message| {
        message.delivered_to.is_empty()
            && (message.from.as_ref()).is_some_and(|from| my_addresses.contains(&from.email))
    };
    let wrote_to: HashSet<&str> = (messages.iter())
        .filter(|message| is_mine(message))
        .flat_map(|message| message.recipients.iter().map(String::as_str))
        .collect();
    let newest = messages.iter().filter_map(|message| message.received).max();

    // Each sender's messages, oldest first.
    let mut theirs: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, message) in messages.iter().enumerate() {
        if let Some(from) = &message.from
            && !my_addresses.contains(&from.email)
        {
            theirs.entry(from.email.clone()).or_default().push(index);
        }
    }
    let mut plan = Plan::default();
    for (address, mut indices) in theirs {
        indices.sort_by_key(|&index| messages[index].received);
        let first = indices.first().and_then(|&index| messages[index].received);
        let of_theirs: Vec<&Message> = indices.iter().map(|&index| &messages[index]).collect();
        let kind = if wrote_to.contains(address.as_str()) {
            Kind::Approved
        } else if is_news(&address, &of_theirs) {
            Kind::News
        } else if first
            .zip(newest)
            .is_some_and(|(first, newest)| first >= newest - Duration::days(SCREENER_DAYS))
        {
            Kind::New
        } else {
            Kind::Approved
        };
        plan.senders.insert(
            address.clone(),
            Sender {
                kind,
                known: known.contains_key(&address),
                first,
                messages: indices,
            },
        );
    }

    // One of each Message-ID: mine if one is, else the first.
    let mut chosen: HashMap<&str, usize> = HashMap::new();
    for (index, message) in messages.iter().enumerate() {
        let Some(key) = message.key() else { continue };
        match chosen.get(key) {
            Some(&other) if is_mine(&messages[other]) || !is_mine(message) => {}
            _ => {
                chosen.insert(key, index);
            }
        }
    }
    for (index, message) in messages.iter().enumerate() {
        if let Some(key) = message.key() {
            if chosen.get(key) != Some(&index) {
                plan.again += 1;
                continue;
            }
            if on_server.contains(key) {
                plan.on_server += 1;
                continue;
            }
        }
        let (mailbox, seen) = if is_mine(message) {
            (Mailbox::Sent, true)
        } else {
            let sender = (message.from.as_ref())
                .and_then(|from| Some((known.get(&from.email), plan.senders.get(&from.email)?)));
            match sender {
                Some((Some(known), _)) if known.blocked => (Mailbox::Blocked, true),
                Some((Some(known), _)) if known.spam && !known.approved => (Mailbox::Junk, true),
                Some((Some(known), _)) if known.news => (Mailbox::NewsArchive, true),
                Some((Some(known), _)) if known.approved => (Mailbox::Archive, true),
                // A new sender here, theirs in Sort through, as their mail comes; unread only if
                // HEY's Screener would have it still.
                Some((Some(_), sender)) => (Mailbox::Inbox, sender.kind != Kind::New),
                Some((None, sender)) if sender.kind == Kind::New => (Mailbox::Inbox, false),
                Some((None, sender)) if sender.kind == Kind::News => (Mailbox::NewsArchive, true),
                _ => (Mailbox::Archive, true),
            }
        };
        let keywords = match mailbox {
            Mailbox::Blocked => vec![Origin::Blocked.keyword(Mailbox::Archive)],
            Mailbox::Junk => vec![Origin::Spam.keyword(Mailbox::Archive)],
            _ => Vec::new(),
        };
        plan.placed.push(Placed {
            message: index,
            mailbox,
            seen,
            keywords,
        });
    }
    plan
}

// MARK: Newsletters

/// Whether `address` sends newsletters, by `messages`, theirs: at least half of them sent in
/// bulk (List-Unsubscribe), and fewer than half notices (`is_notice`: receipts, orders,
/// bookings, sign-ins, a service's notifications). One whose address or mail names a newsletter
/// (`names_a_newsletter`) is, unless all of it is notices. (Auto-Submitted isn't a notice's
/// mark: some newsletters have it on every issue.)
pub fn is_news(address: &str, messages: &[&Message]) -> bool {
    let count = messages.len();
    let bulk = messages.iter().filter(|message| message.bulk).count();
    if count == 0 || bulk * 2 < count {
        return false;
    }
    let notices = (messages.iter())
        .filter(|message| is_notice(address, message))
        .count();
    if names_a_newsletter(address, messages) {
        notices < count
    } else {
        notices * 2 < count
    }
}

/// Words, a word's start, in an address that sends notices: `notifications@`, `billing@`,
/// `receipts+…@`, `@notify.example.com`, a network's messages passed on (`messages-noreply@`).
const NOTICE_SENDERS: &[&str] = &[
    "notif",
    "alert",
    "billing",
    "invoice",
    "receipt",
    "order",
    "objednav",
    "booking",
    "reservation",
    "rezervac",
    "account",
    "security",
    "support",
    "helpdesk",
    "expiry",
    "verify",
    "faktur",
    "platby",
    "messag",
];

/// Words, a word's start, in a notice's subject (folded: lowercase, no marks), English, Slovak
/// and Czech: receipts, orders, payments, bookings, registrations, sign-ins, deliveries.
const NOTICE_SUBJECTS: &[&str] = &[
    "order",
    "invoice",
    "receipt",
    "payment",
    "paid",
    "purchase",
    "booking",
    "reservation",
    "confirm",
    "registration",
    "password",
    "sign in",
    "signed in",
    "sign-in",
    "login",
    "log in",
    "verif",
    "security",
    "your account",
    "expir",
    "renew",
    "ticket",
    "shipped",
    "shipping",
    "deliver",
    "refund",
    "licen",
    "warranty",
    "statement",
    "invited you",
    "invitation",
    "reminder",
    "welcome to",
    "objednav",
    "objednan",
    "faktur",
    "platb",
    "uhrad",
    "potvrd",
    "rezervac",
    "registrac",
    "hesl",
    "prihlas",
    "ucet",
    "uctu",
    "zasielk",
    "zasilk",
    "balik",
    "doruc",
    "odoslan",
    "expedov",
    "vstupenk",
    "listok",
    "permanentk",
    "pripomien",
    "pripomenut",
    "upozornen",
    "overen",
    "aktiv",
    "vypis",
    "notice",
    "notif",
    "policy",
    "policies",
    "terms of",
    "subprocessor",
];

/// The first word of a notice's subject, as often as not (folded; `Re:` and `Fwd:` aside): it's
/// about you, your account or your order, `You've been…`, `Váš účet…`.
const NOTICE_OPENINGS: &[&str] = &[
    "you", "your", "vas", "vasa", "vase", "vasu", "vasej", "vasho", "vasom",
];

/// Whether `message`, from `address`, is a notice rather than something to read: from an
/// address that sends notices, about an order, a payment or your account, or with a number of
/// six digits or more (an order's, an invoice's).
fn is_notice(address: &str, message: &Message) -> bool {
    let address = address_words(address);
    if has_word(&address, NOTICE_SENDERS) || passes_on_replies(&address) {
        return true;
    }
    let subject = fold(&message.subject);
    let words = words(&subject);
    let opening = (words.iter())
        .find(|word| !matches!(word.as_str(), "re" | "fw" | "fwd"))
        .map(String::as_str);
    has_word(&words, NOTICE_SUBJECTS)
        || opening.is_some_and(|opening| NOTICE_OPENINGS.contains(&opening))
        || subject
            .split(|letter: char| !letter.is_ascii_digit())
            .any(|digits| digits.len() >= 6)
}

/// Words in an address that name a newsletter, and the domains that send nothing else.
const NEWSLETTER_SENDERS: &[&str] = &[
    "newsletter",
    "news",
    "novinky",
    "digest",
    "weekly",
    "marketing",
];
const NEWSLETTER_DOMAINS: &[&str] = &[
    "substack.com",
    "world.hey.com",
    "ghost.io",
    "beehiiv.com",
    "buttondown.email",
    "convertkit.com",
    "kit.com",
    "mailerlite.com",
];

/// Whether `address` or one of `messages`' subjects names a newsletter.
fn names_a_newsletter(address: &str, messages: &[&Message]) -> bool {
    let domain = address::domain(address);
    NEWSLETTER_DOMAINS
        .iter()
        .any(|known| domain == *known || domain.ends_with(&format!(".{known}")))
        || address_words(address)
            .iter()
            .any(|word| NEWSLETTER_SENDERS.contains(&word.as_str()))
        || (messages.iter())
            .any(|message| has_word(&words(&fold(&message.subject)), NEWSLETTER_SUBJECTS))
}

/// Words, a word's start, in a newsletter's subject: `Hosting Weekly (11 September 2026)`.
const NEWSLETTER_SUBJECTS: &[&str] = &["newsletter", "weekly", "digest"];

/// Whether an address's `words` pass on a network's messages, to be replied to (`hit-reply@`,
/// `inmail-hit-reply@`): not `no-reply@`, nor `do-not-reply@`.
fn passes_on_replies(words: &[String]) -> bool {
    (words.iter().enumerate()).any(|(at, word)| {
        word == "reply" && (at == 0 || !matches!(words[at - 1].as_str(), "no" | "not"))
    })
}

/// The words of an address: its local part's and its domain's, at `@`, `.`, `+`, `-` and `_`.
fn address_words(address: &str) -> Vec<String> {
    fold(address)
        .split(['@', '.', '+', '-', '_'])
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

/// The words of folded text, its letters and digits.
fn words(text: &str) -> Vec<String> {
    text.split(|letter: char| !letter.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

/// Whether one of `words` starts with one of `starts` (a start of two words, `sign in`, the two
/// in a row).
fn has_word(words: &[String], starts: &[&str]) -> bool {
    let joined = format!(" {} ", words.join(" "));
    starts
        .iter()
        .any(|start| joined.contains(&format!(" {start}")))
}

#[cfg(test)]
mod tests;
