//! Attachments download only when you open one. Until then the database has just their name,
//! type and size. The first open downloads it to the Attachments folder next to the database;
//! later ones open that copy.
//!
//! The sample's mail has its blobs in the database (`Store::mock_blob`); mail from the server has
//! them there, downloaded in the background (`downloads.rs`).
//!
//! One can be saved to the Downloads folder too (`save_copy`), or all of a message's, in a folder
//! there named after its subject (`make_folder`): a copy each, under a name that isn't taken
//! (`faktura.pdf`, then `faktura-2.pdf`, as Safari names them). Each file is marked as downloaded
//! (`quarantine.rs`), so macOS checks what could run before it does.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use gpui::App;

use crate::store::{Attachment, Store};

/// How many names `unique` tries before it gives up (`faktura-999.pdf`).
const MOST_NAMES: usize = 999;

/// The longest name a folder named after a subject has, in bytes: macOS takes 255, and `-999`
/// may follow it.
const FOLDER_NAME: usize = 200;

/// Opens `attachment` in its app, downloaded first if it isn't, then tells `done` what came of
/// it.
pub fn open(
    attachment: Attachment,
    cx: &mut App,
    done: impl FnOnce(Result<()>, &mut App) + 'static,
) {
    crate::downloads::fetch(&attachment.clone(), cx, move |fetched, cx| {
        let opening = (fetched.clone())
            .map_err(anyhow::Error::msg)
            .and_then(|path| Ok(path.canonicalize()?))
            // Downloaded by an older Waterway, it isn't marked yet.
            .and_then(|path| crate::quarantine::mark(&path).map(|()| path))
            .map(|path| crate::opening::file(&path, None, cx));
        cx.spawn(async move |cx| {
            let opened = match opening {
                Ok(opening) => opening.await,
                Err(error) => Err(error),
            };
            if opened.is_ok() {
                log::info!("opened attachment {}", attachment.id);
            }
            cx.update(|cx| done(opened, cx));
        })
        .detach();
    });
}

/// Whether `attachment` is a picture by its type and by its name, which macOS picks the app to
/// open it with by: what a chip in a message's text opens with one click. Not an SVG, which a
/// browser would run the scripts of.
pub fn is_picture(attachment: &Attachment) -> bool {
    let mime = attachment.mime_type.to_ascii_lowercase();
    let extension = extension(&attachment.name);
    mime.starts_with("image/")
        && !mime.contains("svg")
        && (extension.is_empty() || PICTURES.contains(&extension.as_str()))
}

/// The extensions of pictures (`is_picture`).
const PICTURES: [&str; 13] = [
    "png", "jpg", "jpeg", "jpe", "jfif", "gif", "heic", "heif", "webp", "avif", "tif", "tiff",
    "bmp",
];

/// A file name's extension, in lowercase; empty without one.
fn extension(name: &str) -> String {
    let extension = Path::new(name).extension().and_then(|e| e.to_str());
    extension.unwrap_or_default().to_ascii_lowercase()
}

/// Whether an inline image's alt text is its file's name, as HEY writes a photo in the text
/// (`alt="IMG_1234.jpg"`): a file of the sender's, listed under the text too.
pub fn names_file(alt: &str, name: &str) -> bool {
    let alt = alt.trim();
    !alt.is_empty() && alt.eq_ignore_ascii_case(name.trim())
}

/// Whether `attachment` is listed in its message's box, by the message alone (never by whether
/// its images load): a file; an inline image its text doesn't show (`inline`: the content ids
/// it shows, with their alt text, `Rich::inline_images`); one it shows that names its file
/// (`names_file`); one that's no picture, whatever the text says (`is_picture`); one whose
/// download or decoding failed (`failed`, by content id).
pub fn listed(
    attachment: &Attachment,
    inline: &HashMap<String, String>,
    failed: &HashSet<String>,
) -> bool {
    let Some(content_id) = &attachment.content_id else {
        return true;
    };
    match inline.get(content_id) {
        None => true,
        Some(alt) => {
            names_file(alt, &attachment.name)
                || !is_picture(attachment)
                || failed.contains(content_id)
        }
    }
}

/// The icon for `attachment`'s kind: a document, an archive, a picture, or any file.
pub fn kind_icon(attachment: &Attachment) -> &'static str {
    let mime = attachment.mime_type.to_ascii_lowercase();
    let extension = extension(&attachment.name);
    let archive = ["zip", "gz", "tgz", "tar", "7z", "rar", "bz2", "xz"];
    let document = [
        "pdf", "txt", "rtf", "doc", "docx", "odt", "pages", "md", "csv", "xls", "xlsx", "ods",
        "numbers",
    ];
    // By its name too: a program called an image isn't drawn as one.
    if is_picture(attachment) || extension == "svg" || PICTURES.contains(&extension.as_str()) {
        "icons/file-image.svg"
    } else if mime.contains("zip")
        || mime.contains("compressed")
        || mime.contains("x-tar")
        || mime.contains("x-7z")
        || mime.contains("x-rar")
        || archive.contains(&extension.as_str())
    {
        "icons/file-archive.svg"
    } else if mime == "application/pdf"
        || mime.starts_with("text/")
        || mime.contains("document")
        || mime.contains("msword")
        || mime.contains("spreadsheet")
        || mime.contains("ms-excel")
        || document.contains(&extension.as_str())
    {
        "icons/file-text.svg"
    } else {
        "icons/file.svg"
    }
}

/// Where a copy is saved: the Downloads folder (off screen, under the tests, one beside the
/// database, so they never reach the Mac's).
pub fn downloads_dir(cx: &App) -> PathBuf {
    if crate::off_screen() {
        return cx
            .global::<Store>()
            .attachments_dir()
            .with_file_name("Downloads");
    }
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    home.join("Downloads")
}

/// `name`, then `name-2`, `name-3`… before its extension (`faktura-2.pdf`), as Safari names
/// what's already there.
fn unique(name: &str) -> impl Iterator<Item = String> + '_ {
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, Some(extension)),
        _ => (name, None),
    };
    std::iter::once(name.to_string()).chain((2..=MOST_NAMES).map(move |n| match extension {
        Some(extension) => format!("{stem}-{n}.{extension}"),
        None => format!("{stem}-{n}"),
    }))
}

/// Copies the file at `from` into `dir` as `name` (one that stays inside it: `file_name`), or
/// the first name after it that isn't taken. Never writes over a file. Returns where it is.
pub fn save_copy(from: &Path, dir: &Path, name: &str) -> Result<PathBuf> {
    let source = fs::File::open(from).with_context(|| format!("reading {}", from.display()))?;
    save(source, dir, name)
}

/// Writes `bytes` into `dir` as `name`, as `save_copy` copies a file: an image in a message's
/// text, saved to Downloads.
pub fn save_bytes(bytes: &[u8], dir: &Path, name: &str) -> Result<PathBuf> {
    save(bytes, dir, name)
}

fn save(mut source: impl io::Read, dir: &Path, name: &str) -> Result<PathBuf> {
    fs::create_dir_all(dir).with_context(|| format!("making {}", dir.display()))?;
    for name in unique(&crate::store::file_name(name)) {
        let path = dir.join(name);
        let mut file = match fs::File::create_new(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error).with_context(|| format!("writing {}", path.display())),
        };
        let written = (io::copy(&mut source, &mut file))
            .with_context(|| format!("writing {}", path.display()))
            .and_then(|_| crate::quarantine::mark(&path));
        if let Err(error) = written {
            // Not half a file, nor one macOS wouldn't check.
            let _ = fs::remove_file(&path);
            return Err(error);
        }
        return Ok(path);
    }
    anyhow::bail!("every name for it is taken")
}

/// A new folder in `dir` for a message's attachments, named after its `subject` (without its
/// `Re:` and `Fwd:`, one that stays inside `dir`, at most `FOLDER_NAME` bytes; none: Attachments),
/// or the first name after it that isn't taken. Returns where it is.
pub fn make_folder(dir: &Path, subject: &str) -> Result<PathBuf> {
    fs::create_dir_all(dir).with_context(|| format!("making {}", dir.display()))?;
    let mut bytes = 0;
    let subject: String = crate::format::bare_subject(subject)
        .chars()
        .take_while(|c| {
            bytes += c.len_utf8();
            bytes <= FOLDER_NAME
        })
        .collect();
    let name = match subject.trim() {
        "" => "Attachments".to_string(),
        subject => crate::store::file_name(subject),
    };
    // A folder's name has no extension: `Faktúra 2026_11-2`, not `Faktúra 2026_11-2.11`.
    let names =
        std::iter::once(name.clone()).chain((2..=MOST_NAMES).map(|n| format!("{name}-{n}")));
    for name in names {
        let path = dir.join(name);
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error).with_context(|| format!("making {}", path.display())),
        }
    }
    anyhow::bail!("every name for its folder is taken")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;
    use crate::store::{Mailbox, Store};

    #[test]
    fn downloads_on_demand_once() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("mail.sqlite")).unwrap();
        sample::seed(&store).unwrap();
        let email = store
            .emails(Mailbox::Inbox, 100)
            .unwrap()
            .into_iter()
            .find(|email| email.attachments > 0)
            .unwrap();
        let attachment = store.attachments(email.id).unwrap().remove(0);
        assert_eq!(attachment.path, None);
        assert_eq!(store.downloaded(&attachment), None);
        let path = store.download(&attachment).unwrap();
        assert_eq!(store.downloaded(&attachment), Some(path.clone()));
        assert!(crate::quarantine::read(&path).is_some(), "marked");
        assert!(path.starts_with(dir.path().canonicalize().unwrap().join("Attachments")));
        assert_eq!(std::fs::metadata(&path).unwrap().len(), attachment.size);
        let stored = store.attachment(attachment.id).unwrap().unwrap();
        assert_eq!(stored.path.as_deref(), Some(path.as_path()));
        assert_eq!(store.download(&stored).unwrap(), path);
    }

    fn attachment(name: &str, mime_type: &str) -> Attachment {
        Attachment {
            id: 1,
            email_id: crate::store::EmailId(1),
            name: name.into(),
            mime_type: mime_type.into(),
            size: 1,
            blob_id: None,
            path: None,
            content_id: None,
        }
    }

    #[test]
    fn a_message_lists_its_files_and_the_photos_that_name_theirs() {
        let inline_as = |content_id: &str, name: &str| Attachment {
            content_id: Some(content_id.into()),
            ..attachment(name, "image/jpeg")
        };
        let photo = inline_as("photo", "IMG_1234.jpg");
        let logo = inline_as("logo", "logo.png");
        let unshown = inline_as("unshown", "map.png");
        let file = attachment("faktura.pdf", "application/pdf");
        let inline = HashMap::from([
            ("photo".to_string(), " img_1234.JPG ".to_string()),
            ("logo".to_string(), "Acme".to_string()),
        ]);
        let none = HashSet::new();
        assert!(listed(&file, &inline, &none));
        // In the text and named by its file: a photo of the sender's, listed too.
        assert!(listed(&photo, &inline, &none));
        // A newsletter's logo, drawn or a chip: not a file to list.
        assert!(!listed(&logo, &inline, &none));
        // An inline image the text never shows is listed, as a file.
        assert!(listed(&unshown, &inline, &none));
        // One that failed to load is.
        assert!(listed(&logo, &inline, &HashSet::from(["logo".to_string()])));
        assert!(!names_file("", "IMG_1234.jpg"));
        // What's no picture is, whatever the text shows it as.
        let script = Attachment {
            mime_type: "image/png".into(),
            ..inline_as("logo", "logo.command")
        };
        assert!(listed(&script, &inline, &none));
    }

    #[test]
    fn a_picture_is_one_by_its_type_and_its_name() {
        for name in ["photo.png", "IMG_1234.JPG", "Photo", "a.b.heic"] {
            assert!(is_picture(&attachment(name, "image/jpeg")), "{name}");
        }
        for name in [
            "photo.command",
            "photo.png.app",
            "photo.svg",
            "photo.html",
            "photo.terminal",
        ] {
            assert!(!is_picture(&attachment(name, "image/png")), "{name}");
        }
        let program = attachment("photo.command", "image/png");
        assert_eq!(kind_icon(&program), "icons/file.svg");
        assert!(!is_picture(&attachment("photo.png", "application/x-sh")));
        assert!(!is_picture(&attachment("photo", "image/svg+xml")));
    }

    #[test]
    fn each_kind_has_its_icon() {
        let icon = |name, mime| kind_icon(&attachment(name, mime));
        assert_eq!(
            icon("faktura.pdf", "application/pdf"),
            "icons/file-text.svg"
        );
        assert_eq!(
            icon("notes.docx", "application/octet-stream"),
            "icons/file-text.svg"
        );
        assert_eq!(
            icon("logo.zip", "application/zip"),
            "icons/file-archive.svg"
        );
        assert_eq!(
            icon("backup.tar.gz", "application/octet-stream"),
            "icons/file-archive.svg"
        );
        assert_eq!(icon("hero.jpg", "image/jpeg"), "icons/file-image.svg");
        assert_eq!(
            icon("wave.svg", "application/octet-stream"),
            "icons/file-image.svg"
        );
        assert_eq!(
            icon("data.bin", "application/octet-stream"),
            "icons/file.svg"
        );
    }

    #[test]
    fn a_copy_never_writes_over_a_file_and_a_folder_takes_the_subject() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("source.pdf");
        fs::write(&from, b"pdf").unwrap();
        let downloads = dir.path().join("Downloads");
        let first = save_copy(&from, &downloads, "faktura.pdf").unwrap();
        let second = save_copy(&from, &downloads, "faktura.pdf").unwrap();
        assert_eq!(first, downloads.join("faktura.pdf"));
        assert_eq!(second, downloads.join("faktura-2.pdf"));
        assert_eq!(fs::read(&second).unwrap(), b"pdf");
        assert!(crate::quarantine::read(&second).is_some(), "marked");
        // No extension, and one that only starts with a dot (hidden, kept inside).
        assert_eq!(
            save_copy(&from, &downloads, "README").unwrap(),
            downloads.join("README")
        );
        assert_eq!(
            save_copy(&from, &downloads, "README").unwrap(),
            downloads.join("README-2")
        );
        assert_eq!(
            save_copy(&from, &downloads, "../.secret").unwrap(),
            downloads.join("_.secret")
        );
        let folder = make_folder(&downloads, "Fwd: Faktúra 2026/11").unwrap();
        assert_eq!(folder, downloads.join("Faktúra 2026_11"));
        let again = make_folder(&downloads, "Re: Faktúra 2026/11").unwrap();
        assert_eq!(again, downloads.join("Faktúra 2026_11-2"));
        assert_eq!(
            make_folder(&downloads, "Re:").unwrap(),
            downloads.join("Attachments")
        );
        let long = make_folder(&downloads, &"a".repeat(300)).unwrap();
        assert_eq!(long.file_name().unwrap().len(), FOLDER_NAME);
        // In bytes, never half a character.
        let slovak = make_folder(&downloads, &"ľ".repeat(300)).unwrap();
        assert_eq!(
            slovak.file_name().unwrap().to_str(),
            Some("ľ".repeat(100).as_str())
        );
    }
}
