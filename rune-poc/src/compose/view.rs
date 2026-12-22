//! The compose sheet as it's drawn, and what's over it: a field's suggestions, a misspelled
//! word's menu, a link's popup, the band's menus and the question before a draft goes.

use rune::{
    Align, ClipboardContent, Cursor, Cx, El, InputPress, KeyEvent, PillStyle, PointerPress,
    RichStyle, Side, TextDecoration, TextEdit, Tx, col, el, row, text, text_input,
};

use crate::icons;
use crate::look::{
    self, BODY_LINE, BODY_SIZE, Ink, SHEET_PADDING, alpha, glyph, menu_row, popover, round_button,
    style, words,
};
use crate::recipients::{self, Kind};
use crate::theme::Theme;
use crate::{State, compose};

use super::band::{self, with};
use super::{Compose, Field, size_words};

/// A text field on one of the message's fields, with what every one has.
fn input(c: &Compose, field: Field, font: rune::TextStyle, t: &Theme, ink: &Ink) -> El {
    let empty = TextEdit::default();
    let edit = c.edit(field).unwrap_or(&empty);
    text_input(edit, font)
        .key(field.key())
        .on_edit_opt(move |s: &mut State| s.compose.as_mut()?.edit_mut(field))
        .color(t.text)
        .caret(t.accent, ink.selection)
        .no_focus_ring()
        .on_input_change(move |s: &mut State, tx: &mut Tx| {
            let cause = tx.input_cause();
            if let Some(c) = s.compose.as_mut() {
                c.changed(field, cause, &s.spelling);
                c.keep(tx);
            }
        })
        .on_input_selection(with(move |c, _| c.moved(field)))
        .on_input_key(move |s: &mut State, event: &KeyEvent, tx| {
            compose::field_key(s, field, event, tx)
        })
        .on_input_paste(|s: &mut State, content: &ClipboardContent, tx| {
            compose::paste(s, content, tx)
        })
        .on_focus_change(move |s: &mut State, focused, _| {
            if let Some(c) = s.compose.as_mut() {
                c.focus_changed(field, focused);
            }
        })
}

/// A wavy line under each misspelled word, and its menu on a right click.
fn spellchecked(input: El, c: &Compose, field: Field, ink: &Ink) -> El {
    let marks = (c.marked(field).into_iter()).map(|word| {
        TextDecoration::underline(word)
            .wavy()
            .color(ink.misspelling)
    });
    input
        .text_decorations(marks)
        .without_field_menu()
        .on_secondary_press(move |_: &mut State, at: PointerPress, tx: &mut Tx| {
            tx.text_offset_at(field.key(), at.x, at.y, move |s: &mut State, offset, tx| {
                let (Some(c), Some(offset)) = (s.compose.as_mut(), offset) else {
                    return;
                };
                let marked = c.marked(field).into_iter();
                let word = { marked }.find(|word| word.start <= offset && offset <= word.end);
                if let Some(word) = word {
                    c.open_menu(field, word, &s.spelling, tx);
                }
            });
        })
}

fn label(says: &str, t: &Theme) -> El {
    words(says, 14., 400., t.secondary).w(68.)
}

fn field_row(says: &str, field: Field, input: El, t: &Theme) -> El {
    row()
        .key(format!("{}-row", field.key()))
        .gap(12.)
        .py(8.)
        .items_center()
        .border_sides([0., 0., 1., 0.], t.separator)
        .child(label(says, t))
        .child(input.grow(1.).min_w(0.))
}

/// To, Cc or Bcc: its recipients as pills in its text.
fn address_row(c: &Compose, says: &str, field: Field, t: &Theme, ink: &Ink) -> El {
    let edit = c.edit(field).expect("a field of addresses");
    let selected = {
        let (from, to) = edit.range();
        (edit.pills().find(|(pill, _)| *pill == (from..to))).map(|(_, id)| id.to_string())
    };
    let (t2, ink2) = (*t, *ink);
    let pill = move |id: &str| {
        let kind = recipients::label(&recipients::of_id(id)).0;
        let on = selected.as_deref() == Some(id);
        let (bg, fg) = match (kind, on) {
            (Kind::Invalid | Kind::Blocked, _) => (ink2.danger_background, t2.danger),
            (Kind::Contact, false) => (ink2.pill, ink2.pill_text),
            (Kind::Unknown, false) => (t2.hover, t2.text),
            (_, true) => (t2.accent, ink2.accent_text),
        };
        let look = PillStyle::default()
            .bg(bg)
            .fg(fg)
            .radius(13.)
            .pad_x(10.)
            .margin_x(3.);
        match kind {
            Kind::Blocked => look.icon(&icons::BAN),
            _ => look,
        }
    };
    // What isn't an address has a wavy line under it too.
    let invalid = (edit.pills())
        .filter(|(_, id)| recipients::label(&recipients::of_id(id)).0 == Kind::Invalid)
        .map(|(range, _)| TextDecoration::underline(range).wavy().color(t.danger));
    let field_style = rune::TextStyle {
        line_height: 32.,
        ..style(16., 400.)
    };
    let input = input(c, field, field_style, t, ink)
        .label(says)
        .pill_style(pill)
        .text_decorations(invalid)
        .without_field_menu()
        .on_pill_press(
            move |s: &mut State, id: &str, _: PointerPress, tx: &mut Tx| {
                let Some(c) = s.compose.as_mut() else {
                    return false;
                };
                if tx.press_clicks() >= 2 {
                    c.edit_pill(field, id);
                } else if let Some(edit) = c.edit_mut(field) {
                    let pill = edit
                        .pills()
                        .find(|(_, each)| *each == id)
                        .map(|(range, _)| range);
                    if let Some(pill) = pill {
                        edit.set_selection(pill.start, pill.end);
                    }
                }
                tx.focus(field.key(), false);
                true
            },
        );
    let mut line = field_row(says, field, input, t);
    if field == Field::To {
        let copies = [
            (Field::Cc, "Cc", "A copy", "⌥⌘C"),
            (Field::Bcc, "Bcc", "A blind copy", "⌥⌘B"),
        ];
        for (copy, says, tip, chord) in copies {
            if !c.shows(copy) {
                line = line.child(
                    row()
                        .key(format!("show-{}", copy.key()))
                        .h(28.)
                        .px(8.)
                        .radius(7.)
                        .center()
                        .cursor(Cursor::Pointer)
                        .role("button")
                        .label(says)
                        .focusable(false)
                        .preserve_focus_on_press(true)
                        .hover_fill(t.hover)
                        .help(tip)
                        .help_keys([chord])
                        .child(words(says, 14., 500., t.secondary))
                        .on_press(with(move |c, tx| compose::show_copy(c, copy, tx))),
                );
            }
        }
    }
    line
}

fn body_style() -> rune::TextStyle {
    rune::TextStyle {
        line_height: BODY_LINE,
        ..rune::TextStyle::new(BODY_SIZE, 400.)
    }
}

/// The text, or a reply's quote: a rich text field.
fn rich_text(c: &Compose, field: Field, t: &Theme, ink: &Ink) -> El {
    input(c, field, body_style(), t, ink)
        .rich_style(RichStyle {
            code_fg: Some(t.text),
            code_bg: t.hover,
            code_block_bg: t.hover,
            link: t.link,
            quote_bar: t.pill_line,
            marker: Some(t.secondary),
        })
        .return_inserts_newline(true)
        .w_full()
}

fn files(c: &Compose, t: &Theme, ink: &Ink) -> Option<El> {
    let notice = c.files_notice.clone().or_else(|| c.files_refusal());
    if c.files.is_empty() && !c.dropping && notice.is_none() {
        return None;
    }
    let count = match c.files.len() {
        0 => "Attachments".to_string(),
        1 => "1 attachment".to_string(),
        count => format!("{count} attachments"),
    };
    let head = row()
        .gap(6.)
        .items_center()
        .child(glyph(&icons::PAPERCLIP, 15., t.secondary))
        .child(words(count, 13., 600., t.secondary));
    let rows = c.files.iter().map(|file| {
        let id = file.id;
        row()
            .key(format!("file-{id}"))
            .gap(12.)
            .py(6.)
            .items_center()
            .child(glyph(&icons::FILE, 20., t.icon))
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .child(words(&*file.name, 14., 500., t.text).truncate())
                    .child(words(size_words(file.size), 12., 400., t.secondary)),
            )
            .child(
                round_button("remove-file", &icons::X, false, t, ink)
                    .label(format!("Remove {}", file.name))
                    .preserve_focus_on_press(true)
                    .on_press(with(move |c, tx| c.remove_file(id, tx))),
            )
    });
    let slot = c.dropping.then(|| {
        el().key("drop-slot")
            .h(52.)
            .center()
            .radius(8.)
            .fill(alpha(t.accent, 0.07))
            .border(1.5, t.accent)
            .child(words("Drop to attach", 14., 500., t.accent))
    });
    Some(
        col()
            .key("files")
            .mt(24.)
            .padding(14.)
            .gap(4.)
            .radius(10.)
            .border(1., if c.dropping { t.accent } else { t.border })
            .child(head)
            .children(rows)
            .children(slot)
            .children(notice.map(|why| words(why, 13., 400., t.danger).wrap())),
    )
}

/// The sheet, from the recipients to the band.
pub fn sheet(c: &Compose, t: &Theme, ink: &Ink) -> El {
    let signature = compose::signature(c.language).lines().map(|line| {
        let line = if line.is_empty() { " " } else { line };
        text(line).font(body_style()).color(ink.signature)
    });
    let subject = spellchecked(
        input(c, Field::Subject, style(16., 400.), t, ink)
            .single_line()
            .label("Subject"),
        c,
        Field::Subject,
        ink,
    );
    let body = spellchecked(rich_text(c, Field::Body, t, ink), c, Field::Body, ink)
        .label("Message")
        .min_h(BODY_LINE * 5.)
        .on_input_press(|s: &mut State, press: &InputPress, _: &mut Tx| {
            if let (Some(c), Some(at), 1) =
                (s.compose.as_mut(), press.glyph_offset(), press.clicks())
            {
                c.clicked_text(at);
            }
            false
        });
    let mut sheet = col()
        .key("sheet")
        .w_full()
        .px(SHEET_PADDING)
        .pt(18.)
        .fill(t.sheet)
        .cursor(Cursor::Text)
        .focusable(false)
        // A click on the sheet away from the fields goes to the end of the text.
        .on_press(with(|c, tx| {
            c.body.set_caret(c.body.text.len());
            tx.focus("body", false);
        }))
        .on_drop_files(with_files)
        .on_drop_hover(|s: &mut State, over, _| {
            if let Some(c) = s.compose.as_mut() {
                c.dropping = over;
            }
        })
        .child(address_row(c, "To", Field::To, t, ink))
        .children(
            (c.error.clone()).map(|why| words(why, 13., 400., t.danger).key("error").wrap().py(6.)),
        );
    for (field, says) in [(Field::Cc, "Cc"), (Field::Bcc, "Bcc")] {
        if c.shows(field) {
            sheet = sheet.child(address_row(c, says, field, t, ink));
        }
    }
    sheet = sheet
        .child(field_row("Subject", Field::Subject, subject, t))
        .child(body.mt(22.))
        .child(col().key("signature").mt(18.).children(signature));
    if c.quote.is_some() {
        let says = if c.quote_shown {
            "Hide the quote"
        } else {
            "Show the quote"
        };
        let button = round_button(
            "quote-button",
            &icons::ELLIPSIS_VERTICAL,
            c.quote_shown,
            t,
            ink,
        )
        .label(says)
        .help(says)
        .help_keys(["⌃Q"])
        .preserve_focus_on_press(true)
        .on_press(with(compose::toggle_quote));
        sheet = sheet.child(row().mt(14.).child(button));
    }
    if c.shows(Field::Quote) {
        let quote = rich_text(c, Field::Quote, t, ink).label("Quote").pl(14.);
        sheet = sheet.child(
            row()
                .mt(10.)
                .border_sides([0., 0., 0., 2.], t.pill_line)
                .child(quote.grow(1.).min_w(0.)),
        );
    }
    let sheet = sheet
        .children(files(c, t, ink))
        .child(band::band(c, t, ink));
    t.sheet_shadow(sheet)
}

fn with_files(s: &mut State, paths: &[std::path::PathBuf], tx: &mut Tx) {
    if let Some(c) = s.compose.as_mut() {
        c.attach(paths, tx);
    }
}

/// What's open over the sheet.
pub fn overlays(c: &Compose, t: &Theme, ink: &Ink, cx: &mut Cx<State>) -> Vec<El> {
    let mut over = Vec::new();
    over.extend(suggestions(c, t, cx));
    over.extend(spelling_menu(c, t, cx));
    over.extend(link_popup(c, t, ink, cx));
    over.extend(band::menu(c, t));
    if c.asking {
        let panel = look::panel(t)
            .key("discard-question")
            .padding(14.)
            .gap(12.)
            .child(words("Discard this draft?", 15., 600., t.text))
            .child(
                row()
                    .gap(8.)
                    .justify_end()
                    .child(
                        look::button("keep", t.tab_pill, t.hover, t)
                            .child(words("Keep it", 14., 500., t.text))
                            .on_press(with(|c, _| c.asking = false)),
                    )
                    .child(
                        look::button("confirm-discard", t.danger, t.danger, t)
                            .child(words("Discard", 14., 500., t.sheet))
                            .on_press(|s: &mut State, tx: &mut Tx| s.discard(tx)),
                    ),
            )
            .anchored("discard", Side::Top, Align::End, 8.);
        over.push(popover(panel, with(|c, _| c.asking = false)));
    }
    if let Some((says, _)) = c.notice {
        over.push(
            row()
                .key("notice")
                .pin(Some(0.), None, Some(0.), Some(90.))
                .justify_center()
                .inert()
                .child(
                    look::panel(t)
                        .px(14.)
                        .py(8.)
                        .child(words(says, 14., 500., t.text)),
                ),
        );
    }
    over
}

/// Under the line being typed, with the cursor staying in it.
fn suggestions(c: &Compose, t: &Theme, cx: &mut Cx<State>) -> Option<El> {
    let suggesting = c.suggesting.as_ref()?;
    let caret = cx.caret(suggesting.field.key())?;
    let rows = suggesting.items.iter().enumerate().map(|(at, item)| {
        menu_row(
            format!("suggestion-{at}"),
            suggesting.selected == Some(at),
            t,
        )
        .child(words(&*item.name, 14., 500., t.text))
        .child(words(&*item.email, 14., 400., t.secondary))
        .label(item.header())
        .on_press(with(move |c, _| c.pick_suggestion(at)))
    });
    let panel = look::panel(t)
        .key("suggestions")
        .min_w(280.)
        .preserve_focus_on_press(true)
        .children(rows)
        .anchored_rect(caret, Side::Bottom, Align::Start, 8.);
    Some(popover(panel, with(|c, _| c.suggesting = None)))
}

/// A misspelled word's suggestions (1 to 9), Learn and Ignore, under it.
fn spelling_menu(c: &Compose, t: &Theme, cx: &mut Cx<State>) -> Option<El> {
    let menu = c.menu.as_ref()?;
    let word = cx
        .field_selection_rects(menu.field.key())
        .into_iter()
        .next()?;
    let key_row = |key: String, says: &str, chord: String| {
        menu_row(key, false, t)
            .child(words(says, 14., 400., t.text))
            .child(el().grow(1.))
            .child(words(chord, 12., 400., t.secondary))
            .label(says)
    };
    let rows = menu.suggestions.iter().enumerate().map(|(at, word)| {
        key_row(format!("spelling-{at}"), word, (at + 1).to_string()).on_press(
            move |s: &mut State, tx: &mut Tx| {
                if let Some(c) = s.compose.as_mut() {
                    c.pick_spelling(at, &s.spelling, tx);
                }
            },
        )
    });
    let none = (menu.suggestions.is_empty()).then(|| {
        words("No suggestions", 14., 400., t.secondary)
            .px(9.)
            .py(5.)
    });
    let teach = |key: &str, says: &str, chord: &str, learn: bool| {
        key_row(key.into(), says, chord.into()).on_press(move |s: &mut State, tx: &mut Tx| {
            if let Some(c) = s.compose.as_mut() {
                c.teach(learn, &mut s.spelling, tx);
            }
        })
    };
    let panel = look::panel(t)
        .key("spelling-menu")
        .min_w(210.)
        .preserve_focus_on_press(true)
        .children(rows)
        .children(none)
        .child(el().h(1.).my(4.).fill(t.separator))
        .child(teach("learn", "Learn Spelling", "L", true))
        .child(teach("ignore", "Ignore Spelling", "I", false))
        .anchored_rect(word, Side::Bottom, Align::Start, 5.);
    Some(popover(panel, with(|c, _| c.menu = None)))
}

/// A link's URL, under its words.
fn link_popup(c: &Compose, t: &Theme, ink: &Ink, cx: &mut Cx<State>) -> Option<El> {
    let link = c.link.as_ref()?;
    // Where the words are: Rune says only for the field with the cursor, so it's kept from
    // before the popup's own field takes it.
    if let Some(at) = cx
        .field_selection_bounds("body")
        .or_else(|| cx.caret("body"))
    {
        link.at.set(Some(at));
    }
    let at = link.at.get()?;
    let field = text_input(&link.input, style(14., 400.))
        .key("link")
        .single_line()
        .on_edit_opt(|s: &mut State| Some(&mut s.compose.as_mut()?.link.as_mut()?.input))
        .color(t.text)
        .caret(t.accent, ink.selection)
        .placeholder("example.com", t.placeholder)
        .label("Link's URL")
        .no_focus_ring()
        .on_input_change(with(|c, _| {
            if let Some(link) = c.link.as_mut() {
                link.refused = false;
            }
        }))
        .on_submit(with(|c, tx| c.commit_link(tx)));
    let mut line = row()
        .items_center()
        .gap(8.)
        .pl(9.)
        .child(glyph(&icons::LINK, 15., t.icon))
        .child(field.grow(1.).min_w(0.));
    if link.url.is_some() {
        line = line.child(
            round_button("unlink", &icons::X, false, t, ink)
                .label("Take the link off")
                .on_press(with(|c, tx| c.set_link(None, tx))),
        );
    }
    let refused = (link.refused).then(|| {
        words("That's not a URL.", 13., 400., t.danger)
            .key("refused")
            .px(9.)
            .pb(5.)
    });
    let panel = look::panel(t)
        .key("link-popup")
        .w(360.)
        .child(line.min_h(36.))
        .children(refused)
        .anchored_rect(at, Side::Bottom, Align::Start, 6.);
    Some(popover(panel, with(|c, _| c.link = None)))
}
