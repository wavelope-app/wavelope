//! What flies over the page (`flight.rs`): a message's envelope to the drawer it went to, or back
//! out of it as that's undone, and the page going on from a message sorted on it (`WentOn`).

use std::cell::Cell;
use std::time::{Duration, Instant};

use gpui::{App, Bounds, Context, Entity, Pixels, Window, point, px, size};

use super::{Anchor, Page, Returning, Root};
use crate::debug_log;
use crate::email_view::EmailView;
use crate::flight::{self, Arrival, Cargo, Direction, Flight, Lift, Other};
use crate::navigation::Drawer;
use crate::store::{EmailId, Mailbox};
use crate::ui;

/// How long a flight back waits for its message to show before it lands in the middle.
const RETURN_WAIT: Duration = Duration::from_millis(250);

/// A letter-sized place in the middle of the window, for a flight with nowhere better.
pub(super) fn page_middle(window: &Window) -> Bounds<Pixels> {
    let viewport = window.viewport_size();
    Bounds::centered_at(
        point(viewport.width / 2., viewport.height / 2.),
        size(px(320.), px(200.)),
    )
}

/// The envelope of another row going with the one that flies, where the list draws it.
fn envelope(lift: Lift) -> Other {
    Other {
        lift,
        picture: None,
    }
}

/// The anchor swallowing a flight, how big it's drawn, and where it was drawn last.
pub(super) type Gulp = (Anchor, f32, Bounds<Pixels>);

/// What there is to draw of the flight on, in a frame.
#[derive(Default)]
pub(super) struct InFlight {
    /// The envelope, or the picture; none yet, back out of a drawer coming up for it.
    pub frame: Option<flight::Frame>,
    /// The envelopes (or pictures) of the rows going, or coming back, with it, while they're apart
    /// from it.
    pub others: Vec<flight::Frame>,
    /// It's drawn under what the page shows: back to a message whose sheet is hidden till it
    /// lands, its paper grows under it.
    pub under: bool,
    pub gulp: Option<Gulp>,
}

impl Root {
    /// Where a message is on screen: its sheet, or its row.
    pub(super) fn bounds_of(&self, id: EmailId, cx: &App) -> Option<Bounds<Pixels>> {
        match &self.page {
            Page::Email(view) if view.read(cx).id() == id => view.read(cx).visible_sheet_bounds(),
            _ => self.list.read(cx).row_bounds(id),
        }
    }

    /// Sends the message's envelope off to `to`, from where it was (or the middle of the page),
    /// shrinking into it there. Returns when it started (`None` with Reduce Motion: nothing
    /// flies).
    pub(super) fn fly(
        &mut self,
        id: EmailId,
        from: Option<Bounds<Pixels>>,
        to: Mailbox,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Instant> {
        if cx.reduce_motion() {
            return None;
        }
        let from = from.unwrap_or_else(|| page_middle(window));
        // A flight back still on lands at once.
        self.returning = None;
        self.landing.set(None);
        self.decide_visit = true;
        let started = crate::now(cx);
        self.start_flight(
            Flight {
                from,
                in_list: None,
                others: Vec::new(),
                to: Drawer::Mail(to),
                cargo: Cargo::Envelope,
                started,
                direction: Direction::Away,
                nowhere: false,
            },
            cx,
        );
        debug_log(format_args!("flew email {id} to {}", to.code()));
        Some(started)
    }

    /// The flight just started takes its envelopes from the list, where it draws them (`lifts`,
    /// `MailList::send_off`): the first is the one that flies, the others gather into it.
    pub(super) fn lift_off(&mut self, lifts: Vec<Lift>) {
        if let Some(flight) = &mut self.flight {
            let mut lifts = lifts.into_iter();
            flight.in_list = lifts.next();
            flight.others = lifts.map(envelope).collect();
        }
    }

    /// After an undo: the envelope comes back out of `from`'s tab to the message, once it
    /// shows again (where, `resolve_return` finds out in the next frames). Hidden until it lands.
    /// The rows of messages `others` are back in the list with it: their envelopes split from it.
    pub(super) fn fly_back(
        &mut self,
        id: EmailId,
        others: &[EmailId],
        from: Mailbox,
        cx: &mut Context<Self>,
    ) {
        if cx.reduce_motion() {
            return;
        }
        self.list.update(cx, |list, _| list.land_with(others));
        self.flight = None;
        self.decide_visit = true;
        self.returning = Some(Returning {
            id,
            from,
            requested: crate::now(cx),
        });
        self.landing.set(Some(Arrival {
            id,
            since: None,
            spam: from == Mailbox::Junk,
        }));
        debug_log(format_args!("flew email {id} back from {}", from.code()));
        cx.notify();
    }

    pub(super) fn start_flight(&mut self, flight: Flight, cx: &mut Context<Self>) {
        let duration = flight.duration();
        self.flight = Some(flight);
        // Past its end, in case nothing else draws a frame: it's cleared in `flight_frame`.
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(duration + Duration::from_millis(50))
                .await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
        cx.notify();
    }

    /// The flight back, once the message it's for has a place on screen (or it has waited
    /// long enough: then it lands in the middle of the page).
    pub(super) fn resolve_return(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(returning) = &self.returning else {
            return;
        };
        let found = self.bounds_of(returning.id, cx);
        let now = crate::now(cx);
        let waited = now.saturating_duration_since(returning.requested);
        let place = found.or_else(|| (waited > RETURN_WAIT).then(|| page_middle(window)));
        match place {
            Some(place) => {
                let to = returning.from;
                // Out of a drawer that's coming up for it: once it's up.
                let started = match &self.visit {
                    Some(visit) if visit.drawer == to => visit.up_at().max(now),
                    _ => now,
                };
                let nowhere = found.is_none();
                if nowhere {
                    self.landing.set(None);
                }
                // Its row in the list grows back out of the envelope there, its room opening as
                // the envelope comes: the list draws it, from when the flight back started.
                let arrival = self
                    .landing
                    .get()
                    .filter(|arrival| arrival.id == returning.id);
                let in_list = (arrival.is_some() && matches!(self.page, Page::List))
                    .then(|| Lift::new(Cell::new(Some(place.center()))));
                if let Some(arrival) = arrival {
                    self.landing.set(Some(Arrival {
                        since: Some(started),
                        ..arrival
                    }));
                }
                let others = match in_list {
                    Some(_) => {
                        let lifts = self.list.read(cx).landing_lifts();
                        lifts.into_iter().map(envelope).collect()
                    }
                    None => Vec::new(),
                };
                self.returning = None;
                self.start_flight(
                    Flight {
                        from: place,
                        in_list,
                        others,
                        to: Drawer::Mail(to),
                        cargo: Cargo::Envelope,
                        started,
                        direction: Direction::Back,
                        nowhere,
                    },
                    cx,
                );
            }
            None => window.request_animation_frame(),
        }
    }

    /// What the flight to `drawer` aims at: it if it's showing, or the tab it's under; else the ⋮
    /// button.
    pub(super) fn anchor_for(&self, drawer: Drawer) -> Anchor {
        let anchors = self.anchors.borrow();
        [Anchor::Drawer(drawer), Anchor::Tab(drawer.tab())]
            .into_iter()
            .find(|anchor| anchors.contains_key(anchor))
            .unwrap_or(Anchor::More)
    }

    /// The flight on, at `now`: where the envelope is, and how big the tab swallowing it is, from
    /// where the tabs were last drawn. Over, it's gone from the next frame on.
    pub(super) fn flight_frame(&mut self, now: Instant, window: &mut Window) -> InFlight {
        let Some(flight) = &self.flight else {
            return InFlight::default();
        };
        let anchor = self.anchor_for(flight.to);
        let target = self.anchors.borrow().get(&anchor).copied();
        let to = target.map_or_else(
            || {
                point(
                    window.viewport_size().width / 2.,
                    px(ui::TOOLBAR_HEIGHT / 2.),
                )
            },
            |bounds| bounds.center(),
        );
        // Back out of a drawer coming up for it: nothing till it's up.
        let waiting = now < flight.started;
        let back = flight.direction == Direction::Back;
        let frame = flight.frame(to, now).filter(|_| !waiting);
        let drawn = InFlight {
            frame,
            others: frame.map_or_else(Vec::new, |lead| flight.gathering(lead, now)),
            under: back && self.landing.get().is_some(),
            gulp: (flight.gulp(now).filter(|_| !waiting))
                .zip(target)
                .map(|(scale, bounds)| (anchor, scale, bounds)),
        };
        if flight.is_over(now) {
            // Landed: the message it flew back to shows.
            if back {
                self.landing.set(None);
            }
            self.flight = None;
        } else {
            window.request_animation_frame();
        }
        drawn
    }

    /// Gone on from a message sorted, at `now`: how far down the next page still is, sliding up
    /// into its place, and how much of the one left shows, fading out over it. Over once it's
    /// there, or once the page is another.
    pub(super) fn going_on(
        &mut self,
        now: Instant,
        window: &mut Window,
    ) -> (Option<f32>, Option<(f32, Entity<EmailView>)>) {
        let Some(went_on) = &self.went_on else {
            return (None, None);
        };
        let t = flight::elapsed(went_on.at, now);
        let still = match (&self.page, &went_on.to) {
            (Page::Email(view), Some(to)) => view == to,
            (Page::List, None) => true,
            _ => false,
        };
        let rising = flight::rising(t).filter(|_| still);
        let left = flight::fading(t)
            .filter(|_| still)
            .zip(went_on.left.clone());
        if rising.is_none() && left.is_none() {
            self.went_on = None;
        } else {
            window.request_animation_frame();
        }
        (rising, left)
    }
}
