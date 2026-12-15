//! A message in a window of its own (O, ⌘O or ⌘-click, from any list): handy for reading the
//! news alongside the inbox. The same keys work in it (on the current message of its thread);
//! archiving the message, deleting it, or anything else that moves it, closes the window.
//! Escape closes it too. As in the main window, it's marked read once it's been open a while.
//! A reply is written at the bottom of the thread, here; a forward in the main window.

use gpui::{
    App, AppContext, Context, Entity, Focusable, SharedString, Subscription, TitlebarOptions,
    Window, WindowBounds, WindowOptions, div, point, prelude::*, px, size,
};

use crate::LogErr;
use crate::compose::{ComposeKind, save_before_leaving};
use crate::confirm::{self, Asking, Asks};
use crate::debug_log;
use crate::email_view::EmailView;
use crate::hover_card::HoverCard;
use crate::keys::*;
use crate::mail::{self, MailAction, MailEvent};
use crate::root;
use crate::store::EmailId;
use crate::text_field;
use crate::theme::{self, theme, ui_px};
use crate::ui;
use crate::wheel::Wheel;

/// A message's window: as wide as the widest sheet and a little room, with the buttons beside
/// it by their keys only (`layout::Layout`).
pub const SIZE: (f32, f32) = (1000., 820.);

pub fn open(id: EmailId, cx: &mut App) {
    let bounds = gpui::Bounds::centered(None, size(px(SIZE.0), px(SIZE.1)), cx);
    let result = cx.open_window(
        crate::place_window(WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: None,
                appears_transparent: true,
                traffic_light_position: Some(point(px(20.), px(21.))),
            }),
            window_min_size: Some(size(px(520.), px(400.))),
            use_display_p3: true,
            // The toolbar moves the window itself (`ui::TitleBar`): AppKit doesn't drag it from
            // the title bar's strip, or hold clicks there back to tell a double-click (macOS 27).
            app_owns_titlebar_drag: true,
            ..Default::default()
        }),
        |window, cx| {
            theme::scale_window(window);
            window.on_window_should_close(cx, |window, cx| save_before_leaving(Some(window), cx));
            cx.new(|cx| EmailWindow::new(id, window, cx))
        },
    );
    if result.log_err("open a window").is_some() {
        debug_log(format_args!("opened email {id} in a new window"));
    }
}

pub struct EmailWindow {
    id: EmailId,
    view: Option<Entity<EmailView>>,
    subject: SharedString,
    title_bar: ui::TitleBar,
    /// A question over the page (`confirm.rs`: before something that lasts), with the keyboard.
    asking: Option<Asking>,
    /// Someone's card over the page, as the mouse rests on their name (`hover_card.rs`).
    hover_card: Entity<HoverCard>,
    /// The mouse wheel's notches, scrolled smoothly (`wheel.rs`).
    wheel: Wheel,
    _subscriptions: Vec<Subscription>,
}

impl EmailWindow {
    fn new(id: EmailId, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let view = EmailView::open(id, cx);
        let subject = view
            .as_ref()
            .map(|view| view.read(cx).email().subject.clone())
            .unwrap_or_default();
        window.set_window_title(&subject);
        if let Some(view) = &view {
            window.focus(&view.focus_handle(cx), cx);
        }
        let subscriptions = vec![
            // A draft saved doesn't change a thread (it shows no drafts); a reply sent does.
            cx.subscribe_in(&mail::mail(cx), window, |this, _, event, window, cx| {
                if let MailEvent::Changed | MailEvent::Sent { .. } = event
                    && let Some(view) = &this.view
                    && !view.update(cx, |view, cx| view.reload(cx))
                    && save_before_leaving(Some(window), cx)
                {
                    window.remove_window();
                }
            }),
            window.observe_window_appearance(theme::appearance_changed),
        ];
        Self {
            id,
            view,
            subject: subject.into(),
            title_bar: ui::TitleBar::default(),
            asking: None,
            hover_card: cx.new(|cx| HoverCard::new(window, cx)),
            wheel: Wheel::default(),
            _subscriptions: subscriptions,
        }
    }

    /// The message the keys act on: the current one of its thread.
    fn current(&self, cx: &App) -> EmailId {
        self.view
            .as_ref()
            .map_or(self.id, |view| view.read(cx).id())
    }

    /// Does `action` to the current message (once asked, if it asks first, as in the main
    /// window).
    fn act(&mut self, action: MailAction, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.current(cx);
        confirm::act(self, action, id, window, cx);
    }
    /// "Permanently delete this thread", under its thread in the Trash: after asking, it's deleted
    /// for good, and the window closes as it reloads (`MailEvent::Changed`), but for what's
    /// waiting to be sent, which stays in it.
    fn delete_thread(&mut self, _: &DeleteThread, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.current(cx);
        confirm::delete_thread(self, id, window, cx, move |_, _, cx| {
            let result = mail::mail(cx).update(cx, |mail, cx| mail.delete_thread(id, cx));
            result.log_err("delete a thread");
        });
    }

    fn close(&mut self, _: &CloseWindow, window: &mut Window, cx: &mut Context<Self>) {
        if !save_before_leaving(Some(window), cx) {
            return;
        }
        debug_log(format_args!("closed the window of email {}", self.id));
        window.remove_window();
    }

    /// A reply at the bottom of the thread here; anything else in the main window.
    fn write(&mut self, kind: ComposeKind, window: &mut Window, cx: &mut Context<Self>) {
        if let ComposeKind::Reply(_) = kind
            && let Some(view) = &self.view
        {
            if let Err(error) = view.update(cx, |view, cx| view.reply(kind, window, cx)) {
                eprintln!("can't write that reply: {error:#}");
            }
            return;
        }
        cx.defer(move |cx| root::write_in_main_window(kind, cx));
    }
}

impl Asks for EmailWindow {
    fn asking(&mut self) -> &mut Option<Asking> {
        &mut self.asking
    }

    fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = &self.view {
            window.focus(&view.focus_handle(cx), cx);
        }
    }

    /// Done, a message moved out of sight closes its window.
    fn act_on(
        &mut self,
        action: MailAction,
        id: EmailId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = mail::mail(cx).update(cx, |mail, cx| mail.perform(action, id, cx));
        // Held out of the thread here, the thread stays.
        if let Some(Some(done)) = result.log_err(format_args!("change message {id}"))
            && done.moved()
            && !done.held_out
        {
            self.close(&CloseWindow, window, cx);
        }
    }
}

impl Render for EmailWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let content = match &self.view {
            Some(view) => view.clone().into_any_element(),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.secondary_text)
                .child("This message is gone.")
                .into_any_element(),
        };
        let can_undo = mail::mail(cx).read(cx).can_undo();
        let id = self.current(cx);
        self.wheel
            .on(div())
            .key_context("Mail EmailWindow")
            .on_action(cx.listener(Self::close))
            .on_action(
                cx.listener(|this, _: &text_field::DismissMenu, window, cx| {
                    this.close(&CloseWindow, window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &GoBack, window, cx| this.close(&CloseWindow, window, cx)),
            )
            .map(|this| on_mail_actions(this, cx, Self::act))
            .on_action(cx.listener(Self::delete_thread))
            .on_action(cx.listener(move |_, _: &CopySenderAddress, _, cx| {
                mail::copy_sender_address(id, cx);
            }))
            .on_action(cx.listener(move |this, _: &Reply, window, cx| {
                this.write(ComposeKind::Reply(id), window, cx)
            }))
            .on_action(cx.listener(move |this, _: &Forward, window, cx| {
                this.write(ComposeKind::Forward(id), window, cx)
            }))
            // As in the main window: not with a question open (Edit → Undo greyed out under it).
            .when(can_undo && self.asking.is_none(), |this| {
                this.on_action(cx.listener(|_, _: &text_field::Undo, _, cx| {
                    let result = mail::mail(cx).update(cx, |mail, cx| mail.undo(cx));
                    result.log_err("undo");
                }))
            })
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::frame(&theme))
            .font_family(theme::SANS)
            .text_color(theme.text)
            .child(
                div()
                    .id("toolbar")
                    .flex_none()
                    .h(px(ui::TOOLBAR_HEIGHT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(ui::TRAFFIC_LIGHTS_WIDTH))
                    .text_size(ui_px(ui::TOOLBAR_TEXT))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.toolbar_text)
                    .map(|toolbar| self.title_bar.on(toolbar))
                    .child(div().truncate().child(self.subject.clone())),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .mx(px(ui::PAGE_INSET))
                    .rounded_t(px(ui::PAGE_RADIUS))
                    .overflow_hidden()
                    .bg(theme.background)
                    .child(content)
                    .children(self.asking.as_ref().map(Asking::render))
                    .child(self.hover_card.clone()),
            )
    }
}
