//! Spelling (`wavelope_core::spelling`) in the app: the dictionaries loaded in the background, and
//! the app told as they arrive or a word is learned, which has the text fields check again.

use gpui::{App, BorrowAppContext, Global, Task};
use wavelope_core::spelling as core;
pub use wavelope_core::spelling::{Language, WordList, words_to_check};

use crate::LogErr as _;
use crate::store::StoreContext as _;

/// The language picked last, for a message with no language rule for its recipient.
pub fn default_language(cx: &App) -> Language {
    core::default_language(cx.store())
}

pub fn set_default_language(language: Language, cx: &App) {
    core::set_default_language(language, cx.store());
}

/// Whether diacritics are added as I type (`core::adds_diacritics`), read once.
struct AddsDiacritics(bool);

impl Global for AddsDiacritics {}

/// Reads the setting, once at launch.
pub fn init(cx: &mut App) {
    cx.set_global(AddsDiacritics(core::adds_diacritics(cx.store())));
}

pub fn adds_diacritics(cx: &App) -> bool {
    cx.try_global::<AddsDiacritics>()
        .is_none_or(|setting| setting.0)
}

pub fn set_adds_diacritics(on: bool, cx: &mut App) {
    core::set_adds_diacritics(on, cx.store());
    cx.set_global(AddsDiacritics(on));
}

/// App-wide spelling state (`core::Spelling`). Set as a global once the dictionaries have loaded;
/// text fields observe it and re-check when it changes (dictionaries arrive, a word is learned or
/// ignored).
pub struct Spelling(core::Spelling);

impl Global for Spelling {}

impl std::ops::Deref for Spelling {
    type Target = core::Spelling;

    fn deref(&self) -> &core::Spelling {
        &self.0
    }
}

impl Spelling {
    /// Loads the dictionaries off the main thread, then reads the words learned and ignored.
    pub fn load_in_background(cx: &mut App) {
        let load = (cx.background_executor()).spawn(async { core::Spelling::load() });
        cx.spawn(async move |cx| {
            let mut spelling = load.await;
            cx.update(|cx| {
                spelling.read_words(cx.store());
                cx.set_global(Spelling(spelling));
            });
        })
        .detach();
    }

    /// Suggestions can take ~100 ms for Slovak, so they're computed on a background thread.
    pub fn suggest(cx: &App, language: Language, word: String) -> Task<Vec<String>> {
        let suggester = cx
            .try_global::<Spelling>()
            .and_then(|spelling| spelling.suggester(language));
        cx.background_executor().spawn(async move {
            suggester.map_or_else(Vec::new, |suggester| suggester.suggest(&word))
        })
    }

    /// Learn Spelling or Ignore Spelling: the word isn't marked any more, in any message. Until
    /// the dictionaries have loaded, the database is all there is.
    pub fn add(cx: &mut App, list: WordList, word: String) {
        let result = cx.store().add_word(list, &word);
        result.log_err(format_args!("save the {} word", list.code()));
        if cx.has_global::<Spelling>() {
            cx.update_global::<Spelling, _>(|spelling, _| spelling.0.add(list, word));
        }
    }
}
