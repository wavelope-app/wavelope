//! Contacts' pictures as they're drawn: each read from the database once (`Store::contact_picture`)
//! and kept as gpui's image until it changes (`forget`, as a contact is saved). Drawn in a circle
//! by `margin::picture_of`: beside their messages, on their card, on the index's.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{App, Global, Image, ImageFormat};

use crate::LogErr;
use crate::debug_log;
use crate::store::{ContactId, Store};

#[derive(Default)]
struct Avatars(RefCell<HashMap<ContactId, Option<Arc<Image>>>>);

impl Global for Avatars {}

pub fn init(cx: &mut App) {
    cx.set_global(Avatars::default());
}

/// Contact `id`'s picture, if they have one.
pub fn of(id: ContactId, cx: &App) -> Option<Arc<Image>> {
    let avatars = cx.try_global::<Avatars>()?;
    if let Some(kept) = avatars.0.borrow().get(&id) {
        return kept.clone();
    }
    let picture = cx
        .global::<Store>()
        .contact_picture(id)
        .log_err(format_args!("read the picture of contact {id}"))
        .flatten()
        .map(|png| {
            debug_log(format_args!("loaded the picture of contact {id}"));
            Arc::new(Image::from_bytes(ImageFormat::Png, png))
        });
    avatars.0.borrow_mut().insert(id, picture.clone());
    picture
}

/// Contact `id`'s picture changed: it's read again when it's drawn next.
pub fn forget(id: ContactId, cx: &App) {
    if let Some(avatars) = cx.try_global::<Avatars>() {
        avatars.0.borrow_mut().remove(&id);
    }
}
