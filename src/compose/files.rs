//! The files a message carries while it's written (doc/attachments.md, Writing; the operator's
//! pick in `references/compose-attachments.html`, Rows, a remove on each): the box a message
//! shows when it's read, under the text and what it forwards, above the band. "N attachments"
//! on its line at the left, "Attach files…" at its right where reading has Save all (an
//! interface link: no hover effect); a row a file, its kind's icon, its name over its size and
//! state, a × at its right, always there.
//!
//! Files come from macOS's panel (⇧⌘A, the band's paperclip, "Attach files…"), dropped on the
//! sheet, or pasted (⌘V with files copied in Finder; an image with no file is `Image.png`).
//! Each is copied at once beside the database (`Store::attach_file`): the draft is saved first
//! if it wasn't, and a draft with files isn't blank. A forward carries the message's files and
//! the inline images its text shows (`carried`): the server's already, kept as the forward's
//! rows as it's first saved.
//!
//! The sync uploads each before the draft's next revision (`sync.rs`, `uploads.rs`): its row
//! says "Waiting to upload", "Uploading… 40%" (the accent's line along its foot), or why it
//! couldn't be. Once the server's limits are known (read as the sync connects), a file over
//! them is refused as it's attached, one attached before is red ("Too large for your server",
//! and why under the rows), and Send is refused till it's removed. Nothing's refused while
//! they're not known.
//!
//! From the keyboard: ↓ from the text's last line (or the forwarded message's) goes into the
//! box, the row it's on a selected pill's look; ↑ and ↓ move, ⌫ removes, Return opens, ↑ from
//! the first row or Escape goes back to the text. A click on a row puts the keys there, a
//! double-click opens it. A remove is for good: attaching the file again brings it back.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context as _, Result};
use chrono::Utc;
use gpui::{
    AnyElement, App, ClickEvent, ClipboardEntry, Context, DragMoveEvent, ExternalPaths, Focusable,
    Global, KeyBinding, MouseButton, PathPromptOptions, SharedString, Window, actions, canvas, div,
    prelude::*, px, relative,
};

use super::{ComposeView, Field};
use crate::LogErr;
use crate::attachments;
use crate::debug_log;
use crate::email_view::{
    BOX_ABOVE, BOX_INSET, BOX_LINE, BOX_TOP, LABEL_HEIGHT, LABEL_PADDING, ROW_BUTTON,
    ROW_BUTTON_OUT, ROW_PADDING, SHEET_PADDING, box_line,
};
use crate::format;
use crate::layout::log_position;
use crate::mail;
use crate::memo;
use crate::rich::{self, Rich};
use crate::store::{Attachment, Email, EmailId, Store};
use crate::theme::{Theme, ui_px};
use crate::ui::{self, icon};
use crate::uploads;

actions!(
    compose_files,
    [
        AttachFiles,
        PasteFiles,
        FileUp,
        FileDown,
        RemoveFile,
        OpenFile,
        LeaveFiles
    ]
);

/// Bound after the text field's: ⌘V in a field is as deep as its own, and the later wins.
pub(super) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        // Apple Mail's Attach Files.
        KeyBinding::new("cmd-shift-a", AttachFiles, Some("Compose")),
        // Files copied in Finder, or an image with no file: attached. Anything else is the
        // field's to paste.
        KeyBinding::new("cmd-v", PasteFiles, Some("Compose > TextField")),
    ]);
    let context = Some("ComposeFiles");
    cx.bind_keys([
        KeyBinding::new("up", FileUp, context),
        KeyBinding::new("down", FileDown, context),
        KeyBinding::new("backspace", RemoveFile, context),
        KeyBinding::new("delete", RemoveFile, context),
        KeyBinding::new("enter", OpenFile, context),
        KeyBinding::new("escape", LeaveFiles, context),
    ]);
}

/// Off screen, the files macOS's panel would give (none opens there): the tests' to set.
#[derive(Default)]
pub struct PanelFiles(pub Vec<PathBuf>);

impl Global for PanelFiles {}

/// How often the box is drawn again while its files wait to upload.
const UPLOAD_REDRAW: Duration = Duration::from_millis(250);

/// The slot files dragged over the sheet will go in.
const SLOT_HEIGHT: f32 = 52.;

/// What the server takes, once the sync has read it (`sync::connect`): none known, nothing's
/// refused.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Limits {
    /// The most one upload may be (`maxSizeUpload`).
    pub upload: Option<u64>,
    /// The most a message's attachments may be together (`maxSizeAttachmentsPerEmail`).
    pub message: Option<u64>,
}

impl Limits {
    fn read(cx: &App) -> Limits {
        let store = cx.global::<Store>();
        let read = |key: &str| {
            (store.sync_value(key).ok().flatten()).and_then(|value| value.parse::<u64>().ok())
        };
        Limits {
            upload: read(crate::sync::MAX_UPLOAD),
            message: read(crate::sync::MAX_ATTACHMENTS),
        }
    }

    /// Why a file of `size` named `name` is too large, with `before` attached already: over
    /// what one upload may be (`uploading`: it's still to upload), or with them over what a
    /// message may carry.
    fn refusal(&self, name: &str, size: u64, before: u64, uploading: bool) -> Option<String> {
        let words = |limit: u64, how: &str| {
            let size = format::size(size);
            format!(
                "{name} is {size}, and your server takes {} {how}.",
                format::size(limit)
            )
        };
        if let Some(limit) = self.upload.filter(|limit| uploading && size > *limit) {
            return Some(words(limit, "a file"));
        }
        let limit = self.message.filter(|limit| before + size > *limit)?;
        Some(words(limit, "with a message"))
    }
}

/// What of `files` (all that's sent) is over the server's `limits`: each such file, and what to
/// say of the first. A file still to upload over what one upload may be; the files together
/// over what a message may carry, from the first that takes them over.
pub(super) fn over_limits(files: &[&Attachment], limits: Limits) -> (HashSet<i64>, Option<String>) {
    let mut over = HashSet::new();
    let mut first = None;
    let mut total = 0;
    for file in files {
        let uploading = file.blob_id.is_none();
        match limits.refusal(&file.name, file.size, total, uploading) {
            Some(why) => {
                over.insert(file.id);
                first.get_or_insert(why);
            }
            None => total += file.size,
        }
    }
    (over, first)
}

/// What a forward of `email` carries, as its text `forwarded` shows it: the message's files,
/// and the inline images the text shows (`Rich::inline_images`); not the decoration the text
/// left out. An inline image the message's text doesn't show at all goes as a file.
pub(super) fn carried(email: &Email, forwarded: &Rich) -> Vec<Attachment> {
    let message = rich::shown(email).inline_images();
    let shows = forwarded.inline_images();
    (email.attachments.iter())
        .filter_map(|file| match &file.content_id {
            None => Some(file.clone()),
            Some(id) if shows.contains_key(id) => Some(file.clone()),
            Some(id) if message.contains_key(id) => None,
            Some(_) => Some(Attachment {
                content_id: None,
                ..file.clone()
            }),
        })
        .collect()
}

/// Of a draft's `files`, those the box lists, in order: each file, and of its inline images,
/// those the text shows (`inline`, with their alt text) that name their file, as reading lists
/// them. One the text doesn't show any more isn't listed, nor sent.
pub(super) fn listed<'a>(
    files: &'a [Attachment],
    inline: &HashMap<String, String>,
) -> Vec<&'a Attachment> {
    (files.iter())
        .filter(|file| match &file.content_id {
            None => true,
            Some(id) => {
                (inline.get(id)).is_some_and(|alt| attachments::names_file(alt, &file.name))
            }
        })
        .collect()
}

/// Of a draft's `files`, those that are sent: each file, and the inline images the text shows.
fn sent<'a>(files: &'a [Attachment], inline: &HashMap<String, String>) -> Vec<&'a Attachment> {
    (files.iter())
        .filter(|file| (file.content_id.as_ref()).is_none_or(|id| inline.contains_key(id)))
        .collect()
}

/// How a file of `extension`'s image, pasted, is named.
fn pasted_name(format: gpui::ImageFormat) -> String {
    use gpui::ImageFormat::*;
    let extension = match format {
        Png => "png",
        Jpeg => "jpg",
        Webp => "webp",
        Gif => "gif",
        Svg => "svg",
        Bmp => "bmp",
        Tiff => "tiff",
        Ico => "ico",
        Pnm => "pnm",
    };
    format!("Image.{extension}")
}

impl ComposeView {
    /// The inline images the text shows (and the forwarded message's, under the signature),
    /// by content id, with their alt text.
    fn text_inline_images(&self, cx: &App) -> HashMap<String, String> {
        if self.files.iter().all(|file| file.content_id.is_none()) {
            return HashMap::new();
        }
        let mut inline = self.body.read(cx).rich_text().inline_images();
        if let Some((field, _)) = &self.under_signature {
            for (id, alt) in field.read(cx).rich_text().inline_images() {
                inline.entry(id).or_insert(alt);
            }
        }
        inline
    }

    /// The files the box lists (`listed`).
    pub(super) fn listed_files(&self, cx: &App) -> Vec<Attachment> {
        let inline = self.text_inline_images(cx);
        listed(&self.files, &inline).into_iter().cloned().collect()
    }

    /// Whether the message has any file: a message with one isn't blank.
    pub(super) fn has_files(&self) -> bool {
        !self.files.is_empty()
    }

    /// The draft's files as the database has them now (uploaded since, say).
    pub(super) fn reload_files(&mut self, cx: &App) {
        if self.carrying {
            return;
        }
        let Some(id) = self.draft_id else {
            return;
        };
        let store = cx.global::<Store>();
        if let Some(files) = store
            .attachments(id)
            .log_err("read the draft's attachments")
        {
            self.files = files;
        }
    }

    /// A forward's files, kept as its draft's rows now that it's saved as `id`.
    pub(super) fn carry_files(&mut self, id: EmailId, cx: &mut App) {
        if !self.carrying {
            return;
        }
        self.carrying = false;
        let store = cx.global::<Store>();
        match store.carry_attachments(id, &self.files) {
            Ok(rows) => {
                debug_log(format_args!(
                    "compose: carried {} forwarded attachments",
                    rows.len()
                ));
                self.files = rows;
            }
            Err(error) => {
                log::error!("couldn't carry the forward's attachments: {error:#}");
                self.files_notice =
                    Some(format!("Couldn't keep the forwarded files: {error:#}").into());
                self.files.clear();
            }
        }
    }

    /// The draft, saved now if it wasn't (for a file to be attached to): its id.
    fn ensure_saved(&mut self, cx: &mut Context<Self>) -> Result<EmailId> {
        if let Some(id) = self.draft_id {
            return Ok(id);
        }
        self.touched = true;
        let draft = self.draft(cx);
        let id = (cx.global::<Store>())
            .save_draft(None, &draft, Utc::now())
            .context("Couldn't save the draft")?;
        log::debug!("saved draft {id}");
        self.draft_id = Some(id);
        self.saved = Some(draft);
        self.carry_files(id, cx);
        Ok(id)
    }

    /// ⇧⌘A, the band's paperclip, "Attach files…": macOS's panel, several files at once, no
    /// folders. Off screen, the files the tests gave (`PanelFiles`).
    pub(super) fn attach_files(
        &mut self,
        _: &AttachFiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_band_menu(cx);
        if crate::off_screen() {
            let paths =
                (cx.try_global::<PanelFiles>()).map_or_else(Vec::new, |files| files.0.clone());
            debug_log(format_args!(
                "compose: the panel gave {} files",
                paths.len()
            ));
            return self.attach_paths(paths, window, cx);
        }
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Attach".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = chosen.await {
                this.update_in(cx, |this, window, cx| this.attach_paths(paths, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// ⌘V in a field: files copied in Finder are attached, and an image with no file (a
    /// screenshot) as `Image.png`; anything else is the field's to paste.
    pub(super) fn paste_files(
        &mut self,
        _: &PasteFiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = cx.read_from_clipboard() else {
            return cx.propagate();
        };
        let mut paths = Vec::new();
        let mut image = None;
        let mut text = false;
        for entry in item.entries() {
            match entry {
                ClipboardEntry::ExternalPaths(external) => {
                    paths.extend(external.paths().iter().cloned())
                }
                ClipboardEntry::Image(picture) => image = Some(picture.clone()),
                ClipboardEntry::String(_) => text = true,
            }
        }
        if !paths.is_empty() {
            debug_log(format_args!("compose: pasted {} files", paths.len()));
            return self.attach_paths(paths, window, cx);
        }
        match image.filter(|_| !text) {
            Some(image) => {
                debug_log(format_args!("compose: pasted an image"));
                let name = pasted_name(image.format);
                self.attach(&name, cx, |store, id| {
                    store.attach_data(id, &name, image.format.mime_type(), &image.bytes)
                });
                cx.notify();
            }
            None => cx.propagate(),
        }
    }

    /// Files dropped on the sheet, from Finder.
    pub(super) fn drop_files(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dropping = None;
        debug_log(format_args!(
            "compose: dropped {} files",
            paths.paths().len()
        ));
        self.attach_paths(paths.paths().to_vec(), window, cx);
    }

    /// Files dragged over the sheet (`over`: still over it): the box shows where they'll go.
    pub(super) fn drag_files(
        &mut self,
        event: &DragMoveEvent<ExternalPaths>,
        cx: &mut Context<Self>,
    ) {
        let over = event.bounds.contains(&event.event.position);
        let dropping = over.then(|| event.drag(cx).paths().len());
        if dropping != self.dropping {
            self.dropping = dropping;
            cx.notify();
        }
    }

    /// Attaches the files at `paths`, each as it is now. A folder is refused, and once the
    /// server's limits are known a file over them; what's refused is said under the rows.
    pub(super) fn attach_paths(
        &mut self,
        paths: Vec<PathBuf>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.files_notice = None;
        for path in paths {
            let name = (path.file_name()).map_or_else(
                || path.display().to_string(),
                |name| name.to_string_lossy().into(),
            );
            let size = std::fs::metadata(&path).map_or(0, |meta| meta.len());
            let limits = Limits::read(cx);
            let inline = self.text_inline_images(cx);
            let before: u64 = sent(&self.files, &inline)
                .iter()
                .map(|file| file.size)
                .sum();
            if !path.is_dir()
                && let Some(why) = limits.refusal(&name, size, before, true)
            {
                log::info!("refused attaching a file: too large for the server");
                self.files_notice = Some(why.into());
                continue;
            }
            self.attach(&name, cx, |store, id| store.attach_file(id, &path));
        }
        cx.notify();
    }

    /// Attaches a file to the draft, saved first: `attach` makes its row. What fails is said
    /// under the rows.
    fn attach(
        &mut self,
        name: &str,
        cx: &mut Context<Self>,
        attach: impl FnOnce(&Store, EmailId) -> Result<Attachment>,
    ) {
        let attached = self
            .ensure_saved(cx)
            .and_then(|id| attach(cx.global::<Store>(), id));
        match attached {
            Ok(file) => {
                debug_log(format_args!("compose: attached attachment {}", file.id));
                self.reload_files(cx);
                mail::draft_changed(cx);
                self.watch_uploads(cx);
            }
            Err(error) => {
                log::warn!("couldn't attach a file: {error:#}");
                let why = format!("{error:#}");
                self.files_notice = Some(
                    match why.as_str() {
                        "A folder can't be attached" => {
                            format!("{name}: a folder can't be attached")
                        }
                        _ => format!("Couldn't attach {name}: {why}"),
                    }
                    .into(),
                );
            }
        }
    }

    /// Takes `file` off the message, for good.
    fn remove_file(&mut self, file: &Attachment, window: &mut Window, cx: &mut Context<Self>) {
        self.files_notice = None;
        if self.carrying {
            self.files.retain(|carried| carried.id != file.id);
            debug_log(format_args!("compose: left out attachment {}", file.id));
            self.edited(cx);
        } else if let Some(id) = self.draft_id {
            match cx.global::<Store>().remove_attachment(id, file.id) {
                Ok(()) => {
                    debug_log(format_args!("compose: removed attachment {}", file.id));
                    self.reload_files(cx);
                    mail::draft_changed(cx);
                }
                Err(error) => {
                    self.files_notice =
                        Some(format!("Couldn't remove {}: {error:#}", file.name).into());
                }
            }
        }
        let left = self.listed_files(cx).len();
        if self.files_focus.is_focused(window) {
            match left {
                0 => self.leave_files(&LeaveFiles, window, cx),
                left => self.file_row = self.file_row.min(left - 1),
            }
        }
        cx.notify();
    }

    /// Opens `file` in its app: a file attached here from its copy, a forward's downloaded
    /// first, as reading opens one.
    fn open_file(&mut self, file: Attachment, cx: &mut Context<Self>) {
        self.files_notice = None;
        let view = cx.entity().downgrade();
        crate::downloads::fetch(&file.clone(), cx, move |result, cx| {
            let opened = (result.clone())
                .map_err(anyhow::Error::msg)
                .and_then(|path| attachments::open_file(path, &file));
            let Err(error) = opened else {
                return;
            };
            log::error!("failed to open {}: {error:#}", file.name);
            let notice = format!("Couldn't open {}: {error:#}", file.name);
            cx.defer(move |cx| {
                view.update(cx, |this, cx| {
                    this.files_notice = Some(notice.into());
                    cx.notify();
                })
                .ok();
            });
        });
    }

    /// ↓ from the text's last line (or the forwarded message's), with files: the keys on the
    /// first row. Whether there was one.
    pub(super) fn focus_files(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.listed_files(cx).is_empty() {
            return false;
        }
        self.finish_typing(self.last_field, window, cx);
        self.file_row = 0;
        window.focus(&self.files_focus, cx);
        debug_log(format_args!("compose: keys on the attachments"));
        cx.notify();
        true
    }

    /// ↑ from the first row, Escape: the keys back at the end of the text (the forwarded
    /// message's, with one).
    fn leave_files(&mut self, _: &LeaveFiles, window: &mut Window, cx: &mut Context<Self>) {
        match &self.under_signature {
            Some((field, _)) => {
                let field = field.clone();
                window.focus(&field.focus_handle(cx), cx);
                field.update(cx, |field, cx| field.move_cursor_to(true, window, cx));
            }
            None => self.focus_field(Field::Body, true, window, cx),
        }
        debug_log(format_args!("compose: keys back in the text"));
        cx.notify();
    }

    fn file_up(&mut self, _: &FileUp, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_row == 0 {
            return self.leave_files(&LeaveFiles, window, cx);
        }
        self.file_row -= 1;
        debug_log(format_args!("compose: attachment row {}", self.file_row));
        cx.notify();
    }

    fn file_down(&mut self, _: &FileDown, _: &mut Window, cx: &mut Context<Self>) {
        let rows = self.listed_files(cx).len();
        if self.file_row + 1 < rows {
            self.file_row += 1;
            debug_log(format_args!("compose: attachment row {}", self.file_row));
            cx.notify();
        }
    }

    fn remove_file_at_keys(&mut self, _: &RemoveFile, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(file) = self.listed_files(cx).get(self.file_row).cloned() {
            self.remove_file(&file, window, cx);
        }
    }

    fn open_file_at_keys(&mut self, _: &OpenFile, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(file) = self.listed_files(cx).get(self.file_row).cloned() {
            self.open_file(file, cx);
        }
    }

    /// Whether a file of the draft's waits to upload: the box is drawn again as it goes.
    fn waits_to_upload(&self) -> bool {
        !self.carrying
            && self.draft_id.is_some()
            && (self.files.iter()).any(|file| file.blob_id.is_none() && file.path.is_some())
    }

    /// Draws the box again, the files as the database has them, while any waits to upload.
    pub(super) fn watch_uploads(&mut self, cx: &mut Context<Self>) {
        if self._uploads.is_some() || !self.waits_to_upload() {
            return;
        }
        self._uploads = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(UPLOAD_REDRAW).await;
                let going = this.update(cx, |this, cx| {
                    let before = this.files.clone();
                    this.reload_files(cx);
                    let uploading =
                        (this.files.iter()).any(|file| uploads::progress(file.id).is_some());
                    if uploading || this.files != before {
                        cx.notify();
                    }
                    this.waits_to_upload()
                });
                if !going.unwrap_or(false) {
                    this.update(cx, |this, _| this._uploads = None).ok();
                    return;
                }
            }
        }));
    }

    /// Why the message can't be sent for its files: one over the server's limits, or one
    /// whose copy here is gone before it was uploaded.
    pub(super) fn files_refusal(&self, cx: &App) -> Option<String> {
        let inline = self.text_inline_images(cx);
        let sent = sent(&self.files, &inline);
        let (over, _) = over_limits(&sent, Limits::read(cx));
        if let Some(file) = sent.iter().find(|file| over.contains(&file.id)) {
            return Some(format!(
                "{} is too large for your server: remove it to send the message.",
                file.name
            ));
        }
        let missing = (sent.iter()).find(|file| {
            file.blob_id.is_none() && !file.path.as_ref().is_some_and(|path| path.exists())
        })?;
        Some(format!(
            "{} is missing: attach it again, or remove it.",
            missing.name
        ))
    }

    /// The box, under the text and what it forwards: none without files, but while files are
    /// dragged over the sheet or something's said of them.
    pub(super) fn render_files(
        &mut self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let inline = self.text_inline_images(cx);
        let listed: Vec<Attachment> = listed(&self.files, &inline).into_iter().cloned().collect();
        if self.dropping.is_some() && !cx.has_active_drag() {
            self.dropping = None;
        }
        let dropping = self.dropping;
        let (over, why) = over_limits(&sent(&self.files, &inline), Limits::read(cx));
        let notice = self.files_notice.clone().or(why.map(SharedString::from));
        if listed.is_empty() && dropping.is_none() && notice.is_none() {
            return None;
        }
        let keys_on = self.files_focus.is_focused(window);
        if keys_on && self.file_row >= listed.len() {
            self.file_row = listed.len().saturating_sub(1);
        }
        let words = match listed.len() {
            0 => "Attachments".to_string(),
            1 => "1 attachment".to_string(),
            count => format!("{count} attachments"),
        };
        let mut rows = Vec::new();
        for (at, file) in listed.iter().enumerate() {
            let selected = keys_on && at == self.file_row;
            let after_selected = keys_on && at == self.file_row + 1;
            if at > 0 && !selected && !after_selected {
                rows.push(memo::hairline(theme));
            }
            rows.push(self.render_file(at, file, over.contains(&file.id), selected, theme, cx));
        }
        let inside = SHEET_PADDING - BOX_INSET;
        let ink = match dropping {
            Some(_) => theme.accent,
            None => theme.forward_ink,
        };
        let label = div()
            .absolute()
            .top(px((BOX_LINE - LABEL_HEIGHT) / 2.))
            .left(px(inside - LABEL_PADDING))
            .h(px(LABEL_HEIGHT))
            .px(px(LABEL_PADDING))
            .flex()
            .items_center()
            .gap(px(6.))
            .bg(theme.sheet)
            .text_size(ui_px(13.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(ink)
            .child(icon("icons/paperclip.svg", 15., ink))
            .child(words);
        let attach = div()
            .id("compose attach files")
            .absolute()
            .top(px((BOX_LINE - LABEL_HEIGHT) / 2.))
            .right(px(inside - LABEL_PADDING))
            .h(px(LABEL_HEIGHT))
            .px(px(LABEL_PADDING))
            .flex()
            .items_center()
            .bg(theme.sheet)
            .text_size(ui_px(13.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(theme.accent)
            .cursor_pointer()
            // The keyboard stays where it is.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.attach_files(&AttachFiles, window, cx)
            }))
            .child("Attach files…")
            .child(position("compose attach files".into()));
        let slot = dropping.map(|count| {
            let words = match count {
                1 => "Drop to attach 1 file".to_string(),
                count => format!("Drop to attach {count} files"),
            };
            div()
                .when(!listed.is_empty(), |this| this.mt(px(10.)))
                .h(px(SLOT_HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .rounded(px(8.))
                .border(px(1.5))
                .border_dashed()
                .border_color(theme.accent)
                .bg(theme.accent.opacity(0.07))
                .text_size(ui_px(14.))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(theme.accent)
                .child(icon("icons/plus.svg", 18., theme.accent))
                .child(words)
        });
        let notice = notice.map(|notice| {
            div()
                .mt(px(12.))
                .text_size(ui_px(13.))
                .text_color(theme.danger)
                .child(notice)
        });
        let line = box_line(theme).when(dropping.is_some(), |line| line.border_color(theme.accent));
        Some(
            div()
                .id("compose attachments")
                .key_context("ComposeFiles")
                .track_focus(&self.files_focus)
                .on_action(cx.listener(Self::file_up))
                .on_action(cx.listener(Self::file_down))
                .on_action(cx.listener(Self::remove_file_at_keys))
                .on_action(cx.listener(Self::open_file_at_keys))
                .on_action(cx.listener(Self::leave_files))
                .relative()
                .mt(px(BOX_ABOVE))
                .mx(px(-inside))
                .px(px(inside))
                .pt(px(BOX_LINE + BOX_TOP))
                .pb(px(inside))
                .cursor_default()
                // Not the sheet's: a click here doesn't take the cursor to the text's end.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(line)
                .child(label)
                .child(attach)
                .child(div().flex().flex_col().children(rows))
                .children(slot)
                .children(notice)
                .child(position("compose attachments".into()))
                .into_any_element(),
        )
    }

    /// `file`'s row, the `at`th: its kind's icon, its name over its size and state (`over`:
    /// the server's limits), its remove, and while it uploads, how far it's got along its foot.
    /// `selected`: the keys are on it.
    fn render_file(
        &self,
        at: usize,
        file: &Attachment,
        over: bool,
        selected: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let progress = uploads::progress(file.id).filter(|_| file.blob_id.is_none());
        let missing = || !file.path.as_ref().is_some_and(|path| path.exists());
        let (state, bad): (Option<String>, bool) = if file.blob_id.is_some() {
            (None, false)
        } else if over {
            (Some("Too large for your server".into()), true)
        } else if let Some((sent, total)) = progress {
            let percent = (sent * 100).checked_div(total).unwrap_or(0).min(99);
            (Some(format!("Uploading… {percent}%")), false)
        } else if missing() {
            (Some("File missing".into()), true)
        } else if let Some(error) = uploads::failure(file.id) {
            (Some(format!("Couldn't upload: {error}")), true)
        } else {
            (Some("Waiting to upload".into()), false)
        };
        let come = progress
            .filter(|(_, total)| *total > 0)
            .map(|(sent, total)| (sent as f32 / total as f32).clamp(0., 1.));
        let id = file.id;
        let (removed, opened) = (file.clone(), file.clone());
        let hover = theme.hover;
        let glyph = match selected {
            true => theme.pill_text,
            false => theme.icon,
        };
        let remove = div()
            .id(("remove attachment", id as u64))
            .flex_none()
            .size(px(ROW_BUTTON))
            .mr(px(if selected { -4. } else { -ROW_BUTTON_OUT }))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(7.))
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .tooltip(ui::tooltip_with_key("Remove", "⌫"))
            // The keyboard stays where it is.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                cx.stop_propagation();
                if event.click_count() == 1 {
                    this.remove_file(&removed, window, cx);
                }
            }))
            .child(icon("icons/x.svg", 16., glyph))
            .child(position(format!("remove attachment {id}")));
        let size = format::size(file.size);
        let line = match &state {
            Some(_) => format!("{size} · "),
            None => size,
        };
        div()
            .id(("compose attachment", id as u64))
            .relative()
            .flex()
            .items_center()
            .gap(px(12.))
            .py(px(ROW_PADDING))
            .when(selected, |this| {
                this.mx(px(-10.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .bg(theme.pill)
                    .border(px(1.5))
                    .border_color(theme.accent)
            })
            // A click puts the keys on it.
            .on_mouse_down(MouseButton::Left, {
                let focus = self.files_focus.clone();
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.finish_typing(this.last_field, window, cx);
                    this.file_row = at;
                    window.focus(&focus, cx);
                    cx.notify();
                })
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.click_count() == 2 {
                    this.open_file(opened.clone(), cx);
                }
            }))
            .child(position(format!("compose attachment {id}")))
            .child(icon(attachments::kind_icon(file), 20., theme.icon))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(ui_px(14.))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .when(selected, |this| this.text_color(theme.pill_text))
                            .truncate()
                            .child(file.name.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .min_w_0()
                            .text_size(ui_px(12.))
                            .text_color(theme.secondary_text)
                            .child(div().flex_none().whitespace_nowrap().child(line))
                            .children(state.map(|state| {
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .when(bad, |this| this.text_color(theme.danger))
                                    .child(state)
                            })),
                    ),
            )
            .child(remove)
            .children(come.map(|come| {
                div()
                    .absolute()
                    .left_0()
                    .bottom_0()
                    .h(px(2.))
                    .w(relative(come))
                    .rounded(px(1.))
                    .bg(theme.accent)
            }))
            .into_any_element()
    }
}

/// Where something of the box is, for the tests to click (`WHAT at X,Y`).
fn position(what: String) -> impl IntoElement {
    canvas(
        move |bounds, _, _| log_position(what, bounds.center()),
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}
