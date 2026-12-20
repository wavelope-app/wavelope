//! Attachments and inline images from the server, downloaded in the background (Phase 6): the
//! main thread never waits for the network. One downloaded is kept beside the database
//! (`Store::save_download`), so it comes from there after. The sample's mail has its blobs in the
//! database (`Store::mock_blob`): those are written out at once, as before.
//!
//! While one comes, `progress` says how much of it has, and the windows are drawn again a few
//! times a second to show it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use gpui::{App, AppContext as _, Global};

use crate::store::{Attachment, Store};

/// What `fetch` gives back: the file, or why there's none.
pub type Fetched = Result<PathBuf, String>;

type Waiter = Box<dyn FnOnce(&Fetched, &mut App)>;

/// The downloads under way, by attachment: the bytes so far, and who waits for each.
#[derive(Default)]
struct Downloads {
    active: HashMap<i64, (Arc<AtomicU64>, Vec<Waiter>)>,
}

impl Global for Downloads {}

/// How often the windows are drawn again while something downloads.
const REDRAW: Duration = Duration::from_millis(250);

/// How much of attachment `id` has come, while it's downloading: bytes, of its size.
pub fn progress(id: i64, cx: &App) -> Option<u64> {
    let downloads = cx.try_global::<Downloads>()?;
    let (bytes, _) = downloads.active.get(&id)?;
    Some(bytes.load(Ordering::Relaxed))
}

/// Gets `attachment` into a file, then gives it to `done` (on the main thread): at once if it's
/// downloaded already or the sample's; else from the server, in the background (once, however
/// many ask for it meanwhile).
pub fn fetch(
    attachment: &Attachment,
    cx: &mut App,
    done: impl FnOnce(&Fetched, &mut App) + 'static,
) {
    let store = cx.global::<Store>();
    if let Some(path) = store.downloaded(attachment) {
        return done(&Ok(path), cx);
    }
    let Some(blob) = attachment.blob_id.clone() else {
        return done(&Err("it has no blob".into()), cx);
    };
    let sample = store.mock_blob(&blob).ok().flatten().is_some();
    let client = crate::sync::client(cx);
    let Some(client) = client.filter(|_| !sample) else {
        let result = store
            .download(attachment)
            .map_err(|error| format!("{error:#}"));
        return done(&result, cx);
    };
    let downloads = cx.default_global::<Downloads>();
    if let Some((_, waiters)) = downloads.active.get_mut(&attachment.id) {
        waiters.push(Box::new(done));
        return;
    }
    let bytes = Arc::new(AtomicU64::new(0));
    (downloads.active).insert(attachment.id, (bytes.clone(), vec![Box::new(done)]));
    log::info!("downloading attachment {} from the server", attachment.id);
    let (name, kind) = (attachment.name.clone(), attachment.mime_type.clone());
    let download = cx.background_spawn(async move {
        client
            .download(&blob, &name, &kind, &bytes)
            .map_err(|error| format!("{error:#}"))
    });
    let attachment = attachment.clone();
    cx.spawn(async move |cx| {
        let data: Result<Vec<u8>, String> = download.await;
        cx.update(|cx| {
            let result = data.and_then(|data| {
                (cx.global::<Store>().save_download(&attachment, &data))
                    .map_err(|error| format!("{error:#}"))
            });
            if let Err(error) = &result {
                log::warn!("failed to download attachment {}: {error}", attachment.id);
            }
            let waiters = (cx
                .default_global::<Downloads>()
                .active
                .remove(&attachment.id))
            .map(|(_, waiters)| waiters)
            .unwrap_or_default();
            for waiter in waiters {
                waiter(&result, cx);
            }
            cx.refresh_windows();
        });
    })
    .detach();
    // Its progress shows as it comes.
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(REDRAW).await;
            let going = cx.update(|cx| {
                let going = cx
                    .try_global::<Downloads>()
                    .is_some_and(|downloads| !downloads.active.is_empty());
                if going {
                    cx.refresh_windows();
                }
                going
            });
            if !going {
                return;
            }
        }
    })
    .detach();
}

/// Gets each of `attachments` into a file (`fetch`), then gives `done` what came of each, in
/// their order.
pub fn fetch_each(
    attachments: Vec<Attachment>,
    cx: &mut App,
    done: impl FnOnce(Vec<(Attachment, Fetched)>, &mut App) + 'static,
) {
    if attachments.is_empty() {
        return done(Vec::new(), cx);
    }
    type Results = Vec<Option<(Attachment, Fetched)>>;
    let results: Rc<RefCell<Results>> = Rc::new(RefCell::new(vec![None; attachments.len()]));
    let done = Rc::new(RefCell::new(Some(done)));
    for (at, attachment) in attachments.into_iter().enumerate() {
        let (results, done) = (results.clone(), done.clone());
        let fetched = attachment.clone();
        fetch(&fetched, cx, move |result, cx| {
            let all_came = {
                let mut results = results.borrow_mut();
                results[at] = Some((attachment, result.clone()));
                results.iter().all(Option::is_some)
            };
            // The last to come (each borrow let go of first: `done` may fetch again).
            let Some(done) = all_came.then(|| done.borrow_mut().take()).flatten() else {
                return;
            };
            let all = results.take().into_iter().flatten().collect();
            done(all, cx);
        });
    }
}

/// Gets each of `attachments` into a file (`fetch`), then calls `done`, whether they came or
/// not (one that didn't is logged).
pub fn fetch_all(
    attachments: Vec<Attachment>,
    cx: &mut App,
    done: impl FnOnce(&mut App) + 'static,
) {
    if attachments.is_empty() {
        return done(cx);
    }
    let left = std::rc::Rc::new(std::cell::Cell::new(attachments.len()));
    let done = std::rc::Rc::new(std::cell::RefCell::new(Some(done)));
    for attachment in attachments {
        let (left, done) = (left.clone(), done.clone());
        let id = attachment.id;
        fetch(&attachment, cx, move |result, cx| {
            if let Err(error) = result {
                log::warn!("failed to fetch attachment {id}: {error}");
            }
            left.set(left.get() - 1);
            if left.get() == 0
                && let Some(done) = done.borrow_mut().take()
            {
                done(cx);
            }
        });
    }
}
