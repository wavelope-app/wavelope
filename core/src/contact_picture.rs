//! A contact's picture, as it's kept (`contacts.picture`): a PNG, square, `SIDE` pixels across
//! at most, cut from the picture chosen where its circle was put (`Crop`: moved and zoomed in
//! `picture_crop.rs`), turned upright as its camera said (EXIF). The circle can go past the
//! picture's edges, into its background (`background`: its color, or none), so what fills a
//! picture to its edges (a logo) can sit in the circle with room around it. What the image crate
//! can't read (HEIC, from an iPhone) macOS reads (NSImage). No gpui: unit tested.

use std::collections::HashMap;
use std::io::Cursor;

use image::{
    DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, Rgba, RgbaImage,
    imageops::FilterType,
};

use crate::images;

/// How many pixels across a picture is kept, at most: twice the card's (88 points), and some.
pub const SIDE: u32 = 256;

/// How far in a picture can be zoomed: its circle a fifth of its short side across.
pub const MAX_ZOOM: f32 = 5.;

/// How far out: its circle twice its short side across, half of that around it on each side of
/// its short side, its background (`Crop::margin`).
pub const MIN_ZOOM: f32 = 0.5;

/// The short side of a picture as it's cropped, at most: zoomed in all the way, still `SIDE`
/// pixels in the circle.
pub const SOURCE_SIDE: u32 = SIDE * MAX_ZOOM as u32;

/// The picture in `bytes`, upright, its short side `SOURCE_SIDE` at most, to crop; or what's
/// wrong, to say.
pub fn load(bytes: &[u8]) -> Result<RgbaImage, String> {
    // One too big isn't macOS's to read either.
    let image = match decode(bytes) {
        Err(Unread::Unknown) => read_with_macos(bytes).and_then(|tiff| decode(&tiff)),
        read => read,
    };
    let image = image.map_err(|unread| match unread {
        Unread::Unknown => "That isn't a picture Wavelope can read.",
        Unread::TooBig => "That picture is too big.",
    })?;
    let short = image.width().min(image.height());
    if short == 0 {
        return Err("That picture is empty.".into());
    }
    let image = if short > SOURCE_SIDE {
        let scale = SOURCE_SIDE as f32 / short as f32;
        let width = ((image.width() as f32 * scale).round() as u32).max(SOURCE_SIDE);
        let height = ((image.height() as f32 * scale).round() as u32).max(SOURCE_SIDE);
        image.resize_exact(width, height, FilterType::Triangle)
    } else {
        image
    };
    Ok(image.to_rgba8())
}

/// Where a picture's circle is: how far it's zoomed in (1, the circle as wide as the picture's
/// short side; `MIN_ZOOM` to `MAX_ZOOM`), and the point in its middle, in the picture's pixels
/// (past its edges, by as much as `margin`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crop {
    pub zoom: f32,
    pub center: (f32, f32),
}

impl Crop {
    /// The circle in the middle of a picture `size` big, as wide as it can be.
    pub fn middle(size: (u32, u32)) -> Self {
        Self {
            zoom: 1.,
            center: (size.0 as f32 / 2., size.1 as f32 / 2.),
        }
    }

    /// How many of the picture's pixels the circle is across.
    pub fn side(&self, size: (u32, u32)) -> f32 {
        size.0.min(size.1) as f32 / self.zoom
    }

    /// How far past a picture `size` big its circle can go, in its pixels: as far as it does
    /// on the short side zoomed out all the way, on every side.
    pub fn margin(size: (u32, u32)) -> f32 {
        size.0.min(size.1) as f32 * (1. / MIN_ZOOM - 1.) / 2.
    }

    /// The same, but zoomed in or out as far as it can be, at most, and the circle no further
    /// past the picture's edges than `margin`.
    pub fn clamped(self, size: (u32, u32)) -> Self {
        let zoom = self.zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let half = size.0.min(size.1) as f32 / zoom / 2.;
        let margin = Self::margin(size);
        let within = |at: f32, length: u32| {
            let (low, high) = (half - margin, length as f32 + margin - half);
            at.clamp(low, high.max(low))
        };
        Self {
            zoom,
            center: (within(self.center.0, size.0), within(self.center.1, size.1)),
        }
    }

    /// Moved by `by`, in the picture's pixels.
    pub fn moved(self, by: (f32, f32), size: (u32, u32)) -> Self {
        Self {
            center: (self.center.0 + by.0, self.center.1 + by.1),
            ..self
        }
        .clamped(size)
    }

    /// Zoomed to `zoom`, the point `at` (in the picture's pixels) staying where it is on the
    /// screen: under the mouse, or the middle.
    pub fn zoomed(self, zoom: f32, at: (f32, f32), size: (u32, u32)) -> Self {
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let keep = self.zoom / zoom;
        Self {
            zoom,
            center: (
                at.0 - (at.0 - self.center.0) * keep,
                at.1 - (at.1 - self.center.1) * keep,
            ),
        }
        .clamped(size)
    }

    /// The square the circle is in, in the picture's whole pixels: left, top (past its left or
    /// top edge, less than 0) and side.
    pub fn square(&self, size: (u32, u32)) -> (i64, i64, u32) {
        let crop = self.clamped(size);
        let margin = Self::margin(size).round() as i64;
        let widest = size.0.min(size.1) as i64 + 2 * margin;
        let side = (crop.side(size).round() as i64).clamp(1, widest);
        let at = |center: f32, length: u32| {
            let at = (center - side as f32 / 2.).round() as i64;
            at.clamp(-margin, (length as i64 + margin - side).max(-margin))
        };
        (
            at(crop.center.0, size.0),
            at(crop.center.1, size.1),
            side as u32,
        )
    }
}

/// What's around a picture as its circle goes past its edges (`Crop::margin`): the color most
/// of its edges are (each pixel of them a vote for its color, its near colors too, so a JPEG's
/// noise or a gradient splits no vote), or nothing (transparent) where they're mostly see-through.
/// What touches its edges (a logo filling it) is outvoted by the rest.
pub fn background(image: &RgbaImage) -> Rgba<u8> {
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return Rgba([0, 0, 0, 0]);
    }
    let edges = (0..width)
        .flat_map(|x| [(x, 0), (x, height - 1)])
        .chain((1..height.saturating_sub(1)).flat_map(|y| [(0, y), (width - 1, y)]));
    // By color, 16 shades a channel: how many, and their channels added up.
    let mut colors: HashMap<[u8; 4], (u64, [u64; 4])> = HashMap::new();
    for (x, y) in edges {
        let mut pixel = image.get_pixel(x, y).0;
        // See-through: one color, whatever its channels say.
        if pixel[3] < 16 {
            pixel = [0; 4];
        }
        let (count, sums) = colors.entry(pixel.map(|channel| channel >> 4)).or_default();
        *count += 1;
        for (sum, channel) in sums.iter_mut().zip(pixel) {
            *sum += u64::from(channel);
        }
    }
    // A color and those a shade from it in each channel (81 at most).
    let near = |color: &[u8; 4]| {
        let color = *color;
        (0..81).filter_map(move |n: u32| {
            let mut other = color;
            for (channel, step) in other.iter_mut().zip([1, 3, 9, 27]) {
                *channel = channel.checked_add_signed((n / step % 3) as i8 - 1)?;
            }
            Some(other)
        })
    };
    let votes = |color: &[u8; 4]| -> u64 {
        near(color)
            .filter_map(|other| colors.get(&other))
            .map(|(count, _)| count)
            .sum()
    };
    let Some(winner) = colors.keys().max_by_key(|color| (votes(color), **color)) else {
        return Rgba([0, 0, 0, 0]);
    };
    let (count, sums) = near(winner).filter_map(|other| colors.get(&other)).fold(
        (0, [0u64; 4]),
        |(count, mut sums), (n, more)| {
            for (sum, more) in sums.iter_mut().zip(more) {
                *sum += more;
            }
            (count + n, sums)
        },
    );
    let mut color = sums.map(|sum| (sum / count) as u8);
    match color[3] {
        0..16 => color = [0; 4],
        240.. => color[3] = 255,
        _ => {}
    }
    Rgba(color)
}

/// The picture in `crop`'s circle, as it's kept, and how many pixels across it is: what's past
/// its edges, its `background`.
pub fn cropped(image: &RgbaImage, crop: Crop) -> Result<(Vec<u8>, u32), String> {
    let (width, height) = image.dimensions();
    let (left, top, side) = crop.square((width, height));
    let inside = left >= 0
        && top >= 0
        && left + i64::from(side) <= i64::from(width)
        && top + i64::from(side) <= i64::from(height);
    let square = if inside {
        image::imageops::crop_imm(image, left as u32, top as u32, side, side).to_image()
    } else {
        let mut square = RgbaImage::from_pixel(side, side, background(image));
        image::imageops::replace(&mut square, image, -left, -top);
        square
    };
    let kept = if side > SIDE {
        image::imageops::resize(&square, SIDE, SIDE, FilterType::Lanczos3)
    } else {
        square
    };
    let mut png = Vec::new();
    DynamicImage::ImageRgba8(kept.clone())
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .map_err(|error| format!("Couldn't keep the picture: {error}"))?;
    Ok((png, kept.width()))
}

/// Why a picture wasn't read.
#[derive(Debug, PartialEq)]
enum Unread {
    /// Not one, or not one it knows.
    Unknown,
    /// Bigger than any image is decoded (`images::limits`).
    TooBig,
}

impl From<ImageError> for Unread {
    fn from(error: ImageError) -> Self {
        match error {
            ImageError::Limits(_) => Self::TooBig,
            _ => Self::Unknown,
        }
    }
}

/// A picture the image crate reads, upright.
fn decode(bytes: &[u8]) -> Result<DynamicImage, Unread> {
    let mut reader = (ImageReader::new(Cursor::new(bytes)).with_guessed_format())
        .map_err(|_| Unread::Unknown)?;
    reader.limits(images::limits());
    let mut decoder = reader.into_decoder()?;
    let (width, height) = decoder.dimensions();
    if width > 0 && height > 0 {
        images::check_size(width, height).map_err(|_| Unread::TooBig)?;
    }
    let orientation = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder)?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    Ok(image)
}

/// A picture macOS reads (HEIC, say), as a TIFF, which the image crate reads. Its size is checked
/// before it's decoded: a TIFF has every pixel.
#[cfg(target_os = "macos")]
fn read_with_macos(bytes: &[u8]) -> Result<Vec<u8>, Unread> {
    // NSImage leaves objects to an autorelease pool, and not every thread that comes here has one.
    objc2::rc::autoreleasepool(|_| read_with_nsimage(bytes))
}

#[cfg(target_os = "macos")]
fn read_with_nsimage(bytes: &[u8]) -> Result<Vec<u8>, Unread> {
    use objc2::AnyThread;
    use objc2_app_kit::NSImage;
    use objc2_foundation::NSData;

    let data = NSData::with_bytes(bytes);
    let image = NSImage::initWithData(NSImage::alloc(), &data).ok_or(Unread::Unknown)?;
    // In points, twice as many pixels at most (a PDF, drawn); a photo's are its own.
    let size = image.size();
    let drawn = ((size.width * 2.) as u32, (size.height * 2.) as u32);
    for kept in image.representations() {
        let pixels = |count: isize| u32::try_from(count).ok().filter(|&count| count > 0);
        let (width, height) = match (pixels(kept.pixelsWide()), pixels(kept.pixelsHigh())) {
            (Some(width), Some(height)) => (width, height),
            _ => drawn,
        };
        images::check_size(width, height).map_err(|_| Unread::TooBig)?;
    }
    let tiff = image.TIFFRepresentation().ok_or(Unread::Unknown)?;
    Ok(tiff.to_vec())
}

/// Elsewhere there's no NSImage: a picture the image crate can't read isn't read.
#[cfg(not(target_os = "macos"))]
fn read_with_macos(_bytes: &[u8]) -> Result<Vec<u8>, Unread> {
    Err(Unread::Unknown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn png(width: u32, height: u32) -> Vec<u8> {
        // Red on the left half, blue on the right.
        let image = RgbaImage::from_fn(width, height, |x, _| {
            if x < width / 2 {
                Rgba([255, 0, 0, 255])
            } else {
                Rgba([0, 0, 255, 255])
            }
        });
        let mut bytes = Vec::new();
        DynamicImage::ImageRgba8(image)
            .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
            .unwrap();
        bytes
    }

    fn kept(bytes: &[u8], crop: impl Fn((u32, u32)) -> Crop) -> RgbaImage {
        let image = load(bytes).unwrap();
        let (png, side) = cropped(&image, crop(image.dimensions())).unwrap();
        let kept = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(kept.dimensions(), (side, side));
        kept
    }

    #[test]
    fn a_picture_is_kept_square_from_where_its_circle_is_and_small() {
        let (red, blue) = ([255, 0, 0, 255], [0, 0, 255, 255]);
        // In the middle, as wide as it can be: red on its left, blue on its right.
        let middle = kept(&png(1200, 600), Crop::middle);
        assert_eq!(middle.dimensions(), (SIDE, SIDE));
        assert_eq!(middle.get_pixel(10, 128).0, red);
        assert_eq!(middle.get_pixel(245, 128).0, blue);
        // Moved all the way left (no further than the picture's edge): red only.
        let left = kept(&png(1200, 600), |size| {
            Crop::middle(size).moved((-1000., 0.), size)
        });
        assert_eq!(left.get_pixel(245, 128).0, red);
        // Zoomed in on the right: blue only.
        let right = kept(&png(1200, 600), |size| {
            Crop::middle(size).zoomed(3., (1000., 300.), size)
        });
        assert_eq!(right.get_pixel(10, 128).0, blue);
        // A small one stays as small: never blown up.
        let image = load(&png(100, 80)).unwrap();
        let (_, side) = cropped(&image, Crop::middle(image.dimensions())).unwrap();
        assert_eq!(side, 80);
    }

    #[test]
    fn a_big_picture_is_cropped_from_one_its_short_side_source_side() {
        let image = load(&png(4000, 2000)).unwrap();
        assert_eq!(image.dimensions(), (2 * SOURCE_SIDE, SOURCE_SIDE));
    }

    #[test]
    fn the_circle_zooms_about_a_point_and_stays_near_the_picture() {
        let size = (1200, 600);
        let crop = Crop::middle(size);
        assert_eq!(crop.square(size), (300, 0, 600));
        // Zoomed in twice about its middle: half as wide, where it was.
        let twice = crop.zoomed(2., crop.center, size);
        assert_eq!(twice.square(size), (450, 150, 300));
        // About a point on its right: that point stays put on the screen, a quarter in from
        // the circle's right then as now.
        let right = crop.zoomed(2., (900., 300.), size);
        assert_eq!(right.center, (750., 300.));
        // Past the picture's edge by half its short side at most, nor zoomed out past twice
        // it, nor in past MAX_ZOOM.
        assert_eq!(Crop::margin(size), 300.);
        assert_eq!(crop.moved((0., -50.), size).center, (600., 250.));
        assert_eq!(crop.moved((0., -500.), size).center, (600., 0.));
        assert_eq!(crop.moved((0., -500.), size).square(size), (300, -300, 600));
        let out = crop.zoomed(0.1, crop.center, size);
        assert_eq!(out.zoom, MIN_ZOOM);
        assert_eq!(out.square(size), (0, -300, 1200));
        // Zoomed out all the way, it goes from side to side on the long side, past the ends.
        assert_eq!(
            out.moved((-1000., 0.), size).square(size),
            (-300, -300, 1200)
        );
        assert_eq!(out.moved((1000., 0.), size).square(size), (300, -300, 1200));
        assert_eq!(crop.zoomed(50., crop.center, size).zoom, MAX_ZOOM);
    }

    /// A picture `width` by `height` of `background`, and a square of `logo` from its top
    /// edge to its bottom, in its middle: a logo with no room around it.
    fn logo(width: u32, height: u32, background: [u8; 4], logo: [u8; 4]) -> RgbaImage {
        let (from, to) = ((width - height) / 2, (width + height) / 2);
        RgbaImage::from_fn(width, height, |x, _| {
            Rgba(if (from..to).contains(&x) {
                logo
            } else {
                background
            })
        })
    }

    #[test]
    fn a_pictures_background_is_what_most_of_its_edges_are_or_none() {
        let (white, black) = ([255; 4], [20, 20, 20, 255]);
        // The logo is on its top and bottom edges, but white is on more of them, and all the
        // way down its sides.
        assert_eq!(background(&logo(300, 100, white, black)).0, white);
        // See-through, whatever color its clear pixels say.
        let clear = [255, 255, 255, 0];
        assert_eq!(background(&logo(300, 100, clear, black)).0, [0; 4]);
        // A JPEG's gray, a shade either side of 128, isn't split: it outvotes the red.
        let noisy = RgbaImage::from_fn(100, 100, |x, y| match (x + y) % 10 {
            0..4 => Rgba([200, 30, 30, 255]),
            n if n % 2 == 0 => Rgba([126, 126, 126, 255]),
            _ => Rgba([129, 129, 129, 255]),
        });
        let gray = background(&noisy).0;
        assert!(
            gray[..3]
                .iter()
                .all(|channel| (126..=129).contains(channel)),
            "{gray:?}"
        );
        assert_eq!(gray[3], 255);
    }

    #[test]
    fn past_a_pictures_edges_its_kept_with_its_background_around_it() {
        let (white, black) = ([255; 4], [20, 20, 20, 255]);
        let image = logo(300, 100, white, black);
        // Zoomed out all the way about the logo: it's in the middle, half the circle across,
        // white around it, past the picture's top and bottom too.
        let crop = Crop::middle(image.dimensions()).zoomed(MIN_ZOOM, (150., 50.), (300, 100));
        let (png, side) = cropped(&image, crop).unwrap();
        assert_eq!(side, 200);
        let kept = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(kept.get_pixel(100, 100).0, black);
        assert_eq!(kept.get_pixel(100, 10).0, white, "past its top");
        assert_eq!(kept.get_pixel(10, 100).0, white, "beside the logo, on it");
        // See-through around a logo stays so.
        let clear = [0; 4];
        let image = logo(300, 100, clear, black);
        let (png, _) = cropped(&image, crop).unwrap();
        let kept = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(kept.get_pixel(100, 100).0, black);
        assert_eq!(kept.get_pixel(100, 10).0, clear);
        assert_eq!(kept.get_pixel(5, 5).0, clear);
    }

    #[test]
    fn what_isnt_a_picture_is_said() {
        assert_eq!(
            load(b"Hello, this is text").unwrap_err(),
            "That isn't a picture Wavelope can read."
        );
    }

    #[test]
    fn a_picture_too_big_to_decode_is_refused_by_its_size() {
        // One row, so it's quick to make; a side as long is refused before any of it is read.
        let long = png(20_000, 1);
        assert_eq!(load(&long).unwrap_err(), "That picture is too big.");
        assert_eq!(read_with_macos(&long).unwrap_err(), Unread::TooBig);
        // Only the start of one, 60,000 pixels a side: its bytes don't say it's big.
        let mut start = png(1, 1);
        start[16..24].copy_from_slice(&[0, 0, 0xea, 0x60, 0, 0, 0xea, 0x60]);
        assert!(load(&start).is_err());
        assert!(read_with_macos(&png(40, 20)).is_ok());
    }
}
