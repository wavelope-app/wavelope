//! Fonts compiled into the binary.
//!
//! Atkinson Hyperlegible Next, by the Braille Institute, is the font for everything: drawn for
//! readers with low vision, every letter as unlike the others as it can be (I l 1, O 0, rn m),
//! picked in `references/message-fonts.html` as friendlier than Albert Sans, before it. It's
//! under the SIL Open Font License (assets/fonts/OFL.txt). These are Google Fonts' static
//! instances (version 2.001) of the weights the app uses, regular, medium, semibold and bold,
//! each upright and italic: without an italic face, italic text was drawn upright. ⌘ and other
//! symbols it lacks come from the system font.

use std::borrow::Cow;

use gpui::App;

/// The family name the faces below register under.
pub const FAMILY: &str = "Atkinson Hyperlegible Next";

/// Each face's file, upright and italic in each weight.
const FACES: [&[u8]; 8] = [
    include_bytes!("../assets/fonts/AtkinsonHyperlegibleNext-Regular.ttf"),
    include_bytes!("../assets/fonts/AtkinsonHyperlegibleNext-Italic.ttf"),
    include_bytes!("../assets/fonts/AtkinsonHyperlegibleNext-Medium.ttf"),
    include_bytes!("../assets/fonts/AtkinsonHyperlegibleNext-MediumItalic.ttf"),
    include_bytes!("../assets/fonts/AtkinsonHyperlegibleNext-SemiBold.ttf"),
    include_bytes!("../assets/fonts/AtkinsonHyperlegibleNext-SemiBoldItalic.ttf"),
    include_bytes!("../assets/fonts/AtkinsonHyperlegibleNext-Bold.ttf"),
    include_bytes!("../assets/fonts/AtkinsonHyperlegibleNext-BoldItalic.ttf"),
];

pub fn load(cx: &mut App) {
    let fonts = FACES.iter().map(|face| Cow::Borrowed(*face)).collect();
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        log::error!("Wavelope couldn't load its fonts: {error:#}");
    }
}
