//! Files attached to drafts, uploaded by the sync on its own thread just before the draft's
//! revision (or the message) is written to the server: how far each has got, and why one
//! couldn't be, for the box while writing (`compose/files.rs`) to show. Shared between threads.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

#[derive(Default)]
struct Uploads {
    /// Under way, by attachment: the bytes sent so far, and how many it has.
    active: HashMap<i64, (Arc<AtomicU64>, u64)>,
    /// The last try failed, by attachment: why.
    failed: HashMap<i64, String>,
}

static UPLOADS: LazyLock<Mutex<Uploads>> = LazyLock::new(Mutex::default);

fn uploads() -> std::sync::MutexGuard<'static, Uploads> {
    UPLOADS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Attachment `id`'s upload of `total` bytes starts: where to count what's sent.
pub fn start(id: i64, total: u64) -> Arc<AtomicU64> {
    let sent = Arc::new(AtomicU64::new(0));
    let mut uploads = uploads();
    uploads.failed.remove(&id);
    uploads.active.insert(id, (sent.clone(), total));
    sent
}

/// Attachment `id`'s upload is over: done, or `failed` and why.
pub fn finish(id: i64, failed: Option<String>) {
    let mut uploads = uploads();
    uploads.active.remove(&id);
    match failed {
        Some(error) => uploads.failed.insert(id, error),
        None => uploads.failed.remove(&id),
    };
}

/// How far attachment `id` has got while it uploads: bytes sent, of how many.
pub fn progress(id: i64) -> Option<(u64, u64)> {
    let uploads = uploads();
    let (sent, total) = uploads.active.get(&id)?;
    Some((sent.load(Ordering::Relaxed), *total))
}

/// Why attachment `id` couldn't be uploaded, the last time it was tried.
pub fn failure(id: i64) -> Option<String> {
    uploads().failed.get(&id).cloned()
}
