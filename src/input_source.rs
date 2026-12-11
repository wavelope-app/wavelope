//! Switches the keyboard to the language of the message being written, when writing starts or
//! its language changes, and back to the keyboard there was when writing ends.
//!
//! The layout is set on the window's text input context
//! (`NSTextInputContext.selectedKeyboardInputSource`). With "Automatically switch to a
//! document's input source" on in System Settings, macOS keeps it to that window and gives
//! other apps back their own layouts; with it off, the change is system-wide. gpui draws a
//! window with one view, so all the fields in a window share one context: the main window's
//! shortcuts go back to the keyboard they had once writing there ends.

use std::ffi::c_void;

use core_foundation::array::{CFArray, CFArrayRef};
use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::string::{CFString, CFStringRef};
use gpui::Window;
use objc2_app_kit::{NSTextInputContext, NSView};
use objc2_foundation::NSString;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::debug_log;
use crate::spelling::Language;

/// `f` with the window's text input context, where its keyboard layout is.
fn with_input_context<R>(window: &Window, f: impl FnOnce(&NSTextInputContext) -> R) -> Option<R> {
    // The keyboard's the Mac's, not the window's: tested off screen, it stays as it is.
    if crate::off_screen() {
        return None;
    }
    // `Window` also has an inherent `window_handle`, so call the trait's explicitly.
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return None;
    };
    // SAFETY: gpui's macOS window hands out its content view, an NSView that lives as long as
    // the window, which `window` borrows.
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    Some(f(&*view.inputContext()?))
}

fn selected(context: &NSTextInputContext) -> Option<String> {
    context
        .selectedKeyboardInputSource()
        .map(|id| id.to_string())
}

/// The window's keyboard layout now (its input source id), to go back to later.
pub fn current(window: &Window) -> Option<String> {
    with_input_context(window, selected).flatten()
}

/// Selects the keyboard layout `id` (from `current`) in the window again.
pub fn restore(id: &str, window: &Window) {
    with_input_context(window, |context| {
        if selected(context).as_deref() != Some(id) {
            context.setSelectedKeyboardInputSource(Some(&NSString::from_str(id)));
            debug_log(format_args!("keyboard back to {id}"));
        }
    });
}

/// Selects an enabled keyboard layout for `language` in the window. The current layout stays if
/// it's already for that language, so one picked by hand among several isn't replaced. Without
/// an enabled layout for the language, nothing changes.
pub fn select_for(language: Language, window: &Window) {
    with_input_context(window, |context| {
        let keyboards = enabled_keyboards();
        let current = selected(context);
        match choose(primary_language(language), current.as_deref(), &keyboards) {
            Some(id) => {
                if current.as_deref() != Some(id) {
                    context.setSelectedKeyboardInputSource(Some(&NSString::from_str(id)));
                }
                debug_log(format_args!("keyboard for {}: {id}", language.code()));
            }
            None => debug_log(format_args!("no keyboard enabled for {}", language.code())),
        }
    });
}

/// An enabled keyboard layout (or input method mode) and the language it's mainly for.
struct Keyboard {
    id: String,
    language: String,
}

/// `en` for `en_US`: input sources list their languages as BCP 47 tags.
fn primary_language(language: Language) -> &'static str {
    language.code().split('_').next().unwrap_or_default()
}

/// The keyboard for `language`: the current one if it's for that language, otherwise the first
/// enabled one that is.
fn choose<'a>(
    language: &str,
    current: Option<&'a str>,
    keyboards: &'a [Keyboard],
) -> Option<&'a str> {
    let fitting = || {
        keyboards
            .iter()
            .filter(|keyboard| keyboard.language == language)
            .map(|keyboard| keyboard.id.as_str())
    };
    current
        .filter(|&id| fitting().any(|fit| fit == id))
        .or_else(|| fitting().next())
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyInputSourceCategory: CFStringRef;
    static kTISCategoryKeyboardInputSource: CFStringRef;
    static kTISPropertyInputSourceIsSelectCapable: CFStringRef;
    static kTISPropertyInputSourceID: CFStringRef;
    static kTISPropertyInputSourceLanguages: CFStringRef;
    fn TISCreateInputSourceList(
        properties: CFDictionaryRef,
        include_all_installed: u8,
    ) -> CFArrayRef;
    fn TISGetInputSourceProperty(source: CFTypeRef, key: CFStringRef) -> *const c_void;
}

/// The keyboards enabled in System Settings, with the first language each one lists (U.S. lists
/// `en` first, Slovak-QWERTY `sk`). `TISCopyInputSourceForLanguage` isn't used: on a Mac with
/// those two it returns Slovak-QWERTY for `en` too.
fn enabled_keyboards() -> Vec<Keyboard> {
    // SAFETY: Text Input Source Services calls on the main thread (gpui runs handlers there),
    // with CF objects wrapped by the get and create rules as the API documents.
    unsafe {
        let filter = CFDictionary::from_CFType_pairs(&[
            (
                CFString::wrap_under_get_rule(kTISPropertyInputSourceCategory),
                CFString::wrap_under_get_rule(kTISCategoryKeyboardInputSource).as_CFType(),
            ),
            (
                CFString::wrap_under_get_rule(kTISPropertyInputSourceIsSelectCapable),
                CFBoolean::true_value().as_CFType(),
            ),
        ]);
        let list = TISCreateInputSourceList(filter.as_concrete_TypeRef(), 0);
        if list.is_null() {
            return Vec::new();
        }
        CFArray::<CFType>::wrap_under_create_rule(list)
            .iter()
            .filter_map(|source| {
                let source = source.as_CFTypeRef();
                let id = TISGetInputSourceProperty(source, kTISPropertyInputSourceID);
                let languages = TISGetInputSourceProperty(source, kTISPropertyInputSourceLanguages);
                if id.is_null() || languages.is_null() {
                    return None;
                }
                let languages = CFArray::<CFString>::wrap_under_get_rule(languages as CFArrayRef);
                Some(Keyboard {
                    id: CFString::wrap_under_get_rule(id as CFStringRef).to_string(),
                    language: languages.get(0)?.to_string(),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keyboards() -> Vec<Keyboard> {
        [
            ("com.apple.keylayout.Slovak-QWERTY", "sk"),
            ("com.apple.keylayout.US", "en"),
            ("com.apple.keylayout.Slovak", "sk"),
        ]
        .into_iter()
        .map(|(id, language)| Keyboard {
            id: id.into(),
            language: language.into(),
        })
        .collect()
    }

    #[test]
    fn picks_the_first_keyboard_for_the_language() {
        let keyboards = keyboards();
        let us = Some("com.apple.keylayout.US");
        assert_eq!(
            choose("sk", us, &keyboards),
            Some("com.apple.keylayout.Slovak-QWERTY")
        );
        assert_eq!(
            choose("en", None, &keyboards),
            Some("com.apple.keylayout.US")
        );
    }

    #[test]
    fn keeps_the_current_keyboard_when_it_fits() {
        let keyboards = keyboards();
        let slovak = Some("com.apple.keylayout.Slovak");
        assert_eq!(choose("sk", slovak, &keyboards), slovak);
    }

    #[test]
    fn nothing_without_a_keyboard_for_the_language() {
        let keyboards = keyboards();
        assert_eq!(
            choose("de", Some("com.apple.keylayout.US"), &keyboards),
            None
        );
    }

    #[test]
    fn primary_language_drops_the_region() {
        assert_eq!(primary_language(Language::EnglishUs), "en");
        assert_eq!(primary_language(Language::Slovak), "sk");
    }
}
