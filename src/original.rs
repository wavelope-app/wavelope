//! The original of a message: its HTML part as it came, in a window of its own, for when what the
//! sheet shows (our subset of it: `rich.rs`) isn't enough: a `WKWebView` filling the window, as a
//! gpui `NativeView` (composited under gpui's own content, where its element is).
//!
//! Nothing runs and nothing calls home unless it may: JavaScript is off; the page's
//! Content-Security-Policy (`page`) loads images, fonts and styles from the web only when the
//! sender's remote content is allowed (`Store::remote_content`, which fails closed), and its
//! inline images (`cid:`) then come from its attachments, as data URLs. What the policy doesn't
//! cover, a `<link>` that connects ahead (`rel=preconnect`), is taken out of the HTML. A click on a link opens
//! it in the browser (`Navigation`); the page itself never goes anywhere.

use std::ptr::NonNull;

use anyhow::{Context as _, Result};
use gpui::{
    App, AppContext, Context, FocusHandle, Focusable, NativeView, Render, SharedString,
    TitlebarOptions, Window, WindowBounds, WindowOptions, div, prelude::*, px, size,
};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSError, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use objc2_web_kit::{
    WKNavigation, WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate,
    WKNavigationType, WKWebView, WKWebViewConfiguration, WKWebsiteDataStore,
};

use crate::LogErr;
use crate::debug_log;
use crate::keys::CloseWindow;
use crate::store::{Attachment, Email, EmailId, RemoteContent, Store};
use crate::theme::theme;

/// The window's size when it opens: about as wide as mail is laid out for.
const SIZE: (f32, f32) = (820., 900.);

/// Opens the original of `email` (its HTML part) in a window of its own. Nothing happens for a
/// message with no HTML part.
pub fn open(email: &Email, cx: &mut App) {
    if crate::off_screen() {
        debug_log(format_args!(
            "would open the original of email {}",
            email.id
        ));
        return;
    }
    // Its inline images first, from the server if they aren't here (in the background).
    let store = cx.global::<Store>();
    if store.remote_content(email) == RemoteContent::Allowed {
        let wanted = inline_attachments(store, email.id);
        if wanted
            .iter()
            .any(|attachment| store.downloaded(attachment).is_none())
        {
            let email = email.clone();
            crate::downloads::fetch_all(wanted, cx, move |cx| show(&email, cx));
            return;
        }
    }
    show(email, cx);
}

fn show(email: &Email, cx: &mut App) {
    let store = cx.global::<Store>();
    let html = store.html(email.id).log_err("read the original");
    let Some(html) = html.flatten() else {
        return;
    };
    let remote = store.remote_content(email);
    let images = match remote {
        RemoteContent::Allowed => inline_images(store, email.id),
        RemoteContent::Blocked => Vec::new(),
    };
    let page = page(&html, remote, &images);
    let id = email.id;
    let title: SharedString = email.subject.clone().into();
    let bounds = gpui::Bounds::centered(None, size(px(SIZE.0), px(SIZE.1)), cx);
    let result = cx.open_window(
        crate::place_window(WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(title.clone()),
                appears_transparent: false,
                traffic_light_position: None,
            }),
            window_min_size: Some(size(px(360.), px(300.))),
            ..Default::default()
        }),
        |window, cx| cx.new(|cx| OriginalWindow::new(id, &page, window, cx)),
    );
    if result.log_err("open the original").is_some() {
        log::info!(
            "opened the original of email {id} (remote content {})",
            match remote {
                RemoteContent::Allowed => "allowed",
                RemoteContent::Blocked => "blocked",
            }
        );
    }
}

/// The message's inline images the original shows (attachments with a content id, images, 25 MB
/// of them at most).
fn inline_attachments(store: &Store, email_id: EmailId) -> Vec<Attachment> {
    let attachments = store
        .attachments(email_id)
        .log_err("read the attachments")
        .unwrap_or_default();
    let mut remaining = 25 * 1024 * 1024;
    attachments
        .into_iter()
        .filter(|attachment| {
            if attachment.content_id.is_none()
                || !attachment.mime_type.starts_with("image/")
                || attachment.size > remaining
            {
                return false;
            }
            remaining -= attachment.size;
            true
        })
        .collect()
}

/// The message's inline images (`inline_attachments`), downloaded now if they weren't (the
/// sample's; the server's are by now): their content id, type and bytes.
fn inline_images(store: &Store, email_id: EmailId) -> Vec<(String, String, Vec<u8>)> {
    inline_attachments(store, email_id)
        .into_iter()
        .filter_map(|attachment| {
            let content_id = attachment.content_id.clone()?;
            let read = || -> Result<Vec<u8>> {
                let path = store.download(&attachment)?;
                crate::images::read_file(&path)
                    .with_context(|| format!("reading {}", path.display()))
            };
            let data = read().log_err(format_args!("read inline image {content_id}"))?;
            Some((content_id, attachment.mime_type.clone(), data))
        })
        .collect()
}

/// The page the web view loads: the HTML as it came, after a Content-Security-Policy that lets
/// nothing run, and loads nothing from the web unless `remote` allows it (images, fonts, styles,
/// media; never frames or anything else). Its inline images (`cid:`, given in `images`) become
/// data URLs.
fn page(html: &str, remote: RemoteContent, images: &[(String, String, Vec<u8>)]) -> String {
    let policy = match remote {
        RemoteContent::Allowed => {
            "default-src 'none'; style-src * 'unsafe-inline'; img-src * data:; font-src * data:; \
             media-src *"
        }
        RemoteContent::Blocked => {
            "default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:"
        }
    };
    // WebKit follows `<link rel=preconnect>` whatever the policy says: the sender would see the
    // message opened. Nothing else a `<link>` does is allowed here anyway.
    let mut body = match remote {
        RemoteContent::Allowed => html.to_string(),
        RemoteContent::Blocked => without_links(html),
    };
    // Only embed image types. Neither header field may inject HTML into the replacement.
    let mut remaining = 32 * 1024 * 1024;
    for (content_id, mime_type, data) in images {
        let Some(subtype) = mime_type.strip_prefix("image/") else {
            continue;
        };
        if subtype.is_empty()
            || !subtype
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+.-".contains(&b))
            || content_id.is_empty()
            || content_id.contains(['"', '\'', '<', '>'])
        {
            continue;
        }
        for quote in ['"', '\''] {
            let cid = format!("{quote}cid:{content_id}{quote}");
            let count = body.matches(&cid).count();
            if count == 0 {
                continue;
            }
            let size = (data.len().div_ceil(3) * 4 + mime_type.len() + 15).saturating_mul(count);
            if size > remaining {
                continue;
            }
            remaining -= size;
            let url = format!("{quote}data:{mime_type};base64,{}{quote}", base64(data));
            body = body.replace(&cid, &url);
        }
    }
    // Before anything in the HTML: the parser puts it in the head, whatever follows.
    format!(
        "<meta http-equiv=\"x-dns-prefetch-control\" content=\"off\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{policy}; form-action 'none'; base-uri 'none'\">\
         <meta name=\"referrer\" content=\"no-referrer\">\n{body}"
    )
}

/// `html` with no `<link>` elements: each made one that means nothing (`<x-link`).
fn without_links(html: &str) -> String {
    const TAG: &str = "<link";
    let mut out = String::with_capacity(html.len());
    let mut kept = 0;
    // ASCII, so its places in the lowercase copy are the HTML's.
    for (at, _) in html.to_ascii_lowercase().match_indices(TAG) {
        out.push_str(&html[kept..at]);
        out.push_str("<x-link");
        kept = at + TAG.len();
    }
    out.push_str(&html[kept..]);
    out
}

/// Standard base64, with padding.
fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let bytes = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = u32::from_be_bytes([0, bytes[0], bytes[1], bytes[2]]);
        for (index, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if index <= chunk.len() {
                out.push(ALPHABET[(n >> shift & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// What a click on a link in the original does: one to the web or an address opens in the
/// browser (or the mail app); the page itself only ever loads the HTML it was given.
fn allows(url: &str, link: bool) -> Option<bool> {
    if url == "about:blank" && !link {
        return Some(true);
    }
    let opens = crate::rich::external_link(url);
    (link && opens).then_some(false)
}

pub struct OriginalWindow {
    id: EmailId,
    focus_handle: FocusHandle,
    /// The web view, in the window: gpui keeps it there while this is kept.
    view: Option<NativeView>,
    /// Kept for as long as the window: the web view's delegate (which it holds weakly).
    _navigation: Option<Retained<Navigation>>,
}

impl OriginalWindow {
    fn new(id: EmailId, page: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let (view, navigation) = web_view(id, page, window, cx)
            .log_err(format_args!("show the original of email {id}"))
            .unzip();
        // The web view has the keyboard (arrows and space scroll it), but ⌘W is the window's.
        match &view {
            Some(view) => {
                view.reserve_action::<CloseWindow>();
                window.focus(&view.focus_handle(cx), cx);
            }
            None => window.focus(&focus_handle, cx),
        }
        Self {
            id,
            focus_handle,
            view,
            _navigation: navigation,
        }
    }

    fn close(&mut self, _: &CloseWindow, window: &mut Window, _: &mut Context<Self>) {
        log::debug!("closed the original of email {}", self.id);
        window.remove_window();
    }
}

/// A web view loading `page`, attached to `window` (the element `NativeView` makes shows it).
fn web_view(
    id: EmailId,
    page: &str,
    window: &mut Window,
    cx: &mut App,
) -> Result<(NativeView, Retained<Navigation>)> {
    let mtm = MainThreadMarker::new().context("not on the main thread")?;
    let (web_view, navigation) = unsafe {
        let configuration = WKWebViewConfiguration::new(mtm);
        configuration.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
        configuration
            .defaultWebpagePreferences()
            .setAllowsContentJavaScript(false);
        let frame = NSRect::new(
            NSPoint::new(0., 0.),
            NSSize::new(SIZE.0.into(), SIZE.1.into()),
        );
        let web_view =
            WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), frame, &configuration);
        let navigation = Navigation::new(id, mtm);
        web_view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*navigation)));
        web_view.loadHTMLString_baseURL(&NSString::from_str(page), None);
        (web_view, navigation)
    };
    let pointer = NonNull::from(&*web_view).cast();
    // SAFETY: a live NSView in no view hierarchy; gpui retains it, and decides its frame.
    let view = unsafe { NativeView::new(pointer, window, cx) }?;
    Ok((view, navigation))
}

impl Focusable for OriginalWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for OriginalWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context("Original")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::close))
            .size_full()
            .bg(theme(cx).sheet)
            .children(self.view.clone())
    }
}

define_class!(
    /// The web view's navigation delegate: the page loads what it was given, and a link
    /// clicked opens in the browser instead (`allows`).
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WaterwayOriginalNavigation"]
    #[ivars = i64]
    struct Navigation;

    unsafe impl NSObjectProtocol for Navigation {}

    unsafe impl WKNavigationDelegate for Navigation {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide_policy(
            &self,
            _web_view: &WKWebView,
            action: &WKNavigationAction,
            decision_handler: &block2::DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            let (url, link) = unsafe {
                let url = action.request().URL().and_then(|url| url.absoluteString());
                let link = action.navigationType() == WKNavigationType::LinkActivated;
                (url.map(|url| url.to_string()).unwrap_or_default(), link)
            };
            let policy = match allows(&url, link) {
                Some(true) => WKNavigationActionPolicy::Allow,
                Some(false) => {
                    debug_log(format_args!("opened link {url}"));
                    crate::opening::url(&url).log_err(format_args!("open {url}"));
                    WKNavigationActionPolicy::Cancel
                }
                None => WKNavigationActionPolicy::Cancel,
            };
            decision_handler.call((policy,));
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn did_finish(&self, _web_view: &WKWebView, _navigation: Option<&WKNavigation>) {
            log::debug!("loaded the original of email {}", self.ivars());
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn did_fail_provisional(
            &self,
            _web_view: &WKWebView,
            _navigation: Option<&WKNavigation>,
            error: &NSError,
        ) {
            log::warn!("the original's web view failed to load: {error:?}");
        }

        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn did_fail(
            &self,
            _web_view: &WKWebView,
            _navigation: Option<&WKNavigation>,
            error: &NSError,
        ) {
            log::warn!("the original's web view failed: {error:?}");
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn content_process_terminated(&self, _web_view: &WKWebView) {
            log::warn!("the original's web view: its content process ended");
        }
    }
);

impl Navigation {
    /// For the original of email `id`.
    fn new(id: EmailId, mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(id.0);
        unsafe { msg_send![super(this), init] }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_runs_nothing_and_loads_from_the_web_only_when_allowed() {
        let html = r#"<html><head><title>Hi</title></head><body><img src="cid:logo@x">
            <img src="https://example.com/pixel.gif"></body></html>"#;
        let images = [("logo@x".to_string(), "image/png".into(), b"PNG".to_vec())];
        let blocked = page(html, RemoteContent::Blocked, &[]);
        assert!(blocked.starts_with(
            "<meta http-equiv=\"x-dns-prefetch-control\" content=\"off\">\
             <meta http-equiv=\"Content-Security-Policy\""
        ));
        assert!(blocked.contains("default-src 'none'; style-src 'unsafe-inline'; img-src data:"));
        assert!(blocked.contains("cid:logo@x"));
        let allowed = page(html, RemoteContent::Allowed, &images);
        assert!(allowed.contains("img-src * data:"));
        assert!(!allowed.contains("script-src"));
        assert!(allowed.contains(r#"src="data:image/png;base64,UE5H""#));
    }

    /// WebKit connects for one whatever the Content-Security-Policy says.
    #[test]
    fn a_blocked_page_connects_nowhere_ahead() {
        let html = "<LINK rel=preconnect href='https://t.example.com'>ľ<link\nrel=icon>";
        let blocked = page(html, RemoteContent::Blocked, &[]);
        assert!(
            blocked.ends_with(
                "<x-link rel=preconnect href='https://t.example.com'>ľ<x-link\nrel=icon>"
            )
        );
        assert!(page(html, RemoteContent::Allowed, &[]).ends_with(html));
    }

    #[test]
    fn inline_images_do_not_replace_partial_ids_or_inject_attributes() {
        let html = r#"<img src="cid:logo2"><img src="cid:bad">"#;
        let images = [
            ("logo".into(), "image/png".into(), vec![1]),
            ("bad".into(), "image/png\" title=\"extra".into(), vec![1]),
        ];
        let rendered = page(html, RemoteContent::Allowed, &images);
        assert!(rendered.ends_with(html));
        assert!(rendered.contains("form-action 'none'"));
    }

    #[test]
    fn base64_pads_to_four() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"M"), "TQ==");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"hello world"), "aGVsbG8gd29ybGQ=");
    }

    #[test]
    fn a_link_opens_in_the_browser_and_the_page_goes_nowhere() {
        assert_eq!(allows("about:blank", false), Some(true));
        assert_eq!(allows("https://example.com/", true), Some(false));
        assert_eq!(allows("mailto:jana@example.sk", true), Some(false));
        // Not a click: a redirect, a form, a frame.
        assert_eq!(allows("https://example.com/", false), None);
        assert_eq!(allows("file:///etc/passwd", true), None);
        assert_eq!(allows("javascript:alert(1)", true), None);
    }
}
