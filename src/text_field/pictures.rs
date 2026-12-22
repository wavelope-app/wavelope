//! Images in read-only rich text (Phase 4.11), drawn where they load (`TextField::set_pictures`:
//! an approved sender's mail), chips where they don't. A paragraph of images alone is a figure:
//! each as big as it is (or as its HTML makes it), no wider than the field, side by side as many
//! as fit (`flow`). One among text is drawn in it, no taller than a line, in room the text makes
//! for it (`room`), where its character and alt text are.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use gpui::{Bounds, Context, Pixels, Point, RenderImage, Size, point, px, size};

use super::TextField;
use super::element::images_to_paint;
use crate::images::{self, ImageRequest, LoadedImage};
use crate::rich::{self, Picture, TINY_IMAGE};

/// Where loading an image has got to.
#[derive(Clone)]
pub(super) enum PictureState {
    Loading,
    Loaded(LoadedImage),
    Failed,
}

/// What a field shows for one of its images.
#[derive(Clone)]
pub(super) enum Shown {
    /// Its chip: the little picture and its alt text. It doesn't load here, or didn't.
    Chip,
    /// Nothing: decoration that didn't load.
    Hidden,
    /// The image (`None` while it loads), and how big it's shown, once that's known.
    Drawn {
        image: Option<Arc<RenderImage>>,
        size: Option<Size<Pixels>>,
    },
}

impl Shown {
    pub(super) fn is_chip(&self) -> bool {
        matches!(self, Shown::Chip)
    }
}

/// How an image shows, from where loading it has got to (`None`: it doesn't load here). One that
/// didn't load is a chip, as if it never had; decoration (`decoration`: no alt text), nothing.
/// One that's loaded and is tiny (`is_tiny`), nothing: a tracking pixel; or a small square
/// (`is_small_square`, up to `small_squares` pixels), nothing: an icon.
pub(super) fn shown(
    picture: &Picture,
    decoration: bool,
    state: Option<&PictureState>,
    small_squares: u32,
) -> Shown {
    match state {
        Some(PictureState::Loading) => Shown::Drawn {
            image: None,
            size: size_of(picture, None),
        },
        Some(PictureState::Loaded(loaded)) => {
            if is_tiny(loaded.natural) || is_small_square(picture, loaded.natural, small_squares) {
                return Shown::Hidden;
            }
            Shown::Drawn {
                image: Some(loaded.image.clone()),
                size: size_of(picture, Some(loaded.natural)),
            }
        }
        Some(PictureState::Failed) | None if decoration => Shown::Hidden,
        Some(PictureState::Failed) | None => Shown::Chip,
    }
}

/// Too small either way to be a picture, even an icon (`rich::TINY_IMAGE`): a tracking pixel, or
/// a spacer, whatever its HTML stretches it to.
pub(super) fn is_tiny(natural: Size<Pixels>) -> bool {
    natural.width < px(TINY_IMAGE) || natural.height < px(TINY_IMAGE)
}

/// A small square (`rich::is_small_square`, up to `limit` pixels), as big as it shows
/// (`size_of`) once it's loaded at `natural`: an icon whose HTML didn't say its size.
pub(super) fn is_small_square(picture: &Picture, natural: Size<Pixels>, limit: u32) -> bool {
    size_of(picture, Some(natural)).is_some_and(|shown| {
        rich::is_small_square(shown.width.as_f32(), shown.height.as_f32(), limit)
    })
}

/// How big an image shows: as its HTML says, a side it doesn't say as the image has it (its
/// pixels as the page's, as a browser has them), or the image's own size. Unknown until it's
/// loaded, unless its HTML says both.
pub(super) fn size_of(picture: &Picture, natural: Option<Size<Pixels>>) -> Option<Size<Pixels>> {
    let declared = |side: Option<u32>| side.map(|side| px(side as f32));
    let natural = natural.filter(|natural| natural.width > px(0.) && natural.height > px(0.));
    match (declared(picture.width), declared(picture.height), natural) {
        (Some(width), Some(height), _) => Some(size(width, height)),
        (Some(width), None, Some(natural)) => {
            Some(size(width, width * (natural.height / natural.width)))
        }
        (None, Some(height), Some(natural)) => {
            Some(size(height * (natural.width / natural.height), height))
        }
        (None, None, natural) => natural,
        _ => None,
    }
}

/// Lays out a figure's images (`sizes`, `None` taking no room) in rows, left to right, `gap`
/// apart, no wider than `room` (an image wider than it made narrower, keeping its shape), each
/// on its row's bottom as text's baseline. Their boxes, from the figure's top left, and how high
/// it is.
pub(super) fn flow(
    sizes: &[Option<Size<Pixels>>],
    room: Option<Pixels>,
    gap: Pixels,
) -> (Vec<Bounds<Pixels>>, Pixels) {
    let fitted: Vec<Size<Pixels>> = sizes
        .iter()
        .map(|shown| {
            let shown = shown.unwrap_or_default();
            match room {
                Some(room) if shown.width > room => size(room, shown.height * (room / shown.width)),
                _ => shown,
            }
        })
        .collect();
    // The rows, by the images they start at.
    let mut boxes = vec![Bounds::default(); fitted.len()];
    let mut row: Vec<usize> = Vec::new();
    let (mut x, mut y) = (px(0.), px(0.));
    let place_row = |row: &mut Vec<usize>, y: Pixels, boxes: &mut [Bounds<Pixels>]| {
        let height = (row.iter())
            .map(|&index| fitted[index].height)
            .fold(px(0.), Pixels::max);
        let mut x = px(0.);
        for &index in row.iter() {
            let image = fitted[index];
            boxes[index] = Bounds::new(point(x, y + height - image.height), image);
            if image.width > px(0.) {
                x += image.width + gap;
            }
        }
        row.clear();
        height
    };
    for (index, image) in fitted.iter().enumerate() {
        if image.width <= px(0.) || image.height <= px(0.) {
            row.push(index);
            continue;
        }
        if x > px(0.) && room.is_some_and(|room| x + image.width > room) {
            y += place_row(&mut row, y, &mut boxes) + gap;
            x = px(0.);
        }
        row.push(index);
        x += image.width + gap;
    }
    let height = y + place_row(&mut row, y, &mut boxes);
    (boxes, height)
}

/// How high an image among text is at most, in ems: no taller than a line.
pub(super) const INLINE_HEIGHT: f32 = 1.4;

/// What makes room for an image among text: a wide letter, a byte each (`room`).
pub(super) const ROOM_LETTER: &str = "M";

/// The text an image among text is shaped as, `bytes` long (its character and alt text, so every
/// offset stays where it is): about `width` wide, `em` an em space's width and `letter` an `M`'s
/// (`ROOM_LETTER`), or a little wider. `M`s, which a row doesn't break between (a word, never
/// drawn: its run is transparent), then what takes no room (a combining grapheme joiner, word
/// joiners), and an em space (or an en space, for a narrow one) last, after which a row may break,
/// as after an image. Decoration (its character alone, three bytes) wider than two ems is three
/// `M`s. With few bytes, it's as wide as they make it.
pub(super) fn room(bytes: usize, width: Pixels, em: Pixels, letter: Pixels) -> String {
    const WORD_JOINER: char = '\u{2060}';
    const GRAPHEME_JOINER: char = '\u{034F}';
    if bytes < 3 {
        return ROOM_LETTER.repeat(bytes);
    }
    if bytes == 3 && width >= em * 2. {
        return ROOM_LETTER.repeat(3);
    }
    let (last, last_width) = if width >= em * 0.75 {
        ('\u{2003}', em)
    } else {
        ('\u{2002}', em * 0.5)
    };
    let spare = bytes - 3;
    // At least as wide as the image, where there are the bytes: narrower, it'd be drawn smaller.
    let wanted = ((width - last_width) / letter.max(px(1.))).ceil().max(0.) as usize;
    let mut letters = wanted.min(spare);
    // What's left takes no room: word joiners, three bytes each, and a grapheme joiner for two
    // left over; one byte left over is a letter more (or less, with no bytes for more).
    if (spare - letters) % 3 == 1 {
        if letters < spare {
            letters += 1;
        } else {
            letters -= 1;
        }
    }
    let left = spare - letters;
    let mut out = String::with_capacity(bytes);
    out.push_str(&ROOM_LETTER.repeat(letters));
    if left % 3 == 2 {
        out.push(GRAPHEME_JOINER);
    }
    out.extend(std::iter::repeat_n(WORD_JOINER, left / 3));
    out.push(last);
    out
}

/// The text an image hidden is shaped as, `bytes` long: nothing that takes room (word joiners,
/// a grapheme joiner, a `!` for a byte left over, not drawn).
pub(super) fn nothing(bytes: usize) -> String {
    let mut out = String::with_capacity(bytes);
    match bytes % 3 {
        1 => out.push('!'),
        2 => out.push('\u{034F}'),
        _ => {}
    }
    out.extend(std::iter::repeat_n('\u{2060}', bytes / 3));
    out
}

impl TextField {
    /// The images of its rich text to draw, by their source: what to load for each. The rest are
    /// chips. Each stays loaded while a field shows it (`images::hold`).
    pub fn set_pictures(
        &mut self,
        pictures: HashMap<String, ImageRequest>,
        cx: &mut Context<Self>,
    ) {
        if pictures == self.pictures {
            return;
        }
        images::hold(pictures.values(), cx);
        let old = std::mem::replace(&mut self.pictures, pictures);
        images::release(old.values(), cx);
        let kept = &self.pictures;
        self.picture_states
            .retain(|source, _| kept.contains_key(source));
        self.drawn.retain(|source| kept.contains_key(source));
        self.skipped.retain(|source| kept.contains_key(source));
        self.failed.retain(|source| kept.contains_key(source));
        cx.notify();
    }

    /// Up to how big, in pixels, its square images aren't drawn once they're loaded
    /// (`pictures::is_small_square`; `images::small_squares`): those whose HTML says their size
    /// aren't in its text at all (`Rich::without_small_squares`).
    pub fn set_small_squares(&mut self, limit: u32, cx: &mut Context<Self>) {
        if self.small_squares != limit {
            self.small_squares = limit;
            cx.notify();
        }
    }

    /// Draws one more image of its rich text, `source`, from `request` (one that came after the
    /// rest: an inline image downloaded from the server).
    pub fn add_picture(&mut self, source: String, request: ImageRequest, cx: &mut Context<Self>) {
        let mut pictures = self.pictures.clone();
        pictures.insert(source, request);
        self.set_pictures(pictures, cx);
    }

    /// How each of its images shows, in order: drawn, hidden, or a chip.
    pub(super) fn shown_images(&self) -> Vec<(Range<usize>, &rich::Picture, Shown)> {
        let image = rich::IMAGE.len_utf8();
        (self.spans.iter())
            .filter_map(|span| match &span.style {
                rich::Style::Image(picture) => Some((span.range.clone(), picture)),
                _ => None,
            })
            .map(|(range, picture)| {
                let decoration = range.len() == image;
                let state = (self.pictures.contains_key(&picture.source))
                    .then(|| self.picture_states.get(&picture.source))
                    .map(|state| state.unwrap_or(&PictureState::Loading));
                let shown = shown(picture, decoration, state, self.small_squares);
                (range, picture, shown)
            })
            .collect()
    }

    /// Whether an image of its text is still loading that takes room only once it's there: its
    /// HTML doesn't say how big it is (`size_of`), so the text grows as it comes.
    pub fn grows(&self) -> bool {
        !self.pictures.is_empty()
            && (self.shown_images().iter()).any(|(_, _, shown)| {
                matches!(
                    shown,
                    Shown::Drawn {
                        image: None,
                        size: None
                    }
                )
            })
    }

    /// The source of the image drawn at `offset` in read-only text (loaded, not a chip): what a
    /// double-click there opens.
    pub(super) fn drawn_picture_at(&self, offset: usize) -> Option<String> {
        if !self.read_only || self.pictures.is_empty() {
            return None;
        }
        let at = |range: &Range<usize>| range.start <= offset && offset < range.end;
        (self.shown_images().into_iter())
            .find(|(range, _, shown)| {
                at(range) && matches!(shown, Shown::Drawn { image: Some(_), .. })
            })
            .map(|(_, picture, _)| picture.source.clone())
    }

    /// How big image `source` is, loaded, if it's square (`rich::is_square`) and no bigger than
    /// `rich::MOST_SMALL_SQUARE`: its longer side as it shows (`pictures::size_of`), in pixels,
    /// rounded up.
    pub(super) fn square_size(&self, source: &str) -> Option<u32> {
        let Some(PictureState::Loaded(loaded)) = self.picture_states.get(source) else {
            return None;
        };
        let picture = (self.spans.iter()).find_map(|span| match &span.style {
            rich::Style::Image(picture) if picture.source == source => Some(picture),
            _ => None,
        })?;
        let shown = size_of(picture, Some(loaded.natural))?;
        let (width, height) = (shown.width.as_f32(), shown.height.as_f32());
        let side = width.max(height).ceil() as u32;
        (rich::is_square(width, height) && side <= rich::MOST_SMALL_SQUARE).then_some(side)
    }

    /// The source of the image drawn under `position` (in the window), loaded: as it was drawn
    /// last.
    pub(super) fn drawn_image_at(&self, position: Point<Pixels>) -> Option<String> {
        let layout = self.layout.as_ref()?;
        let at = position - layout.text_origin;
        images_to_paint(layout)
            .into_iter()
            .find(|(image, bounds)| image.image.is_some() && bounds.contains(&at))
            .map(|(image, _)| image.source.clone())
            .filter(|source| self.pictures.contains_key(source))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: Option<u32>, height: Option<u32>) -> Picture {
        Picture {
            source: "cid:x".into(),
            width,
            height,
        }
    }

    #[test]
    fn an_image_is_as_big_as_its_html_says_or_as_it_is() {
        let natural = Some(size(px(1200.), px(600.)));
        assert_eq!(
            size_of(&picture(Some(600), None), natural),
            Some(size(px(600.), px(300.)))
        );
        assert_eq!(
            size_of(&picture(None, Some(100)), natural),
            Some(size(px(200.), px(100.)))
        );
        assert_eq!(
            size_of(&picture(Some(50), Some(50)), natural),
            Some(size(px(50.), px(50.)))
        );
        assert_eq!(size_of(&picture(None, None), natural), natural);
        // Before it's loaded, only what its HTML says both of.
        assert_eq!(size_of(&picture(Some(600), None), None), None);
        assert_eq!(
            size_of(&picture(Some(24), Some(24)), None),
            Some(size(px(24.), px(24.)))
        );
    }

    #[test]
    fn decoration_that_doesnt_load_is_nothing_and_the_rest_a_chip() {
        let logo = picture(Some(160), Some(40));
        assert!(shown(&logo, false, None, 32).is_chip());
        assert!(shown(&logo, false, Some(&PictureState::Failed), 32).is_chip());
        assert!(matches!(
            shown(&logo, true, Some(&PictureState::Failed), 32),
            Shown::Hidden
        ));
        assert!(matches!(shown(&logo, true, None, 32), Shown::Hidden));
        assert!(matches!(
            shown(&logo, false, Some(&PictureState::Loading), 32),
            Shown::Drawn {
                image: None,
                size: Some(_)
            }
        ));
    }

    #[test]
    fn a_tracking_pixel_is_tiny_an_icon_isnt() {
        let tiny = |width: f32, height: f32| is_tiny(size(px(width), px(height)));
        assert!(tiny(1., 1.));
        assert!(tiny(600., 1.), "a spacer");
        assert!(tiny(7., 7.));
        assert!(!tiny(8., 8.));
        assert!(!tiny(16., 16.), "an icon");
    }

    #[test]
    fn a_small_square_is_as_big_as_it_shows() {
        let natural = |width: f32, height: f32| size(px(width), px(height));
        // Its size not said: the image's own.
        let icon = picture(None, None);
        assert!(is_small_square(&icon, natural(24., 24.), 32));
        assert!(!is_small_square(&icon, natural(48., 48.), 32));
        assert!(
            !is_small_square(&icon, natural(24., 24.), 0),
            "none left out"
        );
        // A side said: the other as the image has it, its shape kept.
        let wide = picture(Some(24), None);
        assert!(
            is_small_square(&wide, natural(48., 46.), 32),
            "shown 24 by 23"
        );
        assert!(!is_small_square(&wide, natural(96., 48.), 32), "not square");
    }

    #[test]
    fn a_figure_is_rows_of_images_no_wider_than_its_room() {
        let some = |width: f32, height: f32| Some(size(px(width), px(height)));
        let gap = px(6.);
        // A hero wider than the room: as wide as it, its shape kept.
        let (boxes, height) = flow(&[some(1200., 600.)], Some(px(500.)), gap);
        assert_eq!(
            boxes[0],
            Bounds::new(point(px(0.), px(0.)), size(px(500.), px(250.)))
        );
        assert_eq!(height, px(250.));
        // Icons side by side, on the bottom of their row; one that doesn't fit, on the next.
        let (boxes, height) = flow(
            &[some(24., 24.), None, some(32., 32.), some(40., 20.)],
            Some(px(70.)),
            gap,
        );
        assert_eq!(boxes[0].origin, point(px(0.), px(8.)));
        assert_eq!(boxes[1].size, Size::default());
        assert_eq!(boxes[2].origin, point(px(30.), px(0.)));
        assert_eq!(boxes[3].origin, point(px(0.), px(38.)));
        assert_eq!(height, px(58.));
        // Nothing to show: no room.
        assert_eq!(flow(&[None], Some(px(70.)), gap).1, px(0.));
    }

    #[test]
    fn room_among_text_is_as_long_as_the_image_was_and_about_as_wide_as_it() {
        let (em, letter) = (px(20.), px(17.));
        let shaped = |bytes: usize, width: f32| {
            let room = room(bytes, px(width), em, letter);
            assert_eq!(room.len(), bytes, "{bytes} bytes for {width}");
            room
        };
        // An icon with no alt text: its character, an em space; a wide one, three letters.
        assert_eq!(shaped(3, 20.), "\u{2003}");
        assert_eq!(shaped(3, 12.), "\u{2002}");
        assert_eq!(shaped(3, 60.), "MMM");
        // A logo with alt text: letters for its width (or a little more), the rest taking none.
        let logo = shaped(3 + "Example Logo".len(), 92.);
        assert_eq!(logo, "MMMMMM\u{2060}\u{2060}\u{2003}");
        // The Weekly Byte's, 112 wide: a byte left over is a letter more, not less.
        let byte = shaped(3 + "The Weekly Byte".len(), 112.);
        assert_eq!(byte, "MMMMMM\u{2060}\u{2060}\u{2060}\u{2003}");
        // As wide as the image, or a little wider: 6 × 17 and the em space's 20.
        // Four letters would do, leaving a byte over: one more, not one less.
        assert_eq!(shaped(3 + "Our logo".len(), 88.), "MMMMM\u{2060}\u{2003}");
        // Short alt text: as many letters as it has bytes.
        let wide = shaped(3 + "Logo".len(), 112.);
        assert_eq!(wide, "MMMM\u{2003}");
        assert_eq!(shaped(3 + "Log".len(), 112.), "MMM\u{2003}");
        for bytes in 3..20 {
            for width in [10., 40., 90., 300.] {
                shaped(bytes, width);
            }
            assert_eq!(nothing(bytes).len(), bytes);
        }
        assert_eq!(nothing(3), "\u{2060}");
    }
}
