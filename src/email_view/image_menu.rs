//! What the menu of an image drawn in a message's text does (a right-click on it, the field's
//! `ImageChoice`): Open Image in Browser, its URL there, or its file (an inline image's
//! attachment, or the HTML's `data:` URL written to one); Use as Contact's Picture, the editor
//! over the page of whoever sent the message (mine: my card), the image under its picture's
//! circle; Save to Downloads, a copy there under its own name (one not taken), the Downloads
//! stack in the Dock bouncing for it, as a browser's download does; on a square image, Ignore
//! Images This Size and Smaller, every message leaving out square images as big as it or smaller
//! from then on (`images::set_small_squares`), Settings' Reading saying so.
//!
//! Only an image that's drawn has a menu, so only one whose message's images load
//! (`Store::remote_content`), which is asked again here before anything is done: a sender
//! blocked since it was drawn gets nothing. What goes wrong opening or saving it is said under
//! the message's text (`Notice`); what goes wrong reading it for a picture, in the editor.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

use anyhow::{Context as _, Result};
use gpui::{App, AppContext as _, EntityId, SharedString};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSDistributedNotificationCenter, NSString, NSURL};

use crate::LogErr;
use crate::attachments;
use crate::debug_log;
use crate::images::{self, ImageRequest};
use crate::store::{EmailId, RemoteContent, Store};
use crate::text_field::ImageChoice;

/// What went wrong doing what an image's menu asked, said under its message's text till the
/// next time one's asked in it. Shared by the message's text and its forwards'.
pub type Notice = Rc<RefCell<Option<SharedString>>>;

/// What was picked in an image's menu: `choice`, on the image `source`, loaded from `request`,
/// `square` pixels big if it's square.
pub struct Chosen<'a> {
    pub source: &'a str,
    pub request: &'a ImageRequest,
    pub choice: ImageChoice,
    pub square: Option<u32>,
}

/// What was `chosen` in the menu of an image in the text of message `email_id`, drawn in
/// `field`.
pub fn chosen(email_id: EmailId, field: EntityId, notice: &Notice, chosen: Chosen, cx: &mut App) {
    let Chosen {
        source,
        request,
        choice,
        square,
    } = chosen;
    let store = cx.global::<Store>();
    let email = store.email(email_id).log_err("read a message").flatten();
    let Some(email) = email else {
        return;
    };
    if store.remote_content(&email) != RemoteContent::Allowed {
        log::warn!("email {email_id}'s images don't load: its image menu does nothing");
        return;
    }
    if notice.borrow_mut().take().is_some() {
        cx.notify(field);
    }
    let short = images::short(source).into_owned();
    match choice {
        ImageChoice::OpenInBrowser => open_in_browser(email_id, field, notice, short, request, cx),
        ImageChoice::UseAsPicture => {
            // Mine, my card; theirs, its sender's.
            let contact = match email.is_outgoing() {
                true => crate::avatars::me(cx),
                false => (cx.global::<Store>().sender_of(email_id))
                    .log_err("read a sender")
                    .flatten()
                    .map(|sender| sender.contact_id),
            };
            let Some(contact) = contact else {
                log::warn!("no contact sent email {email_id}: no picture to take");
                return;
            };
            log::info!("taking an image of email {email_id} for contact {contact}'s picture");
            debug_log(format_args!("took image {short} for contact {contact}"));
            crate::root::take_picture_in_main_window(contact, request.clone(), cx);
        }
        ImageChoice::SaveToDownloads => save(email_id, field, notice, short, request, cx),
        ImageChoice::IgnoreSize => {
            let Some(side) = square else {
                return;
            };
            debug_log(format_args!(
                "ignoring square images up to {side} pixels, as image {short}"
            ));
            // More left out, never fewer: Settings lowers it.
            let limit = side.max(crate::images::small_squares(cx));
            crate::images::set_small_squares(limit, cx);
        }
    }
}

/// Opens it in the default browser: from the web, its URL; else its file, as it is (an inline
/// image's attachment) or written to a private folder of its own (a `data:` URL's).
fn open_in_browser(
    email_id: EmailId,
    field: EntityId,
    notice: &Notice,
    short: String,
    request: &ImageRequest,
    cx: &mut App,
) {
    debug_log(format_args!("opened image {short} in the browser"));
    log::info!("opened an image of email {email_id} in the browser");
    if crate::off_screen() {
        return;
    }
    let file = match request {
        ImageRequest::Web(url) => {
            if in_background() {
                Command::new("open").args(["-g", url]).spawn().ok();
            } else {
                cx.open_url(url);
            }
            return;
        }
        ImageRequest::File(path) => Ok(path.to_path_buf()),
        ImageRequest::Data(_) => written(request),
    };
    let opened = file.and_then(|file| open_file_in_browser(&file));
    if let Err(error) = opened {
        log::error!("failed to open an image of email {email_id}: {error:#}");
        say(
            field,
            notice,
            format!("Couldn't open the image: {error:#}."),
            cx,
        );
    }
}

/// A `data:` URL's image, written to a file in a new private folder, under the name it'd be
/// saved under.
fn written(request: &ImageRequest) -> Result<PathBuf> {
    let bytes = images::bytes(request)?;
    let dir = tempfile::Builder::new()
        .prefix("waterway-image-")
        .tempdir()
        .context("making a folder for the image")?
        .keep();
    attachments::save_bytes(&bytes, &dir, &images::file_name(request, &bytes))
}

/// Opens `file` in the default browser (the app that opens `https:` URLs); without one, in its
/// own app.
fn open_file_in_browser(file: &Path) -> Result<()> {
    let mut command = Command::new("open");
    if in_background() {
        command.arg("-g");
    }
    match default_browser() {
        Some(browser) => {
            command.arg("-a").arg(browser);
        }
        None => log::warn!("no default browser: the image opens in its own app"),
    }
    command
        .arg(file)
        .spawn()
        .with_context(|| format!("opening {}", file.display()))?;
    Ok(())
}

/// Where the app that opens web pages is.
fn default_browser() -> Option<PathBuf> {
    let probe = NSURL::URLWithString(&NSString::from_str("https://example.com"))?;
    let app = NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&probe)?;
    Some(PathBuf::from(app.path()?.to_string()))
}

/// The e2e test opens what's clicked without taking the keyboard from Waterway.
fn in_background() -> bool {
    std::env::var_os("WATERWAY_OPEN_IN_BACKGROUND").is_some()
}

/// Saves a copy in Downloads, read out of the way (from the web, again), under its name
/// (`images::file_name`), or the first after it that isn't taken.
fn save(
    email_id: EmailId,
    field: EntityId,
    notice: &Notice,
    short: String,
    request: &ImageRequest,
    cx: &mut App,
) {
    let dir = attachments::downloads_dir(cx);
    let request = request.clone();
    let saving = cx.background_spawn(async move {
        let bytes = images::bytes(&request)?;
        attachments::save_bytes(&bytes, &dir, &images::file_name(&request, &bytes))
    });
    let notice = notice.clone();
    cx.spawn(async move |cx| {
        let saved = saving.await;
        cx.update(|cx| match saved {
            Ok(path) => {
                log::info!("saved an image of email {email_id} to Downloads");
                debug_log(format_args!("saved image {short} as {}", path.display()));
                bounce_downloads(&path);
            }
            Err(error) => {
                log::error!("failed to save an image of email {email_id}");
                debug_log(format_args!("failed to save image {short}: {error:#}"));
                say(
                    field,
                    &notice,
                    format!("Couldn't save the image: {error:#}."),
                    cx,
                );
            }
        });
    })
    .detach();
}

/// The Downloads stack in the Dock bounces for `path`, as it does for a browser's download.
fn bounce_downloads(path: &Path) {
    if crate::off_screen() {
        return;
    }
    let name = NSString::from_str("com.apple.DownloadFileFinished");
    let path = NSString::from_str(&path.to_string_lossy());
    let center = NSDistributedNotificationCenter::defaultCenter();
    // SAFETY: the notification's name and object are strings, as the Dock reads them.
    unsafe { center.postNotificationName_object(&name, Some(&path)) };
}

/// Says `what` under the message's text, drawn again with it.
fn say(field: EntityId, notice: &Notice, what: String, cx: &mut App) {
    *notice.borrow_mut() = Some(what.into());
    cx.notify(field);
}
