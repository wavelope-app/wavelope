//! The drawers along the bottom of a tab's pages, over the mail (`references/inbox-mist.html`,
//! "Mist"). The Inbox's: the archive (white), Sort through (the inbox, yellow) and Get back to
//! (red), each with its name, as their keys are along the keyboard (`a`, `s`, `d`); then Spam,
//! Blocked and the Trash, as white as the archive, each with only an icon (a shield, a ban, a bin)
//! and its key. All of them are as far apart, the archive as wide as those three together
//! (balancing them at the other end of the row), Sort through and Get back to sharing the rest.
//! Writings': Sent and Drafts, as white as the archive, sharing the row, with no key (none moves
//! mail into them). They're over every page of their tab's with mail, so a message goes into one
//! from there (`references/drawers-empty.html`): the drawers' lists, search results (the
//! Inbox's), and a message's page from any of them; Writings' over a message being written on a
//! page of its own; not while a reply's being written at the bottom of a thread. News has none.
//! Contacts' are its groups, Approved, New senders and Blocked, as white, sharing the row: over
//! the index, a contact's page and a message opened from it.
//!
//! They're level, in their full color, a little shadow under each ("Level"), but on a drawer's
//! list, where that drawer is pulled out: taller, a shadow under it on the page; and on a
//! message's page, where the drawer it's in is (a thread's newest message in one:
//! `EmailView::drawer`), wherever it was opened from (under Writings, Sent, where it was opened
//! from; in Contacts, the group the index shows, or the contact's on their page). The others stay
//! as they are anywhere else, nothing darkened. On each, its name, how
//! many messages it holds, read or not (a check when it's empty; only Sort through's and Get
//! back to's: `Mailbox::counted`), and on the Inbox's, on its right, the key that moves the
//! selected message into it, in a keycap as wide on every one. A click opens it (Tab and ⇧Tab go
//! from one to the next too). Empty, Sort through and Get back to are in the page's own color, a
//! hairline round them, and only their check is green (`references/drawers-empty.html`, Empty);
//! the others look like that always, white (dark in the dark).
//!
//! They stand in a mist, the page's own color thickening from nothing at its top: the list fades
//! into it as it scrolls under them, and stops there for the mouse but for scrolling.

use gpui::{
    AnyElement, App, Bounds, BoxShadow, ClickEvent, Context, MouseButton, Pixels, canvas, div,
    linear_color_stop, linear_gradient, point, prelude::*, px,
};

use std::cell::Cell;

use super::{Anchor, Page, Root};
use crate::debug_log;
use crate::format;
use crate::layout;
use crate::navigation::{Drawer, Tab};
use crate::store::{Contact, Mailbox};
use crate::theme::{Theme, UI_SCALE, ui_px};
use crate::ui::{self, icon};

/// The row of drawers: as tall as the open one, this far in from the page's sides and up from its
/// bottom, this far apart.
const ROW_HEIGHT: f32 = 45.;
const SIDE: f32 = 14.;
const BOTTOM: f32 = 10.;
const GAP: f32 = 8.;
/// How much lower (and shorter) a drawer level is than one pulled out.
const LEVEL: f32 = 5.;
/// How far up from the page's bottom edge the drawers' row reaches (the one pulled out).
pub(super) const ROW_TOP: f32 = BOTTOM + ROW_HEIGHT;
/// How much a drawer swallowing an envelope comes out, at most (`flight::gulp_scale`'s growth,
/// 0.26 at most, times this): about as far as from level to pulled out.
const GULP_PULL: f32 = 20.;
/// The mist is clear at its top, and as thick as it gets from this far down it on.
const MIST_THICK_FROM: f32 = 0.6;
const MIST_THICKNESS: f32 = 0.94;
/// In a drawer: its edge, the room inside it on the left (before its name, or its icon) and on the
/// right, between what's in it, and its icon.
const EDGE: f32 = 1.;
const NAME_LEFT: f32 = 17.;
const ICON_LEFT: f32 = 13.;
const RIGHT: f32 = 8.;
const INSIDE_GAP: f32 = 9.;
const ICON: f32 = 18.;
/// A keycap, in the interface's scale: square, as wide on every drawer, with room for the widest
/// key (⌫).
const KEYCAP_WIDTH: f32 = 22.;

/// How wide Spam's, Blocked's and the Trash's drawers are: their icon and keycap, and the room
/// around them.
fn icon_drawer_width() -> f32 {
    2. * EDGE + ICON_LEFT + ICON + INSIDE_GAP + KEYCAP_WIDTH * UI_SCALE + RIGHT
}

/// How wide the archive's drawer is: as the ones with an icon together, from Spam's left side to
/// the Trash's right, so it balances them at the other end of the row.
fn archive_width() -> f32 {
    let icons = Mailbox::DRAWERS
        .iter()
        .filter(|mailbox| !mailbox.named_drawer())
        .count() as f32;
    icons * icon_drawer_width() + (icons - 1.) * GAP
}

/// The key that moves a message into the drawer, left to right on the keyboard as the Inbox's
/// drawers are along the page (with ⇧, it opens the drawer: `keys.rs`). None moves mail into
/// Writings'.
fn key(mailbox: Mailbox) -> Option<&'static str> {
    match mailbox {
        Mailbox::Archive => Some("A"),
        Mailbox::Inbox => Some("S"),
        Mailbox::Later => Some("D"),
        Mailbox::Junk => Some("X"),
        Mailbox::Blocked => Some("E"),
        Mailbox::Trash => Some("⌫"),
        Mailbox::Sent | Mailbox::Drafts | Mailbox::News => None,
    }
}

/// What's on a drawer in place of its name (`Mailbox::named_drawer`): Spam's shield, Blocked's ban,
/// the Trash's bin.
fn drawer_icon(mailbox: Mailbox) -> &'static str {
    match mailbox {
        Mailbox::Junk => "icons/shield-alert.svg",
        Mailbox::Blocked => "icons/ban.svg",
        _ => "icons/trash-2.svg",
    }
}

/// How a drawer sits: pulled out (the page is its list, or a message in it), or level (the page
/// is anything else).
#[derive(Clone, Copy, PartialEq)]
enum Sit {
    Out,
    Level,
}

thread_local! {
    /// The drawer pulled out (or none) as last logged.
    static LOGGED_OUT: Cell<Option<Option<Drawer>>> = const { Cell::new(None) };
}

/// `drawer CODE pulled out`, or `no drawer pulled out` (none showing, too), when that changes.
pub(super) fn log_pulled_out(out: Option<Drawer>) {
    if LOGGED_OUT.replace(Some(out)) == Some(out) {
        return;
    }
    match out {
        Some(drawer) => debug_log(format_args!("drawer {} pulled out", drawer.code())),
        None => debug_log(format_args!("no drawer pulled out")),
    }
}

impl Root {
    /// The tab whose drawers are over a list or a message's page here: the Inbox's over the
    /// search's; Contacts' over a contact's page and a message opened from it; else the tab it's
    /// under. None in News, which has none.
    pub(super) fn drawers_over_mail(&self) -> Option<Tab> {
        let tab = if self.in_contacts {
            Tab::Contacts
        } else if self.searching {
            Tab::Inbox
        } else {
            Tab::of(self.tab)
        };
        (!tab.drawer_row().is_empty()).then_some(tab)
    }

    /// The tab whose drawers show along the bottom of the page: over every list and every
    /// message (`drawers_over_mail`), Writings' over a message being written on a page of its
    /// own, Contacts' over its index (its search too); but not while a reply's being written at
    /// the bottom of a thread: the keys go to the reply then, not the mail.
    pub(super) fn drawers_shown(&self, cx: &App) -> Option<Tab> {
        match &self.page {
            Page::List => self.drawers_over_mail(),
            Page::Email(view) if view.read(cx).writing_reply() => None,
            Page::Email(_) => self.drawers_over_mail(),
            Page::Compose { .. } => Some(Tab::Writings),
            Page::Contacts => Some(Tab::Contacts),
            Page::Settings(_) | Page::EditContact { .. } => None,
        }
    }

    pub(super) fn shows_drawers(&self, cx: &App) -> bool {
        self.drawers_shown(cx).is_some()
    }

    /// The drawer pulled out among `tab`'s: a drawer's list open, it; a message's page, the
    /// drawer its thread is in, or else the list it was opened from (Sent). In Contacts, the
    /// group the index shows (not its search), or on a contact's page, and a message opened
    /// from it, theirs. The others, and anywhere else all of them, are level.
    pub(super) fn pulled_out(&self, tab: Tab, cx: &App) -> Option<Drawer> {
        if tab == Tab::Contacts {
            let group = match &self.page {
                Page::Contacts if !self.searching => Some(self.contacts.read(cx).group()),
                Page::List | Page::Email(_) => self.list.read(cx).contact().map(Contact::status),
                _ => None,
            };
            return group.map(Drawer::Contacts);
        }
        let drawers = tab.drawers();
        let opened_from = (!self.searching).then_some(self.tab);
        let out = match &self.page {
            Page::List => opened_from,
            Page::Email(view) => (view.read(cx).drawer())
                .filter(|drawer| drawers.contains(drawer))
                .or(opened_from),
            Page::Settings(_)
            | Page::Compose { .. }
            | Page::Contacts
            | Page::EditContact { .. } => None,
        };
        out.filter(|drawer| drawers.contains(drawer))
            .map(Drawer::Mail)
    }

    /// The mist along the bottom of the page and `tab`'s drawers in it. While one swallows an
    /// envelope (`gulp`), it comes out a little further.
    pub(super) fn render_drawers(
        &self,
        tab: Tab,
        gulp: Option<(Anchor, f32, Bounds<Pixels>)>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let out = self.pulled_out(tab, cx);
        log_pulled_out(out);
        let mist = linear_gradient(
            180.,
            linear_color_stop(theme.background.opacity(0.), 0.),
            linear_color_stop(theme.background.opacity(MIST_THICKNESS), MIST_THICK_FROM),
        );
        div()
            .id("drawers")
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(ui::DRAWERS_HEIGHT))
            // The list scrolls on under it; clicks stop at it.
            .block_mouse_except_scroll()
            .bg(mist)
            .child(
                div()
                    .absolute()
                    .left(px(SIDE))
                    .right(px(SIDE))
                    .bottom(px(BOTTOM))
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .items_start()
                    .gap(px(GAP))
                    .children(tab.drawer_row().into_iter().map(|drawer| {
                        let pull = gulp
                            .filter(|(anchor, ..)| match drawer {
                                Drawer::Mail(mailbox) => *anchor == Anchor::Drawer(mailbox),
                                Drawer::Contacts(_) => false,
                            })
                            .map_or(0., |(_, scale, _)| ((scale - 1.) * GULP_PULL).max(0.));
                        let sit = if out == Some(drawer) {
                            Sit::Out
                        } else {
                            Sit::Level
                        };
                        self.render_drawer(drawer, sit, pull, theme, cx)
                    })),
            )
            .into_any_element()
    }

    /// One drawer: pulled out or level (`sit`), and `pull` further out than that.
    fn render_drawer(
        &self,
        drawer: Drawer,
        sit: Sit,
        pull: f32,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mailbox = match drawer {
            Drawer::Mail(mailbox) => Some(mailbox),
            Drawer::Contacts(_) => None,
        };
        let count = mailbox.map_or(0, |mailbox| self.counts.get(&mailbox).copied().unwrap_or(0));
        let colors = match drawer {
            Drawer::Mail(mailbox) => theme.drawer_holding(mailbox, count),
            Drawer::Contacts(group) => theme.contacts_drawer(group),
        };
        let lower = if sit == Sit::Out { 0. } else { LEVEL };
        let text = colors.text;
        let inset = |alpha: f32, y: f32, blur: f32, spread: f32, light: bool| BoxShadow {
            color: if light {
                gpui::white().opacity(alpha)
            } else {
                gpui::black().opacity(alpha)
            },
            offset: point(px(0.), px(y)),
            blur_radius: px(blur),
            spread_radius: px(spread),
            inset: true,
        };
        let under = |y: f32, blur: f32, spread: f32| BoxShadow {
            color: theme.drawer_shadow,
            offset: point(px(0.), px(y)),
            blur_radius: px(blur),
            spread_radius: px(spread),
            inset: false,
        };
        // Lit along its top edge, a darker line along its bottom; pulled out, a shadow under it
        // on the page; level, a little shadow under it.
        let shadows = match sit {
            Sit::Out => vec![
                inset(0.40, 1., 0., 0., true),
                inset(0.10, -2., 0., 0., false),
                under(5., 9., -4.),
            ],
            Sit::Level => vec![
                inset(0.32, 1., 0., 0., true),
                inset(0.10, -2., 0., 0., false),
                under(3., 6., -3.),
            ],
        };
        let how_many = if !mailbox.is_some_and(Mailbox::counted) {
            None
        } else if count == 0 {
            Some(icon("icons/check-bold.svg", 17., colors.check).into_any_element())
        } else {
            Some(
                div()
                    .flex_none()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(text.opacity(0.75))
                    .child(format::count(count))
                    .into_any_element(),
            )
        };
        // Its key, in a keycap: it moves a message here.
        let keycap = mailbox.and_then(key).map(|key| {
            div()
                .flex_none()
                .w(ui_px(KEYCAP_WIDTH))
                .h(ui_px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.))
                .border_1()
                .border_color(text.opacity(0.40))
                .bg(text.opacity(0.10))
                .text_size(ui_px(12.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(key)
        });
        let named = mailbox.is_none_or(Mailbox::named_drawer);
        let code = drawer.code();
        div()
            .id(format!("drawer-{code}"))
            .relative()
            // Sort through and Get back to share what the others leave.
            .map(|this| match mailbox {
                Some(Mailbox::Archive) => this.flex_none().w(px(archive_width())),
                _ if named => this.flex_1().min_w_0(),
                _ => this.flex_none().w(px(icon_drawer_width())),
            })
            .mt(px(lower - pull))
            .h(px(ROW_HEIGHT - lower + pull))
            .flex()
            .items_center()
            .gap(px(INSIDE_GAP))
            // 18 and 9 from its sides, inside its edge (an icon 14).
            .pl(px(if named { NAME_LEFT } else { ICON_LEFT }))
            .pr(px(RIGHT))
            .rounded(px(9.))
            // Every drawer's edge, so they all lay out alike: seen only round an empty one.
            .border(px(EDGE))
            .border_color(colors.edge.unwrap_or(gpui::transparent_black()))
            .bg(colors.front)
            .shadow(shadows)
            .text_color(text)
            .text_size(ui_px(16.))
            .font_weight(gpui::FontWeight::BOLD)
            .cursor_pointer()
            // The keyboard stays with the list.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(
                cx.listener(move |this, _: &ClickEvent, window, cx| match drawer {
                    Drawer::Mail(mailbox) => this.set_tab(mailbox, window, cx),
                    Drawer::Contacts(group) => this.show_contact_group(group, window, cx),
                }),
            )
            .children(mailbox.map(|mailbox| self.record_anchor(Anchor::Drawer(mailbox))))
            // Where it is, for the e2e test to click, and its sides, to measure.
            .child(
                canvas(
                    move |bounds, _, _| {
                        layout::log_position(format!("drawer {code}"), bounds.center());
                        let middle = bounds.center().y;
                        let left = point(bounds.left(), middle);
                        layout::log_position(format!("drawer {code}'s left"), left);
                        let right = point(bounds.right(), middle);
                        layout::log_position(format!("drawer {code}'s right"), right);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .map(|this| match (drawer, mailbox) {
                (Drawer::Contacts(group), _) => this
                    .child(div().min_w_0().truncate().child(group.drawer_name()))
                    .child(div().flex_1()),
                (_, Some(mailbox)) if named => this
                    .child(div().min_w_0().truncate().child(mailbox.drawer_name()))
                    .children(how_many)
                    .child(div().flex_1()),
                (_, Some(mailbox)) => this.child(icon(drawer_icon(mailbox), ICON, text)),
                (_, None) => this,
            })
            .children(keycap)
            .into_any_element()
    }
}
