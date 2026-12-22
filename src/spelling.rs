//! Spellchecking with Hunspell dictionaries compiled into the binary, checked by `spellbook`
//! (a pure-Rust Hunspell-compatible engine). The words learned or ignored from the spelling menu
//! are kept in the database, and count in every message. Slovak words typed without their
//! diacritics get them (`Spelling::diacritics_fix`), as in Self.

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

    /// Its two letters, where there's room for no more: compose's band.
    pub fn short(self) -> &'static str {
        match self {
            Language::EnglishUs => "EN",
            Language::Slovak => "SK",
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

    /// The letters that are one letter but for their diacritics, lowercase, for automatic
    /// diacritics (`Spelling::diacritics_fix`). Empty for a language that has none to add.
    fn diacritic_groups(self) -> &'static [&'static str] {
        match self {
            Language::EnglishUs => &[],
            Language::Slovak => &[
                "aáä", "cč", "dď", "eé", "ií", "lĺľ", "nň", "oóô", "rŕ", "sš", "tť", "uú", "yý",
                "zž",
            ],
        }
    }

    /// How often the words with diacritics occur (`script/fetch-word-frequencies`): one word
    /// and its count per line, the most frequent first.
    fn word_frequencies(self) -> &'static str {
        match self {
            Language::EnglishUs => "",
            Language::Slovak => include_str!("../dictionaries/sk_SK_frequencies.txt"),
        }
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

/// Automatic diacritics (Settings): a word typed without its diacritics gets them when a space,
/// a punctuation mark or Return finishes it, in a language that has them (Slovak). On unless
/// turned off.
struct AddsDiacritics(bool);

impl Global for AddsDiacritics {}

const ADDS_DIACRITICS_SETTING: &str = "add_diacritics";

/// Reads the setting, once at launch.
pub fn init(cx: &mut App) {
    let setting = cx.global::<Store>().setting(ADDS_DIACRITICS_SETTING);
    let setting = setting
        .log_err("read whether diacritics are added")
        .flatten();
    cx.set_global(AddsDiacritics(setting.as_deref() != Some("off")));
}

pub fn adds_diacritics(cx: &App) -> bool {
    cx.try_global::<AddsDiacritics>()
        .is_none_or(|setting| setting.0)
}

pub fn set_adds_diacritics(on: bool, cx: &mut App) {
    cx.global::<Store>()
        .set_setting(ADDS_DIACRITICS_SETTING, if on { "on" } else { "off" })
        .log_err("save whether diacritics are added");
    cx.set_global(AddsDiacritics(on));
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
    frequent_words: HashMap<Language, FrequentWords>,
    words: HashMap<WordList, HashSet<String>>,
    generation: usize,
}

/// The words with diacritics that occur often, with their counts, by the word without them
/// (lowercase), the most frequent first: what automatic diacritics picks from.
type FrequentWords = HashMap<String, Vec<(String, u32)>>;

impl Global for Spelling {}

impl Spelling {
    /// Parses the dictionaries off the main thread (sk_SK is a 3.3 MB word list).
    pub fn load_in_background(cx: &mut App) {
        let load = cx.background_executor().spawn(async {
            let dictionaries = Language::ALL
                .into_iter()
                .filter_map(|language| {
                    let (aff, dic) = language.dictionary_sources();
                    match Dictionary::new(aff, dic) {
                        Ok(dictionary) => Some((language, Arc::new(dictionary))),
                        Err(error) => {
                            log::error!("failed to load {} dictionary: {error}", language.code());
                            None
                        }
                    }
                })
                .collect::<HashMap<_, _>>();
            let frequent_words = Language::ALL
                .into_iter()
                .map(|language| (language, frequent_words(language)))
                .collect::<HashMap<_, _>>();
            (dictionaries, frequent_words)
        });
        cx.spawn(async move |cx| {
            let (dictionaries, frequent_words) = load.await;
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
                    frequent_words,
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

    /// The word `word` is but for its diacritics, if `word` is misspelled: `napriklad` →
    /// `napríklad`. When it could be several words, the one that's at least ten times as
    /// frequent as any other (`uz` → `už`, not the rare `úž`); none if no word is (`nas` could
    /// be `nás` or `náš`). A word that isn't among the frequent ones is fixed only if there's
    /// just one way to put marks on it that makes a word, and if there aren't too many ways to
    /// try.
    pub fn diacritics_fix(&self, language: Language, word: &str) -> Option<String> {
        let groups = language.diacritic_groups();
        if groups.is_empty() || self.is_correct(language, word) {
            return None;
        }
        let frequent: Vec<(String, u32)> = self
            .frequent_words
            .get(&language)
            .and_then(|words| words.get(&without_diacritics(groups, word)))
            .into_iter()
            .flatten()
            .map(|(frequent, count)| {
                let letters = frequent.chars().zip(word.chars());
                let in_case: String = letters
                    .map(|(letter, like)| in_case_of(letter, like))
                    .collect();
                (in_case, *count)
            })
            .filter(|(candidate, _)| candidate != word && self.is_correct(language, candidate))
            .collect();
        match frequent.as_slice() {
            [] => self.only_spelling_with_diacritics(language, word),
            [(only, _)] => Some(only.clone()),
            [(first, count), (_, next), ..] => {
                (*count >= CLEARLY_MORE_FREQUENT * *next).then(|| first.clone())
            }
        }
    }

    /// The one correct word that `word` is but for its diacritics, trying each way to put marks
    /// on it (or take them off) that Slovak spelling allows; none if there are several, or more
    /// than `MAX_DIACRITICS_CANDIDATES` ways.
    fn only_spelling_with_diacritics(&self, language: Language, word: &str) -> Option<String> {
        let groups = language.diacritic_groups();
        let lower: Vec<char> = word.chars().map(lowercase).collect();
        // What each letter could be: itself, then the rest of its group that could stand there.
        let choices: Vec<Vec<char>> = word
            .chars()
            .enumerate()
            .map(|(index, letter)| {
                let mut choices = vec![letter];
                if let Some(group) = groups.iter().find(|group| group.contains(lower[index])) {
                    choices.extend(
                        group
                            .chars()
                            .filter(|&other| {
                                other != lower[index] && slovak_letter_fits(other, &lower, index)
                            })
                            .map(|other| in_case_of(other, letter)),
                    );
                }
                choices
            })
            .collect();
        let combinations = choices.iter().try_fold(1usize, |product, choices| {
            product.checked_mul(choices.len())
        });
        if combinations.is_none_or(|count| count > MAX_DIACRITICS_CANDIDATES) {
            return None;
        }

        // Every combination but the word itself, counting like an odometer.
        let mut picks = vec![0; choices.len()];
        let mut found = None;
        while let Some(position) = picks
            .iter()
            .zip(&choices)
            .position(|(&pick, choices)| pick + 1 < choices.len())
        {
            picks[position] += 1;
            picks[..position].fill(0);
            let candidate: String = picks
                .iter()
                .zip(&choices)
                .map(|(&pick, choices)| choices[pick])
                .collect();
            if self.is_correct(language, &candidate) {
                if found.is_some() {
                    return None;
                }
                found = Some(candidate);
            }
        }
        found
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
    #[expect(dead_code, reason = "for a spelling page, as Self has")]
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

/// How many times as frequent the word automatic diacritics picks has to be as the next one
/// it could be: `nás` is about 4 times as frequent as `náš`, so `nas` is left alone.
const CLEARLY_MORE_FREQUENT: u32 = 10;

/// The most spellings `Spelling::diacritics_fix` tries for a word that isn't among the
/// frequent ones (at about 10 µs each).
const MAX_DIACRITICS_CANDIDATES: usize = 2048;

fn frequent_words(language: Language) -> FrequentWords {
    let mut words = FrequentWords::new();
    let groups = language.diacritic_groups();
    for line in language.word_frequencies().lines() {
        if line.starts_with('#') {
            continue;
        }
        let Some((word, count)) = line.split_once(' ') else {
            continue;
        };
        let (word, Ok(count)) = (word.to_lowercase(), count.trim().parse()) else {
            continue;
        };
        let same_letters = words.entry(without_diacritics(groups, &word)).or_default();
        // The list is lowercase, but a word in it twice counts once, with both counts.
        match same_letters.iter_mut().find(|(each, _)| *each == word) {
            Some((_, total)) => *total += count,
            None => same_letters.push((word, count)),
        }
    }
    for same_letters in words.values_mut() {
        same_letters.sort_by(|(_, a), (_, b)| b.cmp(a));
    }
    words
}

/// `word` in lowercase, each letter of `groups` as the first of its group (without marks).
fn without_diacritics(groups: &[&str], word: &str) -> String {
    word.chars()
        .map(|letter| {
            let lower = lowercase(letter);
            groups
                .iter()
                .find(|group| group.contains(lower))
                .and_then(|group| group.chars().next())
                .unwrap_or(lower)
        })
        .collect()
}

fn lowercase(letter: char) -> char {
    let mut lower = letter.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(lower), None) => lower,
        _ => letter,
    }
}

/// `letter` in the case of `like`.
fn in_case_of(letter: char, like: char) -> char {
    if !like.is_uppercase() {
        return letter;
    }
    let mut upper = letter.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(upper), None) => upper,
        _ => letter,
    }
}

/// Whether Slovak spelling lets `letter` stand at `index` of the word `lower` (lowercase), so
/// `diacritics_fix` doesn't try spellings no word has: ď, ť, ň and ľ aren't written before e
/// and i (they're soft there anyway), ä comes only after b, p, m and v, and ĺ and ŕ only
/// between consonants.
fn slovak_letter_fits(letter: char, lower: &[char], index: usize) -> bool {
    const VOWELS: &str = "aáäeéiíoóôuúyý";
    let before = index.checked_sub(1).map(|index| lower[index]);
    let after = lower.get(index + 1).copied();
    let is_consonant = |letter: Option<char>| {
        letter.is_some_and(|letter| letter.is_alphabetic() && !VOWELS.contains(letter))
    };
    match letter {
        'ď' | 'ť' | 'ň' | 'ľ' => !after.is_some_and(|after| "eéií".contains(after)),
        'ä' => before.is_some_and(|before| "bpmv".contains(before)),
        'ĺ' | 'ŕ' => is_consonant(before) && is_consonant(after),
        _ => true,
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

    // Both in the text's order: each word is held against the next one skipped.
    let mut skipped = skipped.into_iter().peekable();
    text.unicode_word_indices()
        .map(|(start, word)| (start..start + word.len(), word))
        .filter(|(range, word)| {
            while skipped.next_if(|skip| skip.end <= range.start).is_some() {}
            let skip = skipped.peek().is_some_and(|skip| skip.start < range.end);
            !skip && !word.chars().any(char::is_numeric)
        })
        .map(|(range, _)| range)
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
            words("a@b.sk to www.c.sk and https://d.sk/e?f=g, then me@h.sk"),
            ["to", "and", "then"]
        );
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

    /// The dictionaries and frequent words, with these words learned or ignored.
    fn spelling(words: impl IntoIterator<Item = (WordList, &'static str)>) -> Spelling {
        let mut lists: HashMap<WordList, HashSet<String>> = HashMap::new();
        for (list, word) in words {
            lists.entry(list).or_default().insert(word.to_string());
        }
        Spelling {
            dictionaries: Language::ALL
                .into_iter()
                .map(|language| {
                    let (aff, dic) = language.dictionary_sources();
                    (language, Arc::new(Dictionary::new(aff, dic).unwrap()))
                })
                .collect(),
            frequent_words: Language::ALL
                .into_iter()
                .map(|language| (language, frequent_words(language)))
                .collect(),
            words: lists,
            generation: 1,
        }
    }

    #[test]
    fn diacritics_go_on_a_word_that_is_clearly_one_word_without_them() {
        let spelling = spelling([]);
        let fix = |word| spelling.diacritics_fix(Language::Slovak, word);
        // A frequent word, in the case it was typed in.
        assert_eq!(fix("napriklad").as_deref(), Some("napríklad"));
        assert_eq!(fix("Napriklad").as_deref(), Some("Napríklad"));
        assert_eq!(fix("NAPRIKLAD").as_deref(), Some("NAPRÍKLAD"));
        // The frequent one, not the rare words the dictionary also has.
        assert_eq!(fix("uz").as_deref(), Some("už")); // úž
        assert_eq!(fix("ludia").as_deref(), Some("ľudia")); // lúdia
        assert_eq!(fix("pisem").as_deref(), Some("píšem")); // písem
        // Marks already typed stay where the word has them.
        assert_eq!(fix("další").as_deref(), Some("ďalší"));
        // A word that isn't frequent, when it's the only one.
        assert_eq!(fix("tazkopadnejsi").as_deref(), Some("ťažkopádnejší"));
        assert_eq!(fix("vrba").as_deref(), Some("vŕba"));
        // What the e2e test types in a new message's body, through the Slovak keyboard.
        assert_eq!(fix("sanky").as_deref(), Some("sánky"));
        assert_eq!(fix("Dakujem").as_deref(), Some("Ďakujem"));
        assert_eq!(fix("vecer").as_deref(), Some("večer"));
    }

    #[test]
    fn diacritics_stay_off_when_its_not_clear() {
        let spelling = spelling([]);
        let fix = |word| spelling.diacritics_fix(Language::Slovak, word);
        assert_eq!(fix("nas"), None); // nás or náš, both frequent
        assert_eq!(fix("pat"), None); // a word as it is
        assert_eq!(fix("napríkald"), None); // a typo, not missing marks
        assert_eq!(fix("kosice"), None); // only Košice, with a capital
        assert_eq!(fix("Kosice").as_deref(), Some("Košice"));
        assert_eq!(fix("chatee"), None); // the e2e's misspelling, to find with ⌘S
        assert_eq!(spelling.diacritics_fix(Language::EnglishUs, "naive"), None);
    }

    #[test]
    fn diacritics_follow_learned_and_ignored_words() {
        let spelling = spelling([
            (WordList::Ignored, "napriklad"),
            (WordList::Learned(Language::Slovak), "Ťapko"),
        ]);
        let fix = |word| spelling.diacritics_fix(Language::Slovak, word);
        assert_eq!(fix("napriklad"), None);
        assert_eq!(fix("Tapko").as_deref(), Some("Ťapko"));
    }

    #[test]
    fn learned_words_count_in_their_language_and_ignored_ones_in_all() {
        let spelling = spelling([
            (WordList::Learned(Language::Slovak), "Kubkom"),
            (WordList::Ignored, "Ninkou"),
        ]);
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
