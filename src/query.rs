//! What's typed in a search, mail's or contacts', read as words, phrases, `OR` and groups
//! (`parse`): `invoice receipt` both, `invoice OR receipt` either, `apple (invoice OR receipt)`
//! apple and either, `"payment received"` those words one after the other. `OR` only in capitals:
//! `or` is a word. Quotes are straight or curly, Slovak's `„…“` too. It's read as it's typed: an
//! `OR` with nothing after it yet, a group or a phrase not closed yet, a `)` with no `(` are taken
//! as far as they go. The store makes an FTS5 query of it (`store::search_expression`), and the
//! contacts' search matches it (`contacts::matches`). No gpui: unit tested.

/// A search, as typed: what it finds.
#[derive(Clone, Debug, PartialEq)]
pub enum Query {
    /// A word, as typed (the store finds words starting with its letters and digits, contacts
    /// whose name, company or address has it).
    Word(String),
    /// Words one after the other, as typed between quotes; `open` if the closing quote isn't
    /// typed yet (the last word may still be its start).
    Phrase { text: String, open: bool },
    /// All of them (words side by side).
    All(Vec<Query>),
    /// Any of them (`OR`).
    Any(Vec<Query>),
}

/// The characters that open or close a phrase.
const QUOTES: &[char] = &['"', '“', '”', '„'];

#[derive(Debug, PartialEq)]
enum Token {
    Word(String),
    Phrase(String, bool),
    Or,
    Open,
    Close,
}

/// Reads `typed` as a search; `None` if there's nothing in it to look for (nothing typed, or
/// only `OR`s and empty brackets or quotes), or the groups are too deeply nested.
pub fn parse(typed: &str) -> Option<Query> {
    alternatives(&mut tokens(typed)?.into_iter(), false)
}

fn tokens(typed: &str) -> Option<Vec<Token>> {
    // Bound recursive parsing, matching, FTS conversion and drop for pasted searches.
    const MAX_DEPTH: usize = 64;
    let mut depth = 0usize;
    let mut tokens = Vec::new();
    let mut word = String::new();
    let end_word = |word: &mut String, tokens: &mut Vec<Token>| {
        if !word.is_empty() {
            let token = match word.as_str() {
                "OR" => Token::Or,
                _ => Token::Word(word.clone()),
            };
            tokens.push(token);
            word.clear();
        }
    };
    let mut chars = typed.chars();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => end_word(&mut word, &mut tokens),
            '(' | ')' => {
                end_word(&mut word, &mut tokens);
                if c == '(' {
                    depth += 1;
                    if depth > MAX_DEPTH {
                        return None;
                    }
                    tokens.push(Token::Open);
                } else {
                    depth = depth.saturating_sub(1);
                    tokens.push(Token::Close);
                }
            }
            c if QUOTES.contains(&c) => {
                end_word(&mut word, &mut tokens);
                let mut text = String::new();
                let mut open = true;
                for c in chars.by_ref() {
                    if QUOTES.contains(&c) {
                        open = false;
                        break;
                    }
                    text.push(c);
                }
                let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                if !text.is_empty() {
                    tokens.push(Token::Phrase(text, open));
                }
            }
            c => word.push(c),
        }
    }
    end_word(&mut word, &mut tokens);
    Some(tokens)
}

/// `a b OR c d`: the alternatives, each all of its parts, up to the end, or the `)` closing the
/// group (`nested`). An `OR` with nothing on one side is left out.
fn alternatives(tokens: &mut std::vec::IntoIter<Token>, nested: bool) -> Option<Query> {
    let mut any = Vec::new();
    let mut all = Vec::new();
    while let Some(token) = tokens.next() {
        match token {
            Token::Close if nested => break,
            // A `)` with no `(` before it.
            Token::Close => {}
            Token::Or => any.extend(combined(std::mem::take(&mut all), Query::All)),
            Token::Open => all.extend(alternatives(tokens, true)),
            Token::Word(word) => all.push(Query::Word(word)),
            Token::Phrase(text, open) => all.push(Query::Phrase { text, open }),
        }
    }
    any.extend(combined(all, Query::All));
    combined(any, Query::Any)
}

/// One of them alone, or all (or any) of several; none of none.
fn combined(mut queries: Vec<Query>, many: fn(Vec<Query>) -> Query) -> Option<Query> {
    match queries.len() {
        0 => None,
        1 => queries.pop(),
        _ => Some(many(queries)),
    }
}

impl Query {
    /// Whether it finds a text, by what `has` says of each word or phrase in it.
    pub fn matches(&self, has: &impl Fn(&str) -> bool) -> bool {
        match self {
            Query::Word(word) => has(word),
            Query::Phrase { text, .. } => has(text),
            Query::All(queries) => queries.iter().all(|query| query.matches(has)),
            Query::Any(queries) => queries.iter().any(|query| query.matches(has)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_nested_groups_count_toward_the_depth_limit() {
        assert!(parse(&format!("{}x", "(".repeat(100_000))).is_none());
        assert_eq!(parse(&format!("{}x", "()".repeat(1000))), Some(word("x")));
        assert!(parse(&format!("\"{}\"", "(".repeat(1000))).is_some());
    }

    fn word(word: &str) -> Query {
        Query::Word(word.into())
    }

    fn phrase(text: &str, open: bool) -> Query {
        Query::Phrase {
            text: text.into(),
            open,
        }
    }

    #[test]
    fn words_side_by_side_are_all_wanted() {
        assert_eq!(
            parse("invoice receipt"),
            Some(Query::All(vec![word("invoice"), word("receipt")]))
        );
        assert_eq!(parse("  invoice  "), Some(word("invoice")));
        assert_eq!(parse(""), None);
        assert_eq!(parse("   "), None);
    }

    #[test]
    fn or_in_capitals_wants_either() {
        assert_eq!(
            parse("invoice OR receipt"),
            Some(Query::Any(vec![word("invoice"), word("receipt")]))
        );
        assert_eq!(
            parse("invoice OR receipt OR payment"),
            Some(Query::Any(vec![
                word("invoice"),
                word("receipt"),
                word("payment")
            ]))
        );
        // Side by side binds closer than OR.
        assert_eq!(
            parse("apple pie OR cake"),
            Some(Query::Any(vec![
                Query::All(vec![word("apple"), word("pie")]),
                word("cake")
            ]))
        );
    }

    #[test]
    fn or_in_lowercase_is_a_word() {
        assert_eq!(
            parse("invoice or receipt"),
            Some(Query::All(vec![
                word("invoice"),
                word("or"),
                word("receipt")
            ]))
        );
        assert_eq!(
            parse("Or ORDER"),
            Some(Query::All(vec![word("Or"), word("ORDER")]))
        );
    }

    #[test]
    fn brackets_group() {
        assert_eq!(
            parse("apple (invoice OR receipt)"),
            Some(Query::All(vec![
                word("apple"),
                Query::Any(vec![word("invoice"), word("receipt")])
            ]))
        );
        // No space needed around them.
        assert_eq!(
            parse("apple(invoice OR receipt)"),
            parse("apple (invoice OR receipt)")
        );
        assert_eq!(
            parse("(a OR b) (c OR d)"),
            Some(Query::All(vec![
                Query::Any(vec![word("a"), word("b")]),
                Query::Any(vec![word("c"), word("d")])
            ]))
        );
    }

    #[test]
    fn quotes_make_a_phrase() {
        assert_eq!(
            parse("\"payment received\" OR invoice"),
            Some(Query::Any(vec![
                phrase("payment received", false),
                word("invoice")
            ]))
        );
        // Curly, and Slovak's; inside, OR and brackets are words, spaces one.
        assert_eq!(
            parse("„platba  prijatá“ “a OR (b)”"),
            Some(Query::All(vec![
                phrase("platba prijatá", false),
                phrase("a OR (b)", false)
            ]))
        );
    }

    #[test]
    fn what_is_still_being_typed_is_taken_as_far_as_it_goes() {
        // An OR with nothing after it, or before it.
        assert_eq!(parse("invoice OR"), Some(word("invoice")));
        assert_eq!(parse("OR invoice"), Some(word("invoice")));
        assert_eq!(parse("invoice OR OR receipt"), parse("invoice OR receipt"));
        assert_eq!(parse("OR"), None);
        // A group not closed yet, a ) with no (, empty ones.
        assert_eq!(
            parse("apple (invoice OR rec"),
            Some(Query::All(vec![
                word("apple"),
                Query::Any(vec![word("invoice"), word("rec")])
            ]))
        );
        assert_eq!(
            parse("apple) pie"),
            Some(Query::All(vec![word("apple"), word("pie")]))
        );
        assert_eq!(parse("() OR \"\""), None);
        // A phrase not closed yet.
        assert_eq!(parse("\"payment rec"), Some(phrase("payment rec", true)));
    }

    #[test]
    fn a_query_matches_by_its_words() {
        let query = parse("apple (invoice OR \"paid in full\")").unwrap();
        let text = |text: &'static str| move |part: &str| text.contains(part);
        assert!(query.matches(&text("apple invoice")));
        assert!(query.matches(&text("apple, paid in full")));
        assert!(!query.matches(&text("apple, paid in part")));
        assert!(!query.matches(&text("invoice")));
    }
}
