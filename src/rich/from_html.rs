//! A message's HTML part as rich text (route 1): the HTML parsed as a browser does (`scraper`,
//! html5ever inside), then a walk over its tree that keeps a simple subset of it. Paragraphs,
//! line breaks, headings, lists, quotes, links, bold, italics, struck through and monospaced
//! text; tables, as columns where a row has two or more cells with text, and as blocks one under
//! the other where it's layout; images (their alt text, for a chip where they don't load). Anything
//! hidden is left out, and the rest of the sender's layout and look.

use std::collections::HashSet;

use ego_tree::{NodeId, iter::Edge};
use scraper::{ElementRef, Html, Node, Selector};

use super::from_text::{outlook_original, strip_padding};
use super::headers::{SUBJECT, says_forward};
use super::{Align, Builder, Cell, Kind, Paragraph, Picture, Rich, Style, TINY_IMAGE};

/// A row with a cell longer than this isn't data, but articles side by side.
const LONGEST_CELL: usize = 300;

pub fn from_html(html: &str) -> Rich {
    let document = Html::parse_document(html);
    // Bound both recursive walks (formatting and measuring table cells) before either starts.
    // The parser's tree traversal itself is iterative.
    let mut depth = 0;
    for edge in document.root_element().traverse() {
        match edge {
            Edge::Open(_) => depth += 1,
            Edge::Close(_) => depth -= 1,
        }
        if depth > 80 {
            return flattened(&document);
        }
    }
    let hidden = hidden_by_rules(&document);
    let outlook_forward = outlook_forward(&document);
    let mut walker = Walker {
        builder: Builder::new(),
        hidden,
        outlook_forward,
        quote: 0,
        outlook: false,
        heading: None,
        lists: Vec::new(),
        items: Vec::new(),
        pre: 0,
        cell: false,
        last_row: None,
    };
    walker.children(document.root_element());
    let mut rich = walker.builder.finish();
    mark_outlook_original(&mut rich);
    rich
}

/// Deeply nested mail's visible text, in its lines, quotes and links, without recursing: no
/// lists, tables, styles or images.
fn flattened(document: &Html) -> Rich {
    let hidden = hidden_by_rules(document);
    let mut skipped = None;
    let mut builder = Builder::new();
    // Quotes may be deeper than a paragraph can say.
    let mut quotes: usize = 0;
    let quoted = |quotes: usize| Paragraph {
        kind: Kind::Text,
        quote: u8::try_from(quotes).unwrap_or(u8::MAX),
    };
    // The outermost link open: one inside it (across tables) would be a link in a link.
    let mut link = None;
    for edge in document.root_element().traverse() {
        let (node, opens) = match edge {
            Edge::Open(node) => (node, true),
            Edge::Close(node) => (node, false),
        };
        if let Some(id) = skipped {
            if !opens && id == node.id() {
                skipped = None;
            }
            continue;
        }
        let value = match node.value() {
            Node::Element(value) => value,
            Node::Text(text) => {
                if opens {
                    builder.text(&strip_padding(text), true);
                }
                continue;
            }
            _ => continue,
        };
        if opens
            && (is_dropped(value.name())
                || hidden.contains(&node.id())
                || value.attr("hidden").is_some()
                || hides(value.attr("style").unwrap_or("")))
        {
            skipped = Some(node.id());
            continue;
        }
        match value.name() {
            "br" if opens => builder.line_break(),
            "blockquote" => {
                builder.block(2);
                quotes = if opens { quotes + 1 } else { quotes - 1 };
                builder.set_next(quoted(quotes));
            }
            "a" if opens && link.is_none() => {
                let href = value.attr("href").map(str::trim).unwrap_or("");
                if super::external_link(href) {
                    builder.open(Style::Link(href.to_string()));
                    link = Some(node.id());
                }
            }
            "a" if link == Some(node.id()) => {
                builder.close(&Style::Link(String::new()));
                link = None;
            }
            "td" | "th" => builder.text(" ", true),
            "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "ul" | "ol" | "menu" | "pre" | "hr"
            | "table" => builder.block(2),
            "li" | "tr" => builder.block(1),
            name if is_line_block(name) => builder.block(1),
            _ => {}
        }
    }
    let mut rich = builder.finish();
    mark_outlook_original(&mut rich);
    rich
}

/// An original that isn't quoted, under a block of its headers that no element marks (Outlook
/// on the desktop: `From:`, `Sent:`, `To:`, `Subject:` in a box of their own; centrum.sk: `> Od:`
/// … under a line of underscores): from there on, it's a quote, as in a text part
/// (`from_text::outlook_original`). Only with an address in its `From:`.
fn mark_outlook_original(rich: &mut Rich) {
    let lines: Vec<(u8, &str)> = rich
        .lines()
        .zip(&rich.paragraphs)
        .map(|(line, paragraph)| (paragraph.quote, &rich.text[line]))
        .collect();
    if let Some(start) = outlook_original(&lines, true) {
        for paragraph in &mut rich.paragraphs[start..] {
            paragraph.quote = paragraph.quote.saturating_add(1);
        }
    }
}

struct Walker {
    builder: Builder,
    /// Elements a rule of the message's own `<style>` hides.
    hidden: HashSet<NodeId>,
    /// The original under Outlook's reply header is forwarded, not quoted.
    outlook_forward: bool,
    /// How many `blockquote`s it's in.
    quote: u8,
    /// Past Outlook's reply header (`divRplyFwdMsg`): all of it is a quote.
    outlook: bool,
    heading: Option<u8>,
    /// The lists open, numbered or not.
    lists: Vec<bool>,
    /// The list items open: their depth and whether their list is numbered.
    items: Vec<(u8, bool)>,
    /// In a `pre`: white space as it is.
    pre: u32,
    /// In a cell of a row shown in columns: blocks and line breaks are spaces.
    cell: bool,
    /// The table of the last row shown in columns, and where the text ended after it: a row
    /// right after it is in the same columns.
    last_row: Option<(NodeId, usize)>,
}

impl Walker {
    fn quote_depth(&self) -> u8 {
        self.quote + u8::from(self.outlook)
    }

    /// What a line started from now on is, from what's open.
    fn update_next(&mut self) {
        let kind = match (self.heading, self.items.last()) {
            (Some(level), _) => Kind::Heading(level),
            (None, Some(&(depth, numbered))) => Kind::Item {
                depth,
                numbered,
                continued: true,
            },
            (None, None) => Kind::Text,
        };
        self.builder.set_next(Paragraph {
            kind,
            quote: self.quote_depth(),
        });
    }

    /// A block's edge: a new line (1) or an empty line too (2); in a list item, never an empty
    /// line; in a cell, a space.
    fn block(&mut self, breaks: u8) {
        if self.cell {
            self.builder.text(" ", true);
        } else if !self.items.is_empty() {
            self.builder.block(1);
        } else {
            self.builder.block(breaks);
        }
    }

    fn children(&mut self, element: ElementRef) {
        for child in element.children() {
            match child.value() {
                Node::Text(text) => {
                    let text = strip_padding(text);
                    self.builder.text(&text, self.pre == 0);
                }
                Node::Element(_) => {
                    if let Some(child) = ElementRef::wrap(child) {
                        self.element(child);
                    }
                }
                _ => {}
            }
        }
    }

    fn element(&mut self, element: ElementRef) {
        if self.is_hidden(element) {
            return;
        }
        let value = element.value();
        let name = value.name();
        if matches!(value.id(), Some("divRplyFwdMsg" | "appendonsend")) && !self.outlook_forward {
            self.block(2);
            self.outlook = true;
            self.update_next();
        }
        // Styles an element gives its text by its `style`: bold, italic, struck through.
        let styled = inline_styles(value.attr("style").unwrap_or(""));
        for style in &styled {
            self.builder.open(style.clone());
        }
        match name {
            name if is_dropped(name) => {}
            "br" => {
                if self.cell {
                    self.builder.text(" ", true);
                } else {
                    self.builder.line_break();
                }
            }
            "hr" => self.block(2),
            "img" => self.image(element),
            "p" => self.wrapped(element, 2),
            name if is_line_block(name) => self.wrapped(element, 1),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => self.heading(element, name),
            "ul" | "ol" | "menu" => self.list(element, name == "ol"),
            "li" => self.item(element),
            "blockquote" => self.blockquote(element),
            "pre" | "listing" | "xmp" | "plaintext" => {
                self.block(2);
                self.pre += 1;
                self.builder.open(Style::Mono);
                self.children(element);
                self.builder.close(&Style::Mono);
                self.pre -= 1;
                self.block(2);
            }
            "a" => {
                let href = value.attr("href").map(str::trim).unwrap_or("");
                if super::external_link(href) {
                    self.builder.open(Style::Link(href.to_string()));
                    self.children(element);
                    self.builder.close(&Style::Link(String::new()));
                } else {
                    self.children(element);
                }
            }
            // One that its own style says isn't: Google Docs puts all it copies in one.
            "b" | "strong" if is_plain(element, "font-weight") => self.children(element),
            "i" | "em" | "cite" | "var" | "dfn" if is_plain(element, "font-style") => {
                self.children(element)
            }
            "b" | "strong" => self.styled(element, Style::Bold),
            "i" | "em" | "cite" | "var" | "dfn" => self.styled(element, Style::Italic),
            "s" | "strike" | "del" => self.styled(element, Style::Strike),
            "code" | "tt" | "kbd" | "samp" => self.styled(element, Style::Mono),
            "table" => self.table(element),
            // A row, a cell or a part of a table outside one: as layout.
            "tr" | "td" | "th" | "tbody" | "thead" | "tfoot" => self.wrapped(element, 2),
            // `span`, `font`, `u`, `small`, `label`, Outlook's `o:p`, and anything else: its
            // contents.
            _ => self.children(element),
        }
        for style in styled.iter().rev() {
            self.builder.close(style);
        }
    }

    /// A block: its edges, `breaks` line breaks (see `block`), and its contents between.
    fn wrapped(&mut self, element: ElementRef, breaks: u8) {
        self.block(breaks);
        self.children(element);
        self.block(breaks);
    }

    fn styled(&mut self, element: ElementRef, style: Style) {
        self.builder.open(style.clone());
        self.children(element);
        self.builder.close(&style);
    }

    fn heading(&mut self, element: ElementRef, name: &str) {
        if self.cell {
            return self.styled(element, Style::Bold);
        }
        let level = match name {
            "h1" => 1,
            "h2" => 2,
            _ => 3,
        };
        self.block(2);
        let outer = self.heading.replace(level);
        self.update_next();
        self.children(element);
        self.heading = outer;
        self.block(2);
        self.update_next();
    }

    fn list(&mut self, element: ElementRef, numbered: bool) {
        if self.cell {
            return self.children(element);
        }
        self.block(2);
        self.lists.push(numbered);
        self.children(element);
        self.lists.pop();
        self.block(2);
        self.update_next();
    }

    fn item(&mut self, element: ElementRef) {
        if self.cell {
            return self.wrapped(element, 1);
        }
        let numbered = self.lists.last().copied().unwrap_or(false);
        let depth = self.lists.len().saturating_sub(1) as u8;
        self.builder.block(1);
        self.items.push((depth, numbered));
        self.builder.set_next(Paragraph {
            kind: Kind::Item {
                depth,
                numbered,
                continued: false,
            },
            quote: self.quote_depth(),
        });
        self.children(element);
        self.items.pop();
        self.builder.block(1);
        self.update_next();
    }

    fn blockquote(&mut self, element: ElementRef) {
        if self.cell {
            return self.children(element);
        }
        self.block(2);
        self.quote += 1;
        self.update_next();
        self.children(element);
        self.quote -= 1;
        self.block(2);
        self.update_next();
    }

    /// An image: its alt text after it, for its chip where images don't load. None for a tracking
    /// pixel. An image with an empty `alt`
    /// (decorative, by HTML's rule), or a small icon with no `alt`, has no alt text: decoration,
    /// shown only where images load.
    fn image(&mut self, element: ElementRef) {
        let value = element.value();
        let style = value.attr("style").unwrap_or("");
        // Its style's, in pixels, as a browser has it over the attribute.
        let size = |name: &str| {
            declarations(style)
                .filter(|(declared, _)| declared == name)
                .find_map(|(_, value)| pixels(&value))
                .or_else(|| pixels(value.attr(name).unwrap_or("")))
        };
        let (width, height) = (size("width"), size("height"));
        let tiny = |side: Option<f32>| side.is_some_and(|side| side < TINY_IMAGE);
        if tiny(width) || tiny(height) {
            return;
        }
        let alt = value
            .attr("alt")
            .map(|alt| strip_padding(alt).trim().to_string());
        let icon = width.or(height).is_some_and(|size| size <= 32.)
            && width.is_none_or(|width| width <= 32.)
            && height.is_none_or(|height| height <= 32.);
        let alt = match alt {
            Some(alt) => alt,
            None if icon => String::new(),
            None => "Image".to_string(),
        };
        let source = value.attr("src").unwrap_or("").trim();
        let lower = source.to_lowercase();
        let source = if ["http://", "https://", "cid:", "data:"]
            .iter()
            .any(|scheme| lower.starts_with(scheme))
        {
            source
        } else {
            ""
        };
        let whole = |size: Option<f32>| size.map(|size| size.round() as u32);
        self.builder.image(
            &alt,
            Picture {
                source: source.to_string(),
                width: whole(width),
                height: whole(height),
            },
        );
    }

    fn table(&mut self, table: ElementRef) {
        self.block(2);
        for caption in table.child_elements() {
            if caption.value().name() == "caption" {
                self.element(caption);
            }
        }
        for row in self.rows(table) {
            match self.data_cells(row) {
                Some(cells) => self.data_row(table, row, cells),
                None => {
                    self.block(2);
                    for cell in row.child_elements() {
                        self.element(cell);
                    }
                    self.block(2);
                }
            }
        }
        self.block(2);
    }

    /// The cells of a row to show in columns: two or more of them with text, none of them too
    /// long, no table in any (the innermost row decides).
    fn data_cells<'a>(&self, row: ElementRef<'a>) -> Option<Vec<ElementRef<'a>>> {
        if self.cell {
            return None;
        }
        let cells: Vec<ElementRef> = row
            .child_elements()
            .filter(|cell| matches!(cell.value().name(), "td" | "th"))
            .filter(|cell| !self.is_hidden(*cell))
            .collect();
        let nested = cells.iter().any(|cell| {
            cell.descendent_elements()
                .any(|inner| inner.value().name() == "table")
        });
        if nested || cells.len() < 2 {
            return None;
        }
        let lengths: Vec<usize> = cells.iter().map(|cell| self.text_length(*cell)).collect();
        let with_text = lengths.iter().filter(|&&length| length > 0).count();
        (with_text >= 2 && lengths.iter().all(|&length| length <= LONGEST_CELL)).then_some(cells)
    }

    fn data_row(&mut self, table: ElementRef, row: ElementRef, cells: Vec<ElementRef>) {
        let at = self.builder_len();
        let same_table = self.last_row == Some((table.id(), at));
        self.block(if same_table { 1 } else { 2 });
        let row_align = align_of(row);
        let shapes: Vec<Cell> = cells
            .iter()
            .map(|cell| Cell {
                align: align_of(*cell).or(row_align).unwrap_or_default(),
                header: cell.value().name() == "th",
            })
            .collect();
        self.builder.set_next(Paragraph {
            kind: Kind::Row {
                cells: shapes,
                first: !same_table,
            },
            quote: self.quote_depth(),
        });
        self.builder.begin_line();
        self.cell = true;
        for (index, cell) in cells.into_iter().enumerate() {
            if index > 0 {
                self.builder.cell_break();
            }
            let styled = inline_styles(cell.value().attr("style").unwrap_or(""));
            for style in &styled {
                self.builder.open(style.clone());
            }
            self.children(cell);
            for style in styled.iter().rev() {
                self.builder.close(style);
            }
        }
        self.cell = false;
        self.builder.block(1);
        self.update_next();
        self.last_row = Some((table.id(), self.builder_len()));
    }

    fn builder_len(&self) -> usize {
        self.builder.len()
    }

    /// How much text an element shows: its visible text and its images' alt text.
    fn text_length(&self, element: ElementRef) -> usize {
        let mut length = 0;
        for child in element.children() {
            match child.value() {
                Node::Text(text) => {
                    length += strip_padding(text)
                        .split_whitespace()
                        .map(str::len)
                        .sum::<usize>();
                }
                Node::Element(value) => {
                    let Some(child) = ElementRef::wrap(child) else {
                        continue;
                    };
                    if self.is_hidden(child) || is_dropped(value.name()) {
                        continue;
                    }
                    if value.name() == "img" {
                        length += value.attr("alt").map_or(0, |alt| alt.trim().len());
                    } else {
                        length += self.text_length(child);
                    }
                }
                _ => {}
            }
        }
        length
    }

    /// A table's rows that aren't hidden: its own, in its sections, not those of tables in it.
    fn rows<'a>(&self, table: ElementRef<'a>) -> Vec<ElementRef<'a>> {
        let mut rows = Vec::new();
        for child in table.child_elements() {
            match child.value().name() {
                "tr" => rows.push(child),
                "tbody" | "thead" | "tfoot" if !self.is_hidden(child) => {
                    rows.extend((child.child_elements()).filter(|row| row.value().name() == "tr"))
                }
                _ => {}
            }
        }
        rows.retain(|row| !self.is_hidden(*row));
        rows
    }

    fn is_hidden(&self, element: ElementRef) -> bool {
        let value = element.value();
        value.attr("hidden").is_some()
            || self.hidden.contains(&element.id())
            || hides(value.attr("style").unwrap_or(""))
    }
}

impl Builder {
    /// How long the text written so far is.
    pub fn len(&self) -> usize {
        self.rich.text.len()
    }
}

/// Elements whose contents aren't text to show. (A `picture`'s are: its `img`.)
fn is_dropped(name: &str) -> bool {
    matches!(
        name,
        "head"
            | "style"
            | "script"
            | "title"
            | "template"
            | "svg"
            | "math"
            | "video"
            | "audio"
            | "iframe"
            | "object"
            | "embed"
            | "noscript"
            | "input"
            | "select"
            | "textarea"
            | "option"
            | "datalist"
            | "canvas"
            | "map"
            | "area"
            | "meter"
            | "progress"
            | "source"
            | "track"
    )
}

/// Blocks with a line of their own, and no empty line around them.
fn is_line_block(name: &str) -> bool {
    matches!(
        name,
        "div"
            | "section"
            | "article"
            | "header"
            | "footer"
            | "center"
            | "main"
            | "nav"
            | "aside"
            | "address"
            | "figure"
            | "figcaption"
            | "dl"
            | "dt"
            | "dd"
            | "fieldset"
            | "legend"
            | "hgroup"
            | "form"
            | "body"
            | "html"
            | "caption"
    )
}

/// Whether an element's own style takes its bold or italics off it: `property` (`font-weight`,
/// `font-style`) said to be normal, or lighter than bold.
fn is_plain(element: ElementRef, property: &str) -> bool {
    declarations(element.value().attr("style").unwrap_or(""))
        .filter(|(name, _)| name == property)
        .last()
        .is_some_and(|(_, value)| {
            matches!(value.as_str(), "normal" | "lighter")
                || value.parse::<u32>().is_ok_and(|weight| weight < 600)
        })
}

fn align_of(element: ElementRef) -> Option<Align> {
    let value = element.value();
    let from_style = declarations(value.attr("style").unwrap_or(""))
        .find(|(name, _)| name == "text-align")
        .map(|(_, value)| value);
    let align = from_style.or_else(|| value.attr("align").map(str::to_lowercase))?;
    match align.as_str() {
        "right" | "end" => Some(Align::Right),
        "center" => Some(Align::Center),
        "left" | "start" | "justify" => Some(Align::Left),
        _ => None,
    }
}

/// A CSS length in pixels: `20`, `20px`; `None` for anything else (`100%`, `auto`).
fn pixels(value: &str) -> Option<f32> {
    let value = value.trim();
    let number = value.strip_suffix("px").unwrap_or(value).trim();
    number.parse::<f32>().ok()
}

/// A `style` attribute's (or rule's) declarations, their names and values lowercase, without
/// `!important`.
fn declarations(style: &str) -> impl Iterator<Item = (String, String)> + '_ {
    style.split(';').filter_map(|declaration| {
        let (name, value) = declaration.split_once(':')?;
        let value = value.to_lowercase();
        let value = value.replace("!important", "");
        Some((name.trim().to_lowercase(), value.trim().to_string()))
    })
}

/// Whether declarations hide what they're on: `display: none`, `visibility: hidden`,
/// `max-height: 0`, `opacity: 0`. (Not a font size or line height of 0: tables set them on a
/// wrapper and reset them inside. Nor `mso-hide: all`: it's for Outlook alone, over what every
/// other program shows.)
fn hides(style: &str) -> bool {
    declarations(style).any(|(name, value)| match name.as_str() {
        "display" => value == "none",
        "visibility" => value == "hidden",
        "max-height" | "opacity" => pixels(&value) == Some(0.),
        _ => false,
    })
}

/// The bold, italics and strikethrough an element's `style` gives its text.
fn inline_styles(style: &str) -> Vec<Style> {
    let mut styles = Vec::new();
    for (name, value) in declarations(style) {
        let style = match name.as_str() {
            "font-weight"
                if value == "bold"
                    || value == "bolder"
                    || value.parse::<u32>().is_ok_and(|weight| weight >= 600) =>
            {
                Style::Bold
            }
            "font-style" if value == "italic" || value == "oblique" => Style::Italic,
            "text-decoration" | "text-decoration-line" if value.contains("line-through") => {
                Style::Strike
            }
            _ => continue,
        };
        if !styles.contains(&style) {
            styles.push(style);
        }
    }
    styles
}

/// The most selectors looked for in a message (`hidden_by_rules`), each through all of it.
const MOST_SELECTORS: usize = 200;

/// The elements the rules of a message's own `<style>`s hide (`.preheader { display: none }`),
/// outside `@media` (rules for small screens) and other at-rules, and those of a `<style>` for
/// another medium (`media="print"`). The first `MOST_SELECTORS`.
fn hidden_by_rules(document: &Html) -> HashSet<NodeId> {
    let mut hidden = HashSet::new();
    let Ok(styles) = Selector::parse("style") else {
        return hidden;
    };
    let mut left = MOST_SELECTORS;
    let on_screen = |media: &str| {
        media.trim().is_empty()
            || (media.split(',').map(str::trim)).any(|media| {
                ["all", "screen"]
                    .iter()
                    .any(|on| media.eq_ignore_ascii_case(on))
            })
    };
    for style in document.select(&styles) {
        if !style.value().attr("media").is_none_or(on_screen) {
            continue;
        }
        let css: String = style.text().collect();
        for (selectors, declarations) in rules(&css) {
            if !hides(&declarations) {
                continue;
            }
            for selector in selectors.split(',') {
                let selector = selector.trim();
                // Pseudo-classes (`:hover`) and pseudo-elements don't hide the element itself.
                if selector.is_empty() || selector.len() > 512 || selector.contains(':') {
                    continue;
                }
                if left == 0 {
                    return hidden;
                }
                left -= 1;
                if let Ok(selector) = Selector::parse(selector) {
                    hidden.extend(document.select(&selector).map(|element| element.id()));
                }
            }
        }
    }
    hidden
}

/// A style sheet's top-level rules: their selectors and declarations. At-rules (`@media`,
/// `@font-face`, `@import`) are skipped, blocks and all.
fn rules(css: &str) -> Vec<(String, String)> {
    let css = strip_comments(css);
    let mut rules = Vec::new();
    let mut rest = css.as_str();
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        if rest.starts_with('@') {
            // To its `;`, or past its block.
            match rest.find(['{', ';']) {
                Some(at) if rest[at..].starts_with('{') => rest = &rest[block_end(rest, at)..],
                Some(at) => rest = &rest[at + 1..],
                None => break,
            }
            continue;
        }
        let Some(open) = rest.find('{') else {
            break;
        };
        let close = rest[open..]
            .find('}')
            .map_or(rest.len(), |close| open + close);
        rules.push((
            rest[..open].trim().to_string(),
            rest[open + 1..close].to_string(),
        ));
        rest = &rest[(close + 1).min(rest.len())..];
    }
    rules
}

/// Where the block opening at `open` ends, past its `}`, blocks in it and all.
fn block_end(css: &str, open: usize) -> usize {
    let mut depth = 0;
    for (index, c) in css[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return open + index + 1;
                }
            }
            _ => {}
        }
    }
    css.len()
}

fn strip_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        rest = rest[start + 2..]
            .find("*/")
            .map_or("", |end| &rest[start + 2 + end + 2..]);
    }
    out.push_str(rest);
    out.replace("<!--", "").replace("-->", "")
}

/// Whether what follows Outlook's reply header is forwarded: its subject says so.
fn outlook_forward(document: &Html) -> bool {
    let Ok(header) = Selector::parse("#divRplyFwdMsg") else {
        return false;
    };
    document.select(&header).any(|header| {
        let text: String = header.text().collect::<Vec<_>>().join(" ");
        let text = text.to_lowercase();
        text.split(['\n', '\r'])
            .chain(text.split("  "))
            .any(|line| {
                let line = line.trim();
                (SUBJECT.iter()).any(|name| {
                    (line.split_once(&format!("{name}:")))
                        .is_some_and(|(_, subject)| says_forward(subject))
                })
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rich::{IMAGE, Picture, link_at};

    #[test]
    fn deeply_nested_tables_fall_back_to_visible_text() {
        let html = format!(
            "<table><tr><td>{}hello<script>hidden</script>{}</td><td>world</td></tr></table>",
            "<blockquote>".repeat(512),
            "</blockquote>".repeat(512)
        );
        let rich = from_html(&html);
        assert_eq!(rich.text, "hello\n\nworld");
        assert_eq!(rich.paragraphs[0].quote, u8::MAX);
        assert_eq!(rich.paragraphs[2], Paragraph::default());
        assert!(rich.spans.is_empty());
        // Its lines, quotes and links stay, in tables in tables too.
        let rich = from_html(&format!(
            "{}<p>Hi <b>J</b>ana,</p>One<br>two<div>See <a href=\"https://x.sk\">the <i>plan</i></a>\
             </div><blockquote><p>An</p><p>answer</p></blockquote><a href=\"javascript:x\">No</a>{}",
            "<table><tr><td>".repeat(100),
            "</td></tr></table>".repeat(100)
        ));
        assert_eq!(
            rich.text,
            "Hi Jana,\n\nOne\ntwo\nSee the plan\n\nAn\n\nanswer\n\nNo"
        );
        let quotes: Vec<u8> = rich.paragraphs.iter().map(|p| p.quote).collect();
        assert_eq!(quotes, [0, 0, 0, 0, 0, 0, 1, 1, 1, 0, 0]);
        assert_eq!(
            spans(&rich, |style| matches!(style, Style::Link(_))),
            ["the plan"]
        );
    }

    fn spans(rich: &Rich, pick: impl Fn(&Style) -> bool) -> Vec<&str> {
        rich.spans
            .iter()
            .filter(|span| pick(&span.style))
            .map(|span| &rich.text[span.range.clone()])
            .collect()
    }

    fn kinds(rich: &Rich) -> Vec<(&str, Kind, u8)> {
        rich.lines()
            .zip(&rich.paragraphs)
            .map(|(line, paragraph)| (&rich.text[line], paragraph.kind.clone(), paragraph.quote))
            .collect()
    }

    #[test]
    fn paragraphs_breaks_and_formatting() {
        let rich = from_html(
            "<html><head><title>T</title><style>p{color:red}</style></head><body>\
             <div>Ahoj,</div><div><br></div><div>ako  sa\n máš? <b>Dobre</b>, <i>ďakujem</i>.\
             </div><p>Paragraph<br>line<br></p><p><span style=\"font-weight:700\">Bold</span> \
             <s>gone</s> <code>x()</code> <a href=\"https://x.sk\">link <b>bold</b></a> \
             <a href=\"javascript:alert(1)\">not a link</a></p></body></html>",
        );
        assert_eq!(
            rich.text,
            "Ahoj,\n\nako sa máš? Dobre, ďakujem.\n\nParagraph\nline\n\nBold gone x() \
             link bold not a link"
        );
        assert_eq!(
            spans(&rich, |style| *style == Style::Bold),
            ["Dobre", "Bold", "bold"]
        );
        assert_eq!(spans(&rich, |style| *style == Style::Italic), ["ďakujem"]);
        assert_eq!(spans(&rich, |style| *style == Style::Strike), ["gone"]);
        assert_eq!(spans(&rich, |style| *style == Style::Mono), ["x()"]);
        assert_eq!(
            spans(&rich, |style| matches!(style, Style::Link(_))),
            ["link bold"]
        );
    }

    #[test]
    fn headings_lists_and_quotes() {
        let rich = from_html(
            "<h1>Title</h1><h4>Small</h4><p>Intro</p><ol><li>One</li><li><p>Two</p>\
             <ul><li>Inner</li></ul>after</li></ol><p>On Friday, Jana wrote:</p>\
             <blockquote type=\"cite\"><div>Hi</div><blockquote>Deeper</blockquote></blockquote>",
        );
        let item = |depth, numbered, continued| Kind::Item {
            depth,
            numbered,
            continued,
        };
        assert_eq!(
            kinds(&rich),
            [
                ("Title", Kind::Heading(1), 0),
                ("", Kind::Text, 0),
                ("Small", Kind::Heading(3), 0),
                ("", Kind::Text, 0),
                ("Intro", Kind::Text, 0),
                ("", Kind::Text, 0),
                ("One", item(0, true, false), 0),
                ("Two", item(0, true, false), 0),
                ("Inner", item(1, false, false), 0),
                ("after", item(0, true, true), 0),
                ("", Kind::Text, 0),
                ("On Friday, Jana wrote:", Kind::Text, 0),
                ("", Kind::Text, 0),
                ("Hi", Kind::Text, 1),
                ("", Kind::Text, 1),
                ("Deeper", Kind::Text, 2),
            ]
        );
    }

    #[test]
    fn hidden_text_is_left_out() {
        let rich = from_html(
            "<style>/* x */ .preheader { display: none !important; } \
             @media (max-width: 600px) { .wide { display: none } } a:hover { display: none }\
             </style><div class=\"preheader\">Preview text&zwnj;&nbsp;&zwnj;</div>\
             <span style=\"display:none;max-height:0\">Also hidden</span>\
             <div style=\"mso-hide: all\">Not in Outlook</div><p hidden>Hidden</p>\
             <div style=\"opacity:0\">Faded</div><div class=\"wide\">Wide</div>\
             <div style=\"font-size:0\"><span style=\"font-size:14px\">Shown</span></div>\
             <a href=\"https://x.sk\">Link</a><script>alert(1)</script>",
        );
        assert_eq!(rich.text, "Not in Outlook\nWide\nShown\nLink");
        // A style sheet for another medium says nothing of what's on screen.
        let shown = |media: &str| {
            let html = format!("<style{media}>p {{ display: none }}</style><p>Text</p>End");
            from_html(&html).text != "End"
        };
        assert!(shown(" media=\"print\"") && shown(" media=\"(max-width: 600px)\""));
        for media in ["", " media", " media=\"all\"", " media=\"print, Screen\""] {
            assert!(!shown(media), "{media}");
        }
    }

    #[test]
    fn layout_tables_are_blocks_and_data_rows_are_columns() {
        let rich = from_html(
            &"<table><tr><td><table><tr><td><h2>Your order</h2></td></tr>\
             <tr><td>Thanks for shopping.</td></tr></table></td></tr>\
             <tr><td><table>\
             <tr><th>Item</th><th align=\"right\">Price</th></tr>\
             <tr><td>Tea <b>green</b></td><td style=\"text-align:right\">2,40 €</td></tr>\
             <tr><td></td><td>Total</td><td align=right>2,40 €</td></tr>\
             </table></td></tr>\
             <tr><td width=\"50%\">An article: {LONG}</td><td>Another</td></tr>\
             </table>"
                .replace("{LONG}", &"word ".repeat(90)),
        );
        let lines: Vec<(&str, Kind, u8)> = kinds(&rich);
        assert_eq!(lines[0], ("Your order", Kind::Heading(2), 0));
        assert_eq!(lines[2].0, "Thanks for shopping.");
        assert_eq!(lines[4].0, "Item\tPrice");
        assert_eq!(
            lines[4].1,
            Kind::Row {
                cells: vec![
                    Cell {
                        align: Align::Left,
                        header: true
                    },
                    Cell {
                        align: Align::Right,
                        header: true
                    }
                ],
                first: true
            }
        );
        assert_eq!(lines[5].0, "Tea green\t2,40 €");
        assert!(matches!(lines[5].1, Kind::Row { first: false, .. }));
        assert_eq!(lines[6].0, "\tTotal\t2,40 €");
        // A row with a long cell: one under the other.
        assert!(lines[8].0.starts_with("An article: word"));
        assert_eq!(lines[10].0, "Another");
        assert_eq!(spans(&rich, |style| *style == Style::Bold), ["green"]);
        // Its caption, not its hidden sections; and a cell's own style, in columns or not.
        let rich = from_html(
            "<table><caption>Prices</caption><thead style=\"display:none\"><tr><td>Hidden</td>\
             <td>too</td></tr></thead><tr><td style=\"font-weight:bold\">Total</td><td>2 €</td>\
             </tr><tr><td style=\"font-weight:700\">Thanks</td></tr></table>",
        );
        assert_eq!(rich.text, "Prices\n\nTotal\t2 €\n\nThanks");
        assert_eq!(
            spans(&rich, |style| *style == Style::Bold),
            ["Total", "Thanks"]
        );
    }

    #[test]
    fn bold_that_says_it_isnt() {
        // What Google Docs copies.
        let rich = from_html(
            "<b style=\"font-weight:normal\" id=\"docs-internal-guid-1\">a \
             <span style=\"font-weight:700\">b</span></b> <strong style=\"font-weight:400\">c\
             </strong> <em style=\"font-style: normal\">d</em> <b style=\"color:red\">e</b>",
        );
        assert_eq!(rich.text, "a b c d e");
        assert_eq!(spans(&rich, |style| *style == Style::Bold), ["b", "e"]);
        assert!(spans(&rich, |style| *style == Style::Italic).is_empty());
    }

    #[test]
    fn images_but_not_pixels_and_decoration_with_no_alt_text() {
        let rich = from_html(
            "<img src=\"https://t.x/p.gif\" width=\"1\" height=\"1\" alt=\"\">\
             <img src=\"https://x/rule.gif\" width=\"600\" style=\"height:4px\" alt=\"\">\
             <img src=\"https://x/dot.png\" width=\"7\" height=\"7\" alt=\"Dot\">\
             <img src=\"https://x/spacer.gif\" alt=\"\">\
             <a href=\"https://x.sk/fb\"><img src=\"https://x/fb.png\" width=\"24\"></a>\
             <a href=\"https://x.sk/tw\"><img src=\"https://x/tw.png\" width=\"24\" alt=\"Twitter\"></a>\
             <p><a href=\"https://x.sk\"><img src=\"https://x/hero.jpg\" alt=\" Our  sale \"></a></p>\
             <img src=\"cid:logo@x\" width=\"400\" style=\"width: 200px\">\
             <img src=\"data:image/png;base64,AAAA\" alt=\"Inline\">\
             <picture><source srcset=\"https://x/f.webp\"><img src=\"file:///x.png\" alt=\"File\">\
             </picture>",
        );
        // The pixel is gone, and so is anything smaller than an icon (`TINY_IMAGE`) either way;
        // the spacer, its size not said, and the icon with no `alt` are decoration.
        assert_eq!(
            rich.text,
            format!(
                "{IMAGE} {IMAGE} {IMAGE}Twitter\n\n{IMAGE}Our sale\n\n{IMAGE}Image {IMAGE}Inline \
                 {IMAGE}File"
            )
        );
        let images: Vec<(&str, &Picture)> = rich
            .spans
            .iter()
            .filter_map(|span| match &span.style {
                Style::Image(picture) => Some((&rich.text[span.range.clone()], picture)),
                _ => None,
            })
            .collect();
        assert_eq!(images.len(), 7);
        assert!(rich.is_decoration(&rich.spans[0]));
        assert_eq!(images[1].1.width, Some(24));
        assert_eq!(images[3].1.source, "https://x/hero.jpg");
        // The style's width over the attribute's.
        assert_eq!(
            *images[4].1,
            Picture {
                source: "cid:logo@x".into(),
                width: Some(200),
                height: None
            }
        );
        // Written into the HTML, it loads from itself; a click on its chip opens nothing.
        assert_eq!(images[5].1.source, "data:image/png;base64,AAAA");
        assert_eq!(
            link_at(&rich.spans, rich.text.find("Inline").unwrap()),
            None
        );
        // Anything else has nothing to load.
        assert_eq!(images[6].1.source, "");
        let start = rich.text.find("Our").unwrap() - IMAGE.len_utf8();
        assert_eq!(link_at(&rich.spans, start), Some("https://x.sk"));
        assert_eq!(
            link_at(&rich.spans, rich.text.find("Image").unwrap()),
            Some("cid:logo@x")
        );
        // Where images don't load: chips, as ever, and nothing of the decoration.
        let chips = rich.without_decoration();
        assert_eq!(
            chips.text,
            format!("{IMAGE}Twitter\n\n{IMAGE}Our sale\n\n{IMAGE}Image {IMAGE}Inline {IMAGE}File")
        );
        assert_eq!(chips.paragraphs.len(), 5);
        let start = chips.text.find("Our").unwrap() - IMAGE.len_utf8();
        assert_eq!(link_at(&chips.spans, start), Some("https://x.sk"));
        assert_eq!(
            rich.to_text(),
            "[Twitter]\n\n[Our sale]\n\n[Image] [Inline] [File]"
        );
    }

    #[test]
    fn a_paragraph_of_decoration_goes_where_images_dont_load() {
        let rich = from_html(
            "<table><tr><td><img src=\"https://x/logo.png\" alt=\"\"></td></tr>\
             <tr><td><p>Hello</p></td></tr><tr><td><img src=\"https://x/a.png\" alt=\"\">\
             <br><img src=\"https://x/b.png\" alt=\"\"></td></tr><tr><td><p>Bye \
             <img src=\"https://x/wave.png\" alt=\"\"> now</p></td></tr>\
             <tr><td><img src=\"https://x/end.png\" alt=\"\"></td></tr></table>",
        );
        assert_eq!(
            rich.text,
            format!("{IMAGE}\n\nHello\n\n{IMAGE}\n{IMAGE}\n\nBye {IMAGE} now\n\n{IMAGE}")
        );
        let chips = rich.without_decoration();
        assert_eq!(chips.text, "Hello\n\nBye now");
        assert_eq!(chips.paragraphs.len(), 3);
        assert!(chips.spans.is_empty());
        // The quote at the end of a reply, decoration after it: still at the end.
        let reply = from_html(
            "<p>Thanks</p><p>On Friday, Jana wrote:</p><blockquote>Hi</blockquote>\
             <img src=\"https://t.x/open\" alt=\"\">",
        );
        assert!(reply.end_quote().is_some());
    }

    #[test]
    fn heys_quote_around_the_quoted_messages_photos_is_one() {
        // HEY's reply to a message with photos between its text and its signature: the quote
        // ends before the photos (placeholders with their names) and starts again after them.
        let reply = from_html(
            "<div class=\"trix-content\"><div>Another one<br><br></div><div>—Me</div>\
             <div><br><br></div><div>On December 20, 2026, &quot;Me&quot; \
             &lt;me@example.com&gt; wrote:</div><blockquote>Some files </blockquote>\
             <div class=\"attachment-gallery attachment-gallery--2\">\
             <figure class=\"attachment attachment--placeholder\">&lt;photo 1.jpg&gt;</figure>\
             <figure class=\"attachment attachment--placeholder\">&lt;photo 2.jpg&gt;</figure>\
             </div><blockquote><br>—Me</blockquote></div>",
        );
        let shown = reply.without_end_quote().unwrap();
        assert_eq!(shown.text, "Another one\n\n—Me");
    }

    #[test]
    fn outlooks_original_is_a_quote_but_not_its_forward() {
        let reply = "<div>Platí.</div><div id=\"appendonsend\"></div><hr>\
                     <div id=\"divRplyFwdMsg\"><b>Od:</b> Jana<br><b>Predmet:</b> Stretnutie</div>\
                     <div>Ahoj, platí štvrtok?</div>";
        let rich = from_html(reply);
        let quotes: Vec<u8> = rich.paragraphs.iter().map(|p| p.quote).collect();
        assert_eq!(
            rich.text,
            "Platí.\n\nOd: Jana\nPredmet: Stretnutie\nAhoj, platí štvrtok?"
        );
        assert_eq!(quotes, [0, 0, 1, 1, 1]);
        let forward = reply.replace("Stretnutie", "FW: Stretnutie");
        let rich = from_html(&forward);
        assert!(rich.paragraphs.iter().all(|paragraph| paragraph.quote == 0));
    }

    #[test]
    fn an_original_under_headers_no_element_marks_is_a_quote() {
        let quoted = |html: &str| {
            let rich = from_html(html);
            rich.lines()
                .zip(&rich.paragraphs)
                .filter(|(_, paragraph)| paragraph.quote > 0)
                .map(|(line, _)| rich.text[line].to_string())
                .collect::<Vec<_>>()
        };
        // Outlook on the desktop: its headers in a box of their own, the original under them.
        let outlook = "<p>Ďakujeme.</p><div style=\"border:none;border-top:solid #E1E1E1 1.0pt\">\
                       <p class=MsoNormal><b>From:</b> Obchod &lt;obchod@example.sk&gt;<br>\
                       <b>Sent:</b> Saturday, June 20, 2026 1:20 PM<br><b>To:</b> \
                       obchod@example.sk<br><b>Subject:</b> Objednávka</p></div>\
                       <p>Vážený zákazník</p>";
        assert_eq!(
            quoted(outlook)[..2],
            [
                "From: Obchod <obchod@example.sk>",
                "Sent: Saturday, June 20, 2026 1:20 PM"
            ]
        );
        assert_eq!(quoted(outlook).last().unwrap(), "Vážený zákazník");
        let rich = from_html(outlook);
        assert!(rich.end_quote().is_some());
        // centrum.sk: under a line of underscores, its headers written as quoted text.
        let centrum = "<p>S pozdravom</p><p>______________________________<br>\
                       &gt; Od: \"Jana\" &lt;jana@example.sk&gt;<br>&gt; Komu: eva@example.sk<br>\
                       &gt; Dátum: 15.06.2026 10:34<br>&gt; Predmet: Fotky<br>&gt;</p>\
                       <p>Dobrý deň</p>";
        assert_eq!(quoted(centrum)[0], "______________________________");
        assert_eq!(quoted(centrum).last().unwrap(), "Dobrý deň");
        // In Czech, as Outlook writes them; its reply isn't a forward.
        let czech = "<p>Díky</p><p><b>Od:</b> Jana &lt;jana@example.cz&gt;<br><b>Odesláno:</b> \
                     pondělí 14. prosince 2026 9:30<br><b>Komu:</b> eva@example.cz<br>\
                     <b>Předmět:</b> Fotky</p><p>Dobrý den</p>";
        assert_eq!(quoted(czech)[0], "Od: Jana <jana@example.cz>");
        assert_eq!(quoted(czech).last().unwrap(), "Dobrý den");
        let text =
            "Díky\n\n-----Původní zpráva-----\nOd: Jana\nOdesláno: pondělí\nPředmět: Fotky\n\nAhoj";
        let rich = crate::rich::from_text(text, Default::default());
        assert_eq!(rich.end_quote().map(|quote| quote.start), Some(2));
        let forwarded = czech.replace("Fotky", "FW: Fotky");
        assert!(quoted(&forwarded).is_empty());
        // A ticket's From and To are places, not a message's headers.
        let ticket = "<p>Váš lístok</p><p>From: Bratislava<br>Date: 20. 6. 2026<br>\
                      To: Wien</p><p>Šťastnú cestu</p>";
        assert!(quoted(ticket).is_empty());
    }

    #[test]
    fn broken_html_is_read_as_a_browser_reads_it() {
        let rich = from_html("<p>One<p>Two <b>bold <i>both</b> italic</i><li>stray</div>");
        assert_eq!(rich.text, "One\n\nTwo bold both italic\n\nstray");
        assert_eq!(spans(&rich, |style| *style == Style::Bold), ["bold both"]);
    }

    #[test]
    fn white_space_in_pre_stays() {
        let rich = from_html("<pre>fn main() {\n    run();\n}</pre><p>after</p>");
        assert_eq!(rich.text, "fn main() {\n    run();\n}\n\nafter");
        assert_eq!(spans(&rich, |style| *style == Style::Mono).len(), 3);
    }
}
