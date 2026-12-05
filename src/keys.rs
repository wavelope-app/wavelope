//! Actions and their keys.
//!
//! One key does each thing to a message: `a` archives, `s` marks as spam, and so on. Plain
//! letters work wherever the keyboard isn't in a text field. In a text field the letters type,
//! so there the same keys with ⌘ do it (⌘A, ⌘S, …), except where the field uses that shortcut
//! itself: ⌘A selects all and ⌘C copies there. A few have no ⌘ version because macOS uses it for
//! something else: ⌘M minimizes, ⌘N writes a new message, ⌘F searches.
//!
//! None of the one-key actions are in the menu bar: a menu item shows its first key, and a
//! plain letter there would take that letter from every text field.
//!
//! Deleting (to the trash) is `d` (⌘D in a text field), and ⌫ or ⌘⌫ outside one (a text field
//! keeps its own: ⌘⌫ deletes to the start of the line there).

use gpui::{App, KeyBinding, actions};

use crate::text_field;

actions!(
    mail,
    [
        Archive,
        ToggleRead,
        ToggleSpam,
        ApproveSender,
        ToggleNews,
        Delete,
        CopySenderAddress,
        OpenInNewWindow,
        Reply,
        ReplyAll,
        Forward,
        PowerThrough,
        NextEmail,
        PreviousEmail,
        ScrollDown,
        ScrollUp,
        GoBack,
        NewMessage,
        Find,
        ShowSettings,
        ToggleHelp,
        ShowInbox,
        ShowNews,
        ShowSent,
        ShowDrafts,
        ShowArchive,
        ShowSpam,
        ShowTrash,
        Quit,
        CloseWindow,
        Minimize,
        Zoom,
    ]
);

pub fn bind_keys(cx: &mut App) {
    // A window with mail in it: the main window, and a message open in its own window.
    let plain = Some("Mail && !TextField");
    let any = Some("Mail");
    let reading = Some("EmailView && !TextField");
    let tabs = Some("MainWindow && !TextField");
    cx.bind_keys([
        // ⌘ versions first: the first key bound to an action is the one a menu would show.
        KeyBinding::new("cmd-a", Archive, any),
        KeyBinding::new("a", Archive, plain),
        KeyBinding::new("m", ToggleRead, plain),
        KeyBinding::new("cmd-s", ToggleSpam, any),
        KeyBinding::new("s", ToggleSpam, plain),
        KeyBinding::new("cmd-y", ApproveSender, any),
        KeyBinding::new("y", ApproveSender, plain),
        KeyBinding::new("n", ToggleNews, plain),
        KeyBinding::new("cmd-d", Delete, any),
        KeyBinding::new("cmd-backspace", Delete, any),
        KeyBinding::new("d", Delete, plain),
        KeyBinding::new("backspace", Delete, plain),
        KeyBinding::new("delete", Delete, plain),
        KeyBinding::new("cmd-c", CopySenderAddress, any),
        KeyBinding::new("c", CopySenderAddress, plain),
        KeyBinding::new("cmd-o", OpenInNewWindow, any),
        KeyBinding::new("o", OpenInNewWindow, plain),
        KeyBinding::new("cmd-r", Reply, any),
        KeyBinding::new("r", Reply, plain),
        KeyBinding::new("cmd-shift-r", ReplyAll, any),
        KeyBinding::new("shift-r", ReplyAll, plain),
        KeyBinding::new("f", Forward, plain),
        KeyBinding::new("cmd-p", PowerThrough, any),
        KeyBinding::new("p", PowerThrough, plain),
        KeyBinding::new("j", NextEmail, reading),
        KeyBinding::new("k", PreviousEmail, reading),
        KeyBinding::new("space", ScrollDown, reading),
        KeyBinding::new("shift-space", ScrollUp, reading),
        KeyBinding::new("down", ScrollDown, reading),
        KeyBinding::new("up", ScrollUp, reading),
        KeyBinding::new("cmd-[", GoBack, any),
        // ⌘Z outside a text field undoes the last thing done to a message. In a field the
        // field's own binding runs, and undoes typing.
        KeyBinding::new("cmd-z", text_field::Undo, any),
        // Escape outside a text field still closes a menu or goes back a page. Inside a field,
        // the field's own binding runs first and this one only if the field let it through.
        KeyBinding::new("escape", text_field::DismissMenu, any),
        KeyBinding::new("cmd-n", NewMessage, None),
        KeyBinding::new("cmd-f", Find, Some("MainWindow")),
        KeyBinding::new("/", Find, tabs),
        KeyBinding::new("cmd-,", ShowSettings, None),
        KeyBinding::new("cmd-/", ToggleHelp, Some("MainWindow")),
        // The tabs in their order, then Spam and Trash from the ⋮ menu (`Mailbox::ALL`).
        KeyBinding::new("cmd-1", ShowInbox, None),
        KeyBinding::new("cmd-2", ShowSent, None),
        KeyBinding::new("cmd-3", ShowNews, None),
        KeyBinding::new("cmd-4", ShowDrafts, None),
        KeyBinding::new("cmd-5", ShowArchive, None),
        KeyBinding::new("cmd-6", ShowSpam, None),
        KeyBinding::new("cmd-7", ShowTrash, None),
        // The same without ⌘ outside a text field. After the ⌘ versions, so the View menu shows
        // those.
        KeyBinding::new("1", ShowInbox, tabs),
        KeyBinding::new("2", ShowSent, tabs),
        KeyBinding::new("3", ShowNews, tabs),
        KeyBinding::new("4", ShowDrafts, tabs),
        KeyBinding::new("5", ShowArchive, tabs),
        KeyBinding::new("6", ShowSpam, tabs),
        KeyBinding::new("7", ShowTrash, tabs),
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
        KeyBinding::new("cmd-m", Minimize, None),
    ]);
}
