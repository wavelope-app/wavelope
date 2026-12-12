//! A contact's card, heading their page (the main list in `ListMode::Contact`, their mail under
//! it): their picture, their name, the company they're with (if it's written on them) and their
//! addresses (the primary first; text to select and copy, read-only `TextField`s), what they are (known, a new sender, blocked), and where their mail
//! goes, Sort through or News, a switch. A new sender's has Approve and Block, a blocked one's
//! Approve, the band's buttons (`q`, `e`), on their newest message; every card has Edit (`i`:
//! `contact_editor.rs`).

use gpui::{
    AnyElement, ClickEvent, Context, Entity, Hsla, WeakEntity, Window, canvas, div, prelude::*, px,
};

use crate::LogErr;
use crate::keys::{ApproveSender, Block, EditContact};
use crate::layout;
use crate::mail;
use crate::mail_list::{MailList, SHEET_PADDING_X};
use crate::margin;
use crate::store::{Contact, ContactStatus, EmailId};
use crate::text_field::TextField;
use crate::theme::{self, Theme, UI_SCALE, theme, ui_px};
use crate::ui::{self, ButtonKind, icon};

const PADDING_Y: f32 = 26.;
const PICTURE: f32 = 88.;
const PICTURE_GAP: f32 = 24.;
const NAME_SIZE: f32 = 28. * UI_SCALE;
const NAME_LINE_HEIGHT: f32 = 36. * UI_SCALE;
const COMPANY_SIZE: f32 = 16. * UI_SCALE;
const COMPANY_LINE_HEIGHT: f32 = 26. * UI_SCALE;
const ADDRESS_SIZE: f32 = 15. * UI_SCALE;
const ADDRESS_LINE_HEIGHT: f32 = 22. * UI_SCALE;
const STATUS_GAP: f32 = 10.;
const STATUS_LINE_HEIGHT: f32 = 22. * UI_SCALE;
/// The rule between who they are and where their mail goes, and the room on each side of it.
const RULE_GAP: f32 = 20.;
/// The switch and the buttons: as tall as a button with its key (`ui::key_button`).
const CONTROLS_HEIGHT: f32 = 34. * UI_SCALE;
/// Under the card, before their mail's first date.
const BELOW: f32 = 26.;
/// Its corners: a card, not a sheet of paper.
const RADIUS: f32 = 12.;

/// How tall a contact's card's row is, the room under it too: taller with each address, and with
/// a company.
pub fn height(contact: &Contact) -> f32 {
    let lines = contact.addresses.len() as f32;
    let company = if has_company(contact) {
        COMPANY_LINE_HEIGHT
    } else {
        0.
    };
    let who =
        NAME_LINE_HEIGHT + company + lines * ADDRESS_LINE_HEIGHT + STATUS_GAP + STATUS_LINE_HEIGHT;
    2. * PADDING_Y + who.max(PICTURE) + 2. * RULE_GAP + 1. + CONTROLS_HEIGHT + BELOW
}

fn has_company(contact: &Contact) -> bool {
    !contact.company.trim().is_empty()
}

/// What a contact is, on their card: an icon, a word, and what it means.
fn status(contact: &Contact, theme: &Theme) -> (&'static str, &'static str, &'static str, Hsla) {
    match contact.status() {
        ContactStatus::Known => (
            "icons/check-bold.svg",
            "Known",
            "Their pictures and links load.",
            theme.success,
        ),
        ContactStatus::New => (
            "icons/user-round-search.svg",
            "New sender",
            "Nothing remote loads from their mail until you approve them.",
            theme.new_sender,
        ),
        ContactStatus::Blocked => (
            "icons/ban.svg",
            "Blocked",
            "Their mail goes to Blocked, and nothing remote loads from it.",
            theme.secondary_text,
        ),
    }
}

/// A contact's card: theirs as it was read last, its name and addresses in fields to select from.
pub struct ContactCard {
    contact: Contact,
    /// Their newest message: what Approve and Block act on, as the band's buttons do on the
    /// message open. None, nothing from them: no Approve or Block.
    newest: Option<EmailId>,
    /// The list whose page it heads, whose selection Approve and Block go to first.
    list: WeakEntity<MailList>,
    name: Entity<TextField>,
    company: Entity<TextField>,
    /// One for each of their addresses, the primary first.
    addresses: Vec<Entity<TextField>>,
}

impl ContactCard {
    pub fn new(
        contact: Contact,
        newest: Option<EmailId>,
        list: WeakEntity<MailList>,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| TextField::read_only(contact.shown_name(), cx));
        let company = cx.new(|cx| TextField::read_only(contact.company.trim(), cx));
        let mut card = Self {
            contact,
            newest,
            list,
            name,
            company,
            addresses: Vec::new(),
        };
        card.set(card.contact.clone(), newest, cx);
        card
    }

    /// Shows `contact` as they are now: the selection stays in a field whose text is the same.
    pub fn set(&mut self, contact: Contact, newest: Option<EmailId>, cx: &mut Context<Self>) {
        self.name.update(cx, |field, cx| {
            field.set_read_only_text(contact.shown_name(), cx)
        });
        self.company.update(cx, |field, cx| {
            field.set_read_only_text(contact.company.trim(), cx)
        });
        self.addresses.truncate(contact.addresses.len());
        for (index, address) in contact.addresses.iter().enumerate() {
            match self.addresses.get(index) {
                Some(field) => {
                    field.update(cx, |field, cx| field.set_read_only_text(address, cx));
                }
                None => {
                    let field = cx.new(|cx| TextField::read_only(address, cx));
                    self.addresses.push(field);
                }
            }
        }
        self.contact = contact;
        self.newest = newest;
        cx.notify();
    }
}

impl Render for ContactCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        render(self, cx)
    }
}

fn render(card: &ContactCard, cx: &mut Context<ContactCard>) -> AnyElement {
    let theme = &theme(cx).clone();
    let contact = &card.contact;
    let named = !contact.name.trim().is_empty();
    let (symbol, word, meaning, color) = status(contact, theme);
    // A field wraps: one too long for the card stays on its line, cut off.
    let name = div()
        .h(px(NAME_LINE_HEIGHT))
        .overflow_hidden()
        .text_size(px(NAME_SIZE))
        .line_height(px(NAME_LINE_HEIGHT))
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(theme.text)
        .when(!named, |this| this.font_family(theme::MONO))
        .relative()
        .child(card.name.clone())
        .child(start("name on the card".into()));
    // The company they're with, under their name, by a building.
    let company = has_company(contact).then(|| {
        div()
            .h(px(COMPANY_LINE_HEIGHT))
            .flex()
            .items_center()
            .gap(px(7.))
            .child(icon("icons/building-2.svg", 16., theme.secondary_text))
            .child(
                div()
                    .min_w_0()
                    .h(px(COMPANY_LINE_HEIGHT))
                    .overflow_hidden()
                    .text_size(px(COMPANY_SIZE))
                    .line_height(px(COMPANY_LINE_HEIGHT))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(theme.secondary_text)
                    .relative()
                    .child(card.company.clone())
                    .child(start("company on the card".into())),
            )
    });
    let several = contact.addresses.len() > 1;
    let addresses = card.addresses.iter().enumerate().map(|(index, address)| {
        div()
            .h(px(ADDRESS_LINE_HEIGHT))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .min_w_0()
                    .h(px(ADDRESS_LINE_HEIGHT))
                    .overflow_hidden()
                    .font_family(theme::MONO)
                    .text_size(px(ADDRESS_SIZE))
                    .line_height(px(ADDRESS_LINE_HEIGHT))
                    .text_color(theme.secondary_text)
                    .relative()
                    .child(address.clone())
                    .child(start(format!("address {index} on the card"))),
            )
            .when(several && index == 0, |this| {
                this.child(
                    div()
                        .flex_none()
                        .text_size(ui_px(12.))
                        .text_color(theme.placeholder)
                        .child("primary"),
                )
            })
    });
    let status_line = div()
        .mt(px(STATUS_GAP))
        .h(px(STATUS_LINE_HEIGHT))
        .flex()
        .items_center()
        .gap(px(7.))
        .text_size(ui_px(14.))
        .child(icon(symbol, 16., color))
        .child(
            div()
                .flex_none()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(color)
                .child(word),
        )
        .child(ui::name_dot(theme))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_color(theme.secondary_text)
                .child(meaning),
        );
    let who = div()
        .flex()
        .gap(px(PICTURE_GAP))
        .child(margin::picture_of(
            PICTURE,
            contact
                .has_picture
                .then(|| crate::avatars::of(contact.id, cx))
                .flatten(),
            theme,
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(name)
                .children(company)
                .children(addresses)
                .child(status_line),
        );
    let rule = div().my(px(RULE_GAP)).h(px(1.)).bg(theme.separator);
    let controls = div()
        .h(px(CONTROLS_HEIGHT))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(where_mail_goes(contact, cx))
        .child(buttons(card, cx));
    div()
        .pb(px(BELOW))
        .child(
            div()
                .px(px(SHEET_PADDING_X))
                .py(px(PADDING_Y))
                .rounded(px(RADIUS))
                .bg(theme.sheet)
                .shadow(theme::card_shadow(theme))
                .child(who)
                .child(rule)
                .child(controls),
        )
        .into_any_element()
}

/// "Their mail goes to", and the switch: Sort through (the inbox) or News; blocked, Blocked.
fn where_mail_goes(contact: &Contact, cx: &mut Context<ContactCard>) -> AnyElement {
    let theme = &theme(cx).clone();
    let label = div()
        .flex_none()
        .text_size(ui_px(15.))
        .text_color(theme.secondary_text)
        .child("Their mail goes to");
    if contact.blocked {
        return div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(label)
            .child(
                div()
                    .text_size(ui_px(15.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Blocked"),
            )
            .into_any_element();
    }
    let segment = |news: bool, cx: &mut Context<ContactCard>| {
        let on = contact.news == news;
        let (name, code, fill, text) = if news {
            (
                "News",
                "news",
                theme.labels.newsletter,
                theme.labels.newsletter_text,
            )
        } else {
            (
                "Sort through",
                "sort through",
                theme.sort_through.front,
                theme.sort_through.text,
            )
        };
        let hover = theme.hover;
        let contact = contact.clone();
        div()
            .id(code)
            .relative()
            .h_full()
            .px(px(14.))
            .flex()
            .items_center()
            .rounded_full()
            .text_size(ui_px(14.))
            .font_weight(gpui::FontWeight::MEDIUM)
            .map(|this| {
                if on {
                    this.bg(fill).text_color(text)
                } else {
                    this.text_color(theme.secondary_text)
                        .cursor_pointer()
                        .hover(move |style| style.bg(hover))
                }
            })
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                let result =
                    mail::mail(cx).update(cx, |mail, cx| mail.set_contact_news(&contact, news, cx));
                result.log_err("move a contact's mail");
            }))
            .child(name)
            // Where it is, for the tests to click: `news switch`, `sort through switch`.
            .child(position(format!("{code} switch")))
    };
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(label)
        .child(
            div()
                .h(ui_px(32.))
                .p(px(3.))
                .flex()
                .rounded_full()
                .border_1()
                .border_color(theme.border)
                .child(segment(false, cx))
                .child(segment(true, cx)),
        )
        .into_any_element()
}

/// Edit (`i`); a new sender's Approve and Block, a blocked one's Approve: on their newest
/// message, as the band's are on the message open (`q`, `e`), selected first.
fn buttons(card: &ContactCard, cx: &mut Context<ContactCard>) -> AnyElement {
    let theme = &theme(cx).clone();
    let contact = &card.contact;
    let edit = ui::key_button("edit contact", "Edit", "I", ButtonKind::Plain, theme)
        .relative()
        .on_click(|_: &ClickEvent, window, cx| window.dispatch_action(Box::new(EditContact), cx))
        .child(position("edit contact button".into()));
    let row = div().flex().gap(px(8.)).child(edit);
    let Some(newest) = card
        .newest
        .filter(|_| contact.status() != ContactStatus::Known)
    else {
        return row.into_any_element();
    };
    let list = card.list.clone();
    let button = |id: &'static str, label, key, kind, block: bool| {
        let list = list.clone();
        ui::key_button(id, label, key, kind, theme)
            .relative()
            .on_click(move |_: &ClickEvent, window, cx| {
                list.update(cx, |list, cx| list.select(newest, cx)).ok();
                if block {
                    window.dispatch_action(Box::new(Block), cx);
                } else {
                    window.dispatch_action(Box::new(ApproveSender), cx);
                }
            })
            .child(position(format!("{id} button")))
    };
    let approve = button("approve contact", "Approve", "Q", ButtonKind::Plain, false);
    // Blocked, Approve lets them in (as the band has it).
    let block =
        (!contact.blocked).then(|| button("block contact", "Block", "E", ButtonKind::Danger, true));
    row.child(approve).children(block).into_any_element()
}

/// Logs where the text of what it's in starts (its left, half way down), for the tests to drag
/// across it from there: `name on the card`, `address N on the card`.
fn start(what: String) -> impl IntoElement {
    canvas(
        move |bounds, _, _| {
            let at = gpui::point(bounds.left() + px(2.), bounds.center().y);
            layout::log_position(what, at)
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Logs where what it's in is (its middle), for the tests to click.
fn position(what: String) -> impl IntoElement {
    canvas(
        move |bounds, _, _| layout::log_position(what, bounds.center()),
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

    #[test]
    fn a_card_is_taller_with_each_address_but_never_shorter_than_its_picture() {
        let mut contact = Contact {
            id: ContactId(1),
            name: "Jana".into(),
            company: String::new(),
            addresses: vec!["jana@example.sk".into()],
            approved: true,
            news: false,
            blocked: false,
            first_seen_at: None,
            has_picture: false,
        };
        let one = height(&contact);
        contact.addresses.push("jana@work.example".into());
        let two = height(&contact);
        assert!((two - one - ADDRESS_LINE_HEIGHT).abs() < 0.01);
        contact.addresses.clear();
        assert!(height(&contact) >= 2. * PADDING_Y + PICTURE);
    }
}
