//! A contact's picture, as it's kept (`contacts.picture`): a PNG, square, `SIDE` pixels across
//! at most, cut from the picture chosen where its circle was put (`Crop`: moved and zoomed in
//! `picture_crop.rs`), turned upright as its camera said (EXIF). What the image crate can't read
//! (HEIC, from an iPhone) macOS reads (NSImage). No gpui: unit tested.

use std::io::Cursor;

use image::{
    DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbaImage, imageops::FilterType,
};

/// How many pixels across a picture is kept, at most: twice the card's (88 points), and some.
pub const SIDE: u32 = 256;

/// How far in a picture can be zoomed: its circle a fifth of its short side across.
pub const MAX_ZOOM: f32 = 5.;

/// The short side of a picture as it's cropped, at most: zoomed in all the way, still `SIDE`
/// pixels in the circle.
pub const SOURCE_SIDE: u32 = SIDE * MAX_ZOOM as u32;

/// The picture in `bytes`, upright, its short side `SOURCE_SIDE` at most, to crop; or what's
/// wrong, to say.
pub fn load(bytes: &[u8]) -> Result<RgbaImage, String> {
    let image = decode(bytes)
        .or_else(|| decode(&read_with_macos(bytes)?))
        .ok_or("That isn't a picture Waterway can read.")?;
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
/// short side; `MAX_ZOOM`), and the point in its middle, in the picture's pixels.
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

    /// The same, but zoomed in as far as it can be, at most, and the circle all on the picture.
    pub fn clamped(self, size: (u32, u32)) -> Self {
        let zoom = self.zoom.clamp(1., MAX_ZOOM);
        let half = size.0.min(size.1) as f32 / zoom / 2.;
        let within = |at: f32, length: u32| at.clamp(half, (length as f32 - half).max(half));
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
        let zoom = zoom.clamp(1., MAX_ZOOM);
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

    /// The square the circle is in, in the picture's whole pixels: left, top and side.
    pub fn square(&self, size: (u32, u32)) -> (u32, u32, u32) {
        let crop = self.clamped(size);
        let side = (crop.side(size).round() as u32).clamp(1, size.0.min(size.1));
        let at = |center: f32, length: u32| {
            ((center - side as f32 / 2.).round().max(0.) as u32).min(length - side)
        };
        (at(crop.center.0, size.0), at(crop.center.1, size.1), side)
    }
}

/// The picture in `crop`'s circle, as it's kept, and how many pixels across it is.
pub fn cropped(image: &RgbaImage, crop: Crop) -> Result<(Vec<u8>, u32), String> {
    let (left, top, side) = crop.square(image.dimensions());
    let square = image::imageops::crop_imm(image, left, top, side, side).to_image();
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

/// A picture the image crate reads, upright.
fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    let mut decoder = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_decoder()
        .ok()?;
    let orientation = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    Some(image)
}

/// A picture macOS reads (HEIC, say), as a TIFF, which the image crate reads.
fn read_with_macos(bytes: &[u8]) -> Option<Vec<u8>> {
    use objc2::AnyThread;
    use objc2_app_kit::NSImage;
    use objc2_foundation::NSData;

    let data = NSData::with_bytes(bytes);
    let image = NSImage::initWithData(NSImage::alloc(), &data)?;
    Some(image.TIFFRepresentation()?.to_vec())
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
    fn the_circle_zooms_about_a_point_and_stays_on_the_picture() {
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
        // Never out past the picture's edge, nor zoomed out past it, nor in past MAX_ZOOM.
        assert_eq!(crop.moved((0., -50.), size).center, (600., 300.));
        assert_eq!(crop.zoomed(0.5, crop.center, size).zoom, 1.);
        assert_eq!(crop.zoomed(50., crop.center, size).zoom, MAX_ZOOM);
    }

    #[test]
    fn what_isnt_a_picture_is_said() {
        assert_eq!(
            load(b"Hello, this is text").unwrap_err(),
            "That isn't a picture Waterway can read."
        );
    }
}
