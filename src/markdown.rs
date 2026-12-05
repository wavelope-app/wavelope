//! The body is Markdown. The editor shows its source with the text styled (bold, italic, code,
//! struck through, headings, list items) and the markers dimmed. This module works out that
//! styling, the edits behind the formatting shortcuts, and the plain text the list previews.

// Shared with Self, where all of the markdown support is used; Waterway uses part of it so far.
#![allow(dead_code)]

use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use unicode_segmentation::UnicodeSegmentation;

/// Inline formatting, written as a marker on each side of the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Bold,
    Italic,
    Code,
    Strikethrough,
}

impl Format {
    pub fn marker(self) -> &'static str {
        match self {
            Format::Bold => "**",
            Format::Italic => "*",
            Format::Code => "`",
            Format::Strikethrough => "~~",
        }
    }
}

/// What a line (the text between line breaks) is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Paragraph,
    /// 1–6.
    Heading(u8),
    /// The first line of an unordered list item; `depth` is 0 in the outermost list.
    Bullet {
        depth: usize,
    },
    /// The first line of an ordered list item.
    Numbered,
    /// A line of a code block.
    Code,
    /// A thematic break (`---`) or a heading's underline: nothing but markers.
    Rule,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Without the line break.
    pub range: Range<usize>,
    pub block: Block,
    /// Bytes of marker at the start, with any indentation before it and the spaces after:
    /// a heading's `## `, a list item's `- ` or `12. `.
    pub prefix: usize,
}

impl Line {
    pub fn prefix_end(&self) -> usize {
        self.range.start + self.prefix
    }

    pub fn is_list_item(&self) -> bool {
        matches!(self.block, Block::Bullet { .. } | Block::Numbered)
    }
}

/// A stretch of inline formatting.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub format: Format,
    /// With the markers.
    pub range: Range<usize>,
    /// Marker bytes at the start and at the end.
    pub open: usize,
    pub close: usize,
}

impl Span {
    /// The formatted text, without the markers.
    pub fn inner(&self) -> Range<usize> {
        self.range.start + self.open..self.range.end - self.close
    }
}

/// How a stretch of text looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strikethrough: bool,
    /// Markdown syntax rather than text: drawn dimmed.
    pub marker: bool,
}

/// The parsed text: every line, and the inline formatting.
#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub lines: Vec<Line>,
    pub spans: Vec<Span>,
}

impl Document {
    pub fn parse(text: &str) -> Self {
        let mut lines = Vec::new();
        let mut start = 0;
        for line in text.split('\n') {
            lines.push(Line {
                range: start..start + line.len(),
                block: Block::Paragraph,
                prefix: 0,
            });
            start += line.len() + 1;
        }
        let mut spans = Vec::new();
        // For each list we're in: whether it's ordered.
        let mut lists: Vec<bool> = Vec::new();
        let options = Options::ENABLE_STRIKETHROUGH;
        for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
            match event {
                Event::Start(Tag::List(first_number)) => lists.push(first_number.is_some()),
                Event::End(TagEnd::List(_)) => {
                    lists.pop();
                }
                Event::Start(Tag::Item) => {
                    let ordered = lists.last().copied().unwrap_or(false);
                    let index = line_index(&lines, range.start);
                    let line = &mut lines[index];
                    if line.block == Block::Paragraph
                        && let Some(prefix) = list_marker(&text[line.range.clone()], ordered)
                    {
                        line.block = if ordered {
                            Block::Numbered
                        } else {
                            Block::Bullet {
                                depth: lists.len().saturating_sub(1),
                            }
                        };
                        line.prefix = prefix;
                    }
                }
                Event::Start(Tag::Heading { level, .. }) => {
                    let level = level as u8;
                    let first = line_index(&lines, range.start);
                    let last = line_index(&lines, range.end.saturating_sub(1).max(range.start));
                    if let Some(prefix) = heading_marker(&text[lines[first].range.clone()]) {
                        let line = &mut lines[first];
                        if line.block == Block::Paragraph {
                            line.block = Block::Heading(level);
                            line.prefix = prefix;
                        }
                    } else if last > first {
                        // Underlined with = or -: the text, then the underline.
                        for line in &mut lines[first..last] {
                            line.block = Block::Heading(level);
                        }
                        lines[last].block = Block::Rule;
                    }
                }
                Event::Start(Tag::CodeBlock(_)) => {
                    let first = line_index(&lines, range.start);
                    let last = line_index(&lines, range.end.saturating_sub(1).max(range.start));
                    for line in &mut lines[first..=last] {
                        line.block = Block::Code;
                        line.prefix = 0;
                    }
                }
                Event::Rule => {
                    let index = line_index(&lines, range.start);
                    lines[index].block = Block::Rule;
                }
                Event::Start(Tag::Strong) => spans.push(Span {
                    format: Format::Bold,
                    range,
                    open: 2,
                    close: 2,
                }),
                Event::Start(Tag::Emphasis) => spans.push(Span {
                    format: Format::Italic,
                    range,
                    open: 1,
                    close: 1,
                }),
                Event::Start(Tag::Strikethrough) => {
                    let marker = leading(&text[range.clone()], b'~');
                    spans.push(Span {
                        format: Format::Strikethrough,
                        range,
                        open: marker,
                        close: marker,
                    })
                }
                Event::Code(_) => {
                    let marker = leading(&text[range.clone()], b'`');
                    spans.push(Span {
                        format: Format::Code,
                        range,
                        open: marker,
                        close: marker,
                    })
                }
                _ => {}
            }
        }
        Self { lines, spans }
    }

    /// The index of the line `offset` is on (a line break belongs to the line it ends).
    pub fn line_index(&self, offset: usize) -> usize {
        line_index(&self.lines, offset)
    }

    /// Offsets where the style may change, for cutting the text into runs.
    pub fn boundaries(&self, out: &mut Vec<usize>) {
        for span in &self.spans {
            let inner = span.inner();
            out.extend([span.range.start, inner.start, inner.end, span.range.end]);
        }
        for line in &self.lines {
            out.extend([line.range.start, line.prefix_end()]);
        }
    }

    /// The style of `range`, which lies on `line` between two `boundaries`.
    pub fn style(&self, range: &Range<usize>, line: &Line) -> Style {
        let mut style = Style::default();
        match line.block {
            Block::Heading(_) => style.bold = true,
            Block::Code => style.code = true,
            Block::Rule => style.marker = true,
            _ => {}
        }
        if range.start < line.prefix_end() {
            style.marker = true;
        }
        for span in &self.spans {
            if span.range.start <= range.start && range.end <= span.range.end {
                match span.format {
                    Format::Bold => style.bold = true,
                    Format::Italic => style.italic = true,
                    Format::Code => style.code = true,
                    Format::Strikethrough => style.strikethrough = true,
                }
                let inner = span.inner();
                if range.start < inner.start || range.end > inner.end {
                    style.marker = true;
                }
            }
        }
        style
    }

    /// Whether `range` is in code, where words aren't spellchecked.
    pub fn is_code(&self, range: &Range<usize>) -> bool {
        self.lines[self.line_index(range.start)].block == Block::Code
            || self.spans.iter().any(|span| {
                span.format == Format::Code
                    && span.range.start <= range.start
                    && range.end <= span.range.end
            })
    }

    /// The lines a selection touches. A selection that ends at the start of a line (after
    /// selecting whole lines) doesn't take that line in.
    fn selected_lines(&self, selection: &Range<usize>) -> Range<usize> {
        let end = if selection.end > selection.start
            && self.lines[self.line_index(selection.end)].range.start == selection.end
        {
            selection.end - 1
        } else {
            selection.end
        };
        self.line_index(selection.start)..self.line_index(end) + 1
    }
}

fn line_index(lines: &[Line], offset: usize) -> usize {
    lines
        .partition_point(|line| line.range.start <= offset)
        .saturating_sub(1)
}

/// How many `byte`s `text` starts with.
fn leading(text: &str, byte: u8) -> usize {
    text.bytes().take_while(|&b| b == byte).count()
}

/// The length of the spaces and tabs `text` starts with.
fn leading_space(text: &str) -> usize {
    text.len() - text.trim_start_matches([' ', '\t']).len()
}

/// A list item's marker at the start of `line`, with the indentation before it and the
/// spaces after: `- `, `  * `, `3. `, `1) `.
fn list_marker(line: &str, ordered: bool) -> Option<usize> {
    let indent = leading_space(line);
    let rest = &line[indent..];
    let marker = if ordered {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if !(1..=9).contains(&digits) || !matches!(rest.as_bytes().get(digits), Some(b'.' | b')')) {
            return None;
        }
        digits + 1
    } else {
        if !matches!(rest.as_bytes().first(), Some(b'-' | b'*' | b'+')) {
            return None;
        }
        1
    };
    let after = &rest[marker..];
    let spaces = leading_space(after);
    (spaces > 0 || after.is_empty()).then_some(indent + marker + spaces)
}

/// A heading's `#`s at the start of `line`, with the spaces after.
fn heading_marker(line: &str) -> Option<usize> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let rest = &line[indent..];
    let hashes = leading(rest, b'#');
    if indent > 3 || !(1..=6).contains(&hashes) {
        return None;
    }
    let after = &rest[hashes..];
    let spaces = leading_space(after);
    (spaces > 0 || after.is_empty()).then_some(indent + hashes + spaces)
}

// MARK: Edits

/// A change to the text: `range` is replaced with `text`, and then `selection` is selected.
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub range: Range<usize>,
    pub text: String,
    pub selection: Range<usize>,
}

/// ⌘B, ⌘I, ⌘E, ⌘⇧X: formats the selection, or takes the format away if it's in it already.
///
/// With nothing selected: in an empty pair of markers, takes them out again; at the end of
/// formatted text, steps out past its closing marker (to type on unformatted); inside it,
/// takes the format away; inside a word, formats the word; otherwise puts in a pair of markers
/// to type between.
pub fn toggle_format(
    text: &str,
    document: &Document,
    selection: Range<usize>,
    format: Format,
) -> Edit {
    let marker = format.marker();
    let cursor = selection.start;
    let collapsed = selection.is_empty();
    if collapsed && is_empty_pair(text, cursor, marker) {
        return Edit {
            range: cursor - marker.len()..cursor + marker.len(),
            text: String::new(),
            selection: cursor - marker.len()..cursor - marker.len(),
        };
    }
    let containing = document
        .spans
        .iter()
        .filter(|span| {
            span.format == format
                && if collapsed {
                    span.range.start < cursor && cursor < span.range.end
                } else {
                    span.range.start <= selection.start && selection.end <= span.range.end
                }
        })
        .min_by_key(|span| span.range.len());
    if let Some(span) = containing {
        let inner = span.inner();
        if collapsed && cursor == inner.end {
            let after = span.range.end;
            return Edit {
                range: after..after,
                text: String::new(),
                selection: after..after,
            };
        }
        let map = |offset: usize| offset.clamp(inner.start, inner.end) - span.open;
        return Edit {
            range: span.range.clone(),
            text: text[inner.clone()].to_string(),
            selection: map(selection.start)..map(selection.end),
        };
    }

    let selection = if collapsed {
        match word_at(text, cursor) {
            Some(word) => word,
            None => {
                let inside = cursor + marker.len();
                return Edit {
                    range: cursor..cursor,
                    text: format!("{marker}{marker}"),
                    selection: inside..inside,
                };
            }
        }
    } else {
        selection
    };

    // Each line on its own, past its heading or list marker and without the spaces at the
    // ends: `** word**` wouldn't be bold.
    let mut replacement = String::new();
    let mut copied = selection.start;
    let mut formatted: Vec<Range<usize>> = Vec::new();
    for line in &document.lines[document.selected_lines(&selection)] {
        let start = selection.start.max(line.prefix_end());
        let end = selection.end.min(line.range.end);
        if start >= end {
            continue;
        }
        let segment = &text[start..end];
        let start = start + (segment.len() - segment.trim_start().len());
        let end = end - (segment.len() - segment.trim_end().len());
        if start >= end {
            continue;
        }
        replacement.push_str(&text[copied..start]);
        replacement.push_str(marker);
        let inner_start = selection.start + replacement.len();
        replacement.push_str(&text[start..end]);
        replacement.push_str(marker);
        formatted.push(inner_start..inner_start + (end - start));
        copied = end;
    }
    replacement.push_str(&text[copied..selection.end]);
    let new_selection = match formatted.as_slice() {
        // A word formatted from inside it: the cursor stays where it was in it.
        [_] if collapsed => cursor + marker.len()..cursor + marker.len(),
        [] => selection.clone(),
        [first, ..] => first.start..formatted.last().unwrap().end,
    };
    Edit {
        range: selection,
        text: replacement,
        selection: new_selection,
    }
}

/// Whether the cursor is between two markers with nothing in between (`**|**`).
fn is_empty_pair(text: &str, cursor: usize, marker: &str) -> bool {
    let byte = marker.as_bytes()[0];
    let before = text[..cursor]
        .bytes()
        .rev()
        .take_while(|&b| b == byte)
        .count();
    let after = leading(&text[cursor..], byte);
    before == marker.len() && after == marker.len()
}

/// The word the cursor is inside of (not at either end of it).
fn word_at(text: &str, cursor: usize) -> Option<Range<usize>> {
    text.unicode_word_indices()
        .map(|(start, word)| start..start + word.len())
        .find(|word| word.start < cursor && cursor < word.end)
}

/// ⌘⌥1–3: makes the selected lines headings of `level`, or paragraphs again if they are
/// already (and for `level` 0, ⌘⌥0).
pub fn toggle_heading(text: &str, document: &Document, selection: Range<usize>, level: u8) -> Edit {
    let lines = document.selected_lines(&selection);
    let already = level > 0
        && document.lines[lines.clone()]
            .iter()
            .all(|line| line.block == Block::Heading(level));
    let prefix = if already || level == 0 {
        String::new()
    } else {
        format!("{} ", "#".repeat(level as usize))
    };
    replace_prefixes(text, document, lines, selection, |line| {
        (line.block != Block::Code).then(|| prefix.clone())
    })
}

/// ⌘⇧8 and ⌘⇧7: makes the selected lines bulleted or numbered list items, or paragraphs again
/// if they are already. Blank lines between them stay as they are.
pub fn toggle_list(
    text: &str,
    document: &Document,
    selection: Range<usize>,
    numbered: bool,
) -> Edit {
    let lines = document.selected_lines(&selection);
    let several = lines.len() > 1;
    let blank = |line: &Line| several && text[line.range.clone()].trim().is_empty();
    let already = document.lines[lines.clone()]
        .iter()
        .filter(|line| !blank(line))
        .all(|line| match line.block {
            Block::Numbered => numbered,
            Block::Bullet { .. } => !numbered,
            _ => false,
        });
    let mut number = 0;
    replace_prefixes(text, document, lines, selection, |line| {
        if line.block == Block::Code || blank(line) {
            return None;
        }
        if already {
            return Some(String::new());
        }
        // A list item keeps its indentation (its level in a nested list).
        let indent = if line.is_list_item() {
            &text[line.range.start..line.range.start + leading_space(&text[line.range.clone()])]
        } else {
            ""
        };
        number += 1;
        Some(if numbered {
            format!("{indent}{number}. ")
        } else {
            format!("{indent}- ")
        })
    })
}

/// Replaces the prefix of each of `lines` with what `new_prefix` gives (`None` leaves the line
/// as it is), keeping the selection on the same text.
fn replace_prefixes(
    text: &str,
    document: &Document,
    lines: Range<usize>,
    selection: Range<usize>,
    mut new_prefix: impl FnMut(&Line) -> Option<String>,
) -> Edit {
    let lines = &document.lines[lines];
    let range = lines[0].range.start..lines[lines.len() - 1].range.end;
    let mut replacement = String::new();
    // Per line: its old start and prefix length, and its new start and prefix length.
    let mut moves = Vec::new();
    for line in lines {
        if line.range.start > range.start {
            replacement.push('\n');
        }
        let new_start = range.start + replacement.len();
        let prefix = new_prefix(line)
            .unwrap_or_else(|| text[line.range.start..line.prefix_end()].to_string());
        replacement.push_str(&prefix);
        replacement.push_str(&text[line.prefix_end()..line.range.end]);
        moves.push((line.range.start, line.prefix, new_start, prefix.len()));
    }
    let collapsed = selection.is_empty();
    let map = |offset: usize, is_start: bool| {
        let &(old_start, old_prefix, new_start, new_prefix) = moves
            .iter()
            .rev()
            .find(|(old_start, ..)| *old_start <= offset)
            .unwrap_or(&moves[0]);
        let local = offset - old_start;
        if is_start && local == 0 && !collapsed {
            // A selection of whole lines stays one.
            new_start
        } else if local >= old_prefix {
            new_start + new_prefix + (local - old_prefix)
        } else {
            new_start + new_prefix
        }
    };
    Edit {
        range,
        text: replacement,
        selection: map(selection.start, true)..map(selection.end, false),
    }
}

/// Return in a list item starts the next one (numbered one up, and the numbered items after it
/// in the same list one up each). In an empty item, it ends the list instead: the marker goes,
/// and a blank line separates the list from what comes next (text right below an item would
/// continue it).
pub fn newline_in_list(text: &str, document: &Document, selection: &Range<usize>) -> Option<Edit> {
    if !selection.is_empty() {
        return None;
    }
    let cursor = selection.start;
    let line = &document.lines[document.line_index(cursor)];
    if !line.is_list_item() || cursor < line.prefix_end() {
        return None;
    }
    if text[line.prefix_end()..line.range.end].trim().is_empty() {
        let after = line.range.start + 1;
        return Some(Edit {
            range: line.range.clone(),
            text: "\n".to_string(),
            selection: after..after,
        });
    }
    let prefix = &text[line.range.start..line.prefix_end()];
    let mut replacement = format!("\n{}", next_marker(prefix));
    let after = cursor + replacement.len();
    let mut copied = cursor;
    if line.block == Block::Numbered {
        let indent = leading_space(prefix);
        let mut number = item_number(prefix).unwrap_or(0) + 1;
        let next_lines = &document.lines[document.line_index(cursor) + 1..];
        for next in next_lines {
            let next_text = &text[next.range.clone()];
            let next_indent = leading_space(next_text);
            if next.block == Block::Numbered && next_indent == indent {
                number += 1;
                let start = next.range.start + indent;
                let digits = next_text[indent..]
                    .bytes()
                    .take_while(u8::is_ascii_digit)
                    .count();
                replacement.push_str(&text[copied..start]);
                replacement.push_str(&number.to_string());
                copied = start + digits;
            } else if !(next_text.trim().is_empty() || next_indent > indent) {
                // Anything but a blank line or something nested in the list ends it.
                break;
            }
        }
    }
    Some(Edit {
        range: cursor..copied,
        text: replacement,
        selection: after..after,
    })
}

/// A numbered item's number, from its prefix.
fn item_number(prefix: &str) -> Option<u64> {
    let rest = &prefix[leading_space(prefix)..];
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    rest[..digits].parse().ok()
}

/// The marker for the item after one with `prefix`: the same indentation and bullet, or the
/// next number.
fn next_marker(prefix: &str) -> String {
    let (indent, rest) = prefix.split_at(leading_space(prefix));
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 {
        let number: u64 = rest[..digits].parse().unwrap_or(0);
        format!("{indent}{}{} ", number + 1, &rest[digits..digits + 1])
    } else {
        format!("{indent}{} ", &rest[..1])
    }
}

/// Backspace right after a list item's marker takes the whole marker away.
pub fn backspace_list_marker(document: &Document, selection: &Range<usize>) -> Option<Edit> {
    if !selection.is_empty() {
        return None;
    }
    let line = &document.lines[document.line_index(selection.start)];
    (line.is_list_item() && line.prefix > 0 && selection.start == line.prefix_end()).then(|| {
        let start = line.range.start;
        Edit {
            range: start..line.prefix_end(),
            text: String::new(),
            selection: start..start,
        }
    })
}

/// The text without its Markdown, for the list's previews.
pub fn plain_text(markdown: &str) -> String {
    let mut plain = String::new();
    for event in Parser::new_ext(markdown, Options::ENABLE_STRIKETHROUGH) {
        match event {
            Event::Text(text) | Event::Code(text) | Event::Html(text) | Event::InlineHtml(text) => {
                plain.push_str(&text)
            }
            Event::SoftBreak
            | Event::HardBreak
            | Event::Rule
            | Event::End(
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item | TagEnd::CodeBlock,
            ) => plain.push(' '),
            _ => {}
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocks(text: &str) -> Vec<(Block, usize)> {
        Document::parse(text)
            .lines
            .iter()
            .map(|line| (line.block, line.prefix))
            .collect()
    }

    fn spans(text: &str) -> Vec<(Format, &str)> {
        Document::parse(text)
            .spans
            .iter()
            .map(|span| (span.format, &text[span.inner()]))
            .collect()
    }

    /// Applies an edit, showing the selection with `[` `]` (or `|` for a cursor).
    fn apply(text: &str, edit: Edit) -> String {
        let mut result = text.to_string();
        result.replace_range(edit.range, &edit.text);
        if edit.selection.is_empty() {
            result.insert(edit.selection.start, '|');
        } else {
            result.insert(edit.selection.end, ']');
            result.insert(edit.selection.start, '[');
        }
        result
    }

    /// Reads a selection marked with `[` `]` or `|` out of `marked`.
    fn selection(marked: &str) -> (String, Range<usize>) {
        if let Some(cursor) = marked.find('|') {
            return (marked.replacen('|', "", 1), cursor..cursor);
        }
        let start = marked.find('[').unwrap();
        let end = marked.find(']').unwrap() - 1;
        (marked.replacen('[', "", 1).replacen(']', "", 1), start..end)
    }

    fn format(marked: &str, format: Format) -> String {
        let (text, selection) = selection(marked);
        apply(
            &text,
            toggle_format(&text, &Document::parse(&text), selection, format),
        )
    }

    fn heading(marked: &str, level: u8) -> String {
        let (text, selection) = selection(marked);
        apply(
            &text,
            toggle_heading(&text, &Document::parse(&text), selection, level),
        )
    }

    fn list(marked: &str, numbered: bool) -> String {
        let (text, selection) = selection(marked);
        apply(
            &text,
            toggle_list(&text, &Document::parse(&text), selection, numbered),
        )
    }

    fn newline(marked: &str) -> Option<String> {
        let (text, selection) = selection(marked);
        newline_in_list(&text, &Document::parse(&text), &selection).map(|edit| apply(&text, edit))
    }

    #[test]
    fn finds_inline_formatting() {
        assert_eq!(
            spans("A **bold**, *italic*, `code` and ~~struck~~ word."),
            [
                (Format::Bold, "bold"),
                (Format::Italic, "italic"),
                (Format::Code, "code"),
                (Format::Strikethrough, "struck"),
            ]
        );
        assert_eq!(
            spans("***both*** and __bold__"),
            [
                (Format::Italic, "**both**"),
                (Format::Bold, "both"),
                (Format::Bold, "bold")
            ]
        );
        // Not formatting: underscores inside a word, a lone star.
        assert!(spans("snake_case_name and 5 * 3").is_empty());
        assert_eq!(spans("``a ` b``"), [(Format::Code, "a ` b")]);
    }

    #[test]
    fn styles_markers_and_text() {
        let text = "Say **hi**";
        let document = Document::parse(text);
        let line = &document.lines[0];
        assert_eq!(document.style(&(0..4), line), Style::default());
        let marker = document.style(&(4..6), line);
        assert!(marker.bold && marker.marker);
        let inner = document.style(&(6..8), line);
        assert!(inner.bold && !inner.marker);
    }

    #[test]
    fn finds_headings_lists_and_code() {
        use Block::*;
        assert_eq!(
            blocks("# Title\n\nText\n## Sub\n#nope\n####### seven"),
            [
                (Heading(1), 2),
                (Paragraph, 0),
                (Paragraph, 0),
                (Heading(2), 3),
                (Paragraph, 0),
                (Paragraph, 0)
            ]
        );
        assert_eq!(
            blocks("- one\n- two\n  - nested\n\n1. first\n10) tenth"),
            [
                (Bullet { depth: 0 }, 2),
                (Bullet { depth: 0 }, 2),
                (Bullet { depth: 1 }, 4),
                (Paragraph, 0),
                (Numbered, 3),
                (Numbered, 4)
            ]
        );
        assert_eq!(
            blocks("Title\n===\n\n---\n\n```\ncode\n```"),
            [
                (Heading(1), 0),
                (Rule, 0),
                (Paragraph, 0),
                (Rule, 0),
                (Paragraph, 0),
                (Code, 0),
                (Code, 0),
                (Code, 0)
            ]
        );
        // An empty item, still being written.
        assert_eq!(blocks("- "), [(Bullet { depth: 0 }, 2)]);
        assert!(Document::parse("x `y` z").is_code(&(3..4)));
        assert!(!Document::parse("x `y` z").is_code(&(6..7)));
    }

    #[test]
    fn formats_the_selection_and_takes_it_away_again() {
        assert_eq!(
            format("Say [hello] now", Format::Bold),
            "Say **[hello]** now"
        );
        assert_eq!(
            format("Say **[hello]** now", Format::Bold),
            "Say [hello] now"
        );
        // Selecting the markers too.
        assert_eq!(
            format("Say [**hello**] now", Format::Bold),
            "Say [hello] now"
        );
        // Spaces at the ends stay outside.
        assert_eq!(
            format("Say[ hello ]now", Format::Italic),
            "Say *[hello]* now"
        );
        assert_eq!(format("[a\nb]", Format::Strikethrough), "~~[a~~\n~~b]~~");
        // Past a list marker.
        assert_eq!(format("[- one\n- two]", Format::Code), "- `[one`\n- `two]`");
        assert_eq!(format("Only[   ]space", Format::Bold), "Only[   ]space");
    }

    #[test]
    fn formats_with_nothing_selected() {
        // Inside a word: the word.
        assert_eq!(format("Say hel|lo now", Format::Bold), "Say **hel|lo** now");
        // Elsewhere: markers to type between, and the same again takes them out.
        assert_eq!(format("Say |", Format::Bold), "Say **|**");
        assert_eq!(format("Say **|**", Format::Bold), "Say |");
        assert_eq!(format("Say *|*", Format::Italic), "Say |");
        // At the end of bold text: out past the marker, to type on unformatted.
        assert_eq!(format("Say **hello|**", Format::Bold), "Say **hello**|");
        // Inside it: no longer bold.
        assert_eq!(format("Say **hel|lo**", Format::Bold), "Say hel|lo");
        assert_eq!(format("`co|de`", Format::Code), "co|de");
    }

    #[test]
    fn toggles_headings() {
        assert_eq!(heading("Ti|tle", 1), "# Ti|tle");
        assert_eq!(heading("# Ti|tle", 1), "Ti|tle");
        assert_eq!(heading("# Ti|tle", 2), "## Ti|tle");
        assert_eq!(heading("- Ti|tle", 3), "### Ti|tle");
        assert_eq!(heading("## Ti|tle", 0), "Ti|tle");
        assert_eq!(heading("[One\nTwo]", 2), "[## One\n## Two]");
        // A cursor in the marker goes after it.
        assert_eq!(heading("#| Title", 2), "## |Title");
    }

    #[test]
    fn toggles_lists() {
        assert_eq!(list("It|em", false), "- It|em");
        assert_eq!(list("- It|em", false), "It|em");
        assert_eq!(list("|", false), "- |");
        assert_eq!(
            list("[One\nTwo\n\nThree]", true),
            "[1. One\n2. Two\n\n3. Three]"
        );
        assert_eq!(list("[1. One\n2. Two]", true), "[One\nTwo]");
        // Bullets become numbers, keeping their level.
        assert_eq!(list("[- One\n  - Two]", true), "[1. One\n  2. Two]");
        assert_eq!(list("[- One\nTwo]", false), "[- One\n- Two]");
        // A selection of whole lines, up to the start of the next one.
        assert_eq!(list("[One\n]Two", false), "[- One\n]Two");
    }

    #[test]
    fn return_continues_a_list() {
        assert_eq!(newline("- one|").as_deref(), Some("- one\n- |"));
        assert_eq!(newline("  * one|").as_deref(), Some("  * one\n  * |"));
        assert_eq!(newline("9. nine|").as_deref(), Some("9. nine\n10. |"));
        assert_eq!(newline("1) on|e").as_deref(), Some("1) on\n2) |e"));
        // The numbers after a new item go up, past nested items, and only in its own list.
        assert_eq!(
            newline("1. one\n2. two|\n3. three").as_deref(),
            Some("1. one\n2. two\n3. |\n4. three")
        );
        assert_eq!(
            newline("1. a|\n   - x\n2. b\n\n3. c\n\nText\n\n1. new").as_deref(),
            Some("1. a\n2. |\n   - x\n3. b\n\n4. c\n\nText\n\n1. new")
        );
        // An empty item ends the list.
        assert_eq!(newline("- one\n- |").as_deref(), Some("- one\n\n|"));
        assert_eq!(newline("Plain|"), None);
        assert_eq!(newline("|- one"), None);
    }

    #[test]
    fn backspace_takes_a_marker_away() {
        let text = "- one\n12. two";
        let document = Document::parse(text);
        assert_eq!(
            backspace_list_marker(&document, &(2..2)).map(|edit| apply(text, edit)),
            Some("|one\n12. two".to_string())
        );
        assert_eq!(
            backspace_list_marker(&document, &(10..10)).map(|edit| apply(text, edit)),
            Some("- one\n|two".to_string())
        );
        assert_eq!(backspace_list_marker(&document, &(3..3)), None);
    }

    #[test]
    fn plain_text_drops_the_markdown() {
        assert_eq!(
            plain_text("# Day\n\nA **good** day with `code`.\n\n- one\n- two")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
            "Day A good day with code. one two"
        );
    }
}
