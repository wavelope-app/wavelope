//! A message in a window of its own (O, ⌘O or ⌘-click, from any list): handy for reading the
//! news alongside the inbox. The same keys work in it (on the current message of its thread);
//! archiving the message, deleting it, or anything else that moves it, closes the window.
//! Escape closes it too. As in the main window, it's marked read once it's been open a while.

use gpui::{
    App, AppContext, ClipboardItem, Context, Entity, Focusable, MouseButton, MouseDownEvent,
    SharedString, Subscription, TitlebarOptions, Window, WindowBounds, WindowOptions, div, point,
    prelude::*, px, size,
};

use crate::compose::{self, ComposeKind};
use crate::debug_log;
use crate::email_view::EmailView;
use crate::keys::*;
use crate::mail::{self, MailAction, MailEvent};
use crate::store::Store;
use crate::text_field;
use crate::theme::{self, theme};
use crate::ui;

pub fn open(id: i64, cx: &mut App) {
    let bounds = gpui::Bounds::centered(None, size(px(860.), px(780.)), cx);
    let result = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: None,
                appears_transparent: true,
                traffic_light_position: Some(point(px(20.), px(21.))),
            }),
            window_min_size: Some(size(px(520.), px(400.))),
            use_display_p3: true,
            ..Default::default()
        },
        |window, cx| cx.new(|cx| EmailWindow::new(id, window, cx)),
    );
    match result {
        Ok(_) => debug_log(format_args!("opened email {id} in a new window")),
        Err(error) => eprintln!("failed to open a window: {error:#}"),
    }
}

pub struct EmailWindow {
    id: i64,
    view: Option<Entity<EmailView>>,
    subject: SharedString,
    should_move: bool,
    _subscriptions: Vec<Subscription>,
}

impl EmailWindow {
    fn new(id: i64, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let view = EmailView::open(id, true, cx);
        let subject = view
            .as_ref()
            .map(|view| view.read(cx).email().subject.clone())
            .unwrap_or_default();
        window.set_window_title(&subject);
        if let Some(view) = &view {
            window.focus(&view.focus_handle(cx), cx);
        }
        let subscriptions = vec![
            cx.subscribe_in(&mail::mail(cx), window, |this, _, event, window, cx| {
                if let MailEvent::Changed = event
                    && let Some(view) = &this.view
                    && !view.update(cx, |view, cx| view.reload(cx))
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
            should_move: false,
            _subscriptions: subscriptions,
        }
    }

    /// The message the keys act on: the current one of its thread.
    fn current(&self, cx: &App) -> i64 {
        self.view
            .as_ref()
            .map_or(self.id, |view| view.read(cx).id())
    }

    fn act(&mut self, action: MailAction, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.current(cx);
        match mail::mail(cx).update(cx, |mail, cx| mail.perform(action, id, cx)) {
            Ok(Some(done)) if done.moved => self.close(&CloseWindow, window, cx),
            Ok(_) => {}
            Err(error) => eprintln!("failed to change message {id}: {error:#}"),
        }
    }

    fn close(&mut self, _: &CloseWindow, window: &mut Window, _: &mut Context<Self>) {
        debug_log(format_args!("closed the window of email {}", self.id));
        window.remove_window();
    }

    fn compose(&mut self, kind: ComposeKind, cx: &mut Context<Self>) {
        cx.defer(move |cx| compose::open(kind, cx));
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
        div()
            .key_context("Mail EmailWindow")
            .on_action(cx.listener(Self::close))
            .on_action(cx.listener(|this, _: &text_field::DismissMenu, window, cx| {
                this.close(&CloseWindow, window, cx)
            }))
            .on_action(cx.listener(|this, _: &GoBack, window, cx| {
                this.close(&CloseWindow, window, cx)
            }))
            .on_action(cx.listener(|this, _: &Archive, window, cx| {
                this.act(MailAction::Archive, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ToggleRead, window, cx| {
                this.act(MailAction::ToggleRead, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ToggleSpam, window, cx| {
                this.act(MailAction::ToggleSpam, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ApproveSender, window, cx| {
                this.act(MailAction::ApproveSender, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ToggleNews, window, cx| {
                this.act(MailAction::ToggleNews, window, cx)
            }))
            .on_action(cx.listener(|this, _: &Delete, window, cx| {
                this.act(MailAction::Delete, window, cx)
            }))
            .on_action(cx.listener(move |_, _: &CopySenderAddress, _, cx| {
                if let Ok(Some(email)) = cx.global::<Store>().email(id) {
                    debug_log(format_args!("copied sender address {}", email.from.email));
                    cx.write_to_clipboard(ClipboardItem::new_string(email.from.email));
                }
            }))
            .on_action(cx.listener(move |this, _: &Reply, _, cx| {
                this.compose(ComposeKind::Reply { id, all: false }, cx)
            }))
            .on_action(cx.listener(move |this, _: &ReplyAll, _, cx| {
                this.compose(ComposeKind::Reply { id, all: true }, cx)
            }))
            .on_action(cx.listener(move |this, _: &Forward, _, cx| {
                this.compose(ComposeKind::Forward(id), cx)
            }))
            .when(can_undo, |this| {
                this.on_action(cx.listener(|_, _: &text_field::Undo, _, cx| {
                    if let Err(error) = mail::mail(cx).update(cx, |mail, cx| mail.undo(cx)) {
                        eprintln!("failed to undo: {error:#}");
                    }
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
                    .text_size(px(14.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.toolbar_text)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, window, _| {
                            window.prevent_default();
                            if event.click_count == 2 {
                                window.titlebar_double_click();
                            } else {
                                this.should_move = true;
                            }
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| this.should_move = false),
                    )
                    .on_mouse_move(cx.listener(|this, _, window, _| {
                        if this.should_move {
                            this.should_move = false;
                            window.start_window_move();
                        }
                    }))
                    .child(div().truncate().child(self.subject.clone())),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .mx(px(ui::PAGE_INSET))
                    .rounded_t(px(ui::PAGE_RADIUS))
                    .overflow_hidden()
                    .bg(theme.background)
                    .child(content),
            )
    }
}
