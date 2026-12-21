//! Editing a contact (`i` on their page or on the index), or adding one: their name and their
//! addresses in their order (one dragged by its handle to another place, or moved with ⌥↑ and
//! ⌥↓; one taken off, one added in the empty field at the end), and the language mail to them
//! starts in (a click picks the next one). Return,
//! ⌘S or ⌘Return saves it (or Save); Escape (or Cancel) leaves it, nothing saved. An address
//! that's someone else's says so as it's typed, and isn't saved: an address is one contact's
//! (merging makes two contacts one: `m` on the index). Mine (`Contact::me`) has my signatures in
//! place of a language, one for each, Return a new line in them (⌘S saves).
//! Their picture: chosen in macOS's panel (a click on it, or Choose…), an image dropped on it, or
//! one in a message's text (its menu's Use as Contact's Picture: `take_image`), moved and zoomed
//! under a circle (`picture_crop.rs`), what's in the circle kept small and square
//! (`contact_picture.rs`) as they're saved; Remove takes it off.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, AppContext, ClickEvent, Context, CursorStyle, DragMoveEvent, Entity, EntityId,
    EventEmitter, ExternalPaths, FocusHandle, Focusable, Image, ImageFormat, KeyBinding,
    MouseButton, PathPromptOptions, Pixels, ScrollHandle, SharedString, Subscription, Window,
    actions, canvas, div, prelude::*, px,
};

use crate::LogErr;
use crate::address;
use crate::avatars;
use crate::contact_picture;
use crate::contacts;
use crate::debug_log;
use crate::images::{self, ImageRequest};
use crate::languages;
use crate::layout::{self, Layout};
use crate::mail;
use crate::mail_list::SHEET_PADDING_X;
use crate::margin;
use crate::picture_crop::{PictureCrop, PictureCropEvent};
use crate::spelling::{self, Language};
use crate::store::{Contact, ContactEdit, ContactId, PictureEdit, Store};
use crate::text_field::{self, TextField, TextFieldEvent};
use crate::theme::{self, Theme, theme, ui_px};
use crate::ui::{self, ButtonKind, icon};

actions!(
    contact_editor,
    [
        NextField,
        PreviousField,
        Save,
        MoveAddressUp,
        MoveAddressDown
    ]
);

pub fn bind_keys(cx: &mut App) {
    let context = Some("ContactEditor");
    cx.bind_keys([
        KeyBinding::new("tab", NextField, context),
        KeyBinding::new("shift-tab", PreviousField, context),
        KeyBinding::new("cmd-enter", Save, context),
        KeyBinding::new("cmd-s", Save, context),
        // In a field, its own Return (`Newline`) comes here and saves too.
        KeyBinding::new("enter", Save, context),
        // In an address's field: it goes up or down a place, as a line does in an editor.
        KeyBinding::new("alt-up", MoveAddressUp, context),
        KeyBinding::new("alt-down", MoveAddressDown, context),
    ]);
}

pub enum ContactEditorEvent {
    Saved(ContactId),
    Cancelled,
}

const PICTURE: f32 = 88.;
const PICTURE_GAP: f32 = 24.;
/// An address's handle, in the gap left of its field (`PICTURE_GAP`), so the fields line up with
/// the name's and the company's: across, and its room to the field.
const HANDLE: f32 = 20.;
const HANDLE_GAP: f32 = 3.;

/// An address's field, and what it says as it changes.
struct AddressField {
    field: Entity<TextField>,
    _changed: Subscription,
}

pub struct ContactEditor {
    /// As it was: none for a new one.
    contact: Option<Contact>,
    name: Entity<TextField>,
    company: Entity<TextField>,
    /// Its addresses, in their order, and an empty field at the end for another.
    addresses: Vec<AddressField>,
    /// The address being dragged by its handle (its field's), its place left empty meanwhile.
    dragging: Option<EntityId>,
    /// How wide an address's field is, as it was drawn last: the one dragged is as wide.
    field_width: Rc<Cell<Pixels>>,
    /// What's done to their picture as it's saved, and the picture shown (as it is, or chosen).
    picture: PictureEdit,
    /// The language mail to them starts in, picked (a click on it); none, as the rules have it
    /// for their first address (as it's typed).
    language: Option<Language>,
    /// The language rules, as they were as it opened.
    rules: Vec<languages::Rule>,
    /// Mine: my signature for each language, being written.
    signatures: Vec<(Language, Entity<TextField>)>,
    shown: Option<Arc<Image>>,
    /// What's wrong with what's written, as saving it said, or with the picture chosen.
    error: Option<SharedString>,
    /// A picture chosen, being moved and zoomed under its circle, over the editor.
    cropping: Option<(Entity<PictureCrop>, Subscription)>,
    scroll: ScrollHandle,
    focus_handle: FocusHandle,
    /// Writing in the name or the company clears what saving said was wrong.
    _changed: [Subscription; 2],
}

/// What the editor's fields ask for: someone else's, or mine.
struct Placeholders {
    name: &'static str,
    company: &'static str,
    address: &'static str,
}

impl Placeholders {
    fn of(contact: Option<&Contact>) -> Self {
        match contact.is_some_and(|contact| contact.me) {
            true => Self {
                name: "Your name",
                company: "The company you're with",
                address: "Your address",
            },
            false => Self {
                name: "Their name",
                company: "The company they're with",
                address: "Their address",
            },
        }
    }
}

impl EventEmitter<ContactEditorEvent> for ContactEditor {}

impl ContactEditor {
    /// Editing `contact`, or a new one with none; the name's field has the keyboard.
    pub fn new(contact: Option<Contact>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut field =
            |placeholder: &'static str, text: Option<&String>, cx: &mut Context<Self>| {
                let text = text.cloned().unwrap_or_default();
                let field = cx.new(|cx| {
                    let mut field = TextField::new(placeholder, window, cx);
                    field.set_text(&text, text.len(), cx);
                    field
                });
                let changed = cx.subscribe(&field, |this: &mut Self, _, event, cx| {
                    if let TextFieldEvent::Changed = event {
                        this.error = None;
                        cx.notify();
                    }
                });
                (field, changed)
            };
        let placeholders = Placeholders::of(contact.as_ref());
        let (name, name_changed) = field(
            placeholders.name,
            contact.as_ref().map(|contact| &contact.name),
            cx,
        );
        let (company, company_changed) = field(
            placeholders.company,
            contact.as_ref().map(|contact| &contact.company),
            cx,
        );
        let scroll = ScrollHandle::new();
        let store = cx.global::<Store>();
        let rules = store.language_rules().unwrap_or_default();
        // Mine: my signatures, each spellchecked in its language.
        let signatures: Vec<(Language, String)> = match &contact {
            Some(contact) if contact.me => store
                .signatures()
                .log_err("read the signatures")
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        let signatures = signatures
            .into_iter()
            .map(|(language, text)| {
                let scroll = scroll.clone();
                let field = cx.new(|cx| {
                    let mut field = TextField::new("No signature", window, cx)
                        .multiline(scroll)
                        .spellchecked(language);
                    field.set_text(&text, text.len(), cx);
                    field
                });
                (language, field)
            })
            .collect();
        window.focus(&name.focus_handle(cx), cx);
        let shown = contact
            .as_ref()
            .filter(|contact| contact.has_picture)
            .and_then(|contact| avatars::of(contact.id, cx));
        let mut this = Self {
            contact: contact.clone(),
            name,
            company,
            addresses: Vec::new(),
            dragging: None,
            field_width: Rc::new(Cell::new(px(0.))),
            picture: PictureEdit::Keep,
            language: None,
            rules,
            signatures,
            shown,
            error: None,
            cropping: None,
            scroll,
            focus_handle: cx.focus_handle(),
            _changed: [name_changed, company_changed],
        };
        for address in contact.iter().flat_map(|contact| &contact.addresses) {
            this.push_address(address, window, cx);
        }
        this.push_address("", window, cx);
        this
    }

    /// The contact being edited: none for a new one.
    pub fn id(&self) -> Option<ContactId> {
        self.contact.as_ref().map(|contact| contact.id)
    }

    fn push_address(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_string();
        let placeholder = if self.addresses.is_empty() {
            Placeholders::of(self.contact.as_ref()).address
        } else {
            "Another address"
        };
        let field = cx.new(|cx| {
            let mut field = TextField::new(placeholder, window, cx);
            field.set_text(&text, text.len(), cx);
            field
        });
        let _changed = cx.subscribe_in(&field, window, |this, field, event, window, cx| {
            if let TextFieldEvent::Changed = event {
                this.error = None;
                // Something typed in the empty one at the end: another comes under it.
                let last = this.addresses.last().map(|last| &last.field) == Some(field);
                if last && !field.read(cx).text().trim().is_empty() {
                    this.push_address("", window, cx);
                }
                cx.notify();
            }
        });
        self.addresses.push(AddressField { field, _changed });
    }

    /// Every field, in their order, as Tab goes through them.
    fn fields(&self) -> Vec<Entity<TextField>> {
        [self.name.clone(), self.company.clone()]
            .into_iter()
            .chain(self.addresses.iter().map(|address| address.field.clone()))
            .chain(self.signatures.iter().map(|(_, field)| field.clone()))
            .collect()
    }

    /// Whether it's mine (`Contact::me`).
    fn mine(&self) -> bool {
        self.contact.as_ref().is_some_and(|contact| contact.me)
    }

    /// The language mail to them starts in, as it's shown: the one picked, or the rules' for
    /// their first address as it's typed (`None`: no rule has one, the default).
    fn language(&self, cx: &App) -> (Language, Option<&languages::Rule>) {
        if let Some(language) = self.language {
            return (language, None);
        }
        let first = (self.addresses.first())
            .map(|address| address.field.read(cx).text().to_string())
            .unwrap_or_default();
        match languages::rule_for(&first, &self.rules) {
            Some(rule) => (rule.language, Some(rule)),
            None => (spelling::default_language(cx), None),
        }
    }

    /// A click on the language: the next one, mail to them starting in it once they're saved.
    fn next_language(&mut self, cx: &mut Context<Self>) {
        let next = self.language(cx).0.next();
        self.language = Some(next);
        debug_log(format_args!("picked {} for the contact", next.code()));
        cx.notify();
    }

    fn step_field(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let fields = self.fields();
        let at = fields
            .iter()
            .position(|field| field.focus_handle(cx).is_focused(window));
        let next = match (at, forward) {
            (Some(at), true) => (at + 1) % fields.len(),
            (Some(at), false) => (at + fields.len() - 1) % fields.len(),
            (None, _) => 0,
        };
        let field = fields[next].clone();
        window.focus(&field.focus_handle(cx), cx);
        field.update(cx, |field, cx| field.select_all_text(window, cx));
    }

    fn next_field(&mut self, _: &NextField, window: &mut Window, cx: &mut Context<Self>) {
        self.step_field(true, window, cx);
    }

    fn previous_field(&mut self, _: &PreviousField, window: &mut Window, cx: &mut Context<Self>) {
        self.step_field(false, window, cx);
    }

    /// How many addresses can move: all but the empty field at the end, which stays there.
    fn movable(&self) -> usize {
        self.addresses.len().saturating_sub(1)
    }

    /// Where the address with field `field` is.
    fn index_of(&self, field: EntityId) -> Option<usize> {
        (self.addresses.iter()).position(|address| address.field.entity_id() == field)
    }

    /// Address `from` to place `to`, the others between them making room (its field keeps the
    /// keyboard, if it has it).
    fn move_address(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from == to || from >= self.movable() || to >= self.movable() {
            return;
        }
        let address = self.addresses.remove(from);
        self.addresses.insert(to, address);
        debug_log(format_args!("moved address {from} to {to}"));
        cx.notify();
    }

    /// ⌥↑ (`step` -1) or ⌥↓ (1) in an address's field: it goes up or down a place.
    fn step_address(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let focused = (self.addresses.iter())
            .position(|address| address.field.focus_handle(cx).is_focused(window));
        let Some(from) = focused.filter(|&from| from < self.movable()) else {
            return;
        };
        let to = from as isize + step;
        if (0..self.movable() as isize).contains(&to) {
            self.move_address(from, to as usize, cx);
        }
    }

    fn move_address_up(&mut self, _: &MoveAddressUp, window: &mut Window, cx: &mut Context<Self>) {
        self.step_address(-1, window, cx);
    }

    fn move_address_down(
        &mut self,
        _: &MoveAddressDown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_address(1, window, cx);
    }

    /// The mouse dragging an address by its handle has moved over address `over`'s row: the one
    /// dragged takes its place once the mouse is past its middle, the way it's going, so the
    /// row that made room isn't under the mouse to be passed back.
    fn drag_over(
        &mut self,
        over: EntityId,
        event: &DragMoveEvent<DraggedAddress>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dragged = event.drag(cx).field;
        if self.dragging != Some(dragged) {
            self.dragging = Some(dragged);
            cx.set_active_drag_cursor_style(CursorStyle::ClosedHand, window);
            debug_log(format_args!("dragging address {}", event.drag(cx).index));
            cx.notify();
        }
        let (y, bounds) = (event.event.position.y, event.bounds);
        if over == dragged || y < bounds.top() || y >= bounds.bottom() {
            return;
        }
        let (Some(from), Some(to)) = (self.index_of(dragged), self.index_of(over)) else {
            return;
        };
        let past = match from < to {
            true => y > bounds.center().y,
            false => y < bounds.center().y,
        };
        if past {
            self.move_address(from, to, cx);
        }
    }

    /// Takes address `index` off (not the empty one at the end).
    fn remove(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index + 1 >= self.addresses.len() {
            return;
        }
        let removed = self.addresses.remove(index);
        if removed.field.focus_handle(cx).is_focused(window) {
            let next = self.addresses[index].field.clone();
            window.focus(&next.focus_handle(cx), cx);
        }
        self.error = None;
        cx.notify();
    }

    /// What's written, as it's saved.
    fn edit(&self, cx: &App) -> ContactEdit {
        ContactEdit {
            id: self.id(),
            name: self.name.read(cx).text().to_string(),
            company: self.company.read(cx).text().to_string(),
            addresses: self
                .addresses
                .iter()
                .map(|address| address.field.read(cx).text().to_string())
                .collect(),
            picture: self.picture.clone(),
            language: self.language,
            signatures: (self.signatures.iter())
                .map(|(language, field)| (*language, field.read(cx).text().to_string()))
                .collect(),
        }
    }

    fn save(&mut self, _: &Save, _: &mut Window, cx: &mut Context<Self>) {
        let edit = self.edit(cx);
        match mail::mail(cx).update(cx, |mail, cx| mail.save_contact(&edit, cx)) {
            Ok(id) => cx.emit(ContactEditorEvent::Saved(id)),
            Err(error) => {
                log::warn!("couldn't save the contact: {error}");
                self.error = Some(error.to_string().into());
                cx.notify();
            }
        }
    }

    /// Chooses their picture in macOS's panel (none off screen: nothing reaches past the app).
    fn choose_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if crate::off_screen() {
            debug_log(format_args!("would choose a picture"));
            return;
        }
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = chosen.await
                && let Some(path) = paths.into_iter().next()
            {
                this.update_in(cx, |this, window, cx| this.take_picture(path, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Reads the picture at `path` (out of the way: a photo takes a moment), to be moved and
    /// zoomed under its circle, over the editor (`crop`).
    fn take_picture(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let read = cx.background_spawn(async move {
            let bytes = std::fs::read(&path)
                .map_err(|error| format!("Couldn't read {}: {error}", path.display()))?;
            contact_picture::load(&bytes)
        });
        self.take(read, window, cx);
    }

    /// Takes an image drawn in a message's text (`email_view/image_menu.rs`): read as it is
    /// (from the web again, its file, or the HTML's `data:` URL), out of the way, then under its
    /// circle, as a picture chosen in the panel is.
    pub fn take_image(
        &mut self,
        request: ImageRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let read = cx.background_spawn(async move {
            let bytes = images::bytes(&request)
                .map_err(|error| format!("Couldn't get the image: {error:#}."))?;
            contact_picture::load(&bytes)
        });
        self.take(read, window, cx);
    }

    /// The picture `read` reads, under its circle once it's read; what went wrong, if it can't be.
    fn take(
        &mut self,
        read: gpui::Task<Result<image::RgbaImage, String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            this.update_in(cx, |this, window, cx| {
                match read {
                    Ok(image) => this.crop(image, window, cx),
                    Err(error) => {
                        log::warn!("couldn't take the picture: {error}");
                        this.error = Some(error.into());
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// `image` under its circle, over the editor: Done keeps what's in it, as they're saved.
    fn crop(&mut self, image: image::RgbaImage, window: &mut Window, cx: &mut Context<Self>) {
        let crop = cx.new(|cx| PictureCrop::new(image, window, cx));
        let subscription = cx.subscribe_in(&crop, window, |this, _, event, window, cx| {
            match event {
                PictureCropEvent::Done(png, side) => {
                    log::info!("took a picture: {side}×{side}");
                    this.shown = Some(Arc::new(Image::from_bytes(ImageFormat::Png, png.clone())));
                    this.picture = PictureEdit::Set(png.clone());
                    this.error = None;
                }
                PictureCropEvent::Cancelled => {
                    debug_log(format_args!("cancelled cropping the picture"));
                }
            }
            this.cropping = None;
            window.focus(&this.focus_handle, cx);
            cx.notify();
        });
        self.error = None;
        self.cropping = Some((crop, subscription));
    }

    /// Takes their picture off, as they're saved.
    fn remove_picture(&mut self, cx: &mut Context<Self>) {
        self.shown = None;
        self.picture = PictureEdit::Remove;
        log::info!("took the picture off");
        cx.notify();
    }

    /// Their picture, a click on it choosing another, an image dropped on it taking that; Choose…
    /// under it, and Remove with one.
    fn render_picture(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let ring = theme.accent;
        let circle = div()
            .id("contact picture")
            .relative()
            .flex_none()
            .size(px(PICTURE + 8.))
            .p(px(2.))
            .rounded_full()
            .border_2()
            // An image dragged over it: ringed, for dropping there.
            .border_color(gpui::transparent_black())
            .cursor_pointer()
            .on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.choose_picture(window, cx)),
            )
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.border_color(ring))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                if let Some(path) = paths.paths().first() {
                    this.take_picture(path.clone(), window, cx);
                }
            }))
            // Without one of their own, their stand-in: a spammer's, or their face (a contact
            // being added has none yet).
            .child(margin::picture_of(
                PICTURE,
                self.shown
                    .clone()
                    .or_else(|| avatars::stand_in(self.contact.as_ref()?.id, cx)),
                theme,
            ))
            .child(position("contact picture".into()));
        let choose = small_button("choose picture".into(), "Choose…", theme).on_click(
            cx.listener(|this, _: &ClickEvent, window, cx| this.choose_picture(window, cx)),
        );
        let remove = self.shown.is_some().then(|| {
            small_button("remove picture".into(), "Remove", theme)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.remove_picture(cx)))
        });
        div()
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .child(circle)
            .child(div().flex().gap(px(6.)).child(choose).children(remove))
            .into_any_element()
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        cx.emit(ContactEditorEvent::Cancelled);
    }

    /// Whose an address is, if it's someone else's: it can't be this one's too.
    fn someone_elses(&self, text: &str, cx: &App) -> Option<SharedString> {
        let address = text.trim();
        if !address::is_valid(address) {
            return None;
        }
        let store = cx.global::<Store>();
        let theirs = store.contact_of(address).ok().flatten()?;
        if Some(theirs) == self.id() {
            return None;
        }
        let contact = store.contact(theirs).ok().flatten()?;
        Some(contacts::someone_elses(&address.to_lowercase(), contact.shown_name()).into())
    }

    fn render_addresses(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let count = self.addresses.len();
        // A handle on each but the empty field at the end, once there are two to put in order.
        let handles = self.movable() > 1;
        let rows = self.addresses.iter().enumerate().map(|(index, address)| {
            let text = address.field.read(cx).text().to_string();
            let empty = text.trim().is_empty();
            let last = index + 1 == count;
            let id = address.field.entity_id();
            // Being dragged: its place, empty, the address under the mouse.
            let dragged = self.dragging == Some(id);
            let hint = match dragged {
                true => None,
                false => self.someone_elses(&text, cx),
            };
            let handle = (handles && !last && !dragged && !empty)
                .then(|| self.render_handle(index, id, &text, theme));
            let remove = (!last && !dragged).then(|| {
                div()
                    .id(SharedString::from(format!("remove address {index}")))
                    .relative()
                    .flex_none()
                    .p(px(5.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.remove(index, window, cx)
                    }))
                    .child(icon("icons/x.svg", 14., theme.icon))
                    .child(position(format!("remove address {index}")))
            });
            let width = self.field_width.clone();
            let field = div()
                .flex_1()
                .min_w_0()
                .relative()
                .flex()
                .child(match dragged {
                    true => slot_box(address.field.clone().into_any_element(), theme),
                    false => field_box(address.field.clone().into_any_element(), theme),
                })
                .child(
                    canvas(
                        move |bounds, _, _| {
                            width.set(bounds.size.width);
                            layout::log_position(format!("address field {index}"), bounds.center())
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                );
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                // Another address dragged over it: it makes room as the mouse passes its middle.
                .when(!last, |row| {
                    row.on_drag_move::<DraggedAddress>(cx.listener(
                        move |this, event: &DragMoveEvent<DraggedAddress>, window, cx| {
                            this.drag_over(id, event, window, cx)
                        },
                    ))
                })
                .child(
                    // Its handle in the gap left of the fields, so they line up with the
                    // name's: as tall as the field (stretched), as the one dragged has it.
                    div()
                        .flex()
                        .ml(px(-(HANDLE + HANDLE_GAP)))
                        .child(
                            div()
                                .flex_none()
                                .w(px(HANDLE))
                                .mr(px(HANDLE_GAP))
                                .flex()
                                .children(handle),
                        )
                        .child(field)
                        .child(
                            div()
                                .flex_none()
                                .ml(px(10.))
                                .w(px(24.))
                                .flex()
                                .items_center()
                                .children(remove),
                        ),
                )
                .children(hint.map(|hint| {
                    div()
                        .text_size(ui_px(12.))
                        .child(div().text_color(theme.danger).child(hint))
                }))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(rows)
            .into_any_element()
    }

    /// Address `index`'s handle (its field `field`, `text` in it): dragged, the address goes
    /// with the mouse, the others making room for it (`drag_over`); under the mouse, a tooltip
    /// says so, and that ⌥↑ and ⌥↓ move it too.
    fn render_handle(
        &self,
        index: usize,
        field: EntityId,
        text: &str,
        theme: &Theme,
    ) -> AnyElement {
        let dragged = DraggedAddress {
            field,
            index,
            text: text.to_string().into(),
            width: self.field_width.get(),
        };
        div()
            .id(SharedString::from(format!("address handle {index}")))
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .cursor_grab()
            .hover(|style| style.bg(theme.hover))
            .tooltip(ui::tooltip_text("Drag to reorder, or ⌥↑ and ⌥↓"))
            .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
            .child(icon("icons/grip-vertical.svg", 16., theme.placeholder))
            .child(position(format!("address handle {index}")))
            .into_any_element()
    }

    /// The language mail to them starts in: a button showing it, a click picking the next one,
    /// and where it comes from while none's picked (`languages::source`).
    fn render_language(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let (language, rule) = self.language(cx);
        let note = match self.language {
            Some(_) => "Mail to them starts in it.".to_string(),
            None => format!("Mail to them starts in it: {}.", languages::source(rule)),
        };
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .id("contact language")
                    .relative()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(12.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.surface)
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.hover))
                    .text_size(ui_px(15.))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.next_language(cx)))
                    .child(icon("icons/languages.svg", 15., theme.icon))
                    .child(language.label())
                    .child(icon("icons/chevron-down.svg", 13., theme.icon))
                    .child(position("contact language".into())),
            )
            .child(
                div()
                    .min_w_0()
                    .text_size(ui_px(13.))
                    .text_color(theme.secondary_text)
                    .child(note),
            )
            .into_any_element()
    }

    /// My signatures, one for each language, under its name.
    fn render_signatures(&self, theme: &Theme) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .children(self.signatures.iter().map(|(language, field)| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(ui_px(12.))
                            .text_color(theme.placeholder)
                            .child(language.label()),
                    )
                    .child(
                        div()
                            .flex()
                            .relative()
                            .child(field_box(field.clone().into_any_element(), theme))
                            .child(position(format!("{} signature", language.code()))),
                    )
            }))
            .into_any_element()
    }

    fn render_buttons(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &theme(cx).clone();
        div()
            .mt(px(26.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().flex_1())
            .child(
                ui::key_button("cancel contact", "Cancel", "Esc", ButtonKind::Plain, theme)
                    .relative()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel(cx)))
                    .child(position("cancel contact button".into())),
            )
            .child(
                ui::key_button("save contact", "Save", "⌘S", ButtonKind::Primary, theme)
                    .relative()
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.save(&Save, window, cx)
                        }),
                    )
                    .child(position("save contact button".into())),
            )
            .into_any_element()
    }
}

/// An address dragged by its handle (`ContactEditor::render_handle`): its field's, and its
/// place as the drag started; drawn under the mouse meanwhile, lifted off the sheet.
#[derive(Clone)]
struct DraggedAddress {
    field: EntityId,
    index: usize,
    text: SharedString,
    /// Its field's.
    width: Pixels,
}

impl Render for DraggedAddress {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        // As its row has it, the handle where the mouse took it, the field in a box.
        div()
            .flex()
            .font_family(theme::SANS)
            .text_color(theme.text)
            .child(
                div()
                    .flex_none()
                    .w(px(HANDLE))
                    .mr(px(HANDLE_GAP))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon("icons/grip-vertical.svg", 16., theme.icon)),
            )
            .child(
                div()
                    .w(self.width)
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .px(px(12.))
                    .py(px(7.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.surface)
                    .shadow(theme::card_shadow(&theme))
                    .text_size(ui_px(15.))
                    .line_height(ui_px(22.))
                    .child(self.text.clone()),
            )
    }
}

/// A field on the editor's sheet, in a box.
fn field_box(field: AnyElement, theme: &Theme) -> AnyElement {
    div()
        .flex_1()
        .min_w_0()
        .px(px(12.))
        .py(px(7.))
        .rounded(px(8.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.surface)
        .text_size(ui_px(15.))
        .line_height(ui_px(22.))
        .child(field)
        .into_any_element()
}

/// Where an address being dragged was, and goes if it's let go: its box as large, empty and
/// sunk into the sheet (its field kept, unseen, so it keeps the keyboard).
fn slot_box(field: AnyElement, theme: &Theme) -> AnyElement {
    div()
        .flex_1()
        .min_w_0()
        .px(px(12.))
        .py(px(7.))
        .rounded(px(8.))
        .border_1()
        .border_color(theme.hover)
        .bg(theme.hover)
        .text_size(ui_px(15.))
        .line_height(ui_px(22.))
        .child(div().opacity(0.).child(field))
        .into_any_element()
}

fn label(text: &'static str, theme: &Theme) -> impl IntoElement {
    div()
        .mb(px(6.))
        .text_size(ui_px(12.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(theme.secondary_text)
        .child(text)
}

fn small_button(id: String, text: &'static str, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    div()
        .id(SharedString::from(id.clone()))
        .relative()
        .flex_none()
        .px(px(8.))
        .py(px(3.))
        .rounded(px(6.))
        .border_1()
        .border_color(theme.border)
        .cursor_pointer()
        .hover(|style| style.bg(theme.hover))
        .text_size(ui_px(12.))
        .child(text)
        .child(position(id))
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

impl Focusable for ContactEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ContactEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        // An address let go: in the place it was dragged to.
        if self.dragging.is_some() && !cx.has_active_drag() {
            self.dragging = None;
        }
        let mine = self.mine();
        let title = match &self.contact {
            Some(_) if mine => "Edit my card",
            Some(_) => "Edit contact",
            None => "New contact",
        };
        let addresses = self.render_addresses(&theme, cx);
        // Mine, my signatures; anyone else's, their language.
        let last = if mine {
            div()
                .child(div().h(px(20.)))
                .child(label(
                    "Signatures, under each message in its language",
                    &theme,
                ))
                .child(self.render_signatures(&theme))
        } else {
            div()
                .child(div().h(px(20.)))
                .child(label("Language", &theme))
                .child(self.render_language(&theme, cx))
        };
        let picture = self.render_picture(&theme, cx);
        let buttons = self.render_buttons(cx);
        let sheet = div()
            .px(px(SHEET_PADDING_X))
            .py(px(26.))
            .bg(theme.sheet)
            .shadow(theme::card_shadow(&theme))
            .flex()
            .gap(px(PICTURE_GAP))
            .child(picture)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(label("Name", &theme))
                    .child(
                        div()
                            .flex()
                            .child(field_box(self.name.clone().into_any_element(), &theme)),
                    )
                    .child(div().h(px(20.)))
                    .child(label("Company", &theme))
                    .child(
                        div()
                            .flex()
                            .child(field_box(self.company.clone().into_any_element(), &theme)),
                    )
                    .child(div().h(px(20.)))
                    .child(label(
                        if mine {
                            "Addresses: mail is sent from the first"
                        } else {
                            "Addresses"
                        },
                        &theme,
                    ))
                    .child(addresses)
                    .child(last)
                    .children(self.error.clone().map(|error| {
                        div()
                            .mt(px(14.))
                            .text_size(ui_px(14.))
                            .child(div().text_color(theme.danger).child(error))
                    }))
                    .child(buttons),
            );
        let cropping = self.cropping.as_ref().map(|(crop, _)| crop.clone());
        div()
            .id("contact editor")
            .key_context("ContactEditor")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::save))
            .on_action(cx.listener(Self::next_field))
            .on_action(cx.listener(Self::previous_field))
            .on_action(cx.listener(Self::move_address_up))
            .on_action(cx.listener(Self::move_address_down))
            .on_drop(cx.listener(|this, dragged: &DraggedAddress, _, cx| {
                this.dragging = None;
                let at = this.index_of(dragged.field);
                debug_log(format_args!(
                    "dropped address {} at {}",
                    dragged.index,
                    at.map_or("nowhere".into(), |at| at.to_string())
                ));
                cx.notify();
            }))
            // Return in a field saves it.
            .on_action(
                cx.listener(|this, _: &text_field::Newline, window, cx| {
                    this.save(&Save, window, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if this.cropping.is_none() {
                        window.focus(&this.focus_handle, cx)
                    }
                }),
            )
            .relative()
            .size_full()
            .font_family(theme::SANS)
            .text_color(theme.text)
            .child(
                div()
                    .id("contact editor page")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(
                        // In the lists' and messages' column.
                        div().w_full().flex().justify_center().child(
                            div()
                                .w(px(Layout::for_window(window).sheet_width))
                                // The page's room at the top, over the title.
                                .pt(px(ui::PAGE_TOP))
                                .pb(px(120.))
                                .child(
                                    div()
                                        .mb(px(24.))
                                        .text_size(ui_px(26.))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .child(title),
                                )
                                .child(sheet),
                        ),
                    ),
            )
            // A picture chosen, moved and zoomed under its circle, over it all.
            .children(cropping)
    }
}
