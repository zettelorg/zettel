//! Tags in markup that is not parsed yet, and where a piece of PHP between them ends.
//!
//! The rule for PHP without a `?>` is that it takes nothing that could be anything else: it ends before the next tag, whose
//! words, links and pictures somebody has written as such. With a `?>` it is what stands before that, with all that it
//! prints, unless an element around it ends first.

use super::instructions::Place;
use super::kind::Kind;

/// Longest name of an element that anything is known of.
const LONGEST_NAME: usize = 16;

/// Elements that have no end tag.
const VOID: [&str; 11] = [
    "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "wbr",
];

/// Where something that begins like a tag comes to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum End {
    /// So many bytes from its beginning.
    At(usize),
    /// It has none of its own: another tag begins in it, or the note is over. A parser takes all of that for attributes and
    /// shows nothing of it, but whoever wrote it meant words. That was known after so many bytes.
    Never(usize),
}

/// Each `<` that was found in the value of a tag, and the quote of that value. What begins there can be a tag as well, if the one
/// before was none, and is looked at next. Where the two are in a value with the same quote at the same `<`, they come to the same
/// end: so the second look ends there. Without that, each of very many tags would look at everything behind it.
#[derive(Debug, Default)]
pub(super) struct Values {
    /// Two bits for each byte of the markup, up to the last one that was found.
    seen: Vec<u64>,
}

impl Values {
    /// Notes one, and says whether it was there already.
    fn has(&mut self, at: usize, quote: u8) -> bool {
        let bit = at.saturating_mul(2) + usize::from(quote == b'"');
        let (word, bit) = (bit / 64, 1 << (bit % 64));
        if self.seen.len() <= word {
            self.seen.resize(word + 1, 0);
        }
        self.seen.get_mut(word).is_some_and(|seen| {
            let has = *seen & bit != 0;
            *seen |= bit;
            has
        })
    }

    /// Where the tag ends that begins at this place of the markup, which goes on with `markup`. Nobody asks again about what is in a
    /// tag that has an end, so whatever was seen before belongs to one that has none.
    pub(super) fn end_of_tag(&mut self, place: usize, markup: &str) -> End {
        find_end(markup, |at, quote| self.has(place + at, quote))
    }
}

/// Where the tag at the start of `markup` ends.
pub(super) fn end_of_tag(markup: &str) -> End {
    find_end(markup, |_, _| false)
}

/// Only after a `=` does a quote start a value. `is_known` is asked about each `<` in a value, and says whether a tag without an end
/// was there before, in a value with the same quote.
fn find_end(markup: &str, mut is_known: impl FnMut(usize, u8) -> bool) -> End {
    let mut quote = None;
    let mut has_tag = false;
    let mut previous = b' ';
    for (at, byte) in markup.bytes().enumerate().skip(1) {
        match (quote, byte) {
            (None, b'>') => return End::At(at + 1),
            // A template can have PHP for a value without quotes.
            (None, b'<') if !(previous == b'=' && is_question(markup, at + 1)) => {
                return End::Never(at);
            }
            (None, b'"' | b'\'') if previous == b'=' => {
                quote = Some(byte);
                has_tag = false;
            }
            // The value goes on until another one begins, so its own quote was never closed.
            (Some(open), _) if open == byte && has_tag && previous == b'=' => {
                return End::Never(at);
            }
            (Some(open), _) if open == byte => quote = None,
            (Some(open), b'<') if is_known(at, open) => return End::Never(at),
            (Some(_), b'<') => has_tag = true,
            _ => {}
        }
        if !byte.is_ascii_whitespace() {
            previous = byte;
        }
    }
    End::Never(markup.len())
}

fn is_question(markup: &str, at: usize) -> bool {
    markup.as_bytes().get(at) == Some(&b'?')
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tag {
    Start,
    End,
    Void,
}

impl Tag {
    /// The tag that `markup` begins with. `$a<b && $c>d` has none: only a name that HTML knows counts, with nothing behind it
    /// that no tag has.
    fn of(markup: &str) -> Option<Self> {
        let (is_end, rest) = match markup.strip_prefix("</") {
            Some(rest) => (true, rest),
            None => (false, markup.strip_prefix('<')?),
        };
        let length = rest.bytes().take(LONGEST_NAME + 1);
        let length = length.take_while(u8::is_ascii_alphanumeric).count();
        let name = rest.get(..length)?.to_ascii_lowercase();
        let after = rest.get(length..)?;
        if !Kind::is_known(&name) {
            return None;
        }
        if is_end {
            return after
                .trim_ascii_start()
                .starts_with('>')
                .then_some(Self::End);
        }
        let attributes = after.trim_ascii_start();
        let is_tag = attributes.starts_with('>')
            || attributes.starts_with("/>")
            || (attributes.len() < after.len() && starts_attribute(attributes));
        is_tag.then_some(match VOID.contains(&&*name) {
            true => Self::Void,
            false => Self::Start,
        })
    }
}

fn starts_attribute(text: &str) -> bool {
    let is_part = |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b':' | b'_');
    let length = text.bytes().take(64).take_while(is_part).count();
    let after = text.get(length..).unwrap_or_default();
    length > 0 && after.trim_ascii_start().starts_with('=')
}

/// How long the PHP at the start of `markup` is, and how much of that was looked at.
pub(super) fn php(markup: &str, place: Place) -> (usize, usize) {
    let (code, is_closed) = until_mark(markup, place);
    let end = match is_closed {
        true => end_of_element(code),
        false => first_tag(code),
    };
    let length = match end.and_then(|end| code.get(..end)) {
        None if is_closed => code.len(),
        // The white space before a tag is no code.
        before => before.unwrap_or(code).trim_ascii_end().len(),
    };
    (length, code.len())
}

/// Everything up to the first `?>`, and whether there is one that belongs to this code: not if a tag and then other PHP come
/// before it, nor behind the end of an element for code.
fn until_mark(markup: &str, place: Place) -> (&str, bool) {
    let mut other = 0;
    let marks = markup.match_indices(['?', '<']).map(|(at, _)| at);
    // The two that it begins with are none.
    for at in marks.skip(2) {
        let (before, after) = markup.split_at(at);
        if after.starts_with("?>") {
            return (markup.get(..at + 2).unwrap_or(markup), true);
        }
        if place != Place::Text && ends_code(after) {
            return (before, false);
        }
        if starts_php(after) {
            if before.get(other..).and_then(first_tag).is_some() {
                return (before, false);
            }
            other = at;
        }
    }
    (markup, false)
}

pub(super) fn starts_php(markup: &str) -> bool {
    names(markup, "<?php") || markup.starts_with("<?=")
}

/// Whether `markup` begins with this and no longer name.
pub(super) fn names(markup: &str, start: &str) -> bool {
    let begins = markup.get(..start.len());
    let next = markup.as_bytes().get(start.len());
    begins.is_some_and(|begins| begins.eq_ignore_ascii_case(start))
        && next.is_none_or(|next| !next.is_ascii_alphanumeric() && !matches!(next, b'-' | b'_'))
}

pub(super) fn ends_code(markup: &str) -> bool {
    let is_next = |tag: &str| {
        let next = markup.get(..tag.len());
        next.is_some_and(|next| next.eq_ignore_ascii_case(tag))
    };
    is_next("</pre") || is_next("</code")
}

/// Where the first tag of any kind begins, or a comment.
fn first_tag(code: &str) -> Option<usize> {
    let mut places = code.match_indices('<').map(|(at, _)| at);
    places.find(|at| {
        let after = code.get(*at..).unwrap_or_default();
        after.starts_with("<!--") || Tag::of(after).is_some()
    })
}

/// Where an element ends that began before the code. What the code prints is in quotes, or has both of its tags.
fn end_of_element(code: &str) -> Option<usize> {
    let mut lone = Vec::new();
    let mut open = 0_usize;
    let mut at = 1;
    loop {
        at += code.get(at..)?.find(['\'', '"', '<'])?;
        let rest = code.get(at..)?;
        let quote = rest.chars().next().filter(|first| *first != '<');
        if let Some(quote) = quote.filter(|quote| !lone.contains(quote)) {
            match quoted(rest, quote) {
                Some(length) => at += length,
                // There is no other one after it either.
                None => lone.push(quote),
            }
            continue;
        }
        match Tag::of(rest) {
            Some(Tag::End) if open == 0 => return Some(at),
            Some(Tag::End) => open -= 1,
            Some(Tag::Start) => open += 1,
            Some(Tag::Void) | None => {}
        }
        at += 1;
    }
}

/// How long the text in quotes is that `code` begins with.
fn quoted(code: &str, quote: char) -> Option<usize> {
    let mut is_escaped = false;
    let mut rest = code.char_indices().skip(1);
    let end = rest.find(|(_, c)| {
        let is_end = *c == quote && !is_escaped;
        is_escaped = *c == '\\' && !is_escaped;
        is_end
    });
    end.map(|(at, _)| at + 1)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn a_tag_ends_or_was_none() {
        for (markup, end) in [
            ("<p>x", End::At(3)),
            ("<a title=\"a > b\">x", End::At(17)),
            ("<a title=\"<b>\" x>", End::At(17)),
            ("<a href=\"a\"title=\"<b>\">", End::At(23)),
            ("<p x'>one</p>", End::At(6)),
            ("<a x=<?=b>", End::At(10)),
            ("<b and c</p>", End::Never(8)),
            ("<a href=\"x>y <b class=\"z\">", End::Never(22)),
            ("<a href=\"x", End::Never(10)),
            ("<a =<a =", End::Never(4)),
            ("<b", End::Never(2)),
        ] {
            assert_eq!(end_of_tag(markup), end, "{markup}");
        }
    }

    #[test]
    fn only_what_html_knows_is_a_tag() {
        for (markup, tag) in [
            ("<p>", Some(Tag::Start)),
            ("<IMG src=x>", Some(Tag::Void)),
            ("<br/>", Some(Tag::Void)),
            ("</b >", Some(Tag::End)),
            ("<a data-x = 1>", Some(Tag::Start)),
            ("<b && $c>", None),
            ("<b $c>", None),
            ("<count($a)>", None),
            ("<stdio.h>", None),
            ("<?php", None),
            ("< p>", None),
            ("</b c>", None),
        ] {
            assert_eq!(Tag::of(markup), tag, "{markup}");
        }
    }

    #[test]
    fn php_ends_where_it_is_certain_to() {
        for (markup, code) in [
            ("<?php a() ?> b", "<?php a() ?>"),
            ("<?php echo '</p>' ?></p>", "<?php echo '</p>' ?>"),
            ("<?php don't </p><p>?>", "<?php don't"),
            ("<?php a <b>c</b> ?>", "<?php a <b>c</b> ?>"),
            ("<?php a </b> ?>", "<?php a"),
            ("<?php a <!-- b -->", "<?php a"),
            ("<?php a <?= b ?> c", "<?php a <?= b ?>"),
            ("<?php a <p>b</p> <?= c ?>", "<?php a"),
            ("<?php a <p>b</p> ?>", "<?php a <p>b</p> ?>"),
            ("<?php a\n", "<?php a"),
            ("<?=", "<?="),
        ] {
            let (length, _) = php(markup, Place::Text);
            assert_eq!(&markup[..length], code, "{markup}");
        }
        let (length, _) = php("<?php '</code>' ?>", Place::Code);
        assert_eq!(length, "<?php '".len());
    }

    proptest! {
        #![proptest_config(ProptestConfig {
            failure_persistence: None,
            ..ProptestConfig::default()
        })]

        /// What is remembered of the tags before changes nothing of what a tag is.
        #[test]
        fn a_tag_ends_where_it_does_without_those_before(
            pieces in prop::collection::vec(
                prop::sample::select(vec!["<a ", "\"", "'", "=", "x", " ", ">", "<?", "é"]),
                1..40,
            )
        ) {
            let markup = pieces.concat();
            let (mut values, mut at) = (Values::default(), 0);
            while let Some(next) = markup[at..].find('<') {
                at += next;
                let found = values.end_of_tag(at, &markup[at..]);
                let alone = end_of_tag(&markup[at..]);
                match (found, alone) {
                    (End::At(found), End::At(alone)) => prop_assert_eq!(found, alone),
                    (End::Never(found), End::Never(alone)) => prop_assert!(found <= alone),
                    (End::At(_), End::Never(_)) | (End::Never(_), End::At(_)) => {
                        prop_assert!(false, "{} at {}: {:?} {:?}", markup, at, found, alone);
                    }
                }
                at += match alone {
                    End::At(bytes) => bytes,
                    End::Never(_) => 1,
                };
            }
        }
    }
}
