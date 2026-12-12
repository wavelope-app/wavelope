//! Attachments download only when you open one. Until then the database has just their name,
//! type and size. The first open downloads it to the Attachments folder next to the database;
//! later ones open that copy.
//!
//! Until Phase 6 the "server" is the sample's mock blob store; then the blob comes over JMAP.

use std::path::PathBuf;
use std::process::Command;

use anyhow::{Context as _, Result};

use crate::debug_log;
use crate::store::{Attachment, Store};

/// Downloads the attachment if it isn't yet, then opens it in its app. Returns where it is.
pub fn open(store: &Store, attachment: &Attachment) -> Result<PathBuf> {
    let path = download(store, attachment)?;
    if crate::off_screen() {
        debug_log(format_args!("opened attachment {}", attachment.id));
        return Ok(path);
    }
    // The e2e test opens attachments without taking the keyboard away from Waterway.
    let mut command = Command::new("open");
    if std::env::var_os("WATERWAY_OPEN_IN_BACKGROUND").is_some() {
        command.arg("-g");
    }
    command
        .arg(&path)
        .spawn()
        .with_context(|| format!("opening {}", path.display()))?;
    debug_log(format_args!("opened attachment {}", attachment.id));
    Ok(path)
}

/// The attachment on disk, downloaded now if it wasn't already.
pub fn download(store: &Store, attachment: &Attachment) -> Result<PathBuf> {
    if let Some(path) = &attachment.path
        && path.exists()
    {
        return Ok(path.clone());
    }
    let blob_id = attachment
        .blob_id
        .as_deref()
        .context("the attachment has no content on the server")?;
    let data = store
        .mock_blob(blob_id)?
        .context("the server doesn't have the attachment")?;
    let dir = store.attachments_dir().join(attachment.id.to_string());
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    let path = dir.join(file_name(&attachment.name));
    std::fs::write(&path, data).with_context(|| format!("writing {}", path.display()))?;
    store.set_attachment_path(attachment.id, &path)?;
    debug_log(format_args!(
        "downloaded attachment {} to {}",
        attachment.id,
        path.display()
    ));
    Ok(path)
}

/// A name that stays inside its folder: no path separators, not empty, not hidden.
fn file_name(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| {
            if matches!(c, '/' | ':' | '\0') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let name = name.trim().trim_start_matches('.');
    if name.is_empty() {
        "attachment".into()
    } else {
        name.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;
    use crate::store::Mailbox;

    #[test]
    fn keeps_names_inside_the_folder() {
        assert_eq!(file_name("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(file_name(".hidden"), "hidden");
        assert_eq!(file_name("  "), "attachment");
        assert_eq!(file_name("faktúra 11.pdf"), "faktúra 11.pdf");
    }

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
        let path = download(&store, &attachment).unwrap();
        assert!(path.starts_with(dir.path().join("Attachments")));
        assert_eq!(std::fs::metadata(&path).unwrap().len(), attachment.size);
        let stored = store.attachment(attachment.id).unwrap().unwrap();
        assert_eq!(stored.path.as_deref(), Some(path.as_path()));
        assert_eq!(download(&store, &stored).unwrap(), path);
    }
}
