//! The band at the foot of a message's sheet (`references/compose-toolbar.html`, A band at the
//! sheet's foot): the sheet's last part, edge to edge, in the drawers' paper under a hairline.
//! The language first, as a dropdown as the contact editor's is (its two letters, EN or SK; a menu
//! of the two, ⌘L switching), then the formatting in its groups; on the right Discard, a bin in
//! the icons' gray, and Send. Escape closes the message (there's no button for it).
//!
//! While the sheet runs past the bottom of the page it stays there (`Sticky`), a shadow over the
//! text under it, and comes to rest at the sheet's foot as that scrolls into view. Its buttons
//! keep the keyboard where it is. The formatting acts on the text (`TextField::apply`): each
//! button is pressed in while the selection has what it does (`TextField::formats`), the
//! heading's showing its level, and with the cursor in To, Cc, Bcc or Subject they're dimmed. The
//! heading's and the language's open a menu above them; Escape or a click elsewhere closes it.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Anchor, AnyElement, App, Bounds, ClickEvent, ColorSpace, Context, Element, ElementId,
    GlobalElementId, Hsla, InspectorElementId, IntoElement, LayoutId, MouseButton, MouseDownEvent,
    Pixels, ScrollHandle, SharedString, Stateful, Window, anchored, canvas, deferred, div, fill,
    linear_color_stop, linear_gradient, point, prelude::*, px, size, svg,
};

use super::ComposeView;
use crate::debug_log;
use crate::email_view::SHEET_PADDING;
use crate::layout;
use crate::spelling::{self, Language};
use crate::text_field::{Format, Formats};
use crate::theme::{self, Theme, UI_SCALE, ui_px};
use crate::ui::{self, ButtonKind, icon};

/// Between the signature and the band.
const ABOVE: f32 = 30.;
/// Inside it, above and below its buttons, and at its ends.
const PADDING_Y: f32 = 10.;
const PADDING_X: f32 = 12.;
/// Its buttons' height: a key button's.
const BUTTON: f32 = 34. * UI_SCALE;
/// How tall it is, its hairline too: what the text keeps the cursor above while it's stuck at
/// the page's bottom (`TextField::keep_above`).
pub(super) const HEIGHT: f32 = PADDING_Y * 2. + BUTTON + 1.;
/// The shadow over the text under it, while it's stuck.
const SHADOW: f32 = 16.;

/// A menu the band has open, above its button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BandMenu {
    Heading,
    Language,
}

impl BandMenu {
    fn code(self) -> &'static str {
        match self {
            BandMenu::Heading => "heading",
            BandMenu::Language => "language",
        }
    }
}

/// A formatting button: what it does, its icon, and what its tooltip says.
struct FormatButton {
    format: Format,
    icon: &'static str,
    label: &'static str,
    key: &'static str,
    /// What the e2e test finds it by (`band CODE at X,Y`).
    code: &'static str,
}

const fn button(
    format: Format,
    icon: &'static str,
    label: &'static str,
    key: &'static str,
    code: &'static str,
) -> FormatButton {
    FormatButton {
        format,
        icon,
        label,
        key,
        code,
    }
}

/// The formatting, in groups with a hairline between them; the heading's menu is the second.
const STYLES: [FormatButton; 4] = [
    button(Format::Bold, "icons/bold.svg", "Bold", "⌘B", "bold"),
    button(Format::Italic, "icons/italic.svg", "Italic", "⌘I", "italic"),
    button(
        Format::Strike,
        "icons/strikethrough.svg",
        "Struck through",
        "⇧⌘X",
        "strike",
    ),
    button(Format::Mono, "icons/code.svg", "Monospaced", "⌘E", "mono"),
];
const BLOCKS: [FormatButton; 3] = [
    button(
        Format::List { numbered: false },
        "icons/list.svg",
        "Bulleted list",
        "⇧⌘8",
        "bullets",
    ),
    button(
        Format::List { numbered: true },
        "icons/list-ordered.svg",
        "Numbered list",
        "⇧⌘7",
        "numbers",
    ),
    button(
        Format::Quote,
        "icons/text-quote.svg",
        "Quote",
        "⇧⌘9",
        "quote",
    ),
];
const LINKS: [FormatButton; 2] = [
    button(
        Format::Link,
        "icons/link.svg",
        "Link to the URL copied",
        "⌘K",
        "link",
    ),
    button(
        Format::Plain,
        "icons/remove-formatting.svg",
        "Plain text",
        "⌘\\",
        "plain",
    ),
];

/// The heading menu's rows: its level (0 for text), what it says and its key.
const HEADINGS: [(u8, &str, &str); 4] = [
    (1, "Heading 1", "⌥⌘1"),
    (2, "Heading 2", "⌥⌘2"),
    (3, "Heading 3", "⌥⌘3"),
    (0, "Text", "⌥⌘0"),
];

impl ComposeView {
    /// The band, stuck to the page's bottom while the sheet runs past it.
    pub(super) fn render_band(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // The formatting's live with the cursor in the text (or in a reply's quote, shown).
        let in_use = self.text_in_use(window, cx);
        let writing = in_use.is_some();
        let formats = in_use
            .unwrap_or_else(|| self.body.clone())
            .read(cx)
            .formats();
        let send = ui::key_button("send", "Send", "⌘↩", ButtonKind::Primary, theme)
            .ml(px(12.))
            .relative()
            .on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.send(&super::Send, window, cx)),
            )
            .child(position("band send"));
        let band = div()
            .id("compose band")
            .relative()
            .mt(px(ABOVE))
            .mx(px(-SHEET_PADDING))
            .px(px(PADDING_X))
            .py(px(PADDING_Y))
            .flex()
            .items_center()
            .gap(px(6.))
            .bg(theme.drawer_field)
            .border_t_1()
            .border_color(theme.separator)
            // Over the text when it's stuck: the text under it takes no clicks, and the sheet
            // doesn't take the cursor to the text's end.
            .occlude()
            .cursor_default()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(self.render_language(theme, cx))
            .child(hairline(theme).mx(px(6.)))
            .child(self.render_formatting(formats, writing, theme, cx))
            .child(hairline(theme).mx(px(6.)))
            .child(self.render_attach(theme, cx))
            .child(div().flex_1())
            .child(self.render_bin(theme, cx))
            .child(send)
            .child(position("band"));
        Sticky {
            child: band.into_any_element(),
            scroll: self.scroll.clone(),
            sheet: self.sheet_bounds.clone(),
            stuck: self.band_stuck.clone(),
            shadow: theme.sheet_shadow,
        }
        .into_any_element()
    }

    /// The language, as the contact editor's dropdown: its icon, its two letters, a chevron. A
    /// click opens a menu of them.
    fn render_language(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let open = self.band_menu == Some(BandMenu::Language);
        let hover = theme.hover;
        let button = div()
            .id("band language")
            .flex_none()
            .h(px(BUTTON))
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(12.))
            .pr(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(theme.border)
            .bg(if open { theme.hover } else { theme.surface })
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .text_size(ui_px(15.))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(theme.text)
            .when(!open, |this| {
                this.tooltip(ui::tooltip_with_key(
                    "The language: spelling, signature, keyboard",
                    "⌘L",
                ))
            })
            .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                this.click_menu_button(BandMenu::Language, event, cx)
            }))
            .child(icon("icons/languages.svg", 15., theme.icon))
            .child(div().min_w(px(21.)).child(self.language.short()))
            .child(icon("icons/chevron-down.svg", 13., theme.icon))
            .child(position("band language"));
        div()
            .relative()
            .flex_none()
            .child(button)
            .children(open.then(|| self.render_language_menu(theme, cx)))
            .into_any_element()
    }

    fn render_language_menu(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let rows = Language::ALL.into_iter().map(|language| {
            let picked = language == self.language;
            menu_row(format!("band menu {}", language.short()), theme)
                .child(ui::check_mark(picked, theme))
                .child(div().min_w(px(26.)).child(language.short()))
                .child(
                    div()
                        .ml_auto()
                        .pl(px(18.))
                        .text_color(theme.secondary_text)
                        .child(language.label()),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.close_band_menu(cx);
                    if language != this.language {
                        this.pick_language(language, window, cx);
                    }
                }))
        });
        let note = div()
            .max_w(px(250.))
            .px(px(8.))
            .pt(px(4.))
            .pb(px(3.))
            .text_size(ui_px(13.))
            .line_height(ui_px(18.))
            .text_color(theme.secondary_text)
            .child("⌘L switches. The spelling, the signature and the keyboard follow it.");
        self.menu_above(
            theme::menu_panel(cx)
                .w(px(250.))
                .children(rows)
                .child(ui::menu_separator(theme))
                .child(note),
            cx,
        )
    }

    /// The formatting, in its groups; dimmed with the cursor out of the text.
    fn render_formatting(
        &self,
        formats: Formats,
        writing: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let buttons = |group: &'static [FormatButton], cx: &mut Context<Self>| {
            group
                .iter()
                .map(|button| {
                    let format = button.format;
                    let on = writing && formats.has(format);
                    format_button(button.code, on, theme)
                        .child(format_icon(button.code, button.icon, on, theme))
                        .when(writing, |this| {
                            this.tooltip(ui::tooltip_with_key(button.label, button.key))
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.apply_format(format, window, cx)
                                }))
                        })
                        .when(matches!(button.code, "bold" | "quote"), |this| {
                            this.child(position(format!("band {}", button.code)))
                        })
                        .into_any_element()
                })
                .collect::<Vec<_>>()
        };
        div()
            .flex()
            .items_center()
            .gap(px(2.))
            .when(!writing, |this| this.opacity(0.32))
            .children(buttons(&STYLES, cx))
            .child(hairline(theme).mx(px(5.)))
            .child(self.render_heading(formats, writing, theme, cx))
            .child(hairline(theme).mx(px(5.)))
            .children(buttons(&BLOCKS, cx))
            .child(hairline(theme).mx(px(5.)))
            .children(buttons(&LINKS, cx))
            .into_any_element()
    }

    /// The heading's button: its icon says the level the selection's at (H1–H3), and a click
    /// opens a menu of them.
    fn render_heading(
        &self,
        formats: Formats,
        writing: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = writing && self.band_menu == Some(BandMenu::Heading);
        let level = if writing { formats.heading } else { 0 };
        let path = match level {
            1 => "icons/heading-1.svg",
            2 => "icons/heading-2.svg",
            3 => "icons/heading-3.svg",
            _ => "icons/heading.svg",
        };
        let on = level > 0;
        let button = format_button("heading", on, theme)
            .w_auto()
            .pl(px(7.))
            .pr(px(3.))
            .gap(px(1.))
            .when(open && !on, |this| this.bg(theme.hover))
            .child(format_icon("heading", path, on, theme))
            .child(
                div()
                    .opacity(0.7)
                    .child(icon("icons/chevron-down.svg", 12., theme.icon)),
            )
            .when(writing && !open, |this| {
                this.tooltip(ui::tooltip_with_key("Heading", "⌥⌘1–3"))
            })
            .when(writing, |this| {
                this.on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                    this.click_menu_button(BandMenu::Heading, event, cx)
                }))
            })
            .child(position("band heading"));
        div()
            .relative()
            .flex_none()
            .child(button)
            .children(open.then(|| self.render_heading_menu(level, theme, cx)))
            .into_any_element()
    }

    fn render_heading_menu(&self, level: u8, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let rows = HEADINGS.into_iter().map(|(row, label, key)| {
            // Each heading in its own size, as in the text.
            let size = match row {
                1 => 22.,
                2 => 19.,
                3 => 16.5,
                _ => 14.,
            };
            menu_row(format!("band menu h{row}"), theme)
                .child(ui::check_mark(row == level, theme))
                .child(
                    div()
                        .text_size(ui_px(size))
                        .line_height(ui_px(size * 1.35))
                        .when(row > 0, |this| this.font_weight(gpui::FontWeight::BOLD))
                        .child(label),
                )
                .child(
                    div()
                        .ml_auto()
                        .pl(px(18.))
                        .text_size(ui_px(13.))
                        .text_color(theme.secondary_text)
                        .child(key),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.close_band_menu(cx);
                    // Picked, it's that heading: the one it is already stays.
                    if row != level {
                        this.apply_format(Format::Heading(row), window, cx);
                    }
                }))
        });
        self.menu_above(theme::menu_panel(cx).min_w(px(210.)).children(rows), cx)
    }

    /// Discard: a bin in the icons' gray, its key in its tooltip.
    /// The paperclip: macOS's panel, to attach files (`files.rs`), with the cursor anywhere.
    fn render_attach(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        format_button("attach", false, theme)
            .tooltip(ui::tooltip_with_key("Attach files", "⇧⌘A"))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.attach_files(&super::files::AttachFiles, window, cx)
            }))
            .child(format_icon("attach", "icons/paperclip.svg", false, theme))
            .child(position("band attach"))
            .into_any_element()
    }

    fn render_bin(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let (hover, text) = (theme.hover, theme.text);
        div()
            .id("band discard")
            .group("band discard")
            .relative()
            .flex_none()
            .size(px(BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .tooltip(ui::tooltip_with_key("Discard (⌘Z brings it back)", "⇧⌘⌫"))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.discard(&super::DiscardDraft, window, cx)
            }))
            .child(
                svg()
                    .path("icons/trash-2.svg")
                    .size(px(18.))
                    .flex_none()
                    .text_color(theme.icon)
                    .group_hover("band discard", move |style| style.text_color(text)),
            )
            .child(position("band discard"))
            .into_any_element()
    }

    /// A menu above its button, over everything, closed by a click anywhere else.
    fn menu_above(&self, menu: gpui::Div, cx: &mut Context<Self>) -> AnyElement {
        let menu = menu
            // A click in it keeps the keyboard in the text.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                if let Some(menu) = this.band_menu.take() {
                    this.closed_menu = Some((menu, event.position));
                    debug_log(format_args!("band menu closed"));
                    cx.notify();
                }
            }));
        div()
            .absolute()
            .top(px(-6.))
            .left(px(-6.))
            .child(
                deferred(
                    anchored()
                        .anchor(Anchor::BottomLeft)
                        .snap_to_window_with_margin(px(8.))
                        .child(menu),
                )
                .priority(ui::layer::MENUS),
            )
            .into_any_element()
    }

    /// A click on a menu's button opens its menu, or closes it; not when that click's the one
    /// that just closed it from outside.
    fn click_menu_button(&mut self, menu: BandMenu, event: &ClickEvent, cx: &mut Context<Self>) {
        let closed = self.closed_menu.take();
        if let ClickEvent::Mouse(click) = event
            && closed == Some((menu, click.down.position))
        {
            return;
        }
        if self.band_menu == Some(menu) {
            self.close_band_menu(cx);
        } else {
            self.band_menu = Some(menu);
            debug_log(format_args!("band menu: {}", menu.code()));
            cx.notify();
        }
    }

    pub(super) fn close_band_menu(&mut self, cx: &mut Context<Self>) {
        if self.band_menu.take().is_some() {
            debug_log(format_args!("band menu closed"));
            cx.notify();
        }
    }

    /// The text formatted from the band (or a reply's quote, shown), the cursor staying in it.
    fn apply_format(&mut self, format: Format, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.text_in_use(window, cx);
        field
            .unwrap_or_else(|| self.body.clone())
            .update(cx, |field, cx| field.apply(format, window, cx));
    }

    /// A language picked (the band's menu, ⌘L): it stays, and new messages start in it.
    pub(super) fn pick_language(
        &mut self,
        language: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.language_fixed = true;
        spelling::set_default_language(language, cx);
        self.apply_language(language, window, cx);
    }
}

/// A formatting button: square, pressed in (`on`) in the pills' blue tint.
fn format_button(code: &'static str, on: bool, theme: &Theme) -> Stateful<gpui::Div> {
    let hover = theme.hover;
    div()
        .id(SharedString::from(format!("band {code}")))
        .group(SharedString::from(format!("band {code}")))
        .relative()
        .flex_none()
        .size(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .cursor_pointer()
        .when(on, |this| this.bg(theme.pill))
        .when(!on, |this| this.hover(move |style| style.bg(hover)))
}

fn format_icon(
    code: &'static str,
    path: &'static str,
    on: bool,
    theme: &Theme,
) -> impl IntoElement {
    let text = theme.text;
    svg()
        .path(path)
        .size(px(18.))
        .flex_none()
        .text_color(if on { theme.pill_text } else { theme.icon })
        .when(!on, |this| {
            this.group_hover(SharedString::from(format!("band {code}")), move |style| {
                style.text_color(text)
            })
        })
}

/// A hairline between the band's groups.
fn hairline(theme: &Theme) -> gpui::Div {
    div().flex_none().w(px(1.)).h(px(18.)).bg(theme.border)
}

/// A row of one of the band's menus, lit under the mouse.
fn menu_row(id: String, theme: &Theme) -> Stateful<gpui::Div> {
    let lit = theme.selected_row;
    ui::menu_row(id.clone(), false, theme)
        .min_h(ui_px(30.))
        .hover(move |style| style.bg(lit))
        .child(position(id))
}

/// Where something on the band is, for the e2e test (`WHAT at X,Y`): where it's drawn, stuck or
/// not.
fn position(what: impl Into<String>) -> impl IntoElement {
    let what = what.into();
    canvas(
        move |bounds, _, _| layout::log_position(what, bounds.center()),
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// How far up the band is drawn from where it lies at the sheet's foot (`band`) to stay on the
/// page (`page`, the column that scrolls) while the sheet runs past the page's bottom: as far as
/// that takes, but never above the sheet's top (`sheet`), with which it goes on down.
fn lift(band: Bounds<Pixels>, page: Bounds<Pixels>, sheet: Option<Bounds<Pixels>>) -> Pixels {
    if page.size.height <= px(0.) {
        return px(0.);
    }
    let past = band.bottom() - page.bottom();
    let room = sheet.map_or(px(0.), |sheet| band.top() - sheet.top());
    past.min(room).max(px(0.))
}

/// The band, drawn as far up as it takes to stay on the page (`lift`), with a shadow over the
/// text above it while it's up. It's laid out where it lies, so the sheet keeps its room; the
/// column's bounds and the sheet's are this frame's (the column sets its own before what's in it
/// is placed, and the sheet's first child records the sheet's before its last, the band), so it
/// stays put as the page scrolls.
struct Sticky {
    child: AnyElement,
    scroll: ScrollHandle,
    sheet: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Whether it was up, as last logged (`compose band stuck`, `compose band at rest`).
    stuck: Rc<Cell<bool>>,
    shadow: Hsla,
}

impl Element for Sticky {
    type RequestLayoutState = ();
    /// Where it's drawn while it's up, for its shadow.
    type PrepaintState = Option<Bounds<Pixels>>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let lift = lift(bounds, self.scroll.bounds(), self.sheet.get());
        let stuck = lift > px(0.);
        if self.stuck.replace(stuck) != stuck {
            let now = if stuck { "stuck" } else { "at rest" };
            debug_log(format_args!("compose band {now}"));
        }
        window.with_element_offset(point(px(0.), -lift), |window| {
            self.child.prepaint(window, cx);
        });
        stuck.then(|| Bounds {
            origin: bounds.origin - point(px(0.), lift),
            size: bounds.size,
        })
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        up: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(up) = up {
            let shadow = Bounds {
                origin: up.origin - point(px(0.), px(SHADOW)),
                size: size(up.size.width, px(SHADOW)),
            };
            let fade = linear_gradient(
                0.,
                linear_color_stop(self.shadow, 0.),
                linear_color_stop(self.shadow.opacity(0.), 1.),
            )
            .color_space(ColorSpace::Oklab);
            window.paint_quad(fill(shadow, fade));
        }
        self.child.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(top: f32, height: f32) -> Bounds<Pixels> {
        Bounds {
            origin: point(px(100.), px(top)),
            size: size(px(880.), px(height)),
        }
    }

    #[test]
    fn the_band_stays_on_the_page_while_the_sheet_runs_past_it() {
        let page = bounds(56., 900.);
        // The sheet's foot on the page: it lies where it is.
        let sheet = Some(bounds(80., 600.));
        assert_eq!(lift(bounds(620., 60.), page, sheet), px(0.));
        // Running past the page's bottom (956): it's drawn up to it.
        let sheet = Some(bounds(80., 1400.));
        assert_eq!(lift(bounds(1420., 60.), page, sheet), px(524.));
        // The sheet's top past the page's bottom too: it goes down with the sheet.
        let sheet = Some(bounds(930., 400.));
        assert_eq!(lift(bounds(1270., 60.), page, sheet), px(340.));
        // No page laid out yet: where it lies.
        assert_eq!(lift(bounds(1420., 60.), Bounds::default(), sheet), px(0.));
    }
}
