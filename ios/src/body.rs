//! A plain-text message, cut into what the page shows: paragraphs and lists, the signature after
//! `--`, and the quote after "On …, … wrote:", which folds behind the round button.

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Paragraph(String),
    List(Vec<String>),
    Signature(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Body {
    pub blocks: Vec<Block>,
    /// "On …, … wrote:", and what was said, a paragraph at a time.
    pub quote: Option<(String, Vec<String>)>,
}

pub fn parse(text: &str) -> Body {
    let mut lines: Vec<&str> = text.split('\n').collect();
    let mut quote = None;
    let at = (0..lines.len()).find(|&i| {
        let l = lines[i];
        l.starts_with("On ")
            && l.ends_with(" wrote:")
            && lines.get(i + 1).is_some_and(|next| next.starts_with('>'))
    });
    if let Some(at) = at {
        let said: Vec<&str> = lines[at + 1..]
            .iter()
            .map(|l| {
                l.strip_prefix('>')
                    .map_or(*l, |l| l.strip_prefix(' ').unwrap_or(l))
            })
            .collect();
        quote = Some((lines[at].to_string(), paragraphs(&said.join("\n"))));
        lines.truncate(at);
    }
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    let mut signature = None;
    if let Some(at) = lines.iter().position(|l| *l == "--") {
        signature = Some(lines[at + 1..].join("\n").trim().to_string());
        lines.truncate(at);
    }
    let mut blocks: Vec<Block> = paragraphs(&lines.join("\n"))
        .into_iter()
        .map(|p| {
            let items: Vec<&str> = p.split('\n').collect();
            if items.iter().all(|l| l.starts_with("- ")) {
                Block::List(items.iter().map(|l| l[2..].to_string()).collect())
            } else {
                Block::Paragraph(p)
            }
        })
        .collect();
    if let Some(s) = signature {
        blocks.push(Block::Signature(format!("--\n{s}")));
    }
    Body { blocks, quote }
}

/// Paragraphs: split at blank lines, trimmed.
fn paragraphs(text: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur: Vec<&str> = vec![];
    for line in text.trim().split('\n') {
        if line.trim().is_empty() {
            if !cur.is_empty() {
                out.push(cur.join("\n"));
                cur.clear();
            }
        } else {
            cur.push(line);
        }
    }
    if !cur.is_empty() {
        out.push(cur.join("\n"));
    }
    out
}

/// The start of a message for a list's row: no signature, one line.
pub fn snippet(text: &str) -> String {
    let text = text.find("\n--\n").map_or(text, |at| &text[..at]);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Where the links are in `text`: byte ranges of what starts with http:// or https://.
pub fn links(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut out = vec![];
    let mut from = 0;
    while let Some(at) = text[from..].find("http").map(|i| i + from) {
        let rest = &text[at..];
        if rest.starts_with("https://") || rest.starts_with("http://") {
            let end = rest
                .find(char::is_whitespace)
                .map_or(text.len(), |i| at + i);
            out.push(at..end);
            from = end;
        } else {
            from = at + 4;
        }
    }
    out
}

/// The people a message went to, as its memo says them: "you" first, then the others.
pub fn recipients(to: &str, me: &str) -> (bool, Vec<String>) {
    let mut mine = false;
    let mut others = vec![];
    for part in to.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let (name, address) = match (part.find('<'), part.rfind('>')) {
            (Some(a), Some(b)) if a < b => (part[..a].trim().trim_matches('"'), &part[a + 1..b]),
            _ => ("", part),
        };
        if address.eq_ignore_ascii_case(me) {
            mine = true;
        } else {
            others.push(if name.is_empty() {
                address.to_string()
            } else {
                name.to_string()
            });
        }
    }
    (mine, others)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_the_quote_and_keeps_the_signature() {
        let b = parse(
            "Hi,\n\nSign it.\n\nThanks,\nMaria\n\n--\nMaria Chen\nAcme\n\nOn Mon, Dec 7, 2026 at 9:14 AM Me <me@example.com> wrote:\n> Hi Maria,\n>\n> Great.",
        );
        assert_eq!(
            b.blocks,
            vec![
                Block::Paragraph("Hi,".into()),
                Block::Paragraph("Sign it.".into()),
                Block::Paragraph("Thanks,\nMaria".into()),
                Block::Signature("--\nMaria Chen\nAcme".into()),
            ]
        );
        let (head, said) = b.quote.unwrap();
        assert!(head.ends_with("wrote:"));
        assert_eq!(said, vec!["Hi Maria,".to_string(), "Great.".to_string()]);
    }

    #[test]
    fn lists_snippets_links_and_people() {
        let b = parse("Roles:\n\n- One\n- Two\n\nEmma");
        assert_eq!(b.blocks[1], Block::List(vec!["One".into(), "Two".into()]));
        assert_eq!(snippet("Hi,\n\nThanks.\n--\nMe"), "Hi, Thanks.");
        let text = "View the log: https://forge.dev/x and more";
        assert_eq!(&text[links(text)[0].clone()], "https://forge.dev/x");
        let (mine, others) = recipients(
            "Me <me@example.com>, Jana <j@z.sk>, lucia@u.sk",
            "me@example.com",
        );
        assert!(mine);
        assert_eq!(others, vec!["Jana".to_string(), "lucia@u.sk".to_string()]);
    }
}
