//! Fonts compiled into the binary.
//!
//! Albert Sans, by Andreas Rasmussen, is the font for everything. It's under the SIL Open Font
//! License (assets/fonts/OFL.txt). These are Google Fonts' static instances of the weights the
//! app uses: regular, medium, semibold and bold. ⌘ and other symbols it lacks come from the
//! system font.

use std::borrow::Cow;

use gpui::App;

/// The family name the faces below register under.
pub const FAMILY: &str = "Albert Sans";

pub fn load(cx: &mut App) {
    let fonts = vec![
        Cow::Borrowed(include_bytes!("../assets/fonts/AlbertSans-Regular.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/AlbertSans-Medium.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/AlbertSans-SemiBold.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/AlbertSans-Bold.ttf").as_slice()),
    ];
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        eprintln!("Waterway couldn't load its fonts: {error:#}");
    }
}
