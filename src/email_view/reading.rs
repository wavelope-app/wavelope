//! Marking the current message read once it's been read to its end: the countdown, and the pill
//! on its sheet's bottom edge that fills up meanwhile (`references/read-countdown.html`, Tint).

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, Context, Hsla, PathBuilder, Pixels, Task, canvas, div, point,
    prelude::*, px,
};

use crate::layout::log_position;
use crate::mail;
use crate::store::EmailId;
use crate::theme::{self, Theme, UI_SCALE, ui_px};
use crate::ui::{self};

use super::{EmailView, MARK_READ_AFTER};

/// Meanwhile, a pill on the sheet's bottom edge, centred, half over the paper and half over the
/// page, filling up (`references/read-countdown.html`, Tint): its height, in the interface's
/// scale, and the room on either side of its words.
pub(super) const PILL_HEIGHT: f32 = 25. * UI_SCALE;

pub(super) const PILL_PADDING: f32 = 13.;

/// How long the pill takes to show as it starts, and to go once it's read.
pub(super) const PILL_FADE: Duration = Duration::from_millis(260);

/// The current message, unread, on its way to being marked read: from when the bottom of its
/// sheet is on the page, `MARK_READ_AFTER`.
pub(super) struct Reading {
    pub(super) id: EmailId,
    /// Since the bottom of its sheet showed; `None` until then.
    pub(super) countdown: Option<Countdown>,
}

pub(super) struct Countdown {
    pub(super) started: Instant,
    /// Marks it read, when it's done.
    pub(super) _timer: Task<()>,
}

/// A message just marked read: its pill, full, fading (`PILL_FADE`).
#[derive(Clone, Copy)]
pub(super) struct Fading {
    pub(super) id: EmailId,
    pub(super) since: Instant,
}

impl EmailView {
    /// The current message, if it's unread, is to be marked read: `MARK_READ_AFTER` from when
    /// the bottom of its sheet is on the page (`end_shown`), unless another becomes the current
    /// one first (or the view goes: the timer goes with it).
    pub(super) fn start_reading(&mut self) {
        let email = self.current();
        let id = email.id;
        if email.seen || email.is_outgoing() || self.left {
            self.reading = None;
            return;
        }
        if self
            .reading
            .as_ref()
            .is_some_and(|reading| reading.id == id)
        {
            return;
        }
        self.reading = Some(Reading {
            id,
            countdown: None,
        });
    }

    /// The bottom of the sheet of `id`, to be marked read, is on the page (its countdown, on
    /// its edge, all of it): the countdown starts, if it hasn't. It goes on if it goes out of
    /// sight again: it's been read to its end.
    pub(super) fn end_shown(&mut self, id: EmailId, cx: &mut Context<Self>) {
        let Some(reading) = self
            .reading
            .as_mut()
            .filter(|reading| reading.id == id && reading.countdown.is_none())
        else {
            return;
        };
        log::debug!("marking email {id} as read");
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MARK_READ_AFTER).await;
            this.update(cx, |this, cx| this.finish_reading(id, cx)).ok();
        });
        reading.countdown = Some(Countdown {
            started: crate::now(cx),
            _timer: timer,
        });
        cx.notify();
    }

    /// Whether an image still to come moves the bottom of the sheet at `index` down the page: one
    /// in its message, or in one above it.
    fn grows_above_end(&self, index: usize, cx: &App) -> bool {
        (self.messages.iter().take(index + 1)).any(|message| message.texts.grow(cx))
    }

    pub(super) fn finish_reading(&mut self, id: EmailId, cx: &mut Context<Self>) {
        if !self
            .reading
            .as_ref()
            .is_some_and(|reading| reading.id == id && reading.countdown.is_some())
        {
            return;
        }
        self.reading = None;
        if !cx.reduce_motion() {
            let since = crate::now(cx);
            self.fading = Some(Fading { id, since });
        }
        // Read here and now; the store follows (and the reload after it says the same).
        if let Some(index) = self.position(id) {
            self.messages[index].email.seen = true;
        }
        log::debug!("email {id} seen after {} s", MARK_READ_AFTER.as_secs());
        cx.defer(move |cx| mail::mail(cx).update(cx, |mail, cx| mail.mark_seen(id, cx)));
        cx.notify();
    }

    /// The current message being marked read, on its sheet's bottom edge, centred, half over the
    /// paper and half over the page (`references/read-countdown.html`, Tint): a pill, "Marking as
    /// read", filling up in green from its left. It's counted down from when the pill is on the
    /// page, all of it, above the drawers if they're there (`watch`: the column is where it'll
    /// stay, not on its way somewhere or laid out hidden) and stays there: no image in it, or in
    /// a message above it, is still to come and push it down (`Texts::grow`). Until then it's
    /// there, unseen, to be measured. It shows as it starts; read, it fades (the folded corners
    /// unfold).
    pub(super) fn render_countdown(
        &self,
        index: usize,
        watch: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let id = self.messages[index].email.id;
        let now = crate::now(cx);
        let motion = !cx.reduce_motion();
        let part = |since: Duration, of: Duration| since.as_secs_f32() / of.as_secs_f32();
        let reading = self.reading.as_ref().filter(|reading| reading.id == id);
        let (progress, opacity) = match reading.map(|reading| reading.countdown.as_ref()) {
            Some(Some(countdown)) => match motion {
                true => {
                    let since = now.saturating_duration_since(countdown.started);
                    (part(since, MARK_READ_AFTER), part(since, PILL_FADE))
                }
                false => (0., 1.),
            },
            Some(None) => (0., 0.),
            None => {
                let fading = self.fading.filter(|fading| fading.id == id)?;
                let since = now.saturating_duration_since(fading.since);
                (1., 1. - part(since, PILL_FADE))
            }
        };
        if opacity <= 0. && reading.is_none() {
            return None;
        }
        let waiting = watch && reading.is_some_and(|reading| reading.countdown.is_none());
        // The drawers and the page under them cover its bottom, if they're there.
        let covered = if self.under_drawers && !self.writing_reply() {
            px(ui::DRAWERS_HEIGHT)
        } else {
            px(0.)
        };
        let this = cx.entity().downgrade();
        let pill = div()
            .relative()
            .h(px(PILL_HEIGHT))
            .px(px(PILL_PADDING))
            .flex()
            .items_center()
            .rounded_full()
            .bg(theme.sheet)
            .shadow(theme::card_shadow(theme))
            .opacity(opacity.clamp(0., 1.))
            .text_size(ui_px(13.))
            .line_height(px(PILL_HEIGHT))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(theme.success)
            .child(pill_fill(progress.clamp(0., 1.), theme.read_fill))
            .child(div().relative().child("Marking as read"))
            // Its ring, over what fills it.
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .rounded_full()
                    .border_1()
                    .border_color(theme.read_ring),
            )
            .child(
                canvas(
                    move |bounds, window, cx| {
                        // Where it is, for the e2e test.
                        log_position(format!("countdown of email {id}"), bounds.center());
                        // On the page, all of it, above the drawers: read to its end.
                        let page = window.content_mask().bounds;
                        if waiting
                            && bounds.top() >= page.top()
                            && bounds.bottom() <= page.bottom() - covered
                            // Asked now, the texts drawn in this frame, not as it was rendered.
                            && this
                                .read_with(cx, |this, cx| !this.grows_above_end(index, cx))
                                .unwrap_or(false)
                        {
                            cx.defer(move |cx| {
                                this.update(cx, |this, cx| this.end_shown(id, cx)).ok();
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(-PILL_HEIGHT / 2.))
                .flex()
                .justify_center()
                .child(pill)
                .into_any_element(),
        )
    }
}

/// What's filled of a pill (as wide as what it's drawn in, its ends round), from its left to
/// `progress` of the way across, in `color`.
fn pill_fill(progress: f32, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            if let Some(Ok(path)) = pill_part(bounds, progress).map(PathBuilder::build) {
                window.paint_path(path, color);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The part of a pill in `bounds` left of `progress` of the way across: a slice of its left end,
/// that end and what's straight, or all that and a slice of its right end.
fn pill_part(bounds: Bounds<Pixels>, progress: f32) -> Option<PathBuilder> {
    if progress <= 0. {
        return None;
    }
    let radius = bounds.size.height / 2.;
    let radii = point(radius, radius);
    let (left, right) = (bounds.left(), bounds.right());
    let (top, bottom, middle) = (bounds.top(), bounds.bottom(), bounds.center().y);
    let x = left + bounds.size.width * progress.min(1.);
    // How far above and below the middle a round end's edge is, `across` from its centre.
    let half = |across: Pixels| {
        let (across, radius) = (f32::from(across), f32::from(radius));
        px((radius * radius - across * across).max(0.).sqrt())
    };
    let mut path = PathBuilder::fill();
    if x <= left + radius {
        let edge = half(left + radius - x);
        path.move_to(point(x, middle - edge));
        path.arc_to(radii, px(0.), false, false, point(x, middle + edge));
    } else if x <= right - radius {
        path.move_to(point(x, top));
        path.line_to(point(left + radius, top));
        path.arc_to(radii, px(0.), false, false, point(left + radius, bottom));
        path.line_to(point(x, bottom));
    } else {
        let edge = half(x - (right - radius));
        path.move_to(point(left + radius, top));
        path.line_to(point(right - radius, top));
        path.arc_to(radii, px(0.), false, true, point(x, middle - edge));
        path.line_to(point(x, middle + edge));
        path.arc_to(radii, px(0.), false, true, point(right - radius, bottom));
        path.line_to(point(left + radius, bottom));
        path.arc_to(radii, px(0.), false, true, point(left + radius, top));
    }
    path.close();
    Some(path)
}
