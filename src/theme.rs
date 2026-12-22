//! Colors, fonts and the System / Light / Dark appearance setting.

use std::borrow::Cow;

use gpui::{
    App, AssetSource, Background, BoxShadow, ColorSpace, Div, Global, Hsla, Pixels, SharedString,
    Styled, Window, WindowAppearance, div, linear_color_stop, linear_gradient, point, prelude::*,
    px,
};

use crate::LogErr;
use crate::color::oklch;
use crate::store::{ContactStatus, Mailbox, Store};

/// The font for everything: Atkinson Hyperlegible Next, compiled in (`fonts.rs`).
pub const SANS: &str = crate::fonts::FAMILY;
/// For code in a message being written: the system's monospaced font, SF Mono.
pub const MONO: &str = ".AppleSystemUIFontMonospaced";

/// How big the interface is against the sizes the code gives it: everything but a message's
/// text, which has a size of its own (`email_view::BODY_SIZE`). Its type, its line heights and
/// what holds a line (a button, a tab's pill, a keycap) grow with it; the room around them
/// stays. 105%, picked with the font in `references/message-fonts.html`.
pub const UI_SCALE: f32 = 1.05;

/// `size` in the interface (`UI_SCALE`), in pixels: a text size, a line height, the height of
/// what holds a line.
pub fn ui_px(size: f32) -> Pixels {
    px(size * UI_SCALE)
}

/// A window's rem, the text size where nothing sets one (gpui's is 16 px), in the interface's
/// scale. Set as the window opens.
pub fn scale_window(window: &mut Window) {
    window.set_rem_size(ui_px(16.));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub const ALL: [ThemeMode; 3] = [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark];

    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::System => "System",
            ThemeMode::Light => "Light",
            ThemeMode::Dark => "Dark",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            ThemeMode::System => "system",
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            ThemeMode::System => "icons/contrast.svg",
            ThemeMode::Light => "icons/sun.svg",
            ThemeMode::Dark => "icons/moon.svg",
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.code() == code)
    }
}

/// Every color is OKLCH (lightness, chroma, hue; see `color.rs`), drawn in Display P3. No frame:
/// one page from the window's top edge to its bottom, the toolbar on it. In the light, "Linen"
/// (`references/frameless.html`, tuned): an off-white with a little warmth, its grays (text,
/// headings, borders, shadows) in its hue. The blue, from the app icon, is the accent's.
#[derive(Clone, Debug)]
pub struct Theme {
    pub mode: ThemeMode,
    pub background: Hsla,
    /// Menus, popovers, cards.
    pub surface: Hsla,
    /// The sheet of paper a message is on.
    pub sheet: Hsla,
    /// A row's sheet marked for an action (`marks.rs`, `v`): soft gold.
    pub marked_sheet: Hsla,
    /// The sheet's shadow: its darkest layer, the others fainter.
    pub sheet_shadow: Hsla,
    pub text: Hsla,
    /// A section's heading (the inbox's New, a date in the archive, a part of the settings):
    /// a little grayer than the text, so the sheets under it come first.
    pub heading: Hsla,
    pub secondary_text: Hsla,
    /// A message's signature, being read or written: a step fainter than `secondary_text` (and
    /// the quotes in it), toward `placeholder`.
    pub signature: Hsla,
    pub placeholder: Hsla,
    pub disabled: Hsla,
    pub icon: Hsla,
    pub separator: Hsla,
    pub border: Hsla,
    pub hover: Hsla,
    /// The selected row in a list.
    pub selected_row: Hsla,
    /// The dot beside the first line of the selected message's sheet in a list, and of the
    /// current one's in a thread: gold.
    pub selection_dot: Hsla,
    pub accent: Hsla,
    /// Text on an accent background.
    pub accent_text: Hsla,
    /// A recipient's pill in To, Cc and Bcc (`pills.rs`): its outline, in the accent's tint; and
    /// selected, the tint it's filled with and its text.
    pub pill_line: Hsla,
    pub pill: Hsla,
    pub pill_text: Hsla,
    /// The round button that shows and hides a quote (`email_view::quote_button`): the pill's
    /// tint, paler (55% of it on the sheet), ringed in `pill_line`; under the mouse, `pill`
    /// ringed halfway to the accent. Its chevrons are the accent.
    pub quote_button: Hsla,
    pub quote_button_hover_line: Hsla,
    pub selection: Hsla,
    pub misspelling: Hsla,
    /// A link in a message's text, and in what's written: ink, a little toward violet, apart
    /// from the accent so it isn't taken for a control, with the contrast of text; and the
    /// hairline under it, in its lighter tint.
    pub link: Hsla,
    pub link_line: Hsla,
    /// A sender who isn't approved yet, purple: their name in a list and the question mark in a
    /// circle before it, with its glow; the band over their mail, on its background, inside its
    /// border (darker, to stand out from the page around it).
    pub new_sender: Hsla,
    pub new_sender_background: Hsla,
    pub new_sender_border: Hsla,
    pub new_sender_glow: Hsla,
    /// The circle a picture of who wrote a message is a placeholder on (`margin.rs`).
    pub picture: Hsla,
    /// An unread message's folded corner (`fold.rs`): its lining, light at the fold and deep at
    /// the corner's tip, and the shadow the corner casts on the sheet (and how dark it gets
    /// standing up, as it turns over).
    pub fold_lining_light: Hsla,
    pub fold_lining: Hsla,
    pub fold_shadow: Hsla,
    /// Spam, and anything else that warns; the band over mail in Spam on its background, inside
    /// its border (as a new sender's is in purple).
    pub danger: Hsla,
    pub danger_background: Hsla,
    pub danger_border: Hsla,
    /// Something done well: a message marked read after it's been open a while (and its
    /// words, in light a green dark enough for small text: 6.1:1 on the paper).
    pub success: Hsla,
    /// Marking a message read: the pill on its sheet's edge filling with `read_fill`, in a ring
    /// of `read_ring` (`references/read-countdown.html`, Tint).
    pub read_fill: Hsla,
    pub read_ring: Hsla,
    /// Icons, labels, typed text and the caret on the toolbar, which is on the page: the
    /// headings' color.
    pub toolbar_text: Hsla,
    pub toolbar_placeholder: Hsla,
    /// The search field's fill.
    pub toolbar_field: Hsla,
    /// A toolbar button under the mouse.
    pub toolbar_hover: Hsla,
    /// A button (`references/buttons.html`, Pills, raised; the colours reviewed): Plain and
    /// Danger the open tab's paper with its shadow, lit under the mouse, pressed down flat;
    /// Danger's key ringed in `danger_ring`. Primary and Destructive filled, a step darker under
    /// the mouse (dark: lighter) and another pressed, their words and key in `primary_text` and
    /// `destructive_text`. White on `primary` is 5.0:1 in light (on `accent`, 4.3:1).
    pub button: Hsla,
    pub button_hover: Hsla,
    pub button_pressed: Hsla,
    pub danger_ring: Hsla,
    pub primary: Hsla,
    pub primary_hover: Hsla,
    pub primary_pressed: Hsla,
    pub primary_text: Hsla,
    pub destructive: Hsla,
    pub destructive_hover: Hsla,
    pub destructive_pressed: Hsla,
    pub destructive_text: Hsla,
    /// The page around what a question's about, dimmed (`confirm/bubble.rs`).
    pub question_dim: Hsla,
    /// The open tab's pill, and its name on it: a sheet of paper lying on the page, its shadow a
    /// sheet's in a list (`pill_shadow`), the text on it.
    pub tab_pill: Hsla,
    pub tab_pill_text: Hsla,
    /// A drawer that isn't open: a ghost of the open one's pill, a sheet's color two fifths of
    /// the way there from the page (`references/drawers-faint-pills.html`, Ghosts of the open
    /// one, tuned, then softer), with two fifths of its shadow (`ghost_pill_shadow`); under the
    /// mouse, a sheet's color itself.
    pub drawer_field: Hsla,
    pub drawer_field_hover: Hsla,
    /// The drawers along the bottom of the page (`root/drawers.rs`): their colors are on how
    /// many each holds, a circle, Sort through's yellow and Get back to's red (and the latest
    /// news and Read later, in theirs, and New senders, yellow in Contacts); the others' that
    /// count (Drafts, Approved, Blocked) gray (`drawer_count`, its number `drawer_count_text`).
    /// Empty, Sort through, Get back to and theirs have a green check (`drawer_check`), as the
    /// list of one does. Each has its line under its name too (`Theme::drawer`,
    /// `Theme::contacts_drawer`).
    pub sort_through: DrawerColors,
    pub get_back_to: DrawerColors,
    pub drawer_count: Hsla,
    pub drawer_count_text: Hsla,
    pub drawer_check: Hsla,
    /// Finding in a thread (`find.rs`): a word found, marked behind it in a soft yellow; the one
    /// gone to a deeper gold (`found_current`), its text darker (`found_current_text`). A
    /// message's count under its writer, a chip (`found_chip`, `found_chip_text`); the ticks
    /// along the window's right edge (`found_tick`, the one gone to `selection_dot`), the part in
    /// view a shade behind them (`found_view`).
    pub found: Hsla,
    pub found_current: Hsla,
    pub found_current_text: Hsla,
    pub found_chip: Hsla,
    pub found_chip_text: Hsla,
    pub found_tick: Hsla,
    pub found_view: Hsla,
    /// A neutral gray: the line under the archive's name over its list (`stroke`).
    pub gray: DrawerColors,
    /// The line under the name over each list that isn't a named drawer's (`Theme::section`).
    pub sections: Sections,
    /// News's blue, a little deeper than the accent, and the letters on it: a contact's News
    /// badge, and the News side of their card's Inbox / News switch.
    pub news: Hsla,
    pub news_text: Hsla,
    /// A contact's card, floating over a page or over their mail on their page
    /// (`contact_card.rs`, `references/contact-card-blue.html`, Mist, tuned): a soft blue, barely
    /// off the sheets, with no edge; the line across it, a switch segment or button under the
    /// mouse, the outline of its switch and buttons (white, as a sheet) in its blue; and its
    /// shadow, blue too.
    pub contact_card: Hsla,
    pub contact_card_rule: Hsla,
    pub contact_card_hover: Hsla,
    pub contact_card_button_edge: Hsla,
    pub contact_card_shadow: Hsla,
    /// An image in a message's text (`text_field.rs`): the chip around its icon and alt text,
    /// and the icon, a little picture: sky, sun and a green hill.
    pub image_chip: Hsla,
    pub image_sky: Hsla,
    pub image_sun: Hsla,
    pub image_hill: Hsla,
    /// A message forwarded in another, in a box on the same sheet (`email_view.rs`,
    /// `references/forwarded-outline.html`, Bead): its line, a step darker than `border` (in the
    /// dark, `border` is too faint for an edge), and its ink, "Forwarded" on the line.
    pub forward_line: Hsla,
    pub forward_ink: Hsla,
}

impl Global for Theme {}

/// A drawer's colors (`references/drawers-tabs.html`): its own (yellow, red, or a gray), on the
/// circle round how many it holds (`front`), and the number in it (`text`); and the line under
/// its name over its list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawerColors {
    pub front: Hsla,
    pub text: Hsla,
    pub stroke: Hsla,
}

/// The line under a list's name, a color of its own for each of a tab's lists (the named drawers
/// have theirs): Sent green, Drafts charcoal, Spam brown, Blocked purple, the Trash white, with
/// a faint shadow under it where the page is nearly white too (`trash_shadow`); Contacts'
/// Approved Sent's green, New senders New sender's purple, Blocked Blocked's, Spammers Spam's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sections {
    pub sent: Hsla,
    pub drafts: Hsla,
    pub new_senders: Hsla,
    pub spam: Hsla,
    pub blocked: Hsla,
    pub trash: Hsla,
    pub trash_shadow: Option<Hsla>,
    /// The Contacts tab's: a rose, no mailbox's.
    pub contacts: Hsla,
    /// Settings': a turquoise, under no tab.
    pub settings: Hsla,
}

/// A drawer's colors: its own, the number on it, and the line under its name.
fn drawer(front: (f32, f32, f32), text: (f32, f32, f32), stroke: (f32, f32, f32)) -> DrawerColors {
    DrawerColors {
        front: oklch(front.0, front.1, front.2).into(),
        text: oklch(text.0, text.1, text.2).into(),
        stroke: oklch(stroke.0, stroke.1, stroke.2).into(),
    }
}

impl Theme {
    /// A list's own color: the line under its name over it, and its empty drawing's (`empty.rs`).
    /// The named drawers' is their line's (News's as the inbox's: its archive gray, the latest
    /// news yellow, Read later red); the others' their own (`Sections`).
    pub fn section(&self, mailbox: Mailbox) -> Hsla {
        match mailbox {
            Mailbox::Inbox | Mailbox::News => self.sort_through.stroke,
            Mailbox::Later | Mailbox::ReadLater => self.get_back_to.stroke,
            Mailbox::Archive | Mailbox::NewsArchive => self.gray.stroke,
            Mailbox::Sent => self.sections.sent,
            Mailbox::Drafts => self.sections.drafts,
            Mailbox::Junk => self.sections.spam,
            Mailbox::Blocked => self.sections.blocked,
            Mailbox::Trash => self.sections.trash,
        }
    }

    /// The shadow under a list's line, where it's as light as the page (the Trash's white).
    pub fn section_shadow(&self, mailbox: Mailbox) -> Option<Hsla> {
        (mailbox == Mailbox::Trash)
            .then_some(self.sections.trash_shadow)
            .flatten()
    }

    /// The colors of a drawer (`navigation::Tab::drawers`): Sort through's yellow, Get back to's
    /// red (and News's latest news and Read later the same); the others gray, the line under the
    /// archives' names gray too, Sent's and Drafts' their own.
    pub fn drawer(&self, mailbox: Mailbox) -> DrawerColors {
        match mailbox {
            Mailbox::Inbox | Mailbox::News => self.sort_through,
            Mailbox::Later | Mailbox::ReadLater => self.get_back_to,
            Mailbox::Sent => self.plain_drawer(self.sections.sent),
            Mailbox::Drafts => self.plain_drawer(self.sections.drafts),
            Mailbox::Archive
            | Mailbox::NewsArchive
            | Mailbox::Junk
            | Mailbox::Blocked
            | Mailbox::Trash => self.plain_drawer(self.gray.stroke),
        }
    }

    /// The colors of one of Contacts' drawers: Approved, Blocked and Spammers gray, as Spam's;
    /// New senders Sort through's yellow, there being someone to sort out. The line under its
    /// name is its own: Approved's Sent's green, New senders' New sender's purple, Blocked's
    /// Blocked's, Spammers' Spam's brown.
    pub fn contacts_drawer(&self, group: ContactStatus) -> DrawerColors {
        match group {
            ContactStatus::Known => self.plain_drawer(self.sections.sent),
            ContactStatus::New => DrawerColors {
                stroke: self.sections.new_senders,
                ..self.sort_through
            },
            ContactStatus::Blocked => self.plain_drawer(self.sections.blocked),
            ContactStatus::Spammer => self.plain_drawer(self.sections.spam),
        }
    }

    /// A drawer with no color of its own: its count gray, the line under its name `stroke`.
    fn plain_drawer(&self, stroke: Hsla) -> DrawerColors {
        DrawerColors {
            front: self.drawer_count,
            text: self.drawer_count_text,
            stroke,
        }
    }

    pub(crate) fn light(mode: ThemeMode) -> Self {
        Self {
            mode,
            // Linen: the page, and the sheets with a trace of it.
            background: oklch(0.973, 0.008, 88.).into(),
            surface: oklch(0.996, 0.002, 88.).into(),
            sheet: oklch(0.996, 0.002, 88.).into(),
            marked_sheet: oklch(0.950, 0.075, 92.).into(),
            sheet_shadow: oklch(0.300, 0.040, 88.).hsla().alpha(0.11),
            // Warm ink, a little redder than the page.
            text: oklch(0.250, 0.011, 78.).into(),
            heading: oklch(0.440, 0.011, 78.).into(),
            secondary_text: oklch(0.520, 0.011, 78.).into(),
            signature: oklch(0.590, 0.010, 78.).into(),
            placeholder: oklch(0.700, 0.009, 78.).into(),
            disabled: oklch(0.760, 0.008, 78.).into(),
            icon: oklch(0.560, 0.012, 78.).into(),
            // The page a few steps darker, in its hue.
            separator: oklch(0.923, 0.012, 88.).into(),
            border: oklch(0.875, 0.014, 88.).into(),
            hover: oklch(0.945, 0.012, 88.).into(),
            selected_row: oklch(0.935, 0.030, 240.).into(),
            selection_dot: oklch(0.760, 0.150, 82.).into(),
            accent: oklch(0.580, 0.160, 250.).into(),
            accent_text: oklch(1., 0., 0.).into(),
            pill_line: oklch(0.800, 0.070, 245.).into(),
            pill: oklch(0.935, 0.035, 245.).into(),
            pill_text: oklch(0.430, 0.130, 255.).into(),
            quote_button: oklch(0.962, 0.019, 245.).into(),
            quote_button_hover_line: oklch(0.690, 0.115, 248.).into(),
            selection: oklch(0.580, 0.160, 250.).hsla().alpha(0.2),
            misspelling: oklch(0.641, 0.229, 23.).into(),
            link: oklch(0.455, 0.155, 264.).into(),
            link_line: oklch(0.455, 0.155, 264.).hsla().alpha(0.45),
            new_sender: oklch(0.540, 0.200, 305.).into(),
            new_sender_background: oklch(0.955, 0.035, 305.).into(),
            new_sender_border: oklch(0.760, 0.120, 305.).into(),
            new_sender_glow: oklch(0.620, 0.230, 305.).hsla().alpha(0.55),
            picture: oklch(0.923, 0.012, 88.).into(),
            fold_lining_light: oklch(0.780, 0.100, 240.).into(),
            fold_lining: oklch(0.580, 0.160, 250.).into(),
            fold_shadow: oklch(0.300, 0.040, 88.).hsla().alpha(0.30),
            danger: oklch(0.560, 0.190, 25.).into(),
            danger_background: oklch(0.955, 0.025, 25.).into(),
            danger_border: oklch(0.780, 0.100, 25.).into(),
            success: oklch(0.480, 0.130, 150.).into(),
            read_fill: oklch(0.560, 0.140, 150.).hsla().alpha(0.16),
            read_ring: oklch(0.560, 0.140, 150.).hsla().alpha(0.35),
            // The toolbar on the page: `heading`, `placeholder`, `hover`; the open tab a `sheet`
            // with the `text` on it.
            toolbar_text: oklch(0.440, 0.011, 78.).into(),
            toolbar_placeholder: oklch(0.700, 0.009, 78.).into(),
            toolbar_field: oklch(0.945, 0.012, 88.).into(),
            toolbar_hover: oklch(0.945, 0.012, 88.).into(),
            question_dim: oklch(0.200, 0.020, 80.).hsla().alpha(0.14),
            button: oklch(0.996, 0.002, 88.).into(),
            button_hover: oklch(1., 0., 0.).into(),
            button_pressed: oklch(0.925, 0.014, 88.).into(),
            danger_ring: oklch(0.700, 0.140, 25.).into(),
            primary: oklch(0.545, 0.160, 252.).into(),
            primary_hover: oklch(0.510, 0.160, 252.).into(),
            primary_pressed: oklch(0.480, 0.155, 252.).into(),
            primary_text: oklch(1., 0., 0.).into(),
            destructive: oklch(0.545, 0.190, 25.).into(),
            destructive_hover: oklch(0.510, 0.185, 25.).into(),
            destructive_pressed: oklch(0.480, 0.175, 25.).into(),
            destructive_text: oklch(1., 0., 0.).into(),
            tab_pill: oklch(0.996, 0.002, 88.).into(),
            tab_pill_text: oklch(0.250, 0.011, 78.).into(),
            drawer_field: oklch(0.982, 0.006, 88.).into(),
            drawer_field_hover: oklch(0.996, 0.002, 88.).into(),
            // From `references/inbox-mist.html`.
            sort_through: drawer(
                (0.880, 0.155, 93.),
                (0.360, 0.080, 75.),
                (0.840, 0.165, 88.),
            ),
            get_back_to: drawer(
                (0.635, 0.195, 27.),
                (0.990, 0.010, 25.),
                (0.635, 0.195, 27.),
            ),
            gray: drawer(
                (0.790, 0.010, 78.),
                (0.280, 0.012, 78.),
                (0.740, 0.012, 78.),
            ),
            // A count with no color of its own: the page a step deeper, the warm ink on it.
            drawer_count: oklch(0.905, 0.012, 88.).into(),
            drawer_count_text: oklch(0.400, 0.011, 78.).into(),
            drawer_check: oklch(0.600, 0.170, 142.).into(),
            found: oklch(0.925, 0.115, 95.).hsla().alpha(0.62),
            found_current: oklch(0.835, 0.175, 84.).into(),
            found_current_text: oklch(0.230, 0.030, 70.).into(),
            found_chip: oklch(0.930, 0.100, 93.).into(),
            found_chip_text: oklch(0.400, 0.070, 75.).into(),
            found_tick: oklch(0.800, 0.140, 90.).into(),
            found_view: oklch(0.300, 0.040, 88.).hsla().alpha(0.07),
            sections: Sections {
                sent: oklch(0.660, 0.160, 148.).into(),
                // Charcoal: nearly black, a trace of the page's warmth in it.
                drafts: oklch(0.300, 0.010, 78.).into(),
                new_senders: oklch(0.540, 0.200, 305.).into(),
                spam: oklch(0.540, 0.085, 55.).into(),
                blocked: oklch(0.580, 0.190, 305.).into(),
                trash: oklch(1., 0., 0.).into(),
                trash_shadow: Some(oklch(0.300, 0.040, 88.).hsla().alpha(0.30)),
                contacts: oklch(0.640, 0.170, 5.).into(),
                settings: oklch(0.700, 0.125, 192.).into(),
            },
            news: oklch(0.560, 0.140, 240.).into(),
            news_text: oklch(0.985, 0.008, 240.).into(),
            contact_card: oklch(0.995, 0.014, 244.).into(),
            contact_card_rule: oklch(0.945, 0.026, 244.).into(),
            contact_card_hover: oklch(0.967, 0.024, 244.).into(),
            contact_card_button_edge: oklch(0.915, 0.032, 244.).into(),
            contact_card_shadow: oklch(0.300, 0.070, 255.).hsla().alpha(0.13),
            image_chip: oklch(0.950, 0.010, 88.).into(),
            image_sky: oklch(0.800, 0.095, 228.).into(),
            image_sun: oklch(0.880, 0.165, 92.).into(),
            image_hill: oklch(0.640, 0.165, 148.).into(),
            forward_line: oklch(0.850, 0.014, 88.).into(),
            forward_ink: oklch(0.520, 0.070, 80.).into(),
        }
    }

    /// "Warm graphite" (`references/dark.html`): a neutral grey with a trace of warmth, Linen's
    /// dark (`references/frameless.html`), the toolbar on it as on the light page.
    pub(crate) fn dark(mode: ThemeMode) -> Self {
        Self {
            mode,
            background: oklch(0.215, 0.005, 70.).into(),
            surface: oklch(0.265, 0.006, 70.).into(),
            sheet: oklch(0.250, 0.006, 70.).into(),
            marked_sheet: oklch(0.400, 0.080, 88.).into(),
            sheet_shadow: oklch(0., 0., 0.).hsla().alpha(0.45),
            text: oklch(0.880, 0.010, 85.).into(),
            heading: oklch(0.770, 0.010, 80.).into(),
            secondary_text: oklch(0.705, 0.011, 75.).into(),
            signature: oklch(0.635, 0.010, 75.).into(),
            placeholder: oklch(0.530, 0.009, 75.).into(),
            disabled: oklch(0.460, 0.008, 75.).into(),
            icon: oklch(0.680, 0.010, 75.).into(),
            separator: oklch(0.295, 0.006, 70.).into(),
            border: oklch(0.355, 0.007, 70.).into(),
            hover: oklch(0.265, 0.006, 70.).into(),
            selected_row: oklch(0.310, 0.025, 245.).into(),
            selection_dot: oklch(0.820, 0.140, 86.).into(),
            accent: oklch(0.720, 0.130, 240.).into(),
            accent_text: oklch(0.210, 0.030, 250.).into(),
            pill_line: oklch(0.470, 0.075, 245.).into(),
            pill: oklch(0.330, 0.050, 245.).into(),
            pill_text: oklch(0.870, 0.060, 240.).into(),
            quote_button: oklch(0.294, 0.026, 245.).into(),
            quote_button_hover_line: oklch(0.595, 0.102, 242.).into(),
            selection: oklch(0.720, 0.130, 240.).hsla().alpha(0.25),
            misspelling: oklch(0.716, 0.210, 21.).into(),
            link: oklch(0.800, 0.090, 262.).into(),
            link_line: oklch(0.800, 0.090, 262.).hsla().alpha(0.45),
            new_sender: oklch(0.740, 0.150, 305.).into(),
            new_sender_background: oklch(0.300, 0.060, 305.).into(),
            new_sender_border: oklch(0.440, 0.110, 305.).into(),
            new_sender_glow: oklch(0.680, 0.200, 305.).hsla().alpha(0.60),
            picture: oklch(0.320, 0.007, 70.).into(),
            fold_lining_light: oklch(0.800, 0.090, 235.).into(),
            fold_lining: oklch(0.620, 0.130, 245.).into(),
            fold_shadow: oklch(0., 0., 0.).hsla().alpha(0.50),
            danger: oklch(0.720, 0.165, 25.).into(),
            danger_background: oklch(0.300, 0.050, 25.).into(),
            danger_border: oklch(0.450, 0.110, 25.).into(),
            success: oklch(0.780, 0.135, 155.).into(),
            read_fill: oklch(0.780, 0.135, 155.).hsla().alpha(0.26),
            read_ring: oklch(0.780, 0.135, 155.).hsla().alpha(0.40),
            // The toolbar on the page: `heading`, `placeholder`, `hover`; the open tab a sheet a
            // step lighter than a message's, with the `text` on it.
            toolbar_text: oklch(0.770, 0.010, 80.).into(),
            toolbar_placeholder: oklch(0.530, 0.009, 75.).into(),
            toolbar_field: oklch(0.265, 0.006, 70.).into(),
            toolbar_hover: oklch(0.265, 0.006, 70.).into(),
            question_dim: oklch(0., 0., 0.).hsla().alpha(0.32),
            button: oklch(0.290, 0.008, 70.).into(),
            button_hover: oklch(0.315, 0.008, 70.).into(),
            button_pressed: oklch(0.300, 0.007, 70.).into(),
            danger_ring: oklch(0.560, 0.140, 25.).into(),
            primary: oklch(0.720, 0.130, 240.).into(),
            primary_hover: oklch(0.760, 0.125, 240.).into(),
            primary_pressed: oklch(0.680, 0.130, 240.).into(),
            primary_text: oklch(0.210, 0.030, 250.).into(),
            destructive: oklch(0.700, 0.165, 25.).into(),
            destructive_hover: oklch(0.740, 0.155, 25.).into(),
            destructive_pressed: oklch(0.660, 0.165, 25.).into(),
            destructive_text: oklch(0.200, 0.040, 25.).into(),
            tab_pill: oklch(0.290, 0.008, 70.).into(),
            tab_pill_text: oklch(0.880, 0.010, 85.).into(),
            drawer_field: oklch(0.229, 0.005, 70.).into(),
            drawer_field_hover: oklch(0.250, 0.006, 70.).into(),
            // The mockup's, toned down: a little darker and less bright on the dark page.
            sort_through: drawer(
                (0.760, 0.125, 90.),
                (0.240, 0.045, 80.),
                (0.740, 0.120, 90.),
            ),
            get_back_to: drawer(
                (0.580, 0.140, 27.),
                (0.950, 0.012, 25.),
                (0.600, 0.145, 27.),
            ),
            gray: drawer(
                (0.500, 0.009, 70.),
                (0.940, 0.005, 70.),
                (0.540, 0.009, 70.),
            ),
            // A count with no color of its own: a step above the page, the text on it; the
            // check lighter on the dark page.
            drawer_count: oklch(0.340, 0.007, 70.).into(),
            drawer_count_text: oklch(0.880, 0.010, 85.).into(),
            drawer_check: oklch(0.760, 0.150, 142.).into(),
            found: oklch(0.680, 0.100, 88.).hsla().alpha(0.26),
            found_current: oklch(0.830, 0.145, 88.).into(),
            found_current_text: oklch(0.200, 0.040, 80.).into(),
            found_chip: oklch(0.340, 0.050, 85.).into(),
            found_chip_text: oklch(0.860, 0.090, 88.).into(),
            found_tick: oklch(0.640, 0.100, 88.).into(),
            found_view: oklch(1., 0., 0.).hsla().alpha(0.07),
            // A little darker and calmer on the dark page; the Trash's white as the text's.
            sections: Sections {
                sent: oklch(0.700, 0.140, 150.).into(),
                // Charcoal would vanish into the dark page: a light warm gray, the Trash's white
                // dimmed.
                drafts: oklch(0.700, 0.006, 70.).into(),
                new_senders: oklch(0.740, 0.150, 305.).into(),
                spam: oklch(0.620, 0.080, 60.).into(),
                blocked: oklch(0.660, 0.150, 305.).into(),
                trash: oklch(0.960, 0.005, 70.).into(),
                trash_shadow: None,
                contacts: oklch(0.700, 0.140, 5.).into(),
                settings: oklch(0.740, 0.115, 192.).into(),
            },
            news: oklch(0.560, 0.120, 240.).into(),
            news_text: oklch(0.975, 0.008, 240.).into(),
            contact_card: oklch(0.262, 0.013, 245.).into(),
            contact_card_rule: oklch(0.320, 0.025, 245.).into(),
            contact_card_hover: oklch(0.294, 0.023, 245.).into(),
            contact_card_button_edge: oklch(0.354, 0.023, 245.).into(),
            contact_card_shadow: oklch(0.080, 0.030, 255.).hsla().alpha(0.55),
            image_chip: oklch(0.300, 0.008, 70.).into(),
            image_sky: oklch(0.620, 0.100, 232.).into(),
            image_sun: oklch(0.860, 0.150, 92.).into(),
            image_hill: oklch(0.600, 0.140, 150.).into(),
            forward_line: oklch(0.405, 0.008, 70.).into(),
            forward_ink: oklch(0.780, 0.075, 85.).into(),
        }
    }

    fn resolve(mode: ThemeMode, appearance: WindowAppearance) -> Self {
        let dark = match mode {
            ThemeMode::System => matches!(
                appearance,
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
        };
        if dark {
            Self::dark(mode)
        } else {
            Self::light(mode)
        }
    }
}

pub fn theme(cx: &App) -> &Theme {
    cx.global::<Theme>()
}

/// Reads the saved mode and sets the theme before the first window opens.
pub fn init(cx: &mut App) {
    let mode = cx
        .global::<Store>()
        .setting("theme")
        .ok()
        .flatten()
        .and_then(|code| ThemeMode::from_code(&code))
        .unwrap_or(ThemeMode::System);
    cx.set_window_appearance(native_appearance(mode));
    let theme = Theme::resolve(mode, cx.window_appearance());
    cx.set_global(theme);
}

/// Switches the mode, remembers it, and makes the native window chrome follow along.
pub fn set_mode(mode: ThemeMode, window: &mut Window, cx: &mut App) {
    let result = cx.global::<Store>().set_setting("theme", mode.code());
    result.log_err("save the appearance");
    cx.set_window_appearance(native_appearance(mode));
    let theme = Theme::resolve(mode, window.appearance());
    cx.set_global(theme);
    cx.refresh_windows();
}

/// Called when the window's appearance changes (the system switched, or an override applied).
pub fn appearance_changed(window: &mut Window, cx: &mut App) {
    let mode = theme(cx).mode;
    let theme = Theme::resolve(mode, window.appearance());
    cx.set_global(theme);
    window.refresh();
}

fn native_appearance(mode: ThemeMode) -> Option<WindowAppearance> {
    match mode {
        ThemeMode::System => None,
        ThemeMode::Light => Some(WindowAppearance::Light),
        ThemeMode::Dark => Some(WindowAppearance::Dark),
    }
}

/// Where the page scrolls under the toolbar, it fades into it: the page's color at the top,
/// clear at the bottom (`ui::TOOLBAR_FADE` high), blended in Oklab.
pub fn toolbar_fade(theme: &Theme) -> Background {
    linear_gradient(
        180.,
        linear_color_stop(theme.background, 0.),
        linear_color_stop(theme.background.opacity(0.), 1.),
    )
    .color_space(ColorSpace::Oklab)
}

/// A sheet of paper's shadow: a hairline at its edge, a close soft shadow, and a wide faint
/// one below, as if it lay a little above the page.
pub fn sheet_shadow(theme: &Theme) -> Vec<BoxShadow> {
    shadow(theme, &SHEET_SHADOW)
}

/// A shadow's layers: how dark (of `Theme::sheet_shadow`), how far down, blur and spread.
type ShadowLayer = (f32, f32, f32, f32);

const SHEET_SHADOW: [ShadowLayer; 4] = [
    (0.55, 0., 0., 0.5),
    (0.6, 1., 3., 0.),
    (0.5, 8., 24., -4.),
    (0.35, 24., 48., -12.),
];
/// A message's sheet in a list: the hairline and a close shadow, lower than a message open lies.
const CARD_SHADOW: [ShadowLayer; 3] = [(0.55, 0., 0., 0.5), (0.6, 1., 3., 0.), (0.4, 3., 8., -2.)];

/// A message's sheet in a list: lying close to the page, all of them alike.
pub fn card_shadow(theme: &Theme) -> Vec<BoxShadow> {
    shadow(theme, &CARD_SHADOW)
}

/// The open tab's pill: a list's sheet's hairline and close shadow, flatter still.
pub fn pill_shadow(theme: &Theme) -> Vec<BoxShadow> {
    shadow(theme, &CARD_SHADOW[..2])
}

/// How much of the open pill's shadow a drawer that isn't open has.
const GHOST_SHADOW: f32 = 0.4;

/// A question's bubble, beside what it's about: a hairline at its edge, and a soft shadow
/// under it, as if it floated a little above the page.
pub fn bubble_shadow(theme: &Theme) -> Vec<BoxShadow> {
    shadow(
        theme,
        &[(2.2, 0., 0., 0.5), (1.1, 6., 5., 0.), (0.9, 16., 12., 0.)],
    )
}

/// A drawer that isn't open (`Theme::drawer_field`): the open pill's shadow, faint.
pub fn ghost_pill_shadow(theme: &Theme) -> Vec<BoxShadow> {
    let mut shadow = pill_shadow(theme);
    for layer in &mut shadow {
        layer.color = layer.color.opacity(GHOST_SHADOW);
    }
    shadow
}

/// A list's sheet lifting off the page, `lifted` of the way (0 to 1) from its own shadow
/// (`card_shadow`) to a sheet's (`sheet_shadow`): a row shrinking into its envelope, which flies.
pub fn lifting_shadow(theme: &Theme, lifted: f32) -> Vec<BoxShadow> {
    let lifted = lifted.clamp(0., 1.);
    let none = (0., 0., 0., 0.);
    let layers: Vec<ShadowLayer> = SHEET_SHADOW
        .iter()
        .enumerate()
        .map(|(index, &(alpha, y, blur, spread))| {
            let card = CARD_SHADOW.get(index).copied().unwrap_or(none);
            let lerp = |a: f32, b: f32| a + (b - a) * lifted;
            (
                lerp(card.0, alpha),
                lerp(card.1, y),
                lerp(card.2, blur),
                lerp(card.3, spread),
            )
        })
        .collect();
    shadow(theme, &layers)
}

fn shadow(theme: &Theme, layers: &[ShadowLayer]) -> Vec<BoxShadow> {
    layers
        .iter()
        .map(|&(alpha, y, blur, spread)| BoxShadow {
            color: theme.sheet_shadow.opacity(alpha),
            offset: point(px(0.), px(y)),
            blur_radius: px(blur),
            spread_radius: px(spread),
            inset: false,
        })
        .collect()
}

/// Rounded panel with a shadow, used for menus.
pub fn menu_panel(cx: &App) -> Div {
    let theme = theme(cx);
    div()
        .occlude()
        .flex()
        .flex_col()
        .p_1()
        .bg(theme.surface)
        .rounded(px(9.))
        .border_1()
        .border_color(theme.border)
        .shadow_lg()
        .font_family(SANS)
        .text_size(ui_px(14.))
        .line_height(ui_px(20.))
        .text_color(theme.text)
}

/// SVG icons compiled into the binary (Lucide, ISC license).
pub struct Assets;

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        fn icon_bytes(path: &str) -> Option<&'static [u8]> {
            match path {
                $(concat!("icons/", $name, ".svg") => {
                    Some(include_bytes!(concat!("../assets/icons/", $name, ".svg")))
                })*
                _ => None,
            }
        }
    };
}

icons!(
    "arrow-big-up",
    "ban",
    "bold",
    "building-2",
    "check",
    "check-bold",
    "chevron-down",
    "chevron-left",
    "chevron-right",
    "chevrons-right",
    "circle-help",
    "code",
    "command",
    "contrast",
    "download",
    "ellipsis-vertical",
    "eye-off",
    "file",
    "file-archive",
    "file-image",
    "file-text",
    "forward",
    "grip-vertical",
    "heading",
    "heading-1",
    "heading-2",
    "heading-3",
    "image-off",
    "italic",
    "languages",
    "link",
    "list",
    "list-ordered",
    "mail",
    "moon",
    "option",
    "paperclip",
    "plus",
    "remove-formatting",
    "reply",
    "search",
    "send",
    "settings",
    "shield-alert",
    "spell-check",
    "square-pen",
    "strikethrough",
    "sun",
    "text-quote",
    "trash-2",
    "user-round",
    "user-round-search",
    "x",
);

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(icon_bytes(path).map(Cow::Borrowed))
    }

    fn list(&self, _path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_list_of_a_tab_s_has_a_color_of_its_own() {
        use crate::navigation::Tab;
        for theme in [Theme::light(ThemeMode::Light), Theme::dark(ThemeMode::Dark)] {
            for tab in Tab::ALL {
                let lists = tab.drawers();
                let colors: Vec<Hsla> = lists.iter().map(|list| theme.section(*list)).collect();
                for (index, color) in colors.iter().enumerate() {
                    assert!(!colors[..index].contains(color), "{:?}", lists[index]);
                }
            }
            // The named drawers' lines are theirs; News's are the inbox's.
            for mailbox in [Mailbox::Later, Mailbox::ReadLater, Mailbox::News] {
                assert_eq!(theme.section(mailbox), theme.drawer(mailbox).stroke);
            }
            let pairs = [
                (Mailbox::NewsArchive, Mailbox::Archive),
                (Mailbox::News, Mailbox::Inbox),
                (Mailbox::ReadLater, Mailbox::Later),
            ];
            for (news, inbox) in pairs {
                assert_eq!(theme.drawer(news), theme.drawer(inbox), "{news:?}");
                assert_eq!(theme.section(news), theme.section(inbox), "{news:?}");
            }
            // Writings' drawers, and Contacts' Approved and Blocked, have no color of their
            // own: their counts gray, the line under each name its own. Drafts' is charcoal in
            // the light. New senders is Sort through's yellow, its line purple.
            let plain = |colors: DrawerColors, stroke: Hsla| {
                assert_eq!(colors, theme.plain_drawer(stroke));
            };
            plain(theme.drawer(Mailbox::Sent), theme.sections.sent);
            plain(theme.drawer(Mailbox::Drafts), theme.sections.drafts);
            let groups = [
                (ContactStatus::Known, theme.sections.sent),
                (ContactStatus::Blocked, theme.sections.blocked),
                (ContactStatus::Spammer, theme.sections.spam),
            ];
            for (group, stroke) in groups {
                plain(theme.contacts_drawer(group), stroke);
            }
            let new_senders = theme.contacts_drawer(ContactStatus::New);
            assert_eq!(new_senders.front, theme.sort_through.front);
            assert_eq!(new_senders.text, theme.sort_through.text);
            assert_eq!(new_senders.stroke, theme.sections.new_senders);
            let drafts = theme.section(Mailbox::Drafts);
            if theme.mode == ThemeMode::Light {
                assert!(drafts.l < 0.35 && drafts.s < 0.2, "charcoal: {drafts:?}");
            }
        }
        // White on the light page gets a shadow; nothing else needs one.
        let light = Theme::light(ThemeMode::Light);
        assert!(light.section_shadow(Mailbox::Trash).is_some());
        assert!(light.section_shadow(Mailbox::Junk).is_none());
    }

    #[test]
    fn every_icon_in_the_folder_is_compiled_in() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icons");
        for entry in std::fs::read_dir(folder).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            if name.ends_with(".svg") {
                let path = format!("icons/{name}");
                assert!(
                    Assets.load(&path).unwrap().is_some(),
                    "{path} isn't in icons!"
                );
            }
        }
    }

    #[test]
    fn the_drawers_colors_are_on_their_counts_gray_without_their_own_the_check_green() {
        for theme in [Theme::light(ThemeMode::Light), Theme::dark(ThemeMode::Dark)] {
            // Sort through's yellow, Get back to's red, the latest news and Read later the same.
            let yellow = theme.drawer(Mailbox::Inbox);
            let red = theme.drawer(Mailbox::Later);
            assert_eq!(theme.drawer(Mailbox::News).front, yellow.front);
            assert_eq!(theme.drawer(Mailbox::ReadLater).front, red.front);
            assert!(yellow.front.s > 0.3 && red.front.s > 0.3);
            // The archives, Spam, Blocked and the Trash, a gray count if any; the line under the
            // archives' names stays gray.
            for mailbox in [
                Mailbox::Archive,
                Mailbox::NewsArchive,
                Mailbox::Junk,
                Mailbox::Blocked,
                Mailbox::Trash,
            ] {
                let colors = theme.drawer(mailbox);
                assert_eq!(colors.front, theme.drawer_count, "{mailbox:?}");
                assert_eq!(colors.text, theme.drawer_count_text, "{mailbox:?}");
                assert!(colors.front.s < 0.2, "gray: {:?}", colors.front);
            }
            assert_eq!(theme.section(Mailbox::Archive), theme.gray.stroke);
            // Green: about a third of the way round (OKLCH's 142° is HSL's 106°).
            let hue = theme.drawer_check.h * 360.;
            assert!(
                (90. ..150.).contains(&hue),
                "green: {:?}",
                theme.drawer_check
            );
        }
    }
}
