//! A contact's card: their picture, their name, the company they're with (if it's written on
//! them) and their addresses (in their order; text to select and copy, read-only
//! `TextField`s), what they are (known, a new sender, blocked), the language mail to them starts
//! in, and where their mail goes, the Inbox or News, a switch; Edit (`contact_editor.rs`). Mine
//! (`Contact::me`) says it's me, and has my signatures in place of the switch and the language.
//!
//! It heads their page (`Kind::Page`: the main list in `ListMode::Contact`, their mail under it),
//! where a new sender's has Approve and Block too, a blocked one's Approve: `q` and `e` there,
//! which move them to Approved or Blocked, the card folding onto their picture as it flies to the
//! drawer (`Root::move_contacts`, `flight::card`); Edit is `i`. A narrower one shows over a page
//! as the mouse rests on their name, picture or address (`Kind::Hover`, `hover_card.rs`), with the
//! one address that's of (a message's sender's, a recipient's) and not their others, its Edit
//! opening the editor on their page in the main window.

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Entity, Hsla, Pixels, SharedString, Window,
    canvas, div, point, prelude::*, px, size,
};

use crate::LogErr;
use crate::confirm::{self, About};
use crate::keys::{ApproveSender, Block, EditContact};
use crate::languages;
use crate::layout;
use crate::mail;
use crate::mail_list::SHEET_PADDING_X;
use crate::margin;
use crate::spelling::{self, Language};
use crate::store::{Contact, ContactStatus, Store};
use crate::text_field::TextField;
use crate::theme::{self, Theme, UI_SCALE, theme, ui_px};
use crate::ui::{self, ButtonKind, icon};

/// A card's measures: the page's, or the narrower one over a page.
struct Measures {
    padding_x: f32,
    padding_y: f32,
    picture: f32,
    picture_gap: f32,
    name_size: f32,
    name_line_height: f32,
    company_size: f32,
    company_line_height: f32,
    address_size: f32,
    address_line_height: f32,
    status_gap: f32,
    status_size: f32,
    status_line_height: f32,
    /// The rule between who they are and where their mail goes, and the room on each side of it.
    rule_gap: f32,
    switch_size: f32,
}

/// My signatures on my page's card: the room over them, a line of each, and between them.
const SIGNATURES_TOP: f32 = 14.;
const SIGNATURE_SIZE: f32 = 15. * UI_SCALE;
const SIGNATURE_LINE_HEIGHT: f32 = 22. * UI_SCALE;
const SIGNATURE_GAP: f32 = 12.;
/// A signature's language, beside it, this wide.
const SIGNATURE_LANGUAGE: f32 = 120.;

const PAGE: Measures = Measures {
    padding_x: SHEET_PADDING_X,
    padding_y: 26.,
    picture: 88.,
    picture_gap: 24.,
    name_size: 28. * UI_SCALE,
    name_line_height: 36. * UI_SCALE,
    company_size: 16. * UI_SCALE,
    company_line_height: 26. * UI_SCALE,
    address_size: 15. * UI_SCALE,
    address_line_height: 22. * UI_SCALE,
    status_gap: 10.,
    status_size: 14. * UI_SCALE,
    status_line_height: 22. * UI_SCALE,
    rule_gap: 20.,
    switch_size: 14. * UI_SCALE,
};

const HOVER: Measures = Measures {
    padding_x: 20.,
    padding_y: 18.,
    picture: 56.,
    picture_gap: 16.,
    name_size: 19. * UI_SCALE,
    name_line_height: 26. * UI_SCALE,
    company_size: 14. * UI_SCALE,
    company_line_height: 21. * UI_SCALE,
    address_size: 13.5 * UI_SCALE,
    address_line_height: 20. * UI_SCALE,
    status_gap: 6.,
    status_size: 13. * UI_SCALE,
    status_line_height: 20. * UI_SCALE,
    rule_gap: 14.,
    switch_size: 13. * UI_SCALE,
};

/// The card over a page: this wide.
pub const HOVER_WIDTH: f32 = 400.;
/// The page's switch and buttons: as tall as a button with its key (`ui::key_button`).
const CONTROLS_HEIGHT: f32 = 34. * UI_SCALE;
/// Under the page's card, before their mail's first date.
const BELOW: f32 = 26.;
/// Its corners: a card, not a sheet of paper.
pub const RADIUS: f32 = 12.;
/// Their picture on their page's card.
pub const PICTURE: f32 = PAGE.picture;

/// Where their picture is on their page's card, from its top left corner.
pub fn picture_bounds() -> Bounds<Pixels> {
    Bounds::new(
        point(px(PAGE.padding_x), px(PAGE.padding_y)),
        size(px(PAGE.picture), px(PAGE.picture)),
    )
}

/// How tall a contact's card is on their page (`height`, but the room under it).
pub fn sheet_height(contact: &Contact, signatures: &[(Language, String)]) -> f32 {
    height(contact, signatures) - BELOW
}

/// How tall a contact's card's row is on their page, the room under it too: taller with each
/// address, and with a company; mine, with each line of my `signatures`.
pub fn height(contact: &Contact, signatures: &[(Language, String)]) -> f32 {
    let lines = contact.addresses.len() as f32;
    let company = if has_company(contact) {
        PAGE.company_line_height
    } else {
        0.
    };
    // Anyone else's, the language mail to them starts in, under what they are.
    let language = if contact.me {
        0.
    } else {
        PAGE.status_line_height
    };
    let who = PAGE.name_line_height
        + company
        + lines * PAGE.address_line_height
        + PAGE.status_gap
        + PAGE.status_line_height
        + language;
    let signatures = if contact.me {
        signatures_height(signatures)
    } else {
        0.
    };
    2. * PAGE.padding_y
        + who.max(PAGE.picture)
        + 2. * PAGE.rule_gap
        + 1.
        + CONTROLS_HEIGHT
        + signatures
        + BELOW
}

/// A signature's lines as the card shows them: an empty one, a line saying there's none.
fn signature_lines(signature: &str) -> Vec<&str> {
    match signature.trim_end() {
        "" => vec![""],
        text => text.lines().collect(),
    }
}

/// How tall my signatures are on my card, under the line that heads them.
fn signatures_height(signatures: &[(Language, String)]) -> f32 {
    if signatures.is_empty() {
        return 0.;
    }
    let lines: usize = (signatures.iter())
        .map(|(_, signature)| signature_lines(signature).len())
        .sum();
    SIGNATURES_TOP
        + lines as f32 * SIGNATURE_LINE_HEIGHT
        + (signatures.len() - 1) as f32 * SIGNATURE_GAP
}

fn has_company(contact: &Contact) -> bool {
    !contact.company.trim().is_empty()
}

/// What a contact is, on their card: an icon, a word, and what it means.
fn status(contact: &Contact, theme: &Theme) -> (&'static str, &'static str, &'static str, Hsla) {
    if contact.me {
        return (
            "icons/user-round.svg",
            "Me",
            "Your mail is sent from your first address.",
            theme.accent,
        );
    }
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
        ContactStatus::Spammer => (
            "icons/shield-alert.svg",
            "Spammer",
            "Their mail goes to Spam, and nothing remote loads from it.",
            theme.danger,
        ),
    }
}

/// Where a card is.
pub enum Kind {
    /// Heading their page, with Approve and Block (`q`, `e`): all their addresses.
    Page,
    /// Over a page, as the mouse rests on them: `address` alone, the one what's under the mouse
    /// is of (a message's sender's, a recipient's, a pill's).
    Hover { address: SharedString },
}

impl Kind {
    /// Which of `contact`'s addresses a card of this kind shows: all of them on their page, in
    /// their order; over a page the one it's for, as they have it (its case), and as it was
    /// given if they don't (no longer) have it.
    fn addresses<'a>(&'a self, contact: &'a Contact) -> Vec<&'a str> {
        match self {
            Kind::Page => contact.addresses.iter().map(String::as_str).collect(),
            Kind::Hover { address } => {
                let theirs = (contact.addresses.iter())
                    .find(|theirs| theirs.eq_ignore_ascii_case(address))
                    .map_or(address.as_ref(), String::as_str);
                vec![theirs]
            }
        }
    }
}

/// A contact's card: theirs as it was read last, its name and addresses in fields to select from.
pub struct ContactCard {
    kind: Kind,
    contact: Contact,
    name: Entity<TextField>,
    company: Entity<TextField>,
    /// One for each of their addresses shown (`Kind::addresses`), in their order.
    addresses: Vec<Entity<TextField>>,
    /// Mine, on my page: my signatures, in `Language::ALL`'s order.
    signatures: Vec<(Language, String)>,
    /// Anyone else's: the language mail to them starts in, and where that comes from
    /// (`languages::source`).
    language: Option<(Language, String)>,
}

impl ContactCard {
    /// The card heading their page.
    pub fn page(contact: Contact, cx: &mut Context<Self>) -> Self {
        Self::new(Kind::Page, contact, cx)
    }

    /// The narrower card over a page, with `address` alone: the one of theirs it's for.
    pub fn hover(contact: Contact, address: SharedString, cx: &mut Context<Self>) -> Self {
        Self::new(Kind::Hover { address }, contact, cx)
    }

    fn new(kind: Kind, contact: Contact, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| TextField::read_only(contact.shown_name(), cx));
        let company = cx.new(|cx| TextField::read_only(contact.company.trim(), cx));
        let mut card = Self {
            kind,
            contact,
            name,
            company,
            addresses: Vec::new(),
            signatures: Vec::new(),
            language: None,
        };
        card.set(card.contact.clone(), cx);
        card
    }

    /// Shows `contact` as they are now: the selection stays in a field whose text is the same.
    pub fn set(&mut self, contact: Contact, cx: &mut Context<Self>) {
        self.name.update(cx, |field, cx| {
            field.set_read_only_text(contact.shown_name(), cx)
        });
        self.company.update(cx, |field, cx| {
            field.set_read_only_text(contact.company.trim(), cx)
        });
        let addresses = self.kind.addresses(&contact);
        self.addresses.truncate(addresses.len());
        for (index, &address) in addresses.iter().enumerate() {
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
        let store = cx.global::<Store>();
        self.signatures = match (&self.kind, contact.me) {
            (Kind::Page, true) => store
                .signatures()
                .log_err("read the signatures")
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        self.language = (!contact.me).then(|| {
            let rule = (store.contact_language(&contact))
                .log_err("read the contact's language")
                .flatten();
            let language =
                (rule.as_ref()).map_or_else(|| spelling::default_language(cx), |r| r.language);
            (language, languages::source(rule.as_ref()))
        });
        self.contact = contact;
        cx.notify();
    }

    fn hovering(&self) -> bool {
        matches!(self.kind, Kind::Hover { .. })
    }

    fn measures(&self) -> &'static Measures {
        if self.hovering() { &HOVER } else { &PAGE }
    }

    /// What a part of it is called where it's logged (`layout::log_position`), for the tests:
    /// `name on the card`, or over a page `name on the hover card`.
    fn spot(&self, page: &str, hover: &str) -> String {
        if self.hovering() {
            format!("{hover} on the hover card")
        } else {
            page.to_string()
        }
    }
}

impl Render for ContactCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        render(self, cx)
    }
}

/// The theme a card is drawn with: the line across it, what's under the mouse, the outline of its
/// switch and buttons and its shadow in its blue (`Theme::contact_card`); its buttons still a
/// sheet's white.
pub fn on_card(theme: &Theme) -> Theme {
    Theme {
        separator: theme.contact_card_rule,
        hover: theme.contact_card_hover,
        border: theme.contact_card_button_edge,
        sheet_shadow: theme.contact_card_shadow,
        ..theme.clone()
    }
}

/// Who they are, on both cards: their picture, and beside it their name, company and addresses,
/// where their mail goes and the language mail to them starts in.
fn who(card: &ContactCard, theme: &Theme, cx: &App) -> AnyElement {
    let contact = &card.contact;
    let size = card.measures();
    // A field wraps: one too long for the card stays on its line, cut off.
    let name = div()
        .h(px(size.name_line_height))
        .overflow_hidden()
        .text_size(px(size.name_size))
        .line_height(px(size.name_line_height))
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(theme.text)
        .relative()
        .child(card.name.clone())
        .child(start(card.spot("name on the card", "name")));
    // The company they're with, under their name, by a building.
    let company = has_company(contact).then(|| {
        div()
            .h(px(size.company_line_height))
            .flex()
            .items_center()
            .gap(px(7.))
            .child(icon(
                "icons/building-2.svg",
                size.company_size,
                theme.secondary_text,
            ))
            .child(
                div()
                    .min_w_0()
                    .h(px(size.company_line_height))
                    .overflow_hidden()
                    .text_size(px(size.company_size))
                    .line_height(px(size.company_line_height))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(theme.secondary_text)
                    .relative()
                    .child(card.company.clone())
                    .child(start(card.spot("company on the card", "company"))),
            )
    });
    let addresses = card.addresses.iter().enumerate().map(|(index, address)| {
        div()
            .h(px(size.address_line_height))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .min_w_0()
                    .h(px(size.address_line_height))
                    .overflow_hidden()
                    .text_size(px(size.address_size))
                    .line_height(px(size.address_line_height))
                    .text_color(theme.secondary_text)
                    .relative()
                    .child(address.clone())
                    .child(start(card.spot(
                        &format!("address {index} on the card"),
                        &format!("address {index}"),
                    ))),
            )
    });
    let picture = margin::picture_of(size.picture, crate::avatars::of(contact.id, cx), theme);
    let picture = if card.hovering() {
        // Over a page, their picture opens their page.
        let id = contact.id;
        div()
            .id("picture on the hover card")
            .relative()
            .flex_none()
            .cursor_pointer()
            .on_click(move |_: &ClickEvent, _, cx| {
                crate::hover_card::hide_all(cx);
                crate::root::show_contact_in_main_window(id, cx);
            })
            .child(picture)
            .child(position("picture on the hover card".to_string()))
            .into_any_element()
    } else {
        picture.into_any_element()
    };
    div()
        .flex()
        .gap(px(size.picture_gap))
        .child(picture)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(name)
                .children(company)
                .children(addresses)
                .child(status_line(card, theme))
                .children(language_line(card, theme)),
        )
        .into_any_element()
}

/// Where their mail goes, and on their page what that means (over a page, no room for it).
fn status_line(card: &ContactCard, theme: &Theme) -> impl IntoElement {
    let size = card.measures();
    let (symbol, word, meaning, color) = status(&card.contact, theme);
    div()
        .mt(px(size.status_gap))
        .h(px(size.status_line_height))
        .flex()
        .items_center()
        .gap(px(7.))
        .text_size(px(size.status_size))
        .child(icon(symbol, size.status_size + 2., color))
        .child(
            div()
                .flex_none()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(color)
                .child(word),
        )
        .when(!card.hovering(), |this| {
            this.child(ui::name_dot(theme)).child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.secondary_text)
                    .child(meaning),
            )
        })
}

/// Anyone else's, the language mail to them starts in, and on their page where that's from.
fn language_line(card: &ContactCard, theme: &Theme) -> Option<impl IntoElement> {
    let size = card.measures();
    card.language.as_ref().map(|(language, source)| {
        div()
            .h(px(size.status_line_height))
            .flex()
            .items_center()
            .gap(px(7.))
            .text_size(px(size.status_size))
            .child(icon(
                "icons/languages.svg",
                size.status_size + 1.,
                theme.secondary_text,
            ))
            .child(
                div()
                    .flex_none()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(theme.text)
                    .child(language.label())
                    .child(position(card.spot("language on the card", "language"))),
            )
            .when(!card.hovering(), |this| {
                this.child(ui::name_dot(theme)).child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(theme.secondary_text)
                        .child(SharedString::from(source.clone())),
                )
            })
    })
}

fn render(card: &ContactCard, cx: &mut Context<ContactCard>) -> AnyElement {
    let theme = &on_card(theme(cx));
    let contact = &card.contact;
    let size = card.measures();
    let hovering = card.hovering();
    let rule = div().my(px(size.rule_gap)).h(px(1.)).bg(theme.separator);
    let sheet = div()
        .px(px(size.padding_x))
        .py(px(size.padding_y))
        .rounded(px(RADIUS))
        .bg(theme.contact_card)
        .child(who(card, theme, cx))
        .child(rule);
    if hovering && contact.me {
        // Mine: no switch, my mail goes nowhere.
        return sheet
            .w(px(HOVER_WIDTH))
            .shadow(theme::sheet_shadow(theme))
            .child(div().flex().justify_end().child(hover_edit(card, theme)))
            .into_any_element();
    }
    if hovering {
        // The switch under what it's for, and Edit beside it: no room for both on a line.
        let controls = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(switch(card, cx))
            .child(hover_edit(card, theme));
        return sheet
            .w(px(HOVER_WIDTH))
            .shadow(theme::sheet_shadow(theme))
            .child(
                div()
                    .mb(px(8.))
                    .text_size(ui_px(12.))
                    .text_color(theme.secondary_text)
                    .child("Their mail goes to"),
            )
            .child(controls)
            .into_any_element();
    }
    // Mine, my signatures under the line, in place of where my mail goes.
    let (heading, signatures) = if contact.me {
        let heading = div()
            .flex_none()
            .text_size(ui_px(15.))
            .text_color(theme.secondary_text)
            .child("Signatures, under each message in its language")
            .into_any_element();
        (heading, Some(render_signatures(&card.signatures, theme)))
    } else {
        let heading = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .flex_none()
                    .text_size(ui_px(15.))
                    .text_color(theme.secondary_text)
                    .child("Their mail goes to"),
            )
            .child(switch(card, cx))
            .into_any_element();
        (heading, None)
    };
    let controls = div()
        .h(px(CONTROLS_HEIGHT))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(heading)
        .child(buttons(card, cx));
    div()
        .pb(px(BELOW))
        .child(
            sheet
                .relative()
                .shadow(theme::card_shadow(theme))
                .child(controls)
                .children(signatures)
                .child(confirm::mark(About::Contact(contact.id))),
        )
        .into_any_element()
}

/// My signatures, on my card: each language's name, and beside it its signature's lines, or
/// that there's none.
fn render_signatures(signatures: &[(Language, String)], theme: &Theme) -> AnyElement {
    div()
        .mt(px(SIGNATURES_TOP))
        .flex()
        .flex_col()
        .gap(px(SIGNATURE_GAP))
        .children(signatures.iter().map(|(language, signature)| {
            let lines = signature_lines(signature);
            let none = signature.trim().is_empty();
            div()
                .flex()
                .text_size(px(SIGNATURE_SIZE))
                .line_height(px(SIGNATURE_LINE_HEIGHT))
                .child(
                    div()
                        .flex_none()
                        .w(px(SIGNATURE_LANGUAGE))
                        .text_color(theme.secondary_text)
                        .child(language.label()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .relative()
                        .text_color(if none { theme.placeholder } else { theme.text })
                        .children(lines.into_iter().map(|line| {
                            div()
                                .h(px(SIGNATURE_LINE_HEIGHT))
                                .truncate()
                                .child(SharedString::from(match none {
                                    true => "No signature".to_string(),
                                    false => line.to_string(),
                                }))
                        }))
                        .child(position(format!(
                            "{} signature on the card",
                            language.code()
                        ))),
                )
        }))
        .into_any_element()
}

/// Where their mail goes: the Inbox (Sort through) or News, a switch; blocked, Blocked.
fn switch(card: &ContactCard, cx: &mut Context<ContactCard>) -> AnyElement {
    let theme = &on_card(theme(cx));
    let contact = &card.contact;
    let size = card.measures();
    if contact.blocked {
        return div()
            .text_size(px(size.switch_size + 1.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child("Blocked")
            .into_any_element();
    }
    let segment = |news: bool, cx: &mut Context<ContactCard>| {
        let on = contact.news == news;
        let (name, code, fill, text) = if news {
            ("News", "news", theme.news, theme.news_text)
        } else {
            (
                "Inbox",
                "inbox",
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
            .px(px(if card.hovering() { 12. } else { 14. }))
            .flex()
            .items_center()
            .rounded_full()
            .text_size(px(size.switch_size))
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
            // Where it is, for the tests to click: `news switch`, `inbox switch` (`… on
            // the hover card`).
            .child(position(
                card.spot(&format!("{code} switch"), &format!("{code} switch")),
            ))
    };
    div()
        .flex_none()
        .h(px(if card.hovering() { 30. } else { 32. } * UI_SCALE))
        .p(px(3.))
        .flex()
        .rounded_full()
        .border_1()
        .border_color(theme.border)
        .child(segment(false, cx))
        .child(segment(true, cx))
        .into_any_element()
}

/// The card's Edit over a page: their page in the main window, the editor over it.
fn hover_edit(card: &ContactCard, theme: &Theme) -> AnyElement {
    let id = card.contact.id;
    let hover = theme.hover;
    div()
        .id("edit on the hover card")
        .relative()
        .flex_none()
        .h(ui_px(30.))
        .px(px(12.))
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded(px(9.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.sheet)
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .text_size(ui_px(14.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(theme.text)
        .child(icon("icons/square-pen.svg", 14., theme.icon))
        .child("Edit")
        .on_click(move |_: &ClickEvent, _, cx| {
            crate::hover_card::hide_all(cx);
            crate::root::edit_contact_in_main_window(id, cx);
        })
        .child(position(card.spot("edit contact button", "edit button")))
        .into_any_element()
}

/// Edit (`i`); a new sender's (or spammer's) Approve and Block, a blocked one's Approve: `q` and
/// `e` on their page, which move them to Approved or Blocked (`Root::move_contacts`), their mail
/// with them.
fn buttons(card: &ContactCard, cx: &mut Context<ContactCard>) -> AnyElement {
    let theme = &on_card(theme(cx));
    let contact = &card.contact;
    let edit = ui::key_button("edit contact", "Edit", "I", ButtonKind::Plain, theme)
        .relative()
        .on_click(|_: &ClickEvent, window, cx| window.dispatch_action(Box::new(EditContact), cx))
        .child(position("edit contact button".into()));
    let row = div().flex().gap(px(8.)).child(edit);
    if contact.status() == ContactStatus::Known || card.hovering() {
        return row.into_any_element();
    }
    let button = |id: &'static str, label, key, kind, block: bool| {
        ui::key_button(id, label, key, kind, theme)
            .relative()
            .on_click(move |_: &ClickEvent, window, cx| {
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
            let at = gpui::point(bounds.left() + px(1.), bounds.center().y);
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
    fn a_card_is_taller_with_each_address_and_a_company_but_never_shorter_than_its_picture() {
        let mut contact = Contact {
            id: ContactId(1),
            name: "Jana".into(),
            company: String::new(),
            addresses: vec!["jana@example.sk".into()],
            approved: true,
            news: false,
            blocked: false,
            spam: false,
            first_seen_at: None,
            has_picture: false,
            me: false,
        };
        let one = height(&contact, &[]);
        contact.addresses.push("jana@work.example".into());
        let two = height(&contact, &[]);
        assert!((two - one - PAGE.address_line_height).abs() < 0.01);
        contact.company = "Acme".into();
        let three = height(&contact, &[]);
        assert!((three - two - PAGE.company_line_height).abs() < 0.01);
        contact.addresses.clear();
        contact.company.clear();
        assert!(height(&contact, &[]) >= 2. * PAGE.padding_y + PAGE.picture);
    }

    #[test]
    fn their_page_shows_all_their_addresses_and_their_card_over_a_page_the_one_it_is_for() {
        let jana = Contact {
            id: ContactId(1),
            name: "Jana".into(),
            company: String::new(),
            addresses: vec!["jana@example.sk".into(), "Jana@Work.example".into()],
            approved: true,
            news: false,
            blocked: false,
            spam: false,
            first_seen_at: None,
            has_picture: false,
            me: false,
        };
        let hover = |address: &'static str| Kind::Hover {
            address: address.into(),
        };
        assert_eq!(
            Kind::Page.addresses(&jana),
            ["jana@example.sk", "Jana@Work.example"]
        );
        assert_eq!(
            hover("jana@example.sk").addresses(&jana),
            ["jana@example.sk"]
        );
        // As she has it, whatever the message wrote; one she no longer has, as it was given.
        assert_eq!(
            hover("jana@work.example").addresses(&jana),
            ["Jana@Work.example"]
        );
        assert_eq!(
            hover("jana@old.example").addresses(&jana),
            ["jana@old.example"]
        );
    }

    #[test]
    fn my_card_has_no_language_and_is_taller_with_each_line_of_my_signatures() {
        let mut me = Contact {
            id: ContactId(1),
            name: "Me".into(),
            company: String::new(),
            addresses: vec!["me@example.com".into(), "me@work.example".into()],
            approved: true,
            news: false,
            blocked: false,
            spam: false,
            first_seen_at: None,
            has_picture: false,
            me: false,
        };
        let theirs = height(&me, &[]);
        me.me = true;
        let mine = height(&me, &[]);
        assert!((theirs - mine - PAGE.status_line_height).abs() < 0.01);
        let signatures = [
            (Language::EnglishUs, "Best regards,\nMe\n".to_string()),
            (Language::Slovak, String::new()),
        ];
        // Two lines and one saying there's none, a gap between them.
        let signed = height(&me, &signatures);
        let lines = 3. * SIGNATURE_LINE_HEIGHT + SIGNATURE_GAP + SIGNATURES_TOP;
        assert!((signed - mine - lines).abs() < 0.01);
        assert_eq!(signature_lines(" \n"), [""]);
    }
}
