//! Pictures for some contacts, for the preview (`script/preview` gives the app `--preview`):
//! macOS's own account pictures (`/Library/User Pictures`: an owl, a sunflower…), read from the
//! Mac it runs on, never kept in the repo. Every other one of the preview's people
//! (`scenarios.rs`) gets one, then every other known contact, those written with most first, so
//! the mail they're in has people with a picture and people with their face, with the sample
//! mail or the mail from a file (`mail_file.rs`) alike. And mine, from a file (`give_me`:
//! `script/preview` gives the app `references/mail/avatar.jpg`, outside Git).

use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};

use crate::LogErr;
use crate::contact_picture::{self, Crop};
use crate::store::{ContactEdit, ContactId, PictureEdit, Store};

/// Where macOS keeps its account pictures.
const MACOS: &str = "/Library/User Pictures";

/// Those given, in order.
const PICTURES: &[&str] = &[
    "Animals/Owl.heic",
    "Flowers/Sunflower.heic",
    "Nature/Leaf.heic",
    "Animals/Parrot.heic",
    "Flowers/Dahlia.heic",
    "Animals/Penguin.heic",
    "Nature/Earth.heic",
    "Instruments/Guitar.heic",
    "Animals/Zebra.heic",
    "Flowers/Poppy.heic",
    "Nature/Snowflake.heic",
    "Animals/Eagle.heic",
];

/// macOS's account pictures to give, in order: those of `PICTURES` on this Mac.
pub fn macos() -> Vec<PathBuf> {
    PICTURES
        .iter()
        .map(|name| Path::new(MACOS).join(name))
        .filter(|path| path.is_file())
        .collect()
}

/// Gives every other one of `first` (the first, the third…), then every other known contact of
/// the rest (`Store::known_contacts_by_mail`), one of `pictures`, in order, while there are any,
/// as the editor keeps one (the middle of it, square, small). A file that isn't a picture is
/// passed over, a contact that can't be saved too (both logged). Returns how many got one.
pub fn give(store: &Store, pictures: &[PathBuf], first: &[ContactId]) -> Result<usize> {
    let mut pictures = pictures
        .iter()
        .filter_map(|path| kept(path).log_err(format_args!("read {}", path.display())));
    let known = store.known_contacts_by_mail()?;
    let rest = known.into_iter().filter(|id| !first.contains(id));
    let ids = (first.iter().copied().step_by(2)).chain(rest.step_by(2));
    let mut given = 0;
    for id in ids {
        let Some(contact) = store.contact(id)? else {
            continue;
        };
        let Some(png) = pictures.next() else {
            break;
        };
        let saved = store.save_contact(&ContactEdit {
            id: Some(id),
            name: contact.name,
            company: contact.company,
            addresses: contact.addresses,
            picture: PictureEdit::Set(png),
            ..ContactEdit::default()
        });
        if saved
            .log_err(format_args!("give contact {id} a picture"))
            .is_some()
        {
            given += 1;
        }
    }
    Ok(given)
}

/// Gives me (`Contact::me`) the picture in the file at `path` (the preview's,
/// `references/mail/avatar.jpg`), as the editor keeps one.
pub fn give_me(store: &Store, path: &Path) -> Result<()> {
    let me = store
        .me()?
        .ok_or_else(|| anyhow!("there's no contact for me"))?;
    store.save_contact(&ContactEdit {
        id: Some(me.id),
        name: me.name,
        company: me.company,
        addresses: me.addresses,
        picture: PictureEdit::Set(kept(path)?),
        ..ContactEdit::default()
    })?;
    Ok(())
}

/// The picture in the file at `path` as a contact's is kept: its middle, square, small, a PNG.
fn kept(path: &Path) -> Result<Vec<u8>> {
    let bytes = std::fs::read(path)?;
    // What macOS reads (HEIC) it reads with NSImage, which leaves objects to an autorelease pool:
    // before the app runs, there's none but this one.
    let image =
        objc2::rc::autoreleasepool(|_| contact_picture::load(&bytes)).map_err(|e| anyhow!(e))?;
    let crop = Crop::middle(image.dimensions());
    let (png, _) = contact_picture::cropped(&image, crop).map_err(|e| anyhow!(e))?;
    Ok(png)
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use image::{GenericImageView, Rgba, RgbaImage};

    use super::*;

    #[test]
    fn every_other_known_contact_gets_a_picture_those_written_with_most_first() {
        let store = Store::open_in_memory().unwrap();
        crate::sample::seed_at(&store, Utc::now()).unwrap();
        let folder = tempfile::tempdir().unwrap();
        let notes = folder.path().join("notes.txt");
        std::fs::write(&notes, "Not a picture").unwrap();
        let mut pictures = vec![notes];
        for (index, color) in [[200, 40, 40, 255], [40, 160, 60, 255]].iter().enumerate() {
            let path = folder.path().join(format!("{index}.png"));
            RgbaImage::from_pixel(600, 400, Rgba(*color))
                .save(&path)
                .unwrap();
            pictures.push(path);
        }
        let known = store.known_contacts_by_mail().unwrap();
        assert!(known.len() >= 4, "the sample mail has known contacts");
        let given = give(&store, &pictures, &[]).unwrap();
        assert_eq!(given, 2, "the file that isn't a picture passed over");
        let has_picture = |index: usize| store.contact_picture(known[index]).unwrap().is_some();
        assert!(has_picture(0) && has_picture(2), "the first and the third");
        assert!(
            !has_picture(1) && !has_picture(3),
            "the second, the fourth: none"
        );
        let first = store.contact_picture(known[0]).unwrap().unwrap();
        let first = image::load_from_memory(&first).unwrap().to_rgba8();
        let side = contact_picture::SIDE;
        assert_eq!(first.dimensions(), (side, side), "square, small");
        assert_eq!(
            first.get_pixel(side / 2, side / 2),
            &Rgba([200, 40, 40, 255])
        );
        let contact = store.contact(known[0]).unwrap().unwrap();
        assert!(
            contact.has_picture && !contact.addresses.is_empty(),
            "kept as it was"
        );
    }

    #[test]
    fn i_get_mine_from_a_file_and_no_one_else_does() {
        let store = Store::open_in_memory().unwrap();
        crate::sample::seed_at(&store, Utc::now()).unwrap();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("avatar.jpg");
        image::RgbImage::from_pixel(800, 600, image::Rgb([30, 120, 200]))
            .save_with_format(&path, image::ImageFormat::Jpeg)
            .unwrap();
        give_me(&store, &path).unwrap();
        let me = store.me().unwrap().unwrap();
        assert!(me.has_picture);
        assert_eq!(
            (me.name.as_str(), me.first_address()),
            ("Me", "me@example.com")
        );
        let picture = store.contact_picture(me.id).unwrap().unwrap();
        let picture = image::load_from_memory(&picture).unwrap();
        let side = contact_picture::SIDE;
        assert_eq!(picture.dimensions(), (side, side), "square, small");
        let others = (store.contacts().unwrap().into_iter())
            .filter(|contact| !contact.me && contact.has_picture)
            .count();
        assert_eq!(others, 0);
        // Nor am I among the known contacts given macOS's pictures.
        assert!(!store.known_contacts_by_mail().unwrap().contains(&me.id));
        assert!(give_me(&store, &folder.path().join("none.jpg")).is_err());
    }

    #[test]
    fn those_given_first_get_theirs_first() {
        let store = Store::open_in_memory().unwrap();
        crate::sample::seed_at(&store, Utc::now()).unwrap();
        let folder = tempfile::tempdir().unwrap();
        let pictures: Vec<_> = (0..4)
            .map(|index| {
                let path = folder.path().join(format!("{index}.png"));
                RgbaImage::from_pixel(300, 300, Rgba([index * 50, 90, 140, 255]))
                    .save(&path)
                    .unwrap();
                path
            })
            .collect();
        let known = store.known_contacts_by_mail().unwrap();
        let first = [known[3], known[4], known[5]];
        assert_eq!(give(&store, &pictures, &first).unwrap(), 4);
        let has_picture = |id| store.contact_picture(id).unwrap().is_some();
        assert!(
            has_picture(first[0]) && has_picture(first[2]),
            "the first and the third"
        );
        assert!(!has_picture(first[1]), "the second: none");
        assert!(
            has_picture(known[0]) && !has_picture(known[1]) && has_picture(known[2]),
            "then every other of the rest"
        );
    }

    #[test]
    fn macos_pictures_read_as_a_contacts_is_kept() {
        let pictures = macos();
        if pictures.is_empty() {
            eprintln!("no {MACOS} on this Mac: nothing to read");
            return;
        }
        for path in &pictures {
            let png = kept(path).unwrap();
            let image = image::load_from_memory(&png).unwrap();
            let side = contact_picture::SIDE;
            assert_eq!(image.dimensions(), (side, side), "{}", path.display());
        }
    }
}
