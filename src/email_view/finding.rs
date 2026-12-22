//! Finding words in the thread (⌘F, `Root::find_here`; `find.rs` matches them): every match in
//! its subject and its messages' text (what they forward, and the quote at the end of a reply,
//! hidden or not) marked, the one gone to more strongly, its message the current one (the gold
//! dot), the column gliding to it if it's off the page (a hidden quote it's in shown first). Each
//! message's count goes under its writer (`margin.rs`), and each match is ticked along the
//! window's right edge, the part of the thread on the page a shade behind them (`render_ticks`).

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use gpui::{AnyElement, App, Bounds, Context, Entity, Pixels, canvas, div, prelude::*, px};

use super::scrolling::{Destination, offset_to_show};
use super::{EmailView, GAP};
use crate::debug_log;
use crate::find;
use crate::layout;
use crate::text_field::TextField;
use crate::theme::Theme;
use crate::ui;

/// The ticks along the window's right edge: how far in from it, how wide, and how far from the
/// page's top and bottom (the drawers are over its bottom).
const TICKS_RIGHT: f32 = 5.;
const TICKS_WIDTH: f32 = 7.;
const TICKS_TOP: f32 = 8.;
const TICKS_BOTTOM: f32 = ui::DRAWERS_HEIGHT;

/// A match is on the page if it's this far inside it: under the fade at its top, above the
/// drawers (or the page's bottom).
const ON_PAGE_TOP: f32 = 60.;
const ON_PAGE_BOTTOM: f32 = 30.;

/// What's looked for in the thread, and where it is.
pub(super) struct Finding {
    query: String,
    found: Vec<Found>,
    /// The match gone to, by its place in `found`: none with none found.
    current: Option<usize>,
    /// The last step went round: past the last match to the first (true), or back past the
    /// first to the last.
    wrapped: Option<bool>,
    /// The column glides to the match gone to once it's laid out (a quote just shown isn't), if
    /// it's off the page.
    glide: bool,
}

/// A match.
#[derive(Clone, Debug, PartialEq)]
struct Found {
    /// The subject (None), or a message, by its place in the thread.
    message: Option<usize>,
    /// The message's own text (0), or a forward in it (1 on).
    part: usize,
    /// Where in that text; None, in the quote at its end, hidden.
    range: Option<Range<usize>>,
}

/// What the toolbar says of a find (`Root::render_find`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FindStatus {
    /// The match gone to, from 0: none with none found.
    pub current: Option<usize>,
    pub total: usize,
    /// The last step went round, forward (true) or back.
    pub wrapped: Option<bool>,
}

impl EmailView {
    /// Finds `query` in the thread (as it's typed): every match marked, and the first on the page
    /// or after it gone to (or, with none there, the first).
    pub fn find(&mut self, query: &str, cx: &mut Context<Self>) {
        let found = self.gather(query, cx);
        let current = (!found.is_empty()).then(|| self.first_from_page(&found, cx));
        debug_log(format_args!(
            "found {} in the thread for \"{query}\"",
            found.len()
        ));
        self.finding = Some(Finding {
            query: query.to_string(),
            found,
            current,
            wrapped: None,
            glide: false,
        });
        self.go_to_found(cx);
    }

    /// Return or ⌘G (`forward`), ⇧Return or ⇧⌘G: the next match, or the one before, round from
    /// the last to the first.
    pub fn find_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(finding) = self.finding.as_mut() else {
            return;
        };
        let (Some(current), total) = (finding.current, finding.found.len()) else {
            return;
        };
        let (next, wrapped) = match forward {
            true if current + 1 >= total => (0, true),
            true => (current + 1, false),
            false if current == 0 => (total - 1, true),
            false => (current - 1, false),
        };
        finding.current = Some(next);
        finding.wrapped = wrapped.then_some(forward);
        self.go_to_found(cx);
    }

    /// Escape: the marks go; the message gone to stays the current one.
    pub fn end_find(&mut self, cx: &mut Context<Self>) {
        if self.finding.take().is_some() {
            self.mark_found(cx);
            debug_log(format_args!("closed find in the thread"));
            cx.notify();
        }
    }

    pub fn find_status(&self) -> Option<FindStatus> {
        let finding = self.finding.as_ref()?;
        Some(FindStatus {
            current: finding.current,
            total: finding.found.len(),
            wrapped: finding.wrapped,
        })
    }

    /// The thread read again (a message joined it, or left): what's found found again in it, the
    /// match gone to kept by its place, the column where it is.
    pub(super) fn find_again(&mut self, cx: &mut Context<Self>) {
        let Some(query) = self.finding.as_ref().map(|finding| finding.query.clone()) else {
            return;
        };
        let found = self.gather(&query, cx);
        if let Some(finding) = self.finding.as_mut() {
            let last = found.len().checked_sub(1);
            finding.current = last.map(|last| finding.current.unwrap_or(0).min(last));
            finding.found = found;
        }
        self.mark_found(cx);
    }

    /// How many matches the message at `index` has (its forwards' and hidden quote's too), while
    /// finding: none, nothing.
    pub(super) fn found_in(&self, index: usize) -> Option<usize> {
        let finding = self.finding.as_ref()?;
        let count = (finding.found.iter())
            .filter(|found| found.message == Some(index))
            .count();
        (count > 0).then_some(count)
    }

    /// Each match in the thread, in order: the subject's, then each message's, its own text's (a
    /// hidden quote's where the quote is), then its forwards'.
    fn gather(&self, query: &str, cx: &App) -> Vec<Found> {
        let mut found: Vec<Found> = (find::matches(self.subject.read(cx).text(), query))
            .into_iter()
            .map(|range| Found {
                message: None,
                part: 0,
                range: Some(range),
            })
            .collect();
        for (index, message) in self.messages.iter().enumerate() {
            let texts = &message.texts;
            let at = |part, range| Found {
                message: Some(index),
                part,
                range,
            };
            let body = texts.body.read(cx).text();
            let shown = find::matches(body, query);
            match &texts.with_quote {
                Some(whole) => {
                    let quote = find::removed(body, whole);
                    let hidden = (find::matches(whole, query).into_iter())
                        .filter(|range| quote.contains(&range.start))
                        .count();
                    let (before, after): (Vec<_>, Vec<_>) =
                        (shown.into_iter()).partition(|range| range.start < quote.start);
                    found.extend(before.into_iter().map(|range| at(0, Some(range))));
                    found.extend((0..hidden).map(|_| at(0, None)));
                    found.extend(after.into_iter().map(|range| at(0, Some(range))));
                }
                None => found.extend(shown.into_iter().map(|range| at(0, Some(range)))),
            }
            for (part, forward) in texts.forwards.iter().enumerate() {
                let text = forward.body.read(cx).text();
                let matches = find::matches(text, query).into_iter();
                found.extend(matches.map(|range| at(part + 1, Some(range))));
            }
        }
        found
    }

    /// The first of `found` on the page (below its top) or after it, as the column was drawn
    /// last; with none, the first.
    fn first_from_page(&self, found: &[Found], cx: &App) -> usize {
        let top = self.scroll.bounds().top() - self.scroll.offset().y;
        (found.iter())
            .position(|found| {
                self.place_of(found, cx)
                    .is_none_or(|place| place.bottom() > top + px(GAP))
            })
            .unwrap_or(0)
    }

    /// The match gone to: a hidden quote it's in shown (and what's found found again, in it),
    /// marked, its message the current one; the column glides to it once it's laid out.
    fn go_to_found(&mut self, cx: &mut Context<Self>) {
        let Some(finding) = self.finding.as_ref() else {
            return;
        };
        let Some(found) = (finding.current)
            .and_then(|current| finding.found.get(current))
            .cloned()
        else {
            self.mark_found(cx);
            cx.notify();
            return;
        };
        if found.range.is_none()
            && let Some(index) = found.message
        {
            self.flip_quote(index, cx);
        }
        self.mark_found(cx);
        if let Some(index) = found.message {
            self.select(index, false, cx);
        }
        let Some(finding) = self.finding.as_mut() else {
            return;
        };
        finding.glide = true;
        let place = match found.message {
            Some(index) => format!("in email {}", self.messages[index].email.id),
            None => "in the subject".to_string(),
        };
        debug_log(format_args!(
            "went to match {} of {} {place}",
            finding.current.map_or(0, |current| current + 1),
            finding.found.len()
        ));
        cx.notify();
    }

    /// Each text's matches marked in it, the one gone to more strongly; none while not finding.
    fn mark_found(&self, cx: &mut App) {
        let fields = std::iter::once((None, 0, &self.subject)).chain(
            self.messages
                .iter()
                .enumerate()
                .flat_map(|(index, message)| {
                    let texts = &message.texts;
                    let forwards = (texts.forwards.iter().enumerate())
                        .map(move |(part, forward)| (Some(index), part + 1, &forward.body));
                    std::iter::once((Some(index), 0, &texts.body)).chain(forwards)
                }),
        );
        // By the text they're in: its matches, and the one of them gone to.
        type Marked = (Vec<Range<usize>>, Option<usize>);
        let mut marked: HashMap<(Option<usize>, usize), Marked> = HashMap::new();
        if let Some(finding) = &self.finding {
            for (index, found) in finding.found.iter().enumerate() {
                let Some(range) = &found.range else {
                    continue;
                };
                let (ranges, current) = marked.entry((found.message, found.part)).or_default();
                if finding.current == Some(index) {
                    *current = Some(ranges.len());
                }
                ranges.push(range.clone());
            }
        }
        for (message, part, field) in fields {
            let (ranges, current) = marked.remove(&(message, part)).unwrap_or_default();
            field.update(cx, |field, cx| field.set_found(ranges, current, cx));
        }
    }

    /// The text a match is in.
    fn field_of(&self, found: &Found) -> Option<&Entity<TextField>> {
        let Some(index) = found.message else {
            return Some(&self.subject);
        };
        let texts = &self.messages.get(index)?.texts;
        match found.part {
            0 => Some(&texts.body),
            part => texts.forwards.get(part - 1).map(|forward| &forward.body),
        }
    }

    /// Where a match is in the column, as it was laid out last, as if it weren't scrolled (as
    /// `ScrollHandle::bounds_for_item` has a message): from where it is on its sheet (the
    /// subject, above the first). A hidden quote's are where its box is, at the sheet's end.
    /// None before it's drawn, or while its text isn't laid out yet.
    fn place_of(&self, found: &Found, cx: &App) -> Option<Bounds<Pixels>> {
        let index = found.message.unwrap_or(0);
        let sheet = self.messages.get(index)?.sheet_bounds.get()?;
        let item = self.scroll.bounds_for_item(index)?;
        let on_sheet = match &found.range {
            Some(range) => self.field_of(found)?.read(cx).range_bounds(range.clone())?,
            None => Bounds::new(
                sheet.bottom_left() - gpui::point(px(0.), px(60.)),
                gpui::size(sheet.size.width, px(24.)),
            ),
        };
        let top = item.bottom() - sheet.size.height + (on_sheet.top() - sheet.top());
        Some(Bounds::new(
            gpui::point(on_sheet.left(), top),
            on_sheet.size,
        ))
    }

    /// Each frame, before the column glides: where the match gone to puts the column (the
    /// subject's, at its top), and once it's laid out, the glide to it if it's off the page.
    pub(super) fn follow_found(&mut self, cx: &App) {
        self.found_target = None;
        let Some(finding) = self.finding.as_ref() else {
            return;
        };
        let Some(found) = finding
            .current
            .and_then(|current| finding.found.get(current))
        else {
            return;
        };
        let Some(place) = self.place_of(found, cx) else {
            return;
        };
        let page = self.scroll.bounds();
        let target = match found.message {
            None => px(0.),
            Some(_) => offset_to_show(
                page.top(),
                page.size.height,
                place.top() - px(GAP),
                place.size.height + px(GAP),
            ),
        };
        self.found_target = Some(target);
        if !finding.glide {
            return;
        }
        if let Some(finding) = self.finding.as_mut() {
            finding.glide = false;
        }
        let top = place.top() + self.scroll.offset().y;
        let drawers = if self.under_drawers {
            px(ui::DRAWERS_HEIGHT)
        } else {
            px(0.)
        };
        let on_page = top >= page.top() + px(ON_PAGE_TOP)
            && top + place.size.height <= page.bottom() - drawers - px(ON_PAGE_BOTTOM);
        if !on_page {
            self.glide_to(Destination::Found, cx);
        }
    }

    /// Along the window's right edge, while finding: a tick for each match where it is in the
    /// thread (the one gone to longer, in the gold dot's color; a hidden quote's hollow), and
    /// behind them a shade over the part of the thread on the page.
    pub(super) fn render_ticks(&self, theme: &Theme, cx: &App) -> Option<AnyElement> {
        let finding = self.finding.as_ref()?;
        if finding.found.is_empty() {
            return None;
        }
        let page = self.scroll.bounds();
        let scrolled = -self.scroll.offset().y;
        let whole = page.size.height + self.scroll.max_offset().y.max(px(0.));
        let track = page.size.height - px(TICKS_TOP + TICKS_BOTTOM);
        if whole <= px(0.) || track <= px(0.) {
            return None;
        }
        let on_track = |y: Pixels| px(TICKS_TOP) + track * (y / whole).clamp(0., 1.);
        let shade = div()
            .absolute()
            .left(px(-1.))
            .right(px(-1.))
            .top(on_track(scrolled))
            .h(track * (page.size.height / whole).min(1.))
            .rounded(px(4.))
            .bg(theme.found_view);
        // One for all those on a point of the edge (a letter's in a long thread are thousands),
        // and the one gone to always.
        let mut drawn = HashSet::new();
        let ticks = (finding.found.iter().enumerate()).filter_map(|(index, found)| {
            let place = self.place_of(found, cx)?;
            let current = finding.current == Some(index);
            let at = on_track(place.top() - page.top());
            if !drawn.insert(at.as_f32().round() as i32) && !current {
                return None;
            }
            let (inset, height) = if current { (-2., 5.) } else { (0., 3.) };
            let what = format!("find tick {index}");
            let tick = div()
                .absolute()
                .left(px(inset))
                .right(px(inset))
                .top(at - px(height / 2.))
                .h(px(height))
                .rounded(px(2.))
                .map(|tick| match (current, found.range.is_some()) {
                    (true, _) => tick.bg(theme.selection_dot),
                    (false, true) => tick.bg(theme.found_tick),
                    (false, false) => tick.border_1().border_color(theme.found_tick),
                })
                // Where it is, for the tests: `find tick 0`.
                .child(
                    canvas(
                        move |bounds, _, _| layout::log_position(what, bounds.center()),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                );
            Some(tick)
        });
        Some(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right(px(TICKS_RIGHT))
                .w(px(TICKS_WIDTH))
                .child(shade)
                .children(ticks)
                .into_any_element(),
        )
    }
}
