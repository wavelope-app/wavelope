//! The field's keys: what each is bound to, and those of the number row, which go by position
//! (a spelling menu's, and a rich text field's formats).

use gpui::{App, KeyBinding, Keystroke};

use super::formatting::Format;
use super::{
    Backspace, Copy, Cut, Delete, DeleteToLineStart, DeleteToParagraphEnd, DeleteToParagraphStart,
    DeleteWordLeft, DismissMenu, DocEnd, DocStart, Down, Indent, Left, LineEnd, LineStart, Newline,
    Outdent, ParagraphEnd, ParagraphStart, Paste, Redo, Right, SelectAll, SelectDocEnd,
    SelectDocStart, SelectDown, SelectLeft, SelectLineEnd, SelectLineStart, SelectRight, SelectUp,
    SelectWordLeft, SelectWordRight, ToggleBold, ToggleCode, ToggleItalic, ToggleLink,
    ToggleStrikethrough, Undo, Up, WordLeft, WordRight,
};

pub fn bind_keys(cx: &mut App) {
    // A read-only field copies its selection and takes no other keys (see `read_only`).
    cx.bind_keys([KeyBinding::new("cmd-c", Copy, Some("SelectableText"))]);
    let context = Some("TextField");
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("shift-backspace", Backspace, context),
        KeyBinding::new("delete", Delete, context),
        KeyBinding::new("alt-backspace", DeleteWordLeft, context),
        KeyBinding::new("cmd-backspace", DeleteToLineStart, context),
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("up", Up, context),
        KeyBinding::new("down", Down, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("shift-up", SelectUp, context),
        KeyBinding::new("shift-down", SelectDown, context),
        KeyBinding::new("alt-left", WordLeft, context),
        KeyBinding::new("alt-right", WordRight, context),
        KeyBinding::new("alt-shift-left", SelectWordLeft, context),
        KeyBinding::new("alt-shift-right", SelectWordRight, context),
        KeyBinding::new("cmd-left", LineStart, context),
        KeyBinding::new("cmd-right", LineEnd, context),
        KeyBinding::new("home", LineStart, context),
        KeyBinding::new("end", LineEnd, context),
        KeyBinding::new("cmd-shift-left", SelectLineStart, context),
        KeyBinding::new("cmd-shift-right", SelectLineEnd, context),
        KeyBinding::new("shift-home", SelectLineStart, context),
        KeyBinding::new("shift-end", SelectLineEnd, context),
        KeyBinding::new("cmd-up", DocStart, context),
        KeyBinding::new("cmd-down", DocEnd, context),
        KeyBinding::new("cmd-shift-up", SelectDocStart, context),
        KeyBinding::new("cmd-shift-down", SelectDocEnd, context),
        KeyBinding::new("cmd-a", SelectAll, context),
        KeyBinding::new("enter", Newline, context),
        KeyBinding::new("cmd-c", Copy, context),
        KeyBinding::new("cmd-x", Cut, context),
        KeyBinding::new("cmd-v", Paste, context),
        KeyBinding::new("cmd-z", Undo, context),
        KeyBinding::new("cmd-shift-z", Redo, context),
        // No binding for ⌃⌘Space: macOS opens Emoji & Symbols for it by itself. Binding it to
        // `window.show_character_palette()` (as gpui's input example does) opens a second picker.
        KeyBinding::new("escape", DismissMenu, context),
        // Readline (bash) keys. ⌃A, ⌃E, ⌃U and ⌃K work on paragraphs (as in macOS text views),
        // where ⌘← and ⌘→ go to the ends of the row on screen.
        KeyBinding::new("ctrl-a", ParagraphStart, context),
        KeyBinding::new("ctrl-e", ParagraphEnd, context),
        KeyBinding::new("ctrl-b", Left, context),
        KeyBinding::new("ctrl-f", Right, context),
        KeyBinding::new("ctrl-p", Up, context),
        KeyBinding::new("ctrl-n", Down, context),
        KeyBinding::new("ctrl-h", Backspace, context),
        KeyBinding::new("ctrl-d", Delete, context),
        KeyBinding::new("ctrl-w", DeleteWordLeft, context),
        KeyBinding::new("ctrl-u", DeleteToParagraphStart, context),
        KeyBinding::new("ctrl-k", DeleteToParagraphEnd, context),
        // Formatting, in a rich text field. Headings and lists are on the number row, which
        // `format_key` reads by position.
        KeyBinding::new("cmd-b", ToggleBold, context),
        KeyBinding::new("cmd-i", ToggleItalic, context),
        KeyBinding::new("cmd-e", ToggleCode, context),
        KeyBinding::new("cmd-shift-x", ToggleStrikethrough, context),
        KeyBinding::new("cmd-k", ToggleLink, context),
        // A list item's level; anywhere else, they go on to the compose window's (the next
        // field).
        KeyBinding::new("tab", Indent, context),
        KeyBinding::new("shift-tab", Outdent, context),
    ]);
}

/// A key that picks something in a spelling menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum MenuKey {
    /// A key of the number row: 1–9 pick a suggestion.
    Digit(usize),
    Learn,
    Ignore,
}

/// What a key picks in a spelling menu: L learns the word, I ignores it, and the number row
/// picks a suggestion. The number row goes by position: a digit, or the key in a digit's place
/// on the US layout. On Slovak, for one, it types + ľ š č ť ž ý á í é without Shift.
/// `key_equivalents` maps US characters to what the same keys type on the current layout.
pub(super) fn menu_key(
    keystroke: &Keystroke,
    key_equivalents: impl IntoIterator<Item = (char, char)>,
) -> Option<MenuKey> {
    let modifiers = &keystroke.modifiers;
    if modifiers.control || modifiers.alt || modifiers.platform || modifiers.function {
        return None;
    }
    let mut chars = keystroke.key.chars();
    let (Some(key), None) = (chars.next(), chars.next()) else {
        return None;
    };
    match key.to_ascii_lowercase() {
        'l' => return Some(MenuKey::Learn),
        'i' => return Some(MenuKey::Ignore),
        _ => {}
    }
    let digit = key.to_digit(10).or_else(|| {
        key_equivalents
            .into_iter()
            .find(|&(us, local)| local == key && us.is_ascii_digit())
            .and_then(|(us, _)| us.to_digit(10))
    })?;
    Some(MenuKey::Digit(digit as usize))
}

/// What a shortcut on the number row (or ⌘\) formats. The keys go by position, as in
/// `menu_key`. With ⌘⇧ the US layout reports the shifted character (⌘& for ⌘⇧7) and Slovak the
/// digit, and with ⌘ alone Slovak types its letters there (+ ľ š …), so all of those count.
pub(super) fn format_key(
    keystroke: &Keystroke,
    key_equivalents: impl IntoIterator<Item = (char, char)>,
) -> Option<Format> {
    let modifiers = &keystroke.modifiers;
    if !modifiers.platform || modifiers.control || modifiers.function {
        return None;
    }
    let mut chars = keystroke.key.chars();
    let (Some(key), None) = (chars.next(), chars.next()) else {
        return None;
    };
    let us = key_equivalents
        .into_iter()
        .find(|&(_, local)| local == key)
        .map(|(us, _)| us);
    // Slovak types ň where US has \, ⌘ or not; gpui's table for it pairs ň with `, so it's
    // taken as it is.
    let backslash = key == '\\' || key == 'ň' || us == Some('\\');
    if !modifiers.alt && !modifiers.shift && backslash {
        return Some(Format::Plain);
    }
    let position = |key: char| {
        key.to_digit(10)
            .or_else(|| ")!@#$%^&*(".find(key).map(|digit| digit as u32))
    };
    let digit = position(key).or_else(|| us.and_then(position))?;
    match (modifiers.alt, digit) {
        (true, 0..=3) => Some(Format::Heading(digit as u8)),
        (false, 7) => Some(Format::List { numbered: true }),
        (false, 8) => Some(Format::List { numbered: false }),
        (false, 9) => Some(Format::Quote),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_row_picks_by_position_on_any_layout() {
        let key = |source: &'static str| Keystroke::parse(source).unwrap();
        let digit = |source, slovak: bool| {
            // What the US 1, 2 and 0 keys type on the Slovak layout.
            let pairs = [('1', '+'), ('2', 'ľ'), ('0', 'é'), ('@', '2')];
            menu_key(&key(source), pairs.into_iter().filter(|_| slovak))
        };
        assert_eq!(digit("1", false), Some(MenuKey::Digit(1)));
        assert_eq!(digit("0", false), Some(MenuKey::Digit(0)));
        assert_eq!(digit("+", true), Some(MenuKey::Digit(1)));
        assert_eq!(digit("ľ", true), Some(MenuKey::Digit(2)));
        assert_eq!(digit("é", true), Some(MenuKey::Digit(0)));
        // Shift + the number row types the digits themselves there.
        assert_eq!(digit("2", true), Some(MenuKey::Digit(2)));
        // Letters elsewhere, other layouts' number rows, and shortcuts still type or run.
        assert_eq!(digit("a", true), None);
        assert_eq!(digit("ľ", false), None);
        assert_eq!(digit("cmd-1", false), None);
        assert_eq!(digit("ctrl-1", true), None);
    }

    #[test]
    fn formatting_keys_on_the_number_row_work_on_any_layout() {
        let key = |source: &'static str, slovak: bool| {
            // gpui's table for Slovak: what the US 1, 7, 8, 9 and 0 keys type there, Shift + 7
            // and 9, and ň paired with ` (macOS types it where \ is).
            let pairs = [
                ('1', '+'),
                ('7', 'ý'),
                ('8', 'á'),
                ('9', 'í'),
                ('0', 'é'),
                ('`', 'ň'),
                ('&', '7'),
                ('(', '9'),
            ];
            format_key(
                &Keystroke::parse(source).unwrap(),
                pairs.into_iter().filter(|_| slovak),
            )
        };
        let numbered = Some(Format::List { numbered: true });
        let bulleted = Some(Format::List { numbered: false });
        // US: ⌘⌥1 is reported as cmd-alt-1, ⌘⇧7 as cmd-& and ⌘⇧8 as cmd-*.
        assert_eq!(key("cmd-alt-1", false), Some(Format::Heading(1)));
        assert_eq!(key("cmd-alt-0", false), Some(Format::Heading(0)));
        assert_eq!(key("cmd-&", false), numbered);
        assert_eq!(key("cmd-*", false), bulleted);
        // Slovak: ⌘⌥1 as cmd-alt-+, ⌘⇧7 as cmd-7, and ⌘7 alone as cmd-ý.
        assert_eq!(key("cmd-alt-+", true), Some(Format::Heading(1)));
        assert_eq!(key("cmd-alt-é", true), Some(Format::Heading(0)));
        assert_eq!(key("cmd-7", true), numbered);
        assert_eq!(key("cmd-á", true), bulleted);
        // Other numbers and modifiers aren't formatting.
        assert_eq!(key("cmd-alt-7", false), None);
        assert_eq!(key("cmd-1", false), None);
        assert_eq!(key("alt-1", false), None);
        assert_eq!(key("ctrl-alt-1", false), None);
        assert_eq!(key("cmd-b", false), None);
        // ⌘⇧9 a quote: cmd-( on US, cmd-9 on Slovak. ⌘\ plain text, ⌘ň on Slovak; not with ⇧.
        assert_eq!(key("cmd-(", false), Some(Format::Quote));
        assert_eq!(key("cmd-9", true), Some(Format::Quote));
        assert_eq!(key("cmd-\\", false), Some(Format::Plain));
        assert_eq!(key("cmd-ň", true), Some(Format::Plain));
        assert_eq!(key("cmd-shift-\\", false), None);
    }

    #[test]
    fn l_learns_and_i_ignores() {
        let key = |source: &'static str| menu_key(&Keystroke::parse(source).unwrap(), []);
        assert_eq!(key("l"), Some(MenuKey::Learn));
        assert_eq!(key("i"), Some(MenuKey::Ignore));
        assert_eq!(key("shift-l"), Some(MenuKey::Learn));
        // ⌘L still runs its shortcut, and ⌃I or ⌥L aren't the menu's.
        assert_eq!(key("cmd-l"), None);
        assert_eq!(key("ctrl-i"), None);
        assert_eq!(key("alt-l"), None);
    }
}
