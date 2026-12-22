//! A message's text on its sheet, and what it forwards, each in a read-only field: what's shown
//! of it (its quote hidden, small squares left out), its images and their files, its signature
//! faint; what a click in it opens.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

use gpui::{App, AppContext, Entity, Subscription};

use crate::LogErr;
use crate::address::{self, Address};
use crate::attachments;
use crate::debug_log;
use crate::images::ImageRequest;
use crate::memo::ForwardMemo;
use crate::quote_button;
use crate::rich::{self, Forward, Rich};
use crate::store::{Attachment, Email, EmailId, RemoteContent, Store, StoreContext as _};
use crate::text_field::{TextField, TextFieldEvent};

use super::image_menu;

/// The inline images on their way from the server: whose they are, and their source.
type Coming = Rc<RefCell<HashSet<(EmailId, String)>>>;

pub(super) struct Texts {
    /// The sender's address, in the band over a new or blocked sender's mail.
    pub(super) address: Entity<TextField>,
    pub(super) body: Entity<TextField>,
    /// The message the body is: a click on one of its inline images' chips opens its attachment.
    pub(super) email_id: Rc<Cell<EmailId>>,
    /// Its images load (`images_load`): drawn, not chips.
    pub(super) images_load: bool,
    /// Up to how big its square images were left out as it was shown (`images::small_squares`).
    pub(super) small_squares: u32,
    /// The inline images (`cid:`) its text shows, forwards and quote included, decoration too,
    /// whether they load or not: their content ids, with their alt text
    /// (`Rich::inline_images`). Those that don't name their file aren't listed under it
    /// (`attachments::listed`).
    pub(super) inline: HashMap<String, String>,
    /// The content ids of its inline images that couldn't be downloaded or decoded: listed under
    /// it, their chips in the text.
    pub(super) failed: Rc<RefCell<HashSet<String>>>,
    /// Its inline images on their way from the server (`downloads::fetch`), by the message and
    /// their source: chips until they come.
    coming: Coming,
    /// What went wrong opening or saving one of its images, from its menu: under its text.
    pub(super) image_notice: image_menu::Notice,
    /// The messages forwarded in it, each on its part of the sheet, folded under the one before.
    pub(super) forwards: Vec<ForwardText>,
    /// Nothing's written in it but what it forwards: its part of the sheet is its memo alone.
    pub(super) only_forwards: bool,
    /// Its own text with the quote at its end, while the quote's hidden (`body` is without it):
    /// what's found there is counted (`finding.rs`).
    pub(super) with_quote: Option<String>,
    pub(super) _links: Subscription,
    pub(super) _contact: Subscription,
}

/// A message forwarded in another's text, on its part of the sheet.
pub(super) struct ForwardText {
    /// What its header says (its text is in `body`).
    pub(super) forward: Forward,
    /// Its header, as a memo; logged as it shows first and as it changes.
    pub(super) memo: Option<ForwardMemo>,
    /// Its text, to select and copy.
    pub(super) body: Entity<TextField>,
    pub(super) _links: Subscription,
}

impl ForwardText {
    /// A forward's text field, a link in it opening as the message's do.
    pub(super) fn new(
        email_id: Rc<Cell<EmailId>>,
        failed: Rc<RefCell<HashSet<String>>>,
        notice: image_menu::Notice,
        cx: &mut App,
    ) -> Self {
        let body = cx.new(|cx| TextField::read_only("", cx));
        let _links = cx.subscribe(&body, move |field, event, cx| {
            body_event(
                email_id.get(),
                &failed,
                &notice,
                field.entity_id(),
                event,
                cx,
            )
        });
        Self {
            forward: Forward::default(),
            memo: None,
            body,
            _links,
        }
    }
}

/// What the band's address links to: its contact's page, by the address after it. Never opened
/// as a URL: the field only says it was clicked (`TextFieldEvent::OpenLink`).
pub(super) const CONTACT_LINK: &str = "contact:";

impl Texts {
    pub(super) fn new(cx: &mut App) -> Self {
        let mut field = || cx.new(|cx| TextField::read_only("", cx));
        let address = field();
        let body = field();
        let email_id = Rc::new(Cell::new(EmailId(0)));
        let failed = Rc::new(RefCell::new(HashSet::new()));
        let image_notice = image_menu::Notice::default();
        let (id, failing, notice) = (email_id.clone(), failed.clone(), image_notice.clone());
        let _links = cx.subscribe(&body, move |field, event, cx| {
            body_event(id.get(), &failing, &notice, field.entity_id(), event, cx)
        });
        // The band's address is a link to its contact's page (`CONTACT_LINK`).
        let _contact = cx.subscribe(&address, |_, event, cx| {
            if let TextFieldEvent::OpenLink(url) = event
                && let Some(address) = url.strip_prefix(CONTACT_LINK)
                && let Some(id) = cx
                    .store()
                    .contact_of(address)
                    .log_err("find a contact")
                    .flatten()
            {
                crate::root::show_contact_in_main_window(id, cx);
            }
        });
        Self {
            address,
            body,
            email_id,
            images_load: false,
            small_squares: 0,
            inline: HashMap::new(),
            failed,
            coming: Coming::default(),
            image_notice,
            forwards: Vec::new(),
            only_forwards: false,
            with_quote: None,
            _links,
            _contact,
        }
    }

    /// The memos of the forwards in `email` (`ForwardMemo::read`), read again (a contact's name
    /// edited, say), logged as they show first and as they change: `forward 1 of email N: from
    /// Tom Baker; sent …`.
    pub(super) fn read_forward_memos(&mut self, email: &Email, cx: &App) {
        let store = cx.store();
        for (index, text) in self.forwards.iter_mut().enumerate() {
            let memo = ForwardMemo::read(&text.forward, &email.subject, store);
            if text.memo.as_ref() != Some(&memo) {
                debug_log(format_args!(
                    "forward {} of email {}: {}",
                    index + 1,
                    email.id,
                    memo.describe()
                ));
                text.memo = Some(memo);
            }
        }
    }

    /// Shows `email`'s text (keeping a selection where it hasn't changed): without the quote at
    /// the end of a reply unless `quote` (`Rich::without_end_quote`). Its images drawn where they
    /// load (`images_load`); elsewhere chips, and its decoration not there. Returns whether it
    /// has a quote, shown or not.
    pub(super) fn show(&mut self, email: &Email, quote: bool, cx: &mut App) -> bool {
        if self.email_id.get() != email.id {
            self.failed.borrow_mut().clear();
            self.coming.borrow_mut().clear();
        }
        self.email_id.set(email.id);
        // A link: a click on it (not a drag) shows its contact's page.
        let address = &email.from.email;
        let mut linked = Rich::plain(address);
        linked.spans.push(rich::Span {
            range: 0..address.len(),
            style: rich::Style::Link(format!("{CONTACT_LINK}{address}")),
        });
        self.address
            .update(cx, |field, cx| field.set_rich_text(&linked, Vec::new(), cx));
        self.images_load = images_load(cx.store(), email);
        self.small_squares = crate::images::small_squares(cx);
        let all = rich::shown(email);
        self.inline = all.inline_images();
        let shown = match self.images_load {
            true => all,
            false => all.without_decoration(),
        };
        // Square images as big as the setting or smaller (social networks' icons), where the
        // HTML says how big they are, leave nothing: not loaded, nor a chip. The rest are drawn,
        // or not once they're loaded (the field's `set_small_squares`).
        let images = |rich: &Rich| {
            (rich.spans.iter())
                .filter(|span| matches!(span.style, rich::Style::Image(_)))
                .count()
        };
        let before = images(&shown);
        let shown = shown.without_small_squares(self.small_squares);
        let left_out = before - images(&shown);
        if left_out > 0 {
            debug_log(format_args!(
                "left out small squares of email {}: {left_out}",
                email.id
            ));
        }
        // What it forwards, apart; the quote at the end is looked for in its own text. (All of it
        // forwarded, its own is no paragraph at all: one, empty.)
        let (shown, forwards) = shown.split_forwards(&email.subject);
        let shown = some_paragraph(shown);
        let without = shown.without_end_quote();
        let has_quote = without.is_some();
        // Where it folds, the same line hidden or shown: its button's room there.
        let fold = shown.end_quote_fold();
        let body = match without.filter(|_| !quote) {
            Some(body) => {
                self.with_quote = Some(shown.text);
                body
            }
            None => {
                self.with_quote = None;
                shown
            }
        };
        self.only_forwards = !forwards.is_empty() && !body.has_text();
        // Nothing in it shows as text (a picture, say): its original has it, and with no button
        // for it, the note says its key, muted.
        let (body, muted, faint, fold) =
            if body.has_text() || !email.has_html || !forwards.is_empty() {
                let faint = signature(&body, &sender_names(&email.from, cx.store()));
                (body, Vec::new(), faint, fold)
            } else {
                let note =
                    Rich::plain("Nothing in this message shows as text: its original has it (⇧O).");
                let all = std::iter::once(0..note.text.len()).collect();
                (note, all, Vec::new(), None)
            };
        let gap = fold.map(|line| {
            let next = match body.lines().nth(line) {
                // Half a line high, as the field draws it.
                Some(next) if body.text[next.clone()].trim().is_empty() => {
                    quote_button::Next::Blank
                }
                Some(_) => quote_button::Next::Text,
                None => quote_button::Next::Nothing,
            };
            (line, quote_button::gap(next))
        });
        let drawn = match self.images_load {
            true => {
                let field = self.body.downgrade();
                pictures(&body, email, field, &self.failed, &self.coming, cx)
            }
            false => HashMap::new(),
        };
        let small_squares = self.small_squares;
        self.body.update(cx, |field, cx| {
            field.set_rich_text(&body, muted, cx);
            field.set_faint(faint, cx);
            field.set_small_squares(small_squares, cx);
            field.set_pictures(drawn, cx);
            field.set_gap(gap, cx);
        });
        // Each forward in a field of its own (kept, with what's selected in it, where there was
        // one), its images as the message's.
        if self.forwards.len() > forwards.len() {
            self.forwards.truncate(forwards.len());
        }
        while self.forwards.len() < forwards.len() {
            let text = ForwardText::new(
                self.email_id.clone(),
                self.failed.clone(),
                self.image_notice.clone(),
                cx,
            );
            self.forwards.push(text);
        }
        for (text, mut forward) in self.forwards.iter_mut().zip(forwards) {
            let body = some_paragraph(std::mem::take(&mut forward.body));
            let names = (address::parse_list(&forward.from).into_iter().next())
                .map(|from| sender_names(&from, cx.store()))
                .unwrap_or_default();
            let faint = signature(&body, &names);
            let drawn = match self.images_load {
                true => {
                    let field = text.body.downgrade();
                    pictures(&body, email, field, &self.failed, &self.coming, cx)
                }
                false => HashMap::new(),
            };
            text.body.update(cx, |field, cx| {
                field.set_rich_text(&body, Vec::new(), cx);
                field.set_faint(faint, cx);
                field.set_small_squares(small_squares, cx);
                field.set_pictures(drawn, cx);
            });
            if text.forward != forward {
                text.memo = None;
            }
            text.forward = forward;
        }
        self.read_forward_memos(email, cx);
        has_quote
    }

    /// Whether its part of the page isn't as long as it'll be: an image in its text, or in what
    /// it forwards, is still to come, and takes room once it's there (`TextField::grows`). As
    /// its fields were drawn last.
    pub(super) fn grow(&self, cx: &App) -> bool {
        // All of it forwarded, its own text isn't drawn.
        let own = (!self.only_forwards).then_some(&self.body);
        !self.coming.borrow().is_empty()
            || (own.into_iter())
                .chain(self.forwards.iter().map(|text| &text.body))
                .any(|field| field.read(cx).grows())
    }
}

/// `rich`, or with no paragraph at all (all of a message forwarded, a forward with no text), an
/// empty one: what a text field and the quote's search take.
pub(super) fn some_paragraph(rich: Rich) -> Rich {
    match rich.paragraphs.is_empty() {
        true => Rich::plain(""),
        false => rich,
    }
}

/// Whether a message's images load: an approved sender's, or mine (`Store::remote_content`, as
/// its original's do). Anyone else's never load anything.
pub(super) fn images_load(store: &Store, email: &Email) -> bool {
    store.remote_content(email) == RemoteContent::Allowed
}

/// Whether message `id`'s images still load, as one downloaded for it comes: its sender may have
/// been blocked meanwhile.
pub(super) fn still_load(id: EmailId, cx: &App) -> bool {
    let store = cx.store();
    let email = store.email(id).log_err("read a message").flatten();
    email.is_some_and(|email| images_load(store, &email))
}

/// What to load for each image of `rich`, the text of `email`, by its source: one from the web,
/// an inline one (`cid:`) from its attachment's file, or one written into the HTML (`data:`)
/// from itself, decoded as it loads. One with nothing to load stays a chip. An inline one not
/// downloaded yet comes from the server in the background (`downloads::fetch`), and is drawn in
/// `body` once it has, `coming` till then; one that can't be is `failed` (by content id), a chip.
pub(super) fn pictures(
    rich: &Rich,
    email: &Email,
    body: gpui::WeakEntity<TextField>,
    failed: &Rc<RefCell<HashSet<String>>>,
    coming: &Coming,
    cx: &mut App,
) -> HashMap<String, ImageRequest> {
    let mut pictures = HashMap::new();
    let mut attachments: Option<Vec<Attachment>> = None;
    for span in &rich.spans {
        let rich::Style::Image(picture) = &span.style else {
            continue;
        };
        let source = &picture.source;
        if pictures.contains_key(source) {
            continue;
        }
        let scheme = source
            .split_once(':')
            .map(|(scheme, rest)| (scheme.to_lowercase(), rest));
        let request = match scheme {
            Some((scheme, _)) if scheme == "http" || scheme == "https" => {
                Some(ImageRequest::Web(source.clone().into()))
            }
            Some((scheme, _)) if scheme == "data" => {
                Some(ImageRequest::Data(source.clone().into()))
            }
            Some((scheme, content_id)) if scheme == "cid" => {
                let attachments = attachments.get_or_insert_with(|| {
                    (cx.store().attachments(email.id))
                        .log_err("read the attachments")
                        .unwrap_or_default()
                });
                let attachment = (attachments.iter())
                    .find(|attachment| attachment.content_id.as_deref() == Some(content_id))
                    .cloned();
                // At once (downloaded, the sample's): here; from the server: drawn as it comes.
                let now = Rc::new(std::cell::RefCell::new(None));
                if let Some(attachment) = attachment {
                    let asking = Rc::new(Cell::new(true));
                    let (source, body) = (source.clone(), body.clone());
                    let (slot, during) = (now.clone(), asking.clone());
                    let (failed, content_id) = (failed.clone(), content_id.to_string());
                    let email_id = email.id;
                    let (coming, this) = (coming.clone(), (email_id, source.clone()));
                    coming.borrow_mut().insert(this.clone());
                    crate::downloads::fetch(&attachment, cx, move |result, cx| {
                        coming.borrow_mut().remove(&this);
                        let Some(path) = (result.as_ref())
                            .log_err(format_args!("download the inline image {source}"))
                        else {
                            // Listed under the text now: drawn again.
                            failed.borrow_mut().insert(content_id.clone());
                            if !during.get() {
                                body.update(cx, |_, cx| cx.notify()).ok();
                            }
                            return;
                        };
                        let request = ImageRequest::File(path.clone().into());
                        if during.get() {
                            *slot.borrow_mut() = Some(request);
                        } else if still_load(email_id, cx) {
                            body.update(cx, |field, cx| field.add_picture(source, request, cx))
                                .ok();
                        }
                    });
                    asking.set(false);
                }
                now.take()
            }
            _ => None,
        };
        if let Some(request) = request {
            pictures.insert(source.clone(), request);
        }
    }
    pictures
}

/// What a message's text field (or a forward's in it) says, for message `email_id`: a link
/// clicked, in the browser, or an inline image's chip (`cid:`), its attachment (`open_inline`);
/// a drawn image double-clicked, the same; an image that couldn't be decoded (`failed`: listed
/// under the text now, so `field` is drawn again, and the view with it), an item picked in a
/// drawn image's menu (what goes wrong doing it, in `notice`).
pub(super) fn body_event(
    email_id: EmailId,
    failed: &RefCell<HashSet<String>>,
    notice: &image_menu::Notice,
    field: gpui::EntityId,
    event: &TextFieldEvent,
    cx: &mut App,
) {
    match event {
        TextFieldEvent::OpenLink(url) => match rich::content_id(url) {
            Some(content_id) => open_inline(email_id, content_id, field, notice, cx),
            None if rich::external_link(url) => {
                debug_log(format_args!("opened link {url}"));
                crate::opening::url(url).log_err("open a link");
            }
            None => {}
        },
        // One from the web or written into the HTML is no file of the message's: nothing.
        TextFieldEvent::OpenPicture(source) => {
            if let Some(content_id) = rich::content_id(source) {
                debug_log(format_args!("opened picture {source}"));
                open_inline(email_id, content_id, field, notice, cx);
            }
        }
        TextFieldEvent::ImageChosen {
            source,
            request,
            choice,
            square,
        } => {
            let chosen = image_menu::Chosen {
                source,
                request,
                choice: *choice,
                square: *square,
            };
            image_menu::chosen(email_id, field, notice, chosen, cx)
        }
        TextFieldEvent::PictureFailed(source) => {
            if let Some(content_id) = rich::content_id(source)
                && failed.borrow_mut().insert(content_id.to_string())
            {
                debug_log(format_args!(
                    "inline image {content_id} of email {email_id} failed: listed"
                ));
                cx.notify(field);
            }
        }
        _ => {}
    }
}

/// Opens message `email_id`'s inline image `content_id`, clicked in `field`, downloaded first, in
/// its app. Only a picture (`attachments::is_picture`): the message says what's an image in its
/// text, so anything else it calls one opens from its row under the text alone, by its name. What
/// goes wrong is said under the text (`notice`).
pub(super) fn open_inline(
    email_id: EmailId,
    content_id: &str,
    field: gpui::EntityId,
    notice: &image_menu::Notice,
    cx: &mut App,
) {
    let attachments = cx.store().attachments(email_id);
    let attachment = (attachments
        .log_err("read the attachments")
        .unwrap_or_default())
    .into_iter()
    .find(|attachment| attachment.content_id.as_deref() == Some(content_id));
    let Some(attachment) = attachment else {
        log::warn!("no attachment for an inline image of email {email_id}");
        return;
    };
    let name = attachment.name.clone();
    if !attachments::is_picture(&attachment) {
        log::warn!("attachment {} is no picture: not opened", attachment.id);
        let what = format!("{name} isn't an image. It's listed under the text.");
        return image_menu::say(field, notice, what, cx);
    }
    let notice = notice.clone();
    attachments::open(attachment, cx, move |opened, cx| {
        if let Err(error) = opened {
            log::error!("failed to open {name}: {error:#}");
            let what = format!("Couldn't open {name}: {error:#}.");
            image_menu::say(field, &notice, what, cx);
        }
    });
}

/// A message's signature, faint (`Theme::signature`): from its `-- ` line to the end, or to the
/// quote at the end when it's shown under it (`Rich::end_quote`), and the line that signs it off
/// with its sender's name (`Rich::sign_off`; `names`, theirs: `sender_names`).
pub(super) fn signature(rich: &Rich, names: &[String]) -> Vec<Range<usize>> {
    let lines: Vec<Range<usize>> = rich.lines().collect();
    let sign_off = (rich.sign_off(names)).and_then(|index| lines.get(index).cloned());
    let signature = (0..lines.len())
        .find(|&index| matches!(rich.text[lines[index].clone()].trim_end(), "--"))
        .map(|index| {
            // Above the quote: to its last line before the quote (`Rich::end_quote_fold`).
            let fold = rich.end_quote_fold().filter(|&fold| fold > index);
            lines[index].start..fold.map_or(rich.text.len(), |fold| lines[fold - 1].end)
        });
    sign_off.into_iter().chain(signature).collect()
}

/// The names `from` may sign a message with (`Rich::sign_off`): the From's, and their contact's.
pub(super) fn sender_names(from: &Address, store: &Store) -> Vec<String> {
    let contact = (store.sender(&from.email))
        .log_err("read a sender's name")
        .flatten()
        .map(|sender| sender.name);
    std::iter::once(from.name.clone())
        .chain(contact)
        .filter(|name| !name.trim().is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;

    #[test]
    fn a_body_mutes_its_signature() {
        let muted = |text: &str, names: &[&str]| {
            let body = rich::from_text(text, Default::default());
            let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
            (signature(&body, &names).iter())
                .map(|range| body.text[range.clone()].to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            muted("Hi,\n\nYes.\n> Can you?\n\n-- \nMe\n\n", &[]),
            ["-- \nMe"]
        );
        assert!(muted("No -- signature", &[]).is_empty());
        // The line that signs it off with the sender's name, and the signature under it.
        let signed = "Hi,\n\nYes.\n—Tom\n\n-- \nTom Baker\nAcme";
        assert_eq!(
            muted(signed, &["Tom Baker"]),
            ["—Tom", "-- \nTom Baker\nAcme"]
        );
        assert_eq!(muted(signed, &["Jana"]), ["-- \nTom Baker\nAcme"]);
        // Above the quote at the end, shown: to the quote, not into it. Under it, to the end.
        let reply = "Yes.\n\n-- \nMe\n\nOn Friday, Jana wrote:\n> Lunch?\n>\n> -- \n> Jana";
        assert_eq!(muted(reply, &["Me"]), ["-- \nMe"]);
        let under = "Yes.\n\nOn Friday, Jana wrote:\n> Lunch?\n\n-- \nMe";
        assert_eq!(muted(under, &["Me"]), ["-- \nMe"]);
    }

    #[test]
    fn a_sender_signs_off_with_the_froms_name_or_their_contacts() {
        let store = Store::open_in_memory().unwrap();
        sample::seed(&store).unwrap();
        let names = |name: &str, email: &str| sender_names(&Address::new(name, email), &store);
        // A From with no name: their contact's.
        assert_eq!(names("", "sarah@millerlabs.io"), ["Sarah Miller"]);
        assert_eq!(
            names("S. M.", "sarah@millerlabs.io"),
            ["S. M.", "Sarah Miller"]
        );
        // No contact: the From's alone, or none.
        assert_eq!(names("Pat Doe", "pat@example.com"), ["Pat Doe"]);
        assert!(names(" ", "pat@example.com").is_empty());
    }
}
