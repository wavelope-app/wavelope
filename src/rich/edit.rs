//! Writing rich text: what the text field does to it as it's edited. Plain functions over the
//! model, so they're tested without gpui.
//!
//! The text field keeps the text as a string (its editing, IME, selection and spelling work on
//! that), and the paragraphs and spans beside it: each edit of the string goes through
//! `Rich::replace` (or `replace_with`, for rich text pasted), which keeps them in step.

use std::ops::Range;

use super::{Kind, Paragraph, Rich, Span, Style};

impl Rich {
    /// Replaces `range` with `text`, its line breaks starting paragraphs. What's inserted gets
    /// `styles` (the typing style: `typing_styles`).
    ///
    /// Spans move with the text, and lose what's taken out. A paragraph split goes on in one
    /// of its kind (a list's next item; a heading's, unless the heading was split at its end:
    /// text then), in as many quotes; paragraphs joined take the first one's kind.
    pub fn replace(&mut self, range: Range<usize>, text: &str, styles: &[Style]) {
        let mut fragment = Rich::plain(text);
        for line in fragment.lines().collect::<Vec<_>>() {
            if !line.is_empty() {
                for style in styles {
                    fragment.spans.push(Span {
                        range: line.clone(),
                        style: style.clone(),
                    });
                }
            }
        }
        self.replace_with(range, &fragment, false);
    }

    /// Replaces `range` with `fragment`. With `kinds`, its paragraphs keep their kinds (rich
    /// text pasted), its first one too when it starts a paragraph that's empty before it, and
    /// its quotes add to the paragraph's; otherwise they take the kind of the paragraph they're
    /// written into (`replace`).
    pub fn replace_with(&mut self, range: Range<usize>, fragment: &Rich, kinds: bool) {
        let range = range.start.min(self.text.len())..range.end.min(self.text.len());
        let first = self.line_at(range.start);
        let last = self.line_at(range.end);
        let lines: Vec<Range<usize>> = self.lines().collect();
        let host = self.paragraphs.get(first).cloned().unwrap_or_default();
        let before = &self.text[lines[first].start..range.start];
        let after = &self.text[range.end..lines[last].end];
        let count = fragment.paragraphs.len().max(1);
        let mut paragraphs = Vec::with_capacity(count);
        for index in 0..count {
            let from = fragment.paragraphs.get(index).cloned().unwrap_or_default();
            // A first paragraph pasted into an empty one brings its kind, but not plain text's:
            // pasted into a list's item, plain text stays in the list.
            let brings = index > 0 || (before.trim().is_empty() && !from.kind.is_text());
            let paragraph = if kinds && brings {
                Paragraph {
                    kind: from.kind,
                    quote: host.quote.saturating_add(from.quote),
                }
            } else if index == 0 {
                host.clone()
            } else {
                Paragraph {
                    kind: next_kind(&host.kind, after.is_empty() && index + 1 == count),
                    quote: host.quote,
                }
            };
            paragraphs.push(paragraph);
        }
        self.paragraphs
            .splice(first..=last.min(lines.len() - 1), paragraphs);

        let inserted = fragment.text.len();
        let moved = |offset: usize, end: bool| {
            if offset < range.start || (offset == range.start && end) {
                offset
            } else if offset >= range.end {
                offset - range.len() + inserted
            } else if end {
                range.start
            } else {
                range.start + inserted
            }
        };
        let mut spans: Vec<Span> = self
            .spans
            .iter()
            .map(|span| Span {
                range: moved(span.range.start, false)..moved(span.range.end, true),
                style: span.style.clone(),
            })
            .filter(|span| !span.range.is_empty())
            .collect();
        spans.extend(fragment.spans.iter().map(|span| Span {
            range: span.range.start + range.start..span.range.end + range.start,
            style: span.style.clone(),
        }));
        self.text.replace_range(range.clone(), &fragment.text);
        self.spans = spans;
        self.normalize();
    }

    /// The styles typing at `offset` continues: bold, italic, struck through and monospaced
    /// over the character before it (or after it, at the start of a paragraph). Not a link: a
    /// link doesn't grow by what's typed after it.
    pub fn typing_styles(&self, offset: usize) -> Vec<Style> {
        let at_start = offset == 0 || self.text.as_bytes().get(offset - 1) == Some(&b'\n');
        let mut styles: Vec<Style> = Vec::new();
        for span in &self.spans {
            let over = if at_start {
                span.range.start == offset && offset < span.range.end
            } else {
                span.range.start < offset && offset <= span.range.end
            };
            let typed = matches!(
                span.style,
                Style::Bold | Style::Italic | Style::Strike | Style::Mono
            );
            if over && typed && !styles.contains(&span.style) {
                styles.push(span.style.clone());
            }
        }
        styles
    }

    /// Whether all the text in `range` (its line breaks aside) has `style`.
    pub fn has_style(&self, range: Range<usize>, style: &Style) -> bool {
        let mut covered = vec![false; range.len()];
        for span in self.spans.iter().filter(|span| &span.style == style) {
            for offset in span.range.start.max(range.start)..span.range.end.min(range.end) {
                covered[offset - range.start] = true;
            }
        }
        let bytes = &self.text.as_bytes()[range.clone()];
        !range.is_empty()
            && covered
                .iter()
                .zip(bytes)
                .all(|(covered, byte)| *covered || *byte == b'\n')
    }

    /// Puts `style` over `range`, or takes it off if all of it has it (⌘B, ⌘I…). A link's
    /// URL comes with it: taking a link off takes off any.
    pub fn toggle_style(&mut self, range: Range<usize>, style: Style) {
        if range.is_empty() {
            return;
        }
        let link = matches!(style, Style::Link(_));
        let same = |other: &Style| match (other, &style) {
            (Style::Link(_), Style::Link(_)) => true,
            _ => *other == style,
        };
        let all = if link {
            self.spans.iter().any(|span| {
                matches!(span.style, Style::Link(_))
                    && span.range.start < range.end
                    && range.start < span.range.end
            })
        } else {
            self.has_style(range.clone(), &style)
        };
        // Off where it's over `range` (all of a link's URL, to put the new one on).
        let mut spans = Vec::new();
        for span in self.spans.drain(..) {
            let overlaps = span.range.start < range.end && range.start < span.range.end;
            if !(same(&span.style) && overlaps) {
                spans.push(span);
                continue;
            }
            // A link goes whole.
            if link && all {
                continue;
            }
            if span.range.start < range.start {
                spans.push(Span {
                    range: span.range.start..range.start,
                    style: span.style.clone(),
                });
            }
            if range.end < span.range.end {
                spans.push(Span {
                    range: range.end..span.range.end,
                    style: span.style,
                });
            }
        }
        if !all {
            spans.push(Span { range, style });
        }
        self.spans = spans;
        self.normalize();
    }

    /// Links `range` to `url` (⌘K's popup, `TextField::open_link_popup`), over any link there:
    /// a link it covers goes, one it covers part of keeps the rest. With no URL, takes off the
    /// links over `range`, each whole, leaving the words.
    pub fn set_link(&mut self, range: Range<usize>, url: Option<String>) {
        if range.is_empty() {
            return;
        }
        let mut spans = Vec::new();
        for span in self.spans.drain(..) {
            let overlaps = span.range.start < range.end && range.start < span.range.end;
            if !overlaps || !matches!(span.style, Style::Link(_)) {
                spans.push(span);
                continue;
            }
            if url.is_none() {
                continue;
            }
            if span.range.start < range.start {
                spans.push(Span {
                    range: span.range.start..range.start,
                    style: span.style.clone(),
                });
            }
            if range.end < span.range.end {
                spans.push(Span {
                    range: range.end..span.range.end,
                    style: span.style,
                });
            }
        }
        if let Some(url) = url {
            spans.push(Span {
                range,
                style: Style::Link(url),
            });
        }
        self.spans = spans;
        self.normalize();
    }

    /// Takes bold, italic, struck through, monospaced and links off `range` (⌘\): a link goes
    /// whole, as ⌘K takes it off. Images stay.
    pub fn unstyle(&mut self, range: Range<usize>) {
        let mut spans = Vec::new();
        for span in self.spans.drain(..) {
            let overlaps = span.range.start < range.end && range.start < span.range.end;
            if !overlaps || matches!(span.style, Style::Image(_)) {
                spans.push(span);
                continue;
            }
            if matches!(span.style, Style::Link(_)) {
                continue;
            }
            if span.range.start < range.start {
                spans.push(Span {
                    range: span.range.start..range.start,
                    style: span.style.clone(),
                });
            }
            if range.end < span.range.end {
                spans.push(Span {
                    range: range.end..span.range.end,
                    style: span.style,
                });
            }
        }
        self.spans = spans;
        self.normalize();
    }

    /// A URL just typed, before `offset` (`https://…`, `http://…`, `www.…`), made a link, if it
    /// isn't one yet. Returns whether it made one.
    pub fn link_url_before(&mut self, offset: usize) -> bool {
        let line_start = self.text[..offset].rfind('\n').map_or(0, |at| at + 1);
        let start = self.text[line_start..offset]
            .rfind(char::is_whitespace)
            .map_or(line_start, |at| line_start + at + 1);
        let word = &self.text[start..offset];
        let word = word.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '\'', '"']);
        let url = if word.starts_with("https://") || word.starts_with("http://") {
            word.to_string()
        } else if word.starts_with("www.") && word.len() > 4 {
            format!("https://{word}")
        } else {
            return false;
        };
        let range = start..start + word.len();
        let linked = self.spans.iter().any(|span| {
            matches!(span.style, Style::Link(_))
                && span.range.start < range.end
                && range.start < span.range.end
        });
        if linked || url.len() <= "https://".len() {
            return false;
        }
        self.spans.push(Span {
            range,
            style: Style::Link(url),
        });
        self.normalize();
        true
    }

    /// The text in `range`, with what it's styled with and its paragraphs' kinds: what's copied.
    pub fn fragment(&self, range: Range<usize>) -> Rich {
        let first = self.line_at(range.start);
        let last = self.line_at(range.end);
        let spans = self
            .spans
            .iter()
            .filter(|span| span.range.start < range.end && range.start < span.range.end)
            .map(|span| Span {
                range: span.range.start.max(range.start) - range.start
                    ..span.range.end.min(range.end) - range.start,
                style: span.style.clone(),
            })
            .filter(|span| !span.range.is_empty())
            .collect();
        Rich {
            text: self.text[range].to_string(),
            paragraphs: self.paragraphs[first..=last.min(self.paragraphs.len() - 1)].to_vec(),
            spans,
        }
    }

    /// Every URL in `range` made a link (plain text pasted).
    pub fn link_urls(&mut self, range: Range<usize>) {
        let ends: Vec<usize> = self.text[range.clone()]
            .char_indices()
            .filter(|(_, c)| c.is_whitespace())
            .map(|(at, _)| range.start + at)
            .chain([range.end])
            .collect();
        for end in ends {
            self.link_url_before(end);
        }
    }

    /// Spans cut at line breaks, empty ones gone, and the same style over touching or
    /// overlapping stretches made one; in order of where they start.
    pub(super) fn normalize(&mut self) {
        let mut spans: Vec<Span> = Vec::new();
        for span in self.spans.drain(..) {
            let range = span.range.start.min(self.text.len())..span.range.end.min(self.text.len());
            let mut start = range.start;
            for (at, _) in self.text[range.clone()].match_indices('\n') {
                let end = range.start + at;
                if start < end {
                    spans.push(Span {
                        range: start..end,
                        style: span.style.clone(),
                    });
                }
                start = end + 1;
            }
            if start < range.end {
                spans.push(Span {
                    range: start..range.end,
                    style: span.style,
                });
            }
        }
        spans.sort_by_key(|span| (span.range.start, span.range.end));
        let mut merged: Vec<Span> = Vec::new();
        for span in spans {
            // An image is its own: two side by side stay two.
            let joins = |other: &Span| {
                other.style == span.style
                    && !matches!(span.style, Style::Image(_))
                    && other.range.end >= span.range.start
                    && !self.text[other.range.end.min(span.range.start)..span.range.start]
                        .contains('\n')
            };
            match merged.iter_mut().rev().find(|other| joins(other)) {
                Some(other) => other.range.end = other.range.end.max(span.range.end),
                None => merged.push(span),
            }
        }
        merged.sort_by_key(|span| (span.range.start, span.range.end));
        self.spans = merged;
    }
}

/// The kind of a paragraph that goes on from one of `kind`, split: a list's next item, or a
/// heading's rest. `at_end`: the split was at the end (nothing of it goes on): after a heading,
/// text.
fn next_kind(kind: &Kind, at_end: bool) -> Kind {
    match kind {
        Kind::Item {
            depth, numbered, ..
        } => Kind::Item {
            depth: *depth,
            numbered: *numbered,
            continued: false,
        },
        Kind::Heading(_) if at_end => Kind::Text,
        Kind::Heading(level) => Kind::Heading(*level),
        Kind::Text | Kind::Row { .. } => Kind::Text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(numbered: bool) -> Kind {
        Kind::Item {
            depth: 0,
            numbered,
            continued: false,
        }
    }

    fn styled(rich: &Rich, style: &Style) -> Vec<String> {
        rich.spans
            .iter()
            .filter(|span| &span.style == style)
            .map(|span| rich.text[span.range.clone()].to_string())
            .collect()
    }

    #[test]
    fn typing_moves_spans_and_carries_the_style_on() {
        let mut rich = Rich::plain("Hello world");
        rich.toggle_style(6..11, Style::Bold);
        assert_eq!(styled(&rich, &Style::Bold), ["world"]);
        // Typed after it: bold too.
        let styles = rich.typing_styles(11);
        rich.replace(11..11, "s!", &styles);
        assert_eq!(styled(&rich, &Style::Bold), ["worlds!"]);
        // Typed before it: moves it.
        rich.replace(0..0, "Oh. ", &rich.typing_styles(0));
        assert_eq!(rich.text, "Oh. Hello worlds!");
        assert_eq!(styled(&rich, &Style::Bold), ["worlds!"]);
        // Taken out from the middle of it.
        rich.replace(15..16, "", &[]);
        assert_eq!(styled(&rich, &Style::Bold), ["world!"]);
        // A link doesn't grow by what's typed after it.
        let mut rich = Rich::plain("see x");
        rich.toggle_style(4..5, Style::Link("https://x.example".into()));
        assert!(rich.typing_styles(5).is_empty());
    }

    #[test]
    fn a_line_break_splits_a_span_and_a_paragraph() {
        let mut rich = Rich::plain("one two");
        rich.toggle_style(0..7, Style::Italic);
        rich.replace(3..4, "\n", &rich.typing_styles(3));
        assert_eq!(rich.text, "one\ntwo");
        assert_eq!(styled(&rich, &Style::Italic), ["one", "two"]);
        assert_eq!(rich.paragraphs.len(), 2);
        // Joined again: one span.
        rich.replace(3..4, " ", &[]);
        assert_eq!(rich.paragraphs.len(), 1);
        assert_eq!(styled(&rich, &Style::Italic), ["one", "two"]);
        // Over all of it (the space wasn't): on; again, off.
        rich.toggle_style(0..7, Style::Italic);
        assert_eq!(styled(&rich, &Style::Italic), ["one two"]);
        rich.toggle_style(0..7, Style::Italic);
        assert!(styled(&rich, &Style::Italic).is_empty());
    }

    #[test]
    fn return_goes_on_in_a_list_and_leaves_a_heading() {
        let mut rich = Rich::plain("Title\nfirst");
        rich.paragraphs[0].kind = Kind::Heading(1);
        rich.paragraphs[1].kind = item(false);
        rich.replace(11..11, "\n", &[]);
        assert_eq!(rich.paragraphs[2].kind, item(false));
        // At a heading's end: text after it.
        rich.replace(5..5, "\n", &[]);
        assert_eq!(rich.paragraphs[0].kind, Kind::Heading(1));
        assert_eq!(rich.paragraphs[1].kind, Kind::Text);
        // In the middle of one: two headings.
        rich.replace(2..2, "\n", &[]);
        assert_eq!(rich.text, "Ti\ntle\n\nfirst\n");
        assert_eq!(rich.paragraphs[1].kind, Kind::Heading(1));
        // Joined: the first's kind.
        let mut rich = Rich::plain("a\nb");
        rich.paragraphs[0].quote = 1;
        rich.paragraphs[1].kind = item(true);
        rich.replace(1..2, "", &[]);
        assert_eq!(
            rich.paragraphs,
            [Paragraph {
                kind: Kind::Text,
                quote: 1
            }]
        );
    }

    #[test]
    fn rich_text_pasted_keeps_its_kinds() {
        let mut pasted = Rich::plain("Heading\nitem");
        pasted.paragraphs[0].kind = Kind::Heading(2);
        pasted.paragraphs[1].kind = item(true);
        pasted.toggle_style(8..12, Style::Bold);
        // Into an empty paragraph: its kinds, quoted as deep as where it goes.
        let mut rich = Rich::plain("Before\n\nAfter");
        rich.paragraphs[1].quote = 1;
        rich.replace_with(7..7, &pasted, true);
        assert_eq!(rich.text, "Before\nHeading\nitem\nAfter");
        assert_eq!(rich.paragraphs[1].kind, Kind::Heading(2));
        assert_eq!(rich.paragraphs[1].quote, 1);
        assert_eq!(rich.paragraphs[2].kind, item(true));
        assert_eq!(styled(&rich, &Style::Bold), ["item"]);
        // In the middle of a paragraph: its first line takes that one's kind.
        let mut rich = Rich::plain("ab");
        rich.replace_with(1..1, &pasted, true);
        assert_eq!(rich.paragraphs[0].kind, Kind::Text);
        assert_eq!(rich.paragraphs[1].kind, item(true));
    }

    #[test]
    fn plain_text_pasted_into_a_list_stays_in_it() {
        let mut rich = Rich::plain("");
        rich.paragraphs[0].kind = item(false);
        rich.replace_with(0..0, &Rich::plain("one\ntwo"), true);
        assert_eq!(rich.paragraphs[0].kind, item(false));
        // A copy, and its links.
        let mut rich = Rich::plain("go to https://a.example now");
        rich.link_urls(0..rich.text.len());
        let copied = rich.fragment(3..24);
        assert_eq!(copied.text, "to https://a.example ");
        assert_eq!(copied.spans[0].range, 3..20);
    }

    #[test]
    fn a_url_typed_becomes_a_link() {
        let mut rich = Rich::plain("see https://example.com/a, ok");
        assert!(rich.link_url_before(25));
        assert_eq!(
            styled(&rich, &Style::Link("https://example.com/a".into())),
            ["https://example.com/a"]
        );
        assert!(!rich.link_url_before(25));
        let mut rich = Rich::plain("www.example.sk");
        assert!(rich.link_url_before(14));
        assert_eq!(
            rich.spans[0].style,
            Style::Link("https://www.example.sk".into())
        );
        assert!(!Rich::plain("hello").link_url_before(5));
    }

    #[test]
    fn a_link_toggles_off_whole() {
        let mut rich = Rich::plain("a link here");
        rich.toggle_style(2..6, Style::Link("https://a.example".into()));
        rich.toggle_style(3..4, Style::Link(String::new()));
        assert!(rich.spans.is_empty());
        // A new one over part of another: the new one there, the old one's rest stays.
        rich.toggle_style(2..6, Style::Link("https://a.example".into()));
        rich.spans.retain(|_| true);
        assert_eq!(
            styled(&rich, &Style::Link("https://a.example".into())),
            ["link"]
        );
    }
    #[test]
    fn a_link_set_over_text_replaces_the_links_there_and_none_takes_them_off_whole() {
        let a = || Style::Link("https://a.example".into());
        let b = || Style::Link("https://b.example".into());
        let mut rich = Rich::plain("see our site now");
        rich.toggle_style(4..7, Style::Bold);
        rich.set_link(4..12, Some("https://a.example".into()));
        assert_eq!(styled(&rich, &a()), ["our site"]);
        // Another URL for the same words: the one link, changed. Bold stays.
        rich.set_link(4..12, Some("https://b.example".into()));
        assert_eq!(styled(&rich, &b()), ["our site"]);
        assert!(styled(&rich, &a()).is_empty());
        assert_eq!(styled(&rich, &Style::Bold), ["our"]);
        // Over part of it: the rest keeps its URL.
        rich.set_link(8..16, Some("https://a.example".into()));
        assert_eq!(styled(&rich, &b()), ["our "]);
        assert_eq!(styled(&rich, &a()), ["site now"]);
        // None over part of either takes both off whole; the words and bold stay.
        rich.set_link(7..9, None);
        assert!(
            rich.spans
                .iter()
                .all(|span| !matches!(span.style, Style::Link(_)))
        );
        assert_eq!(rich.text, "see our site now");
        assert_eq!(styled(&rich, &Style::Bold), ["our"]);
        // Nothing to link: nothing changes.
        rich.set_link(3..3, Some("https://a.example".into()));
        assert!(styled(&rich, &a()).is_empty());
    }

    #[test]
    fn plain_text_takes_the_styles_off_the_selection_and_a_link_whole() {
        let mut rich = Rich::plain("bold and a link and a picture");
        rich.toggle_style(0..8, Style::Bold);
        rich.toggle_style(9..15, Style::Italic);
        rich.toggle_style(11..15, Style::Link("https://a.example".into()));
        rich.toggle_style(
            22..29,
            Style::Image(crate::rich::Picture::at("https://a.example/a.png")),
        );
        rich.unstyle(5..13);
        assert_eq!(styled(&rich, &Style::Bold), ["bold "]);
        assert_eq!(styled(&rich, &Style::Italic), ["nk"]);
        assert!(styled(&rich, &Style::Link("https://a.example".into())).is_empty());
        rich.unstyle(0..29);
        assert_eq!(rich.spans.len(), 1, "the picture stays");
    }
}
