//! New words in the place of old ones that were found leniently.

use std::ops::Range;

use super::fold::{Atoms, folded};
use crate::blocks::{common_sequence, is_letter};

/// A word of a text, a run of one sign, or white space.
struct Token {
    shown: String,
    source: Range<usize>,
}

impl Token {
    /// How it is written in the text that it is one of.
    fn written_in<'a>(&self, text: &'a str) -> &'a str {
        text.get(self.source.clone()).unwrap_or_default()
    }
}

/// `new` for a stretch of a page, `page`, which somebody has named as `old`: both say the same and are written in a
/// slightly different way. What is the same in `old` and `new`, to the letter, stays as it is on the page. The rest is
/// taken from `new`.
///
/// Whoever leaves out the backslashes of `2 \* 3 \* 4` in what they look for leaves them out in what they put there
/// too. Written as it came, that could turn the signs of the page into italics. And whoever writes a sign or a space in
/// another way in `new` than in `old` wants it to be another.
///
/// The outcome says what `new` says. Where two pieces that are put together would say something else, it is `new`.
pub(crate) fn blend(page: &str, old: &str, new: &str) -> String {
    // The first two consist of the same tokens, because they say the same.
    let (have, named, want) = (tokens(page), tokens(old), tokens(new));
    let shown = |tokens: &[Token]| -> Vec<String> {
        tokens.iter().map(|token| token.shown.clone()).collect()
    };
    // What is written for each token of the new text.
    let mut written: Vec<&str> = want.iter().map(|token| token.written_in(new)).collect();
    for pair in common_sequence(&shown(&have), &shown(&want)) {
        if let (Some(on_page), Some(named), Some(written)) = (
            have.get(pair.have),
            named.get(pair.have),
            written.get_mut(pair.want),
        ) && named.written_in(old) == *written
        {
            *written = on_page.written_in(page);
        }
    }
    let blended = written.concat();
    match folded(&blended) == folded(new) {
        true => blended,
        false => new.to_owned(),
    }
}

/// Which tokens a text has depends only on what it says, and not on how it is written.
fn tokens(text: &str) -> Vec<Token> {
    let mut tokens: Vec<Token> = Vec::new();
    let mut last = None;
    for atom in Atoms::of(text) {
        let goes_on = match (last, atom.shown) {
            // What shows nothing belongs to what is before it, or to the first token.
            (_, None) | (None, Some(_)) => true,
            (Some(last), Some(c)) => is_letter(last) && is_letter(c) || last == c,
        };
        last = atom.shown.or(last);
        match tokens.last_mut().filter(|_| goes_on) {
            Some(token) => {
                token.shown.extend(atom.shown);
                token.source.end = atom.source.end;
            }
            None => tokens.push(Token {
                shown: atom.shown.into_iter().collect(),
                source: atom.source,
            }),
        }
    }
    tokens
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::super::fold::Atom;
    use super::*;

    #[test]
    fn what_stays_is_written_as_it_was() {
        for (page, old, new, blended) in [
            (r"2 \* 3 \* 4", "2 * 3 * 4", "2 * 3 * 5", r"2 \* 3 \* 5"),
            // On both sides of what is new, and between two of them.
            (
                r"a\*b\*c x d\*e",
                "a*b*c x d*e",
                "a*b*C x d*E",
                r"a\*b\*C x d\*E",
            ),
            (
                "“Yes”, she said",
                "\"Yes\", she said",
                "\"No\", she said",
                "“No”, she said",
            ),
            ("&lt;b> here", "<b> here", "<b> there", "&lt;b> there"),
            ("a\u{a0}b", "a b", "a b c", "a\u{a0}b c"),
            // A sign of the page that is no text stays one.
            (
                "_so_ and so",
                r"\_so\_ and so",
                r"\_so\_ and on",
                "_so_ and on",
            ),
            ("one", "one", "", ""),
        ] {
            assert_eq!(blend(page, old, new), blended, "{page} > {new}");
        }
    }

    #[test]
    fn what_is_written_in_another_way_than_it_was_named_is_to_be_another() {
        for (page, old, new) in [
            // One star is another thing than two of them.
            (r"\*really\*", "*really*", "**really**"),
            ("_so_", r"\_so\_", "_so_"),
            (r"\_so\_", "_so_", r"\_so\_"),
            // A line that is moved in.
            ("if x:\n  y", "if x:\n    y", "if x:\n      y"),
            ("a\\\nb", "a\nb", "a b"),
        ] {
            assert_eq!(blend(page, old, new), new, "{page} > {new}");
        }
    }

    /// The text with all its stars escaped.
    fn escaped(text: &str) -> String {
        let written = |atom: Atom| match atom.shown {
            Some('*') => "\\*".to_owned(),
            _ => text[atom.source].to_owned(),
        };
        Atoms::of(text).map(written).collect()
    }

    proptest! {
        #[test]
        fn it_says_what_the_new_text_says_and_what_is_not_changed_stays(
            old in r#"[ab \*\\_<&;.“"\n-]{0,30}"#,
            new in r#"[ab \*_<.“"\n-]{0,30}"#,
        ) {
            let page = escaped(&old);
            prop_assume!(folded(&page) == folded(&old));
            prop_assert_eq!(folded(&blend(&page, &old, &new)), folded(&new));
            prop_assert_eq!(blend(&page, &old, &old), page);
        }
    }
}
