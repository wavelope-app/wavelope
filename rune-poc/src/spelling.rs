//! Spelling, as the Mac app has it (`core/src/spelling.rs`, `src/text_field/words.rs`): English and
//! Slovak Hunspell dictionaries compiled in, words learned or ignored, and the diacritics put on
//! a Slovak word typed without them. The logic is the Mac app's, line for line; only the engine
//! differs (`rune-hunspell` for `spellbook`), and what was a gpui global is a plain value here.
//!
//! Rune's own `El::spellcheck` isn't used: on macOS it asks `NSSpellChecker`, which has no
//! per-field language and knows nothing of our words, so the marks are drawn as decorations.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use rune_hunspell::Dictionary;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Language {
    #[default]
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
    pub(crate) fn word_frequencies(self) -> &'static str {
        match self {
            Language::EnglishUs => "",
            Language::Slovak => include_str!("../../dictionaries/sk_SK_frequencies.txt"),
        }
    }

    pub(crate) fn dictionary_sources(self) -> (&'static str, &'static str) {
        match self {
            Language::EnglishUs => (
                include_str!("../../dictionaries/en_US.aff"),
                include_str!("../../dictionaries/en_US.dic"),
            ),
            Language::Slovak => (
                include_str!("../../dictionaries/sk_SK.aff"),
                include_str!("../../dictionaries/sk_SK.dic"),
            ),
        }
    }
}

/// Where a word the dictionaries don't know is kept, so it isn't marked as misspelled: learned
/// in a language (Learn Spelling), or ignored in all of them (Ignore Spelling).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WordList {
    Learned(Language),
    Ignored,
}

/// The dictionaries and the words taught, for every field.
#[derive(Clone, Default)]
pub struct Spelling {
    dictionaries: HashMap<Language, Arc<Dictionary>>,
    frequent_words: Arc<HashMap<Language, FrequentWords>>,
    words: HashMap<WordList, HashSet<String>>,
}

/// The words with diacritics that occur often, with their counts, by the word without them
/// (lowercase), the most frequent first: what automatic diacritics picks from.
type FrequentWords = HashMap<String, Vec<(String, u32)>>;

impl Spelling {
    /// Parses the dictionaries, on the thread it's called on (`Compose::load_spelling` runs it on
    /// one of Rune's workers).
    pub fn load() -> Self {
        let dictionaries = Language::ALL
            .into_iter()
            .filter_map(|language| {
                let (aff, dic) = language.dictionary_sources();
                let dictionary = Dictionary::new(aff, dic)
                    .inspect_err(|error| eprintln!("{} dictionary: {error:?}", language.code()));
                Some((language, Arc::new(dictionary.ok()?)))
            })
            .collect();
        let frequent = Language::ALL.map(|language| (language, frequent_words(language)));
        Self {
            dictionaries,
            frequent_words: Arc::new(frequent.into_iter().collect()),
            words: HashMap::new(),
        }
    }

    pub fn is_loaded(&self) -> bool {
        !self.dictionaries.is_empty()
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

    /// Learn Spelling or Ignore Spelling: the word isn't marked any more.
    pub fn add(&mut self, list: WordList, word: &str) {
        self.words.entry(list).or_default().insert(word.to_string());
    }

    /// Every misspelled word of `text`.
    pub fn misspellings(&self, language: Language, text: &str) -> Vec<Range<usize>> {
        let mut words = words_to_check(text);
        words.retain(|range| !self.is_correct(language, &text[range.clone()]));
        words
    }

    pub fn suggest(&self, language: Language, word: &str) -> Vec<String> {
        let mut suggestions = Vec::new();
        if let Some(dictionary) = self.dictionaries.get(&language) {
            dictionary.suggest(word, &mut suggestions);
        }
        suggestions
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

/// The word a space or punctuation mark typed at `end` of `text` finishes: the last one since
/// the whitespace before, with nothing but punctuation after it (`napriklad)`).
pub fn word_finished_at(text: &str, end: usize) -> Option<Range<usize>> {
    let before = text.get(..end)?;
    let start = before
        .char_indices()
        .rev()
        .find(|(_, letter)| letter.is_whitespace())
        .map_or(0, |(index, space)| index + space.len_utf8());
    let run = &before[start..];
    let word = words_to_check(run).pop()?;
    if run[word.end..].chars().any(char::is_alphanumeric) {
        return None;
    }
    Some(start + word.start..start + word.end)
}

/// What finishes the word before it when it's typed on its own: a space (a no-break space,
/// ⌥Space, too), or a mark that comes at the end of a word: `. , : ; ! ? …`, closing brackets
/// and quotes, and a dash. Not `-`, `'` and `’`, which come inside words too
/// (`slovensko-anglický`), nor `/`, as in paths and links.
pub fn ends_word(text: &str) -> bool {
    const WORD_ENDS: &str = ".,:;!?…)]}\"“”«»–—";
    let mut chars = text.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some(end), None) if end.is_whitespace() || WORD_ENDS.contains(end)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The dictionaries and frequent words, with these words learned or ignored.
    fn spelling(words: impl IntoIterator<Item = (WordList, &'static str)>) -> Spelling {
        let mut spelling = crate::test_spelling();
        for (list, word) in words {
            spelling.add(list, word);
        }
        spelling
    }

    // The Mac app's own tests, unchanged: the same words, now through `rune-hunspell`.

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
    fn a_space_finishes_the_word_before_it() {
        fn finished(text: &str) -> Option<&str> {
            word_finished_at(text, text.len()).map(|word| &text[word])
        }
        assert_eq!(finished("Bol to napriklad"), Some("napriklad"));
        assert_eq!(finished("napriklad,"), Some("napriklad"));
        assert_eq!(finished("(napriklad"), Some("napriklad"));
        assert_eq!(finished("slovensko-anglicky"), Some("anglicky"));
        assert_eq!(finished("napriklad "), None); // a second space
        assert_eq!(finished("napriklad, "), None);
        assert_eq!(finished("dalsi2"), None);
        assert_eq!(finished("www.napriklad.sk"), None);
        assert_eq!(finished("ja@napriklad.sk"), None);
        assert_eq!(finished(""), None);
        // Only up to where the space (or the comma, …) goes in.
        assert_eq!(word_finished_at("dalsi kusok", 5), Some(0..5));
        assert_eq!(word_finished_at("dalsi", 9), None);
    }

    #[test]
    fn spaces_and_punctuation_end_words() {
        for end in [
            " ", "\u{a0}", "\n", ".", ",", ":", ";", "!", "?", "…", ")", "”", "“", "»", "–",
        ] {
            assert!(ends_word(end), "{end:?}");
        }
        for not in ["-", "'", "’", "/", "(", "„", "*", "a", "1", "", "  ", ", "] {
            assert!(!ends_word(not), "{not:?}");
        }
    }

    /// Misspellings, each with the word meant, for the engines' suggestions to be held against.
    const TYPOS: [(Language, &str, &str); 14] = [
        (Language::EnglishUs, "teh", "the"),
        (Language::EnglishUs, "recieve", "receive"),
        (Language::EnglishUs, "wrod", "word"),
        (Language::EnglishUs, "anothr", "another"),
        (Language::EnglishUs, "definately", "definitely"),
        (Language::EnglishUs, "tommorow", "tomorrow"),
        (Language::EnglishUs, "seperate", "separate"),
        (Language::Slovak, "další", "ďalší"),
        (Language::Slovak, "chatee", "chate"),
        (Language::Slovak, "napríkald", "napríklad"),
        (Language::Slovak, "dakujem", "ďakujem"),
        (Language::Slovak, "stretnute", "stretnutie"),
        (Language::Slovak, "vikendd", "víkend"),
        (Language::Slovak, "prosýím", "prosím"),
    ];

    /// The word meant is one of the first two suggestions, but for one word. (`--nocapture`
    /// prints where each engine has it, and how long it took.)
    #[test]
    fn the_word_meant_is_suggested_near_the_top() {
        let ours = spelling([]);
        let theirs = Language::ALL.map(|language| {
            let (aff, dic) = language.dictionary_sources();
            (language, spellbook::Dictionary::new(aff, dic).unwrap())
        });
        for (language, typo, meant) in TYPOS {
            let place = |words: &[String]| words.iter().position(|word| word == meant);
            let started = std::time::Instant::now();
            let rune = place(&ours.suggest(language, typo));
            let rune_took = started.elapsed();
            let mut words = Vec::new();
            let started = std::time::Instant::now();
            let (_, dictionary) = (theirs.iter()).find(|(each, _)| *each == language).unwrap();
            dictionary.suggest(typo, &mut words);
            let spellbook = place(&words);
            println!(
                "{typo} → {meant}: rune {rune:?} in {rune_took:.1?}, spellbook {spellbook:?} in {:.1?}",
                started.elapsed()
            );
            // The one that isn't: 8th, and 3rd with `spellbook`. The menu shows 9.
            let shown = if typo == "stretnute" { 9 } else { 2 };
            assert!(rune.is_some_and(|at| at < shown), "{typo}: {rune:?}");
        }
    }

    /// Rune's engine against the one the Mac app uses, over every frequent Slovak word as it's
    /// spelled, and without its diacritics.
    #[test]
    fn rune_hunspell_agrees_with_spellbook() {
        for language in Language::ALL {
            let (aff, dic) = language.dictionary_sources();
            let theirs = spellbook::Dictionary::new(aff, dic).unwrap();
            let ours = spelling([]);
            let words: Vec<String> = match language {
                Language::Slovak => (language.word_frequencies().lines())
                    .filter_map(|line| line.split_once(' '))
                    // The engines differ on a word with its full stop on (`atď.`), which
                    // `words_to_check` never has.
                    .filter(|(word, _)| !word.ends_with('.'))
                    .flat_map(|(word, _)| {
                        let bare = without_diacritics(language.diacritic_groups(), word);
                        [word.to_string(), bare]
                    })
                    .collect(),
                // Every 5th entry of the dictionary, as it is and with its last letters swapped.
                Language::EnglishUs => (dic.lines().skip(1).step_by(5))
                    .filter_map(|line| line.split('/').next())
                    .flat_map(|word| {
                        let mut letters: Vec<char> = word.chars().collect();
                        let end = letters.len();
                        if end > 2 {
                            letters.swap(end - 1, end - 2);
                        }
                        [word.to_string(), letters.into_iter().collect()]
                    })
                    .collect(),
            };
            let differ: Vec<_> = (words.iter())
                .filter(|word| theirs.check(word) != ours.is_correct(language, word))
                .collect();
            println!(
                "{}: {} words, {} differ {:?}",
                language.code(),
                words.len(),
                differ.len(),
                &differ[..differ.len().min(20)]
            );
            assert!(words.len() > 10_000);
            assert!(differ.is_empty(), "{} differ: {differ:?}", language.code());
        }
    }
}
