//! The thread's subject going up into the toolbar as the page scrolls (`references/
//! sticky-subject.html`, Into the toolbar): the heading over the sheets at first, in the column;
//! then, as far as it's scrolled, smaller and smaller on its way up over the toolbar's edge, till
//! it's in the toolbar's middle at the toolbar's own size, where it stays. Nothing plays on its
//! own: where it is and how big go by the scrolling alone (`rise`), at the page's own pace. In the
//! main window the tabs fade out for it, and the mouse on the toolbar brings them back
//! (`root/toolbar.rs`); a message's own window has nothing else there.
//!
//! At rest it's the column's (a field, to select and copy); on its way and in the toolbar the
//! window draws it (`Rising`), over the toolbar, which the page is cut off at. A subject of more
//! than one line scrolls up as it is until its last, then fades out, and comes in on one line,
//! cut off if it's too long. While words are found in the thread (⌘F) their field has the
//! toolbar's middle, and the subject scrolls away with the page.

use gpui::{App, Bounds, Entity, Pixels, Window, canvas, div, prelude::*, px};

use super::scrolling::Destination;
use super::{EmailView, HEADING_LINE_HEIGHT, HEADING_SIZE, TOP};
use crate::confirm::{self, About};
use crate::debug_log;
use crate::layout::{self, Layout};
use crate::theme::{UI_SCALE, theme};
use crate::ui;

/// In the toolbar: its size (the toolbar's own) and its line.
const SMALL_SIZE: f32 = ui::TOOLBAR_TEXT * UI_SCALE;
const SMALL_LINE_HEIGHT: f32 = 21. * UI_SCALE;
/// How far it goes, from its place on the page to the toolbar's middle: as far as the page
/// scrolls meanwhile.
const TRAVEL: f32 = TOP + HEADING_LINE_HEIGHT / 2. + ui::TOOLBAR_HEIGHT / 2.;
/// Its sizes on the way go by quarters of a point: each one's letters are drawn anew.
const SIZE_STEP: f32 = 0.25;
/// Between it in the toolbar and what's beside it there.
const BESIDE: f32 = 16.;

/// How far up the subject is, from the page (0) to the toolbar (1), with the column scrolled
/// `scrolled` down and `extra` of it taken by its lines but the last.
fn rise(scrolled: f32, extra: f32) -> f32 {
    ((scrolled - extra) / TRAVEL).clamp(0., 1.)
}

fn between(from: f32, to: f32, part: f32) -> f32 {
    from + (to - from) * part
}

/// How big it is, `risen` of the way up.
fn size_at(risen: f32) -> f32 {
    let size = between(HEADING_SIZE, SMALL_SIZE, risen);
    match risen {
        risen if risen <= 0. || risen >= 1. => size,
        _ => (size / SIZE_STEP).round() * SIZE_STEP,
    }
}

/// How much of what's in the toolbar's middle has gone for the subject, `risen` of the way up:
/// all of it before the subject is over it.
pub fn tabs_gone(risen: f32) -> f32 {
    ((risen - 0.25) / 0.3).clamp(0., 1.)
}

impl EmailView {
    /// How much of the heading is lines over its last one, as it was drawn last.
    fn lines_over_last(&self) -> f32 {
        let height = (self.heading.get()).map_or(0., |heading| heading.size.height.as_f32());
        // Less than half a line is rounding.
        match height - HEADING_LINE_HEIGHT {
            over if over > HEADING_LINE_HEIGHT / 2. => over,
            _ => 0.,
        }
    }

    /// How far the column's scrolled down: no further than it goes. The wheel and the trackpad
    /// push its offset past its end (on a short page, any at all), and it's only put back as the
    /// column's laid out, after the subject has gone by it.
    fn scrolled(&self) -> f32 {
        let end = self.scroll.max_offset().y.as_f32();
        (-self.scroll.offset().y.as_f32()).min(end)
    }

    /// How far up the subject is, from the page (0) to the toolbar (1).
    pub fn subject_risen(&self) -> f32 {
        // Not while the column's laid out, hidden, nor while the find's field is up there.
        if self.settling > 0 || self.finding.is_some() {
            return 0.;
        }
        rise(self.scrolled(), self.lines_over_last())
    }

    /// How much of the heading in the column shows: all of it at rest, none of it once `Rising`
    /// draws it (of more than one line, it fades out on the way).
    pub(super) fn heading_shown(&self) -> f32 {
        match self.subject_risen() {
            risen if risen <= 0. => 1.,
            risen if self.lines_over_last() > 0. => (1. - risen * 2.).max(0.),
            _ => 0.,
        }
    }

    /// The heading in the column is what a question about the thread points at: it's at rest, and
    /// on the page.
    pub(super) fn heading_marked(&self) -> bool {
        self.subject_risen() <= 0. && self.scrolled() < TOP
    }

    /// Notes where the heading's drawn, for its lines (it's put in it, absolutely, its size).
    pub(super) fn note_heading(&self) -> impl IntoElement + use<> {
        let heading = self.heading.clone();
        canvas(
            move |bounds, _, _| heading.set(Some(bounds)),
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// Logs the subject reaching the toolbar, and back at rest on the page.
    fn log_subject(&self, risen: f32) {
        let up = match risen {
            risen if risen >= 1. => true,
            risen if risen <= 0. => false,
            _ => return,
        };
        if self.subject_up.replace(up) != up {
            debug_log(format_args!(
                "the subject is {}",
                if up { "in the toolbar" } else { "on the page" }
            ));
        }
    }
}

/// The subject on its way up, and in the toolbar: a window's, over its page and its toolbar (put
/// in the window itself, after the page, so it goes by where this frame's scrolling put it).
#[derive(IntoElement)]
pub struct Rising {
    pub view: Entity<EmailView>,
    /// How far in from the window's sides the toolbar's middle is free.
    pub sides: Pixels,
    /// How much of it shows (the tabs are back in its place under the mouse).
    pub shown: f32,
    /// How far up it was as the toolbar was drawn in this frame, before the page: if that's
    /// changed, there's another frame. None with nothing in the toolbar that goes by it.
    pub toolbar_risen: Option<f32>,
    /// In the toolbar, a click on it goes back to the top of the thread.
    pub clicks: bool,
}

impl RenderOnce for Rising {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = theme(cx).text;
        let view = self.view.read(cx);
        let risen = view.subject_risen();
        view.log_subject(risen);
        let more_lines = view.lines_over_last() > 0.;
        let subject = view.subject.read(cx).text().to_string();
        // Laid out, the page may be scrolled elsewhere (it's shorter, say), or the heading be of
        // other lines than it was: drawn again, by where it is.
        let follow = {
            let (view, toolbar) = (self.view.clone(), self.toolbar_risen.unwrap_or(risen));
            canvas(
                move |_, window, cx| {
                    let now = view.read(cx).subject_risen();
                    if now != risen || now != toolbar {
                        window.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_0()
        };
        let text = (risen > 0.).then(|| {
            let window_width = window.viewport_size().width.as_f32();
            let sheet = Layout::for_window(window).sheet_width;
            let free = (window_width - 2. * (self.sides.as_f32() + BESIDE)).max(0.);
            let width = between(sheet, free, risen);
            let middle = between(TRAVEL, 0., risen) + ui::TOOLBAR_HEIGHT / 2.;
            // Of more than one line, it comes in small, once the heading's faded out.
            let (size, line, coming) = match more_lines {
                true => (SMALL_SIZE, SMALL_LINE_HEIGHT, (risen * 2. - 1.).max(0.)),
                false => (
                    size_at(risen),
                    between(HEADING_LINE_HEIGHT, SMALL_LINE_HEIGHT, risen),
                    1.,
                ),
            };
            let up = risen >= 1.;
            let top_of = self.view.clone();
            div()
                .absolute()
                .left(px((window_width - width) / 2.))
                .top(px(middle - line / 2.))
                .w(px(width))
                .h(px(line))
                .flex()
                .justify_center()
                .opacity(coming * self.shown)
                .child(
                    div()
                        .id("subject")
                        .relative()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_size(px(size))
                                .line_height(px(line))
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(color)
                                .child(subject),
                        )
                        .child(confirm::mark(About::Subject))
                        .child(layout::logged(match up {
                            true => "subject in the toolbar",
                            false => "subject on its way",
                        }))
                        .when(up && self.clicks, |this| {
                            this.cursor_pointer().on_click(move |event, _, cx| {
                                // Not the click that only brings the window to the front.
                                if event.first_focus() {
                                    return;
                                }
                                top_of.update(cx, |view, cx| {
                                    view.glide_to(Destination::Offset(px(0.)), cx);
                                    cx.notify();
                                });
                            })
                        }),
                )
        });
        div()
            .absolute()
            .top_0()
            .left_0()
            .child(follow)
            .children(text)
    }
}

/// Where the heading was drawn last.
pub(super) type Heading = std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_subject_goes_up_as_far_as_the_page_scrolls_and_stays() {
        assert_eq!(rise(0., 0.), 0.);
        assert_eq!(rise(TRAVEL / 2., 0.), 0.5);
        assert_eq!(rise(TRAVEL, 0.), 1.);
        assert_eq!(rise(5000., 0.), 1.);
        // Pulled past the top, it's at rest.
        assert_eq!(rise(-40., 0.), 0.);
        // Its lines but the last scroll by first.
        assert_eq!(rise(40., 40.), 0.);
        assert_eq!(rise(40. + TRAVEL, 40.), 1.);
    }

    #[test]
    fn it_gets_smaller_all_the_way_from_the_heading_s_size_to_the_toolbar_s() {
        assert_eq!(size_at(0.), HEADING_SIZE);
        assert_eq!(size_at(1.), SMALL_SIZE);
        let sizes: Vec<f32> = (0..=20).map(|step| size_at(step as f32 / 20.)).collect();
        assert!(sizes.windows(2).all(|two| two[1] < two[0]), "{sizes:?}");
    }

    #[test]
    fn the_tabs_are_gone_before_the_subject_is_over_them() {
        assert_eq!(tabs_gone(0.), 0.);
        assert_eq!(tabs_gone(1.), 1.);
        let gone = (0..=100)
            .map(|step| step as f32 / 100.)
            .find(|&risen| tabs_gone(risen) >= 1.)
            .unwrap();
        // The tabs' pill ends 12 over the page: the subject's top is still under that.
        let middle = between(TRAVEL, 0., gone) + ui::TOOLBAR_HEIGHT / 2.;
        assert!(middle - size_at(gone) / 2. > ui::TOOLBAR_HEIGHT - 12.);
    }
}
