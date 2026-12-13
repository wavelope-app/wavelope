//! Who a message went to, at the top of its sheet, as a memo's header: To, Cc and, on mine, Bcc,
//! in rows as compose has them, a hairline under them (`references/recipients.html`, Memo). Me
//! first, as "you", in bold; the others by name (their contact's, as their mail goes by), a
//! contact's picture (or face) before it as on their pill in compose, the mouse resting on one
//! showing their card and a click their page (`margin::to_contact`), as beside a sheet; with no
//! contact, no picture and the address in a tooltip; with no name, the address itself.
//!
//! A Reply-To that isn't the sender is a row of its own over them, "Reply to": in red where its
//! domain isn't the sender's (the lookalike's invoice that wants its money elsewhere), its tooltip
//! saying where the message came from, and gray where it is (a company's hello@ answering for its
//! newsletter@). This was a red line under their name in the margin.
//!
//! Most mail has nothing to say: a message to me alone, or mine to one person, or one with no To
//! or Cc at all (a Bcc), has no memo (but for such a Reply-To).

use gpui::{AnyElement, App, FontWeight, SharedString, canvas, div, prelude::*, px};

use crate::address::{self, Address};
use crate::avatars;
use crate::layout::log_position;
use crate::margin;
use crate::store::{ContactId, Email, EmailId, Store};
use crate::theme::{self, Theme, ui_px};
use crate::ui::{self, icon};

/// The labels' column, as compose's rows have it.
pub const LABEL_WIDTH: f32 = 64.;
/// A row's text and its line (in the interface's scale), and the room between rows.
const SIZE: f32 = 16.;
pub const LINE_HEIGHT: f32 = 23.;
const ROW_GAP: f32 = 5.;
/// A contact's picture before their name, across; and the room between one name and the next.
pub const PICTURE: f32 = 20.;
const NAME_GAP: f32 = 9.;
/// How far up into the sheet's padding it starts, and the room under it, before and after its
/// hairline.
pub const PULL_UP: f32 = 10.;
const ABOVE_LINE: f32 = 17.;
const BELOW_LINE: f32 = 24.;

/// Someone a message went to.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    /// Their contact's name, or the one the header gave; empty, they go by their address.
    pub name: String,
    pub address: String,
    pub contact: Option<ContactId>,
    /// It's me.
    pub me: bool,
}

/// Where replies go, when it isn't the sender.
#[derive(Clone, Debug, PartialEq)]
pub struct ReplyTo {
    /// The Reply-To's addresses that aren't the sender's.
    pub addresses: Vec<Address>,
    /// The address the message came from.
    pub sender: String,
    /// One of them is at another domain than the sender's: red, with a word on checking it.
    pub elsewhere: bool,
}

/// What a message says about who it went to.
#[derive(Clone, Debug, PartialEq)]
pub struct Memo {
    pub reply_to: Option<ReplyTo>,
    pub to: Vec<Person>,
    pub cc: Vec<Person>,
    /// Mine only: who else had it, unseen by the others.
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
    /// What `email` says about who it went to, or `None` with nothing to say. `me` is my address;
    /// `contact` gives an address's contact, and their name.
    pub fn of(
        email: &Email,
        me: Option<&str>,
        contact: impl Fn(&str) -> Option<(ContactId, String)>,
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
                        .map(|(_, name)| name.trim())
                        .filter(|name| !name.is_empty())
                        .unwrap_or(address.name.trim())
                        .to_string();
                    Person {
                        name,
                        me: is_me(&address.email),
                        contact: found.map(|(id, _)| id),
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
        let bcc = if mine { people(&email.bcc) } else { Vec::new() };
        let named = to.iter().chain(&cc).any(|person| person.me);
        let reply_to = reply_to_of(email);
        // To one person: me (theirs), or them (mine); or to nobody it names. Nothing to say.
        let plain = to.len() == 1 && cc.is_empty() && bcc.is_empty() && (mine || named);
        let nobody = to.is_empty() && cc.is_empty() && bcc.is_empty();
        if reply_to.is_none() && (plain || nobody) {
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
            let id = store.contact_of(address).ok()??;
            let contact = store.contact(id).ok()??;
            Some((id, contact.name))
        })
    }

    /// What it says, for the log: `reply to A (elsewhere); to you, Jana Nováková; cc
    /// peter@horvath.sk; not to me by name`.
    pub fn describe(&self) -> String {
        let names = |people: &[Person]| {
            people
                .iter()
                .map(|person| match person {
                    Person { me: true, .. } => "you".to_string(),
                    Person { name, address, .. } if name.is_empty() => address.clone(),
                    Person { name, .. } => name.clone(),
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

/// A row: its label in the labels' column, and what it says beside it.
fn row(label: AnyElement, value: impl IntoElement) -> gpui::Div {
    div()
        .flex()
        .items_start()
        .gap(px(12.))
        .child(div().flex_none().w(ui_px(LABEL_WIDTH)).child(label))
        .child(div().flex_1().min_w_0().child(value))
}

fn label(text: &'static str, theme: &Theme) -> gpui::Div {
    div()
        .text_size(ui_px(14.))
        .text_color(theme.secondary_text)
        .child(text)
}

/// `people`, by name, "you" first, a comma between each: "you, Maria Chen, Peter Horváth", a
/// contact's picture before their name. Each name is its own piece of the line, so a long list
/// wraps between them. A picture is logged as `picture of recipient A of email N`.
fn names(people: &[Person], email: EmailId, theme: &Theme, cx: &App) -> AnyElement {
    let count = people.len();
    let mut pieces: Vec<AnyElement> = Vec::new();
    for (index, person) in people.iter().enumerate() {
        let comma = index + 1 < count;
        let name = if person.me {
            div()
                .font_weight(FontWeight::BOLD)
                .child(SharedString::new_static("you"))
        } else if person.name.is_empty() {
            div()
                .font_family(theme::MONO)
                .text_size(ui_px(SIZE - 1.))
                .child(person.address.clone())
        } else {
            div().child(person.name.clone())
        };
        // The comma after it on its line, in the text's own weight.
        let name = div()
            .flex()
            .child(name)
            .when(comma, |name| name.child(div().child(",")));
        let picture = (person.contact)
            .filter(|_| !person.me)
            .and_then(|contact| avatars::of(contact, cx))
            .map(|image| {
                let what = format!("picture of recipient {} of email {email}", person.address);
                margin::picture_of(PICTURE, Some(image), theme)
                    .relative()
                    .child(position(what))
            });
        let name = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .children(picture)
            .child(name);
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
        .gap_x(px(NAME_GAP))
        .gap_y(px(3.))
        .children(pieces)
        .into_any_element()
}

/// Logs where the element it's in is, as `what`, once it's drawn.
fn position(what: String) -> impl IntoElement {
    canvas(
        move |bounds, _, _| log_position(what.clone(), bounds.center()),
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The memo of message `email`, at the top of its sheet, before its text.
pub fn render(memo: &Memo, email: EmailId, theme: &Theme, cx: &App) -> AnyElement {
    let mut rows: Vec<AnyElement> = Vec::new();
    if let Some(reply_to) = &memo.reply_to {
        let (color, weight) = if reply_to.elsewhere {
            (theme.danger, FontWeight::SEMIBOLD)
        } else {
            (theme.secondary_text, FontWeight::NORMAL)
        };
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
        rows.push(
            row(
                label("Reply to", theme)
                    .text_color(color)
                    .font_weight(weight)
                    .into_any_element(),
                div()
                    .id(("reply to", email.0 as u64))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .tooltip(ui::tooltip_text(tip))
                    .child(icon("icons/reply.svg", 16., color))
                    .child(ui::text_with_addresses(addresses, color, weight)),
            )
            .into_any_element(),
        );
    }
    for (title, people) in [("To", &memo.to), ("Cc", &memo.cc)] {
        if !people.is_empty() {
            rows.push(
                row(
                    label(title, theme).into_any_element(),
                    names(people, email, theme, cx),
                )
                .into_any_element(),
            );
        }
    }
    if !memo.bcc.is_empty() {
        let secondary = theme.secondary_text;
        let bcc = label("Bcc", theme)
            .id(("bcc", email.0 as u64))
            .flex()
            .items_center()
            .gap(px(4.))
            .tooltip(ui::tooltip_text("Only you see who was in Bcc"))
            .child(icon("icons/eye-off.svg", 14., secondary))
            .into_any_element();
        rows.push(row(bcc, names(&memo.bcc, email, theme, cx)).into_any_element());
    }
    div()
        .mt(px(-PULL_UP))
        .mb(px(BELOW_LINE))
        .pb(px(ABOVE_LINE))
        .border_b_1()
        .border_color(theme.separator)
        .flex()
        .flex_col()
        .gap(px(ROW_GAP))
        .text_size(ui_px(SIZE))
        .line_height(ui_px(LINE_HEIGHT))
        .text_color(theme.text)
        .children(rows)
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
            also_in: None,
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
        Memo::of(email, ME, |address| {
            (address == "jana.novakova@zoznam.sk").then(|| (ContactId(7), "Jana N.".into()))
        })
    }

    #[test]
    fn a_message_to_me_alone_or_mine_to_one_person_says_nothing() {
        let theirs = email(Role::Received, "Me <me@example.com>", "", "", "");
        assert_eq!(memo(&theirs), None);
        let mine = email(Role::Sent, "Jana <jana.novakova@zoznam.sk>", "", "", "");
        assert_eq!(memo(&mine), None);
        // Mine to nobody yet (a draft): nothing either.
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
    fn a_list_shows_who_it_went_to_a_bcc_nothing_and_bcc_is_only_mine() {
        let list = email(Role::Received, "team@millerlabs.io", "", "x@y.sk", "");
        let memo = memo(&list).unwrap();
        assert_eq!(memo.describe(), "to team@millerlabs.io");
        assert!(memo.bcc.is_empty());
        // Theirs, me in its Bcc, naming nobody: nothing to say.
        let bcc = email(Role::Received, "", "", "", "");
        assert_eq!(self::memo(&bcc), None);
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
    fn a_reply_to_elsewhere_is_red_and_at_the_same_domain_gray() {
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
        assert_eq!(super::Memo::of(&own, ME, |_| None), None);
    }
}
