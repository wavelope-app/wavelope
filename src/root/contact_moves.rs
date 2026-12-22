//! Moving contacts from one of Contacts' drawers to another, on the index or a contact's page:
//! `q` to Approved, `s` to New senders, `e` to Blocked (once asked: it sends all their mail
//! there), their mail with them (`Mail::move_contacts`). The card folds onto its picture, which
//! flies to the drawer, as a message's envelope does (`flight::Cargo::Picture`); on the index the
//! card leaves the group's list (`ContactList::send_off`), on their page it unfolds again
//! (`MailList::fold_card`). ⌘Z flies the picture back, and the card unfolds out of it.

use gpui::{Context, Window};

use super::flights::page_middle;
use super::{Page, Root};
use crate::confirm::{self, About, Words};
use crate::contact_card;
use crate::contact_list;
use crate::debug_log;
use crate::flight::{Cargo, Direction, Flight, Lift, Other};
use crate::mail::{self, ContactMove, MailAction};
use crate::navigation::Drawer;
use crate::store::{ContactId, ContactStatus, StoreContext as _};
use crate::{LogErr, marks};

/// The drawer `action`'s key moves a contact to: `q` Approved, `s` New senders, `e` Blocked.
pub(super) fn drawer_of(action: MailAction) -> Option<ContactStatus> {
    match action {
        MailAction::ApproveSender => Some(ContactStatus::Known),
        MailAction::SortThrough => Some(ContactStatus::New),
        MailAction::Block => Some(ContactStatus::Blocked),
        _ => None,
    }
}

impl Root {
    /// The contacts a key moves, if the page is about contacts: on the index, those marked, or a
    /// count's from the selected one down, or the selected one (`ContactList::targets`); on a
    /// contact's page, them.
    pub(super) fn contacts_to_move(
        &self,
        count: Option<usize>,
        cx: &gpui::App,
    ) -> Option<Vec<ContactId>> {
        match &self.page {
            Page::Contacts => Some(self.contacts.read(cx).targets(count)),
            Page::List => (self.list.read(cx).contact()).map(|contact| vec![contact.id]),
            _ => None,
        }
    }

    /// `q`, `s` or `e` on the index (`action`), the count typed before it taken.
    pub(super) fn contact_key(
        &mut self,
        action: MailAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let count = marks::take(cx);
        if let Some(to) = drawer_of(action)
            && let Some(ids) = self.contacts_to_move(count, cx)
        {
            self.move_contacts(ids, to, window, cx);
        }
    }

    /// Moves contacts `ids` to `to`'s drawer. Blocking asks first, about those it'd block:
    /// `asked about blocking contact N` (or `blocking N contacts`).
    pub(super) fn move_contacts(
        &mut self,
        ids: Vec<ContactId>,
        to: ContactStatus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ids.is_empty() {
            return;
        }
        let store = cx.store();
        let blocking: Vec<_> = (ids.iter())
            .filter_map(|&id| store.contact(id).ok().flatten())
            .filter(|contact| to == ContactStatus::Blocked && !contact.blocked && !contact.me)
            .collect();
        // Beside their card (on their page, or the index), or the bar of those marked.
        let (question, what, about) = match &blocking[..] {
            [] => return self.moving_contacts(&ids, to, window, cx),
            [contact] => (
                Words::block_contact(contact),
                format!("blocking contact {}", contact.id),
                vec![About::Contact(contact.id), About::Marks],
            ),
            many => (
                Words::block_contacts(many.len()),
                format!("blocking {} contacts", many.len()),
                vec![About::Marks, About::Contact(many[0].id)],
            ),
        };
        confirm::ask(
            self,
            question,
            what,
            about,
            window,
            cx,
            move |this, window, cx| this.moving_contacts(&ids, to, window, cx),
        );
    }

    /// Moves them, and the selected one's picture (or the first's) flies from their card to the
    /// drawer, the others' gathering into it: `flew contact N to CODE`. Those refused (there already) stay marked.
    fn moving_contacts(
        &mut self,
        ids: &[ContactId],
        to: ContactStatus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected = self.selected_contact(cx);
        let result = mail::mail(cx).update(cx, |mail, cx| mail.move_contacts(ids, to, cx));
        let Some((moved, refused)) = result.log_err("move contacts") else {
            return;
        };
        let moved: Vec<ContactId> = moved.iter().map(|moved| moved.contact).collect();
        if !moved.is_empty() && matches!(self.page, Page::Contacts) {
            self.contacts
                .update(cx, |contacts, cx| contacts.keep_marked(&refused, cx));
        }
        self.contacts_moved(&moved, to, selected, window, cx);
    }

    /// The card with the gold dot on the index.
    pub(super) fn selected_contact(&self, cx: &gpui::App) -> Option<ContactId> {
        match self.page {
            Page::Contacts => self.contacts.read(cx).selected(),
            _ => None,
        }
    }

    /// Contacts `moved` went to `to`'s drawer, `selected` the index's card selected till then: if
    /// they show, their pictures fly there.
    pub(super) fn contacts_moved(
        &mut self,
        moved: &[ContactId],
        to: ContactStatus,
        selected: Option<ContactId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let on_index = matches!(self.page, Page::Contacts);
        let on_their_page = matches!(self.page, Page::List)
            && (self.list.read(cx).contact()).is_some_and(|contact| moved.contains(&contact.id));
        let Some(&first) = moved.first().filter(|_| on_index || on_their_page) else {
            return;
        };
        if cx.reduce_motion() {
            return;
        }
        let lead = selected.filter(|id| moved.contains(id)).unwrap_or(first);
        let started = crate::now(cx);
        let lifts = if on_index {
            self.contacts.update(cx, |contacts, cx| {
                contacts.send_off(moved, lead, started, cx)
            })
        } else {
            let lift =
                (self.list).update(cx, |list, cx| list.fold_card(Direction::Away, started, cx));
            lift.map(|lift| (lead, lift)).into_iter().collect()
        };
        let size = if on_index {
            contact_list::PICTURE
        } else {
            contact_card::PICTURE
        };
        if self.fly_pictures(lifts, to, size, Direction::Away, window, cx) {
            debug_log(format_args!("flew contact {lead} to {}", to.code()));
        }
    }

    /// ⌘Z undid moving contacts `moves`: the first one's picture flies back out of the drawer to
    /// their card, if it shows (on the index, or their page), which unfolds out of it, the others'
    /// splitting from it to theirs: `flew contact N back from CODE`.
    pub(super) fn undid_contact_moves(
        &mut self,
        moves: &[ContactMove],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.list.update(cx, |list, cx| list.reload(cx));
        let Some(lead) = moves.first() else {
            return;
        };
        let (id, from) = (lead.contact, lead.to);
        let on_index = matches!(self.page, Page::Contacts);
        // Nothing flies: they're selected where they are.
        if cx.reduce_motion() {
            if on_index {
                self.contacts.update(cx, |contacts, cx| {
                    contacts.reload(cx);
                    contacts.select(id, cx);
                });
            }
            return;
        }
        let started = crate::now(cx);
        let (lifts, size) = match &self.page {
            Page::Contacts => {
                let ids: Vec<ContactId> = moves.iter().map(|moved| moved.contact).collect();
                let lifts =
                    (self.contacts).update(cx, |contacts, cx| contacts.land(&ids, started, cx));
                (lifts, contact_list::PICTURE)
            }
            Page::List if self.list.read(cx).contact().is_some_and(|c| c.id == id) => {
                let lift =
                    (self.list).update(cx, |list, cx| list.fold_card(Direction::Back, started, cx));
                let lifts = lift.map(|lift| (id, lift)).into_iter().collect();
                (lifts, contact_card::PICTURE)
            }
            _ => return,
        };
        let first = lifts.first().map_or(id, |&(first, _)| first);
        if self.fly_pictures(lifts, from, size, Direction::Back, window, cx) {
            debug_log(format_args!(
                "flew contact {first} back from {}",
                from.code()
            ));
        }
    }

    /// The first contact's picture, `size` across, flies between their card and `group`'s drawer,
    /// the others' with it (`lifts`: whose each is, and where their card draws it). Whether it did:
    /// not with none.
    fn fly_pictures(
        &mut self,
        lifts: Vec<(ContactId, Lift)>,
        group: ContactStatus,
        size: f32,
        direction: Direction,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut lifts = lifts.into_iter();
        let Some((id, lift)) = lifts.next() else {
            return false;
        };
        let others = lifts.map(|(id, lift)| Other {
            lift,
            picture: Some(id),
        });
        // A message's flight back still on lands at once.
        self.returning = None;
        self.landing.set(None);
        self.start_flight(
            Flight {
                from: page_middle(window),
                in_list: Some(lift),
                others: others.collect(),
                to: Drawer::Contacts(group),
                cargo: Cargo::Picture { contact: id, size },
                started: crate::now(cx),
                direction,
                nowhere: false,
            },
            cx,
        );
        true
    }
}
