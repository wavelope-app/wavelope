//! The pages: a drawer's list, a message open, the one being written; with the drawers along the
//! bottom and the envelope flying to them.

use rune::{Cursor, Cx, El, Icon, ScrollSpec, Transition, Tx, col, el, row, text_input};

use crate::compose::view as compose_view;
use crate::flight::{self, Direction};
use crate::fold::{self, Corner};
use crate::look::{
    self, BODY_LINE, BODY_SIZE, Ink, SHEET_PADDING, SHEET_WIDTH, alpha, glyph, words,
};
use crate::mail::{Drawer, Email};
use crate::theme::Theme;
use crate::{Page, State, compose};

/// A folded corner on a list's row, and on a message's page (`src/fold.rs`).
const ROW_CORNER: f32 = 20.;
const PAGE_CORNER: f32 = 30.;
/// Every row is as tall.
const ROW: f32 = 74.;
const ROW_GAP: f32 = 10.;

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let (t, ink) = (Theme::get(dark), Ink::get(dark));
    let (_, height) = cx.window_size();
    let page = match s.page {
        Page::List(drawer) => list(s, drawer, &t, cx),
        Page::Message(id) => message(s, id, height, &t, &ink),
        Page::Compose => writing(s, &t, &ink),
    };
    let mut root = el()
        .key("root")
        .w_full()
        .h_full()
        .fill(t.background)
        .child(page)
        .child(motion_preference(cx.is_reduced_motion()));
    if s.page != Page::Compose {
        root = root.child(drawers(s, &t));
    }
    root = root.children(flying(s, &t, cx));
    if let Some(c) = &s.compose {
        root = root
            .children(compose_view::overlays(c, &t, &ink, cx))
            .on_key_preview(|s: &mut State, event, tx| compose::key(s, event, tx));
    }
    root
}

/// Keeps Reduce Motion in the state, for what the app moves itself.
fn motion_preference(still: bool) -> El {
    el().key(if still {
        "motion-reduced"
    } else {
        "motion-full"
    })
    .on_mount(move |s: &mut State, _: &mut Tx| s.still = still)
    .a11y_hidden()
}

fn page(key: String, content: El) -> El {
    col()
        .key(key)
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .scroll(ScrollSpec::default())
        .transition(Transition::none())
        .child(
            row()
                .px(24.)
                .pt(28.)
                .pb(24.)
                .justify_center()
                .child(content.grow(1.).max_w(SHEET_WIDTH).min_w(0.)),
        )
}

fn writing(s: &State, t: &Theme, ink: &Ink) -> El {
    let Some(c) = &s.compose else { return el() };
    page(
        "compose-page".into(),
        compose_view::sheet(c, t, ink).drawn_rect_into(&s.sheet_at),
    )
}

// ---- A drawer's list ----

fn list(s: &State, drawer: Drawer, t: &Theme, cx: &mut Cx<State>) -> El {
    let mut rows = col()
        .key("list")
        .child(words(drawer.name(), 22., 700., t.heading).mb(14.));
    let away = s.flight.as_ref().filter(|f| f.in_list);
    let mut place = 0;
    for email in &s.mail {
        let flight = away.filter(|f| f.id == email.id);
        // Gone, its row's room is still closing up behind it.
        let leaving = flight.is_some_and(|f| {
            f.direction == Direction::Away && email.drawer != drawer && f.room(s.clock) > 0.
        });
        if email.drawer != drawer && !leaving {
            continue;
        }
        if let Some(flight) = flight {
            let key = format!("row-{}", email.id);
            if flight.from.get().is_none() {
                // Its row as last drawn; back, where it's opening again.
                flight
                    .from
                    .set(cx.window_layout(&key).map(|[x, y, w, _]| [x, y, w, ROW]));
            }
            let room = (ROW + ROW_GAP) * flight.room(s.clock);
            // Back in the list only once the envelope has grown into it: its room till then.
            let gone = card(s, email, false, t).opacity(0.).inert();
            rows = rows.child(
                el().key(key)
                    .h(room)
                    .clip_y()
                    .instant_changes()
                    .transition(Transition::none())
                    .child(gone.w_full()),
            );
        } else {
            let selected = place == s.selected && email.drawer == drawer;
            rows = rows.child(
                card(s, email, selected, t)
                    .key(format!("row-{}", email.id))
                    .mb(ROW_GAP)
                    .transition(Transition::none()),
            );
        }
        place += usize::from(email.drawer == drawer);
    }
    if place == 0 && away.is_none() {
        rows = rows.child(words("Nothing here.", 15., 400., t.secondary));
    }
    page(format!("list-{}", drawer.key()), rows.pb(70.))
}

/// A message's row: a sheet of its own, its corner folded while it's unread.
fn card(s: &State, email: &Email, selected: bool, t: &Theme) -> El {
    let id = email.id;
    let folding = s.folds.of(id, email.unread, s.clock);
    let content = row()
        .h(ROW)
        .px(18.)
        .gap(14.)
        .items_center()
        .child(el().size(8., 8.).radius(4.).fill(if selected {
            t.accent
        } else {
            alpha(t.accent, 0.)
        }))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(3.)
                .child(
                    row()
                        .gap(10.)
                        .child(words(email.from.short(), 15., 600., t.text))
                        .child(
                            words(&*email.subject, 15., 500., t.heading)
                                .truncate()
                                .min_w(0.),
                        ),
                )
                .child(words(email.preview(), 14., 400., t.secondary).truncate()),
        );
    fold::sheet(content, &[Corner::TopRight], ROW_CORNER, folding, t)
        .role("button")
        .label(format!("{}: {}", email.from.short(), email.subject))
        .focusable(false)
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut State, tx: &mut Tx| s.open(id, tx))
}

// ---- A message ----

fn message(s: &State, id: u32, height: f32, t: &Theme, ink: &Ink) -> El {
    let Some(email) = s.email(id) else {
        return el();
    };
    let body = rune::TextEdit::from_html(&email.html);
    let font = rune::TextStyle {
        line_height: BODY_LINE,
        ..rune::TextStyle::new(BODY_SIZE, 400.)
    };
    let content = col()
        .px(SHEET_PADDING)
        .pt(30.)
        .pb(34.)
        .gap(16.)
        .child(words(&*email.subject, 24., 700., t.text).wrap())
        .child(words(email.from.header(), 14., 400., t.secondary))
        .child(
            text_input(&body, font)
                .key("reading")
                .read_only(true)
                .color(t.text)
                .caret(t.accent, ink.selection)
                .rich_style(rune::RichStyle {
                    link: t.link,
                    quote_bar: t.pill_line,
                    marker: Some(t.secondary),
                    ..rune::RichStyle::default()
                })
                .no_focus_ring()
                .w_full(),
        )
        .child(
            row().child(
                look::button("reply", t.tab_pill, t.hover, t)
                    .child(words("Reply", 14., 500., t.text))
                    .label("Reply")
                    .on_press(move |s: &mut State, tx: &mut Tx| s.reply(id, tx)),
            ),
        );
    let folding = s.folds.of(id, email.unread, s.clock);
    let corners = &[Corner::TopRight, Corner::BottomLeft];
    let sheet = fold::sheet(content, corners, PAGE_CORNER, folding, t)
        .key("message-sheet")
        .drawn_rect_into(&s.sheet_at);
    // Gone on to from one just filed, it slides up into its place.
    let rising = s
        .flight
        .as_ref()
        .map_or(0., |flight| flight.rising(s.clock));
    page(format!("message-{id}"), sheet)
        .offset(0., rising * height)
        .instant_changes()
}

// ---- The drawers ----

fn drawers(s: &State, t: &Theme) -> El {
    let pills = Drawer::ALL.map(|drawer| {
        let icon: &'static Icon = drawer.icon();
        let open = s.page == Page::List(drawer);
        // It counts the envelope once it's in.
        let coming = s.flight.as_ref().is_some_and(|flight| {
            flight.to == drawer
                && flight.direction == Direction::Away
                && flight.away(s.clock).is_some()
        });
        let count = s.listed(drawer).len() - usize::from(coming);
        let gulp = s.flight.as_ref().filter(|flight| flight.to == drawer);
        let pill = row()
            .key(drawer.key())
            .h(40.)
            .px(14.)
            .gap(8.)
            .radius(20.)
            .items_center()
            .fill(if open { t.tab_pill } else { t.drawer_field })
            .focusable(false)
            .role("button")
            .label(format!("{}, {count}", drawer.name()))
            .cursor(Cursor::Pointer)
            .child(glyph(icon, 16., t.icon))
            .child(words(
                drawer.name(),
                14.,
                500.,
                if open { t.text } else { t.toolbar_text },
            ))
            .child(words(count.to_string(), 13., 600., t.secondary))
            .scale(gulp.map_or(1., |flight| flight.gulp(s.clock)))
            .instant_changes()
            .on_press(move |s: &mut State, _: &mut Tx| {
                s.page = Page::List(drawer);
                s.selected = 0;
                s.read_at = None;
            });
        if open {
            t.pill_shadow(pill)
        } else {
            t.ghost_shadow(pill)
        }
    });
    row()
        .key("drawers")
        .pin(Some(0.), None, Some(0.), Some(16.))
        .justify_center()
        .gap(8.)
        .children(pills)
}

/// The paper shrinking, or the envelope on its way.
fn flying(s: &State, t: &Theme, cx: &mut Cx<State>) -> Option<El> {
    let flight = s.flight.as_ref()?;
    if let Some([x, y, w, h]) = flight.from.get().filter(|_| !flight.in_list) {
        // As much of the sheet as the window shows.
        let (top, bottom) = (y.max(0.), (y + h).min(cx.window_size().1));
        flight.from.set(Some([x, top, w, (bottom - top).max(60.)]));
    }
    let [x, y, w, h] = cx
        .window_layout(flight.to.key())
        .unwrap_or([0., 0., 0., 0.]);
    let frame = flight.frame([x + w / 2., y + h / 2.], s.clock)?;
    let email = s.email(flight.id)?;
    let [_, _, width, height] = flight.from.get()?;
    let content = match flight.in_list {
        true => card(s, email, false, t),
        // An open sheet's words, much as they were on it.
        false => col()
            .padding(SHEET_PADDING)
            .gap(16.)
            .child(words(&*email.subject, 24., 700., t.text))
            .child(words(email.preview(), 19., 400., t.text).wrap()),
    };
    Some(flight::draw(frame, Some(content), [width, height], t))
}
