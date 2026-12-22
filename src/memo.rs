//! Who a message went to, at the top of its sheet, as a memo's header: To, Cc and, on mine, Bcc,
//! in rows as compose has them, a hairline under them fading into the sheet at its ends
//! (`references/recipients.html`, Memo). Me
//! first, as "you", in bold; the others by name (their contact's, as their mail goes by), the
//! mouse resting on one showing their card and a click their page (`margin::to_contact`), as
//! beside a sheet ("you", my card and my page); with no contact, the address in a tooltip; with
//! no name, the address itself.
//! A blocked contact has Blocked's icon before their name (a reply leaves them out).
//!
//! A Reply-To that isn't the sender is a row of its own over them, "Reply to", its addresses, as
//! plain as the others: its tooltip says where the message came from, and at another domain than
//! the sender's (the lookalike's invoice that wants its money elsewhere), to check it's theirs.
//!
//! The labels' column is as wide as "Bcc", the widest of To, Cc and Bcc, in every memo, so the
//! names line up from message to message down a thread; a Reply-To's row widens it to "Reply
//! to".
//!
//! Every message has one, a message to me alone too ("To you"), and mine to one person: in a
//! thread of several, that it went to them alone is worth seeing, and where it went (a Reply-To
//! answered) as much. One of theirs naming nobody, To and Cc empty, I had in Bcc: it says so,
//! "Bcc you". Only mine naming nobody, unsent, has none.

use gpui::{
    AnyElement, Bounds, FontWeight, Pixels, SharedString, canvas, div, linear_color_stop,
    linear_gradient, prelude::*, px,
};

use crate::address::{self, Address};
use crate::hover_card::Of;
use crate::layout::log_position;
use crate::margin;
use crate::rich::Forward;
use crate::store::{ContactId, Email, EmailId, Store};
use crate::theme::{Theme, ui_px};
use crate::ui::{self, icon};

/// From the labels' column to the names.
const LABEL_GAP: f32 = 16.;
/// A row's text and its line (in the interface's scale), and the room between rows.
const SIZE: f32 = 16.;
pub const LINE_HEIGHT: f32 = 23.;
const ROW_GAP: f32 = 5.;
/// Blocked's icon before a blocked contact's name, across.
const BAN: f32 = 14.;
/// How far up into the sheet's padding it starts, and the room under it, before and after its
/// hairline.
pub const PULL_UP: f32 = 10.;
const ABOVE_LINE: f32 = 17.;
const BELOW_LINE: f32 = 24.;
/// How far into each half of the hairline it fades in from its end: a fifth of it, each side.
const LINE_FADE: f32 = 0.4;

/// Someone a message went to.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    /// Their contact's name, or the one the header gave; empty, they go by their address.
    pub name: String,
    pub address: String,
    pub contact: Option<ContactId>,
    /// It's me.
    pub me: bool,
    /// Their contact is blocked.
    pub blocked: bool,
}

/// What the store knows of an address: its contact, their name, whether they're blocked, and
/// whether it's one of mine (`Contact::me`).
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub contact: ContactId,
    pub name: String,
    pub blocked: bool,
    pub me: bool,
}

/// Where replies go, when it isn't the sender.
#[derive(Clone, Debug, PartialEq)]
pub struct ReplyTo {
    /// The Reply-To's addresses that aren't the sender's.
    pub addresses: Vec<Address>,
    /// The address the message came from.
    pub sender: String,
    /// One of them is at another domain than the sender's: its tooltip says to check it.
    pub elsewhere: bool,
}

/// The people of an address list (`To:`'s, say): me first, once, then as they were written.
/// `me` is my address; `contact` gives what's known of an address.
fn people(list: &str, me: Option<&str>, contact: &impl Fn(&str) -> Option<Known>) -> Vec<Person> {
    let (mut mine, mut others): (Vec<Person>, Vec<Person>) = address::parse_list(list)
        .into_iter()
        .map(|address| person(address, me, contact))
        .partition(|person| person.me);
    mine.truncate(1);
    mine.append(&mut others);
    mine
}

/// Someone, by their address: their contact's name, or the one written with it.
fn person(address: Address, me: Option<&str>, contact: &impl Fn(&str) -> Option<Known>) -> Person {
    let found = contact(&address.email);
    let name = found
        .as_ref()
        .map(|known| known.name.trim())
        .filter(|name| !name.is_empty())
        .unwrap_or(address.name.trim())
        .to_string();
    let is_me = me.is_some_and(|me| me.eq_ignore_ascii_case(&address.email));
    let me = is_me || found.as_ref().is_some_and(|known| known.me);
    Person {
        name,
        me,
        blocked: !me && found.as_ref().is_some_and(|known| known.blocked),
        contact: found.map(|known| known.contact),
        address: address.email,
    }
}

/// What a message says about who it went to.
#[derive(Clone, Debug, PartialEq)]
pub struct Memo {
    pub reply_to: Option<ReplyTo>,
    pub to: Vec<Person>,
    pub cc: Vec<Person>,
    /// Mine: who else had it, unseen by the others. Theirs naming nobody: me, who had it so.
    pub bcc: Vec<Person>,
}

/// The domain of `address`, as it's compared: what's after its last `@`, in lower case.
fn domain(address: &str) -> String {
    address
        .rsplit_once('@')
        .map_or(address, |(_, domain)| domain)
        .to_lowercase()
}

/// `email`'s Reply-To, if it isn't (all) its sender.
pub fn reply_to_of(email: &Email) -> Option<ReplyTo> {
    let sender = &email.from.email;
    let addresses: Vec<Address> = address::parse_list(&email.reply_to)
        .into_iter()
        .filter(|address| !address.email.eq_ignore_ascii_case(sender))
        .collect();
    if addresses.is_empty() {
        return None;
    }
    let elsewhere = addresses
        .iter()
        .any(|address| domain(&address.email) != domain(sender));
    Some(ReplyTo {
        addresses,
        sender: sender.clone(),
        elsewhere,
    })
}

impl Memo {
    /// What `email` says about who it went to, or `None` for mine naming nobody (unsent). `me` is
    /// my address; `contact` gives what's known of an address: its contact, and their name.
    pub fn of(
        email: &Email,
        me: Option<&str>,
        contact: impl Fn(&str) -> Option<Known>,
    ) -> Option<Memo> {
        let people = |list: &str| people(list, me, &contact);
        let mine = email.is_outgoing();
        let to = people(&email.to);
        let cc = people(&email.cc);
        let bcc = match (mine, me) {
            (true, _) => people(&email.bcc),
            // Theirs naming nobody: I had it in Bcc.
            (false, Some(me)) if to.is_empty() && cc.is_empty() => vec![Person {
                name: String::new(),
                address: me.to_string(),
                contact: contact(me).map(|known| known.contact),
                me: true,
                blocked: false,
            }],
            (false, _) => Vec::new(),
        };
        let reply_to = reply_to_of(email);
        if reply_to.is_none() && to.is_empty() && cc.is_empty() && bcc.is_empty() {
            return None;
        }
        Some(Memo {
            reply_to,
            to,
            cc,
            bcc,
        })
    }

    /// Reads it for `email` from `store`: my address, and the contacts of the addresses in it.
    pub fn read(email: &Email, store: &Store) -> Option<Memo> {
        let me = store.identity().ok().map(|me| me.email);
        Memo::of(email, me.as_deref(), |address| known(address, store))
    }

    /// What it says, for the log: `reply to A (elsewhere); to you, Jana Nováková; cc
    /// peter@horvath.sk, Kevin (blocked)`.
    pub fn describe(&self) -> String {
        let names = describe_people;
        let mut parts = Vec::new();
        if let Some(reply_to) = &self.reply_to {
            let addresses: Vec<&str> = reply_to
                .addresses
                .iter()
                .map(|a| a.email.as_str())
                .collect();
            let place = if reply_to.elsewhere {
                "elsewhere"
            } else {
                "same domain"
            };
            parts.push(format!("reply to {} ({place})", addresses.join(", ")));
        }
        for (label, people) in [("to", &self.to), ("cc", &self.cc), ("bcc", &self.bcc)] {
            if !people.is_empty() {
                parts.push(format!("{label} {}", names(people)));
            }
        }
        parts.join("; ")
    }
}

/// The header of a message forwarded in another, as a memo at the top of its part of the sheet
/// (`email_view.rs`): who wrote it and when, who it went to, and its subject if it isn't the
/// thread's.
#[derive(Clone, Debug, PartialEq)]
pub struct ForwardMemo {
    /// Who wrote it; none, its header gave no address.
    pub from: Option<Person>,
    /// When, in full (`format::full_date`), or as its header has it, in a form we don't read.
    pub sent: String,
    pub to: Vec<Person>,
    pub cc: Vec<Person>,
    /// Its subject, where it isn't the thread's (without its `Re:` and `Fwd:`).
    pub subject: Option<String>,
}

impl ForwardMemo {
    /// The memo of `forward`, in a thread about `subject`. `me` is my address; `contact` gives
    /// what's known of an address.
    pub fn of(
        forward: &Forward,
        subject: &str,
        me: Option<&str>,
        contact: impl Fn(&str) -> Option<Known>,
    ) -> ForwardMemo {
        let from = address::parse_list(&forward.from)
            .into_iter()
            .next()
            .map(|address| person(address, me, &contact));
        let sent = match forward.sent() {
            Some(sent) => crate::format::full_date(sent),
            None => forward.date.clone(),
        };
        let bare = |subject: &str| crate::format::bare_subject(subject).to_lowercase();
        let own = forward.subject.trim();
        ForwardMemo {
            from,
            sent,
            to: people(&forward.to, me, &contact),
            cc: people(&forward.cc, me, &contact),
            subject: (!own.is_empty() && bare(own) != bare(subject)).then(|| own.to_string()),
        }
    }

    /// Reads it for `forward` from `store`, as `Memo::read` does.
    pub fn read(forward: &Forward, subject: &str, store: &Store) -> ForwardMemo {
        let me = store.identity().ok().map(|me| me.email);
        ForwardMemo::of(forward, subject, me.as_deref(), |address| {
            known(address, store)
        })
    }

    /// What it says, for the log: `from Tom Baker; sent Monday, 7 December 2026 at 16:12; to
    /// Maria Chen`.
    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if let Some(from) = &self.from {
            parts.push(format!(
                "from {}",
                describe_people(std::slice::from_ref(from))
            ));
        }
        if !self.sent.is_empty() {
            parts.push(format!("sent {}", self.sent));
        }
        for (label, people) in [("to", &self.to), ("cc", &self.cc)] {
            if !people.is_empty() {
                parts.push(format!("{label} {}", describe_people(people)));
            }
        }
        if let Some(subject) = &self.subject {
            parts.push(format!("subject {subject}"));
        }
        parts.join("; ")
    }
}

/// What the store knows of `address`, for a memo.
fn known(address: &str, store: &Store) -> Option<Known> {
    let sender = store.sender(address).ok()??;
    Some(Known {
        contact: sender.contact_id,
        name: sender.name,
        blocked: sender.blocked,
        me: sender.me,
    })
}

/// People, for the log: "you" for me, a name or an address, "(blocked)" after a blocked one.
fn describe_people(people: &[Person]) -> String {
    people
        .iter()
        .map(|person| {
            let name = match person {
                Person { me: true, .. } => "you".to_string(),
                Person { name, address, .. } if name.is_empty() => address.clone(),
                Person { name, .. } => name.clone(),
            };
            match person.blocked {
                true => format!("{name} (blocked)"),
                false => name,
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// A row's label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Label {
    ReplyTo,
    From,
    Sent,
    To,
    Cc,
    Bcc,
    Subject,
}

impl Label {
    fn text(self) -> &'static str {
        match self {
            Label::ReplyTo => "Reply to",
            Label::From => "From",
            Label::Sent => "Sent",
            Label::To => "To",
            Label::Cc => "Cc",
            Label::Bcc => "Bcc",
            Label::Subject => "Subject",
        }
    }

    fn render(self, theme: &Theme) -> gpui::Div {
        div()
            .text_size(ui_px(14.))
            .text_color(theme.secondary_text)
            .child(self.text())
    }
}

/// A row: its label in the labels' column, and what it says beside it. The column holds the
/// other labels (`labels`) with no height, so it's as wide as the widest of them in every row,
/// and the names line up.
fn row(
    label: Label,
    shown: AnyElement,
    labels: &[Label],
    value: impl IntoElement,
    of: &str,
    theme: &Theme,
) -> AnyElement {
    let ghosts = (labels.iter())
        .filter(|other| **other != label)
        .map(|other| other.render(theme).h(px(0.)).overflow_hidden());
    // Where the label and the names start, for the tests to compare.
    let start = |what: String| {
        canvas(
            move |bounds: Bounds<Pixels>, _, _| log_position(what.clone(), bounds.origin),
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    };
    let name = label.text();
    div()
        .flex()
        .items_start()
        .gap(px(LABEL_GAP))
        .child(
            div()
                .relative()
                .flex_none()
                .flex()
                .flex_col()
                .child(shown)
                .children(ghosts)
                .child(start(format!("memo's {name} label of {of}"))),
        )
        .child(
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .child(value)
                .child(start(format!("memo's {name} names of {of}"))),
        )
        .into_any_element()
}

/// `people`, by name, "you" first, a comma between each: "you, Maria Chen, Peter Horváth". Each
/// name is its own piece of the line, so a long list wraps between them.
/// `of` says where, for the log (`in forward 1`, or nothing: the message's own memo).
fn names(people: &[Person], email: EmailId, of: &str, theme: &Theme) -> AnyElement {
    let count = people.len();
    let mut pieces: Vec<AnyElement> = Vec::new();
    for (index, person) in people.iter().enumerate() {
        let comma = index + 1 < count;
        let name = if person.me {
            div()
                .font_weight(FontWeight::BOLD)
                .child(SharedString::new_static("you"))
        } else if person.name.is_empty() {
            div().child(person.address.clone())
        } else {
            div().child(person.name.clone())
        };
        // Blocked, Blocked's icon before it, as their card has it; the comma after it on its
        // line, in the text's own weight.
        let name = div()
            .flex()
            .items_center()
            .when(person.blocked, |name| {
                let ban = icon("icons/ban.svg", BAN, theme.secondary_text);
                name.child(div().mr(px(4.)).child(ban))
            })
            .child(name)
            .when(comma, |name| name.child(div().child(",")));
        let what = format!("recipient {}{of}", person.address);
        let piece = match (person.me, person.contact) {
            // Their card on a hover, their page on a click; "you", mine and my page.
            (_, Some(contact)) => {
                let hover = theme.accent;
                let of = Of::new(contact, person.address.clone());
                margin::to_contact(
                    name.hover(move |style| style.text_color(hover)),
                    Some(margin::Link { of, email }),
                    &what,
                )
            }
            // With a name, no contact: the address, under the mouse.
            (false, None) if !person.name.is_empty() => name
                .id(SharedString::from(what))
                .tooltip(ui::tooltip_text(person.address.clone()))
                .into_any_element(),
            _ => name.into_any_element(),
        };
        pieces.push(piece);
    }
    div()
        .flex()
        .flex_wrap()
        .gap_x(px(5.))
        .children(pieces)
        .into_any_element()
}

/// The memo of message `email`, at the top of its sheet, before its text.
pub fn render(memo: &Memo, email: EmailId, theme: &Theme) -> AnyElement {
    frame(rows(memo, email, theme), true, theme)
}

/// The memo of a message with nothing written in it but what it forwards: its rows alone, no
/// line under them (the forward's box is).
pub fn render_alone(memo: &Memo, email: EmailId, theme: &Theme) -> AnyElement {
    frame(rows(memo, email, theme), false, theme)
}

/// A message's memo's rows: Reply to (one that isn't the sender), To, Cc, Bcc.
fn rows(memo: &Memo, email: EmailId, theme: &Theme) -> Vec<AnyElement> {
    let of = format!("email {email}");
    // To, Cc and Bcc always, shown or not: a thread's memos the same width. "Reply to" only
    // with a Reply-To.
    let labels: Vec<Label> = (memo.reply_to.as_ref().map(|_| Label::ReplyTo).into_iter())
        .chain([Label::To, Label::Cc, Label::Bcc])
        .collect();
    let mut rows: Vec<AnyElement> = Vec::new();
    if let Some(reply_to) = &memo.reply_to {
        // The addresses themselves: what to check.
        let addresses: Vec<&str> = reply_to
            .addresses
            .iter()
            .map(|a| a.email.as_str())
            .collect();
        let addresses = addresses.join(", ");
        let tip = if reply_to.elsewhere {
            format!(
                "Replies go to {addresses}, not to {}, which the message came from.\nCheck \
                 it's theirs before you answer.",
                reply_to.sender
            )
        } else {
            format!(
                "Replies go to {addresses}: another address at {}, where the message came from.",
                domain(&reply_to.sender)
            )
        };
        rows.push(row(
            Label::ReplyTo,
            Label::ReplyTo.render(theme).into_any_element(),
            &labels,
            div()
                .id(("reply to", email.0 as u64))
                .tooltip(ui::tooltip_text(tip))
                .child(div().text_color(theme.text).child(addresses)),
            &of,
            theme,
        ));
    }
    for (label, people) in [(Label::To, &memo.to), (Label::Cc, &memo.cc)] {
        if !people.is_empty() {
            rows.push(row(
                label,
                label.render(theme).into_any_element(),
                &labels,
                names(people, email, "", theme),
                &of,
                theme,
            ));
        }
    }
    if !memo.bcc.is_empty() {
        let bcc = Label::Bcc
            .render(theme)
            .id(("bcc", email.0 as u64))
            .tooltip(ui::tooltip_text(
                if memo.bcc.iter().all(|person| person.me) {
                    "You had it in Bcc: nobody else sees that you did"
                } else {
                    "Only you see who was in Bcc"
                },
            ))
            .into_any_element();
        rows.push(row(
            Label::Bcc,
            bcc,
            &labels,
            names(&memo.bcc, email, "", theme),
            &of,
            theme,
        ));
    }
    rows
}

/// A memo's rows, pulled up into the sheet's padding, and the hairline under them (`line`;
/// without it, as the last thing on its sheet, nothing under them).
fn frame(rows: Vec<AnyElement>, line: bool, theme: &Theme) -> AnyElement {
    div()
        .mt(px(-PULL_UP))
        .when(line, |this| this.mb(px(BELOW_LINE)))
        .child(
            div()
                .when(line, |this| this.pb(px(ABOVE_LINE)))
                .flex()
                .flex_col()
                .gap(px(ROW_GAP))
                .text_size(ui_px(SIZE))
                .line_height(ui_px(LINE_HEIGHT))
                .text_color(theme.text)
                .children(rows),
        )
        .when(line, |this| this.child(hairline(theme)))
        .into_any_element()
}

/// The memo at the top of the part of the sheet a forward is on (`ForwardMemo`), its `index`
/// among the message's forwards counting from 1: From (a contact by name, their card on a hover
/// and their page on a click; anyone else by name and address), Sent, To, Cc, and its subject
/// where it isn't the thread's. The labels' column as wide as "Subject" in every one.
pub fn render_forward(
    memo: &ForwardMemo,
    email: EmailId,
    index: usize,
    theme: &Theme,
) -> AnyElement {
    let labels = [
        Label::From,
        Label::Sent,
        Label::To,
        Label::Cc,
        Label::Subject,
    ];
    let of = format!("forward {index} of email {email}");
    let within = format!(" in forward {index}");
    let label = |label: Label| label.render(theme).into_any_element();
    let mut rows: Vec<AnyElement> = Vec::new();
    if let Some(from) = &memo.from {
        rows.push(row(
            Label::From,
            label(Label::From),
            &labels,
            writer(from, email, &within, theme),
            &of,
            theme,
        ));
    }
    if !memo.sent.is_empty() {
        let sent = div().child(memo.sent.clone());
        rows.push(row(
            Label::Sent,
            label(Label::Sent),
            &labels,
            sent,
            &of,
            theme,
        ));
    }
    for (kind, people) in [(Label::To, &memo.to), (Label::Cc, &memo.cc)] {
        if !people.is_empty() {
            let names = names(people, email, &within, theme);
            rows.push(row(kind, label(kind), &labels, names, &of, theme));
        }
    }
    if let Some(subject) = &memo.subject {
        let subject = div().child(subject.clone());
        rows.push(row(
            Label::Subject,
            label(Label::Subject),
            &labels,
            subject,
            &of,
            theme,
        ));
    }
    frame(rows, true, theme)
}

/// Who wrote a forward, in its memo's From: a contact by name (their card on a hover, their page
/// on a click; "you", mine and my page); anyone else by the name their header gave and, grayer,
/// their address; or the address alone.
fn writer(person: &Person, email: EmailId, within: &str, theme: &Theme) -> AnyElement {
    let what = format!("writer {}{within}", person.address);
    let name = match person.me {
        true => div()
            .font_weight(FontWeight::BOLD)
            .child(SharedString::new_static("you")),
        false => div().child(person.name.clone()),
    };
    match person.contact {
        Some(contact) => {
            let hover = theme.accent;
            let of = Of::new(contact, person.address.clone());
            margin::to_contact(
                name.hover(move |style| style.text_color(hover)),
                Some(margin::Link { of, email }),
                &what,
            )
        }
        _ if person.me => name.into_any_element(),
        _ if person.name.is_empty() => div().child(person.address.clone()).into_any_element(),
        _ => div()
            .flex()
            .flex_wrap()
            .gap_x(px(6.))
            .child(person.name.clone())
            .child(
                div()
                    .text_color(theme.secondary_text)
                    .child(person.address.clone()),
            )
            .into_any_element(),
    }
}

/// The line under the memo: the separator's color in the middle, fading into the sheet towards
/// its ends (each half a gradient: gpui's go between two colors).
pub fn hairline(theme: &Theme) -> AnyElement {
    let (line, clear) = (theme.separator, theme.separator.opacity(0.));
    let half = |from, to, start, end| {
        div().flex_1().h_full().bg(linear_gradient(
            90.,
            linear_color_stop(from, start),
            linear_color_stop(to, end),
        ))
    };
    div()
        .h(px(1.))
        .flex()
        .child(half(clear, line, 0., LINE_FADE))
        .child(half(line, clear, 1. - LINE_FADE, 1.))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use super::*;
    use crate::store::{Mailbox, Role, ThreadId};

    fn email(role: Role, to: &str, cc: &str, bcc: &str, reply_to: &str) -> Email {
        Email {
            id: EmailId(1),
            thread_id: ThreadId(1),
            role,
            mailbox: Mailbox::Inbox,
            thread_mailbox: Some(Mailbox::Inbox),
            seen: true,
            from: Address::new("Maria Chen", "maria@acme-design.com"),
            reply_to: reply_to.into(),
            to: to.into(),
            cc: cc.into(),
            bcc: bcc.into(),
            subject: "Hi".into(),
            body: String::new(),
            has_html: false,
            rich: None,
            remote_images: 0,
            language: None,
            received_at: Utc::now(),
            in_reply_to: None,
            attachments: Vec::new(),
            trashed_from: None,
            held_out_of: None,
            unsent: None,
        }
    }

    const ME: Option<&str> = Some("me@example.com");

    /// My contact, in the tests' store.
    const MINE: ContactId = ContactId(1);

    fn memo(email: &Email) -> Option<Memo> {
        Memo::of(email, ME, |address| match address {
            me if me.eq_ignore_ascii_case("me@example.com") => Some(Known {
                contact: MINE,
                name: "Me".into(),
                blocked: false,
                me: true,
            }),
            "jana.novakova@zoznam.sk" => Some(Known {
                contact: ContactId(7),
                name: "Jana N.".into(),
                blocked: false,
                me: false,
            }),
            "kevin@growthloop-mail.com" => Some(Known {
                contact: ContactId(17),
                name: "Kevin".into(),
                blocked: true,
                me: false,
            }),
            _ => None,
        })
    }

    #[test]
    fn a_blocked_contact_among_them_is_said_to_be() {
        let group = email(
            Role::Received,
            "Me <me@example.com>, Jana <jana.novakova@zoznam.sk>",
            "kevin@growthloop-mail.com",
            "",
            "",
        );
        let memo = memo(&group).unwrap();
        assert_eq!(memo.describe(), "to you, Jana N.; cc Kevin (blocked)");
        assert!(memo.cc[0].blocked && !memo.to[1].blocked);
        assert_eq!(memo.cc[0].contact, Some(ContactId(17)));
    }

    #[test]
    fn a_message_to_me_alone_or_mine_to_one_person_says_so_too() {
        let theirs = email(Role::Received, "Me <me@example.com>", "", "", "");
        assert_eq!(memo(&theirs).unwrap().describe(), "to you");
        let mine = email(Role::Sent, "Jana <jana.novakova@zoznam.sk>", "", "", "");
        assert_eq!(memo(&mine).unwrap().describe(), "to Jana N.");
        // Mine to nobody yet (a draft): nothing to say.
        assert_eq!(memo(&email(Role::Draft, "", "", "", "")), None);
    }

    #[test]
    fn a_group_message_names_everyone_me_first() {
        let group = email(
            Role::Received,
            "Peter <peter@horvath.sk>, Me <ME@example.com>",
            "Jana <jana.novakova@zoznam.sk>, team@millerlabs.io",
            "",
            "",
        );
        let memo = memo(&group).unwrap();
        assert_eq!(
            memo.describe(),
            "to you, Peter; cc Jana N., team@millerlabs.io"
        );
        // Jana by her contact's name, the others by the header's (or none).
        assert_eq!(memo.cc[0].contact, Some(ContactId(7)));
        assert_eq!(memo.to[1].contact, None);
        // "you", my contact: my card on a hover.
        assert_eq!(memo.to[0].contact, Some(MINE));
    }

    #[test]
    fn a_list_shows_who_it_went_to_and_bcc_is_mine_or_me_in_theirs_naming_nobody() {
        let list = email(Role::Received, "team@millerlabs.io", "", "x@y.sk", "");
        let memo = memo(&list).unwrap();
        assert_eq!(memo.describe(), "to team@millerlabs.io");
        assert!(memo.bcc.is_empty());
        // Theirs, naming nobody: I had it in Bcc.
        let bcc = email(Role::Received, "", "", "", "");
        let bcc = self::memo(&bcc).unwrap();
        assert_eq!(bcc.describe(), "bcc you");
        assert_eq!(bcc.bcc[0].contact, Some(MINE));
        let mine = email(
            Role::Sent,
            "Peter <peter@horvath.sk>",
            "",
            "lucia@urbanova.sk",
            "",
        );
        assert_eq!(
            super::Memo::of(&mine, ME, |_| None).unwrap().describe(),
            "to Peter; bcc lucia@urbanova.sk"
        );
    }

    #[test]
    fn a_reply_to_says_whether_its_at_another_domain() {
        let elsewhere = email(
            Role::Received,
            "Me <me@example.com>",
            "",
            "",
            "Maria Chen <maria.chen.payments@gmail.com>",
        );
        let memo = memo(&elsewhere).unwrap();
        assert_eq!(
            memo.describe(),
            "reply to maria.chen.payments@gmail.com (elsewhere); to you"
        );
        let same = email(
            Role::Received,
            "Me <me@example.com>",
            "",
            "",
            "hello@ACME-design.com",
        );
        assert!(!reply_to_of(&same).unwrap().elsewhere);
        // The sender's own address as its Reply-To is no Reply-To.
        let own = email(
            Role::Received,
            "me@example.com",
            "",
            "",
            "maria@acme-design.com",
        );
        assert_eq!(reply_to_of(&own), None);
        assert_eq!(
            super::Memo::of(&own, ME, |_| None).unwrap().describe(),
            "to you"
        );
    }
}
