//! A contact's picture in its circle, made at the size it's drawn (`margin::picture_of`): scaled
//! down there once (Lanczos, not the GPU's linear sampling of a bigger texture), on the picture's
//! grey (`Theme::picture`, which shows through a transparent one: a spammer's), its last point and
//! a half fading out (`FEATHER`), so its edge blends into whatever it sits on (a list's row, a
//! selected one, a card, a pill) rather than ending on a cut. Made off the main thread, as gpui's
//! own pictures are; each size once.

use std::hash::{Hash, Hasher};
use std::io::Cursor;
use std::sync::Arc;

use gpui::{App, Asset, Hsla, Image, ImageCacheError, ImageFormat, ImageSource, RenderImage, Rgba};
use image::{ImageReader, RgbaImage, imageops};

/// How far in from a picture's edge it fades, from what's under it to all of it, in points.
pub const FEATHER: f32 = 1.5;

/// The largest side a picture is decoded from (a contact's own is a few hundred).
const LARGEST: u32 = 4096;

/// A picture as it's made: `image`, `side` device pixels across, fading over its last `feather`
/// (device pixels, in hundredths), on `ground`.
#[derive(Clone)]
pub struct Circle {
    image: Arc<Image>,
    side: u32,
    feather: u32,
    ground: [u8; 4],
}

impl Hash for Circle {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.image.id.hash(state);
        self.side.hash(state);
        self.feather.hash(state);
        self.ground.hash(state);
    }
}

/// `image`, drawn `across` points (at the window's scale), in a circle on `ground` that fades
/// into what's under it. Nothing is drawn while it's made (`img`'s `with_loading` after a moment).
pub fn circle(image: Arc<Image>, across: f32, ground: Hsla) -> ImageSource {
    let ground = rgba8(ground);
    ImageSource::Custom(Arc::new(move |window, cx| {
        let scale = window.scale_factor();
        let circle = Circle {
            image: image.clone(),
            side: (across * scale).round().max(1.) as u32,
            feather: (FEATHER * scale * 100.).round() as u32,
            ground,
        };
        window.use_asset::<Feathered>(&circle, cx)
    }))
}

/// The asset a picture in its circle is.
pub enum Feathered {}

impl Asset for Feathered {
    type Source = Circle;
    type Output = Result<Arc<RenderImage>, ImageCacheError>;

    fn load(
        circle: Self::Source,
        _cx: &mut App,
    ) -> impl std::future::Future<Output = Self::Output> + Send + 'static {
        load(circle)
    }
}

async fn load(circle: Circle) -> Result<Arc<RenderImage>, ImageCacheError> {
    let mut pixels = make(&circle).map_err(|error| {
        crate::debug_log(format_args!(
            "failed to make picture {} {} across: {error:#}",
            circle.image.id, circle.side
        ));
        ImageCacheError::Other(Arc::new(error))
    })?;
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2); // gpui uses BGRA.
    }
    Ok(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
}

/// `circle`'s picture, `side` across: centred and cut square (as `ObjectFit::Cover`), on its
/// ground, scaled, and faded at its edge.
fn make(circle: &Circle) -> anyhow::Result<RgbaImage> {
    let side = circle.side;
    let mut square = if circle.image.format == ImageFormat::Svg {
        on_ground(svg(&circle.image.bytes, side)?, circle.ground)
    } else {
        let decoded = decode(&circle.image.bytes)?;
        let (width, height) = decoded.dimensions();
        let cut = width.min(height);
        let square = imageops::crop_imm(&decoded, (width - cut) / 2, (height - cut) / 2, cut, cut);
        let square = on_ground(square.to_image(), circle.ground);
        if cut == side {
            square
        } else {
            imageops::resize(&square, side, side, imageops::FilterType::Lanczos3)
        }
    };
    fade(&mut square, circle.feather as f32 / 100.);
    Ok(square)
}

fn decode(bytes: &[u8]) -> anyhow::Result<RgbaImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(LARGEST);
    limits.max_image_height = Some(LARGEST);
    reader.limits(limits);
    Ok(reader.decode()?.into_rgba8())
}

/// An SVG drawn `side` across, its longer side filling it, centred.
fn svg(bytes: &[u8], side: u32) -> anyhow::Result<RgbaImage> {
    use resvg::{tiny_skia, usvg};
    let options = usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_string: Box::new(|_, _| None),
            resolve_data: Box::new(|_, _, _| None),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(std::str::from_utf8(bytes)?, &options)?;
    let size = tree.size();
    let scale = side as f32 / size.width().max(size.height());
    let transform = tiny_skia::Transform::from_scale(scale, scale).post_translate(
        (side as f32 - size.width() * scale) / 2.,
        (side as f32 - size.height() * scale) / 2.,
    );
    let mut pixmap =
        tiny_skia::Pixmap::new(side, side).ok_or_else(|| anyhow::anyhow!("invalid SVG size"))?;
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let mut image = RgbaImage::new(side, side);
    for (out, pixel) in image.pixels_mut().zip(pixmap.pixels()) {
        let color = pixel.demultiply();
        *out = image::Rgba([color.red(), color.green(), color.blue(), color.alpha()]);
    }
    Ok(image)
}

/// `image` over `ground`: as opaque as the ground is.
fn on_ground(mut image: RgbaImage, ground: [u8; 4]) -> RgbaImage {
    for pixel in image.pixels_mut() {
        let [r, g, b, a] = pixel.0;
        let a = a as f32 / 255.;
        let mix = |c: u8, under: u8| (c as f32 * a + under as f32 * (1. - a)).round() as u8;
        let alpha = a + ground[3] as f32 / 255. * (1. - a);
        pixel.0 = [
            mix(r, ground[0]),
            mix(g, ground[1]),
            mix(b, ground[2]),
            (alpha * 255.).round() as u8,
        ];
    }
    image
}

/// Cuts `image` to its circle, its alpha falling from all of it `feather` pixels in from the edge
/// to none at the edge (a pixel's width of soft edge, at least).
fn fade(image: &mut RgbaImage, feather: f32) {
    let radius = image.width() as f32 / 2.;
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let dx = x as f32 + 0.5 - radius;
        let dy = y as f32 + 0.5 - radius;
        let inside = radius - (dx * dx + dy * dy).sqrt();
        let alpha = if feather > 1. {
            inside / feather
        } else {
            inside + 0.5
        }
        .clamp(0., 1.);
        pixel.0[3] = (pixel.0[3] as f32 * alpha).round() as u8;
    }
}

fn rgba8(color: Hsla) -> [u8; 4] {
    let Rgba { r, g, b, a } = color.into();
    [r, g, b, a].map(|c| (c.clamp(0., 1.) * 255.).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32, color: [u8; 4]) -> Arc<Image> {
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(RgbaImage::from_pixel(width, height, image::Rgba(color)))
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        Arc::new(Image::from_bytes(ImageFormat::Png, png))
    }

    fn circle(image: Arc<Image>, side: u32, feather: f32) -> Circle {
        Circle {
            image,
            side,
            feather: (feather * 100.) as u32,
            ground: [200, 200, 200, 255],
        }
    }

    #[test]
    fn a_picture_fades_over_its_last_point() {
        // 48 pixels across (24 points at 2×), fading over its last 2 (1 point).
        let made = make(&circle(png(192, 192, [10, 20, 30, 255]), 48, 2.)).unwrap();
        assert_eq!(made.dimensions(), (48, 48));
        // Its middle all of it, its corners none; across its edge, from none to all.
        assert_eq!(made.get_pixel(24, 24).0, [10, 20, 30, 255]);
        assert_eq!(made.get_pixel(0, 0).0[3], 0);
        let edge: Vec<u8> = (0..4).map(|x| made.get_pixel(x, 24).0[3]).collect();
        assert_eq!(edge, [63, 191, 255, 255]);
    }

    #[test]
    fn a_wide_picture_is_cut_square_from_its_middle() {
        let made = make(&circle(png(300, 100, [0, 0, 255, 255]), 50, 2.)).unwrap();
        assert_eq!(made.dimensions(), (50, 50));
        assert_eq!(made.get_pixel(25, 25).0, [0, 0, 255, 255]);
    }

    #[test]
    fn a_transparent_picture_is_on_its_ground() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"/>"#;
        let image = Arc::new(Image::from_bytes(ImageFormat::Svg, svg.to_vec()));
        let made = make(&circle(image, 40, 2.)).unwrap();
        assert_eq!(made.get_pixel(20, 20).0, [200, 200, 200, 255]);
        let made = make(&circle(png(40, 40, [0, 0, 0, 0]), 40, 2.)).unwrap();
        assert_eq!(made.get_pixel(20, 20).0, [200, 200, 200, 255]);
    }
}
