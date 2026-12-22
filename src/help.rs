//! The keyboard shortcuts panel, opened from the toolbar's ⋮ menu or with ⌘/.

use gpui::{App, Pixels, div, prelude::*, px};

use crate::theme::{self, theme, ui_px};

struct Section {
    title: &'static str,
    shortcuts: &'static [(&'static [&'static str], &'static str)],
}

const SECTIONS: &[Section] = &[
    Section {
        title: "A message (in a list or open)",
        shortcuts: &[
            (
                &["A", "⌘A"],
                "Archive the whole thread (and mark read); news, in News's archive",
            ),
            (
                &["S", "⌘S"],
                "Sort through: the whole thread; news, in the latest news",
            ),
            (
                &["D", "⌘D"],
                "Get back to: the whole thread there; news, in Read later",
            ),
            (&["X", "⌘X"], "Spam (an approved sender's asks first)"),
            (&["E"], "Block the sender (an approved one asks first)"),
            (
                &["⌫", "⌘⌫"],
                "Delete: to the Trash (it asks first); a draft, for good",
            ),
            (
                &["⇧A", "⇧S", "⇧D"],
                "In the Inbox: open the archive, Sort through, Get back to",
            ),
            (
                &["⇧E", "⇧X", "⇧T"],
                "In the Inbox: open Blocked, Spam, the Trash",
            ),
            (&["⇧S", "⇧D"], "In Writings: open Sent, Drafts"),
            (
                &["⇧A", "⇧S", "⇧D"],
                "In News: open its archive, latest news, Read later",
            ),
            (
                &["⇧A", "⇧S", "⇧D", "⇧X"],
                "In Contacts: open Approved, New senders, Blocked, Spammers",
            ),
            (
                &["Q"],
                "Approve the sender; in Spam, not spam: back where it was",
            ),
            (&["M"], "Mark read, or unread"),
            (
                &["⇧N"],
                "The sender's mail to News (it asks first); in News, out of it",
            ),
            (&["C", "⌘C"], "Copy the sender's address"),
            (&["O", "⌘O"], "Open in a new window (also ⌘-click)"),
            (
                &["R", "⌘R"],
                "Reply, to everyone (take them out of To and Cc to narrow it)",
            ),
            (&["F"], "Forward"),
            (&["⌘Z", "⇧⌘Z"], "Undo the last of these, do it again"),
        ],
    },
    Section {
        title: "Lists",
        shortcuts: &[
            (&["j", "↓"], "Next message"),
            (&["k", "↑"], "Previous message"),
            (&["h", "l"], "Previous, next section (a mailbox's dates)"),
            (&["g", "G"], "First, last message"),
            (
                &["⌃D", "⌃U"],
                "Half a page down, up, gliding (in Contacts too)",
            ),
            (&["Return", "Space"], "Open the selected message"),
            (
                &["4j", "4a", "5G"],
                "A count first: 4 rows down; archive 4, from this one; the fifth",
            ),
            (
                &["v"],
                "Mark rows as you move (gold); v again keeps them, for more",
            ),
            (
                &["⇧Click"],
                "Start marking at a row; marking, mark all up to it (a click marks or unmarks one)",
            ),
            (&["⇧V"], "Unmark the selected row (marking, it stops there)"),
            (&["Esc"], "Unmark them (a key then acts on all marked)"),
            (&["⇧1–4"], "Inbox, Writings (Sent, Drafts), News, Contacts"),
            (
                &["h", "l"],
                "On a contact's page: the previous, next contact",
            ),
            (&["i"], "In Contacts: edit the contact"),
            (&["n"], "In Contacts: add one"),
            (
                &["q", "s", "e"],
                "In Contacts: move to Approved, New senders, Blocked (e asks)",
            ),
            (
                &["m"],
                "In Contacts: merge those marked, into the selected one (it asks first; ← → ↑ ↓ pick what to keep)",
            ),
            (&["⌥Tab", "⇧⌥Tab"], "Next, previous tab, around"),
            (&["Tab", "⇧Tab"], "Next, previous drawer of the tab's"),
            (
                &["0", "⌘0"],
                "The ⋮ menu (0 with no count before it): j, k, h, l, g, G and Return in it",
            ),
            (&["/"], "Search all mail (⌘F too, but on a thread)"),
        ],
    },
    Section {
        title: "Reading",
        shortcuts: &[
            (&["j", "k"], "Next, previous message of the thread"),
            (&["g", "G"], "First, last message of the thread"),
            (&["h", "l"], "Previous, next thread (the list's)"),
            (&["Space", "⇧Space"], "Scroll down, up"),
            (&["⌃D", "⌃U"], "Half a page down, up, gliding"),
            (&["⌃Q"], "Show or hide the quote at the end of a reply"),
            (&["⇧O"], "The original, as it came, in a window of its own"),
            (
                &["⌘F"],
                "Find in the thread: Return, ⌘G next; ⇧Return, ⇧⌘G previous",
            ),
            (&["Esc"], "Back to the list (closing a find first)"),
        ],
    },
    Section {
        title: "Writing",
        shortcuts: &[
            (&["W", "⌘N"], "New message"),
            (&["⌘Return"], "Send"),
            (&["⌘L"], "Switch the language"),
            (
                &["⌘S"],
                "The misspelled word behind the cursor, then the one before",
            ),
            (
                &["1–9", "L", "I"],
                "In its menu: a suggestion, learn it, ignore it",
            ),
            (
                &["Tab", "⇧Tab"],
                "Next, previous field; in a list, its level",
            ),
            (&["⌥⌘C", "⌥⌘B"], "Cc, Bcc: show, or hide while empty"),
            (&["⌘B", "⌘I", "⌘⇧X"], "Bold, italic, struck through"),
            (&["⌘E", "⌘K"], "Monospaced, a link (to the URL copied)"),
            (&["⌘⌥1–3", "⌘⌥0"], "A heading, text again"),
            (&["⌘⇧8", "⌘⇧7"], "A bulleted, numbered list"),
            (&["⌃Q"], "Show or hide a reply's quote"),
            (
                &["⇧⌘⌫"],
                "Discard the draft, asking first (⌘Z brings it back)",
            ),
            (&["Esc", "⌘W"], "Close, keeping the draft"),
        ],
    },
    Section {
        title: "Anywhere",
        shortcuts: &[
            (
                &["⌘[", "⌘]"],
                "Back, forward through the pages shown (the mouse's side buttons too)",
            ),
            (&["⌘,"], "Settings: signatures, languages"),
            (&["⌘/"], "These shortcuts"),
        ],
    },
];

/// Plain letters work when the keyboard isn't in a text field; in one, use them with ⌘.
pub fn panel(max_height: Pixels, cx: &App) -> impl IntoElement {
    let theme = theme(cx);
    theme::menu_panel(cx)
        .id("help")
        .w(px(478.))
        .max_h(max_height)
        .overflow_y_scroll()
        .px(px(14.))
        .py(px(10.))
        .child(
            div()
                .pb(px(6.))
                .text_size(ui_px(12.))
                .text_color(theme.secondary_text)
                .child("Letters work outside text fields; in a text field, add ⌘."),
        )
        .children(SECTIONS.iter().map(|section| {
            div()
                .pt(px(8.))
                .child(
                    div()
                        .pb(px(4.))
                        .text_size(ui_px(12.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme.secondary_text)
                        .child(section.title),
                )
                .children(section.shortcuts.iter().map(|(keys, label)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .py(px(3.))
                        .child(div().w(px(142.)).flex_none().flex().gap(px(4.)).children(
                            keys.iter().map(|key| {
                                div()
                                    .px(px(5.))
                                    .rounded(px(4.))
                                    .border_1()
                                    .border_color(theme.border)
                                    .text_size(ui_px(12.))
                                    .child(*key)
                            }),
                        ))
                        .child(div().flex_1().min_w_0().text_size(ui_px(13.)).child(*label))
                }))
        }))
}
