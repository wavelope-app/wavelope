//! The band at the sheet's foot, held at the page's bottom while the sheet runs past it: the
//! language, the formatting (live with the cursor in the text), the paperclip, the bin and Send.

use rune::{Align, El, Icon, Side, Tx, col, el, row};

use crate::icons;
use crate::look::{self, Ink, SHEET_PADDING, glyph, hairline, menu_row, round_button, words};
use crate::spelling::Language;
use crate::theme::Theme;
use crate::{State, compose};

use super::{BandMenu, Compose, Format};

type Button = (
    &'static str,
    Format,
    &'static Icon,
    &'static str,
    &'static str,
);

const STYLES: [Button; 4] = [
    ("bold", Format::Bold, &icons::BOLD, "Bold", "⌘B"),
    ("italic", Format::Italic, &icons::ITALIC, "Italic", "⌘I"),
    (
        "strike",
        Format::Strike,
        &icons::STRIKETHROUGH,
        "Strikethrough",
        "⇧⌘X",
    ),
    ("mono", Format::Mono, &icons::CODE, "Monospaced", "⌘E"),
];
const BLOCKS: [Button; 3] = [
    ("bullets", Format::Bullets, &icons::LIST, "Bullets", "⇧⌘8"),
    (
        "numbers",
        Format::Numbers,
        &icons::LIST_ORDERED,
        "Numbers",
        "⇧⌘7",
    ),
    (
        "quote-block",
        Format::Quote,
        &icons::TEXT_QUOTE,
        "Quote",
        "⇧⌘9",
    ),
];
const LINKS: [Button; 2] = [
    ("link-button", Format::Link, &icons::LINK, "Link", "⌘K"),
    (
        "plain",
        Format::Plain,
        &icons::REMOVE_FORMATTING,
        "Plain text",
        "⌘\\",
    ),
];
const HEADINGS: [(u8, &str, &str, f32); 4] = [
    (1, "Heading 1", "⌥⌘1", 22.),
    (2, "Heading 2", "⌥⌘2", 19.),
    (3, "Heading 3", "⌥⌘3", 16.5),
    (0, "Text", "⌥⌘0", 14.),
];

/// Runs `f` on the message being written.
pub fn with(f: impl Fn(&mut Compose, &mut Tx) + 'static) -> impl Fn(&mut State, &mut Tx) + 'static {
    move |s, tx| {
        if let Some(compose) = s.compose.as_mut() {
            f(compose, tx);
        }
    }
}

pub fn band(c: &Compose, t: &Theme, ink: &Ink) -> El {
    row()
        .key("band")
        .sticky_bottom(0.)
        .mx(-SHEET_PADDING)
        .mt(26.)
        .px(18.)
        .py(11.)
        .gap(6.)
        .items_center()
        .fill(t.drawer_field)
        .border_sides([1., 0., 0., 0.], t.separator)
        // A press on it leaves the cursor where it is.
        .preserve_focus_on_press(true)
        .on_press(|_: &mut State, _: &mut Tx| {})
        .focusable(false)
        .child(language(c, t))
        .child(hairline(t).mx(6.))
        .child(formatting(c, t, ink))
        .child(hairline(t).mx(6.))
        .child(
            round_button("attach", &icons::PAPERCLIP, false, t, ink)
                .label("Attach files")
                .help("Attach files")
                .help_keys(["⇧⌘A"])
                .on_press(|_: &mut State, tx: &mut Tx| compose::attach_files(tx)),
        )
        .child(el().grow(1.))
        .child(
            round_button("discard", &icons::TRASH_2, false, t, ink)
                .label("Discard")
                .help("Discard (⌘Z brings it back)")
                .help_keys(["⇧⌘⌫"])
                .on_press(|s: &mut State, tx: &mut Tx| s.ask_to_discard(tx)),
        )
        .child(
            look::primary_button("send", "Send", "⌘↩", t, ink)
                .ml(8.)
                .on_press(|s: &mut State, tx: &mut Tx| s.send(tx)),
        )
}

fn language(c: &Compose, t: &Theme) -> El {
    look::button("language", t.tab_pill, t.sheet, t)
        .px(12.)
        .gap(6.)
        .label(format!("Language: {}", c.language.label()))
        .help("The language: spelling and signature")
        .help_keys(["⌘L"])
        .child(glyph(&icons::LANGUAGES, 15., t.icon))
        .child(words(c.language.short(), 15., 500., t.text))
        .child(glyph(&icons::CHEVRON_DOWN, 13., t.icon))
        .on_press(with(|c, _| toggle(c, BandMenu::Language)))
}

fn toggle(c: &mut Compose, menu: BandMenu) {
    c.band_menu = (c.band_menu != Some(menu)).then_some(menu);
}

fn formatting(c: &Compose, t: &Theme, ink: &Ink) -> El {
    let writing = c.writing().is_some();
    let buttons = |group: &[Button]| -> Vec<El> {
        (group.iter())
            .map(|&(key, format, icon, says, chord)| {
                let on = c.has(format);
                let button = round_button(key, icon, on, t, ink)
                    .label(says)
                    .checked(on)
                    .disabled(!writing);
                match writing {
                    true => button
                        .help(says)
                        .help_keys([chord])
                        .on_press(with(move |c, tx| c.apply(format, tx))),
                    false => button,
                }
            })
            .collect()
    };
    let level = c.heading();
    let icon = match level {
        1 => &icons::HEADING_1,
        2 => &icons::HEADING_2,
        3 => &icons::HEADING_3,
        _ => &icons::HEADING,
    };
    let mut heading = round_button("heading", icon, level > 0, t, ink)
        .px(5.)
        .gap(1.)
        .label("Heading")
        .disabled(!writing)
        .child(glyph(&icons::CHEVRON_DOWN, 12., t.icon));
    if writing {
        heading = heading
            .help("Heading")
            .help_keys(["⌥⌘1–3"])
            .on_press(with(|c, _| toggle(c, BandMenu::Heading)));
    }
    row()
        .key("formatting")
        .gap(2.)
        .items_center()
        .opacity(if writing { 1. } else { 0.32 })
        .children(buttons(&STYLES))
        .child(hairline(t).mx(5.))
        .child(heading)
        .child(hairline(t).mx(5.))
        .children(buttons(&BLOCKS))
        .child(hairline(t).mx(5.))
        .children(buttons(&LINKS))
}

/// The band's open menu, over everything, above its button.
pub fn menu(c: &Compose, t: &Theme) -> Option<El> {
    let check = |on: bool| {
        el().size(16., 16.)
            .children(on.then(|| glyph(&icons::CHECK, 16., t.accent)))
    };
    let (button, panel) = match c.band_menu? {
        BandMenu::Language => {
            let rows = Language::ALL.map(|language| {
                menu_row(format!("pick-{}", language.short()), false, t)
                    .child(check(language == c.language))
                    .child(words(language.short(), 14., 400., t.text).w(28.))
                    .child(el().grow(1.))
                    .child(words(language.label(), 14., 400., t.secondary))
                    .label(language.label())
                    .on_press(move |s: &mut State, _: &mut Tx| {
                        if let Some(c) = s.compose.as_mut() {
                            c.pick_language(language, &s.spelling);
                        }
                    })
            });
            let note = "⌘L switches. The spelling and the signature follow it.";
            let note = words(note, 13., 400., t.secondary).wrap();
            let panel = look::panel(t)
                .w(260.)
                .children(rows)
                .child(el().h(1.).my(4.).fill(t.separator))
                .child(col().px(9.).py(4.).child(note));
            ("language", panel)
        }
        BandMenu::Heading => {
            let level = c.heading();
            let rows = HEADINGS.map(|(row, says, chord, size)| {
                let weight = if row > 0 { 700. } else { 400. };
                menu_row(format!("heading-{row}"), false, t)
                    .child(check(row == level))
                    .child(words(says, size, weight, t.text))
                    .child(el().grow(1.))
                    .child(words(chord, 13., 400., t.secondary))
                    .label(says)
                    .on_press(with(move |c, tx| {
                        c.band_menu = None;
                        if row != level {
                            c.apply(Format::Heading(row), tx);
                        }
                    }))
            });
            ("heading", look::panel(t).w(230.).children(rows))
        }
    };
    let panel = panel
        .key("band-menu")
        .preserve_focus_on_press(true)
        .on_press(|_: &mut State, _: &mut Tx| {})
        .focusable(false)
        .anchored(button, Side::Top, Align::Start, 6.);
    Some(look::popover(panel, with(|c, _| c.band_menu = None)))
}
