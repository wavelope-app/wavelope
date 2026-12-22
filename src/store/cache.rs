//! Attachment files are disposable. Only use a local, regular file in its own directory.
//! Two databases side by side can both have an attachment numbered 1.

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, ensure};
use rusqlite::params;

use super::{Attachment, Store};

impl Store {
    /// The attachment's file, downloaded now if it wasn't, from the sample's blobs
    /// (`mock_blob`). One from the server comes in the background (`downloads.rs`), and is kept
    /// with `save_download`.
    pub fn download(&self, attachment: &Attachment) -> Result<PathBuf> {
        self.in_transaction(|store| {
            let current = store.current_attachment(attachment)?;
            if let Some(path) = store.cached_file(&current) {
                return Ok(path.to_owned());
            }
            let blob_id = current
                .blob_id
                .as_deref()
                .context("missing attachment blob id")?;
            let data = store
                .mock_blob(blob_id)?
                .context("missing attachment data")?;
            store.write_download(&current, &data)
        })
    }

    /// The attachment's file, if it's downloaded.
    pub fn downloaded(&self, attachment: &Attachment) -> Option<PathBuf> {
        let current = self.current_attachment(attachment).ok()?;
        self.cached_file(&current).map(Path::to_path_buf)
    }

    /// Keeps `data`, the attachment's, downloaded from the server: its size is the server's.
    pub fn save_download(&self, attachment: &Attachment, data: &[u8]) -> Result<PathBuf> {
        self.in_transaction(|store| {
            let mut current = store.current_attachment(attachment)?;
            if let Some(path) = store.cached_file(&current) {
                return Ok(path.to_owned());
            }
            if data.len() as u64 != current.size {
                store.connection.execute(
                    "UPDATE attachments SET size = ?2 WHERE id = ?1",
                    params![current.id, data.len() as i64],
                )?;
                current.size = data.len() as u64;
            }
            store.write_download(&current, data)
        })
    }

    /// The attachment as it is now: still the message's, and the same blob.
    fn current_attachment(&self, attachment: &Attachment) -> Result<Attachment> {
        let current = self.attachment(attachment.id)?.context("attachment gone")?;
        ensure!(
            current.email_id == attachment.email_id && current.blob_id == attachment.blob_id,
            "attachment changed"
        );
        Ok(current)
    }

    fn write_download(&self, current: &Attachment, data: &[u8]) -> Result<PathBuf> {
        {
            let store = self;
            ensure!(
                data.len() as u64 == current.size,
                "attachment size mismatch"
            );

            let root = store.attachments_dir();
            fs::create_dir_all(&root)?;
            ensure!(
                root.symlink_metadata()?.is_dir(),
                "invalid attachment folder"
            );
            let dir = tempfile::Builder::new()
                .prefix(&format!("{}-", current.id))
                .permissions(fs::Permissions::from_mode(0o700))
                .tempdir_in(&root)?;
            let path = dir.path().join(file_name(&current.name));
            fs::File::create_new(&path)?.write_all(data)?;
            store.connection.execute(
                "UPDATE attachments SET path = ?2 WHERE id = ?1",
                params![
                    current.id,
                    path.to_str().context("invalid attachment path")?
                ],
            )?;
            let _ = dir.keep();
            log::debug!("downloaded attachment {} to {}", current.id, path.display());
            Ok(path)
        }
    }

    fn cached_file<'a>(&self, attachment: &'a Attachment) -> Option<&'a Path> {
        let path = attachment.path.as_deref()?;
        let root = self.attachments_dir();
        let dir = path.parent()?;
        let folder = dir.file_name()?.to_str()?;
        let meta = path.symlink_metadata().ok()?;
        (dir.parent()? == root
            && folder.starts_with(&format!("{}-", attachment.id))
            && path.file_name()? == file_name(&attachment.name).as_str()
            && root.symlink_metadata().ok()?.is_dir()
            && dir.symlink_metadata().ok()?.is_dir()
            && meta.is_file()
            && meta.len() == attachment.size)
            .then_some(path)
    }

    pub(super) fn remove_download(&self, attachment: &Attachment) {
        let Some(path) = self.cached_file(attachment) else {
            return;
        };
        if let Err(error) = fs::remove_file(path) {
            log::warn!("failed to remove {}: {error}", path.display());
        } else if let Some(dir) = path.parent() {
            // Never recursively delete other files that may have been saved beside it.
            let _ = fs::remove_dir(dir);
        }
    }
}

/// The longest name a file is given, in bytes: macOS takes 255, and `-999` may follow it
/// (`attachments::unique`).
const LONGEST_NAME: usize = 240;

/// A name that stays inside its folder and says what it is: no path separators, not empty, not
/// hidden, no invisible marks that turn it around, and not too long to be written (cut before its
/// extension, which says what opens it).
pub(crate) fn file_name(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| {
            if c.is_control()
                || matches!(c, '/' | ':' | '\\' | '\u{61c}' | '\u{200e}' | '\u{200f}'
                    | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    let name = name.trim().trim_start_matches('.');
    if name.is_empty() {
        return "attachment".into();
    }
    if name.len() <= LONGEST_NAME {
        return name.into();
    }
    let extension = (name.rfind('.').map(|dot| &name[dot..]))
        .filter(|extension| extension.len() <= 20)
        .unwrap_or_default();
    let stem = &name[..name.floor_char_boundary(LONGEST_NAME - extension.len())];
    format!("{stem}{extension}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;
    use crate::store::{Mailbox, Purge, ThreadState};

    #[test]
    fn keeps_names_inside_the_folder() {
        assert_eq!(file_name("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(file_name(".hidden"), "hidden");
        assert_eq!(file_name("  "), "attachment");
        assert_eq!(file_name("faktúra 11.pdf"), "faktúra 11.pdf");
        assert_eq!(file_name("fdp\u{200f}.exe"), "fdp_.exe");
        // One too long to be written keeps its extension, and no half of a character.
        let long = file_name(&format!("a{}.pdf", "ľ".repeat(200)));
        assert_eq!(long, format!("a{}.pdf", "ľ".repeat(117)));
        assert_eq!(file_name(&"a".repeat(300)).len(), LONGEST_NAME);
    }

    #[test]
    fn caches_are_private_and_purging_only_removes_the_download() {
        let folder = tempfile::tempdir().unwrap();
        let open = |name| {
            let store = Store::open(&folder.path().join(name)).unwrap();
            sample::seed(&store).unwrap();
            let attachment = store.attachment(1).unwrap().unwrap();
            let path = store.download(&attachment).unwrap();
            assert_eq!(store.download(&attachment).unwrap(), path);
            (store, attachment, path)
        };
        let (store, attachment, path) = open("first.sqlite");
        let (_, _, other) = open("other.sqlite");
        assert_ne!(path, other);
        let sibling = path.with_file_name("notes.txt");
        fs::write(&sibling, "keep").unwrap();
        let thread = store.thread_of(attachment.email_id).unwrap().unwrap();
        store
            .set_thread_state(thread, ThreadState::at(Mailbox::Trash))
            .unwrap();
        store.destroy_trash(Purge::Thread(thread)).unwrap();
        assert!(!path.exists());
        assert!(other.exists() && sibling.exists());
        assert!(store.download(&attachment).is_err());
    }

    #[test]
    fn a_symlink_is_never_used_as_a_download() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(&folder.path().join("mail.sqlite")).unwrap();
        sample::seed(&store).unwrap();
        let attachment = store.attachment(1).unwrap().unwrap();
        let path = store.download(&attachment).unwrap();
        let outside = folder.path().join("other");
        fs::rename(&path, &outside).unwrap();
        std::os::unix::fs::symlink(&outside, &path).unwrap();
        assert_ne!(store.download(&attachment).unwrap(), path);
        assert!(outside.exists());
    }
}
