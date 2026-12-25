//! The main window's toolbar: the way back, the tabs (or the search's field, or the find's:
//! `find.rs`), and the buttons on its right, with the menus under them (`more_menu.rs`,
//! `help.rs`).

use std::cell::Cell;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Focusable, MouseButton, MouseDownEvent, Pixels,
    SharedString, Window, canvas, div, prelude::*, px, transparent_black,
};

use super::flights::Gulp;
use super::{Anchor, Anchors, Back, Page, Root, ToolbarMenu, more_menu};
use crate::confirm::Asks;
use crate::debug_log;
use crate::email_view::{Rising, tabs_gone};
use crate::help;
use crate::keys::*;
use crate::layout;
use crate::mail_list::{COLUMN_WIDTH, ListMode};
use crate::navigation::Tab;
use crate::store::Mailbox;
use crate::tab_pill::{self, Slide};
use crate::text_field;
use crate::theme::{self, Theme, ThemeMode, theme, ui_px};
use crate::ui::{self, icon};

thread_local! {
    /// The tab open as last logged.
    static LOGGED_TAB: Cell<Option<Option<Tab>>> = const { Cell::new(None) };
}

/// `open tab: CODE`, as another tab's open (its pill drawn there).
fn log_open_tab(tab: Option<Tab>) {
    if LOGGED_TAB.replace(Some(tab)) != Some(tab) {
        debug_log(format_args!("open tab: {}", tab.map_or("none", Tab::code)));
    }
}

/// How long the tabs take to come back in place of the thread's subject, and to go again.
const TABS_BACK: Duration = Duration::from_millis(120);

/// The tabs back in the toolbar in place of the thread's subject (or going again): since when, and
/// from how far.
#[derive(Default)]
pub(super) struct TabsBack {
    back: bool,
    from: f32,
    since: Option<Instant>,
}

impl TabsBack {
    /// How far back they are at `now`, from 0 to 1.
    fn at(&self, now: Instant) -> f32 {
        let to = if self.back { 1. } else { 0. };
        let Some(since) = self.since else {
            return to;
        };
        let part = now.saturating_duration_since(since).as_secs_f32() / TABS_BACK.as_secs_f32();
        self.from + (to - self.from) * part.min(1.)
    }

    /// `back` from `now` on, or not, from as far as they are; at once with no `fading`. Returns
    /// how far back they are, and whether they're still on their way.
    fn go(&mut self, back: bool, fading: bool, now: Instant) -> (f32, bool) {
        if self.back != back {
            self.from = self.at(now);
            self.back = back;
            self.since = fading.then_some(now);
        }
        if (self.since).is_some_and(|since| now.saturating_duration_since(since) >= TABS_BACK) {
            self.since = None;
        }
        (self.at(now), self.since.is_some())
    }
}

impl Root {
    /// Draws an anchor's place as it's laid out, for the next frame's flight.
    pub(super) fn record_anchor(&self, anchor: Anchor) -> impl IntoElement + use<> {
        let anchors = self.anchors.clone();
        canvas(
            move |bounds, _, _| {
                anchors.borrow_mut().insert(anchor, bounds);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    pub(super) fn toggle_help(
        &mut self,
        _: &ToggleHelp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_menu(ToolbarMenu::Help, window, cx);
    }

    /// Opens a toolbar menu, or closes it if it's open. The ⋮ menu takes the keyboard while it's
    /// open; closed, what had it before has it again (`leave_menu`).
    pub(super) fn toggle_menu(
        &mut self,
        menu: ToolbarMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu = (self.open_menu != Some(menu)).then_some(menu);
        self.more_selection = None;
        if self.open_menu == Some(ToolbarMenu::More) {
            debug_log(format_args!("opened the more menu"));
            self.menu_from = window.focused(cx);
            window.focus(&self.more_menu_focus, cx);
        } else {
            self.leave_menu(window, cx);
        }
        cx.notify();
    }

    /// The ⋮ menu closed: the keyboard back to what had it before (a search's results, say, not
    /// its field), or the page. Anything else with it keeps it: the shortcuts don't take it.
    pub(super) fn leave_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match window.focused(cx) {
            Some(focused) if focused != self.more_menu_focus => {}
            _ => match self.menu_from.take() {
                Some(before) => window.focus(&before, cx),
                None => self.focus_page(window, cx),
            },
        }
    }

    /// 0: the ⋮ menu, its first row picked, for the keys to go on from.
    pub(super) fn toggle_more_menu(
        &mut self,
        _: &ToggleMoreMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_menu(ToolbarMenu::More, window, cx);
        if self.open_menu == Some(ToolbarMenu::More) {
            self.select_more(0, cx);
        }
    }

    /// A click outside an open menu closes it. The mouse goes down before the click, so
    /// remember where: if it was on the menu's own button, that click shouldn't reopen it.
    pub(super) fn close_menu_from_outside(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(menu) = self.open_menu.take() {
            self.closed_menu = Some((menu, event.position));
            // What's clicked takes the keyboard after, if it does.
            self.leave_menu(window, cx);
            cx.notify();
        }
    }

    fn click_menu_button(
        &mut self,
        menu: ToolbarMenu,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let closed = self.closed_menu.take();
        if let ClickEvent::Mouse(click) = event
            && let Some((closed, position)) = closed
            && closed.button() == menu.button()
            && position == click.down.position
        {
            return;
        }
        self.toggle_menu(menu, window, cx);
    }

    pub(super) fn set_theme_mode(
        &mut self,
        mode: ThemeMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu = None;
        theme::set_mode(mode, window, cx);
        log::info!("appearance: {}", mode.code());
        cx.notify();
    }

    pub(super) fn render_toolbar(
        &mut self,
        gulp: Option<Gulp>,
        drawn: &Anchors,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = theme(cx).clone();
        let contact_page = matches!(self.list.read(cx).mode(), ListMode::Contact(_));
        let back_label: Option<SharedString> = match (&self.page, self.searching) {
            // Escape keeps what's written in Drafts, and shows them.
            (Page::Compose { view, .. }, _) if view.read(cx).keeps_draft() => {
                Some(Mailbox::Drafts.name().into())
            }
            (Page::List, _) if contact_page => Some(
                self.back
                    .last()
                    .map_or("Contacts".into(), |back| back.label()),
            ),
            (Page::List | Page::Contacts, _) => None,
            (
                Page::Settings {
                    over_index: true, ..
                },
                false,
            ) => Some("Contacts".into()),
            // Back to the page it's over: theirs says who they are.
            (Page::EditContact { back, .. }, _) => Some(match back.as_ref() {
                Page::List if contact_page => (self.list.read(cx).contact())
                    .map_or("Contacts".into(), |contact| {
                        contact.shown_name().to_string().into()
                    }),
                page => Back {
                    page: page.clone(),
                    ..self.back_here(cx)
                }
                .label(),
            }),
            // A message opened from a contact's page: back to them.
            (_, false) if self.in_contacts && contact_page => self
                .list
                .read(cx)
                .contact()
                .map(|contact| contact.shown_name().to_string().into()),
            (_, true) => Some("Search".into()),
            (_, false) => Some(self.tab.name().into()),
        };
        let leading = back_label.map(|label| {
            ui::back_button(label, &theme).on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.go_back(&GoBack, window, cx)),
            )
        });
        let center = if let Some(view) = self.finding_view() {
            self.slide = None;
            self.pill_at = None;
            self.pill_tab = None;
            self.render_find(&view, &theme, window, cx)
        } else if self.searching {
            self.slide = None;
            self.pill_at = None;
            self.pill_tab = None;
            self.render_search(&theme, window, cx)
        } else {
            self.render_tabs(gulp, drawn, &theme, window, cx)
        };
        // The thread's subject takes their place, but under the mouse, while the search is typed
        // in, and for what flies to a tab.
        let to_tab = (self.flight.as_ref())
            .is_some_and(|flight| matches!(self.anchor_for(flight.to), Anchor::Tab(_)));
        let typing = self.searching && self.search.focus_handle(cx).is_focused(window);
        let back = self.on_toolbar || typing || to_tab;
        let (back, fading) = (self.tabs_back).go(back, !cx.reduce_motion(), crate::now(cx));
        if fading {
            window.request_animation_frame();
        }
        let gone = tabs_gone(self.subject_risen(cx)) * (1. - back);

        let more_menu =
            (self.open_menu == Some(ToolbarMenu::More)).then(|| self.render_more_menu(&theme, cx));
        let help_menu = (self.open_menu == Some(ToolbarMenu::Help)).then(|| {
            let max_height = window.viewport_size().height - px(ui::TOOLBAR_HEIGHT + 12.);
            ui::dropdown(
                div()
                    .occlude()
                    .child(help::panel(max_height, cx))
                    .on_mouse_down_out(cx.listener(Self::close_menu_from_outside)),
            )
        });
        // The ⋮ button swallows what flies where nothing else shows.
        let more_scale = gulp
            .filter(|(anchor, ..)| *anchor == Anchor::More)
            .map(|(_, scale, _)| scale);
        let more_button = ui::toolbar_button("more", &theme)
            .w(px(34. * more_scale.unwrap_or(1.)))
            .h(px(32. * more_scale.unwrap_or(1.)))
            .justify_center()
            .when(self.open_menu == Some(ToolbarMenu::More), |this| {
                this.bg(theme.toolbar_hover)
            })
            .child(icon(
                "icons/ellipsis-vertical.svg",
                ui::TOOLBAR_ICON * more_scale.unwrap_or(1.),
                theme.toolbar_text,
            ))
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                this.click_menu_button(ToolbarMenu::More, event, window, cx)
            }));
        // While its menu is open, it has the keyboard: the keys move through the menu.
        let more_open = self.open_menu == Some(ToolbarMenu::More);
        let more = div()
            .when(more_open, |this| {
                more_menu::on_keys(
                    this.key_context("MoreMenu")
                        .track_focus(&self.more_menu_focus),
                    cx,
                )
            })
            .relative()
            .w(px(34.))
            .h(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .child(self.record_anchor(Anchor::More))
            .child(more_button)
            .children(more_menu)
            .children(help_menu);

        div()
            .id("toolbar")
            .relative()
            .flex_none()
            .h(px(ui::TOOLBAR_HEIGHT))
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .px(px(ui::TRAFFIC_LIGHTS_WIDTH + 110.))
            .font_family(theme::SANS)
            .text_size(ui_px(14.))
            .text_color(theme.toolbar_text)
            .map(|toolbar| self.title_bar.on(toolbar))
            .on_hover(cx.listener(|this, on: &bool, _, cx| {
                this.on_toolbar = *on;
                cx.notify();
            }))
            .children(leading.map(|button| {
                div()
                    .absolute()
                    .left(px(ui::TRAFFIC_LIGHTS_WIDTH))
                    .top_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .relative()
                            .child(self.record_anchor(Anchor::Back))
                            .child(button),
                    )
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(1. - gone)
                    .child(center),
            )
            .child(
                div()
                    .absolute()
                    .right(px(12.))
                    .top_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        ui::toolbar_icon_button("search-button", "icons/search.svg", &theme)
                            .when(self.searching, |this| this.bg(theme.toolbar_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                if this.searching {
                                    this.close_search(window, cx)
                                } else {
                                    this.find(&Find, window, cx)
                                }
                            })),
                    )
                    .child(
                        ui::toolbar_icon_button("compose", "icons/square-pen.svg", &theme)
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.new_message(&NewMessage, window, cx)
                            })),
                    )
                    .child(more),
            )
    }

    /// How far up into the toolbar the open thread's subject is; 0 on any other page.
    fn subject_risen(&self, cx: &App) -> f32 {
        match &self.page {
            Page::Email(view) => view.read(cx).subject_risen(),
            _ => 0.,
        }
    }

    /// The open thread's subject, on its way up into the toolbar or there (`email_view/
    /// subject.rs`), with the back button and the icons beside it (`drawn`: where they were).
    pub(super) fn render_subject(
        &self,
        drawn: &Anchors,
        window: &Window,
        cx: &App,
    ) -> Option<Rising> {
        let Page::Email(view) = &self.page else {
            return None;
        };
        let width = window.viewport_size().width;
        let left = drawn.get(&Anchor::Back).map_or(px(0.), |back| back.right());
        // As much on both sides: it's in the window's middle.
        let sides = left
            .max(px(ui::TRAFFIC_LIGHTS_WIDTH + 110.))
            .min(width / 2.);
        let risen = self.subject_risen(cx);
        let back = self.tabs_back.at(crate::now(cx));
        Some(Rising {
            view: view.clone(),
            sides,
            shown: 1. - tabs_gone(risen) * back,
            toolbar_risen: Some(risen),
            clicks: false,
        })
    }

    /// The tabs, the open one in a pill (the Inbox tab's open with any of its drawers), with no
    /// counts: the drawers have them. After another tab is picked, the pill slides over to it
    /// (`tab_pill`), drawn under the row from where the tabs were in the last frame (`drawn`);
    /// otherwise the open tab draws its own.
    fn render_tabs(
        &mut self,
        gulp: Option<Gulp>,
        drawn: &Anchors,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Settings is under no tab: none has the pill.
        let open = (!matches!(self.page, Page::Settings { .. })).then(|| self.open_tab(cx));
        let now = crate::now(cx);
        log_open_tab(open);
        if open.is_none() {
            self.slide = None;
        }
        // Another tab open since the pill was drawn: it slides over from where it was.
        if self.pill_tab != open {
            if self.pill_tab.is_some()
                && open.is_some()
                && !cx.reduce_motion()
                && let Some(from) = self.pill_at
            {
                self.slide = Some(Slide::new(from, now));
            }
            self.pill_tab = open;
        }
        // Where a tab was, in the row.
        let row = drawn.get(&Anchor::Tabs).copied();
        let in_row = |tab: Tab| {
            drawn
                .get(&Anchor::Tab(tab))
                .zip(row)
                .map(|(tab, row)| Bounds::new(tab.origin - row.origin, tab.size))
        };
        let target = open.and_then(in_row);
        let sliding = match &self.slide {
            Some(slide) if slide.is_over(now) => {
                self.slide = None;
                None
            }
            Some(slide) => {
                window.request_animation_frame();
                // A tab just added at the end isn't laid out yet: the slide waits a frame.
                Some(target.map_or(slide.from, |target| slide.at(target, now)))
            }
            None => None,
        };
        if sliding.is_some() || target.is_some() {
            self.pill_at = sliding.or(target);
        }
        // How dark a tab's text is: as much as the pill is under it.
        let cover = |tab: Tab| match sliding {
            Some(pill) => in_row(tab).map_or(0., |bounds| tab_pill::coverage(pill, bounds)),
            None if Some(tab) == open => 1.,
            None => 0.,
        };
        let render_tab = |tab: Tab, cx: &mut Context<Self>| {
            let scale = gulp
                .filter(|(anchor, ..)| *anchor == Anchor::Tab(tab))
                .map(|(_, scale, bounds)| (scale, bounds));
            let own_pill = sliding.is_none() && Some(tab) == open;
            self.render_tab(tab, scale, cover(tab), own_pill, theme, cx)
        };
        div()
            .relative()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(self.record_anchor(Anchor::Tabs))
            .children(sliding.map(|pill| {
                div()
                    .absolute()
                    .left(pill.origin.x)
                    .top(pill.origin.y)
                    .w(pill.size.width)
                    .h(pill.size.height)
                    .rounded_full()
                    .bg(theme.tab_pill)
                    .shadow(theme::pill_shadow(theme))
            }))
            .children(Tab::ALL.map(|tab| render_tab(tab, cx)))
            .into_any_element()
    }

    /// One tab: its name. Its text is dark as far as the pill is under it
    /// (`cover`); the open tab draws the pill itself (`own_pill`) unless it's sliding. While it
    /// swallows a flight it's drawn bigger (`scale`), in a box the size it was, so the tabs beside
    /// it don't move.
    fn render_tab(
        &self,
        tab: Tab,
        scale: Option<(f32, Bounds<Pixels>)>,
        cover: f32,
        own_pill: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Off the pill, on the page; on it, the pill's colors.
        let on_pill = |off: gpui::Hsla, on: gpui::Hsla| off.blend(on.opacity(cover));
        let text = on_pill(theme.toolbar_text, theme.tab_pill_text);
        let s = scale.map_or(1., |(scale, _)| scale);
        let pill = ui::nav_button(format!("tab-{}", tab.code()))
            .flex_none()
            .h(ui_px(32. * s))
            .px(px(13. * s))
            .rounded_full()
            .when(own_pill, |this| {
                this.bg(theme.tab_pill).shadow(theme::pill_shadow(theme))
            })
            .text_color(text)
            .text_size(ui_px(ui::TOOLBAR_TEXT * s))
            .font_weight(gpui::FontWeight::MEDIUM)
            .child(tab.name())
            .on_click(
                cx.listener(move |this, _: &ClickEvent, window, cx| this.show_tab(tab, window, cx)),
            );
        div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .when_some(scale, |this, (_, bounds)| {
                this.w(bounds.size.width).h(bounds.size.height)
            })
            .child(self.record_anchor(Anchor::Tab(tab)))
            // Where it is, for the e2e test.
            .child(layout::logged(format!("tab {}", tab.code())))
            .child(pill)
            .into_any_element()
    }

    fn render_search(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let focused = self.search.focus_handle(cx).is_focused(window);
        let has_query = !self.search.read(cx).text().is_empty();
        div()
            .id("search")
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
            // Before the field (or the ×) takes the click, and the keyboard.
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| this.deselect_results(cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    window.focus(&this.search.focus_handle(cx), cx);
                    this.search
                        .update(cx, |search, cx| search.move_cursor_to(true, window, cx));
                    cx.stop_propagation();
                }),
            )
            .on_action(cx.listener(|this, _: &text_field::Newline, window, cx| {
                this.focus_results(window, cx)
            }))
            .child(icon("icons/search.svg", 17., theme.toolbar_text))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(ui_px(ui::TOOLBAR_TEXT))
                    .line_height(ui_px(21.))
                    .text_color(theme.toolbar_text)
                    .child(self.search.clone()),
            )
            .children(has_query.then(|| {
                // In the right corner: × empties the search, and the keyboard stays in it.
                ui::nav_button("clear-search")
                    .flex_none()
                    .size(px(24.))
                    .justify_center()
                    .rounded_full()
                    .hover(|style| style.bg(theme.toolbar_hover))
                    .relative()
                    .child(icon("icons/x.svg", 14., theme.toolbar_text))
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.clear_search(window, cx)
                        }),
                    )
                    // Where it is, for the e2e test to click.
                    .child(layout::logged("clear search button"))
            }))
            .into_any_element()
    }
}
