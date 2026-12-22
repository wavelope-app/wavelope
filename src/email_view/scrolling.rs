//! The thread's column on its way: gliding to the current message, the reply or the end, half
//! pages, and settling as a thread opens.

use std::time::Instant;

use gpui::{App, Context, Pixels, Window, point, px};

use crate::debug_log;
use crate::glide::Glide;
use crate::keys::{HalfPageDown, HalfPageUp, ScrollDown, ScrollUp};
use crate::store::EmailId;

use super::{BOTTOM_ROOM, EmailView, GAP};

/// A reply just sent, the message `id` now, where the reply was written: the column keeps the
/// room the reply took (`EmailView::room_below`), so nothing moves until it's drawn; then it
/// glides to it, as j and k do (`EmailView::follow_sent`).
#[derive(Clone, Copy)]
pub(super) struct JustSent {
    pub(super) id: EmailId,
    /// Drawn, with the room below it made what it needs: the column glides to it once it's laid
    /// out with that room.
    pub(super) room_made: bool,
}

/// Where the column glides to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Destination {
    /// The current message a little above the middle of the page (or at its top).
    Current,
    /// The end of the thread (G on the last message).
    End,
    /// The column's offset (⌃D and ⌃U, half a page down or up).
    Offset(Pixels),
    /// The reply being written, as the current message: a little above the middle of the page
    /// (or at its top).
    Reply,
    /// The match gone to in a find (`finding.rs`), as a message is put.
    Found,
}

/// A reply opened, on its way to being glided to: in the column drawn next, then laid out (its
/// bounds, as the column was drawn last, are its own: before, the child after the messages is the
/// room under them).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ToReply {
    Opened,
    Drawn,
}

impl EmailView {
    /// The reply just sent is the message `id` now, in its place at the bottom of the thread: the
    /// room its sheet took (`height`) stays below it until the message sent is drawn, so the
    /// column doesn't move before it glides to it (`follow_sent`).
    pub(super) fn keep_room_of_reply(&mut self, id: EmailId, height: f32) {
        self.room_below = height + GAP;
        self.just_sent = Some(JustSent {
            id,
            room_made: false,
        });
    }

    /// A reply sent, once the message it is now has been drawn: the room below it made as much as
    /// its top needs to reach the top of the page (and more if it's above it now, so the column
    /// doesn't move), in place of the reply's (`reply_room`, which may be out of date: it's
    /// measured as this view is drawn, not as the reply's sheet changes). The next frame, laid
    /// out with that room, the column glides to it, a little above the middle of the page as j
    /// and k put a message, if it's still the current one (the mouse may have picked another).
    /// Returns whether there's more to do (in another frame).
    pub(super) fn follow_sent(&mut self, cx: &App) -> bool {
        let Some(JustSent { id, room_made }) = self.just_sent else {
            return false;
        };
        if room_made {
            self.just_sent = None;
            if self.id() == id {
                self.glide_to(Destination::Current, cx);
            }
            return self.glide.is_some();
        }
        let Some(index) = self.position(id) else {
            self.just_sent = None;
            return false;
        };
        let drawn = self.messages[index].sheet_bounds.get().is_some();
        let Some(item) = self.scroll.bounds_for_item(index).filter(|_| drawn) else {
            return true;
        };
        let page = self.scroll.bounds();
        // How far its top is above the top of the page (the item's bounds are the column's
        // unscrolled; the offset is negative further down).
        let above = (page.top() - (item.top() + self.scroll.offset().y)).max(px(0.));
        self.room_below = (page.size.height + above - item.size.height - px(BOTTOM_ROOM))
            .max(px(0.))
            .as_f32();
        self.reply_room = 0.;
        self.just_sent = Some(JustSent {
            id,
            room_made: true,
        });
        true
    }

    /// Gliding to the current message (or the end), the column goes on its way there, as far as
    /// it is now. Returns whether it's still on its way (for another frame).
    pub(super) fn keep_gliding(&mut self, now: Instant) -> bool {
        let Some((glide, destination)) = self.glide else {
            return false;
        };
        match self.offset_of(destination) {
            Some(target) => {
                let offset = self.scroll.offset();
                let y = glide.offset(target.as_f32(), now);
                self.scroll.set_offset(point(offset.x, px(y)));
                if !glide.is_over(now) {
                    return true;
                }
            }
            // It isn't in the column drawn last: there at once.
            None => self.jump(destination),
        }
        self.glide = None;
        false
    }

    /// The column's offset with the current message a little above the middle of the page, or at
    /// its top if it's taller than the page (the first: the top of everything); or at the end.
    /// None before the column's been drawn.
    pub(super) fn offset_of(&self, destination: Destination) -> Option<Pixels> {
        let end = self.scroll.max_offset().y.max(px(0.));
        let target = match destination {
            Destination::End => -end,
            Destination::Offset(offset) => offset,
            Destination::Found => self.found_target?,
            Destination::Current if self.current == 0 => px(0.),
            Destination::Current | Destination::Reply => {
                // The reply is the column's child after the messages.
                let index = match destination {
                    Destination::Reply => self.messages.len(),
                    _ => self.current,
                };
                let item = self.scroll.bounds_for_item(index)?;
                let page = self.scroll.bounds();
                offset_to_show(page.top(), page.size.height, item.top(), item.size.height)
            }
        };
        Some(target.clamp(-end, px(0.)))
    }

    /// The thread shown once the column's been laid out and its sheets measured (hidden
    /// meanwhile); the message opened further down it a little above the middle of the page.
    /// Returns whether it's still to do (in the next frame).
    pub(super) fn settle(&mut self) -> bool {
        if self.settling == 0 {
            return false;
        }
        let measured = self
            .messages
            .iter()
            .all(|message| message.sheet_bounds.get().is_some());
        // A reply opened with the thread (`r` in a list), once it's been laid out: there.
        let destination = match self.to_reply {
            Some(ToReply::Opened) => return true,
            Some(ToReply::Drawn) => Destination::Reply,
            None => Destination::Current,
        };
        match self.offset_of(destination).filter(|_| measured) {
            Some(target) => {
                self.scroll.set_offset(point(px(0.), target));
                self.settling = 0;
                if destination == Destination::Reply {
                    self.to_reply = None;
                }
            }
            // Not laid out yet: another frame (shown as it is after a few).
            None => self.settling -= 1,
        }
        self.settling > 0
    }

    /// The column glides to the current message (or the end), from where it is now, on the way
    /// to another already or not. With Reduce Motion, or before it's been drawn, it jumps (to
    /// the top of the message: the middle needs its size).
    pub(super) fn glide_to(&mut self, destination: Destination, cx: &App) {
        let now = crate::now(cx);
        let offset = self.scroll.offset().y;
        self.settling = 0;
        match self.offset_of(destination) {
            Some(target) if !cx.reduce_motion() => {
                self.glide = Some((
                    Glide::new(offset.as_f32(), target.as_f32(), now),
                    destination,
                ));
            }
            target => {
                self.glide = None;
                let at = match (destination, target) {
                    (
                        Destination::Offset(_) | Destination::Reply | Destination::Found,
                        Some(target),
                    ) => Some(target),
                    _ => None,
                };
                match at {
                    Some(target) => {
                        let x = self.scroll.offset().x;
                        self.scroll.set_offset(point(x, target));
                    }
                    None => self.jump(destination),
                }
            }
        }
    }

    /// At `destination` at once, its top at the top of the page (or the end's at the bottom).
    pub(super) fn jump(&self, destination: Destination) {
        match destination {
            Destination::Reply => self.jump_to(self.messages.len(), false),
            _ => self.jump_to(self.current, destination == Destination::End),
        }
    }

    /// The message at `index` at the top of the page at once (the first: the top of
    /// everything); or its end, `to_end`.
    pub(super) fn jump_to(&self, index: usize, to_end: bool) {
        if to_end {
            self.scroll.scroll_to_bottom();
        } else if index == 0 {
            self.scroll.set_offset(point(px(0.), px(0.)));
        } else {
            // Each message is a child of the scrolling column, its room above it included.
            self.scroll.scroll_to_top_of_item(index);
        }
    }

    pub(super) fn scroll_by(&mut self, pages: f32, cx: &mut Context<Self>) {
        self.glide = None;
        let page = self.scroll.bounds().size.height * 0.85;
        let max = self.scroll.max_offset().y;
        let offset = self.scroll.offset();
        let y = (offset.y - page * pages).min(px(0.)).max(-max);
        self.scroll.set_offset(point(offset.x, y));
        cx.notify();
    }

    pub(super) fn scroll_down(&mut self, _: &ScrollDown, _: &mut Window, cx: &mut Context<Self>) {
        self.scroll_by(1., cx);
    }

    pub(super) fn scroll_up(&mut self, _: &ScrollUp, _: &mut Window, cx: &mut Context<Self>) {
        self.scroll_by(-1., cx);
    }

    /// ⌃D and ⌃U: half a page down (`halves` 1) or up (-1), the column gliding there, as Neovim
    /// does with smooth scrolling. Again on the way, it goes on from where it was going, so a
    /// few in a row add up. The current message goes as far (`current_after_half_page`), as
    /// Neovim's cursor does, so j and k go on from what's on the page; the mouse picks none as
    /// they go by under it.
    pub(super) fn scroll_half_pages(
        &mut self,
        halves: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let page = self.scroll.bounds();
        let half = page.size.height / 2.;
        let from = match self.glide {
            Some((_, Destination::Offset(target))) => target,
            _ => self.scroll.offset().y,
        };
        let max = self.scroll.max_offset().y.max(px(0.));
        let target = (from - half * halves).clamp(-max, px(0.));
        debug_log(format_args!(
            "scrolled half a page {}",
            if halves > 0. { "down" } else { "up" }
        ));
        self.still_mouse.hold(window.mouse_position());
        // The messages in the column as it's laid out (unscrolled), and the page as it is at
        // `from` in those terms.
        let messages: Option<Vec<(f32, f32)>> = (0..self.messages.len())
            .map(|index| {
                let item = self.scroll.bounds_for_item(index)?;
                Some((item.top().as_f32(), item.bottom().as_f32()))
            })
            .collect();
        if let Some(messages) = messages
            && !self.reply_focused
        {
            let (top, bottom) = (
                (page.top() - from).as_f32(),
                (page.bottom() - from).as_f32(),
            );
            let index = current_after_half_page(
                &messages,
                self.current,
                (top, bottom),
                (half * halves).as_f32(),
            );
            // Not gliding to it: the column glides half a page, from `from`.
            self.select(index, false, cx);
        }
        self.glide_to(Destination::Offset(target), cx);
        cx.notify();
    }

    pub(super) fn half_page_down(
        &mut self,
        _: &HalfPageDown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scroll_half_pages(1., window, cx);
    }

    pub(super) fn half_page_up(
        &mut self,
        _: &HalfPageUp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scroll_half_pages(-1., window, cx);
    }
}

/// How much of the room a message leaves on the page goes above it: a little less than half, so
/// it sits a little above the middle, where the eye expects it.
pub(super) const ROOM_ABOVE: f32 = 0.4;

/// The column's offset that shows a message (`top` in the column as it's laid out, unscrolled,
/// and `height` tall, the gap above its sheet included) a little above the middle of a page
/// `room` tall from `page_top` (`ROOM_ABOVE`): its sheet. Taller than that, it's at the top of
/// the page, the gap above it with it. (Not yet within what the column can scroll: `offset_of`
/// sees to that.)
pub(super) fn offset_to_show(
    page_top: Pixels,
    room: Pixels,
    top: Pixels,
    height: Pixels,
) -> Pixels {
    let at_top = page_top - top;
    let shown = height - px(GAP);
    if shown <= room {
        at_top - px(GAP) + (room - shown) * ROOM_ABOVE
    } else {
        at_top
    }
}

/// ⌃D or ⌃U: the message that's the current one as the column goes half a page (`half` down, or
/// up less than 0) from a `page` that's from `page.0` to `page.1` down it. `messages` are where
/// each is in the column, top and bottom (the gap above its sheet included), as it's laid out.
/// The current one goes as far as the page does, as Neovim's cursor does: from its place nearest
/// the reading line, `ROOM_ABOVE` of the page down (where j and k put a message: a short one
/// covers it, and a tall one the whole page), on the page, to the message there, or past the
/// thread's top or end (where the column can't go as far) the first or the last. So, as the
/// page goes, the current message is the one at its reading line; off the page (scrolled away
/// from), it goes from the page's nearest edge.
pub(super) fn current_after_half_page(
    messages: &[(f32, f32)],
    current: usize,
    page: (f32, f32),
    half: f32,
) -> usize {
    let Some(&(top, bottom)) = messages.get(current) else {
        return current;
    };
    let line = page.0 + (page.1 - page.0) * ROOM_ABOVE;
    let from = line.clamp(top, bottom).clamp(page.0, page.1.max(page.0));
    let to = from + half;
    let away = |&(top, bottom): &(f32, f32)| (top - to).max(to - bottom).max(0.);
    messages
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| away(a).total_cmp(&away(b)))
        .map_or(current, |(index, _)| index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_shows_a_little_above_the_middle_of_the_page_or_at_its_top() {
        let (page_top, room) = (px(56.), px(800.));
        // 300 tall at 1000 in the column, the gap above its sheet included: the sheet a little
        // above the middle of the page, 40% of the room left above it, 60% below.
        let (top, height) = (px(1000.), px(300.));
        let offset = offset_to_show(page_top, room, top, height);
        let above = (top + px(GAP) + offset - page_top).as_f32();
        let below = (room - (top + height + offset - page_top)).as_f32();
        assert!(
            (above / (above + below) - ROOM_ABOVE).abs() < 1e-4,
            "{above} {below}"
        );
        assert!(above < below);
        // Taller than the page: at its top, the gap above it too.
        let offset = offset_to_show(page_top, room, top, px(1200.));
        assert_eq!(top + offset, page_top);
        // As tall as the page: the same either way.
        let fits = px(800. + GAP);
        assert_eq!(
            offset_to_show(page_top, room, top, fits),
            page_top - top - px(GAP)
        );
    }

    #[test]
    fn the_current_message_goes_half_a_page_with_the_column() {
        // A long first message, a short reply, and a long answer, the page 800 tall.
        let messages = [(0., 900.), (900., 1300.), (1300., 3300.)];
        let page = |top: f32| (top, top + 800.);
        let half = 400.;
        // From the top, the first going on past the reading line: still the first.
        assert_eq!(current_after_half_page(&messages, 0, page(0.), half), 0);
        // Its end near the reading line: the reply, which comes up to it.
        assert_eq!(current_after_half_page(&messages, 0, page(400.), half), 1);
        // From the reply, a little above the middle of the page: the answer.
        assert_eq!(current_after_half_page(&messages, 1, page(700.), half), 2);
        // Up from the answer at the top of the page: the reply, which comes down to the line.
        assert_eq!(current_after_half_page(&messages, 2, page(1300.), -half), 1);
        // Within a message taller than the page: still it, up or down.
        assert_eq!(current_after_half_page(&messages, 2, page(1700.), half), 2);
        assert_eq!(current_after_half_page(&messages, 2, page(2100.), -half), 2);
        // At the end, the column going nowhere: the last still.
        assert_eq!(current_after_half_page(&messages, 2, page(2500.), half), 2);
        // At the top, the column going nowhere: on to the first.
        assert_eq!(current_after_half_page(&messages, 1, page(0.), -half), 0);
        // Off the page (scrolled away from): from its nearest edge, on the page as it'll be.
        assert_eq!(current_after_half_page(&messages, 0, page(2000.), half), 2);
        assert_eq!(current_after_half_page(&messages, 2, page(0.), half), 1);
        // Not laid out: as it is.
        assert_eq!(current_after_half_page(&[], 0, page(0.), half), 0);
    }
}
