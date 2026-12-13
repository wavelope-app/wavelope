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
    let path = store.download(attachment)?.canonicalize()?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;
    use crate::store::Mailbox;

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
        let path = store.download(&attachment).unwrap();
        assert!(path.starts_with(dir.path().canonicalize().unwrap().join("Attachments")));
        assert_eq!(std::fs::metadata(&path).unwrap().len(), attachment.size);
        let stored = store.attachment(attachment.id).unwrap().unwrap();
        assert_eq!(stored.path.as_deref(), Some(path.as_path()));
        assert_eq!(store.download(&stored).unwrap(), path);
    }
}
