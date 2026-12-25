//! The bubble a question is in (`references/questions.html`, Bubble, by what it's about; dimmed
//! around it): beside what it's about, as it's drawn on the page, its tail pointing at it, and the
//! page dimmed but for it. Where each thing a question can be about is drawn is noted as it's
//! painted (`mark`), for each window; a question forgets its window's as it opens (`forget`), so
//! it goes by where they're drawn from then on.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{
    Bounds, Hsla, IntoElement, PathBuilder, Pixels, Point, Size, Styled, WindowId, canvas, point,
    px,
};

use crate::store::{ContactId, EmailId};
use crate::ui;

/// The bubble, across; the room between it and what it's about, and between it and the window's
/// edges.
pub const WIDTH: f32 = 372.;
const GAP: f32 = 14.;
const EDGE: f32 = 14.;
/// Its tail: half as wide as it is at the bubble's edge, and how far it reaches out of it.
const TAIL_HALF: f32 = 9.5;
const TAIL: f32 = 9.;
/// How close the tail comes to the bubble's ends (its corners are round).
const TAIL_IN: f32 = 22.;
/// The room around what it's about that isn't dimmed, and its corners (but a pill's).
const SPOT_PAD: f32 = 6.;
const SPOT_RADIUS: f32 = 14.;

/// What a question's about, as it's drawn on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum About {
    /// The thread's subject, over its sheets or in the toolbar.
    Subject,
    /// Who wrote a message, in the margin beside its sheet (⇧N, `x`, `e` on it).
    Sender(EmailId),
    /// A message's row in a list, the selected one.
    Row(EmailId),
    /// The bar saying how many rows (or contacts) are marked.
    Marks,
    /// A contact: their card on their page, or on the index.
    Contact(ContactId),
    /// A button that was clicked: the Trash's and Spam's delete all, a thread's, Connect.
    Button(&'static str),
}

/// Which side of what it's about the bubble is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Above,
    Below,
    Right,
}

impl About {
    /// Where the bubble goes if there's room: right of who wrote a message (over its sheet),
    /// under the subject, a row or a card, over the marks' bar and a button (at the page's foot,
    /// or near it).
    fn side(self) -> Side {
        match self {
            About::Sender(_) => Side::Right,
            About::Subject | About::Row(_) | About::Contact(_) => Side::Below,
            About::Marks | About::Button(_) => Side::Above,
        }
    }

    /// A pill: the room left lit around it is round at its ends too.
    fn round(self) -> bool {
        matches!(self, About::Marks | About::Button(_))
    }

    /// As the log says it: `question points at the sender of email 7`.
    pub fn describe(self) -> String {
        match self {
            About::Subject => "the subject".to_string(),
            About::Sender(id) => format!("the sender of email {id}"),
            About::Row(id) => format!("the row of email {id}"),
            About::Marks => "the marks".to_string(),
            About::Contact(id) => format!("contact {}", id.0),
            About::Button(id) => format!("the {id} button"),
        }
    }
}

thread_local! {
    static DRAWN: RefCell<HashMap<(WindowId, About), Bounds<Pixels>>> = RefCell::default();
}

/// Notes where what it's in is drawn, as `about` (it's put in it, absolutely, its size).
pub fn mark(about: About) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            let window = window.window_handle().window_id();
            DRAWN.with(|drawn| drawn.borrow_mut().insert((window, about), bounds));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Forgets where things were drawn in `window`: what's drawn from here on is where it is now
/// (what isn't drawn again isn't on the page).
pub fn forget(window: WindowId) {
    DRAWN.with(|drawn| drawn.borrow_mut().retain(|(of, _), _| *of != window));
}

/// What a question's about, found on the page, and where it's drawn.
pub type Spot = (About, Bounds<Pixels>);

/// The first of `about` drawn in `window` with its middle on `page`, and where. The subject may be
/// over it, in the toolbar: it's only marked where it shows.
pub fn find(window: WindowId, about: &[About], page: Bounds<Pixels>) -> Option<Spot> {
    DRAWN.with(|drawn| {
        let drawn = drawn.borrow();
        about.iter().find_map(|&about| {
            let bounds = *drawn.get(&(window, about))?;
            (about == About::Subject || page.contains(&bounds.center())).then_some((about, bounds))
        })
    })
}

/// Where the bubble goes, `bubble` big, in a window `window` big: its top left corner, and its
/// tail (which side of the bubble it's on, as the bubble is of what it's about, and how far along
/// that edge it is), or none, in the middle of the window, about nothing found on the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub origin: Point<Pixels>,
    pub tail: Option<(Side, f32)>,
}

impl Placed {
    /// Beside `about`, drawn at `at`: on its side, or the other if there's no room there; with
    /// none on either (a tall one, with a lot to pick, in a small window), in the middle.
    pub fn beside(
        about: About,
        at: Bounds<Pixels>,
        bubble: Size<Pixels>,
        window: Size<Pixels>,
    ) -> Self {
        let f = f32::from;
        let (width, height) = (f(window.width), f(window.height));
        let (bubble_width, bubble_height) = (f(bubble.width), f(bubble.height));
        let (top, right, bottom) = (f(at.top()), f(at.right()), f(at.bottom()));
        let middle = f(at.center().x);
        // Under the subject in the toolbar, close to the page's top: just room for its tail.
        let page_top = match about {
            About::Subject => ui::TOOLBAR_HEIGHT + TAIL + 1.,
            _ => ui::TOOLBAR_HEIGHT + EDGE,
        };
        let side = match about.side() {
            Side::Above if top - GAP - bubble_height < page_top => Side::Below,
            Side::Below if bottom + GAP + bubble_height > height - EDGE => Side::Above,
            Side::Right if right + GAP + bubble_width > width - EDGE => Side::Below,
            side => side,
        };
        let clamp = |value: f32, low: f32, high: f32| value.min(high).max(low);
        let (x, y, along) = match side {
            Side::Above | Side::Below => {
                let x = clamp(
                    middle - bubble_width / 2.,
                    EDGE,
                    width - EDGE - bubble_width,
                );
                let y = match side {
                    Side::Above => top - GAP - bubble_height,
                    _ => (bottom + GAP).max(page_top),
                };
                (x, y, clamp(middle - x, TAIL_IN, bubble_width - TAIL_IN))
            }
            Side::Right => {
                let x = right + GAP;
                let y = clamp(top + 6., page_top, height - EDGE - bubble_height);
                // At who wrote it: at their picture, at its top.
                let aim = match about {
                    About::Sender(_) => top + crate::margin::PICTURE / 2.,
                    _ => f(at.center().y),
                };
                (
                    x,
                    y,
                    clamp(aim - y, TAIL_IN - 2., bubble_height - TAIL_IN + 2.),
                )
            }
        };
        if y < page_top || y + bubble_height > height - EDGE {
            return Self::middle(bubble, window);
        }
        Placed {
            origin: point(px(x), px(y)),
            tail: Some((side, along)),
        }
    }

    /// In the middle of the window, a little above it, about nothing found on the page.
    pub fn middle(bubble: Size<Pixels>, window: Size<Pixels>) -> Self {
        let x = (window.width - bubble.width) / 2.;
        let y = ((window.height - bubble.height) / 2. - px(40.)).max(px(ui::TOOLBAR_HEIGHT));
        Placed {
            origin: point(x, y),
            tail: None,
        }
    }
}

/// The bubble's tail, `color`, on its `side`'s edge (the side the bubble is on of what it's
/// about: its tail on the other), `along` that edge from its start, its tip a little round.
pub fn tail(side: Side, along: f32, color: Hsla) -> impl IntoElement {
    let tail = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (left, top) = (bounds.left(), bounds.top());
            let (right, bottom) = (bounds.right(), bounds.bottom());
            let middle = bounds.center();
            // Its base, in the bubble's edge (a point into it), and its tip.
            let (one, other, tip) = match side {
                Side::Above => (point(left, top), point(right, top), point(middle.x, bottom)),
                Side::Below => (
                    point(left, bottom),
                    point(right, bottom),
                    point(middle.x, top),
                ),
                Side::Right => (
                    point(right, top),
                    point(right, bottom),
                    point(left, middle.y),
                ),
            };
            let toward = |from: Point<Pixels>, part: f32| {
                point(
                    from.x + (tip.x - from.x) * part,
                    from.y + (tip.y - from.y) * part,
                )
            };
            let mut path = PathBuilder::fill();
            path.move_to(one);
            path.line_to(toward(one, 0.8));
            path.curve_to(toward(other, 0.8), tip);
            path.line_to(other);
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .absolute();
    let (half, long) = (TAIL_HALF, TAIL + 1.);
    match side {
        Side::Above => tail
            .left(px(along - half))
            .bottom(px(-TAIL))
            .w(px(2. * half))
            .h(px(long)),
        Side::Below => tail
            .left(px(along - half))
            .top(px(-TAIL))
            .w(px(2. * half))
            .h(px(long)),
        Side::Right => tail
            .top(px(along - half))
            .left(px(-TAIL))
            .w(px(long))
            .h(px(2. * half)),
    }
}

/// The page dimmed in `color`, but for what the question's about (`spot`: where it's drawn, and
/// what it is), a little room around it left lit.
pub fn dim(spot: Option<Spot>, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let mut path = PathBuilder::fill();
            rounded(&mut path, bounds, px(0.));
            // A hole, as the fill goes by even and odd: what of it is on the page. Off it (the
            // subject in the toolbar, which isn't dimmed), it would be filled instead.
            let hole = spot.map(|(about, at)| (about, at.dilate(px(SPOT_PAD)).intersect(&bounds)));
            if let Some((about, hole)) = hole.filter(|(_, hole)| !hole.is_empty()) {
                let short = hole.size.width.min(hole.size.height) / 2.;
                let radius = match about.round() {
                    true => short,
                    false => px(SPOT_RADIUS).min(short),
                };
                rounded(&mut path, hole, radius);
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A rectangle with round corners, `radius`, onto `path`.
fn rounded(path: &mut PathBuilder, bounds: Bounds<Pixels>, radius: Pixels) {
    let (left, top) = (bounds.left(), bounds.top());
    let (right, bottom) = (bounds.right(), bounds.bottom());
    let radii = point(radius, radius);
    let corner = |path: &mut PathBuilder, to: Point<Pixels>| {
        if radius > px(0.) {
            path.arc_to(radii, px(0.), false, true, to);
        } else {
            path.line_to(to);
        }
    };
    path.move_to(point(left + radius, top));
    path.line_to(point(right - radius, top));
    corner(path, point(right, top + radius));
    path.line_to(point(right, bottom - radius));
    corner(path, point(right - radius, bottom));
    path.line_to(point(left + radius, bottom));
    corner(path, point(left, bottom - radius));
    path.line_to(point(left, top + radius));
    corner(path, point(left + radius, top));
    path.close();
}

/// `size` as gpui has it, for the tests.
#[cfg(test)]
fn sized(width: f32, height: f32) -> Size<Pixels> {
    gpui::size(px(width), px(height))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(left: f32, top: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(left), px(top)), sized(width, height))
    }

    #[test]
    fn a_bubble_goes_on_its_side_of_what_it_s_about_or_the_other_without_room() {
        let window = sized(1280., 900.);
        let bubble = sized(WIDTH, 170.);
        // Over a button near the page's foot, its tail at the button's middle.
        let button = at(540., 700., 200., 36.);
        let placed = Placed::beside(About::Button("empty-trash"), button, bubble, window);
        assert_eq!(placed.origin, point(px(454.), px(700. - GAP - 170.)));
        assert_eq!(placed.tail, Some((Side::Above, 186.)));
        // A button near the top: under it.
        let high = at(540., 80., 200., 36.);
        let placed = Placed::beside(About::Button("connect"), high, bubble, window);
        assert_eq!(placed.tail.map(|(side, _)| side), Some(Side::Below));
        assert_eq!(placed.origin.y, px(80. + 36. + GAP));
        // Right of who wrote a message, the tail at their picture, the bubble kept in the window.
        let sender = at(30., 120., 170., 100.);
        let placed = Placed::beside(About::Sender(EmailId(7)), sender, bubble, window);
        assert_eq!(placed.origin, point(px(200. + GAP), px(126.)));
        assert_eq!(placed.tail, Some((Side::Right, 120. + 26. - 126.)));
        // Too tall for over it or under it: in the middle, pointing at nothing.
        let tall = sized(WIDTH, 600.);
        let placed = Placed::beside(About::Marks, at(540., 500., 200., 36.), tall, window);
        assert_eq!(placed, Placed::middle(tall, window));
        // Under the subject, on the page; in the toolbar, at the top of the page.
        let subject = at(480., 77., 320., 40.);
        let placed = Placed::beside(About::Subject, subject, bubble, window);
        assert_eq!(placed.origin, point(px(454.), px(117. + GAP)));
        let up = at(540., 17., 200., 22.);
        let placed = Placed::beside(About::Subject, up, bubble, window);
        assert_eq!(
            placed.origin,
            point(px(454.), px(ui::TOOLBAR_HEIGHT + TAIL + 1.))
        );
        assert_eq!(placed.tail, Some((Side::Below, 186.)));
        // A row at the right edge: the bubble stays in the window, its tail as far as it goes.
        let row = at(1100., 300., 170., 60.);
        let placed = Placed::beside(About::Row(EmailId(7)), row, bubble, window);
        assert_eq!(placed.origin.x, px(1280. - EDGE - WIDTH));
        assert_eq!(
            placed.tail,
            Some((Side::Below, 1185. - (1280. - EDGE - WIDTH)))
        );
    }
}
