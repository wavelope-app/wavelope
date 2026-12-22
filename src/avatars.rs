//! Contacts' pictures as they're drawn: their own, read from the database once
//! (`Store::contact_picture`), or without one their stand-in (`stand_in`): a spammer's, the same
//! for every spammer (a steaming pile, `assets/pictures/spammer.svg`), or anyone
//! else's face (`faces.rs`, in their colors). Each is kept as gpui's image until it changes
//! (`forget`, as a contact is saved); who's a spammer is read again after every change to the
//! mail (`forget_spammers`). Drawn in a circle by `margin::picture_of`: beside their messages, on
//! their rows in a list, on their card, on the index's, in the suggestions, on their pills and in
//! the memo.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::{App, Global, Image, ImageFormat};

use crate::LogErr;
use crate::debug_log;
use crate::faces;
use crate::store::{ContactId, Store};

/// A spammer's picture: a steaming pile, brown in a dark outline under gray steam, on a
/// transparent ground so the picture's circle (`Theme::picture`) shows round it, light or
/// dark (`references/spammer-picture.html`, Classic). 192 points, as big as a face is drawn.
const SPAMMER: &[u8] = include_bytes!("../assets/pictures/spammer.svg");

struct Avatars {
    /// Their own pictures (none: they have none).
    own: RefCell<HashMap<ContactId, Option<Arc<Image>>>>,
    /// Their faces.
    faces: RefCell<HashMap<ContactId, Option<Arc<Image>>>>,
    /// Who's a spammer (`Store::spammers`), read as it's next needed after a change.
    spammers: RefCell<Option<HashSet<ContactId>>>,
    /// Those last drawn as one, for the log to say when that changes.
    drawn_as_spammers: RefCell<HashSet<ContactId>>,
    spammer: Arc<Image>,
    /// Me (`Contact::me`), read once: I'm always the same contact.
    me: RefCell<Option<Option<ContactId>>>,
}

impl Global for Avatars {}

pub fn init(cx: &mut App) {
    cx.set_global(Avatars {
        own: RefCell::default(),
        faces: RefCell::default(),
        spammers: RefCell::default(),
        drawn_as_spammers: RefCell::default(),
        spammer: Arc::new(Image::from_bytes(ImageFormat::Svg, SPAMMER.to_vec())),
        me: RefCell::default(),
    });
}

/// Me (`Contact::me`): my picture beside my messages is mine.
pub fn me(cx: &App) -> Option<ContactId> {
    let avatars = cx.try_global::<Avatars>()?;
    *avatars.me.borrow_mut().get_or_insert_with(|| {
        let me = cx.global::<Store>().me().log_err("read my card").flatten();
        me.map(|me| me.id)
    })
}

/// Contact `id`'s picture: their own, or without one their stand-in (none only for a contact
/// who's gone, or who has no face).
pub fn of(id: ContactId, cx: &App) -> Option<Arc<Image>> {
    let avatars = cx.try_global::<Avatars>()?;
    let kept = avatars.own.borrow().get(&id).cloned();
    let own = match kept {
        Some(own) => own,
        None => {
            let own = cx
                .global::<Store>()
                .contact_picture(id)
                .log_err(format_args!("read the picture of contact {id}"))
                .flatten()
                .map(|png| {
                    debug_log(format_args!("loaded the picture of contact {id}"));
                    Arc::new(Image::from_bytes(ImageFormat::Png, png))
                });
            avatars.own.borrow_mut().insert(id, own.clone());
            own
        }
    };
    own.or_else(|| stand_in(id, cx))
}

/// Contact `id`'s picture where they have none of their own (the editor shows it where there's
/// none): a spammer's is the spammer's, not a face made for them; anyone else's, their face. As
/// that changes for them, `picture of contact N is a spammer's` or `… is their face again`.
pub fn stand_in(id: ContactId, cx: &App) -> Option<Arc<Image>> {
    let avatars = cx.try_global::<Avatars>()?;
    let spammer = {
        let mut spammers = avatars.spammers.borrow_mut();
        let spammers = spammers.get_or_insert_with(|| {
            (cx.global::<Store>().spammers())
                .log_err("read the spammers")
                .unwrap_or_default()
        });
        spammers.contains(&id)
    };
    let mut drawn = avatars.drawn_as_spammers.borrow_mut();
    if spammer && drawn.insert(id) {
        debug_log(format_args!("picture of contact {id} is a spammer's"));
    } else if !spammer && drawn.remove(&id) {
        debug_log(format_args!("picture of contact {id} is their face again"));
    }
    if spammer {
        return Some(avatars.spammer.clone());
    }
    face(id, cx)
}

/// Contact `id`'s face, as it's made for them (`faces.rs`).
fn face(id: ContactId, cx: &App) -> Option<Arc<Image>> {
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
        avatars.own.borrow_mut().remove(&id);
        avatars.faces.borrow_mut().remove(&id);
    }
}

/// Pictures and faces changed on another Mac or on a card, whoever's: all are read again when
/// they're drawn next.
pub fn forget_all(cx: &App) {
    if let Some(avatars) = cx.try_global::<Avatars>() {
        avatars.own.borrow_mut().clear();
        avatars.faces.borrow_mut().clear();
    }
}

/// The mail changed, and who's a spammer may have: it's read again as a picture's next drawn.
pub fn forget_spammers(cx: &App) {
    if let Some(avatars) = cx.try_global::<Avatars>() {
        avatars.spammers.borrow_mut().take();
    }
}
