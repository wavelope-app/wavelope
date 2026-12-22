//! Recipients in To, Cc and Bcc as pills, the operator's pick from
//! `references/address-pills.html` (Outlined, long lists wrapping), and since, a contact's picture
//! at its left end (theirs or their face: `avatars.rs`):
//! each a rounded outline in the accent's tint, with its contact's name, and an × to take it
//! away. An address no contact has is a gray pill of the address; what
//! isn't an address at all is red, a wavy line under it, to fix before sending; a blocked
//! contact's is red too, Blocked's icon in place of their picture, as nothing's sent to them
//! (`Store::blocked_recipients`). Selected (⌫, ←, a
//! click), a pill fills with the tint and shows its address too, so which of a contact's it is
//! shows before sending. The mouse resting on a contact's pill (a blocked one's too) shows their
//! card (`hover_card.rs`), as on their name anywhere else; on any other, a tooltip says what it
//! is. A reply's Reply-To in To is a pill as any other: the thread's memo says where the message
//! asked for replies (`memo.rs`).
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
use crate::store::{Contact, ContactId};
use crate::theme::{Theme, UI_SCALE, ui_px};
use crate::ui::{self, icon};

/// A pill's height, and its text (in the interface's scale).
pub const HEIGHT: f32 = 28.5;
/// The picture at its left end, across: the room around it inside the pill as on its left.
pub const PICTURE: f32 = HEIGHT * UI_SCALE - 6.;
const SIZE: f32 = 15.;
/// The × at its end, across.
const REMOVE: f32 = 22.;
/// Blocked's icon at a blocked contact's pill's left end, across.
const BAN: f32 = 15.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A contact's address: their name.
    Contact,
    /// An address no contact has: gray, the address.
    Unknown,
    /// Not an address at all: red, to fix before sending.
    Invalid,
    /// A blocked contact's address: red, their name after Blocked's icon; nothing's sent to them.
    Blocked,
}

/// The contact among `contacts` whose `address` is.
fn contact_of<'a>(address: &Address, contacts: &'a [Contact]) -> Option<&'a Contact> {
    contacts.iter().find(|contact| {
        (contact.addresses.iter()).any(|theirs| theirs.eq_ignore_ascii_case(&address.email))
    })
}

/// What a pill for `address` is, among `contacts`, and what it says: a contact's name (the name
/// it came with, or the address, if theirs has none); for no contact's, the address; for what
/// isn't an address, what was typed. The contact, if it's one's, with them.
pub fn label(address: &Address, contacts: &[Contact]) -> (Kind, String, Option<ContactId>) {
    if !address::is_valid(&address.email) {
        return (Kind::Invalid, address.email.clone(), None);
    }
    let contact = contact_of(address, contacts);
    let named = |name: &str| {
        let name = name.trim();
        (!name.is_empty()).then(|| name.to_string())
    };
    match contact {
        Some(contact) => (
            if contact.blocked {
                Kind::Blocked
            } else {
                Kind::Contact
            },
            named(&contact.name)
                .or_else(|| named(&address.name))
                .unwrap_or_else(|| address.email.clone()),
            Some(contact.id),
        ),
        None => (Kind::Unknown, address.email.clone(), None),
    }
}

/// What the mouse resting on a pill says, if it isn't a contact's: theirs shows their card.
pub fn tip(address: &Address, kind: Kind) -> Option<String> {
    match kind {
        Kind::Invalid => Some("Not an address: double-click to fix it".into()),
        Kind::Unknown => Some(format!("{}\nNo contact has this address", address.email)),
        Kind::Contact | Kind::Blocked => None,
    }
}

/// A pill as it's drawn.
pub struct Look {
    pub kind: Kind,
    pub label: String,
    pub address: String,
    /// Its contact, whose card shows as the mouse rests on it (a contact's, a blocked one's).
    pub contact: Option<ContactId>,
    /// What the mouse resting on it says, with no contact.
    pub tip: Option<String>,
    pub selected: bool,
    /// Its contact's picture (or face), at its left end: a contact's pill's.
    pub picture: Option<Arc<Image>>,
}

/// The pill `look`, logged as `pill A in FIELD`, its × as `remove A from FIELD` and its picture
/// as `picture on pill A in FIELD` (where they are, for the tests to click and look at). `down`
/// runs as it's pressed (a click selects it, a double-click edits it), `remove` as its × is.
pub fn render(
    field: &'static str,
    look: Look,
    down: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    remove: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    theme: &Theme,
) -> AnyElement {
    let Look {
        kind,
        label,
        address,
        contact,
        tip,
        selected,
        picture,
    } = look;
    let transparent = Hsla::transparent_black();
    let (background, border, width, text) = match (kind, selected) {
        (Kind::Invalid | Kind::Blocked, selected) => (
            theme.danger_background,
            if selected { theme.danger } else { transparent },
            1.5,
            theme.danger,
        ),
        (_, true) => (theme.pill, theme.accent, 1.5, theme.pill_text),
        (Kind::Contact, false) => (theme.sheet, theme.pill_line, 1., theme.text),
        (Kind::Unknown, false) => (theme.hover, theme.border, 1., theme.text),
    };
    let x_color = match (kind, selected) {
        (Kind::Invalid | Kind::Blocked, _) => theme.danger,
        (_, true) => theme.pill_text,
        _ => theme.secondary_text,
    };
    // Selected, a contact's shows which address of theirs it is: `Jana <jana@example.sk>`.
    let shown = if selected && kind == Kind::Contact && label != address {
        div()
            .flex()
            .items_center()
            .gap(px(5.))
            .child(div().child(label))
            .child(
                div()
                    .font_weight(FontWeight::NORMAL)
                    .opacity(0.75)
                    .child(format!("<{address}>")),
            )
    } else {
        div().child(label)
    };
    let shown = shown
        .min_w_0()
        .truncate()
        .when(kind == Kind::Invalid, |this| {
            this.text_decoration_1()
                .text_decoration_wavy()
                .text_decoration_color(theme.danger.opacity(0.7))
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
    // Blocked, Blocked's icon at its left end; nothing's sent to them.
    let ban = (kind == Kind::Blocked).then(|| icon("icons/ban.svg", BAN, theme.danger));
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
        .pl(px(match (&picture, &ban) {
            (Some(_), _) => 2.,
            (None, Some(_)) => 8.,
            (None, None) => 11.,
        }))
        .pr(px(3.))
        .rounded_full()
        .bg(background)
        .border(px(width))
        .border_color(border)
        .text_size(ui_px(SIZE))
        .font_weight(FontWeight::MEDIUM)
        .text_color(text)
        .cursor_default()
        .map(|pill| match (contact, tip) {
            (Some(contact), _) => {
                let of = crate::hover_card::Of::new(contact, address.clone());
                pill.on_hover(move |hovered: &bool, window, cx| {
                    crate::hover_card::over(of.clone(), *hovered, window, cx)
                })
            }
            (None, Some(tip)) => pill.tooltip(ui::tooltip_text(tip)),
            (None, None) => pill,
        })
        .on_mouse_down(MouseButton::Left, down)
        .children(picture)
        .children(ban)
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
            spam: false,
            first_seen_at: None,
            has_picture: false,
            me: false,
        }
    }

    #[test]
    fn a_pill_says_who_it_is_or_what_was_typed() {
        let contacts = [jana()];
        let label = |name: &str, email: &str| super::label(&Address::new(name, email), &contacts);
        assert_eq!(
            label("Jana", "JANA@praca.example"),
            (Kind::Contact, "Jana Nováková".into(), Some(contacts[0].id))
        );
        assert_eq!(
            label("Marek Veselý", "marek@vesely.sk"),
            (Kind::Unknown, "marek@vesely.sk".into(), None)
        );
        assert_eq!(
            label("", "maria@acme-design"),
            (Kind::Invalid, "maria@acme-design".into(), None)
        );
        // Blocked, she's still by name, in a pill of its own.
        let blocked = [Contact {
            blocked: true,
            ..jana()
        }];
        let address = Address::new("", "jana.novakova@zoznam.sk");
        assert_eq!(
            super::label(&address, &blocked),
            (Kind::Blocked, "Jana Nováková".into(), Some(blocked[0].id))
        );
    }

    #[test]
    fn a_contacts_pill_has_their_card_and_any_other_a_tip() {
        let jana = Address::new("", "jana@praca.example");
        assert_eq!(tip(&jana, Kind::Contact), None);
        assert_eq!(tip(&jana, Kind::Blocked), None);
        let marek = Address::new("", "marek@vesely.sk");
        assert_eq!(
            tip(&marek, Kind::Unknown).as_deref(),
            Some("marek@vesely.sk\nNo contact has this address")
        );
        assert!(tip(&marek, Kind::Invalid).unwrap().contains("double-click"));
    }
}
