//! What somebody reads in HTML.

use std::cell::{Cell, RefCell};

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::states::{RawKind, Rawtext, Rcdata, ScriptData};
use html5ever::tokenizer::{
    BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};

/// Elements that begin no line of their own. What stands on two sides of any other is not one word.
const INLINE: [&str; 26] = [
    "a", "abbr", "b", "bdi", "bdo", "cite", "code", "data", "del", "dfn", "em", "font", "i", "ins",
    "kbd", "mark", "q", "s", "samp", "small", "span", "strong", "sub", "sup", "u", "wbr",
];

/// The text of HTML as a page would show it, without markup, scripts and styles. It reads the source from
/// beginning to end and builds no tree, so nothing in it can make this slow, and what a style or a
/// script would hide is text all the same.
pub(super) fn visible_text(html: &str) -> String {
    let source = BufferQueue::default();
    source.push_back(StrTendril::from(html));
    let tokenizer = Tokenizer::new(Visible::default(), TokenizerOpts::default());
    // It stops after every script, for whoever would run one.
    while !source.is_empty() {
        let _ = tokenizer.feed(&source);
    }
    tokenizer.end();
    tokenizer.sink.text.into_inner()
}

#[derive(Default)]
struct Visible {
    text: RefCell<String>,
    /// Whether what comes is in an element that is never shown.
    is_hidden: Cell<bool>,
}

impl Visible {
    fn tag(&self, tag: &Tag) -> TokenSinkResult<()> {
        let name = &*tag.name;
        if !INLINE.contains(&name) {
            self.text.borrow_mut().push('\n');
        }
        // Until the end tag of the same name there is only text.
        let inside = match name {
            "script" => Some((ScriptData, true)),
            "style" | "xmp" | "iframe" | "noembed" | "noframes" | "noscript" => {
                Some((Rawtext, name != "xmp"))
            }
            "title" => Some((Rcdata, true)),
            "textarea" => Some((Rcdata, false)),
            _ => None,
        };
        match (tag.kind, inside) {
            (TagKind::StartTag, Some((kind, is_hidden))) => {
                self.is_hidden.set(is_hidden);
                raw(kind)
            }
            (TagKind::StartTag, None) | (TagKind::EndTag, _) => {
                self.is_hidden.set(false);
                TokenSinkResult::Continue
            }
        }
    }
}

fn raw(kind: RawKind) -> TokenSinkResult<()> {
    TokenSinkResult::RawData(kind)
}

impl TokenSink for Visible {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        match token {
            Token::TagToken(tag) => self.tag(&tag),
            Token::CharacterTokens(text) => {
                if !self.is_hidden.get() {
                    self.text.borrow_mut().push_str(&text);
                }
                TokenSinkResult::Continue
            }
            Token::DoctypeToken(_)
            | Token::CommentToken(_)
            | Token::NullCharacterToken
            | Token::EOFToken
            | Token::ParseError(_) => TokenSinkResult::Continue,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(html: &str) -> Vec<String> {
        let text = visible_text(html);
        let lines = text.lines().map(str::trim);
        lines
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn only_what_is_read_is_left() {
        for (html, expected) in [
            (
                "<h1>Trip</h1><p>by <b>tr</b>ain</p>",
                vec!["Trip", "by train"],
            ),
            ("<td>a</td><td>b</td>", vec!["a", "b"]),
            ("a<br>b", vec!["a", "b"]),
            ("fish &amp; chips &euro;5 &#x41;", vec!["fish & chips €5 A"]),
            ("<script>let x = '<p>no</p>';</script>yes", vec!["yes"]),
            ("<style>p { color: red }</style><p>yes", vec!["yes"]),
            ("<title>no</title><!-- no --><p title='no'>yes", vec!["yes"]),
            ("<noscript>no</noscript>yes", vec!["yes"]),
            ("<textarea>a <b></textarea>", vec!["a <b>"]),
            ("1 < 2 and 3 > 2", vec!["1 < 2 and 3 > 2"]),
            ("<script>never closed <p>no</p>", vec![]),
            ("", vec![]),
            ("just words", vec!["just words"]),
        ] {
            assert_eq!(read(html), expected, "{html}");
        }
    }

    #[test]
    fn many_scripts_are_read_to_the_end() {
        let html = "<script>x</script><i>a</i>".repeat(1000);
        assert_eq!(visible_text(&html).matches('a').count(), 1000);
    }
}
