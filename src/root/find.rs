//! Finding words in the thread open (⌘F; `email_view/finding.rs` finds and marks them): a field
//! in the toolbar in the tabs' place, as Search's is, saying which match is gone to of how many,
//! with ˄ and ˅ for the one before and the next, and × to close it. Return, ↓ and ⌘G go to the
//! next, ⇧Return, ↑ and ⇧⌘G to the one before; Escape closes it (the marks go, the message gone to
//! stays the current one). ⌘F with it open selects its words, to type over; ⌘G with it closed
//! opens it again, with the words looked for last. On any other page ⌘F searches, as `/` does.

use gpui::{
    AnyElement, ClickEvent, Context, Entity, Focusable, MouseButton, Transformation, Window,
    canvas, div, prelude::*, px, radians, svg, transparent_black,
};

use super::{Page, Root};
use crate::confirm::Asks;
use crate::debug_log;
use crate::email_view::EmailView;
use crate::keys::{Find, FindHere, FindNext, FindPrevious};
use crate::layout;
use crate::mail_list::COLUMN_WIDTH;
use crate::text_field::{self, TextField, TextFieldEvent};
use crate::theme::{Theme, ui_px};
use crate::ui::{self, icon};

impl Root {
    /// The toolbar's field for finding in a thread, and what it does as it's typed in.
    pub(super) fn new_find(window: &mut Window, cx: &mut Context<Self>) -> Entity<TextField> {
        let find = cx.new(|cx| TextField::new("Find in this thread", window, cx).on_toolbar());
        cx.subscribe_in(&find, window, |this, find, event, window, cx| match event {
            TextFieldEvent::Changed => {
                if let Some(view) = this.finding_view() {
                    let query = find.read(cx).text().to_string();
                    view.update(cx, |view, cx| view.find(&query, cx));
                    cx.notify();
                }
            }
            TextFieldEvent::ExitDown => this.find_step(true, window, cx),
            TextFieldEvent::ExitUp => this.find_step(false, window, cx),
            TextFieldEvent::SpellingResolved { .. }
            | TextFieldEvent::OpenLink(_)
            | TextFieldEvent::OpenPicture(_)
            | TextFieldEvent::PictureFailed(_)
            | TextFieldEvent::ImageChosen { .. } => {}
        })
        .detach();
        find
    }

    /// The thread the find is open on: the page's, while its field is in the toolbar.
    pub(super) fn finding_view(&self) -> Option<Entity<EmailView>> {
        match &self.page {
            Page::Email(view) if self.finding == Some(view.entity_id()) => Some(view.clone()),
            _ => None,
        }
    }

    /// ⌘F: on a thread, its find, opened with the words looked for last (found again at once)
    /// and selected, to type over; open, its words selected. Elsewhere, the search.
    pub(super) fn find_here(&mut self, _: &FindHere, window: &mut Window, cx: &mut Context<Self>) {
        let Page::Email(view) = &self.page else {
            return self.find(&Find, window, cx);
        };
        let view = view.clone();
        let open = self.finding_view().is_some();
        self.open_menu = None;
        self.finding = Some(view.entity_id());
        window.focus(&self.find.focus_handle(cx), cx);
        self.find
            .update(cx, |find, cx| find.select_all_text(window, cx));
        if open {
            debug_log(format_args!("selected the words to find"));
        } else {
            debug_log(format_args!("showed find in the thread"));
            let query = self.find.read(cx).text().to_string();
            view.update(cx, |view, cx| view.find(&query, cx));
        }
        cx.notify();
    }

    pub(super) fn find_next(&mut self, _: &FindNext, window: &mut Window, cx: &mut Context<Self>) {
        self.find_step(true, window, cx);
    }

    pub(super) fn find_previous(
        &mut self,
        _: &FindPrevious,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.find_step(false, window, cx);
    }

    /// The next match (`forward`) or the one before. With the field closed on a thread and words
    /// looked for before, it opens again, at the first match on the page or after it.
    fn find_step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = self.finding_view() {
            view.update(cx, |view, cx| view.find_step(forward, cx));
            cx.notify();
        } else if matches!(self.page, Page::Email(_))
            && !self.find.read(cx).text().trim().is_empty()
        {
            self.find_here(&FindHere, window, cx);
        }
    }

    /// Escape or ×: the field closes and the marks go; the keyboard goes back to the thread, on
    /// the message gone to.
    pub(super) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.finding_view() else {
            return;
        };
        self.finding = None;
        view.update(cx, |view, cx| view.end_find(cx));
        self.focus_page(window, cx);
        cx.notify();
    }

    /// The find's field, in the tabs' place: what's looked for, which match is gone to of how
    /// many (or that there's none), ˄, ˅ and ×.
    pub(super) fn render_find(
        &self,
        view: &Entity<EmailView>,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let focused = self.find.focus_handle(cx).is_focused(window);
        let typed = !self.find.read(cx).text().trim().is_empty();
        let status = view.read(cx).find_status().filter(|_| typed);
        let count = status.map(|status| match status.current {
            Some(current) => {
                let wrapped = match status.wrapped {
                    Some(true) => "from the top  ",
                    Some(false) => "from the end  ",
                    None => "",
                };
                let what = format!("{wrapped}{} of {}", current + 1, status.total);
                (what, theme.toolbar_text.opacity(0.7))
            }
            None => ("No matches".to_string(), theme.danger),
        });
        let some = status.is_some_and(|status| status.total > 0);
        let id = view.entity_id();
        div()
            .id("find")
            .key_context("FindInThread")
            .flex_1()
            .max_w(px(COLUMN_WIDTH - 160.))
            .h(px(38.))
            .flex()
            .items_center()
            .gap(px(10.))
            .pl(px(12.))
            .pr(px(6.))
            .rounded(px(10.))
            .bg(theme.toolbar_field)
            .border_1()
            .border_color(if focused {
                theme.toolbar_text.opacity(0.5)
            } else {
                transparent_black()
            })
            .cursor_text()
            // Beside the words (or on a button): the keyboard to the field.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.find.focus_handle(cx), cx);
                    cx.stop_propagation();
                }),
            )
            .on_action(cx.listener(|this, _: &text_field::Newline, window, cx| {
                this.find_step(true, window, cx)
            }))
            .child(icon("icons/search.svg", 17., theme.toolbar_text))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(ui_px(ui::TOOLBAR_TEXT))
                    .line_height(ui_px(21.))
                    .text_color(theme.toolbar_text)
                    .child(self.find.clone()),
            )
            .children(count.map(|(what, color)| {
                div()
                    .flex_none()
                    .text_size(ui_px(14.))
                    .text_color(color)
                    .child(what)
            }))
            .child(
                div()
                    .flex_none()
                    .w(px(1.))
                    .h(px(20.))
                    .bg(theme.toolbar_text.opacity(0.2)),
            )
            .child(
                find_button("find previous", "icons/chevron-down.svg", true, some, theme).on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.find_step(false, window, cx)
                    }),
                ),
            )
            .child(
                find_button("find next", "icons/chevron-down.svg", false, some, theme).on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.find_step(true, window, cx)
                    }),
                ),
            )
            .child(
                find_button("close find", "icons/x.svg", false, true, theme).on_click(cx.listener(
                    move |this, _: &ClickEvent, window, cx| {
                        if this.finding == Some(id) {
                            this.close_find(window, cx)
                        }
                    },
                )),
            )
            .into_any_element()
    }
}

/// One of the find's buttons, round, its icon (`up`: turned over) grayed while it does nothing;
/// logged where it is for the tests (`find next button`).
fn find_button(
    what: &'static str,
    path: &'static str,
    up: bool,
    active: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let color = match active {
        true => theme.toolbar_text,
        false => theme.toolbar_text.opacity(0.35),
    };
    let turn = if up { std::f32::consts::PI } else { 0. };
    ui::nav_button(what)
        .flex_none()
        .size(px(28.))
        .justify_center()
        .rounded_full()
        .when(active, |this| {
            this.hover(|style| style.bg(theme.toolbar_hover))
        })
        .relative()
        .child(
            svg()
                .path(path)
                .size(px(if up || path.ends_with("down.svg") {
                    17.
                } else {
                    14.
                }))
                .flex_none()
                .text_color(color)
                .with_transformation(Transformation::rotate(radians(turn))),
        )
        .child(
            canvas(
                move |bounds, _, _| layout::log_position(format!("{what} button"), bounds.center()),
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
}
