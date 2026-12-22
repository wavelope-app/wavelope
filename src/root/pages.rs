//! The main window's pages but the list and a message: Contacts' index, a contact's page and the
//! editor over it, the settings, and a message being written on a page of its own; and the way
//! back from each.

use gpui::{AnyWindowHandle, Context, Focusable, Window, prelude::*};

use super::{Page, Root, history};
use crate::LogErr;
use crate::account::{self, Connecting};
use crate::compose::{ComposeEvent, ComposeKind, ComposeView, Place, save_before_leaving};
use crate::confirm::{self, About, Asks, Words};
use crate::contact_editor::{ContactEditor, ContactEditorEvent};
use crate::contacts;
use crate::debug_log;
use crate::email_view::EmailView;
use crate::keys::*;
use crate::mail_list::ListMode;
use crate::settings_page::{SettingsEvent, SettingsPage};
use crate::store::{Contact, ContactId, ContactStatus, EmailId, Mailbox, Store};

impl Root {
    /// The Contacts tab (`⇧4`): its first drawer's index, the approved, in alphabetical order.
    pub(super) fn show_contacts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open_contacts(ContactStatus::Known, window, cx) {
            log::debug!("showed tab contacts");
        }
    }

    /// One of Contacts' drawers (a click, Tab and ⇧Tab): its group's index.
    pub(super) fn show_contact_group(
        &mut self,
        group: ContactStatus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open_contacts(group, window, cx) {
            log::debug!("showed drawer {}", group.code());
        }
    }

    /// The index of `group`'s contacts, in the Contacts tab; false if what was being written
    /// couldn't be kept.
    fn open_contacts(
        &mut self,
        group: ContactStatus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !save_before_leaving(Some(window), cx) {
            return false;
        }
        self.in_contacts = true;
        self.searching = false;
        self.open_menu = None;
        self.back.clear();
        self.page = Page::Contacts;
        self.contacts
            .update(cx, |contacts, cx| contacts.show(group, cx));
        window.focus(&self.contacts.focus_handle(cx), cx);
        cx.notify();
        true
    }

    /// Contact `id`'s page, in the Contacts tab: their card, and their mail under it (the main
    /// list, `ListMode::Contact`). From anywhere but the index (`from_elsewhere`), back goes to
    /// where it was opened from (`Back`).
    pub(super) fn show_contact(
        &mut self,
        id: ContactId,
        from_elsewhere: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !save_before_leaving(Some(window), cx) {
            return;
        }
        if *self.list.read(cx).mode() == ListMode::Contact(id) && matches!(self.page, Page::List) {
            return;
        }
        if from_elsewhere {
            self.back.push(self.back_here(cx));
        }
        self.in_contacts = true;
        self.searching = false;
        self.open_menu = None;
        self.page = Page::List;
        self.list.update(cx, |list, cx| {
            list.set_mode(ListMode::Contact(id), cx);
            list.select_first(cx);
        });
        window.focus(&self.list.focus_handle(cx), cx);
        log::debug!("showed contact {id}");
        cx.notify();
    }

    /// Edits the contact on the page (`i`): theirs, or the one selected on the index.
    pub(super) fn edit_contact(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let contact = match &self.page {
            Page::List => self.list.read(cx).contact().cloned(),
            Page::Contacts => {
                let selected = self.contacts.read(cx).selected();
                let store = cx.global::<Store>();
                selected.and_then(|id| store.contact(id).log_err("read a contact").flatten())
            }
            _ => None,
        };
        let Some(contact) = contact else {
            return;
        };
        self.open_editor(Some(contact), None, window, cx);
    }

    /// The editor over whatever page shows, for contact `id`: Edit on their card over it, or an
    /// image of a message for their picture. `from`: the window that was in.
    pub(super) fn edit_over_page(
        &mut self,
        id: ContactId,
        from: Option<AnyWindowHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let contact = cx.global::<Store>().contact(id);
        let Some(contact) = contact.log_err("read a contact").flatten() else {
            return;
        };
        if !save_before_leaving(Some(window), cx) {
            return;
        }
        // One being edited already, left for this one.
        if let Page::EditContact { back, .. } = &self.page {
            self.page = back.as_ref().clone();
        }
        let from = from.filter(|from| from.window_id() != window.window_handle().window_id());
        self.open_editor(Some(contact), from, window, cx);
    }

    /// The editor over the page, for `contact`, or a new one: saved or left (Escape, Cancel), it
    /// goes back to the page, or to `from`, another window; a new one saved, to their page.
    pub(super) fn open_editor(
        &mut self,
        contact: Option<Contact>,
        from: Option<AnyWindowHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(contact) = &contact {
            log::debug!("editing contact {}", contact.id);
        }
        self.open_menu = None;
        let view = cx.new(|cx| ContactEditor::new(contact, window, cx));
        cx.subscribe_in(&view, window, |this, _, event, window, cx| match event {
            ContactEditorEvent::Saved(id) => this.leave_editor(Some(*id), window, cx),
            ContactEditorEvent::Cancelled => this.leave_editor(None, window, cx),
        })
        .detach();
        let back = std::mem::replace(&mut self.page, Page::List);
        self.page = Page::EditContact {
            view,
            back: Box::new(back),
            from,
        };
        cx.notify();
    }

    /// Back from the editor, to the page it was over as it was left, and to the window it was
    /// opened from; saved (`saved`), the contact selected on the index, a new one's page shown.
    pub(super) fn leave_editor(
        &mut self,
        saved: Option<ContactId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Page::EditContact { view, back, from } = self.page.clone() else {
            return;
        };
        let editing = view.read(cx).id();
        self.page = *back;
        match (saved, editing) {
            (None, Some(id)) => log::debug!("cancelled editing contact {id}"),
            (None, None) => log::debug!("cancelled adding a contact"),
            _ => {}
        }
        if let Some(from) = from {
            // Closed meanwhile: the main window stays in front.
            cx.defer(move |cx| {
                from.update(cx, |_, window, _| {
                    if !crate::off_screen() {
                        window.activate_window();
                    }
                })
                .ok();
            });
        }
        match (saved, self.page.clone()) {
            // A new one: their page.
            (Some(id), _) if editing.is_none() => {
                self.show_contact(id, false, window, cx);
                return;
            }
            (Some(id), Page::Contacts) => {
                self.contacts.update(cx, |contacts, cx| {
                    contacts.reload(cx);
                    contacts.select(id, cx);
                });
            }
            // The thread as it is now (their name on it, say), scrolled where it was.
            (_, Page::Email(view)) => {
                match history::thread_again(&view, cx) {
                    Some(view) => self.show_email_view(view, window, cx),
                    None => self.show_list(window, cx),
                }
                return;
            }
            (Some(_), _) => self.list.update(cx, |list, cx| list.reload(cx)),
            (None, _) => {}
        }
        match &self.page {
            // Not the search over it: what's selected there stays so.
            Page::List => window.focus(&self.list.focus_handle(cx), cx),
            Page::Contacts => window.focus(&self.contacts.focus_handle(cx), cx),
            _ => self.focus_page(window, cx),
        }
        cx.notify();
    }

    /// Back from a contact's page: to where it was opened from, or the index of their group (as
    /// they are now: approved on their page, Approved), the contact selected there.
    pub(super) fn leave_contact(
        &mut self,
        id: ContactId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(back) = self.back.pop() else {
            let group = self.list.read(cx).contact().map(Contact::status);
            self.contacts.update(cx, |contacts, cx| {
                if let Some(group) = group {
                    contacts.set_group(group, cx);
                }
                contacts.reload(cx);
                contacts.select(id, cx);
            });
            self.show_index(window, cx);
            return;
        };
        self.restore(&back, cx);
        match back.page {
            // Blocked or let in on their page, say: the message may be in another thread now, or
            // gone.
            Page::Email(view) => {
                let message = view.read(cx).id();
                let again =
                    history::thread_again(&view, cx).or_else(|| EmailView::open(message, cx));
                match again {
                    Some(view) => self.show_email_view(view, window, cx),
                    None => self.show_list(window, cx),
                }
            }
            page => {
                self.page = page;
                self.focus_page(window, cx);
            }
        }
        debug_log(format_args!("went back from contact {id}"));
        cx.notify();
    }

    /// Contacts' index again, as it was left.
    pub(super) fn show_index(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.page = Page::Contacts;
        self.open_menu = None;
        window.focus(&self.contacts.focus_handle(cx), cx);
        log::debug!("showed contacts");
        cx.notify();
    }

    /// l on a contact's page: the next contact's page.
    pub(super) fn next_contact(
        &mut self,
        _: &NextContact,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_contact(true, window, cx);
    }

    /// h on a contact's page: the one before.
    pub(super) fn previous_contact(
        &mut self,
        _: &PreviousContact,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_contact(false, window, cx);
    }

    /// The page of the contact after (or before) the one whose page it is, as h and l go from
    /// thread to thread while reading. Opened from the index (their drawer's, or the search's),
    /// the one after them there, selected there for back to land on; moved to another drawer on
    /// their page, the one after where they were. Opened from elsewhere (a message), the one
    /// after them in their drawer, the one pulled out. Back still goes where it went.
    pub(super) fn step_contact(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(contact) = self.list.read(cx).contact().cloned() else {
            return;
        };
        let from_index = (self.back.last()).is_none_or(|back| matches!(back.page, Page::Contacts));
        let next = if from_index {
            // Read again: an edit on their page leaves it as it was.
            self.contacts.update(cx, |contacts, cx| {
                contacts.reload(cx);
                contacts.neighbor(&contact, forward)
            })
        } else {
            let mut theirs = (cx.global::<Store>().contacts())
                .log_err("load the contacts")
                .unwrap_or_default();
            theirs.retain(|other| other.status() == contact.status());
            contacts::neighbor(&theirs, &contact, forward)
        };
        let Some(next) = next else {
            return;
        };
        if from_index {
            self.contacts
                .update(cx, |contacts, cx| contacts.select(next, cx));
        }
        self.show_contact(next, false, window, cx);
    }

    pub(super) fn show_settings(
        &mut self,
        _: &ShowSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let over_index = match self.page.settled() {
            Page::Settings { over_index, .. } => over_index,
            page => matches!(page, Page::Contacts),
        };
        self.open_settings(over_index, window, cx);
    }

    pub(super) fn open_settings(
        &mut self,
        over_index: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !save_before_leaving(Some(window), cx) {
            return;
        }
        self.open_menu = None;
        let view = cx.new(|cx| SettingsPage::new(window, cx));
        window.focus(&view.focus_handle(cx), cx);
        cx.subscribe_in(
            &view,
            window,
            |this, settings, event: &SettingsEvent, window, cx| match event {
                SettingsEvent::Replace(connecting) => {
                    if matches!(&this.page, Page::Settings { view, .. } if view == settings) {
                        this.ask_replace_mail(connecting.clone(), window, cx)
                    }
                }
            },
        )
        .detach();
        self.page = Page::Settings { view, over_index };
        log::debug!("showed settings");
        cx.notify();
    }

    /// Connecting an account in Settings, its mail replacing what's here
    /// (`account::Connecting::replaces`): it asks first, over the page; yes connects, and the
    /// window starts over (`start_over_in_main_window`).
    fn ask_replace_mail(
        &mut self,
        connecting: Connecting,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(here) = connecting.replaces else {
            return;
        };
        let question = Words::replace_mail(&connecting.account, connecting.previous.as_ref(), here);
        let what = format!("replacing the mail with {}'s", connecting.account.username);
        let about = vec![About::Button("connect")];
        confirm::ask(self, question, what, about, window, cx, move |_, _, cx| {
            let connected = account::connect(connecting.clone(), cx);
            // Failing, the page is still this one (the window starts over once it's done).
            cx.spawn(async move |this, cx| {
                if let Err(error) = connected.await {
                    this.update(cx, |this, cx| {
                        if let Page::Settings { view, .. } = &this.page {
                            view.update(cx, |page, cx| page.failed(&error, cx));
                        }
                    })
                    .ok();
                }
            })
            .detach();
        });
    }

    /// A reply at the bottom of the thread of `original`: the thread open, if it's there, or
    /// opened.
    pub(super) fn reply_in_thread(
        &mut self,
        original: EmailId,
        kind: ComposeKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = match &self.page {
            Page::Email(view) if view.read(cx).shows(original) => Some(view.clone()),
            _ => None,
        };
        let view = match open {
            Some(view) => view,
            None => {
                self.open_email(original, window, cx);
                let Page::Email(view) = &self.page else {
                    return;
                };
                view.clone()
            }
        };
        let result = view.update(cx, |view, cx| view.reply(kind, window, cx));
        result.log_err("start a reply");
    }

    /// A new message, a forward or a draft, on a page of its own. Writing another one meanwhile
    /// keeps the first as a draft.
    pub(super) fn show_compose_page(
        &mut self,
        kind: ComposeKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The one written before is done first: the new one starts from the keyboard it had.
        if let Page::Compose { view, .. } = &self.page {
            if !view.clone().update(cx, |view, cx| view.leave(window, cx)) {
                return;
            }
        } else if !save_before_leaving(Some(window), cx) {
            return;
        }
        let opened = ComposeView::open(kind, Place::Page, window, cx);
        let Some(view) = opened.log_err("start a message") else {
            return;
        };
        // As long as it's there: a contact's page opened from it goes back to it, another message
        // written meanwhile or not.
        cx.subscribe_in(
            &view,
            window,
            |this, compose, event: &ComposeEvent, window, cx| {
                if !matches!(&this.page, Page::Compose { view, .. } if view == compose) {
                    return;
                }
                match event {
                    // Closed, its draft kept (its envelope on its way to the Drafts drawer): the
                    // drafts' list, it selected.
                    ComposeEvent::Closed { kept: Some(id) } => {
                        this.show_kept_draft(*id, window, cx)
                    }
                    // Sent too (its envelope on its way to the Sent drawer), it's back to where
                    // it was written from.
                    ComposeEvent::Sent { .. }
                    | ComposeEvent::Closed { kept: None }
                    | ComposeEvent::Discarded => this.close_compose_page(window, cx),
                }
            },
        )
        .detach();
        let back = match std::mem::replace(&mut self.page, Page::List) {
            Page::Compose { back, .. } => back,
            page => Box::new(page),
        };
        self.page = Page::Compose { view, back };
        log::debug!("showed compose");
        cx.notify();
    }

    /// Closed with its draft kept: the drafts' list, under Writings, where its envelope flies.
    fn show_kept_draft(&mut self, id: EmailId, window: &mut Window, cx: &mut Context<Self>) {
        self.set_tab(Mailbox::Drafts, window, cx);
        self.list.update(cx, |list, cx| list.select(id, cx));
    }

    /// Sent, closed with nothing kept or discarded: back to the page there was before.
    fn close_compose_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Page::Compose { back, .. } = self.page.clone() else {
            return;
        };
        self.page = Page::List;
        match *back {
            Page::Email(view) => {
                // It may have changed meanwhile, or gone.
                if view.update(cx, |view, cx| view.reload(cx)) {
                    self.show_email_view(view, window, cx);
                } else {
                    self.show_list(window, cx);
                }
            }
            Page::List | Page::Compose { .. } => self.show_list(window, cx),
            page => {
                self.page = page;
                self.focus_page(window, cx);
                cx.notify();
            }
        }
    }
}
