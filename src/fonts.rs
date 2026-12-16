//! Fonts compiled into the binary.
//!
//! Atkinson Hyperlegible Next, by the Braille Institute, is the font for everything: drawn for
//! readers with low vision, every letter as unlike the others as it can be (I l 1, O 0, rn m),
//! picked in `references/message-fonts.html` as friendlier than Albert Sans, before it. It's
//! under the SIL Open Font License (assets/fonts/OFL.txt). These are Google Fonts' static
//! instances of the weights the app uses: regular, medium, semibold and bold. ⌘ and other
//! symbols it lacks come from the system font.

use std::borrow::Cow;

use gpui::App;

/// The family name the faces below register under.
pub const FAMILY: &str = "Atkinson Hyperlegible Next";

pub fn load(cx: &mut App) {
    let fonts = vec![
        Cow::Borrowed(
            include_bytes!("../assets/fonts/AtkinsonHyperlegibleNext-Regular.ttf").as_slice(),
        ),
        Cow::Borrowed(
            include_bytes!("../assets/fonts/AtkinsonHyperlegibleNext-Medium.ttf").as_slice(),
        ),
        Cow::Borrowed(
            include_bytes!("../assets/fonts/AtkinsonHyperlegibleNext-SemiBold.ttf").as_slice(),
        ),
        Cow::Borrowed(
            include_bytes!("../assets/fonts/AtkinsonHyperlegibleNext-Bold.ttf").as_slice(),
        ),
    ];
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        log::error!("Waterway couldn't load its fonts: {error:#}");
    }
}
