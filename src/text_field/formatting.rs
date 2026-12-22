//! Rich text's formats: styles, headings, lists and quotes, from their keys and a toolbar's
//! buttons.

use std::ops::Range;

use gpui::{Context, Window};

use super::{
    Indent, Outdent, TextField, TextFieldEvent, ToggleBold, ToggleCode, ToggleItalic,
    ToggleStrikethrough,
};
use crate::rich::{self, Kind, Paragraph, Rich};

impl TextField {
    /// Changes how the text looks, not what it says: a step of its own to undo.
    pub(super) fn restyle(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Rich)) {
        self.start_undo_step();
        self.with_rich(change);
        self.revision += 1;
        cx.emit(TextFieldEvent::Changed);
        cx.notify();
    }

    /// The paragraph at `offset` a little less formatted: an item or a heading made text, or a
    /// quote one level less deep. Returns whether there was something to take off.
    pub(super) fn unformat_paragraph(
        &mut self,
        offset: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let line = self.content[..offset].split('\n').count() - 1;
        let Some(paragraph) = self.paragraphs.get(line).cloned() else {
            return false;
        };
        if paragraph.kind.is_text() && paragraph.quote == 0 {
            return false;
        }
        self.change_paragraphs(line..line + 1, window, cx, |paragraph| {
            if paragraph.kind.is_text() {
                paragraph.quote -= 1;
            } else {
                paragraph.kind = Kind::Text;
            }
        });
        true
    }

    /// Changes the paragraphs `lines` (an edit ⌘Z undoes).
    fn change_paragraphs(
        &mut self,
        lines: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnMut(&mut Paragraph),
    ) {
        self.start_undo_step();
        let count = self.content.split('\n').count();
        self.paragraphs.resize(count, Paragraph::default());
        let end = lines.end.min(count);
        self.paragraphs[lines.start.min(end)..end]
            .iter_mut()
            .for_each(change);
        self.revision += 1;
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextFieldEvent::Changed);
        cx.notify();
    }

    /// The paragraphs the selection is in.
    fn selected_lines(&self) -> Range<usize> {
        let line = |offset: usize| self.content[..offset].split('\n').count() - 1;
        line(self.selected_range.start)..line(self.selected_range.end) + 1
    }

    /// ⌘B, ⌘I, ⌘⇧X, ⌘E: the selection (or what's typed next) bold, italic, struck through or
    /// monospaced, or not any more.
    fn toggle_style(&mut self, style: rich::Style, cx: &mut Context<Self>) {
        if !self.rich || self.read_only {
            cx.propagate();
            return;
        }
        let range = self.selected_range.clone();
        if range.is_empty() {
            let mut styles = self
                .typing_styles
                .clone()
                .unwrap_or_else(|| self.rich_text().typing_styles(range.start));
            match styles.iter().position(|other| *other == style) {
                Some(at) => {
                    styles.remove(at);
                }
                None => styles.push(style),
            }
            self.typing_styles = Some(styles);
            cx.notify();
            return;
        }
        self.restyle(cx, |rich| rich.toggle_style(range, style));
    }

    pub(super) fn toggle_bold(&mut self, _: &ToggleBold, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_style(rich::Style::Bold, cx);
    }

    pub(super) fn toggle_italic(
        &mut self,
        _: &ToggleItalic,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_style(rich::Style::Italic, cx);
    }

    pub(super) fn toggle_strikethrough(
        &mut self,
        _: &ToggleStrikethrough,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_style(rich::Style::Strike, cx);
    }

    pub(super) fn toggle_code(&mut self, _: &ToggleCode, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_style(rich::Style::Mono, cx);
    }

    /// Formats the selection (or the paragraphs it's in) as `format`'s key does: a rich text
    /// field's keys, and a toolbar's buttons for the field (which keep the keyboard in it).
    pub fn apply(&mut self, format: Format, window: &mut Window, cx: &mut Context<Self>) {
        if !self.rich || self.read_only {
            return;
        }
        crate::debug_log(format_args!("format: {format:?}"));
        match format {
            Format::Bold => self.toggle_style(rich::Style::Bold, cx),
            Format::Italic => self.toggle_style(rich::Style::Italic, cx),
            Format::Strike => self.toggle_style(rich::Style::Strike, cx),
            Format::Mono => self.toggle_style(rich::Style::Mono, cx),
            Format::Link => self.open_link_popup(true, window, cx),
            Format::Heading(_) | Format::List { .. } => self.format(format, window, cx),
            Format::Quote => self.toggle_quote(window, cx),
            Format::Plain => self.plain(cx),
        }
    }

    /// What the selection has on (`Formats`).
    pub fn formats(&self) -> Formats {
        if !self.rich {
            return Formats::default();
        }
        let rich = self.rich_text();
        let range = self.selected_range.clone();
        let styles = if range.is_empty() {
            self.typing_styles
                .clone()
                .unwrap_or_else(|| rich.typing_styles(range.start))
        } else {
            [
                rich::Style::Bold,
                rich::Style::Italic,
                rich::Style::Strike,
                rich::Style::Mono,
            ]
            .into_iter()
            .filter(|style| rich.has_style(range.clone(), style))
            .collect()
        };
        let link = if range.is_empty() {
            self.link_around(range.start).is_some()
        } else {
            self.spans.iter().any(|span| {
                matches!(span.style, rich::Style::Link(_))
                    && span.range.start < range.end
                    && range.start < span.range.end
            })
        };
        let lines = self.selected_lines();
        let paragraphs = &rich.paragraphs[lines.start..lines.end.min(rich.paragraphs.len())];
        let all = |kind: &dyn Fn(&Kind) -> bool| {
            !paragraphs.is_empty() && paragraphs.iter().all(|paragraph| kind(&paragraph.kind))
        };
        let heading = (1..=3)
            .find(|level| all(&|kind| *kind == Kind::Heading(*level)))
            .unwrap_or(0);
        let list = [true, false].into_iter().find(|numbered| {
            all(&|kind| matches!(kind, Kind::Item { numbered: n, .. } if n == numbered))
        });
        Formats {
            bold: styles.contains(&rich::Style::Bold),
            italic: styles.contains(&rich::Style::Italic),
            strike: styles.contains(&rich::Style::Strike),
            mono: styles.contains(&rich::Style::Mono),
            link,
            heading,
            list,
            quote: !paragraphs.is_empty() && paragraphs.iter().all(|p| p.quote > 0),
        }
    }

    /// ⌘⇧9: the paragraphs the selection is in a quote; all of them in one already, out of it
    /// (a level, for a quote in a quote).
    fn toggle_quote(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lines = self.selected_lines();
        let count = self.content.split('\n').count();
        self.paragraphs.resize(count, Paragraph::default());
        let all = self.paragraphs[lines.start..lines.end.min(count)]
            .iter()
            .all(|paragraph| paragraph.quote > 0);
        self.change_paragraphs(lines, window, cx, |paragraph| {
            paragraph.quote = if all {
                paragraph.quote - 1
            } else {
                paragraph.quote.max(1)
            };
        });
    }

    /// ⌘\: the selection's bold, italic, struck through, monospaced and links taken off; with
    /// nothing selected, what's typed next is plain.
    pub(super) fn plain(&mut self, cx: &mut Context<Self>) {
        let range = self.selected_range.clone();
        if range.is_empty() {
            self.typing_styles = Some(Vec::new());
            cx.notify();
            return;
        }
        let mut plain = self.rich_text();
        plain.unstyle(range.clone());
        if plain.spans == self.spans {
            return;
        }
        self.restyle(cx, |rich| rich.unstyle(range));
    }

    /// ⌘⌥1–3 a heading (again: text), ⌘⌥0 text, ⌘⇧7 and ⌘⇧8 a numbered or bulleted list (again:
    /// text), over the paragraphs the selection is in.
    pub(super) fn format(&mut self, format: Format, window: &mut Window, cx: &mut Context<Self>) {
        let lines = self.selected_lines();
        let target = match format {
            Format::Heading(0) => Kind::Text,
            Format::Heading(level) => Kind::Heading(level),
            Format::List { numbered } => Kind::Item {
                depth: 0,
                numbered,
                continued: false,
            },
            _ => return,
        };
        let same = |kind: &Kind| match (kind, &target) {
            (Kind::Item { numbered: a, .. }, Kind::Item { numbered: b, .. }) => a == b,
            (kind, target) => kind == target,
        };
        let count = self.content.split('\n').count();
        self.paragraphs.resize(count, Paragraph::default());
        let all = self.paragraphs[lines.start..lines.end.min(count)]
            .iter()
            .all(|paragraph| same(&paragraph.kind));
        self.change_paragraphs(lines, window, cx, |paragraph| {
            paragraph.kind = match (&paragraph.kind, &target) {
                _ if all => Kind::Text,
                // An item keeps its level as its list changes.
                (Kind::Item { depth, .. }, Kind::Item { numbered, .. }) => Kind::Item {
                    depth: *depth,
                    numbered: *numbered,
                    continued: false,
                },
                _ => target.clone(),
            };
        });
    }

    /// Tab and ⇧Tab in a list's items: a level deeper or shallower. Anywhere else, the key goes
    /// on (to the next field).
    pub(super) fn indent(&mut self, _: &Indent, window: &mut Window, cx: &mut Context<Self>) {
        self.change_depth(true, window, cx);
    }

    pub(super) fn outdent(&mut self, _: &Outdent, window: &mut Window, cx: &mut Context<Self>) {
        self.change_depth(false, window, cx);
    }

    fn change_depth(&mut self, deeper: bool, window: &mut Window, cx: &mut Context<Self>) {
        let lines = self.selected_lines();
        let in_list = self.rich
            && !self.read_only
            && self.spelling_menu_word().is_none()
            && lines.clone().all(|line| {
                matches!(
                    self.paragraphs.get(line).map(|paragraph| &paragraph.kind),
                    Some(Kind::Item { .. })
                )
            });
        if !in_list {
            cx.propagate();
            return;
        }
        self.change_paragraphs(lines, window, cx, |paragraph| {
            if let Kind::Item { depth, .. } = &mut paragraph.kind {
                *depth = if deeper {
                    depth.saturating_add(1).min(MAX_DEPTH)
                } else {
                    depth.saturating_sub(1)
                };
            }
        });
    }
}

/// How deep a list goes: Tab no further.
const MAX_DEPTH: u8 = 4;

/// What a rich text field's formatting does, from its keys or from a toolbar's buttons
/// (`TextField::apply`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// ⌘B, ⌘I, ⌘⇧X, ⌘E: the selection (or what's typed next) so, or not any more.
    Bold,
    Italic,
    Strike,
    Mono,
    /// ⌘K: the selection a link to the URL copied, or the link taken off.
    Link,
    /// ⌘⌥1–3 a heading (again: text), and ⌘⌥0 a paragraph of text.
    Heading(u8),
    /// ⌘⇧7 numbered, ⌘⇧8 bulleted (again: text).
    List {
        numbered: bool,
    },
    /// ⌘⇧9: a quote, or out of one.
    Quote,
    /// ⌘\: bold, italic, struck through, monospaced and links taken off the selection (or off
    /// what's typed next). A heading, a list or a quote stays.
    Plain,
}

/// What the selection has on, for a toolbar's buttons (`TextField::formats`): a style while all
/// of it has it (or, with nothing selected, while what's typed next will), a paragraph's kind or
/// a quote while every paragraph it's in is so. Each is what its key would take off again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Formats {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub mono: bool,
    pub link: bool,
    /// 1–3: every paragraph that heading; 0 otherwise.
    pub heading: u8,
    /// Every paragraph an item of a numbered list (`Some(true)`), or of a bulleted one.
    pub list: Option<bool>,
    pub quote: bool,
}

impl Formats {
    pub fn has(&self, format: Format) -> bool {
        match format {
            Format::Bold => self.bold,
            Format::Italic => self.italic,
            Format::Strike => self.strike,
            Format::Mono => self.mono,
            Format::Link => self.link,
            Format::Heading(level) => self.heading == level,
            Format::List { numbered } => self.list == Some(numbered),
            Format::Quote => self.quote,
            Format::Plain => false,
        }
    }
}
