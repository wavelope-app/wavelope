//! A contact's picture, as it's kept (`contacts.picture`): a PNG, square, `SIDE` pixels across
//! at most, cut from the middle of the picture chosen, turned upright as its camera said
//! (EXIF). What the image crate can't read (HEIC, from an iPhone) macOS reads (NSImage). No gpui:
//! unit tested.

use std::io::Cursor;

use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, imageops::FilterType};

/// How many pixels across a picture is kept, at most: twice the card's (88 points), and some.
pub const SIDE: u32 = 256;

/// The picture in `bytes` as it's kept, and how many pixels across it is; or what's wrong, to say.
pub fn prepare(bytes: &[u8]) -> Result<(Vec<u8>, u32), String> {
    let image = decode(bytes)
        .or_else(|| decode(&read_with_macos(bytes)?))
        .ok_or("That isn't a picture Waterway can read.")?;
    let side = image.width().min(image.height());
    if side == 0 {
        return Err("That picture is empty.".into());
    }
    let square = image.crop_imm(
        (image.width() - side) / 2,
        (image.height() - side) / 2,
        side,
        side,
    );
    let kept = if side > SIDE {
        square.resize_exact(SIDE, SIDE, FilterType::Lanczos3)
    } else {
        square
    };
    let mut png = Vec::new();
    DynamicImage::ImageRgba8(kept.to_rgba8())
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

    #[test]
    fn a_picture_is_kept_square_from_its_middle_and_small() {
        let (kept, side) = prepare(&png(1200, 600)).unwrap();
        assert_eq!(side, SIDE);
        let image = image::load_from_memory(&kept).unwrap();
        assert_eq!((image.width(), image.height()), (SIDE, SIDE));
        // From the middle: red on its left, blue on its right.
        let rgba = image.to_rgba8();
        assert_eq!(rgba.get_pixel(10, 128).0, [255, 0, 0, 255]);
        assert_eq!(rgba.get_pixel(245, 128).0, [0, 0, 255, 255]);
        // A small one stays as small: never blown up.
        let (_, side) = prepare(&png(100, 80)).unwrap();
        assert_eq!(side, 80);
    }

    #[test]
    fn what_isnt_a_picture_is_said() {
        assert_eq!(
            prepare(b"Hello, this is text"),
            Err("That isn't a picture Waterway can read.".into())
        );
    }
}
