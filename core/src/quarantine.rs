//! Files from mail are marked as downloaded, as a browser's and Mail's are
//! (`com.apple.quarantine`): macOS checks an app, a script or an installer among them, and asks,
//! before it first runs. A document opens as it would without. Every attachment is marked as it's
//! written here, and every copy saved from a message; one written by an older Wavelope, as it's
//! opened. See doc/attachment-security.md for what more could be done.

use std::path::Path;

use anyhow::Result;

/// What macOS is told of the file: which app brought it (its question names it), and how. The
/// keys and the kind are Launch Services' (`LSQuarantine.h`), by their values.
#[cfg(target_os = "macos")]
const PROPERTIES: [(&str, &str); 2] = [
    ("LSQuarantineAgentName", "Wavelope"),
    ("LSQuarantineType", "LSQuarantineTypeEmailAttachment"),
];

/// Marks the file at `path` as downloaded, unless it is already: one the operator has let run
/// since isn't asked about again.
#[cfg(target_os = "macos")]
pub fn mark(path: &Path) -> Result<()> {
    use anyhow::{Context as _, anyhow};
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_foundation::{NSDictionary, NSError, NSString, NSURL, NSURLQuarantinePropertiesKey};

    let what = || format!("marking {} as downloaded", path.display());
    let failed = |error: Retained<NSError>| anyhow!("{}", error.localizedDescription());
    let text = path.to_str().context("its path isn't text")?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(text));
    let mut marked: Option<Retained<AnyObject>> = None;
    // SAFETY: the key is Foundation's, and its value a dictionary (or none), kept as an object.
    unsafe { url.getResourceValue_forKey_error(&mut marked, NSURLQuarantinePropertiesKey) }
        .map_err(failed)
        .with_context(what)?;
    if marked.is_some() {
        return Ok(());
    }
    let keys = PROPERTIES.map(|(key, _)| NSString::from_str(key));
    let values = PROPERTIES.map(|(_, value)| NSString::from_str(value));
    let properties = NSDictionary::from_slices(
        &keys.each_ref().map(|key| &**key),
        &values.each_ref().map(|value| &**value),
    );
    // SAFETY: the key's value is a dictionary of Launch Services' keys, strings to strings.
    unsafe { url.setResourceValue_forKey_error(Some(&properties), NSURLQuarantinePropertiesKey) }
        .map_err(failed)
        .with_context(what)
}

/// Only macOS keeps such a mark: an iPhone runs nothing that came in a file.
#[cfg(not(target_os = "macos"))]
pub fn mark(_path: &Path) -> Result<()> {
    Ok(())
}

/// The mark on the file at `path`, as it's kept with it (`xattr -p`); none, unmarked.
#[cfg(any(test, feature = "test-support"))]
pub fn read(path: &Path) -> Option<String> {
    let output = std::process::Command::new("/usr/bin/xattr")
        .args(["-p", "com.apple.quarantine"])
        .arg(path)
        .output()
        .ok()?;
    (output.status.success()).then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_marked_as_downloaded_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Faktúra č. 1.command");
        std::fs::write(&path, "echo").unwrap();
        assert_eq!(read(&path), None);
        mark(&path).unwrap();
        let first = read(&path).expect("marked");
        // Its flags: a download. (Which app brought it, macOS keeps apart, by its id.)
        assert!(first.starts_with("0081;"), "{first}");
        // Marked already, it keeps its mark (whether it was let run is in it).
        mark(&path).unwrap();
        assert_eq!(read(&path), Some(first));
        assert!(mark(&dir.path().join("none")).is_err());
    }
}
