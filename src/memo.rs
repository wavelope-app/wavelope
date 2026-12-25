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

use crate::hover_card::Of;
use crate::layout::log_position;
use crate::margin;
use crate::store::EmailId;
use crate::theme::{Theme, ui_px};
use crate::ui::{self, icon};
pub use wavelope_core::memo::*;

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
