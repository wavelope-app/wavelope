//! The text laid out: its lines shaped and wrapped, lists, quotes, tables and images in their
//! places, and which offset is where.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, Bounds, Font, FontStyle, FontWeight, Hsla, Pixels, Point, RenderImage, ShapedLine,
    SharedString, Size, StrikethroughStyle, TextAlign, TextRun, UnderlineStyle, Window,
    WrappedLine, point, px, size,
};

use super::TextField;
use super::movement::paragraph_at;
use super::pictures::{self, Shown};
use crate::rich::{self, Kind, Paragraph, Span};
use crate::theme::{self, theme};

/// The shaped text from the last paint, one entry per hard line ("\n"-separated).
pub(super) struct FieldLayout {
    pub(super) lines: Vec<HardLine>,
    /// Window position of the text's top-left corner (shifted left when a single-line field
    /// scrolls).
    pub(super) text_origin: Point<Pixels>,
    pub(super) total_height: Pixels,
    /// The images drawn among text, in the room the text makes for them.
    pub(super) inline: Vec<DrawnImage>,
}

/// An image drawn (`pictures.rs`): in a figure, a paragraph of images alone, or among text.
pub(super) struct DrawnImage {
    /// Its character and alt text.
    pub(super) range: Range<usize>,
    pub(super) source: String,
    /// `None` while it loads.
    pub(super) image: Option<Arc<RenderImage>>,
    /// In a figure, its box, from the line's top left, right of its indent. Among text, how big
    /// it shows at most (its room in the text may make it smaller), from nowhere.
    pub(super) bounds: Bounds<Pixels>,
}

/// Between the images of a figure, side by side and one row under another.
const FIGURE_GAP: f32 = 6.;

/// A line of text (a paragraph of rich text), shaped on its own so a heading can be larger than
/// the text around it. A table's row is in pieces, a cell each, in their columns.
pub(super) struct HardLine {
    pub(super) start: usize,
    /// In bytes, without the line break.
    pub(super) len: usize,
    pub(super) y: Pixels,
    pub(super) rows: usize,
    pub(super) line_height: Pixels,
    pub(super) font_size: Pixels,
    /// Where its text starts: right of a quote's bars, and a list item's marker.
    pub(super) indent: Pixels,
    /// Its text: one piece, or a table row's cells, left to right.
    pub(super) pieces: Vec<Piece>,
    /// A list item's bullet or number, and where it starts.
    pub(super) marker: Option<(ShapedLine, Pixels)>,
    /// How many quotes it's in: a bar for each, left of it.
    pub(super) bars: u8,
    /// A paragraph of images alone: them, drawn in place of its text (which is shaped, for the
    /// offsets, but not drawn). Its one row is as high as they are.
    pub(super) figure: Option<Vec<DrawnImage>>,
}

/// A stretch of a line shaped and wrapped together: all of it, or a cell of a table's row.
pub(super) struct Piece {
    /// In the text.
    start: usize,
    len: usize,
    /// Right of the line's indent.
    pub(super) x: Pixels,
    /// The room it has: what's left of the field after the indent, or its column.
    pub(super) width: Pixels,
    pub(super) wrapped: WrappedLine,
    pub(super) align: TextAlign,
    /// How far right of `x` each row starts, centered or aligned right; empty for left.
    shifts: Vec<Pixels>,
}

impl Piece {
    pub(super) fn end(&self) -> usize {
        self.start + self.len
    }

    pub(super) fn shift(&self, row: usize) -> Pixels {
        self.shifts.get(row).copied().unwrap_or_default()
    }

    /// Where a row (one but the last of a selection) ends, right of `x`.
    fn row_end(&self, row: usize) -> Pixels {
        match self.align {
            TextAlign::Center => self.width - self.shift(row),
            _ => self.width,
        }
    }

    pub(super) fn rows(&self) -> usize {
        self.wrapped.wrap_boundaries().len() + 1
    }
}

impl HardLine {
    /// In a figure, where `offset` is, from the text's origin: at the top left of its image, or
    /// the top right of the one before it.
    fn figure_position(&self, figure: &[DrawnImage], offset: usize) -> Point<Pixels> {
        let origin = point(self.indent, self.y);
        match figure
            .iter()
            .rev()
            .find(|image| image.range.start <= offset)
        {
            Some(image) if offset < image.range.end => origin + image.bounds.origin,
            Some(image) => origin + image.bounds.top_right(),
            None => origin,
        }
    }

    /// In a figure, the offset at `position` (from the text's origin): an image's start, on it;
    /// beside or under images, the end of the last before it; above them all, the start.
    fn figure_offset(&self, figure: &[DrawnImage], position: Point<Pixels>) -> usize {
        let local = position - point(self.indent, self.y);
        if let Some(image) = figure.iter().find(|image| image.bounds.contains(&local)) {
            return image.range.start;
        }
        (figure.iter().rev())
            .find(|image| image.bounds.left() <= local.x && image.bounds.top() <= local.y)
            .map_or(self.start, |image| image.range.end)
    }

    /// The piece `offset` is in: the last one starting at or before it.
    fn piece_for_offset(&self, offset: usize) -> &Piece {
        self.pieces
            .iter()
            .rev()
            .find(|piece| piece.start <= offset)
            .unwrap_or(&self.pieces[0])
    }

    /// As wide as its text needs: its indent, and its last piece's end (a figure's images).
    pub(super) fn natural_width(&self) -> Pixels {
        if let Some(figure) = &self.figure {
            let right = (figure.iter())
                .map(|image| image.bounds.right())
                .fold(px(0.), Pixels::max);
            return self.indent + right;
        }
        self.pieces
            .iter()
            .map(|piece| match self.pieces.len() {
                1 => piece.x + piece.wrapped.width(),
                _ => piece.x + piece.width,
            })
            .fold(px(0.), Pixels::max)
            + self.indent
    }
}

/// Where each row of `wrapped` starts, aligned in `room`: for the center, half of what's left
/// of it, for the right, all of it. (As gpui aligns a row when it paints it: from the x of the
/// glyph it wraps at to the next one's.)
fn align_shifts(wrapped: &WrappedLine, room: Pixels, align: TextAlign) -> Vec<Pixels> {
    if align == TextAlign::Left {
        return Vec::new();
    }
    let layout = &wrapped.unwrapped_layout;
    let mut start = px(0.);
    wrapped
        .wrap_boundaries()
        .iter()
        .map(|boundary| {
            layout.runs[boundary.run_ix].glyphs[boundary.glyph_ix]
                .position
                .x
        })
        .chain([layout.width])
        .map(|end| {
            let left = room - (end - start);
            start = end;
            match align {
                TextAlign::Center => left / 2.,
                _ => left,
            }
        })
        .collect()
}

impl FieldLayout {
    pub(super) fn line_for_offset(&self, offset: usize) -> &HardLine {
        self.lines
            .iter()
            .rev()
            .find(|line| line.start <= offset)
            .unwrap_or(&self.lines[0])
    }

    /// The height of the row `offset` is on.
    pub(super) fn row_height_at(&self, offset: usize) -> Pixels {
        self.line_for_offset(offset).line_height
    }

    /// The box of the image drawn in a figure at `offset`, from the text's origin.
    pub(super) fn figure_image_at(&self, offset: usize) -> Option<Bounds<Pixels>> {
        let line = self.line_for_offset(offset);
        let image = (line.figure.as_ref()?.iter())
            .find(|image| image.range.start <= offset && offset < image.range.end)?;
        Some(image.bounds + point(line.indent, line.y))
    }

    /// Position relative to the text origin. An offset where a row wraps is at the start of
    /// the row it begins.
    pub(super) fn position_for_offset(&self, offset: usize) -> Point<Pixels> {
        self.position(offset, false)
    }

    /// Position relative to the text origin. `upstream` puts an offset where a row wraps at the
    /// end of the row above instead (see `TextField::cursor_upstream`).
    pub(super) fn position(&self, offset: usize, upstream: bool) -> Point<Pixels> {
        let line = self.line_for_offset(offset);
        if let Some(figure) = &line.figure {
            return line.figure_position(figure, offset);
        }
        let piece = line.piece_for_offset(offset);
        let index = offset.saturating_sub(piece.start).min(piece.len);
        let line_height = line.line_height;
        // gpui gives an index where a row wraps the end of the row above.
        let mut position = piece
            .wrapped
            .position_for_index(index, line_height)
            .unwrap_or_default();
        let next_row = position.y + line_height;
        if !upstream && next_row < line_height * piece.rows() as f32 {
            let next_row_start = match piece.wrapped.closest_index_for_position(
                point(px(-1.), next_row + line_height / 2.),
                line_height,
            ) {
                Ok(index) | Err(index) => index,
            };
            if next_row_start == index {
                position = point(px(0.), next_row);
            }
        }
        let row = (position.y / line_height).round() as usize;
        point(
            line.indent + piece.x + piece.shift(row) + position.x,
            line.y + position.y,
        )
    }

    /// The offset closest to a position, and whether a cursor there belongs at the end of the
    /// row above (the position is past the end of a row that wraps).
    pub(super) fn place_for_position(&self, position: Point<Pixels>) -> (usize, bool) {
        let offset = self.offset_for_position(position);
        (offset, self.position_for_offset(offset).y > position.y)
    }

    /// Text offset closest to a position relative to the text origin.
    pub(super) fn offset_for_position(&self, position: Point<Pixels>) -> usize {
        let line = self
            .lines
            .iter()
            .find(|line| position.y < line.y + line.line_height * line.rows as f32)
            .unwrap_or_else(|| self.lines.last().unwrap());
        if let Some(figure) = &line.figure {
            return line.figure_offset(figure, position);
        }
        let x = position.x - line.indent;
        let piece = line
            .pieces
            .iter()
            .rev()
            .find(|piece| piece.x <= x)
            .unwrap_or(&line.pieces[0]);
        let max_y = line.line_height * piece.rows() as f32 - px(1.);
        let y = (position.y - line.y).clamp(px(0.), max_y);
        let row = (y / line.line_height).floor() as usize;
        let x = x - piece.x - piece.shift(row);
        let index = match piece
            .wrapped
            .closest_index_for_position(point(x, y), line.line_height)
        {
            Ok(index) | Err(index) => index,
        };
        piece.start + index.min(piece.len)
    }

    /// Highlight rectangles for a selection, relative to the text origin.
    pub(super) fn selection_rects(&self, range: Range<usize>) -> Vec<Bounds<Pixels>> {
        let mut rects = Vec::new();
        for line in &self.lines {
            let line_end = line.start + line.len;
            if range.end < line.start || range.start > line_end {
                continue;
            }
            if let Some(figure) = &line.figure {
                let origin = point(line.indent, line.y);
                rects.extend(
                    (figure.iter())
                        .filter(|image| {
                            range.start < image.range.end && image.range.start < range.end
                        })
                        .map(|image| image.bounds + origin),
                );
                continue;
            }
            let line_height = line.line_height;
            for (number, piece) in line.pieces.iter().enumerate() {
                if range.end < piece.start || range.start > piece.end() {
                    continue;
                }
                let start = self.position_for_offset(range.start.max(piece.start));
                let mut end = self.position_for_offset(range.end.min(piece.end()));
                if range.end > piece.end() {
                    // The selected line break, or tab to the next cell.
                    let last = number + 1 == line.pieces.len();
                    end.x += if last { px(6.) } else { px(3.) };
                }
                let first_row = ((start.y - line.y) / line_height).round() as usize;
                let last_row = ((end.y - line.y) / line_height).round() as usize;
                for row in first_row..=last_row {
                    let top = line.y + line_height * row as f32;
                    let left = if row == first_row {
                        start.x
                    } else {
                        line.indent + piece.x + piece.shift(row)
                    };
                    let right = if row == last_row {
                        end.x
                    } else {
                        line.indent + piece.x + piece.row_end(row)
                    };
                    if right > left {
                        rects.push(Bounds::from_corners(
                            point(left, top),
                            point(right, top + line_height),
                        ));
                    }
                }
            }
        }
        rects
    }
}

/// The look of plain text in the field, from the element's text style.
pub(super) struct BaseStyle {
    pub(super) font: Font,
    pub(super) color: Hsla,
    pub(super) font_size: Pixels,
    pub(super) line_height: Pixels,
}

impl BaseStyle {
    /// A signature's: smaller, its lines closer.
    fn faint(&self) -> Self {
        Self {
            font: self.font.clone(),
            color: self.color,
            font_size: self.font_size * FAINT_SCALE,
            line_height: (self.line_height * FAINT_SCALE).round(),
        }
    }

    pub(super) fn new(window: &Window) -> Self {
        let text_style = window.text_style();
        Self {
            font: text_style.font(),
            color: text_style.color,
            font_size: text_style.font_size.to_pixels(window.rem_size()),
            line_height: window.line_height(),
        }
    }
}

/// Colors for what rich text and spellchecking add to the text.
pub(super) struct MarkupColors {
    /// A list item's bullet or number.
    list_marker: Hsla,
    code_background: Hsla,
    pub(super) misspelling: Hsla,
    /// Muted text (quotes, a note).
    pub(super) muted: Hsla,
    /// A signature, fainter.
    pub(super) faint: Hsla,
    /// A link, and the hairline under it.
    pub(super) link: Hsla,
    link_line: Hsla,
    /// The text of the word found that's gone to, on its strong marker.
    found_text: Hsla,
}

impl MarkupColors {
    pub(super) fn new(cx: &App) -> Self {
        let theme = theme(cx);
        Self {
            list_marker: theme.secondary_text,
            code_background: theme.hover,
            misspelling: theme.misspelling,
            muted: theme.secondary_text,
            faint: theme.signature,
            link: theme.link,
            link_line: theme.link_line,
            found_text: theme.found_current_text,
        }
    }
}

/// The bar left of a quoted line, and how far its text is indented, for each quote it's in.
pub(super) const BAR_WIDTH: f32 = 2.;

pub(super) const BAR_INDENT: f32 = 12.;

/// How far a list item is indented for each level, in ems.
const ITEM_INDENT: f32 = 1.5;

/// How much larger than the text a heading of each level is.
fn heading_scale(level: u8) -> f32 {
    match level {
        1 => 1.45,
        2 => 1.25,
        3 => 1.1,
        _ => 1.,
    }
}

/// How big a signature's text is, of the text's (`TextField::set_faint`).
pub const FAINT_SCALE: f32 = 0.9;

/// Whether the line `line` of a text is in one of its `faint` parts, all of it: it's smaller then.
fn is_faint_line(faint: &[Range<usize>], line: &Range<usize>) -> bool {
    (faint.iter()).any(|part| part.start <= line.start && line.end <= part.end)
}

/// A bullet for each level of nesting.
fn bullet(depth: u8) -> char {
    ['•', '◦', '▪'][depth as usize % 3]
}

/// What a stretch of rich text is styled as.
#[derive(Default)]
struct RunStyle {
    bold: bool,
    italic: bool,
    strike: bool,
    mono: bool,
    link: bool,
    /// An image's alt text, with nothing to open.
    image: bool,
}

/// What a field's layout is made of: its lines, their total height, and the images drawn among
/// text.
pub(super) struct Laid {
    pub(super) lines: Vec<HardLine>,
    pub(super) height: Pixels,
    pub(super) inline: Vec<DrawnImage>,
    /// Where the room left between its lines starts (`TextField::set_gap`), from its top.
    pub(super) gap_top: Option<Pixels>,
}

/// How big a line's font is: a heading's larger.
fn font_size_of(paragraph: &Paragraph, base: &BaseStyle) -> Pixels {
    match paragraph.kind {
        Kind::Heading(level) => base.font_size * heading_scale(level),
        _ => base.font_size,
    }
}

/// How big an image among text shows at most: its own size, no taller than a line
/// (`pictures::INLINE_HEIGHT`); an em square until it's known.
fn inline_size(shown: Option<Size<Pixels>>, font_size: Pixels) -> Size<Pixels> {
    let most = font_size * pictures::INLINE_HEIGHT;
    match shown {
        Some(shown) if shown.width > px(0.) && shown.height > px(0.) => {
            let height = shown.height.min(most);
            size(shown.width * (height / shown.height), height)
        }
        _ => size(font_size, font_size),
    }
}

/// The text as it's shaped: an image drawn among text as room for it (`pictures::room`), one
/// hidden as nothing (`pictures::nothing`), each as long as it was, so every offset stays.
fn shaped_text(
    field: &TextField,
    images: &[(Range<usize>, &rich::Picture, Shown)],
    base: &BaseStyle,
    text_system: &Rc<gpui::WindowTextSystem>,
) -> String {
    let mut shown = field.content.clone();
    let plain = Paragraph::default();
    let faint = base.faint();
    // How wide an `M` is (`pictures::ROOM_LETTER`), at each size.
    let mut letter_widths: Vec<(Pixels, Pixels)> = Vec::new();
    for (range, _, image) in images {
        let replacement = match image {
            Shown::Chip => continue,
            Shown::Hidden => pictures::nothing(range.len()),
            Shown::Drawn { size, .. } => {
                let line = paragraph_at(&field.content, range.start);
                let paragraph = field.paragraphs.get(line).unwrap_or(&plain);
                let base = match is_faint_line(&field.faint, range) {
                    true => &faint,
                    false => base,
                };
                let font_size = font_size_of(paragraph, base);
                let letter = match letter_widths.iter().find(|(of, _)| *of == font_size) {
                    Some(&(_, width)) => width,
                    None => {
                        let run = TextRun {
                            len: pictures::ROOM_LETTER.len(),
                            font: Font {
                                family: SYSTEM_FONT.into(),
                                ..base.font.clone()
                            },
                            color: base.color,
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let letter = pictures::ROOM_LETTER.into();
                        let width =
                            (text_system.shape_line(letter, font_size, &[run], None)).width();
                        letter_widths.push((font_size, width));
                        width
                    }
                };
                let width = inline_size(*size, font_size).width;
                pictures::room(range.len(), width, font_size, letter)
            }
        };
        shown.replace_range(range.clone(), &replacement);
    }
    shown
}

/// The numbers of a text's list items, counted as its paragraphs go by (`rich::item_number` says
/// one alone, looking back over its list).
#[derive(Default)]
struct ItemNumbers {
    /// The last number at each depth of the list.
    last: Vec<usize>,
}

impl ItemNumbers {
    /// The number of the next paragraph, of `kind`: 0 if it isn't a list's item.
    pub(super) fn next(&mut self, kind: &Kind) -> usize {
        let Kind::Item {
            depth, continued, ..
        } = kind
        else {
            self.last.clear();
            return 0;
        };
        let depth = *depth as usize;
        self.last.resize(depth + 1, 0);
        // A paragraph that goes on with an item is that item's.
        if !continued {
            self.last[depth] += 1;
        }
        self.last[depth]
    }
}

/// Shapes the field's text line by line, wrapped to `width` if given: its lines, their total
/// height, and the images drawn among text. A paragraph of images alone that load (or don't, but
/// are nothing then) is a figure: the images, as big as they are, side by side as many as fit
/// (`pictures::flow`).
pub(super) fn layout_lines(
    field: &TextField,
    base: &BaseStyle,
    colors: &MarkupColors,
    width: Option<Pixels>,
    window: &mut Window,
) -> Laid {
    let content = field.content.as_str();
    let marked = field.marked_range.as_ref();

    // Where runs may change: around misspellings, composed text and rich text's spans.
    let mut boundaries = vec![0, content.len()];
    let spans = field.spans.iter().map(|span| &span.range);
    let current = field.found_current.and_then(|index| field.found.get(index));
    let marks = field.misspelled.iter().chain(marked).chain(current);
    for range in marks.chain(&field.muted).chain(&field.faint).chain(spans) {
        boundaries.extend([range.start, range.end].map(|offset| offset.min(content.len())));
    }
    // An image's character is a run of its own (`shape`).
    for span in &field.spans {
        if matches!(span.style, rich::Style::Image(_)) {
            boundaries.push((span.range.start + rich::IMAGE.len_utf8()).min(content.len()));
        }
    }
    boundaries.sort_unstable();
    boundaries.dedup();

    let text_system = window.text_system().clone();
    let images = field.shown_images();
    let shaped = shaped_text(field, &images, base, &text_system);
    // Drawn or hidden: their text isn't (`runs`).
    let drawn: Vec<Range<usize>> = (images.iter())
        .filter(|(_, _, shown)| !shown.is_chip())
        .map(|(range, _, _)| range.clone())
        .collect();
    let columns = table_columns(
        field,
        TableText {
            shaped: &shaped,
            boundaries: &boundaries,
            drawn: &drawn,
        },
        base,
        colors,
        width,
        &text_system,
    );
    let plain = Paragraph::default();
    let faint = base.faint();
    let mut lines = Vec::new();
    let mut inline = Vec::new();
    let mut start = 0;
    let mut y = px(0.);
    let mut gap_top = None;
    let mut numbers = ItemNumbers::default();
    for (index, text) in content.split('\n').enumerate() {
        if let Some((line, height)) = field.gap
            && line == index
        {
            gap_top = Some(y);
            y += height;
        }
        let end = start + text.len();
        let base = match is_faint_line(&field.faint, &(start..end)) {
            true => &faint,
            false => base,
        };
        let paragraph = field.paragraphs.get(index).unwrap_or(&plain);
        let heading = match paragraph.kind {
            Kind::Heading(level) => Some(level),
            _ => None,
        };
        let font_size = font_size_of(paragraph, base);
        let (font_size, mut line_height) = match heading {
            Some(_) => (font_size, (font_size * 1.35).max(base.line_height)),
            // Between paragraphs of a message, half a line.
            None if field.read_only && text.trim().is_empty() => {
                (base.font_size, (base.line_height * 0.5).round())
            }
            None => (base.font_size, base.line_height),
        };
        let mut font = base.font.clone();
        if heading.is_some() {
            font.weight = FontWeight::BOLD;
        }

        let mut indent = px(BAR_INDENT) * paragraph.quote as f32;
        let mut marker = None;
        let number = numbers.next(&paragraph.kind);
        if let Kind::Item {
            depth,
            numbered,
            continued,
        } = paragraph.kind
        {
            indent += font_size * ITEM_INDENT * (depth as f32 + 1.);
            if !continued {
                let shown: SharedString = if numbered {
                    format!("{number}.").into()
                } else {
                    bullet(depth).to_string().into()
                };
                let run = TextRun {
                    len: shown.len(),
                    font: font.clone(),
                    color: colors.list_marker,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = text_system.shape_line(shown, font_size, &[run], None);
                let x = indent - shaped.width() - font_size * 0.4;
                marker = Some((shaped, x));
            }
        }
        let muted = paragraph.quote > 0;
        let runs_for = |range: Range<usize>, bold: bool| {
            runs(
                field,
                &boundaries,
                range,
                RunContext {
                    font: &font,
                    base,
                    colors,
                    muted,
                    bold,
                    drawn: &drawn,
                },
            )
        };
        let wrap_width = width.map(|width| (width - indent).max(px(1.)));
        let line_images: Vec<&(Range<usize>, &rich::Picture, Shown)> = (images.iter())
            .filter(|(range, _, _)| start <= range.start && range.end <= end)
            .collect();
        let figure = is_figure(content, start..end, &line_images, &paragraph.kind).then(|| {
            let sizes: Vec<Option<Size<Pixels>>> = (line_images.iter())
                .map(|(_, _, shown)| match shown {
                    Shown::Drawn { size, .. } => *size,
                    _ => None,
                })
                .collect();
            let (boxes, height) = pictures::flow(&sizes, wrap_width, px(FIGURE_GAP));
            line_height = height.max(px(1.));
            (line_images.iter().zip(boxes))
                .filter_map(|((range, picture, shown), bounds)| match shown {
                    Shown::Drawn { image, .. } => Some(DrawnImage {
                        range: range.clone(),
                        source: picture.source.clone(),
                        image: image.clone(),
                        bounds,
                    }),
                    _ => None,
                })
                .collect::<Vec<_>>()
        });
        if figure.is_none() {
            for (range, picture, shown) in &line_images {
                if let Shown::Drawn { image, size } = shown {
                    inline.push(DrawnImage {
                        range: range.clone(),
                        source: picture.source.clone(),
                        image: image.clone(),
                        bounds: Bounds::new(Point::default(), inline_size(*size, font_size)),
                    });
                }
            }
        }
        let pieces =
            if let (Kind::Row { cells, .. }, Some(widths)) = (&paragraph.kind, &columns[index]) {
                // A table's row: a piece for each cell, in its column.
                let gap = font_size * COLUMN_GAP;
                let mut x = px(0.);
                let mut cell_start = start;
                let mut pieces = Vec::new();
                for (column, cell_text) in shaped[start..end].split('\t').enumerate() {
                    let cell = cells.get(column).cloned().unwrap_or_default();
                    let room = widths.get(column).copied().unwrap_or_default();
                    let range = cell_start..cell_start + cell_text.len();
                    let runs = runs_for(range.clone(), cell.header);
                    let wrap = wrap_width.map(|_| room.max(px(1.)));
                    let wrapped = shape(&text_system, cell_text, font_size, &runs, wrap);
                    let align = match cell.align {
                        rich::Align::Left => TextAlign::Left,
                        rich::Align::Center => TextAlign::Center,
                        rich::Align::Right => TextAlign::Right,
                    };
                    pieces.push(Piece {
                        start: range.start,
                        len: range.len(),
                        x,
                        width: room,
                        shifts: align_shifts(&wrapped, room, align),
                        wrapped,
                        align,
                    });
                    x += room + gap;
                    cell_start = range.end + 1;
                }
                pieces
            } else {
                let runs = runs_for(start..end, false);
                let wrapped = shape(
                    &text_system,
                    &shaped[start..end],
                    font_size,
                    &runs,
                    wrap_width,
                );
                let align = if field.centered {
                    TextAlign::Center
                } else {
                    TextAlign::Left
                };
                let shifts = match wrap_width {
                    Some(room) => align_shifts(&wrapped, room, align),
                    None => Vec::new(),
                };
                vec![Piece {
                    start,
                    len: text.len(),
                    x: px(0.),
                    width: wrap_width.unwrap_or_else(|| wrapped.width()),
                    wrapped,
                    align,
                    shifts,
                }]
            };
        let rows = match figure {
            Some(_) => 1,
            None => pieces.iter().map(Piece::rows).max().unwrap_or(1),
        };
        lines.push(HardLine {
            start,
            len: text.len(),
            y,
            rows,
            line_height,
            font_size,
            indent,
            pieces,
            marker,
            bars: paragraph.quote,
            figure,
        });
        y += line_height * rows as f32;
        start = end + 1;
    }
    // Past the last line: under it.
    if let Some((_, height)) = field.gap.filter(|_| gap_top.is_none()) {
        gap_top = Some(y);
        y += height;
    }
    Laid {
        lines,
        height: y,
        inline,
        gap_top,
    }
}

/// Whether the line `range` is a figure: images alone in it (and white space), every one of them
/// drawn or nothing (none a chip), and not a table's row.
fn is_figure(
    content: &str,
    range: Range<usize>,
    images: &[&(Range<usize>, &rich::Picture, Shown)],
    kind: &Kind,
) -> bool {
    if images.is_empty()
        || matches!(kind, Kind::Row { .. })
        || images.iter().any(|(_, _, shown)| shown.is_chip())
    {
        return false;
    }
    let mut at = range.start;
    for (image, _, _) in images {
        if !content[at..image.start].trim().is_empty() {
            return false;
        }
        at = image.end;
    }
    content[at..range.end].trim().is_empty()
}

/// The system's font, for an image's em space.
const SYSTEM_FONT: &str = ".AppleSystemUIFont";

/// How far apart a table's columns are, in ems.
const COLUMN_GAP: f32 = 1.5;

/// What `table_columns` shapes a table's cells from: the text as it's shaped (`shaped_text`),
/// where its runs may change, and the images drawn (or hidden) in it.
struct TableText<'a> {
    shaped: &'a str,
    boundaries: &'a [usize],
    drawn: &'a [Range<usize>],
}

/// The widths of the columns of each table in the field's rich text (rows in a row, the first
/// marked `first`), for each of its lines: none for a line that isn't a table's row.
fn table_columns(
    field: &TextField,
    text: TableText,
    base: &BaseStyle,
    colors: &MarkupColors,
    width: Option<Pixels>,
    text_system: &Rc<gpui::WindowTextSystem>,
) -> Vec<Option<Rc<Vec<Pixels>>>> {
    let content = field.content.as_str();
    let mut lines = Vec::new();
    let mut start = 0;
    for text in content.split('\n') {
        lines.push(start..start + text.len());
        start += text.len() + 1;
    }
    let faint = base.faint();
    let mut columns = vec![None; lines.len()];
    let row_of = |index: usize| match field.paragraphs.get(index) {
        Some(Paragraph {
            kind: Kind::Row { cells, first },
            quote,
        }) => Some((cells, *first, *quote)),
        _ => None,
    };
    let mut index = 0;
    while index < lines.len() {
        let Some((_, _, quote)) = row_of(index) else {
            index += 1;
            continue;
        };
        let base = match is_faint_line(&field.faint, &lines[index]) {
            true => &faint,
            false => base,
        };
        let mut end = index + 1;
        while row_of(end).is_some_and(|(_, first, other)| !first && other == quote) {
            end += 1;
        }
        // Each column as wide as its widest cell, unwrapped.
        let mut natural: Vec<Pixels> = Vec::new();
        for line in index..end {
            let (cells, _, _) = row_of(line).unwrap();
            let mut cell_start = lines[line].start;
            for (column, cell_text) in text.shaped[lines[line].clone()].split('\t').enumerate() {
                let range = cell_start..cell_start + cell_text.len();
                cell_start = range.end + 1;
                let context = RunContext {
                    font: &base.font,
                    base,
                    colors,
                    muted: quote > 0,
                    bold: cells.get(column).is_some_and(|cell| cell.header),
                    drawn: text.drawn,
                };
                let runs = runs(field, text.boundaries, range, context);
                let shaped = shape(text_system, cell_text, base.font_size, &runs, None);
                // A pixel more, so the text fits when it's wrapped to the column.
                let needed = shaped.width().ceil() + px(1.);
                if natural.len() <= column {
                    natural.resize(column + 1, px(0.));
                }
                natural[column] = natural[column].max(needed);
            }
        }
        let widths = match width {
            Some(width) => {
                let room = width - px(BAR_INDENT) * quote as f32;
                column_widths(&natural, room, base.font_size * COLUMN_GAP)
            }
            None => natural,
        };
        let widths = Rc::new(widths);
        for column in &mut columns[index..end] {
            *column = Some(widths.clone());
        }
        index = end;
    }
    columns
}

/// The widths of a table's columns in `room`, `gap` apart: as wide as they need (`natural`) if
/// they fit; if not, the ones narrower than an equal share of what's left keep their width,
/// and the others share the rest equally (wrapping their text).
fn column_widths(natural: &[Pixels], room: Pixels, gap: Pixels) -> Vec<Pixels> {
    let gaps = gap * natural.len().saturating_sub(1) as f32;
    let mut left = (room - gaps).max(px(0.));
    if natural.iter().fold(px(0.), |sum, width| sum + *width) <= left {
        return natural.to_vec();
    }
    let mut widths = natural.to_vec();
    let mut wide: Vec<usize> = (0..natural.len()).collect();
    loop {
        let share = left / wide.len() as f32;
        let (narrow, rest): (Vec<usize>, Vec<usize>) =
            wide.iter().partition(|&&column| natural[column] <= share);
        if narrow.is_empty() || rest.is_empty() {
            for column in rest {
                widths[column] = share.max(px(1.));
            }
            return widths;
        }
        for column in narrow {
            left -= natural[column];
        }
        wide = rest;
    }
}

/// What `runs` styles a stretch of a line with.
struct RunContext<'a> {
    font: &'a Font,
    base: &'a BaseStyle,
    colors: &'a MarkupColors,
    /// Quoted.
    muted: bool,
    /// All of it bold (a table's header cell).
    bold: bool,
    /// The images drawn, or hidden: their text is room for them, and shows nothing.
    drawn: &'a [Range<usize>],
}

/// The text runs over `range` of the field's text: its spans, misspellings, composed text and
/// muted parts.
fn runs(
    field: &TextField,
    boundaries: &[usize],
    range: Range<usize>,
    context: RunContext,
) -> Vec<TextRun> {
    let RunContext {
        font,
        base,
        colors,
        muted,
        bold,
        drawn,
    } = context;
    let marked = field.marked_range.as_ref();
    // Of what the text has all along it, what's over this stretch: each run looks through that.
    let over = |other: &&Range<usize>| other.start < range.end && range.start < other.end;
    let over_range = |ranges: &'_ [Range<usize>]| -> Vec<Range<usize>> {
        ranges.iter().filter(over).cloned().collect()
    };
    let spans: Vec<&Span> = (field.spans.iter())
        .filter(|span| over(&&span.range))
        .collect();
    let drawn = over_range(drawn);
    let misspelled = over_range(&field.misspelled);
    let muted_parts = over_range(&field.muted);
    let faint_parts = over_range(&field.faint);
    let mut runs = Vec::new();
    let mut run_start = range.start;
    let first = boundaries.partition_point(|&boundary| boundary <= range.start);
    for &boundary in boundaries[first..]
        .iter()
        .take_while(|&&boundary| boundary < range.end)
        .chain([&range.end])
    {
        if boundary <= run_start {
            continue;
        }
        let run = run_start..boundary;
        let within = |other: &Range<usize>| other.start <= run.start && run.end <= other.end;
        let mut style = RunStyle {
            bold,
            ..RunStyle::default()
        };
        for span in spans.iter().filter(|span| within(&span.range)) {
            match &span.style {
                rich::Style::Bold => style.bold = true,
                rich::Style::Italic => style.italic = true,
                rich::Style::Strike => style.strike = true,
                rich::Style::Mono => style.mono = true,
                rich::Style::Link(_) => style.link = true,
                // A click opens its image: the color of a link. Nothing to open: muted.
                rich::Style::Image(picture) if picture.link().is_some() => style.link = true,
                rich::Style::Image(_) => style.image = true,
            }
        }
        // Room for an image drawn: in the system's font (where its letters are as wide as
        // `pictures::room` reckons), and nothing of it shows.
        if drawn.iter().any(within) {
            runs.push(TextRun {
                len: run.len(),
                font: Font {
                    family: SYSTEM_FONT.into(),
                    ..font.clone()
                },
                color: gpui::transparent_black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            });
            run_start = boundary;
            continue;
        }
        let is_marked = marked.is_some_and(within);
        let is_misspelled = misspelled.iter().any(within);
        let is_muted = muted || style.image || muted_parts.iter().any(within);
        let is_faint = faint_parts.iter().any(within);
        // The em space an image's picture is drawn over: in the system's font, where it's an em
        // wide (the app's font has none).
        let is_picture = run.len() == rich::IMAGE.len_utf8()
            && spans.iter().any(|span| {
                matches!(span.style, rich::Style::Image(_)) && span.range.start == run.start
            });
        let is_found =
            (field.found_current.and_then(|index| field.found.get(index))).is_some_and(within);
        let color = if is_found {
            colors.found_text
        } else if style.link {
            colors.link
        } else if is_faint {
            colors.faint
        } else if is_muted {
            colors.muted
        } else {
            base.color
        };
        let underline = if is_marked {
            Some(UnderlineStyle {
                color: Some(base.color),
                thickness: px(1.),
                wavy: false,
            })
        } else if is_misspelled {
            Some(UnderlineStyle {
                color: Some(colors.misspelling),
                thickness: px(1.5),
                wavy: true,
            })
        } else if style.link && !is_picture {
            // A hairline under a link, to tell it from the words around it (not its picture's).
            Some(UnderlineStyle {
                color: Some(colors.link_line),
                thickness: px(1.),
                wavy: false,
            })
        } else {
            None
        };
        runs.push(TextRun {
            len: run.len(),
            font: Font {
                family: if style.mono {
                    theme::MONO.into()
                } else if is_picture {
                    SYSTEM_FONT.into()
                } else {
                    font.family.clone()
                },
                weight: if style.bold {
                    FontWeight::BOLD
                } else {
                    font.weight
                },
                style: if style.italic {
                    FontStyle::Italic
                } else {
                    font.style
                },
                ..font.clone()
            },
            color,
            background_color: style.mono.then_some(colors.code_background),
            underline,
            strikethrough: style.strike.then_some(StrikethroughStyle {
                thickness: px(1.5),
                color: Some(color),
            }),
        });
        run_start = boundary;
    }
    runs
}

/// Shapes a stretch of text, wrapped to `width` if given. An image's character (`rich::IMAGE`)
/// is shaped as an em space, where its icon is drawn, and a tab between cells as a space: the
/// same length in bytes, so offsets stay as they are.
fn shape(
    text_system: &Rc<gpui::WindowTextSystem>,
    text: &str,
    font_size: Pixels,
    runs: &[TextRun],
    width: Option<Pixels>,
) -> WrappedLine {
    let shown = text.replace(rich::IMAGE, "\u{2003}").replace('\t', " ");
    text_system
        .shape_text(shown.into(), font_size, runs, width, None)
        .ok()
        .and_then(|lines| lines.into_iter().next())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tables_columns_are_as_wide_as_they_need_or_share_the_room() {
        let widths = |natural: &[f32], room: f32| -> Vec<f32> {
            let natural: Vec<Pixels> = natural.iter().map(|width| px(*width)).collect();
            column_widths(&natural, px(room), px(10.))
                .into_iter()
                .map(|width| width.as_f32())
                .collect()
        };
        // They fit: as wide as they need.
        assert_eq!(widths(&[100., 40., 60.], 300.), [100., 40., 60.]);
        // They don't: the narrow ones keep theirs, the others share what's left.
        assert_eq!(widths(&[400., 40., 60.], 300.), [180., 40., 60.]);
        assert_eq!(widths(&[400., 300., 50.], 300.), [115., 115., 50.]);
        // All wide: equal shares.
        assert_eq!(widths(&[500., 500.], 210.), [100., 100.]);
    }

    #[test]
    fn a_signatures_lines_are_smaller_and_no_others() {
        // "Hi", "", "-- ", "Me", "" (the last line, empty), the signature from its dashes on.
        let text = "Hi\n\n-- \nMe\n";
        let signature = 4..text.len();
        let mut start = 0;
        let faint: Vec<bool> = (text.split('\n'))
            .map(|line| {
                let range = start..start + line.len();
                start = range.end + 1;
                is_faint_line(std::slice::from_ref(&signature), &range)
            })
            .collect();
        assert_eq!(faint, [false, false, true, true, true]);
        // Part of a line only: as big as the rest of it.
        assert!(!is_faint_line(&[1..4, 6..9], &(0..4)));
        assert!(!is_faint_line(&[], &(0..4)));
    }

    #[test]
    fn list_items_count_as_their_text_goes_by() {
        let item = |depth, continued| Kind::Item {
            depth,
            numbered: true,
            continued,
        };
        let kinds = [
            item(0, false),
            item(0, true),
            item(1, false),
            item(1, false),
            item(2, false),
            item(0, false),
            item(1, false),
            Kind::Text,
            item(1, false),
            item(0, false),
        ];
        let paragraphs: Vec<Paragraph> = (kinds.iter())
            .map(|kind| Paragraph {
                kind: kind.clone(),
                ..Paragraph::default()
            })
            .collect();
        let mut numbers = ItemNumbers::default();
        let counted: Vec<usize> = kinds.iter().map(|kind| numbers.next(kind)).collect();
        assert_eq!(counted, [1, 1, 1, 2, 1, 2, 1, 0, 1, 1]);
        for (index, number) in counted.iter().enumerate() {
            if !matches!(
                kinds[index],
                Kind::Item {
                    continued: true,
                    ..
                }
            ) {
                assert_eq!(rich::item_number(&paragraphs, index), *number, "{index}");
            }
        }
    }
}
