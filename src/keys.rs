//! Actions and their keys.
//!
//! One key does each thing to a message. Sorting it into a drawer is a key on the left of the
//! keyboard each, as its drawer shows: `a` the archive, `s` Sort through, `d` Get back to, `e`
//! Blocked (blocking its sender), `x` Spam, and ⌫ the Trash. In News's drawers, `a`, `s` and `d`
//! sort a newsletter into its archive, the latest news and Read later. ⇧ and a drawer's key
//! (`Drawer::key`, on it in a keycap) opens it, among the drawers of the section the page is in
//! (`drawers = CODE` in the main window's key context): ⇧A, ⇧S, ⇧D, ⇧E, ⇧X and ⇧T the Inbox's
//! (the Trash's is `t`: ⌫ deletes); ⇧S and ⇧D Writings' Sent and Drafts; ⇧A, ⇧S and ⇧D News's;
//! ⇧A, ⇧S, ⇧D and ⇧X Contacts' Approved, New senders, Blocked and Spammers. Moving an
//! approved sender's mail to Spam, or blocking them, asks first. `q` approves a
//! new sender, `w` writes a new message (⌘N anywhere), `⇧N` moves the sender's mail to News,
//! after asking (and in News, takes them out of it).
//!
//! Plain letters work wherever the keyboard isn't in a text field. In a text field the letters
//! type, so there the same keys with ⌘ do it (⌘S, ⌘D, …), except where the field uses that
//! shortcut itself: ⌘A selects all (it archives elsewhere), ⌘C copies and ⌘X cuts there. A few
//! have no ⌘ version because macOS uses it for something else: ⌘Q quits, ⌘W closes, ⌘M
//! minimizes, ⌘F searches; nor does `e` (⌘E is monospaced while writing).
//!
//! None of the one-key actions are in the menu bar: a menu item shows its first key, and a
//! plain letter there would take that letter from every text field. ⌫ outside a text field (⌘⌫
//! too: a text field keeps its own, deleting to the start of the line).
//!
//! While a message is being written (in its `Compose` context), none of them act on the message
//! open: ⌘S there isn't Sort through, ⌘Z undoes typing, Escape closes what's being written. Nor
//! while a question is open over the page (`Modal`: `confirm.rs`), which has its own Return and
//! Escape.

use std::ptr::NonNull;

use block2::RcBlock;
use gpui::{
    Action, App, Context, InteractiveElement, KeyBinding, Keystroke, OperatingSystem, Window,
    actions,
};
use objc2::rc::Retained;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags, NSEventType};
use objc2_foundation::NSString;

use crate::mail::MailAction;
use crate::navigation::{Drawer, Tab};
use crate::store::{ContactStatus, Mailbox};
use crate::{debug_log, debugging};
use crate::{input_log, text_field};

actions!(
    mail,
    [
        Archive,
        GetBackTo,
        SortThrough,
        ToggleRead,
        Spam,
        ApproveSender,
        News,
        Block,
        Delete,
        DeleteThread,
        CopySenderAddress,
        OpenInNewWindow,
        Reply,
        Forward,
        NextEmail,
        PreviousEmail,
        NextThread,
        PreviousThread,
        NextContact,
        PreviousContact,
        FirstEmail,
        LastEmail,
        ScrollDown,
        ScrollUp,
        HalfPageDown,
        HalfPageUp,
        ToggleQuote,
        OpenOriginal,
        GoBack,
        HistoryBack,
        HistoryForward,
        NewMessage,
        Find,
        ShowSettings,
        ToggleHelp,
        ShowInbox,
        ShowLater,
        ShowNews,
        ShowSent,
        ShowDrafts,
        ShowArchive,
        ShowSpam,
        ShowTrash,
        ShowBlocked,
        ShowNewsArchive,
        ShowReadLater,
        ShowWritings,
        ShowContacts,
        ShowApproved,
        ShowNewSenders,
        ShowBlockedSenders,
        ShowSpammers,
        EditContact,
        NewContact,
        NextDrawer,
        PreviousDrawer,
        NextTab,
        PreviousTab,
        ToggleMoreMenu,
        MenuNext,
        MenuPrevious,
        MenuFirst,
        MenuLast,
        MenuNextGroup,
        MenuPreviousGroup,
        MenuConfirm,
        Quit,
        CloseWindow,
        Minimize,
        Zoom,
    ]
);

/// The keys that do something to a message (`Archive`, `GetBackTo`, `SortThrough`, `ToggleRead`,
/// `Spam`, `ApproveSender`, `News`, `Block`, `Delete`), each calling `act` with
/// its `MailAction`. The main window and a message's own window both take them.
pub fn on_mail_actions<E: InteractiveElement, T: 'static>(
    element: E,
    cx: &mut Context<T>,
    act: fn(&mut T, MailAction, &mut Window, &mut Context<T>),
) -> E {
    fn on<A: Action, T: 'static>(
        cx: &mut Context<T>,
        act: fn(&mut T, MailAction, &mut Window, &mut Context<T>),
        action: MailAction,
    ) -> impl Fn(&A, &mut Window, &mut App) + 'static {
        cx.listener(move |this, _: &A, window, cx| act(this, action, window, cx))
    }
    element
        .on_action(on::<Archive, T>(cx, act, MailAction::Archive))
        .on_action(on::<GetBackTo, T>(cx, act, MailAction::GetBackTo))
        .on_action(on::<SortThrough, T>(cx, act, MailAction::SortThrough))
        .on_action(on::<ToggleRead, T>(cx, act, MailAction::ToggleRead))
        .on_action(on::<Spam, T>(cx, act, MailAction::Spam))
        .on_action(on::<ApproveSender, T>(cx, act, MailAction::ApproveSender))
        .on_action(on::<News, T>(cx, act, MailAction::News))
        .on_action(on::<Block, T>(cx, act, MailAction::Block))
        .on_action(on::<Delete, T>(cx, act, MailAction::Delete))
}

/// The action that shows each mailbox (its tab, or its drawer's list), one of each: the match
/// is over every `Mailbox`, so a new one can't be left without.
macro_rules! show_actions {
    ($($action:ident => $mailbox:ident),* $(,)?) => {
        /// A key that shows `mailbox`.
        fn show_binding(
            keystrokes: &'static str,
            mailbox: Mailbox,
            context: Option<&str>,
        ) -> KeyBinding {
            match mailbox {
                $(Mailbox::$mailbox => KeyBinding::new(keystrokes, $action, context),)*
            }
        }

        /// The keys that show a mailbox, each calling `show` with it.
        pub fn on_show_actions<E: InteractiveElement, T: 'static>(
            element: E,
            cx: &mut Context<T>,
            show: fn(&mut T, Mailbox, &mut Window, &mut Context<T>),
        ) -> E {
            element$(.on_action(cx.listener(move |this, _: &$action, window, cx| {
                show(this, Mailbox::$mailbox, window, cx)
            })))*
        }
    };
}

show_actions!(
    ShowInbox => Inbox,
    ShowLater => Later,
    ShowNews => News,
    ShowSent => Sent,
    ShowDrafts => Drafts,
    ShowArchive => Archive,
    ShowSpam => Junk,
    ShowTrash => Trash,
    ShowBlocked => Blocked,
    ShowNewsArchive => NewsArchive,
    ShowReadLater => ReadLater,
);

/// ⌘1…⌘4: the toolbar's tabs (`Tab::ALL`): the Inbox, Writings, News and Contacts. Nothing else:
/// the drawers open with ⇧ and their keys. The digits alone are a count, as in Vim (`marks.rs`,
/// read by `Root::number_row`), and `0` alone the ⋮ menu.
const DIGITS: [&str; Tab::ALL.len()] = ["cmd-1", "cmd-2", "cmd-3", "cmd-4"];

/// A key that shows `tab`: its first list (Sort through, Sent, News), or the contacts.
fn tab_binding(keystrokes: &'static str, tab: Tab) -> KeyBinding {
    match tab {
        Tab::Inbox => KeyBinding::new(keystrokes, ShowInbox, None),
        Tab::Writings => KeyBinding::new(keystrokes, ShowWritings, None),
        Tab::News => KeyBinding::new(keystrokes, ShowNews, None),
        Tab::Contacts => KeyBinding::new(keystrokes, ShowContacts, None),
    }
}

/// With `WATERWAY_DEBUG`, every keystroke the app gets and the action it ran (`key enter:
/// mail_list::OpenSelected`), or `nothing` when none took it: which of the e2e test's keys the
/// VM dropped, and which got here but did nothing. What's typed in a text field stays out.
pub fn log_keystrokes(cx: &mut App) {
    if !debugging() {
        return;
    }
    cx.observe_keystrokes(|event, _, _| {
        let typing = |context: &gpui::KeyContext| context.contains("TextField");
        if event.action.is_none() && event.context_stack.iter().any(typing) {
            return;
        }
        let action = event
            .action
            .as_ref()
            .map_or("nothing", |action| action.name());
        let keystroke = event.keystroke.unparse(OperatingSystem::Mac);
        debug_log(format_args!("key {keystroke}: {action}"));
    })
    .detach();
}

pub fn bind_keys(cx: &mut App) {
    // A window with mail in it: the main window, and a message open in its own window. Not while
    // writing a message there, or while a question is open.
    let plain = Some("Mail && !TextField && !Compose && !Modal");
    let any = Some("Mail && !Compose && !Modal");
    let reading = Some("EmailView && !TextField");
    let tabs = Some("MainWindow && !TextField && !Modal");
    let menu = Some("MoreMenu");
    // The tabs by their digits, with ⌘ (the View menu shows them).
    cx.bind_keys(
        DIGITS
            .into_iter()
            .zip(Tab::ALL)
            .map(|(cmd, tab)| tab_binding(cmd, tab)),
    );
    cx.bind_keys([
        // In the Contacts tab: the contact on its page, or the one selected on the index.
        KeyBinding::new("i", EditContact, Some("Contacts && !TextField && !Modal")),
        KeyBinding::new("n", NewContact, Some("Contacts && !TextField && !Modal")),
    ]);
    cx.bind_keys([
        // ⌘ versions first: the first key bound to an action is the one a menu would show.
        // Sorting, into the drawers along the bottom, left to right: A the archive, S Sort
        // through, D Get back to, X Spam, E Blocked, ⌫ the Trash.
        KeyBinding::new("cmd-a", Archive, any),
        KeyBinding::new("a", Archive, plain),
        KeyBinding::new("cmd-s", SortThrough, any),
        KeyBinding::new("s", SortThrough, plain),
        KeyBinding::new("cmd-d", GetBackTo, any),
        KeyBinding::new("d", GetBackTo, plain),
        KeyBinding::new("cmd-x", Spam, any),
        KeyBinding::new("x", Spam, plain),
        // No ⌘E: in a text field, that's monospaced.
        KeyBinding::new("e", Block, plain),
        KeyBinding::new("cmd-backspace", Delete, any),
        KeyBinding::new("backspace", Delete, plain),
        KeyBinding::new("delete", Delete, plain),
        KeyBinding::new("m", ToggleRead, plain),
        // No ⌘Q: that quits.
        KeyBinding::new("q", ApproveSender, plain),
        KeyBinding::new("shift-n", News, plain),
        KeyBinding::new("cmd-c", CopySenderAddress, any),
        KeyBinding::new("c", CopySenderAddress, plain),
        KeyBinding::new("cmd-o", OpenInNewWindow, any),
        KeyBinding::new("o", OpenInNewWindow, plain),
        KeyBinding::new("cmd-r", Reply, any),
        KeyBinding::new("r", Reply, plain),
        KeyBinding::new("f", Forward, plain),
        // Reading: j and k go from message to message of the thread, g and G to its first and
        // last; h and l to the previous and next thread (in the list).
        KeyBinding::new("j", NextEmail, reading),
        KeyBinding::new("k", PreviousEmail, reading),
        KeyBinding::new("g", FirstEmail, reading),
        KeyBinding::new("shift-g", LastEmail, reading),
        KeyBinding::new("l", NextThread, reading),
        KeyBinding::new("h", PreviousThread, reading),
        // On a contact's page, h and l to the contact before and after (on the index), as to
        // threads while reading: in place of their mail list's dates (`mail_list.rs`, bound
        // before these, at the same depth).
        KeyBinding::new("l", NextContact, Some("ContactPage")),
        KeyBinding::new("h", PreviousContact, Some("ContactPage")),
        KeyBinding::new("space", ScrollDown, reading),
        KeyBinding::new("shift-space", ScrollUp, reading),
        KeyBinding::new("down", ScrollDown, reading),
        KeyBinding::new("up", ScrollUp, reading),
        // Half a page, gliding there, as Neovim does with smooth scrolling.
        KeyBinding::new("ctrl-d", HalfPageDown, reading),
        KeyBinding::new("ctrl-u", HalfPageUp, reading),
        // The quote at the end of a reply, hidden until it's asked for: as while writing a
        // reply, one key for both (q approves a sender).
        KeyBinding::new("ctrl-q", ToggleQuote, reading),
        // The original: the message's HTML as it came, in a window of its own.
        KeyBinding::new("shift-o", OpenOriginal, reading),
        // ⌘[ and ⌘], as in a browser (and Finder): back and forward through the main window's
        // history (`root/history.rs`), as the mouse's side buttons go. Not while writing: they
        // don't take a message being written away. In a message's own window, ⌘[ closes it.
        KeyBinding::new("cmd-[", GoBack, Some("EmailWindow && !Compose && !Modal")),
        KeyBinding::new(
            "cmd-[",
            HistoryBack,
            Some("MainWindow && !Compose && !Modal"),
        ),
        KeyBinding::new(
            "cmd-]",
            HistoryForward,
            Some("MainWindow && !Compose && !Modal"),
        ),
        // ⌘Z outside a text field undoes the last thing done to a message. In a field the
        // field's own binding runs, and undoes typing.
        KeyBinding::new("cmd-z", text_field::Undo, any),
        // Escape outside a text field still closes a menu or goes back a page. Inside a field,
        // the field's own binding runs first and this one only if the field let it through.
        KeyBinding::new("escape", text_field::DismissMenu, any),
        KeyBinding::new("cmd-n", NewMessage, None),
        KeyBinding::new("w", NewMessage, plain),
        KeyBinding::new("cmd-f", Find, Some("MainWindow")),
        KeyBinding::new("/", Find, tabs),
        KeyBinding::new("cmd-,", ShowSettings, None),
        KeyBinding::new("cmd-/", ToggleHelp, Some("MainWindow")),
        // Tab and ⇧Tab cycle the visible drawers. ⌥Tab and ⇧⌥Tab cycle the toolbar tabs.
        KeyBinding::new("tab", NextDrawer, tabs),
        KeyBinding::new("shift-tab", PreviousDrawer, tabs),
        KeyBinding::new("alt-tab", NextTab, tabs),
        KeyBinding::new("alt-shift-tab", PreviousTab, tabs),
        // 0 opens the ⋮ menu; in it, the keys move as in a list.
        // And 0, with no count before it (`Root::number_row`).
        KeyBinding::new("cmd-0", ToggleMoreMenu, Some("MainWindow")),
        KeyBinding::new("j", MenuNext, menu),
        KeyBinding::new("down", MenuNext, menu),
        KeyBinding::new("k", MenuPrevious, menu),
        KeyBinding::new("up", MenuPrevious, menu),
        KeyBinding::new("g", MenuFirst, menu),
        KeyBinding::new("shift-g", MenuLast, menu),
        KeyBinding::new("l", MenuNextGroup, menu),
        KeyBinding::new("h", MenuPreviousGroup, menu),
        KeyBinding::new("enter", MenuConfirm, menu),
        KeyBinding::new("space", MenuConfirm, menu),
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
        KeyBinding::new("cmd-m", Minimize, None),
    ]);
    cx.bind_keys(drawer_bindings());
}

/// ⇧ and a drawer's key (`Drawer::key`) opens it, among the drawers of the section the page is
/// in: the main window says which in its key context (`drawers = inbox`, `Root::drawer_keys`),
/// so ⇧S is Sort through on the Inbox's pages, Sent on Writings', the latest news on News's and
/// New senders on Contacts'. Not in a text field (it types the capital) or under a question.
fn drawer_bindings() -> Vec<KeyBinding> {
    let mut bindings = Vec::new();
    for tab in Tab::ALL {
        let context = format!(
            "MainWindow && drawers == {} && !TextField && !Modal",
            tab.code()
        );
        for drawer in tab.drawer_row() {
            let Some(keystrokes) = shifted(drawer.key()) else {
                continue;
            };
            bindings.push(match drawer {
                Drawer::Mail(mailbox) => show_binding(keystrokes, mailbox, Some(&context)),
                Drawer::Contacts(group) => {
                    let context = Some(context.as_str());
                    match group {
                        ContactStatus::Known => KeyBinding::new(keystrokes, ShowApproved, context),
                        ContactStatus::New => KeyBinding::new(keystrokes, ShowNewSenders, context),
                        ContactStatus::Blocked => {
                            KeyBinding::new(keystrokes, ShowBlockedSenders, context)
                        }
                        ContactStatus::Spammer => {
                            KeyBinding::new(keystrokes, ShowSpammers, context)
                        }
                    }
                }
            });
        }
    }
    bindings
}

/// A drawer's key with ⇧, as a binding has it (`KeyBinding::new` keeps it for good).
fn shifted(key: char) -> Option<&'static str> {
    Some(match key {
        'a' => "shift-a",
        's' => "shift-s",
        'd' => "shift-d",
        'e' => "shift-e",
        'x' => "shift-x",
        't' => "shift-t",
        _ => return None,
    })
}

/// The digit a number-row key is, by position, plain or with ⌘ alone: the digit itself, or what
/// the key in its place types on the current layout (Slovak types + ľ š č ť ž ý á í é there, so
/// the bindings for "0"…"7" never match). `key_equivalents` maps US characters to what the
/// same keys type now (gpui's keyboard mapper).
pub fn number_row_digit(
    keystroke: &Keystroke,
    key_equivalents: impl IntoIterator<Item = (char, char)>,
) -> Option<u32> {
    let modifiers = &keystroke.modifiers;
    if modifiers.control || modifiers.alt || modifiers.shift || modifiers.function {
        return None;
    }
    let mut chars = keystroke.key.chars();
    let (Some(key), None) = (chars.next(), chars.next()) else {
        return None;
    };
    key.to_digit(10).or_else(|| {
        key_equivalents
            .into_iter()
            .find(|&(us, local)| local == key && us.is_ascii_digit())
            .and_then(|(us, _)| us.to_digit(10))
    })
}

/// Lets ⇧⌥Tab through to the key bindings, from now on (`PreviousTab`).
///
/// gpui sends a key with no character of its own to macOS's text system first (⇧Tab's, the
/// backtab, doesn't count), and dispatches it as a keystroke only when the text system answers
/// with a command (`doCommandBySelector:`). It has one for ⇧Tab (`insertBacktab:`) and for ⌥Tab,
/// but none for ⇧⌥Tab, so it takes the key for text, which only a text field would insert: no
/// binding ever saw it. A monitor gives the key Tab's character, unmodified, as ⌥Tab has it, so
/// gpui dispatches it first, as `alt-shift-tab`. What the text system gets after a key no binding
/// took (`characters`) stays as it was.
pub fn let_shift_option_tab_through() {
    let monitor = RcBlock::new(|event: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit hands the monitor an event that lives while it runs.
        let key = unsafe { event.as_ref() };
        if !is_shift_option_tab(key.keyCode(), key.modifierFlags()) {
            return event.as_ptr();
        }
        // The input log (with `WATERWAY_DEBUG`) takes the event that came, with its tag: the one
        // made here has none.
        if !input_log::take(key) {
            return std::ptr::null_mut();
        }
        let tab = NSString::from_str("\t");
        let characters = key.characters().unwrap_or_else(|| tab.clone());
        let retyped = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            key.r#type(),
            key.locationInWindow(),
            key.modifierFlags(),
            key.timestamp(),
            key.windowNumber(),
            None,
            &characters,
            &tab,
            key.isARepeat(),
            key.keyCode(),
        );
        // AppKit takes the event back unowned: the pool it runs in keeps a new one till then.
        retyped.map_or(event.as_ptr(), Retained::autorelease_ptr)
    });
    // SAFETY: the block hands back the event it was given, one it made, or none.
    let token = unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &monitor)
    };
    // It stays for as long as the app runs.
    std::mem::forget(token);
}

/// Whether the event is ⇧⌥Tab going down, which `let_shift_option_tab_through` gives another
/// event in its place.
pub fn is_shift_option_tab_down(event: &NSEvent) -> bool {
    event.r#type() == NSEventType::KeyDown
        && is_shift_option_tab(event.keyCode(), event.modifierFlags())
}

/// Tab (key code 48) with ⇧ and ⌥, and neither ⌘ nor ⌃.
fn is_shift_option_tab(key_code: u16, flags: NSEventModifierFlags) -> bool {
    const TAB: u16 = 48;
    key_code == TAB
        && flags.contains(NSEventModifierFlags::Shift | NSEventModifierFlags::Option)
        && !flags.intersects(NSEventModifierFlags::Command | NSEventModifierFlags::Control)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_drawer_opens_with_shift_and_its_key_in_its_own_section_only() {
        let bindings = drawer_bindings();
        assert_eq!(bindings.len(), Drawer::all().count());
        let keys = |tab: Tab| -> Vec<String> {
            let context = format!("drawers == {}", tab.code());
            (bindings.iter())
                .filter(|binding| {
                    let predicate = binding.predicate().map(|p| p.to_string());
                    predicate.is_some_and(|p| p.contains(&context))
                })
                .map(|binding| binding.keystrokes()[0].unparse(OperatingSystem::Mac))
                .collect()
        };
        let inbox = [
            "shift-a", "shift-s", "shift-d", "shift-e", "shift-x", "shift-t",
        ];
        assert_eq!(keys(Tab::Inbox), inbox);
        assert_eq!(keys(Tab::Writings), ["shift-s", "shift-d"]);
        assert_eq!(keys(Tab::News), ["shift-a", "shift-s", "shift-d"]);
        assert_eq!(
            keys(Tab::Contacts),
            ["shift-a", "shift-s", "shift-d", "shift-x"]
        );
    }

    #[test]
    fn only_shift_option_tab_gets_tab_s_character() {
        use NSEventModifierFlags as F;
        assert!(is_shift_option_tab(48, F::Shift | F::Option));
        assert!(is_shift_option_tab(48, F::Shift | F::Option | F::CapsLock));
        for flags in [
            F::Shift,
            F::Option,
            F::Shift | F::Option | F::Command,
            F::Shift | F::Option | F::Control,
        ] {
            assert!(!is_shift_option_tab(48, flags));
        }
        assert!(!is_shift_option_tab(0, F::Shift | F::Option));
    }

    #[test]
    fn the_number_row_goes_by_position_on_any_layout() {
        let slovak = [
            ('1', '+'),
            ('2', 'ľ'),
            ('5', 'ť'),
            ('7', 'ý'),
            ('0', 'é'),
            ('@', '2'),
        ];
        let digit = |source, pairs: &[(char, char)]| {
            number_row_digit(&Keystroke::parse(source).unwrap(), pairs.iter().copied())
        };
        assert_eq!(digit("2", &[]), Some(2));
        assert_eq!(digit("ľ", &slovak), Some(2));
        assert_eq!(digit("cmd-ť", &slovak), Some(5));
        assert_eq!(digit("ý", &slovak), Some(7));
        // 0 opens the ⋮ menu.
        assert_eq!(digit("é", &slovak), Some(0));
        // Letters, other layouts' keys, and other modifiers aren't digits.
        assert_eq!(digit("a", &slovak), None);
        assert_eq!(digit("ľ", &[]), None);
        assert_eq!(digit("ctrl-2", &[]), None);
        assert_eq!(digit("shift-ľ", &slovak), None);
    }
}
