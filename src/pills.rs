//! Recipients in To, Cc and Bcc as pills, the operator's pick from
//! `references/address-pills.html` (Outlined, the Reply-To's cue on the pill alone, long lists
//! wrapping), and since, a contact's picture at its left end (theirs or their face: `avatars.rs`):
//! each a rounded outline in the accent's tint, with its contact's name, and an × to take it
//! away. An address no contact has is a gray pill of the address (in mono); what
//! isn't an address at all is red, a wavy line under it, to fix before sending. Selected (⌫, ←, a
//! click), a pill fills with the tint and shows its address too, so which of a contact's it is
//! shows before sending.
//!
//! A reply to a message asking for replies at another address than its sender's has that
//! address in To with a ↩ on its pill, red (and a red ring) where its domain isn't the sender's,
//! gray where it is; under the mouse it says where the message came from, and a click on the ↩
//! replies there instead (`ComposeView::swap_reply_to`). The thread shows the same in its memo
//! (`memo.rs`).
//!
//! What's typed, picked and taken away is `ComposeView`'s; here, what a pill is and how it looks.

use std::sync::Arc;

use gpui::{
    AnyElement, App, FontWeight, Hsla, Image, MouseButton, MouseDownEvent, SharedString, Window,
    canvas, div, prelude::*, px,
};

use crate::address::{self, Address};
use crate::layout::log_position;
use crate::margin;
use crate::memo;
use crate::store::{Contact, Email};
use crate::theme::{self, Theme, UI_SCALE, ui_px};
use crate::ui::{self, icon};

/// A pill's height, and its text (in the interface's scale).
pub const HEIGHT: f32 = 28.5;
/// The picture at its left end, across: the room around it inside the pill as on its left.
pub const PICTURE: f32 = HEIGHT * UI_SCALE - 6.;
const SIZE: f32 = 15.;
/// The × at its end, and the ↩ at its start, across.
const REMOVE: f32 = 22.;
const CUE: f32 = 20.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A contact's address: their name.
    Contact,
    /// An address no contact has: gray, the address.
    Unknown,
    /// Not an address at all: red, to fix before sending.
    Invalid,
}

/// A reply to a message that asks for replies at another address than its sender's: that
/// address, the sender's, and whether it's at another domain (red) or theirs (gray).
#[derive(Clone, Debug, PartialEq)]
pub struct ReplyToCue {
    pub address: String,
    pub sender: Address,
    pub elsewhere: bool,
}

impl ReplyToCue {
    /// For a reply to `email` (`memo::reply_to_of`, its first address).
    pub fn of(email: &Email) -> Option<Self> {
        let reply_to = memo::reply_to_of(email)?;
        Some(ReplyToCue {
            address: reply_to.addresses.first()?.email.clone(),
            sender: email.from.clone(),
            elsewhere: reply_to.elsewhere,
        })
    }
}

/// The contact among `contacts` whose `address` is.
pub fn contact_of<'a>(address: &Address, contacts: &'a [Contact]) -> Option<&'a Contact> {
    contacts.iter().find(|contact| {
        (contact.addresses.iter()).any(|theirs| theirs.eq_ignore_ascii_case(&address.email))
    })
}

/// What a pill for `address` is, among `contacts`, and what it says: a contact's name (the name
/// it came with, or the address, if theirs has none); for no contact's, the address; for what
/// isn't an address, what was typed.
pub fn label(address: &Address, contacts: &[Contact]) -> (Kind, String) {
    if !address::is_valid(&address.email) {
        return (Kind::Invalid, address.email.clone());
    }
    let contact = contact_of(address, contacts);
    let named = |name: &str| {
        let name = name.trim();
        (!name.is_empty()).then(|| name.to_string())
    };
    match contact {
        Some(contact) => (
            Kind::Contact,
            named(&contact.name)
                .or_else(|| named(&address.name))
                .unwrap_or_else(|| address.email.clone()),
        ),
        None => (Kind::Unknown, address.email.clone()),
    }
}

/// What the mouse resting on a pill says.
pub fn tip(
    address: &Address,
    kind: Kind,
    contacts: &[Contact],
    cue: Option<&ReplyToCue>,
) -> String {
    if let Some(cue) = cue {
        let who = cue.sender.short();
        return format!(
            "{who}'s message asked for replies here (Reply-To).\nIt came from {}.\nClick ↩ to \
             reply there instead.",
            cue.sender.email
        );
    }
    match kind {
        Kind::Invalid => "Not an address: double-click to fix it".into(),
        Kind::Unknown => format!("{}\nNo contact has this address", address.email),
        Kind::Contact => {
            let contact = contact_of(address, contacts);
            let shown = match contact.map(|contact| contact.name.trim()) {
                Some(name) if !name.is_empty() => format!("{name} · {}", address.email),
                _ => address.email.clone(),
            };
            let primary = (contact.and_then(|contact| contact.addresses.first()))
                .filter(|primary| !primary.eq_ignore_ascii_case(&address.email));
            match primary {
                Some(primary) => {
                    format!("{shown}\nAnother of their addresses (the first is {primary})")
                }
                None => shown,
            }
        }
    }
}

/// A pill as it's drawn.
pub struct Look {
    pub kind: Kind,
    pub label: String,
    pub address: String,
    pub tip: String,
    pub selected: bool,
    /// The Reply-To's ↩ on it: at another domain than the sender's (red), or not.
    pub cue: Option<bool>,
    /// Its contact's picture (or face), at its left end: a contact's pill's.
    pub picture: Option<Arc<Image>>,
}

/// The pill `look`, logged as `pill A in FIELD`, its × as `remove A from FIELD`, its ↩ as
/// `reply-to cue of A` and its picture as `picture on pill A in FIELD` (where they are, for the
/// tests to click and look at). `down` runs as it's pressed (a
/// click selects it, a double-click edits it), `remove` as its × is, `cue` as its ↩ is.
pub fn render(
    field: &'static str,
    look: Look,
    down: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    remove: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    cue: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    theme: &Theme,
) -> AnyElement {
    let Look {
        kind,
        label,
        address,
        tip,
        selected,
        cue: reply_to,
        picture,
    } = look;
    let transparent = Hsla::transparent_black();
    let (background, mut border, mut width, text) = match (kind, selected) {
        (Kind::Invalid, selected) => (
            theme.danger_background,
            if selected { theme.danger } else { transparent },
            1.5,
            theme.danger,
        ),
        (_, true) => (theme.pill, theme.accent, 1.5, theme.pill_text),
        (Kind::Contact, false) => (theme.sheet, theme.pill_line, 1., theme.text),
        (Kind::Unknown, false) => (theme.hover, theme.border, 1., theme.text),
    };
    if reply_to == Some(true) && !selected {
        (border, width) = (theme.danger, 1.5);
    }
    let x_color = match (kind, selected) {
        (Kind::Invalid, _) => theme.danger,
        (_, true) => theme.pill_text,
        _ => theme.secondary_text,
    };
    let mono = label == address;
    let text_of = |text: String, mono: bool| {
        div()
            .when(mono, |this| {
                this.font_family(theme::MONO)
                    .font_weight(FontWeight::NORMAL)
                    .text_size(ui_px(SIZE - 1.))
            })
            .child(text)
    };
    // Selected, a contact's shows which address of theirs it is.
    let shown = if selected && kind == Kind::Contact && !mono {
        div()
            .flex()
            .items_center()
            .gap(px(5.))
            .child(text_of(label, false))
            .child(ui::name_dot(theme))
            .child(text_of(address.clone(), true).opacity(0.75))
    } else {
        text_of(label, mono)
    };
    let shown = shown
        .min_w_0()
        .truncate()
        .when(kind == Kind::Invalid, |this| {
            this.text_decoration_1()
                .text_decoration_wavy()
                .text_decoration_color(theme.danger.opacity(0.7))
        });
    let badge = reply_to.map(|elsewhere| {
        let what = format!("reply-to cue of {address}");
        div()
            .id(SharedString::from(what.clone()))
            .relative()
            .flex_none()
            .size(px(CUE))
            .ml(px(-6.))
            .rounded_full()
            .bg(if elsewhere {
                theme.danger
            } else {
                theme.secondary_text
            })
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(icon("icons/reply.svg", 12., theme.sheet))
            .on_mouse_down(MouseButton::Left, cue)
            .child(position(what))
    });
    let remove_what = format!("remove {address} from {field}");
    let x = div()
        .id(SharedString::from(remove_what.clone()))
        .relative()
        .flex_none()
        .size(px(REMOVE))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .opacity(0.55)
        .hover(move |style| style.opacity(1.).bg(x_color.opacity(0.16)))
        .child(icon("icons/x.svg", 14., x_color))
        .on_mouse_down(MouseButton::Left, remove)
        .child(position(remove_what));
    // Its left end, as round as the pill, the room around it all the same.
    let picture = picture.map(|image| {
        let what = format!("picture on pill {address} in {field}");
        margin::picture_of(PICTURE, Some(image), theme)
            .relative()
            .child(position(what))
    });
    let what = format!("pill {address} in {field}");
    div()
        .id(SharedString::from(what.clone()))
        .relative()
        .flex_none()
        .max_w_full()
        .h(ui_px(HEIGHT))
        .flex()
        .items_center()
        .gap(px(6.))
        .pl(px(if picture.is_some() { 2. } else { 11. }))
        .pr(px(3.))
        .rounded_full()
        .bg(background)
        .border(px(width))
        .border_color(border)
        .text_size(ui_px(SIZE))
        .font_weight(FontWeight::MEDIUM)
        .text_color(text)
        .cursor_default()
        .tooltip(ui::tooltip_text(tip))
        .on_mouse_down(MouseButton::Left, down)
        .children(picture)
        .children(badge)
        .child(shown)
        .child(x)
        .child(position(what))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::ContactId;

    fn jana() -> Contact {
        Contact {
            id: ContactId(1),
            name: "Jana Nováková".into(),
            company: String::new(),
            addresses: vec![
                "jana.novakova@zoznam.sk".into(),
                "jana@praca.example".into(),
            ],
            approved: true,
            news: false,
            blocked: false,
            first_seen_at: None,
            has_picture: false,
        }
    }

    #[test]
    fn a_pill_says_who_it_is_or_what_was_typed() {
        let contacts = [jana()];
        let label = |name: &str, email: &str| super::label(&Address::new(name, email), &contacts);
        assert_eq!(
            label("Jana", "JANA@praca.example"),
            (Kind::Contact, "Jana Nováková".into())
        );
        assert_eq!(
            label("Marek Veselý", "marek@vesely.sk"),
            (Kind::Unknown, "marek@vesely.sk".into())
        );
        assert_eq!(
            label("", "maria@acme-design"),
            (Kind::Invalid, "maria@acme-design".into())
        );
    }

    #[test]
    fn its_tip_says_which_address_and_where_a_reply_to_came_from() {
        let contacts = [jana()];
        let other = Address::new("", "jana@praca.example");
        assert_eq!(
            tip(&other, Kind::Contact, &contacts, None),
            "Jana Nováková · jana@praca.example\nAnother of their addresses (the first is \
             jana.novakova@zoznam.sk)"
        );
        let cue = ReplyToCue {
            address: "maria.chen.payments@gmail.com".into(),
            sender: Address::new("Maria Chen", "maria@acme-design.co"),
            elsewhere: true,
        };
        let payments = Address::new("", "maria.chen.payments@gmail.com");
        assert!(
            tip(&payments, Kind::Unknown, &contacts, Some(&cue))
                .starts_with("Maria Chen's message asked for replies here")
        );
    }
}
