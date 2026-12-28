//! Finds the few tags in the head of a page that say what it is.
//!
//! This is one pass over the markup that never goes back, whatever is in it. A piece whose end is missing ends the
//! search. Only the pieces that matter, each of them small, go to a tokenizer that knows the rules of HTML.

use std::cell::RefCell;

use html5ever::buffer_queue::BufferQueue;
use html5ever::tendril::StrTendril;
use html5ever::tokenizer::{
    Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};

/// The most of one tag, or of a title. The tokenizer compares each attribute with all before it.
const PIECE_BYTES: usize = 4 * 1024;

/// How many tags are looked at.
const TAGS: usize = 200;

/// A piece of the markup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Piece<'a> {
    /// All of a `<meta …>`.
    Meta(&'a str),
    /// What is between `<title>` and its end.
    Title(&'a str),
}

/// Whether the head of a page ends in the last `new` bytes. What comes after it says nothing about the page.
pub(crate) fn ends_here(page: &[u8], new: usize) -> bool {
    const END: &[u8] = b"</head";
    // One more: the letter behind it tells it from `</header>`.
    let window = END.len() + 1;
    let from = page.len().saturating_sub(new + window - 1);
    let new = page.get(from..).unwrap_or_default();
    new.windows(window).any(|bytes| {
        bytes.split_last().is_some_and(|(after, name)| {
            name.eq_ignore_ascii_case(END) && !after.is_ascii_alphanumeric()
        })
    })
}

/// Goes from one tag to the next.
struct Scan<'a>(&'a str);

impl<'a> Scan<'a> {
    /// Drops everything up to the end of `piece`, which is the beginning of the rest.
    fn skip(&mut self, piece: &str) {
        self.0 = self.0.get(piece.len()..).unwrap_or_default();
    }

    /// The next tag, whatever it is: its name in small letters, and all of it.
    fn tag(&mut self) -> Option<(String, &'a str)> {
        loop {
            self.0 = self.0.get(self.0.find('<')?..)?;
            if let Some(comment) = self.0.strip_prefix("<!--") {
                self.0 = comment.get(comment.find("-->")? + 3..)?;
                continue;
            }
            let name = self.0.get(1..)?;
            let end = name.find(|c: char| !c.is_ascii_alphanumeric());
            let name = name.get(..end?)?;
            if name.is_empty() {
                // `</p>`, `<!DOCTYPE`, or no tag at all.
                self.skip("<");
                continue;
            }
            let tag = self.0.get(..=end_of_tag(self.0)?)?;
            self.skip(tag);
            return Some((name.to_ascii_lowercase(), tag));
        }
    }

    /// What is before the end tag of an element that holds only text.
    fn text(&mut self, name: &str) -> Option<&'a str> {
        let mut ends = self.0.match_indices("</");
        let (end, _) = ends.find(|(at, _)| {
            let after = self.0.as_bytes().get(at + 2..at + 2 + name.len());
            after.is_some_and(|after| after.eq_ignore_ascii_case(name.as_bytes()))
        })?;
        let text = self.0.get(..end)?;
        self.skip(text);
        Some(text)
    }
}

/// Where the `>` of a tag is. One in the quotes of a value is none.
fn end_of_tag(tag: &str) -> Option<usize> {
    let mut quote = None;
    tag.bytes().position(|byte| {
        match (quote, byte) {
            (None, b'>') => return true,
            (None, b'"' | b'\'') => quote = Some(byte),
            (Some(open), _) if open == byte => quote = None,
            (None | Some(_), _) => {}
        }
        false
    })
}

impl<'a> Iterator for Scan<'a> {
    type Item = Piece<'a>;

    fn next(&mut self) -> Option<Piece<'a>> {
        loop {
            let (name, tag) = self.tag()?;
            match name.as_str() {
                "meta" if tag.len() <= PIECE_BYTES => return Some(Piece::Meta(tag)),
                "title" => {
                    let title = self.text(&name)?;
                    let end = title.floor_char_boundary(PIECE_BYTES);
                    return Some(Piece::Title(title.get(..end)?));
                }
                // Whatever looks like a tag in there is none.
                "script" | "style" | "textarea" => drop(self.text(&name)?),
                _ => {}
            }
        }
    }
}

/// What a page says about itself. Each is the first one of its kind, as it is there.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Head {
    /// The text of `<title>`.
    pub(crate) title: Option<String>,
    metas: Vec<(String, String)>,
}

impl Head {
    pub(crate) fn read(markup: &str) -> Self {
        let mut head = Self::default();
        for piece in Scan(markup).take(TAGS) {
            match piece {
                Piece::Title(text) if head.title.is_none() => head.title = Some(words(text).text),
                Piece::Meta(tag) => head.metas.extend(words(tag).meta),
                Piece::Title(_) => {}
            }
        }
        head
    }

    /// The content of the first `<meta>` of the first of these names that there is one of.
    pub(crate) fn meta(&self, names: &[&str]) -> Option<&str> {
        names.iter().find_map(|name| {
            let mut metas = self.metas.iter();
            let found = metas.find(|(known, content)| known == name && !content.trim().is_empty());
            found.map(|(_, content)| content.as_str())
        })
    }
}

#[derive(Debug, Default)]
struct Words {
    text: String,
    meta: Option<(String, String)>,
}

#[derive(Debug, Default)]
struct Sink(RefCell<Words>);

impl TokenSink for Sink {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        match token {
            Token::CharacterTokens(text) => self.0.borrow_mut().text.push_str(&text),
            Token::TagToken(tag) => self.0.borrow_mut().meta = meta(&tag),
            Token::DoctypeToken(_)
            | Token::CommentToken(_)
            | Token::NullCharacterToken
            | Token::EOFToken
            | Token::ParseError(_) => {}
        }
        TokenSinkResult::Continue
    }
}

/// The name and the content of a `<meta>`. Sites write `property` and `name` for the same.
fn meta(tag: &Tag) -> Option<(String, String)> {
    if tag.kind != TagKind::StartTag || &*tag.name != "meta" {
        return None;
    }
    let value = |wanted: &str| {
        let mut attributes = tag.attrs.iter();
        let found = attributes.find(|attribute| &*attribute.name.local == wanted);
        found.map(|attribute| attribute.value.to_string())
    };
    let name = value("property").or_else(|| value("name"))?;
    Some((name.trim().to_ascii_lowercase(), value("content")?))
}

/// Reads a small piece of markup by the rules of HTML, entities included.
fn words(markup: &str) -> Words {
    let tokenizer = Tokenizer::new(Sink::default(), TokenizerOpts::default());
    let input = BufferQueue::default();
    input.push_back(StrTendril::from(markup));
    let _ = tokenizer.feed(&input);
    tokenizer.end();
    tokenizer.sink.0.take()
}

#[cfg(test)]
#[path = "head_tests.rs"]
mod tests;
