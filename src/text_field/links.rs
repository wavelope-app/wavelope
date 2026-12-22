//! Links: what's a URL, ⌘K's popup while writing (`LinkPopup`), and the URL that shows as the
//! mouse rests on one while reading (`LinkTip`).

use std::ops::Range;
use std::time::{Duration, Instant};

use gpui::{
    App, Bounds, ClickEvent, Context, Entity, Focusable, KeyDownEvent, MouseButton, MouseDownEvent,
    Pixels, Point, Subscription, Task, Window, anchored, deferred, div, point, prelude::*, px,
    size,
};

use super::editing::clipboard_text;
use super::menu::{placed, placed_div};
use super::{
    DismissMenu, Indent, Newline, Outdent, TextField, ToggleBold, ToggleCode, ToggleItalic,
    ToggleLink, ToggleStrikethrough,
};
use crate::address;
use crate::rich;
use crate::theme::{self, theme};

impl TextField {
    /// The link at `offset` (touching it counts), if there's one.
    pub(super) fn link_around(&self, offset: usize) -> Option<Range<usize>> {
        self.spans
            .iter()
            .find(|span| {
                matches!(span.style, rich::Style::Link(_))
                    && span.range.start <= offset
                    && offset <= span.range.end
            })
            .map(|span| span.range.clone())
    }

    /// The link `offset` is in or at either end of: its words and URL.
    fn link_span_around(&self, offset: usize) -> Option<(Range<usize>, String)> {
        self.spans.iter().find_map(|span| match &span.style {
            rich::Style::Link(url) if span.range.start <= offset && offset <= span.range.end => {
                Some((span.range.clone(), url.clone()))
            }
            _ => None,
        })
    }

    /// ⌘K: the link popup (`LinkPopup`) for the selection or the link the cursor's in.
    pub(super) fn toggle_link(
        &mut self,
        _: &ToggleLink,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.rich || self.read_only {
            cx.propagate();
            return;
        }
        self.open_link_popup(true, window, cx);
    }

    /// Opens the link popup (`LinkPopup`): for the selection, with any link it's in or over
    /// (theirs and its words together), or with nothing selected for the link the cursor's in.
    /// Neither: nothing. Its field has the link's URL; for words that aren't a link yet, the URL
    /// on the clipboard or the one they are (so ⌘K and Return link them to it), or nothing.
    /// With `keyboard`, the keyboard goes to its field, all of it selected.
    pub(super) fn open_link_popup(
        &mut self,
        keyboard: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.rich || self.read_only {
            return;
        }
        let selected = self.selected_range.clone();
        let (range, url) = if selected.is_empty() {
            match self.link_span_around(selected.start) {
                Some((range, url)) => (range, Some(url)),
                None => return,
            }
        } else {
            let links: Vec<(Range<usize>, &String)> = (self.spans.iter())
                .filter_map(|span| match &span.style {
                    rich::Style::Link(url)
                        if span.range.start <= selected.end && selected.start <= span.range.end =>
                    {
                        Some((span.range.clone(), url))
                    }
                    _ => None,
                })
                .collect();
            let start =
                (links.iter().map(|(range, _)| range.start)).fold(selected.start, usize::min);
            let end = (links.iter().map(|(range, _)| range.end)).fold(selected.end, usize::max);
            (start..end, links.first().map(|(_, url)| (*url).clone()))
        };
        let prefill = url.clone().unwrap_or_else(|| {
            let clipboard = clipboard_text(cx);
            [clipboard.as_deref(), Some(&self.content[range.clone()])]
                .into_iter()
                .flatten()
                .find_map(link_url)
                .unwrap_or_default()
        });
        self.close_link_popup(window, cx);
        let input = cx.new(|cx| {
            let mut input = TextField::new("Paste or type a URL", window, cx);
            input.set_text(&prefill, prefill.len(), cx);
            input
        });
        input.update(cx, |input, cx| input.select_all_text(window, cx));
        let handle = input.focus_handle(cx);
        // Its field let go of the keyboard, not to the text (Return, Escape and the X give it
        // back there, closing it first): it goes.
        let _blur = cx.on_blur(&handle, window, |this, window, cx| {
            if !this.focus_handle.is_focused(window) {
                this.close_link_popup(window, cx);
            }
        });
        crate::debug_log(format_args!(
            "opened the link popup on {}..{}{}",
            range.start,
            range.end,
            if url.is_some() { ", a link" } else { "" },
        ));
        self.link_popup = Some(LinkPopup {
            range,
            url,
            input,
            shook: None,
            _blur,
        });
        if keyboard {
            window.focus(&handle, cx);
        }
        cx.notify();
    }

    /// Return in the link popup: its words linked to what's typed (`typed_url`), or with nothing
    /// typed the link taken off, and the cursor after them. Not a URL: it shakes, and stays.
    fn apply_link_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(popup) = &mut self.link_popup else {
            return;
        };
        let typed = popup.input.read(cx).text().trim().to_string();
        let url = match typed_url(&typed) {
            _ if typed.is_empty() => None,
            Some(url) => Some(url),
            None => {
                crate::debug_log(format_args!("the link popup refused {typed}"));
                if !cx.reduce_motion() {
                    popup.shook = Some(crate::now(cx));
                }
                cx.notify();
                return;
            }
        };
        let (range, was_link) = (popup.range.clone(), popup.url.is_some());
        // Not if that's what all of the words link to already. One link's URL isn't all of them:
        // a selection can go past it, or over another.
        let linked = url.as_ref().is_some_and(|url| {
            (self.link_span_around(range.start))
                .is_some_and(|(link, to)| to == *url && link.end >= range.end)
        });
        if !linked && (url.is_some() || was_link) {
            self.set_link(range.clone(), url, cx);
        }
        // Typing goes on after the words, not over them (a link doesn't go on as typed).
        self.close_link_popup(window, cx);
        self.move_to(range.end.min(self.content.len()), window, cx);
    }

    /// The link popup's X: its words aren't a link any more.
    fn remove_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(popup) = &self.link_popup else {
            return;
        };
        let range = popup.range.clone();
        let linked = (self.spans.iter()).any(|span| {
            matches!(span.style, rich::Style::Link(_))
                && span.range.start < range.end
                && range.start < span.range.end
        });
        if linked {
            self.set_link(range, None, cx);
        }
        self.close_link_popup(window, cx);
    }

    /// Links `range` to `url`, or with none takes the links there off (`Rich::set_link`): ⌘Z
    /// undoes it. Logged `linked N..M to URL` or `took the link off N..M`.
    fn set_link(&mut self, range: Range<usize>, url: Option<String>, cx: &mut Context<Self>) {
        let valid = |offset| offset <= self.content.len() && self.content.is_char_boundary(offset);
        if range.is_empty() || !valid(range.start) || !valid(range.end) {
            return;
        }
        match &url {
            Some(url) => crate::debug_log(format_args!(
                "linked {}..{} to {url}",
                range.start, range.end
            )),
            None => crate::debug_log(format_args!(
                "took the link off {}..{}",
                range.start, range.end
            )),
        }
        self.restyle(cx, |rich| rich.set_link(range, url));
    }

    /// Closes the link popup, if it's open, the text's words as they are: the keyboard back in
    /// the text if it was in the popup's field. Logged `closed the link popup`.
    pub(super) fn close_link_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(popup) = self.link_popup.take() else {
            return;
        };
        if popup.input.focus_handle(cx).is_focused(window) {
            window.focus(&self.focus_handle, cx);
        }
        crate::debug_log(format_args!("closed the link popup"));
        cx.notify();
    }

    /// The cursor moved, or the text changed, with the keyboard in the text: a popup opened by
    /// a click follows it from link to link, and goes when it leaves them.
    pub(super) fn follow_link_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(popup) = &self.link_popup else {
            return;
        };
        if popup.input.focus_handle(cx).is_focused(window) {
            return;
        }
        let link = (self.selected_range.is_empty())
            .then(|| self.link_span_around(self.cursor_offset()))
            .flatten();
        let Some((range, url)) = link else {
            return self.close_link_popup(window, cx);
        };
        let popup = self.link_popup.as_mut().expect("open");
        if popup.url.as_ref() != Some(&url) {
            (popup.input).update(cx, |input, cx| input.set_text(&url, url.len(), cx));
        }
        popup.range = range;
        popup.url = Some(url);
        cx.notify();
    }

    /// What a click at `position` (in the window) opens (`link_at`), where the mouse is over
    /// it, as it was drawn last: where the pointing hand shows, and what a right-click's Copy URL
    /// copies.
    pub(super) fn link_under(&self, position: Point<Pixels>) -> Option<String> {
        self.link_spot(position).map(|(url, _)| url)
    }

    /// `link_under`, and where its URL shows (`LinkTip::row`), in the window.
    pub(super) fn link_spot(&self, position: Point<Pixels>) -> Option<(String, Bounds<Pixels>)> {
        let layout = self.layout.as_ref()?;
        let origin = layout.text_origin;
        let position = position - origin;
        let offset = layout.offset_for_position(position);
        let line = layout.line_for_offset(offset);
        let row = if line.figure.is_some() {
            // In a figure: on an image with a link over it. Under the mouse, as a tooltip.
            (layout.figure_image_at(offset))
                .filter(|image| image.contains(&position))
                .map(|_| Bounds::new(position, size(px(0.), px(LINK_TIP_BELOW_MOUSE))))
        } else {
            // Over the text, not past the end of its line. Under the row the mouse is on.
            let at = layout.position_for_offset(offset);
            let height = line.line_height;
            let over = (at.y - position.y).abs() < height * line.rows as f32
                && position.x <= layout.position_for_offset(offset + 1).x.max(at.x) + px(2.);
            let rows = line.rows.max(1) as f32;
            let row = ((position.y - line.y) / height)
                .floor()
                .clamp(0., rows - 1.);
            over.then(|| {
                Bounds::new(
                    point(position.x, line.y + height * row),
                    size(px(0.), height),
                )
            })
        }?;
        Some((self.link_at(offset)?, row + origin))
    }

    /// The mouse moved, onto the link `spot` (`link_spot`) or off any: its URL shows after a
    /// moment (`LinkTip`), at once if another's was showing; off a link, the URL goes.
    pub(super) fn hover_link(
        &mut self,
        spot: Option<(String, Bounds<Pixels>)>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some((url, row)) = spot.filter(|_| crate::hover_card::in_front(window)) else {
            return self.hide_link_tip(cx);
        };
        match &mut self.link_tip {
            // Shown, it stays where it is, while the mouse is on its link.
            Some(tip) if tip.url == url && tip.shown => return,
            // About to show: where the mouse is when it does.
            Some(tip) if tip.url == url => {
                tip.row = row;
                return;
            }
            _ => {}
        }
        let at_once = self.link_tip.as_ref().is_some_and(|tip| tip.shown);
        self.hide_link_tip(cx);
        let timer = (!at_once).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LINK_TIP_AFTER).await;
                this.update(cx, |this, cx| this.show_link_tip(cx)).ok();
            })
        });
        // A key goes on to another message, or scrolls, from under the mouse: the URL goes.
        let _keys = cx.observe_keystrokes(|this, event, _, cx| {
            let alone = matches!(
                event.keystroke.key.as_str(),
                "shift" | "control" | "alt" | "platform" | "function"
            );
            if !alone {
                this.hide_link_tip(cx);
            }
        });
        self.link_tip = Some(LinkTip {
            url,
            row,
            shown: false,
            _timer: timer,
            _keys,
        });
        if at_once {
            self.show_link_tip(cx);
        }
    }

    fn show_link_tip(&mut self, cx: &mut Context<Self>) {
        if let Some(tip) = self.link_tip.as_mut().filter(|tip| !tip.shown) {
            tip.shown = true;
            crate::debug_log(format_args!("showed the URL of link {}", tip.url));
            cx.notify();
        }
    }

    /// Hides the link's URL, or forgets it was about to show: `hid the URL of link …`.
    pub(super) fn hide_link_tip(&mut self, cx: &mut Context<Self>) {
        if let Some(tip) = self.link_tip.take()
            && tip.shown
        {
            crate::debug_log(format_args!("hid the URL of link {}", tip.url));
            cx.notify();
        }
    }

    /// The link popup (`LinkPopup`), under the words it links (over them at the window's
    /// bottom), from where they start: the URL's field, then the X. While its field has the
    /// keyboard, Return and Escape are its own, and the text's keys don't reach the text (⌘B,
    /// Tab, a ⌘ key of the number row): the field is inside the text, as gpui sees it.
    pub(super) fn render_link_popup(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let popup = self.link_popup.as_ref()?;
        let layout = self.layout.as_ref()?;
        let rects = layout.selection_rects(popup.range.clone());
        let first = *rects.first()?;
        let all = rects.iter().fold(first, |all, rect| all.union(rect));
        let target = Bounds::from_corners(
            point(first.left(), all.top()),
            point(first.left(), all.bottom()),
        ) + layout.text_origin;
        let shake = (popup.shook)
            .map(|shook| crate::now(cx).saturating_duration_since(shook))
            .filter(|shaking| *shaking < crate::shake::DURATION)
            .map_or(0., |shaking| {
                window.request_animation_frame();
                crate::shake::at(shaking)
            });
        let theme = theme(cx);
        let field = div()
            .w(px(LINK_FIELD_WIDTH))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(7.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.sheet)
            .text_size(theme::ui_px(14.))
            .line_height(theme::ui_px(20.))
            .child(popup.input.clone());
        let remove = div()
            .id("link popup remove")
            .flex_none()
            .p(px(5.))
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|style| style.bg(theme.hover))
            .tooltip(crate::ui::tooltip_text("Remove the link"))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.remove_link(window, cx)))
            .child(crate::ui::icon("icons/x.svg", 14., theme.icon));
        let panel =
            div()
                .key_context("LinkPopup")
                .occlude()
                .ml(px(shake))
                .flex()
                .items_center()
                .gap(px(6.))
                .p(px(6.))
                .bg(theme.surface)
                .rounded(px(9.))
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .font_family(theme::SANS)
                .text_color(theme.text)
                .on_action(
                    cx.listener(|this, _: &Newline, window, cx| this.apply_link_popup(window, cx)),
                )
                .on_action(cx.listener(|this, _: &DismissMenu, window, cx| {
                    this.close_link_popup(window, cx)
                }))
                // What its field doesn't take stops here, not going on to the text around it.
                .on_action(|_: &ToggleLink, _, _| {})
                .on_action(|_: &ToggleBold, _, _| {})
                .on_action(|_: &ToggleItalic, _, _| {})
                .on_action(|_: &ToggleCode, _, _| {})
                .on_action(|_: &ToggleStrikethrough, _, _| {})
                .on_action(|_: &Indent, _, _| {})
                .on_action(|_: &Outdent, _, _| {})
                .on_key_down(|event: &KeyDownEvent, _, cx| {
                    if event.keystroke.modifiers.platform {
                        cx.stop_propagation();
                    }
                })
                // A click on it keeps the keyboard where it is; one elsewhere closes it.
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    this.close_link_popup(window, cx)
                }))
                .child(placed_div(field, "link popup field"))
                .child(placed(remove, "link popup remove".to_string()));
        Some(
            deferred(
                anchored()
                    .attach(target, gpui::Anchor::BottomLeft)
                    .offset(point(px(-6.), px(6.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(panel),
            )
            .priority(crate::ui::layer::MENUS),
        )
    }

    /// The URL of the link the mouse is on, once it shows (`LinkTip`): under its row, right of
    /// the mouse, kept in the window. The mouse goes through it, to the text under it.
    pub(super) fn render_link_tip(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let tip = self.link_tip.as_ref().filter(|tip| tip.shown)?;
        Some(
            deferred(
                anchored()
                    .attach(tip.row, gpui::Anchor::BottomLeft)
                    .offset(LINK_TIP_OFFSET)
                    .snap_to_window_with_margin(px(8.))
                    .child(crate::ui::url_tip(tip.url.clone().into(), cx)),
            )
            .priority(crate::ui::layer::MENUS),
        )
    }
}

/// A link's URL, from what's on the clipboard or selected: a web address, or an e-mail
/// address (`mailto:`).
fn link_url(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.contains(char::is_whitespace) {
        return None;
    }
    // Without its scheme, whatever case that's in. A scheme alone goes nowhere.
    let after = |start: &str| {
        let head = text.get(..start.len())?;
        (head.eq_ignore_ascii_case(start) && text.len() > start.len()).then(|| &text[start.len()..])
    };
    let schemes = ["https://", "http://", "mailto:"];
    if let Some((scheme, rest)) = (schemes.iter()).find_map(|scheme| Some((scheme, after(scheme)?)))
    {
        Some(format!("{scheme}{rest}"))
    } else if after("www.").is_some() {
        Some(format!("https://{text}"))
    } else if address::is_valid(text) {
        Some(format!("mailto:{text}"))
    } else {
        None
    }
}

/// A link's URL, from what's typed in ⌘K's popup: what `link_url` takes, and a web address
/// without `https://` or `www.` (`example.com/plans`). Not words, nor `localhost`.
fn typed_url(text: &str) -> Option<String> {
    let text = text.trim();
    if let Some(url) = link_url(text) {
        return Some(url);
    }
    if text.contains(char::is_whitespace) {
        return None;
    }
    // A colon is the path's to have (`en.wikipedia.org/wiki/Help:Contents`), not the host's: a
    // scheme not taken, or a port.
    let host = text.split(['/', '?', '#']).next().unwrap_or_default();
    let labels: Vec<&str> = host.split('.').collect();
    let tld = labels.last().copied().unwrap_or_default();
    let label = |label: &&str| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_alphanumeric() || c == '-')
    };
    let domain = labels.len() > 1
        && labels.iter().all(label)
        && tld.chars().count() >= 2
        && tld.chars().all(char::is_alphabetic);
    domain.then(|| format!("https://{text}"))
}

/// How long the mouse rests on a link in read-only text before its URL shows.
pub const LINK_TIP_AFTER: Duration = Duration::from_millis(300);

/// On an image, how far under the mouse its URL goes: past the pointer, as a tooltip's text.
const LINK_TIP_BELOW_MOUSE: f32 = 16.;

/// Where the URL is from the row of text: right of the mouse, clear of the pointing hand, and a
/// little under the row (over it, flipped, when there's no room below).
const LINK_TIP_OFFSET: Point<Pixels> = Point {
    x: px(12.),
    y: px(4.),
};

/// Read-only text: the whole URL of the link the mouse is on (one whose menu has Copy URL), in a
/// little popup under its row of text, or over it when there's no room below. It shows once the
/// mouse has rested on the link `LINK_TIP_AFTER`, and at once going on from one link to another
/// (the mouse not leaving them for text first). It goes as the mouse leaves the link, with a key,
/// a click or a scroll, and with its window going behind another.
pub(super) struct LinkTip {
    pub(super) url: String,
    /// The row of text the mouse is on, no wider than the mouse; on an image, the mouse (from
    /// the pointer's tip down to where its picture ends, as a tooltip goes under it).
    pub(super) row: Bounds<Pixels>,
    pub(super) shown: bool,
    /// Showing it, once the mouse has rested on the link.
    _timer: Option<Task<()>>,
    /// Hiding it at a key.
    pub(super) _keys: Subscription,
}

/// Rich text's link being made or changed: a popup under the words it links, with their URL
/// in a field (`open_link_popup`). ⌘K opens it with the keyboard in the field, for the selection
/// or the link the cursor's in; a click on a link opens it with the keyboard staying in the
/// text, following the cursor while it's in a link. Return links the words to what's typed
/// (`typed_url`; nothing typed takes the link off); Escape, a click elsewhere or the cursor
/// leaving the link leaves them as they were; its X takes the link off, leaving the words.
pub(super) struct LinkPopup {
    /// The words it links: the selection ⌘K was pressed on, with any link it's in or over, or
    /// the link the cursor's in.
    pub(super) range: Range<usize>,
    /// The URL they're linked to: none for words that aren't a link yet.
    pub(super) url: Option<String>,
    pub(super) input: Entity<TextField>,
    /// When it shook, refusing what's typed (not a URL).
    shook: Option<Instant>,
    /// It goes when the keyboard leaves its field for anything but the text.
    _blur: Subscription,
}

/// How wide the link popup's field is.
const LINK_FIELD_WIDTH: f32 = 320.;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_url_typed_in_the_link_popup_gets_its_scheme() {
        let url = |text| typed_url(text);
        assert_eq!(
            url("https://a.example/x"),
            Some("https://a.example/x".into())
        );
        assert_eq!(
            url("  example.com/plans?rev=3 "),
            Some("https://example.com/plans?rev=3".into())
        );
        assert_eq!(url("www.example.sk"), Some("https://www.example.sk".into()));
        assert_eq!(
            url("studio.acme-design.com"),
            Some("https://studio.acme-design.com".into())
        );
        assert_eq!(url("me@example.com"), Some("mailto:me@example.com".into()));
        assert_eq!(
            url("mailto:me@example.com"),
            Some("mailto:me@example.com".into())
        );
        assert_eq!(url("kód.sk"), Some("https://kód.sk".into()));
        // A scheme in capitals is one, and a path may have a colon.
        assert_eq!(url("HTTPS://A.example"), Some("https://A.example".into()));
        assert_eq!(
            url("en.wikipedia.org/wiki/Help:Contents"),
            Some("https://en.wikipedia.org/wiki/Help:Contents".into())
        );
        for words in [
            "our site",
            "hello",
            "localhost",
            "a.b1",
            "-a.com",
            "a..com",
            "x:y.com",
            "example.com:8080",
            "https://",
            "MAILTO:",
            "www.",
            "",
        ] {
            assert_eq!(url(words), None, "{words}");
        }
    }
}
