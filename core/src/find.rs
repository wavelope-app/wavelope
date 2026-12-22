//! Finding words in the thread open (⌘F, `Root::find`): where they are in a message's text, case
//! and diacritics aside as Search ignores them (`kod` finds `kód`, `strasse` `Straße`), curly
//! quotes as straight ones, a run of spaces as one. Each match is a range of the text's bytes, in
//! order, none overlapping (no gpui: unit tested).

use std::ops::Range;

use crate::contacts;

/// Where `query` is in `text`. Nothing for a query of only spaces.
pub fn matches(text: &str, query: &str) -> Vec<Range<usize>> {
    let (query, _) = folded(query);
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    let (folded, from) = folded(text);
    let mut matches: Vec<Range<usize>> = Vec::new();
    for (at, found) in folded.match_indices(query) {
        let range = from[at].start..from[at + found.len() - 1].end;
        // `ß` is two `s`, one letter.
        if (matches.last()).is_none_or(|last| last.end <= range.start) {
            matches.push(range);
        }
    }
    matches
}

/// What was taken out of `whole` to leave `part` (a reply without the quote at its end, the
/// signature after it kept): the range of `whole`'s bytes between what they start with and what
/// they end with.
pub fn removed(part: &str, whole: &str) -> Range<usize> {
    let common = |a: &mut dyn Iterator<Item = (char, char)>| -> usize {
        a.take_while(|(x, y)| x == y)
            .map(|(x, _)| x.len_utf8())
            .sum()
    };
    let start = common(&mut part.chars().zip(whole.chars()));
    let room = part.len().min(whole.len()) - start;
    let end = common(&mut part.chars().rev().zip(whole.chars().rev())).min(room);
    start..whole.len() - end
}

/// `text` folded, and for each of its bytes the range of `text`'s that it came from: a letter's
/// (`É` → `e`; `ß` → `ss`, both from it). Spaces after a space are left out.
fn folded(text: &str) -> (String, Vec<Range<usize>>) {
    let mut folded = String::with_capacity(text.len());
    let mut from: Vec<Range<usize>> = Vec::with_capacity(text.len());
    let mut space = false;
    for (at, letter) in text.char_indices() {
        let source = at..at + letter.len_utf8();
        let before = folded.len();
        match letter {
            '‘' | '’' | 'ʼ' => folded.push('\''),
            '“' | '”' | '„' => folded.push('"'),
            letter if letter.is_whitespace() && letter != '\n' => {
                if space {
                    // One space stands for the run: it ends with its last.
                    if let Some(last) = from.last_mut() {
                        *last = last.start..source.end;
                    }
                    continue;
                }
                folded.push(' ');
            }
            letter => contacts::fold_char(letter, &mut folded),
        }
        space = letter.is_whitespace() && letter != '\n';
        // A mark on the letter before it (`a` and `\u{301}`) is that letter's.
        if folded.len() == before
            && let Some(last) = from.last_mut()
        {
            *last = last.start..source.end;
        }
        from.extend(std::iter::repeat_n(source, folded.len() - before));
    }
    (folded, from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found<'a>(text: &'a str, query: &str) -> Vec<&'a str> {
        (matches(text, query).into_iter())
            .map(|range| &text[range])
            .collect()
    }

    #[test]
    fn case_and_diacritics_aside_each_match_is_the_text_as_written() {
        let text = "Kód je 4718. Zadaj KOD, potom kód znova.";
        assert_eq!(found(text, "kod"), ["Kód", "KOD", "kód"]);
        assert_eq!(found(text, "KÓD"), ["Kód", "KOD", "kód"]);
        assert_eq!(
            found("Die Straße, die STRASSE", "strasse"),
            ["Straße", "STRASSE"]
        );
        assert_eq!(found("Karel Čapek, ČAPEK", "capek"), ["Čapek", "ČAPEK"]);
        // Decomposed, as macOS names files: the last letter's mark is in it too.
        assert_eq!(
            found("Nova\u{301}kova\u{301} here", "Nováková"),
            ["Nova\u{301}kova\u{301}"]
        );
    }

    #[test]
    fn quotes_curly_or_straight_and_runs_of_spaces_match() {
        assert_eq!(found("Tuesday’s visit", "tuesday's"), ["Tuesday’s"]);
        assert_eq!(
            found("the  new\u{a0}tiles", "new tiles"),
            ["new\u{a0}tiles"]
        );
        assert_eq!(found("the  tiles", "the tiles"), ["the  tiles"]);
        // Not across a line's end.
        assert!(found("the\ntiles", "the tiles").is_empty());
    }

    #[test]
    fn what_was_taken_out_is_between_what_both_start_and_end_with() {
        let whole = "Yes, all three.\n\n> Shall we do all three phases?\n\n-- \nMaria";
        let part = "Yes, all three.\n\n-- \nMaria";
        let quote = removed(part, whole);
        assert_eq!(&whole[quote], "> Shall we do all three phases?\n\n");
        assert_eq!(removed("Ahoj", "Ahoj"), 4..4);
        assert_eq!(removed("Ahoj", "Ahoj, čau"), 4..10);
        assert_eq!(removed("", "čau"), 0..4);
    }

    #[test]
    fn matches_dont_overlap_and_nothing_is_found_for_nothing() {
        assert_eq!(matches("aaaa", "aa"), [0..2, 2..4]);
        assert_eq!(found("Straße", "s"), ["S", "ß"]);
        assert_eq!(found("Straße, straße", "ss"), ["ß", "ß"]);
        assert!(matches("tiles", "").is_empty());
        assert!(matches("tiles", "   ").is_empty());
        assert!(matches("tiles", "sauna oil").is_empty());
        // A query's spaces at either end count for nothing.
        assert_eq!(found("the tiles", " tiles "), ["tiles"]);
    }
}
