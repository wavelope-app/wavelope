//! Spellchecking with Hunspell dictionaries compiled into the binary, checked by `spellbook`
//! (a pure-Rust Hunspell-compatible engine). The words learned or ignored from the spelling menu
//! are kept in the database, and count in every message.

// Shared with Self, where all of spelling is used; Waterway uses part of it so far.
#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use gpui::{App, BorrowAppContext, Global, Task};
use spellbook::Dictionary;
use unicode_segmentation::UnicodeSegmentation;

use crate::LogErr;
use crate::store::Store;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    EnglishUs,
    Slovak,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::EnglishUs, Language::Slovak];

    pub fn label(self) -> &'static str {
        match self {
            Language::EnglishUs => "English",
            Language::Slovak => "Slovenčina",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Language::EnglishUs => "en_US",
            Language::Slovak => "sk_SK",
        }
    }

    /// The language after this one in [`Language::ALL`], round to the first again (⌘L).
    pub fn next(self) -> Self {
        let index = Self::ALL
            .iter()
            .position(|&language| language == self)
            .unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|language| language.code() == code)
    }

    fn dictionary_sources(self) -> (&'static str, &'static str) {
        match self {
            Language::EnglishUs => (
                include_str!("../dictionaries/en_US.aff"),
                include_str!("../dictionaries/en_US.dic"),
            ),
            Language::Slovak => (
                include_str!("../dictionaries/sk_SK.aff"),
                include_str!("../dictionaries/sk_SK.dic"),
            ),
        }
    }
}

/// The language picked last, for a message with no language rule for its recipient.
pub fn default_language(cx: &App) -> Language {
    cx.global::<Store>()
        .setting("language")
        .ok()
        .flatten()
        .and_then(|code| Language::from_code(&code))
        .unwrap_or(Language::EnglishUs)
}

pub fn set_default_language(language: Language, cx: &App) {
    cx.global::<Store>()
        .set_setting("language", language.code())
        .log_err("save the language");
}

/// Where a word the dictionaries don't know is kept, so it isn't marked as misspelled: learned
/// in a language (Learn Spelling), or ignored in all of them (Ignore Spelling).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WordList {
    Learned(Language),
    Ignored,
}

impl WordList {
    pub const ALL: [WordList; 3] = [
        WordList::Learned(Language::EnglishUs),
        WordList::Learned(Language::Slovak),
        WordList::Ignored,
    ];

    pub fn code(self) -> &'static str {
        match self {
            WordList::Learned(Language::EnglishUs) => "learned-en_US",
            WordList::Learned(Language::Slovak) => "learned-sk_SK",
            WordList::Ignored => "ignored",
        }
    }
}

/// App-wide spelling state. Set as a global once the dictionaries have loaded; text fields
/// observe it and re-check when it changes (dictionaries arrive, a word is learned or ignored,
/// or taken off its list again).
pub struct Spelling {
    dictionaries: HashMap<Language, Arc<Dictionary>>,
    words: HashMap<WordList, HashSet<String>>,
    generation: usize,
}

impl Global for Spelling {}

impl Spelling {
    /// Parses the dictionaries off the main thread (sk_SK is a 3.3 MB word list).
    pub fn load_in_background(cx: &mut App) {
        let load = cx.background_executor().spawn(async {
            Language::ALL
                .into_iter()
                .filter_map(|language| {
                    let (aff, dic) = language.dictionary_sources();
                    match Dictionary::new(aff, dic) {
                        Ok(dictionary) => Some((language, Arc::new(dictionary))),
                        Err(error) => {
                            eprintln!("failed to load {} dictionary: {error}", language.code());
                            None
                        }
                    }
                })
                .collect::<HashMap<_, _>>()
        });
        cx.spawn(async move |cx| {
            let dictionaries = load.await;
            cx.update(|cx| {
                // Read now rather than before loading: the spelling page may have taken words
                // off their lists meanwhile.
                let words = WordList::ALL
                    .into_iter()
                    .map(|list| {
                        let words = cx.global::<Store>().words(list);
                        let words = words.log_err(format_args!("load the {} words", list.code()));
                        (list, words.unwrap_or_default())
                    })
                    .collect();
                cx.set_global(Spelling {
                    dictionaries,
                    words,
                    generation: 1,
                })
            });
        })
        .detach();
    }

    pub fn generation(&self) -> usize {
        self.generation
    }

    pub fn is_correct(&self, language: Language, word: &str) -> bool {
        let Some(dictionary) = self.dictionaries.get(&language) else {
            return true; // not loaded (yet): don't flag anything
        };
        let listed = |list| {
            self.words
                .get(&list)
                .is_some_and(|words| words.contains(word))
        };
        listed(WordList::Ignored) || listed(WordList::Learned(language)) || dictionary.check(word)
    }

    /// Suggestions can take ~100 ms for Slovak, so they're computed on a background thread.
    pub fn suggest(cx: &App, language: Language, word: String) -> Task<Vec<String>> {
        let dictionary = cx
            .try_global::<Spelling>()
            .and_then(|spelling| spelling.dictionaries.get(&language).cloned());
        cx.background_executor().spawn(async move {
            let mut suggestions = Vec::new();
            if let Some(dictionary) = dictionary {
                dictionary.suggest(&word, &mut suggestions);
            }
            suggestions
        })
    }

    /// Learn Spelling or Ignore Spelling: the word isn't marked any more, in any message.
    pub fn add(cx: &mut App, list: WordList, word: String) {
        let result = cx.global::<Store>().add_word(list, &word);
        result.log_err(format_args!("save the {} word", list.code()));
        Self::update(cx, |spelling| {
            spelling.words.entry(list).or_default().insert(word);
        });
    }

    /// Takes a word off its list (the spelling page), so it's marked as misspelled again.
    pub fn remove(cx: &mut App, list: WordList, word: &str) {
        let result = cx.global::<Store>().remove_word(list, word);
        result.log_err(format_args!("remove the {} word", list.code()));
        Self::update(cx, |spelling| {
            if let Some(words) = spelling.words.get_mut(&list) {
                words.remove(word);
            }
        });
    }

    /// Changes the lists, if the dictionaries have loaded (until then, the database is all
    /// there is), and has the text fields check their words again.
    fn update(cx: &mut App, change: impl FnOnce(&mut Spelling)) {
        if cx.has_global::<Spelling>() {
            cx.update_global::<Spelling, _>(|spelling, _| {
                change(spelling);
                spelling.generation += 1;
            });
        }
    }
}

/// Byte ranges of the words in `text` that should be spellchecked. Skips numbers, links and
/// e-mail addresses.
pub fn words_to_check(text: &str) -> Vec<Range<usize>> {
    let mut skipped: Vec<Range<usize>> = Vec::new();
    let mut chunk_start = None;
    for (index, ch) in text.char_indices().chain([(text.len(), ' ')]) {
        match (ch.is_whitespace(), chunk_start) {
            (false, None) => chunk_start = Some(index),
            (true, Some(start)) => {
                let chunk = &text[start..index];
                if chunk.contains('@') || chunk.contains("://") || chunk.starts_with("www.") {
                    skipped.push(start..index);
                }
                chunk_start = None;
            }
            _ => {}
        }
    }

    text.unicode_word_indices()
        .filter(|(_, word)| !word.chars().any(|c| c.is_numeric()))
        .map(|(start, word)| start..start + word.len())
        .filter(|word| {
            !skipped
                .iter()
                .any(|skip| skip.start < word.end && word.start < skip.end)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<&str> {
        words_to_check(text).into_iter().map(|r| &text[r]).collect()
    }

    #[test]
    fn skips_numbers_links_and_addresses() {
        assert_eq!(
            words("I'm at jane@example.com in room 4b today"),
            ["I'm", "at", "in", "room", "today"]
        );
        assert_eq!(words("see https://gpui.rs now"), ["see", "now"]);
        assert_eq!(
            words("—a dash is not a signature"),
            ["a", "dash", "is", "not", "a", "signature"]
        );
    }

    #[test]
    fn slovak_dictionary_flags_and_suggests() {
        let (aff, dic) = Language::Slovak.dictionary_sources();
        let dictionary = Dictionary::new(aff, dic).unwrap();
        assert!(dictionary.check("Ďakujem"));
        assert!(!dictionary.check("další"));
        let mut suggestions = Vec::new();
        dictionary.suggest("další", &mut suggestions);
        assert_eq!(suggestions.first().map(String::as_str), Some("ďalší"));
    }

    #[test]
    fn next_language_goes_round() {
        assert_eq!(Language::EnglishUs.next(), Language::Slovak);
        assert_eq!(Language::Slovak.next(), Language::EnglishUs);
    }

    #[test]
    fn learned_words_count_in_their_language_and_ignored_ones_in_all() {
        let dictionaries = Language::ALL
            .into_iter()
            .map(|language| {
                let (aff, dic) = language.dictionary_sources();
                (language, Arc::new(Dictionary::new(aff, dic).unwrap()))
            })
            .collect();
        let spelling = Spelling {
            dictionaries,
            words: HashMap::from([
                (
                    WordList::Learned(Language::Slovak),
                    HashSet::from(["Kubkom".to_string()]),
                ),
                (WordList::Ignored, HashSet::from(["Ninkou".to_string()])),
            ]),
            generation: 1,
        };
        assert!(spelling.is_correct(Language::Slovak, "Kubkom"));
        assert!(!spelling.is_correct(Language::EnglishUs, "Kubkom"));
        assert!(spelling.is_correct(Language::Slovak, "Ninkou"));
        assert!(spelling.is_correct(Language::EnglishUs, "Ninkou"));
        assert!(!spelling.is_correct(Language::EnglishUs, "Ninka"));
    }

    #[test]
    fn english_dictionary_flags_typos() {
        let (aff, dic) = Language::EnglishUs.dictionary_sources();
        let dictionary = Dictionary::new(aff, dic).unwrap();
        assert!(dictionary.check("journal"));
        assert!(!dictionary.check("jurnal"));
    }
}
