//! The text drawn: its element, the cursor and the selection, and what's painted under and over
//! the text.

use std::ops::Range;

use gpui::{
    App, AvailableSpace, Bounds, ContentMask, ElementId, ElementInputHandler, Entity,
    GlobalElementId, Hsla, LayoutId, MouseButton, MouseMoveEvent, PaintQuad, PathBuilder, Pixels,
    ShapedLine, Style, TextAlign, TextRun, Window, fill, point, prelude::*, px, relative, size,
};

use super::TextField;
use super::layout::{
    BAR_INDENT, BAR_WIDTH, BaseStyle, DrawnImage, FieldLayout, HardLine, MarkupColors, layout_lines,
};
use crate::images;
use crate::rich;
use crate::theme::theme;

/// The colors of an image's chip (`Theme::image_chip` and the rest).
struct ChipColors {
    chip: Hsla,
    sky: Hsla,
    sun: Hsla,
    hill: Hsla,
}

impl ChipColors {
    pub(super) fn new(cx: &App) -> Self {
        let theme = theme(cx);
        Self {
            chip: theme.image_chip,
            sky: theme.image_sky,
            sun: theme.image_sun,
            hill: theme.image_hill,
        }
    }
}

/// A word found (`range`): a marker's stroke behind it on each row it's on, as tall as the
/// text, a little wider than the word.
fn paint_found(layout: &FieldLayout, range: Range<usize>, color: Hsla, window: &mut Window) {
    let line = layout.line_for_offset(range.start);
    let height = (line.font_size * 1.3).min(line.line_height);
    for rect in layout.selection_rects(range) {
        let top = rect.origin.y + (rect.size.height - height) / 2.;
        let marker = Bounds::from_corners(
            point(rect.left() - px(2.), top),
            point(rect.right() + px(2.), top + height),
        );
        window.paint_quad(fill(marker + layout.text_origin, color).corner_radii(px(4.)));
    }
}

/// An image in rich text (`rich::IMAGE` and its alt text, `range`): a chip around it, and a
/// little picture where the image's character is (shaped as an em space: `shape`), sky, sun and
/// a green hill.
fn paint_chip(layout: &FieldLayout, range: Range<usize>, colors: &ChipColors, window: &mut Window) {
    let line = layout.line_for_offset(range.start);
    let em = line.font_size;
    let height = (em * 1.45).min(line.line_height);
    for rect in layout.selection_rects(range.clone()) {
        let top = rect.origin.y + (rect.size.height - height) / 2.;
        let chip = Bounds::from_corners(
            point(rect.left() - px(3.), top),
            point(rect.right() + px(4.), top + height),
        );
        window.paint_quad(fill(chip + layout.text_origin, colors.chip).corner_radii(px(4.)));
    }
    let at = layout.position_for_offset(range.start);
    // As wide as the em space it's over, a little gap after it.
    let next = layout.position_for_offset(range.start + rich::IMAGE.len_utf8());
    let advance = if next.y == at.y { next.x - at.x } else { em };
    let width = (advance - em * 0.25).clamp(em * 0.5, em * 0.9);
    let height = width * 0.78;
    let origin = layout.text_origin + at + point(px(0.), (line.line_height - height) / 2.);
    let sky = Bounds::new(origin, size(width, height));
    window.paint_quad(fill(sky, colors.sky).corner_radii(px(2.5)));
    let radius = height * 0.15;
    let sun = point(origin.x + width * 0.72, origin.y + height * 0.32);
    let sun = Bounds::new(sun - point(radius, radius), size(radius * 2., radius * 2.));
    window.paint_quad(fill(sun, colors.sun).corner_radii(radius));
    // The hill, its feet inside the sky's rounded corners.
    let at = |x: f32, y: f32| point(origin.x + width * x, origin.y + height * y);
    let corner = 0.08;
    let mut hill = PathBuilder::fill();
    hill.move_to(at(0., 1. - corner * 1.3));
    hill.line_to(at(0., 0.78));
    hill.curve_to(at(0.62, 0.70), at(0.30, 0.30));
    hill.curve_to(at(1., 0.74), at(0.82, 0.55));
    hill.line_to(at(1., 1. - corner * 1.3));
    hill.line_to(at(1. - corner, 1.));
    hill.line_to(at(corner, 1.));
    hill.close();
    if let Ok(hill) = hill.build() {
        window.paint_path(hill, colors.hill);
    }
}

pub(super) struct TextFieldElement {
    pub(super) field: Entity<TextField>,
}

pub(super) struct PrepaintState {
    layout: Option<FieldLayout>,
    placeholder: Option<ShapedLine>,
    cursor: Option<PaintQuad>,
    selections: Vec<PaintQuad>,
}

impl Element for TextFieldElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        if self.field.read(cx).read_only {
            // As wide as its longest line, up to the room it has, and wrapped to that.
            let field = self.field.clone();
            let base = BaseStyle::new(window);
            let layout_id =
                window.request_measured_layout(style, move |known, available, window, cx| {
                    let field = field.read(cx);
                    let colors = MarkupColors::new(cx);
                    let width = known.width.unwrap_or_else(|| {
                        let laid = layout_lines(field, &base, &colors, None, window);
                        let natural = laid
                            .lines
                            .iter()
                            .map(HardLine::natural_width)
                            .fold(px(0.), Pixels::max)
                            .ceil();
                        match available.width {
                            AvailableSpace::Definite(room) => natural.min(room),
                            _ => natural,
                        }
                    });
                    let height = layout_lines(field, &base, &colors, Some(width), window).height;
                    size(width, height)
                });
            return (layout_id, ());
        }
        style.size.width = relative(1.).into();
        if !self.field.read(cx).wrap {
            style.size.height = window.line_height().into();
            return (window.request_layout(style, [], cx), ());
        }

        // A wrapping field is as tall as its wrapped text.
        let field = self.field.clone();
        let base = BaseStyle::new(window);
        let layout_id =
            window.request_measured_layout(style, move |known, available, window, cx| {
                let width = known.width.or(match available.width {
                    AvailableSpace::Definite(width) => Some(width),
                    _ => None,
                });
                let colors = MarkupColors::new(cx);
                let height = layout_lines(field.read(cx), &base, &colors, width, window).height;
                size(width.unwrap_or_default(), height)
            });
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let base = BaseStyle::new(window);
        let field = self.field.read(cx);
        let colors = theme(cx).clone();
        let (caret_color, selection_color, placeholder_color) = if field.on_toolbar {
            (
                colors.toolbar_text,
                colors.toolbar_text.opacity(0.3),
                colors.toolbar_placeholder,
            )
        } else {
            (colors.accent, colors.selection, colors.placeholder)
        };

        let wrap_width = field.wrap.then_some(bounds.size.width);
        let laid = layout_lines(field, &base, &MarkupColors::new(cx), wrap_width, window);
        let mut layout = FieldLayout {
            lines: laid.lines,
            text_origin: bounds.origin,
            total_height: laid.height,
            inline: laid.inline,
        };
        (field.gap_at).set(laid.gap_top.map(|top| bounds.origin + point(px(0.), top)));

        let cursor_offset = field.cursor_offset();
        let cursor_position = field.cursor_position(&layout);
        let mut scroll_x = field.scroll_x;
        if !field.wrap {
            // Keep the cursor in view in a single-line field.
            let visible = bounds.size.width - px(2.);
            let text_width = layout.lines[0].pieces[0].wrapped.width();
            if cursor_position.x - scroll_x > visible {
                scroll_x = cursor_position.x - visible;
            } else if cursor_position.x < scroll_x {
                scroll_x = cursor_position.x;
            }
            scroll_x = scroll_x.min((text_width - visible).max(px(0.)));
        }
        layout.text_origin.x -= scroll_x;

        // Like native text views, only the focused field shows its selection and cursor.
        let focused = field.focus_handle.is_focused(window);
        // The words a link popup links, while the keyboard's in its field.
        let selected = match &field.link_popup {
            _ if focused => Some(field.selected_range.clone()),
            Some(popup) => Some(popup.range.clone()),
            None => None,
        };
        let selections = (selected.into_iter())
            .flat_map(|range| layout.selection_rects(range))
            .map(|rect| fill(rect + layout.text_origin, selection_color))
            .collect();
        // With generous line spacing, a full-line caret looks too tall: size it to the font.
        let cursor_line = layout.line_for_offset(cursor_offset);
        let row_height = cursor_line.line_height;
        let cursor_height = (cursor_line.font_size * 1.3).min(row_height);
        let cursor = (focused
            && !field.read_only
            && field.cursor_visible
            && field.selected_range.is_empty())
        .then(|| {
            fill(
                Bounds::new(
                    layout.text_origin
                        + cursor_position
                        + point(px(0.), (row_height - cursor_height) / 2.),
                    size(px(2.), cursor_height),
                ),
                caret_color,
            )
        });
        let placeholder = field.content.is_empty().then(|| {
            let run = TextRun {
                len: field.placeholder.len(),
                font: base.font.clone(),
                color: placeholder_color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window
                .text_system()
                .shape_line(field.placeholder.clone(), base.font_size, &[run], None)
        });

        let autoscroll = field
            .autoscroll
            .then(|| field.scroll_handle.clone())
            .flatten();
        let bottom_room = field.bottom_room;
        self.field.update(cx, |field, _| {
            field.scroll_x = scroll_x;
            field.autoscroll = false;
        });

        // Keep the cursor visible in the scroll container around a wrapping field.
        if let Some(scroll_handle) = autoscroll {
            let viewport = scroll_handle.bounds();
            let top = layout.text_origin.y + cursor_position.y;
            let bottom = top + row_height;
            let mut offset = scroll_handle.offset();
            let shown_bottom = viewport.bottom() - bottom_room;
            if bottom > shown_bottom {
                offset.y -= bottom - shown_bottom;
            } else if top < viewport.top() {
                offset.y += viewport.top() - top;
            }
            if offset != scroll_handle.offset() {
                scroll_handle.set_offset(offset);
                // The container has already been laid out for this frame; draw another.
                window.request_animation_frame();
            }
        }

        PrepaintState {
            layout: Some(layout),
            placeholder,
            cursor,
            selections,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let field = self.field.read(cx);
        let focus_handle = field.focus_handle.clone();
        // A drag selecting goes on past the field's edges (beyond the end of a line, say), as in
        // a native text view: the field's own `on_mouse_move` sees the mouse only over it.
        if field.is_selecting {
            let entity = self.field.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == gpui::DispatchPhase::Bubble
                    && event.pressed_button == Some(MouseButton::Left)
                {
                    entity.update(cx, |field, cx| {
                        if field.is_selecting {
                            let place = field.place_for_mouse_position(event.position);
                            field.select_to_place(place, window, cx);
                        }
                    });
                }
            });
        }
        // Typing goes to an editable field only; a read-only one leaves the keys to shortcuts.
        if !field.read_only {
            window.handle_input(
                &focus_handle,
                ElementInputHandler::new(bounds, self.field.clone()),
                cx,
            );
        }
        let bar_color = theme(cx).border;
        let chip_colors = ChipColors::new(cx);
        let chips: Vec<Range<usize>> = (self.field.read(cx).shown_images().into_iter())
            .filter(|(_, _, shown)| shown.is_chip())
            .map(|(range, _, _)| range)
            .collect();
        let (found, found_current) = {
            let field = self.field.read(cx);
            (field.found.clone(), field.found_current)
        };
        let found_colors = (theme(cx).found, theme(cx).found_current);
        let layout = prepaint.layout.take().unwrap();
        let mut drawn = Vec::new();
        // Let the selection, cursor, and descenders spill slightly past the field (and an image's
        // chip past its text).
        let mask = Bounds::from_corners(
            bounds.origin - point(px(4.), px(0.)),
            bounds.bottom_right() + point(px(4.), px(4.)),
        );
        window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
            for line in layout.lines.iter().filter(|line| line.figure.is_none()) {
                for piece in &line.pieces {
                    let origin = layout.text_origin + point(line.indent + piece.x, line.y);
                    let room = Bounds::new(origin, size(piece.width, px(0.)));
                    piece
                        .wrapped
                        .paint_background(
                            origin,
                            line.line_height,
                            piece.align,
                            Some(room),
                            window,
                            cx,
                        )
                        .ok();
                }
            }
            for (index, range) in found.iter().enumerate() {
                let color = match found_current == Some(index) {
                    true => found_colors.1,
                    false => found_colors.0,
                };
                paint_found(&layout, range.clone(), color, window);
            }
            for chip in &chips {
                paint_chip(&layout, chip.clone(), &chip_colors, window);
            }
            for (image, bounds) in images_to_paint(&layout) {
                let bounds = bounds + layout.text_origin;
                match &image.image {
                    Some(data) => {
                        window
                            .paint_image(bounds, bounds, Default::default(), data.clone(), 0, false)
                            .ok();
                        drawn.push((image.source.clone(), bounds));
                    }
                    // Room for it while it loads.
                    None => window.paint_quad(fill(bounds, chip_colors.chip)),
                }
            }
            for selection in prepaint.selections.drain(..) {
                window.paint_quad(selection);
            }
            for line in &layout.lines {
                let height = line.line_height * line.rows as f32;
                for depth in 0..line.bars {
                    let top = layout.text_origin + point(px(BAR_INDENT) * depth as f32, line.y);
                    window.paint_quad(fill(
                        Bounds::new(top, size(px(BAR_WIDTH), height)),
                        bar_color,
                    ));
                }
            }
            if let Some(placeholder) = &prepaint.placeholder {
                let line_height = layout.lines[0].line_height;
                placeholder
                    .paint(
                        layout.text_origin,
                        line_height,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    )
                    .ok();
            }
            for line in &layout.lines {
                let origin = layout.text_origin + point(px(0.), line.y);
                if line.figure.is_some() {
                    continue;
                }
                if let Some((marker, x)) = &line.marker {
                    marker
                        .paint(
                            origin + point(*x, px(0.)),
                            line.line_height,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        )
                        .ok();
                }
                for piece in &line.pieces {
                    let origin = origin + point(line.indent + piece.x, px(0.));
                    let room = Bounds::new(origin, size(piece.width, px(0.)));
                    piece
                        .wrapped
                        .paint(
                            origin,
                            line.line_height,
                            piece.align,
                            Some(room),
                            window,
                            cx,
                        )
                        .ok();
                }
            }
            if let Some(cursor) = prepaint.cursor.take() {
                window.paint_quad(cursor);
            }
        });
        self.field.update(cx, |field, _| {
            field.layout = Some(layout);
            field.laid_out = field.content_version;
            for (source, bounds) in drawn {
                // Where it is, for the e2e test to click: `image cid:hero@weeklybyte.news`.
                let logged = images::short(&source);
                crate::layout::log_position(format!("image {logged}"), bounds.center());
                if field.drawn.insert(source.clone()) {
                    crate::debug_log(format_args!("drew image {logged}"));
                }
            }
        });
        // The text moved under a mouse at rest (an image loaded above it, the page gliding):
        // a link's URL, shown or about to be, goes if its link isn't under the mouse any more.
        let field = self.field.read(cx);
        if let Some(tip) = &field.link_tip
            && field.link_under(window.mouse_position()).as_ref() != Some(&tip.url)
        {
            let (entity, url) = (self.field.clone(), tip.url.clone());
            window.defer(cx, move |_, cx| {
                entity.update(cx, |field, cx| {
                    if field.link_tip.as_ref().is_some_and(|tip| tip.url == url) {
                        field.hide_link_tip(cx);
                    }
                })
            });
        }
    }
}

/// The images a layout draws, and where, from the text's origin: a figure's in their boxes, and
/// each among text in its room, as big as it shows (smaller if the room is), in the middle of its
/// row. Not one that's no bigger than nothing.
pub(super) fn images_to_paint(layout: &FieldLayout) -> Vec<(&DrawnImage, Bounds<Pixels>)> {
    let mut images = Vec::new();
    for line in &layout.lines {
        for image in line.figure.iter().flatten() {
            images.push((image, image.bounds + point(line.indent, line.y)));
        }
    }
    for image in &layout.inline {
        let line = layout.line_for_offset(image.range.start);
        let start = layout.position_for_offset(image.range.start);
        let end = layout.position_for_offset(image.range.end);
        let room = if end.y == start.y {
            end.x - start.x
        } else {
            image.bounds.size.width
        };
        let wanted = image.bounds.size;
        let scale = if wanted.width > room && wanted.width > px(0.) {
            room / wanted.width
        } else {
            1.
        };
        let shown = size(wanted.width * scale, wanted.height * scale);
        let top = start.y + (line.line_height - shown.height) / 2.;
        images.push((image, Bounds::new(point(start.x, top), shown)));
    }
    images.retain(|(_, bounds)| bounds.size.width > px(0.) && bounds.size.height > px(0.));
    images
}
