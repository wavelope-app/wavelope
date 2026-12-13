//! Contacts' pictures as they're drawn: their own, read from the database once
//! (`Store::contact_picture`), or without one, their face (`faces.rs`, in their colors), each kept
//! as gpui's image until it changes (`forget`, as a contact is saved). Drawn in a circle by
//! `margin::picture_of`: beside their messages, on their card, on the index's, in the suggestions,
//! on their pills and in the memo.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{App, Global, Image, ImageFormat};

use crate::LogErr;
use crate::debug_log;
use crate::faces;
use crate::store::{ContactId, Store};

#[derive(Default)]
struct Avatars {
    /// What `of` gives each contact.
    shown: RefCell<HashMap<ContactId, Option<Arc<Image>>>>,
    /// Their faces.
    faces: RefCell<HashMap<ContactId, Option<Arc<Image>>>>,
}

impl Global for Avatars {}

pub fn init(cx: &mut App) {
    cx.set_global(Avatars::default());
}

/// Contact `id`'s picture: their own, or without one their face (none only for a contact who's
/// gone, or who has no face).
pub fn of(id: ContactId, cx: &App) -> Option<Arc<Image>> {
    let avatars = cx.try_global::<Avatars>()?;
    if let Some(kept) = avatars.shown.borrow().get(&id) {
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
        })
        .or_else(|| face(id, cx));
    avatars.shown.borrow_mut().insert(id, picture.clone());
    picture
}

/// Contact `id`'s face, whether they have a picture of their own or not (the editor shows it
/// where there's none).
pub fn face(id: ContactId, cx: &App) -> Option<Arc<Image>> {
    let avatars = cx.try_global::<Avatars>()?;
    if let Some(kept) = avatars.faces.borrow().get(&id) {
        return kept.clone();
    }
    let face = cx
        .global::<Store>()
        .contact_face(id)
        .log_err(format_args!("read the face of contact {id}"))
        .flatten()
        .map(|face| Arc::new(Image::from_bytes(ImageFormat::Png, face.png(faces::SIDE))));
    avatars.faces.borrow_mut().insert(id, face.clone());
    face
}

/// Contact `id`'s picture changed: it's read again when it's drawn next.
pub fn forget(id: ContactId, cx: &App) {
    if let Some(avatars) = cx.try_global::<Avatars>() {
        avatars.shown.borrow_mut().remove(&id);
        avatars.faces.borrow_mut().remove(&id);
    }
}
