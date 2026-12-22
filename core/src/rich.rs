//! Rich text: what a message's sheet shows, and what's written. One string, its paragraphs
//! between line breaks, each with its kind (text, a heading, a list item, a table's row) and how
//! many quotes it's in, and spans over the text: bold, italic, struck through, monospaced, a link,
//! an image. Mail comes in as HTML (`from_html`) or as text (`from_text`), and goes out as both
//! (`to_html`, `to_text`): there's no Markdown between them.
//!
//! A paragraph of the text is a line of the text field, so its editing, selection and spelling
//! work on a string. Between blocks there's an empty line, as there's a gap between paragraphs
//! in a browser; a line break in a paragraph is a line of its own, of the same kind.

mod edit;
mod forward;
mod from_html;
mod from_text;
mod headers;

use std::collections::HashMap;
use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::store::Email;

pub use forward::Forward;
pub use from_html::from_html;
pub use from_text::{TextFormat, from_text};
pub use headers::{FORWARD_PREFIXES, without_prefix};

/// The line a forward we write starts the message it forwards with (`format::forward_body`),
/// over its From, Date, Subject and To.
pub const FORWARD_MARKER: &str = "---------- Forwarded message ----------";

/// Stands for an image in the text: its chip's icon, drawn over it, with its alt text after it.
pub const IMAGE: char = '\u{FFFC}';

/// The dashes a sign-off may start with ("—Tom", "- Tom", "~Tom"): `Rich::sign_off`, and a
/// signature of mine that's one (`store::signature_block`).
pub const SIGN_OFF_DASHES: [char; 6] = ['-', '‐', '–', '—', '―', '~'];

/// An image smaller than this, in pixels, either way is no picture, not even an icon: a tracking
/// pixel, a spacer. It's left out where its HTML says its size (`from_html`), and not drawn where
/// it turns out to be once it's loaded (`text_field/pictures.rs`).
pub const TINY_IMAGE: f32 = 8.;

/// How square an image is to be to count as one (`is_small_square`): its shorter side at least
/// this much of its longer. A social network's icon is square, or nearly.
pub const SQUARE_ENOUGH: f32 = 0.75;

/// The most an image's menu, or Settings, leaves square images out up to (`is_small_square`), in
/// pixels: icons and badges, never a square photo.
pub const MOST_SMALL_SQUARE: u32 = 128;

/// An image `width` by `height` CSS pixels is square (or nearly: `SQUARE_ENOUGH`).
pub fn is_square(width: f32, height: f32) -> bool {
    let (long, short) = (width.max(height), width.min(height));
    long > 0. && short >= long * SQUARE_ENOUGH
}

/// An image `width` by `height` CSS pixels is a square one (`is_square`) as big as `limit` or
/// smaller: an icon (a social network's, say) a message's text leaves out, with the link around
/// it (`Rich::without_small_squares`, and where its size is known only once it's loaded,
/// `text_field/pictures.rs`). `limit` 0 leaves none out.
pub fn is_small_square(width: f32, height: f32, limit: u32) -> bool {
    is_square(width, height) && width.max(height) <= limit as f32
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rich {
    pub text: String,
    /// One for each line of `text` (`text.split('\n')`).
    pub paragraphs: Vec<Paragraph>,
    /// In order of where they start. None crosses a line break.
    pub spans: Vec<Span>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Paragraph {
    #[serde(default, skip_serializing_if = "Kind::is_text")]
    pub kind: Kind,
    /// How many quotes it's in: 0 for none.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub quote: u8,
}

fn is_zero(value: &u8) -> bool {
    *value == 0
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Text,
    /// 1–3: `h1`, `h2`, and the rest.
    Heading(u8),
    /// A list item: how deep (0 in the outermost list), numbered or not. `continued`: a line
    /// after a line break in it, with no marker.
    Item {
        depth: u8,
        numbered: bool,
        continued: bool,
    },
    /// A table's row, its cells separated by `\t` (which text never holds otherwise). `first`:
    /// the first row of its table; the rows after it, to the next first, share its columns.
    Row { cells: Vec<Cell>, first: bool },
}

impl Kind {
    pub fn is_text(&self) -> bool {
        *self == Kind::Text
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cell {
    pub align: Align,
    /// A header cell (`th`): bold.
    #[serde(default)]
    pub header: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub range: Range<usize>,
    pub style: Style,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Style {
    Bold,
    Italic,
    Strike,
    Mono,
    /// Its URL: `http`, `https` or `mailto`.
    Link(String),
    /// Over `IMAGE` and the alt text after it: a chip where images don't load (a click on it
    /// opening the image, or a link over it), the image itself where they do. With no alt text
    /// it's decoration: the image or nothing, never a chip (`Rich::without_decoration`).
    Image(Picture),
}

/// An image in the text (`Style::Image`): where it comes from, and how big its HTML makes it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "PictureForm")]
pub struct Picture {
    /// An `http(s)` URL, `cid:` for one of the message's attachments, or a `data:` URL, the image
    /// written into the HTML; empty for anything else (nothing to load or open).
    pub source: String,
    /// The size its HTML gives it, in CSS pixels, if it gives one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

impl Picture {
    /// An image from `source`, of no size given.
    pub fn at(source: &str) -> Self {
        Self {
            source: source.to_string(),
            ..Self::default()
        }
    }

    /// What a click on its chip opens: its URL in the browser, or its attachment. Not a `data:`
    /// URL, which is no page to open (and a browser opening one from mail is how phishing hides).
    pub fn link(&self) -> Option<&str> {
        let data =
            (self.source.get(..5)).is_some_and(|scheme| scheme.eq_ignore_ascii_case("data:"));
        (!self.source.is_empty() && !data).then_some(self.source.as_str())
    }
}

/// How a picture is kept: all of it, or its source alone (as mail stored before its size was).
#[derive(Deserialize)]
#[serde(untagged)]
enum PictureForm {
    Source(String),
    Whole {
        #[serde(default)]
        source: String,
        #[serde(default)]
        width: Option<u32>,
        #[serde(default)]
        height: Option<u32>,
    },
}

impl From<PictureForm> for Picture {
    fn from(form: PictureForm) -> Self {
        match form {
            PictureForm::Source(source) => Self::at(&source),
            PictureForm::Whole {
                source,
                width,
                height,
            } => Self {
                source,
                width,
                height,
            },
        }
    }
}

impl Rich {
    /// Text with no formatting: each line a paragraph.
    pub fn plain(text: &str) -> Self {
        Self {
            text: text.to_string(),
            paragraphs: vec![Paragraph::default(); text.split('\n').count()],
            spans: Vec::new(),
        }
    }

    /// Where each paragraph is in the text, without its line break.
    pub fn lines(&self) -> impl Iterator<Item = Range<usize>> + '_ {
        let mut start = 0;
        self.text.split('\n').map(move |line| {
            let range = start..start + line.len();
            start = range.end + 1;
            range
        })
    }

    /// The paragraph `offset` is in.
    pub fn line_at(&self, offset: usize) -> usize {
        self.text[..offset.min(self.text.len())]
            .bytes()
            .filter(|&byte| byte == b'\n')
            .count()
    }

    /// Nothing but white space.
    pub fn is_blank(&self) -> bool {
        self.text.chars().all(char::is_whitespace)
    }

    /// An image with no alt text: decoration, shown only as the image.
    pub fn is_decoration(&self, span: &Span) -> bool {
        matches!(span.style, Style::Image(_))
            && self.text.get(span.range.clone()) == Some(IMAGE.encode_utf8(&mut [0; 4]))
    }

    /// Without its decoration (`is_decoration`): what a sheet shows where images don't load, an
    /// image a chip. A paragraph that had only decoration in it goes, and an empty line next to
    /// it with it (paragraphs are an empty line apart, never two), as if it had never been there.
    pub fn without_decoration(&self) -> Rich {
        self.without_images(|span, _| self.is_decoration(span))
    }

    /// Without the images whose HTML says they're square and as big as `limit` or smaller
    /// (`is_small_square`): social networks' icons, say, never loaded. As decoration goes
    /// (`without_decoration`): with their alt text, and the link or paragraph they were alone in.
    pub fn without_small_squares(&self, limit: u32) -> Rich {
        self.without_images(|_, picture| {
            let (Some(width), Some(height)) = (picture.width, picture.height) else {
                return false;
            };
            is_small_square(width as f32, height as f32, limit)
        })
    }

    /// Without the images `leave_out` says (given each one's span and picture), and their alt
    /// text: a space beside one goes with it; a link around one alone, with nothing left to
    /// show, goes; a paragraph left with nothing but white space, or separators (`|`, `·`)
    /// between what's gone, goes too, and an empty line next to it with it.
    fn without_images(&self, leave_out: impl Fn(&Span, &Picture) -> bool) -> Rich {
        let gone: Vec<Range<usize>> = (self.spans.iter())
            .filter(|span| match &span.style {
                Style::Image(picture) => leave_out(span, picture),
                _ => false,
            })
            .map(|span| span.range.clone())
            .collect();
        if gone.is_empty() {
            return self.clone();
        }
        // All cut at once: mail may have thousands. From the last, so a space after one that
        // goes with the next isn't there for this one.
        let bytes = self.text.as_bytes();
        let mut cuts: Vec<Range<usize>> = Vec::with_capacity(gone.len());
        for range in gone.iter().rev() {
            let mut end = range.end;
            while let Some(next) = cuts.pop_if(|next| next.start <= end) {
                end = end.max(next.end);
            }
            // With a space beside it: the one after it, or before it at the end of a line.
            cuts.push(if bytes.get(end) == Some(&b' ') {
                range.start..end + 1
            } else if range.start > 0 && bytes[range.start - 1] == b' ' {
                range.start - 1..end
            } else {
                range.start..end
            });
        }
        cuts.reverse();
        let mut emptied: Vec<usize> = Vec::new();
        let mut lines = self.lines().enumerate();
        let mut line = lines.next();
        for range in &gone {
            while let Some((_, line_range)) = &line
                && line_range.end < range.start
            {
                line = lines.next();
            }
            if let Some((index, _)) = &line
                && emptied.last() != Some(index)
            {
                emptied.push(*index);
            }
        }
        let mut rich = self.clone();
        rich.splice(
            &cuts
                .into_iter()
                .map(|cut| (cut, String::new()))
                .collect::<Vec<_>>(),
        );
        rich.without_emptied(&emptied);
        rich
    }

    /// Takes out the paragraphs in `emptied` (in order) that images taken out left with nothing:
    /// white space, and what stood between them. An empty line left at the start or the end, or
    /// next to another, goes too.
    fn without_emptied(&mut self, emptied: &[usize]) {
        let lines: Vec<Range<usize>> = self.lines().collect();
        let blank = |index: usize| self.text[lines[index].clone()].trim().is_empty();
        let leftover = |index: usize| {
            (self.text[lines[index].clone()].chars())
                .all(|c| c.is_whitespace() || matches!(c, '|' | '·' | '•' | '/'))
        };
        let mut kept = vec![true; lines.len()];
        let mut count = lines.len();
        // From the last. The lines kept after the one looked at, the nearest last; and the one
        // looked at before.
        let mut after: Vec<usize> = Vec::new();
        let mut from = lines.len();
        for (place, &index) in emptied.iter().enumerate().rev() {
            after.extend((index + 1..from).rev().filter(|&line| kept[line]));
            from = index;
            if !leftover(index) || count == 1 {
                after.push(index);
                continue;
            }
            kept[index] = false;
            count -= 1;
            let extra = match after.last() {
                // An empty line before it that images left too is still to look at.
                None => {
                    (index.checked_sub(1)).filter(|line| place == 0 || emptied[place - 1] != *line)
                }
                Some(&next) if index == 0 || blank(index - 1) => Some(next),
                Some(_) => None,
            };
            if let Some(extra) = extra
                && count > 1
                && blank(extra)
            {
                kept[extra] = false;
                count -= 1;
                if after.last() == Some(&extra) {
                    after.pop();
                }
            }
        }
        if count == lines.len() {
            return;
        }
        // Each with its line break: the one after it, or before it when none's kept after it.
        let last = kept.iter().rposition(|&kept| kept).unwrap_or(0);
        let mut cuts: Vec<(Range<usize>, String)> = (0..last)
            .filter(|&index| !kept[index])
            .map(|index| (lines[index].start..lines[index + 1].start, String::new()))
            .collect();
        cuts.push((lines[last].end..self.text.len(), String::new()));
        let mut kept = kept.into_iter();
        self.paragraphs.retain(|_| kept.next().unwrap_or(true));
        self.splice(&cuts);
    }

    /// Its inline images (`cid:`, a message's attachments), by their content ids, with their alt
    /// text: empty for decoration. Decoration included: which of a message's attachments its
    /// text shows, whether its images load or not.
    pub fn inline_images(&self) -> HashMap<String, String> {
        let mut images: HashMap<String, String> = HashMap::new();
        for span in &self.spans {
            let Style::Image(picture) = &span.style else {
                continue;
            };
            let Some(content_id) = content_id(&picture.source) else {
                continue;
            };
            let alt = self.text[span.range.clone()].replace(IMAGE, "");
            let named = images.entry(content_id.to_string()).or_default();
            if named.is_empty() {
                *named = alt.trim().to_string();
            }
        }
        images
    }

    /// With its inline images (`cid:`) as `name` says, from the content id and alt text of each:
    /// kept (`None`), or in its place the text it gives. Empty, it's taken out as decoration is
    /// (`without_decoration`): a paragraph it was alone in goes with it.
    pub fn with_inline_images(&self, mut name: impl FnMut(&str, &str) -> Option<String>) -> Rich {
        let images: Vec<(Range<usize>, String, String)> = (self.spans.iter())
            .filter_map(|span| match &span.style {
                Style::Image(picture) => {
                    let content_id = content_id(&picture.source)?;
                    let alt = self.text[span.range.clone()].replace(IMAGE, "");
                    Some((span.range.clone(), content_id.to_string(), alt))
                }
                _ => None,
            })
            .collect();
        let mut taken_out = false;
        let mut edits: Vec<(Range<usize>, String)> = Vec::new();
        for (range, content_id, alt) in images {
            match name(&content_id, alt.trim()) {
                None => {}
                // Its alt text gone, it's decoration: taken out with the rest below.
                Some(text) if text.is_empty() => {
                    edits.push((range.start + IMAGE.len_utf8()..range.end, text));
                    taken_out = true;
                }
                Some(text) => edits.push((range, text.replace('\n', " "))),
            }
        }
        edits.retain(|(range, _)| !range.is_empty());
        let mut rich = self.clone();
        rich.splice(&edits);
        match taken_out {
            true => rich.without_decoration(),
            false => rich,
        }
    }

    /// Has text of its own, not only images' chips.
    pub fn has_text(&self) -> bool {
        !self.shown_text(0..self.text.len()).trim().is_empty()
    }

    /// The spans that start in `range`: they're in order of where they start, so a line's are
    /// found without going through them all.
    fn spans_from(&self, range: Range<usize>) -> &[Span] {
        spans_from(&self.spans, range)
    }

    /// The paragraphs in `lines`, on their own.
    pub fn slice(&self, lines: Range<usize>) -> Rich {
        let ranges: Vec<Range<usize>> = self.lines().collect();
        if lines.is_empty() || lines.start >= ranges.len() {
            return Rich::default();
        }
        let end = lines.end.min(ranges.len());
        let text_range = ranges[lines.start].start..ranges[end - 1].end;
        let spans = self
            .spans
            .iter()
            .filter(|span| text_range.start <= span.range.start && span.range.end <= text_range.end)
            .map(|span| Span {
                range: span.range.start - text_range.start..span.range.end - text_range.start,
                style: span.style.clone(),
            })
            .collect();
        Rich {
            text: self.text[text_range].to_string(),
            paragraphs: self.paragraphs[lines.start..end].to_vec(),
            spans,
        }
    }

    /// The quote at the end of a reply, to hide until it's asked for: its lines (as `lines()`
    /// counts them), from the line before it that says who wrote it ("On …, … wrote:", "Dňa …
    /// napísal(a):", which a text part may wrap over two lines when it's long: `wraps_into`), if
    /// there's one, to its last. Only blank lines or a signature may follow it. None when there's
    /// no such quote, when there's nothing above it (the message is all quote), or when it's a
    /// forward (a forward deeper in the quote, in a message it quotes, doesn't count).
    pub fn end_quote(&self) -> Option<Range<usize>> {
        self.quote_at_end(true)
    }

    /// The quote at the end of a reply being written (as `end_quote`), even with nothing written
    /// above it yet.
    pub fn reply_quote(&self) -> Option<Range<usize>> {
        self.quote_at_end(false)
    }

    /// What's written of a reply, and its quote at the end (`reply_quote`) with what follows it:
    /// the quote kept aside, hidden, while the reply is written. `with_quote` joins them again.
    pub fn split_reply_quote(&self) -> Option<(Rich, Rich)> {
        let quote = self.reply_quote()?;
        let written = self.slice(0..quote.start);
        Some((written, self.slice(quote.start..self.paragraphs.len())))
    }

    /// This, with `quote` (from `split_reply_quote`) after it again.
    pub fn with_quote(&self, quote: &Rich) -> Rich {
        if self.text.is_empty() {
            return quote.clone();
        }
        let mut rich = self.clone();
        rich.append(quote);
        rich
    }

    /// The quote at the end, with text above it (`text_above`) or not.
    fn quote_at_end(&self, text_above: bool) -> Option<Range<usize>> {
        let lines: Vec<Range<usize>> = self.lines().collect();
        // Empty (`Rich::default()`, what's above a forward with nothing written): its one line
        // has no paragraph.
        if lines.len() != self.paragraphs.len() {
            return None;
        }
        let line = |index: usize| &self.text[lines[index].clone()];
        let blank = |index: usize| is_blank_line(line(index));
        let quoted = |index: usize| self.paragraphs[index].quote > 0;
        // From the end: blank lines, and a signature with no quote in it.
        let mut end = lines.len();
        let after_quotes = (0..lines.len())
            .rposition(quoted)
            .map_or(0, |last| last + 1);
        if let Some(signature) =
            (after_quotes..lines.len()).rfind(|&index| line(index).trim_end() == "--")
        {
            end = signature;
        }
        while end > 0 && blank(end - 1) && !quoted(end - 1) {
            end -= 1;
        }
        // The names of the quoted message's attachments, after the quote, go with it (HEY's
        // `<photo.jpg>`).
        let mut last = end;
        while last > 0 && !quoted(last - 1) && (blank(last - 1) || is_file_name(line(last - 1))) {
            last -= 1;
        }
        if last == 0 || !quoted(last - 1) {
            // Not while writing: a line typed last isn't taken away.
            return if text_above {
                self.attribution_at_end(end)
            } else {
                None
            };
        }
        let mut start = last - 1;
        loop {
            while start > 0 && quoted(start - 1) {
                start -= 1;
            }
            // Parts of the quote with only blank lines between them are one (a mark a tracker
            // leaves between two blockquotes, say), or the quoted message's attachments by name
            // (HEY ends a quote before them and starts another after them, around its photos);
            // a line of text between them is an answer.
            let mut above = start;
            while above > 0
                && !quoted(above - 1)
                && (blank(above - 1) || is_file_name(line(above - 1)))
            {
                above -= 1;
            }
            if above < start && above > 0 && quoted(above - 1) {
                start = above - 1;
            } else {
                break;
            }
        }
        // Who wrote it, on the line before (past blank lines).
        let mut before = start;
        while before > 0 && blank(before - 1) {
            before -= 1;
        }
        if before > 0 && line(before - 1).trim_end().ends_with(':') {
            before -= 1;
            if before > 0
                && !quoted(before - 1)
                && !blank(before - 1)
                && wraps_into(line(before - 1), line(before))
            {
                before -= 1;
            }
            start = before;
        }
        // A forward: its marker just above the quote, in the block of lines that says who wrote
        // it (Gmail's From, Date, Subject and To under it), or in the quote's first lines. One
        // further down is in a message the quote quotes.
        let mut top = start;
        while top > 0 && start - top < FORWARD_HEADER && !blank(top - 1) && !quoted(top - 1) {
            top -= 1;
        }
        let forward = (top.min(start.saturating_sub(2))..(start + 3).min(end))
            .any(|index| headers::is_forward_marker(line(index)));
        let above = (0..start).any(|index| !blank(index));
        ((above || !text_above) && !forward).then_some(start..end)
    }

    /// The line that says who wrote a quote at the end (before `end`), with no quote under it
    /// (HEY's, quoting a message with nothing in it), and text above it: it's hidden as a quote
    /// would be.
    fn attribution_at_end(&self, end: usize) -> Option<Range<usize>> {
        let lines: Vec<Range<usize>> = self.lines().collect();
        let line = |index: usize| &self.text[lines[index].clone()];
        let last = end.checked_sub(1)?;
        if self.paragraphs[last].quote > 0
            || !says_who_wrote(line(last))
            || !(opens_attribution(line(last))
                || last > 0 && wraps_into(line(last - 1), line(last)))
        {
            return None;
        }
        let start = if last > 0 && wraps_into(line(last - 1), line(last)) {
            last - 1
        } else {
            last
        };
        (0..start)
            .any(|index| !is_blank_line(line(index)))
            .then_some(start..end)
    }

    /// Where the quote at the end (`end_quote`) folds away: the line after the last one of
    /// text above it, blank lines aside. The lines before it are the same whether the quote's
    /// hidden (`without_end_quote`) or shown, so what marks the quote stays put there.
    pub fn end_quote_fold(&self) -> Option<usize> {
        let quote = self.end_quote()?;
        let lines: Vec<Range<usize>> = self.lines().collect();
        let mut end = quote.start;
        while end > 0 && is_blank_line(&self.text[lines[end - 1].clone()]) {
            end -= 1;
        }
        Some(end)
    }

    /// Without the quote at the end (`end_quote`), and the blank lines before it: what a reply
    /// shows until its quote is asked for. Its signature, after the quote, stays.
    pub fn without_end_quote(&self) -> Option<Rich> {
        let quote = self.end_quote()?;
        let end = self.end_quote_fold()?;
        let lines = self.lines().count();
        let mut shown = self.slice(0..end);
        let rest = self.slice(quote.end..lines);
        if rest.has_text() {
            shown.append(&rest);
        }
        Some(shown)
    }

    /// The line that signs it off with its sender's name: the last of what's written, before a
    /// `-- ` signature and the quote at the end (`end_quote`), blank lines aside, with text above
    /// it. Their first name, the whole of it, or its first and last words, maybe after a dash
    /// ("—Tom", "- Tom Baker"), case and diacritics aside (`sign_offs`). `names`: theirs
    /// (as the From has it, as their contact does). None when it isn't one.
    pub fn sign_off(&self, names: &[impl AsRef<str>]) -> Option<usize> {
        let lines: Vec<Range<usize>> = self.lines().collect();
        if lines.len() != self.paragraphs.len() {
            return None;
        }
        let line = |index: usize| &self.text[lines[index].clone()];
        let signature = (0..lines.len())
            .find(|&index| line(index).trim_end() == "--" && self.paragraphs[index].quote == 0);
        let quote = self.end_quote().map(|quote| quote.start);
        let end = signature.into_iter().chain(quote).min();
        let last = (0..end.unwrap_or(lines.len()))
            .rev()
            .find(|&index| !is_blank_line(line(index)))?;
        let text_above = (0..last).any(|index| !is_blank_line(line(index)));
        let paragraph = &self.paragraphs[last];
        let signed = line(last)
            .trim()
            .trim_start_matches(SIGN_OFF_DASHES)
            .split_whitespace()
            .map(crate::contacts::fold)
            .collect::<Vec<_>>()
            .join(" ");
        let theirs = !signed.is_empty()
            && (names.iter()).any(|name| sign_offs(name.as_ref()).contains(&signed));
        (text_above && paragraph.quote == 0 && paragraph.kind.is_text() && theirs).then_some(last)
    }

    /// `other` after this, from a new paragraph.
    pub fn append(&mut self, other: &Rich) {
        let offset = self.text.len() + 1;
        self.text.push('\n');
        self.text.push_str(&other.text);
        self.paragraphs.extend(other.paragraphs.iter().cloned());
        self.spans.extend(other.spans.iter().map(|span| Span {
            range: span.range.start + offset..span.range.end + offset,
            style: span.style.clone(),
        }));
    }

    /// What's sent: this with `signature` at the end, after `-- ` (but for a sign-off), in
    /// paragraphs of their own (not in a list or a quote the text ends in; a `--` line it starts
    /// with not twice: `store::signature_block`). Blank lines at the end go.
    pub fn with_signature(&self, signature: &str) -> Rich {
        let mut rich = self.clone();
        while rich.paragraphs.len() > 1
            && rich
                .text
                .rsplit('\n')
                .next()
                .is_some_and(|line| line.trim().is_empty())
        {
            let at = rich.text.rfind('\n').unwrap_or(0);
            rich.text.truncate(at);
            rich.paragraphs.pop();
        }
        rich.normalize();
        let signature = crate::store::signature_block(signature);
        if !signature.is_empty() {
            rich.append(&Rich::plain(&format!("\n{signature}")));
        }
        rich
    }

    /// What's written of a forward, and the message it forwards: from the line ours starts it
    /// with (`FORWARD_MARKER`, `format::forward_body`), not in a quote, to the end. None without
    /// one.
    pub fn split_forward(&self) -> Option<(Rich, Rich)> {
        let start = self.lines().enumerate().position(|(index, line)| {
            self.paragraphs[index].quote == 0 && self.text[line].trim() == FORWARD_MARKER
        })?;
        Some((
            self.slice(0..start),
            self.slice(start..self.paragraphs.len()),
        ))
    }

    /// What's written, and what goes under the signature, apart from it: a reply's quote at its
    /// end (`split_reply_quote`), or the message a forward forwards (`split_forward`).
    pub fn split_under_signature(&self, reply: bool) -> Option<(Rich, Rich)> {
        if reply {
            self.split_reply_quote()
        } else {
            self.split_forward()
        }
    }

    /// What's sent: what's written, `signature` under it (`with_signature`), then what goes
    /// under the signature (`split_under_signature`: a reply's quote, a forward's message), a
    /// blank line apart. With nothing to go under it, as `with_signature`.
    pub fn with_signature_above(&self, signature: &str, reply: bool) -> Rich {
        let Some((written, quote)) = self.split_under_signature(reply) else {
            return self.with_signature(signature);
        };
        // Nothing written above it: a paragraph to start from (`slice` gives none).
        let written = if written.paragraphs.is_empty() {
            Rich::plain("")
        } else {
            written
        };
        let mut rich = written.with_signature(signature);
        rich.append(&Rich::plain(""));
        rich.append(&quote.with_signature(""));
        rich
    }

    /// The line a list shows for it, up to `limit` characters: its text, without quotes (and the
    /// line before one that says who wrote it), the signature, images and a table's tabs. The
    /// quote at the end goes as it folds away (`end_quote`), with the quoted message's
    /// attachments by name (HEY's `<photo.jpg>`).
    pub fn preview(&self, limit: usize) -> String {
        let lines: Vec<Range<usize>> = self.lines().collect();
        let end_quote = self.end_quote().unwrap_or_default();
        let mut kept: Vec<String> = Vec::new();
        // The next line with text after `index`.
        let next = |index: usize| {
            (index + 1..lines.len()).find(|&next| !self.text[lines[next].clone()].trim().is_empty())
        };
        // Who wrote a quote: a line ending in `:` with a quote under it.
        let says_who = |index: usize| {
            self.text[lines[index].clone()].trim_end().ends_with(':')
                && next(index)
                    .is_some_and(|next| self.paragraphs[next].quote > self.paragraphs[index].quote)
        };
        for (index, (line, paragraph)) in lines.iter().zip(&self.paragraphs).enumerate() {
            let text = self.shown_text(line.clone());
            // Not a quote's: what's under it goes on.
            if paragraph.quote == 0 && text.trim_end() == "--" {
                break;
            }
            // Its first half, when it's wrapped over two lines (`wraps_into`).
            let first_half = index + 1 < lines.len()
                && says_who(index + 1)
                && wraps_into(&text, &self.text[lines[index + 1].clone()]);
            if paragraph.quote > 0 || says_who(index) || first_half || end_quote.contains(&index) {
                continue;
            }
            kept.push(text);
        }
        let mut preview = kept
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if let Some((cut, _)) = preview.char_indices().nth(limit) {
            preview.truncate(cut);
        }
        preview
    }

    /// A line's text as it shows, without images.
    fn shown_text(&self, line: Range<usize>) -> String {
        let mut out = String::new();
        let mut at = line.start;
        for span in self.spans_from(line.clone()) {
            if matches!(span.style, Style::Image(_))
                && span.range.end <= line.end
                && span.range.start >= at
            {
                out.push_str(&self.text[at..span.range.start]);
                at = span.range.end;
            }
        }
        out.push_str(&self.text[at..line.end]);
        out.replace('\t', " ")
    }

    /// As the database keeps it (`emails.rich`).
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn from_json(json: &str) -> Option<Self> {
        let rich: Rich = serde_json::from_str(json).ok()?;
        if rich.paragraphs.len() != rich.text.split('\n').count() {
            return None;
        }
        let mut previous = 0;
        let mut image_end = 0;
        for span in &rich.spans {
            let text = rich.text.get(span.range.clone())?;
            if span.range.start < previous || text.contains('\n') {
                return None;
            }
            if matches!(span.style, Style::Image(_)) {
                if span.range.start < image_end || !text.starts_with(IMAGE) {
                    return None;
                }
                image_end = span.range.end;
            }
            previous = span.range.start;
        }
        Some(rich)
    }

    // MARK: Out

    /// The plain text: the text part of a message sent, and what search, previews and quoting
    /// read. List items as `- ` and `1. `, quotes as `> `, a table's cells between ` | `, links
    /// as `text <URL>`, images as `[alt]` (decoration as nothing).
    pub fn to_text(&self) -> String {
        if self.spans.iter().any(|span| self.is_decoration(span)) {
            return self.without_decoration().to_text();
        }
        let mut out = String::new();
        // `item_number` for each, without going back over the list: how many items before it at
        // each depth.
        let mut items: Vec<usize> = Vec::new();
        for (index, (line, paragraph)) in self.lines().zip(&self.paragraphs).enumerate() {
            if index > 0 {
                out.push('\n');
            }
            let text = self.inline_text(line.clone());
            if paragraph.quote > 0 {
                out.push_str(&">".repeat(paragraph.quote as usize));
                if !text.is_empty() {
                    out.push(' ');
                }
            }
            match &paragraph.kind {
                Kind::Item {
                    depth,
                    numbered,
                    continued,
                } => {
                    out.push_str(&"  ".repeat(*depth as usize));
                    items.resize(*depth as usize + 1, 0);
                    let before = &mut items[*depth as usize];
                    let marker = if *numbered {
                        format!("{}. ", *before + 1)
                    } else {
                        "- ".to_string()
                    };
                    *before += usize::from(!continued);
                    if *continued {
                        out.push_str(&" ".repeat(marker.len()));
                    } else {
                        out.push_str(&marker);
                    }
                    out.push_str(&text);
                }
                Kind::Row { .. } => out.push_str(&text.replace('\t', " | ")),
                Kind::Text | Kind::Heading(_) => out.push_str(&text),
            }
            if !matches!(paragraph.kind, Kind::Item { .. }) {
                items.clear();
            }
        }
        out.trim_end().to_string()
    }

    /// A line's text with its links and images written out.
    fn inline_text(&self, line: Range<usize>) -> String {
        let mut out = String::new();
        let mut at = line.start;
        let spans = self.spans_from(line.clone()).iter().filter(|span| {
            span.range.end <= line.end && matches!(span.style, Style::Link(_) | Style::Image(_))
        });
        for span in spans {
            if span.range.start < at {
                continue;
            }
            out.push_str(&self.text[at..span.range.start]);
            let text = self.text[span.range.clone()].replace(IMAGE, "");
            match &span.style {
                Style::Image(_) => out.push_str(&format!("[{}]", text.trim())),
                Style::Link(url) => {
                    // An image's link: the image says what it is.
                    let start = span.range.start;
                    let image = self.spans_from(start..start + 1).iter().any(|image| {
                        matches!(image.style, Style::Image(_)) && image.range == span.range
                    });
                    if image {
                        out.push_str(&format!("[{}]", text.trim()));
                    } else if shows_url(&text, url) {
                        out.push_str(url.strip_prefix("mailto:").unwrap_or(url));
                    } else {
                        out.push_str(&format!("{text} <{url}>"));
                    }
                }
                _ => {}
            }
            at = span.range.end;
        }
        out.push_str(&self.text[at..line.end]);
        out.replace(IMAGE, "")
    }

    /// Our subset of HTML: only our tags, and of attributes `href`, and an image's `src` and
    /// `alt`, a cell's `align`, a quote's `type="cite"`. What's sent, as the body of
    /// `to_html_document`.
    pub fn to_html(&self) -> String {
        let mut html = Html::default();
        let lines: Vec<Range<usize>> = self.lines().collect();
        for (index, (line, paragraph)) in lines.iter().zip(&self.paragraphs).enumerate() {
            let empty = self.text[line.clone()].trim().is_empty();
            if paragraph.kind.is_text() && empty {
                // A paragraph's end. Another empty line after it: an empty paragraph.
                let blank_before = index > 0
                    && self.paragraphs[index - 1].kind.is_text()
                    && self.text[lines[index - 1].clone()].trim().is_empty();
                html.close_blocks();
                html.quote(paragraph.quote);
                if blank_before {
                    html.out.push_str("<p><br></p>");
                }
                continue;
            }
            html.quote(paragraph.quote);
            // A row's is its cells', each on its own.
            let inline = match paragraph.kind {
                Kind::Row { .. } => String::new(),
                _ => self.inline_html(line.clone(), self.spans_from(line.clone())),
            };
            match &paragraph.kind {
                Kind::Text => {
                    html.close_lists();
                    html.close_table();
                    if html.paragraph {
                        html.out.push_str("<br>");
                    } else {
                        html.out.push_str("<p>");
                        html.paragraph = true;
                    }
                    html.out.push_str(&inline);
                }
                Kind::Heading(level) => {
                    html.close_blocks();
                    html.out
                        .push_str(&format!("<h{level}>{inline}</h{level}>", level = level));
                }
                Kind::Item {
                    depth,
                    numbered,
                    continued,
                } => {
                    html.close_paragraph();
                    html.close_table();
                    html.item(*depth as usize, *numbered, *continued);
                    html.out.push_str(&inline);
                }
                Kind::Row { cells, first } => {
                    html.close_paragraph();
                    html.close_lists();
                    if *first {
                        html.close_table();
                    }
                    if !html.table {
                        html.out.push_str("<table>");
                        html.table = true;
                    }
                    html.out.push_str("<tr>");
                    let mut start = line.start;
                    let spans = self.cell_spans(line.clone());
                    for (number, text) in self.text[line.clone()].split('\t').enumerate() {
                        let range = start..start + text.len();
                        start = range.end + 1;
                        let text = self.inline_html(range.clone(), spans_from(&spans, range));
                        let cell = cells.get(number).copied().unwrap_or_default();
                        let tag = if cell.header { "th" } else { "td" };
                        let align = match cell.align {
                            Align::Left => "",
                            Align::Center => " align=\"center\"",
                            Align::Right => " align=\"right\"",
                        };
                        html.out.push_str(&format!("<{tag}{align}>{text}</{tag}>"));
                    }
                    html.out.push_str("</tr>");
                }
            }
        }
        html.close_blocks();
        html.quote(0);
        html.out
    }

    /// A whole HTML document with `to_html` as its body.
    pub fn to_html_document(&self) -> String {
        format!(
            "<!DOCTYPE html><html><head><meta charset=\"utf-8\"></head><body>{}</body></html>",
            self.to_html()
        )
    }

    /// The spans over a row, cut at its cells' edges: what's selected and made bold may go over
    /// several.
    fn cell_spans(&self, row: Range<usize>) -> Vec<Span> {
        let mut spans: Vec<Span> = Vec::new();
        for span in self.spans_from(row) {
            let mut start = span.range.start;
            for text in self.text[span.range.clone()].split('\t') {
                spans.push(Span {
                    range: start..start + text.len(),
                    style: span.style.clone(),
                });
                start += text.len() + 1;
            }
        }
        spans.sort_by_key(|span| span.range.start);
        spans
    }

    /// The text in `line` as HTML, `spans` (those that start in it) as tags, nested.
    fn inline_html(&self, line: Range<usize>, spans: &[Span]) -> String {
        let spans: Vec<&Span> = (spans.iter())
            .filter(|span| span.range.end <= line.end && !span.range.is_empty())
            .collect();
        let mut next = spans.iter().copied().peekable();
        let mut boundaries: Vec<usize> = spans
            .iter()
            .flat_map(|span| [span.range.start, span.range.end])
            .chain([line.start, line.end])
            .collect();
        boundaries.sort_unstable();
        boundaries.dedup();
        let mut out = String::new();
        let mut open: Vec<&Span> = Vec::new();
        let mut active: Vec<&Span> = Vec::new();
        let mut previous_space = true;
        for pair in boundaries.windows(2) {
            let (start, end) = (pair[0], pair[1]);
            // The spans over this stretch, outermost first: links (so a link is one tag), then
            // the first, the longest.
            active.retain(|span| end <= span.range.end);
            while let Some(span) = next.next_if(|span| span.range.start <= start) {
                active.push(span);
            }
            active.sort_by_key(|span| {
                (
                    !matches!(span.style, Style::Link(_)),
                    span.range.start,
                    std::cmp::Reverse(span.range.end),
                )
            });
            let keep = open
                .iter()
                .zip(&active)
                .take_while(|(open, active)| std::ptr::eq(**open, **active))
                .count();
            while open.len() > keep {
                let span = open.pop().unwrap();
                out.push_str(close_tag(&span.style));
            }
            let mut image = None;
            for span in &active[keep..] {
                match &span.style {
                    Style::Image(picture) => image = Some((*span, picture)),
                    style => out.push_str(&open_tag(style)),
                }
                open.push(span);
            }
            if let Some((span, picture)) = image {
                // Its whole text at once, as `alt`.
                if span.range.start == start {
                    let alt = self.text[span.range.clone()].replace(IMAGE, "");
                    let size = [("width", picture.width), ("height", picture.height)]
                        .iter()
                        .filter_map(|(name, value)| Some(format!(" {name}=\"{}\"", (*value)?)))
                        .collect::<String>();
                    out.push_str(&format!(
                        "<img src=\"{}\" alt=\"{}\"{size}>",
                        escape(&picture.source, true),
                        escape(alt.trim(), true)
                    ));
                }
                continue;
            }
            for c in self.text[start..end].chars() {
                match c {
                    // Spaces one after another, or at the start: as HTML keeps them.
                    ' ' if previous_space => out.push_str("&nbsp;"),
                    '\u{a0}' => out.push_str("&nbsp;"),
                    c => out.push_str(&escape(&c.to_string(), false)),
                }
                previous_space = c == ' ';
            }
        }
        while let Some(span) = open.pop() {
            out.push_str(close_tag(&span.style));
        }
        out
    }
}

/// Those of `spans` (in order of where they start) that start in `range`.
fn spans_from(spans: &[Span], range: Range<usize>) -> &[Span] {
    let start = spans.partition_point(|span| span.range.start < range.start);
    let count = spans[start..].partition_point(|span| span.range.start < range.end);
    &spans[start..start + count]
}

/// The number the numbered list item `index` shows: one more than the item before it at its
/// depth, in the same list.
#[cfg(any(test, feature = "test-support"))]
pub fn item_number(paragraphs: &[Paragraph], index: usize) -> usize {
    let Some(Kind::Item { depth, .. }) = paragraphs.get(index).map(|p| &p.kind) else {
        return 0;
    };
    let mut number = 1;
    for paragraph in paragraphs[..index].iter().rev() {
        match paragraph.kind {
            Kind::Item {
                depth: other,
                continued,
                ..
            } if other == *depth => {
                if !continued {
                    number += 1;
                }
            }
            Kind::Item { depth: other, .. } if other > *depth => {}
            _ => break,
        }
    }
    number
}

/// A link written as its own URL, or as the start of it cut short with a `…` (`short_url`):
/// written out once in text. A word it happens to start with (`apple`, `https://apple.com/…`)
/// isn't it.
fn shows_url(text: &str, url: &str) -> bool {
    let bare = |url: &str| {
        let url = ["https://", "http://", "mailto:"]
            .iter()
            .find_map(|scheme| strip_start(url, scheme))
            .unwrap_or(url);
        let url = strip_start(url, "www.").unwrap_or(url);
        url.strip_suffix('/').unwrap_or(url).to_string()
    };
    let (shown, url) = (bare(text.trim()), bare(url));
    match shown.strip_suffix('…') {
        Some(start) => !start.is_empty() && strip_start(&url, start).is_some(),
        None => shown.eq_ignore_ascii_case(&url),
    }
}

/// `text` after `start`, if it starts with it, in any case.
fn strip_start<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let given = text.get(..start.len())?;
    given
        .eq_ignore_ascii_case(start)
        .then(|| &text[start.len()..])
}

fn open_tag(style: &Style) -> String {
    match style {
        Style::Bold => "<b>".into(),
        Style::Italic => "<i>".into(),
        Style::Strike => "<s>".into(),
        Style::Mono => "<code>".into(),
        Style::Link(url) => format!("<a href=\"{}\">", escape(url, true)),
        Style::Image(_) => String::new(),
    }
}

fn close_tag(style: &Style) -> &'static str {
    match style {
        Style::Bold => "</b>",
        Style::Italic => "</i>",
        Style::Strike => "</s>",
        Style::Mono => "</code>",
        Style::Link(_) => "</a>",
        Style::Image(_) => "",
    }
}

fn escape(text: &str, attribute: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

/// What `to_html` has open as it goes.
#[derive(Default)]
struct Html {
    out: String,
    quotes: u8,
    paragraph: bool,
    /// The lists open, outermost first: numbered or not.
    lists: Vec<bool>,
    table: bool,
}

impl Html {
    fn quote(&mut self, depth: u8) {
        if depth != self.quotes {
            self.close_blocks();
        }
        while self.quotes < depth {
            self.out.push_str("<blockquote type=\"cite\">");
            self.quotes += 1;
        }
        while self.quotes > depth {
            self.out.push_str("</blockquote>");
            self.quotes -= 1;
        }
    }

    fn close_paragraph(&mut self) {
        if self.paragraph {
            self.out.push_str("</p>");
            self.paragraph = false;
        }
    }

    fn close_lists(&mut self) {
        while let Some(numbered) = self.lists.pop() {
            self.out
                .push_str(if numbered { "</li></ol>" } else { "</li></ul>" });
        }
    }

    fn close_table(&mut self) {
        if self.table {
            self.out.push_str("</table>");
            self.table = false;
        }
    }

    fn close_blocks(&mut self) {
        self.close_paragraph();
        self.close_lists();
        self.close_table();
    }

    /// Opens a list item at `depth` (its lists too), or goes on with the one open.
    fn item(&mut self, depth: usize, numbered: bool, continued: bool) {
        if continued && self.lists.len() == depth + 1 {
            self.out.push_str("<br>");
            return;
        }
        while self.lists.len() > depth + 1 {
            let numbered = self.lists.pop().unwrap();
            self.out
                .push_str(if numbered { "</li></ol>" } else { "</li></ul>" });
        }
        if self.lists.len() == depth + 1 {
            if self.lists[depth] == numbered {
                self.out.push_str("</li><li>");
                return;
            }
            let other = self.lists.pop().unwrap();
            self.out
                .push_str(if other { "</li></ol>" } else { "</li></ul>" });
        }
        while self.lists.len() < depth + 1 {
            let tag = if numbered { "<ol><li>" } else { "<ul><li>" };
            self.out.push_str(tag);
            self.lists.push(numbered);
        }
    }
}

/// How many lines above a quote may say what it is: a forward's marker over its From, Date,
/// Subject, To and Cc.
const FORWARD_HEADER: usize = 6;

/// Nothing to read on the line: white space, decoration (an image with no alt text after it), or
/// the mark Gmail's read-tracking extensions leave in a message (Mailtrack's `ᐧ`, in white).
fn is_blank_line(line: &str) -> bool {
    line.chars()
        .all(|c| c.is_whitespace() || c == 'ᐧ' || c == IMAGE)
}

/// What someone named `name` may sign off with (`Rich::sign_off`), folded (`contacts::fold`):
/// the whole name, its first word, and its first and last words. Written last name first
/// ("Baker, Tom"), as if it were the other way round; after a comma otherwise ("Tom
/// Baker, PhD"), without what follows it. None for an address (a From with no name but it).
fn sign_offs(name: &str) -> Vec<String> {
    if name.contains('@') {
        return Vec::new();
    }
    let name = match name.split_once(',') {
        Some((last, first)) if !last.trim().contains(char::is_whitespace) => {
            format!("{first} {last}")
        }
        Some((name, _)) => name.to_string(),
        None => name.to_string(),
    };
    let words: Vec<String> = name.split_whitespace().map(crate::contacts::fold).collect();
    let (Some(first), Some(last)) = (words.first(), words.last()) else {
        return Vec::new();
    };
    vec![words.join(" "), first.clone(), format!("{first} {last}")]
}

/// The content id an inline image's source names (`cid:…`), one of its message's attachments.
pub fn content_id(source: &str) -> Option<&str> {
    let (scheme, content_id) = source.split_once(':')?;
    scheme.eq_ignore_ascii_case("cid").then_some(content_id)
}

/// A file's name in angle brackets, as HEY writes an attachment it leaves out: `<photo.jpg>`
/// (not an address).
fn is_file_name(line: &str) -> bool {
    let Some(name) = line
        .trim()
        .strip_prefix('<')
        .and_then(|line| line.strip_suffix('>'))
    else {
        return false;
    };
    let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
    !name.contains(['<', '>', '@'])
        && (1..=5).contains(&extension.len())
        && extension.chars().all(|c| c.is_ascii_alphanumeric())
}

/// The line that says who wrote a quote, wrapped over two in a text part: `first` is its start
/// and `second` (ending in `:`) its end. Gmail breaks in the address, after `<`; others after
/// the address (`… <jana@example.sk>` / `napísal(a):`) or before it (`… "Jana"` / `<jana@…>
/// wrote:`), or leave the verb alone (`wrote:`). Unless it's Gmail's, the first half starts as
/// such a line does (`On`, `Dňa`, a date) and the second ends in its verb (`says_who_wrote`).
fn wraps_into(first: &str, second: &str) -> bool {
    let (first, second) = (first.trim(), second.trim());
    if first.ends_with('<') {
        return true;
    }
    let broken =
        first.ends_with('>') || second.starts_with('<') || second.split_whitespace().count() == 1;
    broken && says_who_wrote(second) && opens_attribution(first) && !opens_attribution(second)
}

/// The end of the line that says who wrote a quote: its verb and the colon, in the languages
/// mail comes in here (English, Slovak, Czech) and a few more.
fn says_who_wrote(line: &str) -> bool {
    let line = line.trim_end().to_lowercase();
    [
        "wrote:",
        "napísal(a):",
        "napísala(a):",
        "napísal:",
        "napísala:",
        "napsal(a):",
        "napsal:",
        "napsala:",
        "schrieb:",
        "écrit :",
        "écrit:",
        "escribió:",
        "scrisse:",
        "schreef:",
    ]
    .iter()
    .any(|verb| line.ends_with(verb))
}

/// How the line that says who wrote a quote starts: "On …", "Dňa …", "Dne …", "Am …", "Le …",
/// or a date in its first words ("st 14. 10. 2026 o 15:02 …", "14. 10. 2026 v 9:30, …").
fn opens_attribution(line: &str) -> bool {
    let line = line.trim_start().to_lowercase();
    let opener = [
        "on ", "dňa ", "dna ", "dne ", "am ", "le ", "el ", "il ", "op ",
    ]
    .iter()
    .any(|opener| line.starts_with(opener));
    opener
        || line
            .split_whitespace()
            .take(3)
            .any(|word| word.starts_with(|c: char| c.is_ascii_digit()))
}

/// What the sheet of a message that came in shows, from its parts: its HTML part through our
/// subset (`from_html`) when it has text to show; otherwise its text part, tidied (`from_text`);
/// otherwise the HTML's images, if it has any. `None` when there's nothing to show.
pub fn incoming(text: &str, html: &str, format: TextFormat) -> Option<Rich> {
    let from_html = (!html.trim().is_empty()).then(|| from_html(html));
    if let Some(rich) = &from_html
        && rich.has_text()
    {
        return from_html;
    }
    let from_text = from_text(text, format);
    if !from_text.is_blank() {
        return Some(from_text);
    }
    from_html.filter(|rich| !rich.is_blank())
}

/// Only these links may leave the app, even in a message cached by an older version.
pub fn external_link(url: &str) -> bool {
    !url.chars().any(char::is_control)
        && ["http://", "https://", "mailto:"].iter().any(|prefix| {
            url.get(..prefix.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
                && url.len() > prefix.len()
        })
}

/// What a click at `offset` in text with `spans` opens: the link there, or the image's
/// (`Picture::link`: none for an image with nothing to open).
pub fn link_at(spans: &[Span], offset: usize) -> Option<&str> {
    let at = |span: &&Span| span.range.start <= offset && offset < span.range.end;
    let link = spans.iter().filter(at).find_map(|span| match &span.style {
        Style::Link(url) => Some(url.as_str()),
        _ => None,
    });
    link.or_else(|| {
        spans.iter().filter(at).find_map(|span| match &span.style {
            Style::Image(picture) => picture.link(),
            _ => None,
        })
    })
}

/// What `email`'s sheet shows: its rich text, or its body as text.
pub fn shown(email: &Email) -> Rich {
    email
        .rich
        .as_deref()
        .and_then(Rich::from_json)
        .unwrap_or_else(|| from_text(&email.body, TextFormat::default()))
}

// MARK: Building

/// Builds rich text from what's read in order (an HTML tree, the lines of a text part): text
/// with its white space collapsed or not, line breaks and blocks, spans opened and closed.
pub(crate) struct Builder {
    rich: Rich,
    /// Whether any text has been written: line breaks before it are dropped.
    started: bool,
    /// Line breaks owed before the next text: 1 a new line, 2 an empty line between too.
    breaks: u8,
    /// A space owed before the next text, from white space collapsed.
    space: bool,
    /// What a new line started now is.
    next: Paragraph,
    /// The styles open, and where each started in the line written to (`None`: not yet).
    open: Vec<(Style, Option<usize>)>,
}

impl Builder {
    pub fn new() -> Self {
        Self {
            rich: Rich::default(),
            started: false,
            breaks: 0,
            space: false,
            next: Paragraph::default(),
            open: Vec::new(),
        }
    }

    /// What a line started from now on is.
    pub fn set_next(&mut self, paragraph: Paragraph) {
        self.next = paragraph;
    }

    /// At least `breaks` line breaks before the next text: 1 for a new line, 2 for a new
    /// block, an empty line between.
    pub fn block(&mut self, breaks: u8) {
        self.breaks = self.breaks.max(breaks);
        self.space = false;
    }

    /// A line break (`<br>`): one more, to an empty line at most.
    pub fn line_break(&mut self) {
        self.breaks = (self.breaks + 1).min(2);
        self.space = false;
    }

    /// Starts a line for what comes next even if there's no text in it yet (a table's row, an
    /// empty cell first).
    pub fn begin_line(&mut self) {
        self.flush(true);
        self.space = false;
    }

    /// Text, its white space collapsed to one space (as HTML shows it) or kept.
    pub fn text(&mut self, text: &str, collapse: bool) {
        for c in text.chars() {
            // A no-break space keeps its place in a line, but doesn't start one: a paragraph of
            // `&nbsp;` is empty.
            let starts_line = self.breaks > 0 || self.line_is_empty();
            if c == '\n' && !collapse {
                self.line_break();
            } else if collapse && c.is_whitespace() && (c != '\u{a0}' || starts_line) {
                self.space = true;
            } else {
                self.flush(false);
                if self.space && !self.line_is_empty() {
                    self.rich.text.push(' ');
                }
                self.space = false;
                self.mark_open();
                self.rich.text.push(c);
            }
        }
    }

    /// The `\t` between a row's cells.
    pub fn cell_break(&mut self) {
        self.flush(false);
        self.space = false;
        // No span crosses from one cell to the next.
        self.end_line_spans();
        self.rich.text.push('\t');
    }

    /// An image: `IMAGE`, then its alt text (none: decoration).
    pub fn image(&mut self, alt: &str, picture: Picture) {
        self.flush(false);
        if self.space && !self.line_is_empty() {
            self.rich.text.push(' ');
        }
        let start = self.rich.text.len();
        self.rich.text.push(IMAGE);
        self.rich
            .text
            .push_str(&alt.split_whitespace().collect::<Vec<_>>().join(" "));
        let end = self.rich.text.len();
        for (_, open_at) in &mut self.open {
            open_at.get_or_insert(start);
        }
        // A chip and what comes after it, another chip say, have a space between them.
        self.space = true;
        self.rich.spans.push(Span {
            range: start..end,
            style: Style::Image(picture),
        });
    }

    pub fn open(&mut self, style: Style) {
        self.open.push((style, None));
    }

    /// Text with spans over it (by offsets in `text`), kept as it is.
    pub fn styled(&mut self, text: &str, spans: &[(Range<usize>, Style)]) {
        // Where each starts and ends, in order: what ends somewhere before what starts there,
        // the last opened closed first.
        let mut edges: Vec<(usize, bool, usize)> = Vec::with_capacity(spans.len() * 2);
        for (index, (range, _)) in spans.iter().enumerate() {
            if range.is_empty() {
                continue;
            }
            edges.push((range.start, true, index));
            edges.push((range.end, false, spans.len() - index));
        }
        edges.sort_unstable();
        let mut at = 0;
        for (offset, starts, index) in edges {
            self.text(&text[at..offset], false);
            at = offset;
            match starts {
                true => self.open(spans[index].1.clone()),
                false => self.close(&spans[spans.len() - index].1),
            }
        }
        self.text(&text[at..], false);
    }

    /// Closes the last style opened that's `style` (by kind, for a link whatever its URL).
    pub fn close(&mut self, style: &Style) {
        let same = |open: &Style| std::mem::discriminant(open) == std::mem::discriminant(style);
        if let Some(index) = self.open.iter().rposition(|(open, _)| same(open)) {
            let (style, start) = self.open.remove(index);
            if let Some(start) = start {
                self.push_span(start, style);
            }
        }
    }

    pub fn finish(mut self) -> Rich {
        self.end_line_spans();
        // A paragraph for an empty text too.
        if self.rich.paragraphs.is_empty() {
            self.rich.paragraphs.push(Paragraph::default());
        }
        let mut rich = self.rich;
        rich.spans.sort_by_key(|span| span.range.start);
        rich
    }

    fn line_is_empty(&self) -> bool {
        self.rich.text.is_empty() || self.rich.text.ends_with(['\n', '\t'])
    }

    /// Writes the line breaks owed, if any, starting the next line; `force`: starts the first
    /// line, or a new one where there's text already, even without breaks owed.
    fn flush(&mut self, force: bool) {
        if !self.started {
            self.started = true;
            self.breaks = 0;
            self.rich.paragraphs.push(self.next.clone());
        } else if self.breaks > 0 || (force && !self.line_is_empty()) {
            self.end_line_spans();
            let next_quote = self.next.quote;
            if self.breaks >= 2 {
                let quote = self
                    .rich
                    .paragraphs
                    .last()
                    .map_or(0, |last| last.quote.min(next_quote));
                self.rich.text.push('\n');
                self.rich.paragraphs.push(Paragraph {
                    kind: Kind::Text,
                    quote,
                });
            }
            self.rich.text.push('\n');
            self.rich.paragraphs.push(self.next.clone());
            self.breaks = 0;
        } else {
            return;
        }
        self.space = false;
        if let Kind::Item { continued, .. } = &mut self.next.kind {
            // The item's later lines have no marker.
            *continued = true;
        }
        if let Kind::Row { first, .. } = &mut self.next.kind {
            *first = false;
        }
    }

    /// At a line's end, the spans open end there; they go on in the next line.
    fn end_line_spans(&mut self) {
        let open = std::mem::take(&mut self.open);
        for (style, start) in &open {
            if let Some(start) = start {
                self.push_span(*start, style.clone());
            }
        }
        self.open = open.into_iter().map(|(style, _)| (style, None)).collect();
    }

    fn push_span(&mut self, start: usize, style: Style) {
        let end = self.rich.text.len();
        if start < end && !self.rich.text[start..end].trim().is_empty() {
            let text = &self.rich.text[start..end];
            // Not over the white space at its ends.
            let start = start + (text.len() - text.trim_start().len());
            let end = end - (text.len() - text.trim_end().len());
            self.rich.spans.push(Span {
                range: start..end,
                style,
            });
        }
    }

    /// Marks where text written from here on starts, for the styles open (called before each
    /// piece of text: a style opened before any text starts where its text does).
    fn mark_open(&mut self) {
        let at = self.rich.text.len();
        for (_, open_at) in &mut self.open {
            open_at.get_or_insert(at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mail is anyone's: a message made to take forever is read, listed and answered like any
    /// other. The time allowed is many times what it takes, in a debug build on a busy Mac; each
    /// of these took minutes, or hours, when its work grew with the square of its length.
    #[test]
    #[allow(clippy::disallowed_methods)] // Real time: how long the work takes.
    fn hostile_mail_is_read_in_time() {
        let html = |html: String| incoming("", &html, TextFormat::default());
        let text = |text: String| incoming(&text, "", TextFormat::default());
        let nested = |tag: &str, count: usize| {
            format!(
                "{}text{}",
                format!("<{tag}>").repeat(count),
                format!("</{tag}>").repeat(count)
            )
        };
        type Case<'a> = (&'a str, Box<dyn Fn() -> Option<Rich> + 'a>);
        let cases: Vec<Case> = vec![
            (
                "images in a line",
                Box::new(|| {
                    html(format!(
                        "Hi {}",
                        "<img src='https://x/a' alt=''> ".repeat(5_000)
                    ))
                }),
            ),
            (
                "images in paragraphs",
                Box::new(|| {
                    html(format!(
                        "Hi {}",
                        "<p><img src='https://x/a' alt=''></p>".repeat(5_000)
                    ))
                }),
            ),
            (
                "rules hiding things",
                Box::new(|| {
                    let rules: String = (0..20_000)
                        .map(|rule| format!("p .a{rule} {{ display: none }}"))
                        .collect();
                    html(format!(
                        "<style>{rules}</style>{}",
                        "<p><b>x</b></p>".repeat(20_000)
                    ))
                }),
            ),
            (
                "at-rules with no end",
                Box::new(|| html(format!("<style>{}</style>Hi", "@a{}".repeat(200_000)))),
            ),
            (
                "links in a line",
                Box::new(|| text("https://x.sk/a and **b** ".repeat(20_000))),
            ),
            (
                "links in lines",
                Box::new(|| html("<p><a href='https://x.sk'>a</a> <b>b</b></p>".repeat(20_000))),
            ),
            (
                "forwards in forwards",
                Box::new(|| {
                    let header = "---------- Forwarded message ---------\nFrom: a@x.sk\n\
                                  Date: today\nSubject: Hi\n\nHello\n\n";
                    text(header.repeat(5_000))
                }),
            ),
            (
                "signatures over a quote",
                Box::new(|| {
                    text(format!(
                        "Hi\n{}{}",
                        "--\n".repeat(20_000),
                        "> a\n".repeat(20_000)
                    ))
                }),
            ),
            (
                "a long list",
                Box::new(|| html(format!("<ol>{}</ol>", "<li>a <b>b</b></li>".repeat(20_000)))),
            ),
            (
                "a row of cells",
                Box::new(|| {
                    html(format!(
                        "<table><tr>{}</tr></table>",
                        "<td><b>a</b>".repeat(5_000)
                    ))
                }),
            ),
            (
                "deep quotes",
                Box::new(|| html(nested("blockquote", 5_000))),
            ),
            (
                "deep links",
                Box::new(|| html("<table><tr><td><a href='https://x.sk'>a".repeat(1_000))),
            ),
        ];
        for (name, read) in cases {
            let start = std::time::Instant::now();
            let rich = read().expect(name);
            rich.message_preview("Fwd: Hi", 200);
            rich.end_quote_fold();
            rich.without_decoration();
            rich.without_small_squares(48);
            rich.with_inline_images(|_, _| None);
            rich.to_text();
            rich.to_html();
            assert!(Rich::from_json(&rich.to_json()).is_some(), "{name}");
            let took = start.elapsed();
            println!("{name}: {took:?}");
            assert!(took.as_secs() < 30, "{name}: {took:?}");
        }
    }

    #[test]
    fn images_side_by_side_go_with_the_spaces_after_them() {
        // The last takes the space before it, the ones before it the space left.
        let mut rich = Rich::plain(&format!("a{IMAGE}{IMAGE}  {IMAGE}"));
        for start in [1, 4, 9] {
            rich.spans.push(Span {
                range: start..start + IMAGE.len_utf8(),
                style: Style::Image(Picture::default()),
            });
        }
        assert_eq!(rich.without_decoration(), Rich::plain("a"));
    }

    #[test]
    fn a_links_text_is_its_url_only_when_it_is() {
        for (text, url) in [
            ("https://apple.com/x", "https://apple.com/x"),
            ("apple.com/x", "https://www.apple.com/x/"),
            ("Apple.com", "http://apple.com/"),
            ("apple.com/x…", "https://apple.com/x/y/z"),
            ("jana@example.sk", "mailto:jana@example.sk"),
        ] {
            assert!(shows_url(text, url), "{text} is {url}");
        }
        for (text, url) in [
            ("apple", "https://apple.com/x"),
            ("apple.com", "https://apple.com/x"),
            ("https://apple.com", "https://apple.com.evil.example"),
            ("…", "https://apple.com/x"),
            ("", "https://apple.com/x"),
        ] {
            assert!(!shows_url(text, url), "{text} isn't {url}");
        }
        let mut rich = Rich::plain("See apple");
        rich.set_link(4..9, Some("https://apple.com/x".into()));
        assert_eq!(rich.to_text(), "See apple <https://apple.com/x>");
    }

    #[test]
    fn bold_over_two_cells_is_in_each() {
        let mut rich = from_html("<table><tr><td>Tea</td><td>2,40 €</td></tr></table>");
        rich.toggle_style(1..rich.text.len(), Style::Bold);
        assert_eq!(
            rich.to_html(),
            "<table><tr><td>T<b>ea</b></td><td><b>2,40 €</b></td></tr></table>"
        );
    }

    #[test]
    fn malformed_cached_spans_fall_back_to_the_plain_body() {
        let mut rich = Rich::plain("é\nabc");
        for range in [1..2, 0..10, 0..4] {
            rich.spans = vec![Span {
                range,
                style: Style::Bold,
            }];
            assert!(Rich::from_json(&rich.to_json()).is_none());
        }
        assert!(!external_link("file:///tmp/message"));
        assert!(!external_link("http://x.example/\n"));
        assert!(external_link("HTTPS://example.com/"));
    }

    #[test]
    fn a_reply_being_written_keeps_its_quote_aside() {
        let mut reply = Rich::plain("\n\nOn Friday, Jana <jana@example.sk> wrote:\nAhoj,\n\nako?");
        for paragraph in &mut reply.paragraphs[3..] {
            paragraph.quote = 1;
        }
        // Nothing written yet: still a quote to keep aside.
        assert!(reply.end_quote().is_none());
        let (written, quote) = reply.split_reply_quote().unwrap();
        assert_eq!(written.text, "\n");
        assert!(quote.text.starts_with("On Friday"));
        assert_eq!(written.with_quote(&quote), reply);
        // Written above it, and joined again.
        let mut written = written;
        written.replace(0..0, "Dobre.", &[]);
        let joined = written.with_quote(&quote);
        assert_eq!(
            joined.to_text(),
            "Dobre.\n\nOn Friday, Jana <jana@example.sk> wrote:\n\
             > Ahoj,\n>\n> ako?"
        );
        assert_eq!(joined.split_reply_quote().unwrap().1, quote);
        // Sent: the signature above the quote, which is still the end's, to hide when it's read
        // (the signature shown).
        let sent = joined.with_signature_above("S pozdravom\nJa", true);
        assert_eq!(
            sent.to_text(),
            "Dobre.\n\n-- \nS pozdravom\nJa\n\nOn Friday, Jana <jana@example.sk> wrote:\n\
             > Ahoj,\n>\n> ako?"
        );
        assert_eq!(
            sent.without_end_quote().unwrap().text,
            "Dobre.\n\n-- \nS pozdravom\nJa"
        );
        // Nothing written: the signature, then the quote. No signature: as before.
        let sent = reply.with_signature_above("Ja", true);
        assert!(
            sent.to_text().ends_with(
                "\n-- \nJa\n\nOn Friday, Jana <jana@example.sk> wrote:\n> Ahoj,\n>\n> ako?"
            ),
            "{}",
            sent.to_text()
        );
        assert_eq!(
            joined.with_signature_above("", true).to_text(),
            joined.to_text()
        );
        // No quote: at the end.
        assert_eq!(
            Rich::plain("Hi\n").with_signature_above("Ja", true).text,
            "Hi\n\n-- \nJa"
        );
        // All of it deleted but the quote: no line is added before it.
        let (empty, _) = quote.split_reply_quote().unwrap();
        assert_eq!(empty.with_quote(&quote), quote);
    }

    #[test]
    fn a_message_signed_off_with_its_senders_name_says_on_which_line() {
        // The line that signs it off, as text, or none.
        let signed = |text: &str, names: &[&str]| {
            let rich = from_text(text, TextFormat::default());
            let lines: Vec<_> = rich.lines().collect();
            (rich.sign_off(names)).map(|index| rich.text[lines[index].clone()].to_string())
        };
        let tom = &["Tom Baker"];
        // Their first name, or all of it, alone on the last line, maybe after a dash.
        assert_eq!(signed("Thanks!\n—Tom", tom).as_deref(), Some("—Tom"));
        assert_eq!(
            signed("Thanks!\n\n– Tom Baker\n\n", tom).as_deref(),
            Some("– Tom Baker")
        );
        assert_eq!(signed("Thanks!\n-tom", tom).as_deref(), Some("-tom"));
        assert_eq!(signed("Thanks!\n~ Tom", tom).as_deref(), Some("~ Tom"));
        assert_eq!(
            signed("Thanks!\nTOM  BAKER", tom).as_deref(),
            Some("TOM  BAKER")
        );
        assert_eq!(signed("Sure.\n\nTom", tom).as_deref(), Some("Tom"));
        // Their first and last names, without the middle one; diacritics aside.
        let middle = &["Tom J. Baker"];
        assert_eq!(
            signed("Sure.\nTom Baker", middle).as_deref(),
            Some("Tom Baker")
        );
        let jana = &["Jana Nováková"];
        assert_eq!(
            signed("Áno.\nJana Novakova", jana).as_deref(),
            Some("Jana Novakova")
        );
        // Any of the names they go by: the From's, their contact's.
        assert_eq!(
            signed("Sure.\nTommy", &["Tom", "Tommy"]).as_deref(),
            Some("Tommy")
        );
        // Written last name first, or with what follows a comma.
        assert_eq!(
            signed("Sure.\nTom", &["Baker, Tom"]).as_deref(),
            Some("Tom")
        );
        assert_eq!(
            signed("Sure.\nTom Baker", &["Baker, Tom"]).as_deref(),
            Some("Tom Baker")
        );
        assert_eq!(
            signed("Sure.\nTom", &["Tom Baker, PhD"]).as_deref(),
            Some("Tom")
        );
        // Before a signature, and before the quote at the end, shown or not.
        let above = "Sure.\nTom\n\n-- \nTom Baker\nAcme";
        assert_eq!(signed(above, tom).as_deref(), Some("Tom"));
        let reply = "Sure.\n—Tom\n\nOn Friday, Jana wrote:\n> Lunch?\n>\n> Jana\n";
        assert_eq!(signed(reply, tom).as_deref(), Some("—Tom"));
        let shown = from_text(reply, TextFormat::default())
            .without_end_quote()
            .unwrap();
        assert_eq!(shown.sign_off(tom), Some(1));
        // Not someone else's name, nor a name in a sentence, nor one with nothing above it, nor
        // one quoted, nor an address, nor what's above the last line.
        assert_eq!(signed("Thanks!\n—Jana", tom), None);
        assert_eq!(signed("Thanks!\nTomas", tom), None);
        assert_eq!(signed("Thanks, Tom", tom), None);
        assert_eq!(signed("Thanks!\nTom.", tom), None);
        assert_eq!(signed("Tom", tom), None);
        assert_eq!(signed("\n\n—Tom\n", tom), None);
        assert_eq!(signed("Sure.\n> Tom", tom), None);
        assert_eq!(signed("Sure.\ntom@example.com", &["tom@example.com"]), None);
        assert_eq!(signed("Tom\nSure.", tom), None);
        assert_eq!(signed("Thanks!\n—Tom", &[]), None);
        assert_eq!(signed("Thanks!\n—", &[""]), None);
    }

    #[test]
    fn the_quote_at_the_end_of_a_reply_is_hidden_with_who_wrote_it() {
        let text = |text: &str| from_text(text, TextFormat::default());
        let hidden = |text: &str| {
            let rich = from_text(text, TextFormat::default());
            rich.end_quote().map(|lines| {
                let ranges: Vec<_> = rich.lines().collect();
                rich.text[ranges[lines.start].start..ranges[lines.end - 1].end].to_string()
            })
        };
        // Gmail, in Slovak: the line saying who wrote it goes with the quote.
        let reply = "Ahoj,\n\nv sobotu môžem.\n\nDňa po 7. 12. 2026 o 10:00 Jana \
                     <jana@example.sk> napísal(a):\n> Máš čas?\n>\n> Jana\n";
        let quote = hidden(reply).unwrap();
        assert!(quote.starts_with("Dňa po 7. 12. 2026"), "{quote}");
        assert!(quote.ends_with("Máš čas?\n\nJana"), "{quote}");
        let shown = text(reply).without_end_quote().unwrap();
        assert_eq!(shown.text, "Ahoj,\n\nv sobotu môžem.");
        // It folds after "v sobotu môžem.", the third line: shown or hidden, two lines above it.
        assert_eq!(text(reply).end_quote_fold(), Some(3));
        // Gmail wraps a long line over two.
        let wrapped = "Sure.\n\nOn Mon, Dec 7, 2026 at 10:00 AM Jana Nováková <\n\
                       jana@example.sk> wrote:\n> Lunch?\n";
        let shown = text(wrapped).without_end_quote().unwrap();
        assert_eq!(shown.text, "Sure.");
        // A signature after the quote stays.
        let signed = "Yes.\n\nOn Monday, Jana wrote:\n> Lunch?\n\n-- \nMe\n";
        let shown = text(signed).without_end_quote().unwrap();
        assert_eq!(shown.text, "Yes.\n\n-- \nMe");
        // Folded after "Yes.", above the signature.
        assert_eq!(text(signed).end_quote_fold(), Some(1));
        assert_eq!(text("Just text.\n").end_quote_fold(), None);
        // A quote with the reply under it isn't at the end; all quote, nothing to hide;
        // a forward is never hidden.
        assert_eq!(hidden("> Lunch?\n\nYes.\n"), None);
        assert_eq!(hidden("On Monday, Jana wrote:\n> Lunch?\n"), None);
        assert_eq!(hidden("FYI\n\nBegin forwarded message:\n> Lunch?\n"), None);
        assert_eq!(hidden("Just text.\n"), None);
        // Inline replies: only the last quote, after the last answer, is at the end.
        let inline = "> One?\nYes.\n> Two?\n";
        assert_eq!(hidden(inline).unwrap(), "Two?");
    }

    #[test]
    fn who_wrote_it_starts_the_quote_however_it_is_written() {
        let hidden = |text: &str| {
            let rich = from_text(text, TextFormat::default());
            rich.end_quote().map(|lines| {
                let ranges: Vec<_> = rich.lines().collect();
                rich.text[ranges[lines.start].start..ranges[lines.end - 1].end].to_string()
            })
        };
        // Wrapped over two lines in a text part: after the address, the verb alone; before it;
        // Gmail's app, with only the verb under it.
        for attribution in [
            "Dňa st 14. 10. 2026 o 15:02 Jana Nováková <jana@example.sk>\nnapísala(a):",
            "On October 14, 2026, \"Jana Nováková\"\n<jana@example.sk> wrote:",
            "On Sat, Dec 20, 2025, 11:49 Jana Nováková <jana@example.sk>\nwrote:",
            "Dňa 14. 10. 2026 o 16:07 Jana Nováková napísal(a):",
        ] {
            let reply = format!("Platí.\n\n{attribution}\n> Máš čas?\n");
            assert_eq!(hidden(&reply).unwrap(), format!("{attribution}\nMáš čas?"));
        }
        // A line of the reply above one that only ends like it stays.
        let answer = "On Monday I'll call her.\nShe wrote:\n> Lunch?\n";
        assert_eq!(hidden(answer).unwrap(), "She wrote:\nLunch?");
        // A forward in a message it quotes doesn't make it one.
        let nested = "Dobre.\n\nDňa 14. 10. 2026 o 16:07 Jana napísal(a):\n> Tiež.\n>\n\
                      > On October 14, 2026, Eva <eva@example.sk> wrote:\n>> Ahojte,\n>>\n\
                      >> -------- Preposlaná správa --- Forwarded Message --------\n\
                      >> Predmet: Darček\n>> Ahoj\n";
        assert!(hidden(nested).unwrap().starts_with("Dňa 14. 10. 2026"));
        // Gmail's forward header is a forward, its empty To: no attribution.
        let forward = "Pozri.\n\n---------- Forwarded message ---------\n\
                       From: info@example.sk\nDate: Tue, Jul 14, 2026 at 4:44 PM\n\
                       Subject: Oznámenie\nTo: \n\n> Dobrý deň\n";
        assert_eq!(hidden(forward), None);
        // A tracker's mark between two parts of the quote: one quote.
        let tracked = "Thanks.\n\nOn December 23, 2025, Jana <jana@example.sk> wrote:\n\
                       > Hi,\n\nᐧ\n\n> On Sat, Dec 20, 2025 at 11:46 PM Me <me@example.com> \
                       wrote:\n>> Hello\n";
        assert!(hidden(tracked).unwrap().starts_with("On December 23"));
        let shown = from_text(tracked, TextFormat::default())
            .without_end_quote()
            .unwrap();
        assert_eq!(shown.text, "Thanks.");
        // The quoted message's attachments, by name after it (HEY), go with it.
        let named = "Fajn.\n\nOn September 23, 2025, Jana <jana@example.sk> wrote:\n> Ahoj\n\n\
                     <photo 2.jpg>\n<scan.pdf>\n";
        assert!(hidden(named).unwrap().ends_with("<scan.pdf>"));
        let shown = from_text(named, TextFormat::default())
            .without_end_quote()
            .unwrap();
        assert_eq!(shown.text, "Fajn.");
        // Or between two parts of it, where the quoted message had them (HEY, its text over
        // its photos and its signature under them): one quote.
        let between = "Another one\n\n—Me\n\n\
                       On December 20, 2026, \"Me\" <me@example.com> wrote:\n\n> Some files\n\n\
                       <photo 1.jpg>\n<photo 2.jpg>\n\n> —Me\n";
        assert!(hidden(between).unwrap().starts_with("On December 20"));
        let shown = from_text(between, TextFormat::default())
            .without_end_quote()
            .unwrap();
        assert_eq!(shown.text, "Another one\n\n—Me");
        // A line written between them is still an answer.
        let answered = "> Some files\n\nNice.\n<photo 1.jpg>\n\n> —Me\n";
        assert_eq!(hidden(answered).unwrap(), "—Me");
        // Who wrote a message with nothing in it, at the end, is hidden as its quote would be.
        let empty = "+421 900 000 000\n\nOn March 20, 2026, \"Jana\" <jana@example.sk> wrote:\n";
        assert_eq!(
            hidden(empty).unwrap(),
            "On March 20, 2026, \"Jana\" <jana@example.sk> wrote:"
        );
        assert_eq!(hidden("See you.\n\nShe wrote:\n"), None);
    }

    #[test]
    fn inline_images_by_content_id_named_or_taken_out() {
        let html = r#"<p>Look:</p><p><img src="cid:a@hey" alt="IMG_1.jpg"></p>
            <p>And <a href="https://example.com"><img src="CID:b" alt="Map"></a> here</p>
            <p><img src="cid:c" alt=""></p><p><img src="https://example.com/x.png" alt="Web"></p>"#;
        let rich = from_html(html);
        let images = rich.inline_images();
        assert_eq!(images.get("a@hey").map(String::as_str), Some("IMG_1.jpg"));
        assert_eq!(images.get("b").map(String::as_str), Some("Map"));
        // Decoration: shown, its alt text empty.
        assert_eq!(images.get("c").map(String::as_str), Some(""));
        assert_eq!(images.len(), 3);

        let named = rich
            .without_decoration()
            .with_inline_images(|content_id, alt| {
                Some(match content_id {
                    "a@hey" => format!("<{alt}>"),
                    _ => String::new(),
                })
            });
        assert_eq!(
            named.text,
            "Look:\n\n<IMG_1.jpg>\n\nAnd here\n\n\u{FFFC}Web"
        );
        assert!(named.inline_images().is_empty());
        assert!(
            (named.spans.iter()).all(|span| !matches!(span.style, Style::Link(_))),
            "the link was the image's alone"
        );
        // Kept: as it was.
        assert_eq!(rich.with_inline_images(|_, _| None), rich);
    }

    #[test]
    fn square_images_this_big_or_smaller_are_small_squares() {
        assert!(is_small_square(32., 32., 32));
        assert!(is_small_square(24., 20., 32), "nearly square");
        assert!(is_small_square(20., 24., 32));
        assert!(!is_small_square(32., 20., 32), "not square enough");
        assert!(!is_small_square(33., 33., 32), "bigger");
        assert!(!is_small_square(16., 16., 0), "none left out");
        assert!(is_square(600., 600.) && !is_square(0., 0.));
    }

    #[test]
    fn small_squares_go_with_the_link_and_the_paragraph_they_were_alone_in() {
        let html = r#"<p>Hi,</p><p>Follow us:</p>
            <p><a href="https://x.sk/fb"><img src="https://x/fb.png" width="24" height="24"
               alt="Facebook"></a> | <a href="https://x.sk/in"><img src="https://x/in.png"
               style="width:22px;height:24px" alt="Instagram"></a></p>
            <p><a href="https://x.sk/shop"><img src="https://x/cart.png" width="24" height="24">
               Shop</a> now</p>
            <p><img src="https://x/logo.png" width="64" height="64" alt="Logo">
               <img src="https://x/banner.png" width="96" height="24" alt="Banner">
               <img src="https://x/any.png" alt="Any"></p><p>Bye</p>"#;
        let rich = from_html(html);
        let shown = rich.without_small_squares(32);
        assert_eq!(
            shown.text,
            "Hi,\n\nFollow us:\n\nShop now\n\n\u{FFFC}Logo \u{FFFC}Banner \u{FFFC}Any\n\nBye"
        );
        // The link around the cart stays, over what's left in it; the icons' links go.
        let links: Vec<&str> = (shown.spans.iter())
            .filter(|span| matches!(span.style, Style::Link(_)))
            .map(|span| &shown.text[span.range.clone()])
            .collect();
        assert_eq!(links, ["Shop"]);
        // Up to 64: the logo too; nothing for 0.
        assert!(!rich.without_small_squares(64).text.contains("Logo"));
        assert_eq!(rich.without_small_squares(0), rich);
    }

    #[test]
    fn a_file_name_in_angle_brackets_is_not_an_address() {
        assert!(is_file_name("<DESKTOP 2 nový.jpg>"));
        assert!(!is_file_name("<jana@example.sk>"));
        assert!(!is_file_name("<b>bold</b>"));
        assert!(!is_file_name("photo.jpg"));
    }

    fn rich(text: &str, kinds: &[(Kind, u8)], spans: &[(Range<usize>, Style)]) -> Rich {
        let mut rich = Rich::plain(text);
        for (paragraph, (kind, quote)) in rich.paragraphs.iter_mut().zip(kinds) {
            paragraph.kind = kind.clone();
            paragraph.quote = *quote;
        }
        rich.spans = spans
            .iter()
            .map(|(range, style)| Span {
                range: range.clone(),
                style: style.clone(),
            })
            .collect();
        rich
    }

    fn item(depth: u8, numbered: bool) -> Kind {
        Kind::Item {
            depth,
            numbered,
            continued: false,
        }
    }

    #[test]
    fn text_has_markers_for_lists_quotes_links_and_images() {
        let text = format!(
            "Hi\n\nFirst\nSecond\nInner\nThird\n\nQuoted\n\nSee the site\n{IMAGE}Logo\nA\tB"
        );
        let link = text.find("the site").unwrap();
        let image = text.find(IMAGE).unwrap();
        let rich = rich(
            &text,
            &[
                (Kind::Heading(1), 0),
                (Kind::Text, 0),
                (item(0, true), 0),
                (item(0, true), 0),
                (item(1, false), 0),
                (item(0, true), 0),
                (Kind::Text, 0),
                (Kind::Text, 1),
                (Kind::Text, 0),
                (Kind::Text, 0),
                (Kind::Text, 0),
                (
                    Kind::Row {
                        cells: vec![Cell::default(); 2],
                        first: true,
                    },
                    0,
                ),
            ],
            &[
                (link..link + 8, Style::Link("https://x.sk".into())),
                (
                    image..image + IMAGE.len_utf8() + 4,
                    Style::Image(Picture::at("https://x.sk/logo.png")),
                ),
            ],
        );
        assert_eq!(
            rich.to_text(),
            "Hi\n\n1. First\n2. Second\n  - Inner\n3. Third\n\n> Quoted\n\n\
             See the site <https://x.sk>\n[Logo]\nA | B"
        );
    }

    #[test]
    fn a_link_that_is_its_url_is_written_once() {
        let text = "go to x.sk/a/b… now";
        let end = text.find(" now").unwrap();
        let rich = rich(
            text,
            &[],
            &[(6..end, Style::Link("https://x.sk/a/b/c".into()))],
        );
        assert_eq!(rich.to_text(), "go to https://x.sk/a/b/c now");
    }

    #[test]
    fn html_nests_spans_and_blocks() {
        let text = "Title\n\nSome bold and linked text\nnext line\n\nOne\nTwo\nmore\n\nQuoted";
        let bold = text.find("bold and").unwrap();
        let link = text.find("and linked").unwrap();
        let rich = rich(
            text,
            &[
                (Kind::Heading(2), 0),
                (Kind::Text, 0),
                (Kind::Text, 0),
                (Kind::Text, 0),
                (Kind::Text, 0),
                (item(0, false), 0),
                (item(0, false), 0),
                (
                    Kind::Item {
                        depth: 0,
                        numbered: false,
                        continued: true,
                    },
                    0,
                ),
                (Kind::Text, 0),
                (Kind::Text, 1),
            ],
            &[
                (bold..bold + 8, Style::Bold),
                (link..link + 10, Style::Link("https://x.sk/?a=1&b=2".into())),
            ],
        );
        assert_eq!(
            rich.to_html(),
            "<h2>Title</h2><p>Some <b>bold </b><a href=\"https://x.sk/?a=1&amp;b=2\"><b>and</b> \
             linked</a> text<br>next line</p><ul><li>One</li><li>Two<br>more</li></ul>\
             <blockquote type=\"cite\"><p>Quoted</p></blockquote>"
        );
    }

    #[test]
    fn html_keeps_spaces_and_escapes() {
        let rich = Rich::plain("a  b <c> & \u{a0}d");
        assert_eq!(rich.to_html(), "<p>a &nbsp;b &lt;c&gt; &amp; &nbsp;d</p>");
    }

    #[test]
    fn html_of_nested_lists_tables_and_images() {
        let text = format!("A\nB\nC\n\nName\tPrice\nTea\t2 €\n\n{IMAGE}Logo");
        let image = text.find(IMAGE).unwrap();
        let cells = vec![
            Cell::default(),
            Cell {
                align: Align::Right,
                header: false,
            },
        ];
        let rich = rich(
            &text,
            &[
                (item(0, true), 0),
                (item(1, false), 0),
                (item(0, true), 0),
                (Kind::Text, 0),
                (
                    Kind::Row {
                        cells: cells.clone(),
                        first: true,
                    },
                    0,
                ),
                (
                    Kind::Row {
                        cells,
                        first: false,
                    },
                    0,
                ),
                (Kind::Text, 0),
                (Kind::Text, 0),
            ],
            &[
                (image..text.len(), Style::Link("https://x.sk".into())),
                (image..text.len(), Style::Image(Picture::at("cid:logo"))),
            ],
        );
        assert_eq!(
            rich.to_html(),
            "<ol><li>A<ul><li>B</li></ul></li><li>C</li></ol><table><tr><td>Name</td>\
             <td align=\"right\">Price</td></tr><tr><td>Tea</td><td align=\"right\">2 €</td>\
             </tr></table><p><a href=\"https://x.sk\"><img src=\"cid:logo\" alt=\"Logo\"></a></p>"
        );
        assert_eq!(item_number(&rich.paragraphs, 2), 2);
    }

    #[test]
    fn a_preview_is_the_text_without_quotes_signature_or_images() {
        let text = format!(
            "{IMAGE}Logo Thanks,\nsee you.\n\nOn Friday, Jana wrote:\nHi\n\nName\tValue\n-- \nMe"
        );
        let image = text.find(IMAGE).unwrap();
        let rich = rich(
            &text,
            &[
                (Kind::Text, 0),
                (Kind::Text, 0),
                (Kind::Text, 0),
                (Kind::Text, 0),
                (Kind::Text, 1),
            ],
            &[(
                image..image + IMAGE.len_utf8() + 4,
                Style::Image(Picture::default()),
            )],
        );
        assert_eq!(rich.preview(300), "Thanks, see you. Name Value");
        assert_eq!(rich.preview(6), "Thanks");
        // Who wrote the quote, wrapped over two lines: both left out.
        let wrapped = from_text(
            "Platí.\n\nDňa st 14. 10. 2026 o 15:02 Jana <jana@example.sk>\nnapísala(a):\n> Ahoj\n",
            TextFormat::default(),
        );
        assert_eq!(wrapped.preview(300), "Platí.");
        // A signature in the quote isn't the message's: what's under it is still read.
        let above = from_text(
            "On Friday, Jana wrote:\n> Hi\n> -- \n> Jana\n\nThanks, will do\n-- \nMe",
            TextFormat::default(),
        );
        assert_eq!(above.preview(300), "Thanks, will do");
        // HEY's names of the quoted message's attachments, after its quote or between two parts
        // of it: left out with it.
        let named = from_text(
            "Another one\n\n—Me\n\nOn December 20, 2026, Me <me@example.com> wrote:\n\
             > Some files\n\n<photo 1.jpg>\n<photo 2.jpg>\n\n> —Me\n\n<scan.pdf>\n",
            TextFormat::default(),
        );
        assert_eq!(named.preview(300), "Another one —Me");
    }

    #[test]
    fn json_keeps_everything() {
        let rich = rich(
            "Hi\nthere",
            &[(Kind::Heading(1), 0), (item(2, true), 1)],
            &[(3..8, Style::Italic)],
        );
        assert_eq!(Rich::from_json(&rich.to_json()), Some(rich));
        assert_eq!(
            Rich::from_json("{\"text\":\"a\\nb\",\"paragraphs\":[{}]}"),
            None
        );
    }

    #[test]
    fn a_slice_is_its_paragraphs_and_their_spans() {
        let rich = rich(
            "One\nTwo two\nThree",
            &[],
            &[(4..7, Style::Bold), (12..17, Style::Bold)],
        );
        let slice = rich.slice(1..2);
        assert_eq!(slice.text, "Two two");
        assert_eq!(slice.spans.len(), 1);
        assert_eq!(slice.spans[0].range, 0..3);
        assert_eq!(rich.line_at(5), 1);
        assert_eq!(link_at(&rich.spans, 5), None);
    }

    #[test]
    fn the_builder_collapses_white_space_and_owes_line_breaks() {
        let mut builder = Builder::new();
        builder.text("  Hello \n  world ", true);
        builder.block(2);
        builder.open(Style::Bold);
        builder.text("bold", true);
        builder.line_break();
        builder.text(" on", true);
        builder.close(&Style::Bold);
        builder.line_break();
        builder.line_break();
        builder.line_break();
        builder.text("end", true);
        let rich = builder.finish();
        assert_eq!(rich.text, "Hello world\n\nbold\non\n\nend");
        let bold: Vec<&str> = rich
            .spans
            .iter()
            .map(|span| &rich.text[span.range.clone()])
            .collect();
        assert_eq!(bold, ["bold", "on"]);
        assert_eq!(rich.paragraphs.len(), 6);
    }
}
