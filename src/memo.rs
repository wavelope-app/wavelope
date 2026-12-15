//! Who a message went to, at the top of its sheet, as a memo's header: To, Cc and, on mine, Bcc,
//! in rows as compose has them, a hairline under them fading into the sheet at its ends
//! (`references/recipients.html`, Memo). Me
//! first, as "you", in bold; the others by name (their contact's, as their mail goes by), the
//! mouse resting on one showing their card and a click their page (`margin::to_contact`), as
//! beside a sheet; with no contact, the address in a tooltip; with no name, the address itself.
//! A blocked contact has Blocked's icon before their name (a reply leaves them out).
//!
//! A Reply-To that isn't the sender is a row of its own over them, "Reply to", its addresses, as
//! plain as the others: its tooltip says where the message came from, and at another domain than
//! the sender's (the lookalike's invoice that wants its money elsewhere), to check it's theirs.
//!
//! The labels' column is as wide as the widest label it has, so the names start right after
//! "To" and "Cc", and after "Reply to" only when there's one.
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
use crate::layout::log_position;
use crate::margin;
use crate::store::{ContactId, Email, EmailId, Store};
use crate::theme::{Theme, ui_px};
use crate::ui::{self, icon};

/// From the labels' column to the names.
const LABEL_GAP: f32 = 12.;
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
        let is_me = |address: &str| me.is_some_and(|me| me.eq_ignore_ascii_case(address));
        // Me first, then as they were written.
        let people = |list: &str| -> Vec<Person> {
            let (mut mine, mut others): (Vec<Person>, Vec<Person>) = address::parse_list(list)
                .into_iter()
                .map(|address| {
                    let found = contact(&address.email);
                    let name = found
                        .as_ref()
                        .map(|known| known.name.trim())
                        .filter(|name| !name.is_empty())
                        .unwrap_or(address.name.trim())
                        .to_string();
                    let me = is_me(&address.email) || found.as_ref().is_some_and(|known| known.me);
                    Person {
                        name,
                        me,
                        blocked: !me && found.as_ref().is_some_and(|known| known.blocked),
                        contact: found.map(|known| known.contact),
                        address: address.email,
                    }
                })
                .partition(|person| person.me);
            mine.truncate(1);
            mine.append(&mut others);
            mine
        };
        let mine = email.is_outgoing();
        let to = people(&email.to);
        let cc = people(&email.cc);
        let bcc = match (mine, me) {
            (true, _) => people(&email.bcc),
            // Theirs naming nobody: I had it in Bcc.
            (false, Some(me)) if to.is_empty() && cc.is_empty() => vec![Person {
                name: String::new(),
                address: me.to_string(),
                contact: None,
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
        Memo::of(email, me.as_deref(), |address| {
            let sender = store.sender(address).ok()??;
            Some(Known {
                contact: sender.contact_id,
                name: sender.name,
                blocked: sender.blocked,
                me: sender.me,
            })
        })
    }

    /// What it says, for the log: `reply to A (elsewhere); to you, Jana Nováková; cc
    /// peter@horvath.sk, Kevin (blocked)`.
    pub fn describe(&self) -> String {
        let names = |people: &[Person]| {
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
        };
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

/// A row's label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Label {
    ReplyTo,
    To,
    Cc,
    Bcc,
}

impl Label {
    fn text(self) -> &'static str {
        match self {
            Label::ReplyTo => "Reply to",
            Label::To => "To",
            Label::Cc => "Cc",
            Label::Bcc => "Bcc",
        }
    }

    /// What it shows: its word, Bcc's after its icon.
    fn render(self, theme: &Theme) -> gpui::Div {
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .text_size(ui_px(14.))
            .text_color(theme.secondary_text)
            .when(self == Label::Bcc, |label| {
                label.child(icon("icons/eye-off.svg", 14., theme.secondary_text))
            })
            .child(self.text())
    }
}

/// A row: its label in the labels' column, and what it says beside it. The column holds every
/// label of the memo (`labels`), the others with no height, so it's as wide as the widest of
/// them in every row, and the names line up.
fn row(
    label: Label,
    shown: AnyElement,
    labels: &[Label],
    value: impl IntoElement,
    email: EmailId,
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
                .child(start(format!("memo's {name} label of email {email}"))),
        )
        .child(
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .child(value)
                .child(start(format!("memo's {name} names of email {email}"))),
        )
        .into_any_element()
}

/// `people`, by name, "you" first, a comma between each: "you, Maria Chen, Peter Horváth". Each
/// name is its own piece of the line, so a long list wraps between them.
fn names(people: &[Person], email: EmailId, theme: &Theme) -> AnyElement {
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
        let what = format!("recipient {}", person.address);
        let piece = match (person.me, person.contact) {
            // Their card on a hover, their page on a click.
            (false, Some(contact)) => {
                let hover = theme.accent;
                margin::to_contact(
                    name.hover(move |style| style.text_color(hover)),
                    Some((contact, email)),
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
    let labels: Vec<Label> = [
        (Label::ReplyTo, memo.reply_to.is_some()),
        (Label::To, !memo.to.is_empty()),
        (Label::Cc, !memo.cc.is_empty()),
        (Label::Bcc, !memo.bcc.is_empty()),
    ]
    .into_iter()
    .filter_map(|(label, shown)| shown.then_some(label))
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
            email,
            theme,
        ));
    }
    for (label, people) in [(Label::To, &memo.to), (Label::Cc, &memo.cc)] {
        if !people.is_empty() {
            rows.push(row(
                label,
                label.render(theme).into_any_element(),
                &labels,
                names(people, email, theme),
                email,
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
            names(&memo.bcc, email, theme),
            email,
            theme,
        ));
    }
    div()
        .mt(px(-PULL_UP))
        .mb(px(BELOW_LINE))
        .child(
            div()
                .pb(px(ABOVE_LINE))
                .flex()
                .flex_col()
                .gap(px(ROW_GAP))
                .text_size(ui_px(SIZE))
                .line_height(ui_px(LINE_HEIGHT))
                .text_color(theme.text)
                .children(rows),
        )
        .child(hairline(theme))
        .into_any_element()
}

/// The line under the memo: the separator's color in the middle, fading into the sheet towards
/// its ends (each half a gradient: gpui's go between two colors).
fn hairline(theme: &Theme) -> AnyElement {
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
        }
    }

    const ME: Option<&str> = Some("me@example.com");

    fn memo(email: &Email) -> Option<Memo> {
        Memo::of(email, ME, |address| match address {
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
    }

    #[test]
    fn a_list_shows_who_it_went_to_and_bcc_is_mine_or_me_in_theirs_naming_nobody() {
        let list = email(Role::Received, "team@millerlabs.io", "", "x@y.sk", "");
        let memo = memo(&list).unwrap();
        assert_eq!(memo.describe(), "to team@millerlabs.io");
        assert!(memo.bcc.is_empty());
        // Theirs, naming nobody: I had it in Bcc.
        let bcc = email(Role::Received, "", "", "", "");
        assert_eq!(self::memo(&bcc).unwrap().describe(), "bcc you");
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
