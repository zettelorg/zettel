//! `%%comments%%`, which a page of Obsidian does not show. They are taken out of the text before it is read, because one can
//! go on over several paragraphs.

use std::borrow::Cow;
use std::ops::Range;

use pulldown_cmark::{Event, Parser, Tag};

use super::Dialect;

const SIGN: &str = "%%";

/// Where the text is code, in which such a sign is only itself.
fn code(markdown: &str) -> Vec<Range<usize>> {
    let events = Parser::new_ext(markdown, Dialect::Obsidian.options()).into_offset_iter();
    let code = events
        .filter(|(event, _)| matches!(event, Event::Start(Tag::CodeBlock(_)) | Event::Code(_)));
    code.map(|(_, place)| place).collect()
}

/// The text without its comments, and how many there were. A sign that has no other one after it is text.
pub(super) fn without(markdown: &str) -> (Cow<'_, str>, usize) {
    if !markdown.contains(SIGN) {
        return (Cow::Borrowed(markdown), 0);
    }
    let mut code = code(markdown).into_iter().peekable();
    let mut signs = markdown.match_indices(SIGN).map(|(at, _)| at).filter(|at| {
        while code.next_if(|code| code.end <= *at).is_some() {}
        code.peek().is_none_or(|code| *at < code.start)
    });
    let (mut text, mut end, mut comments) = (String::new(), 0, 0);
    while let Some((from, to)) = signs.next().zip(signs.next()) {
        text.push_str(markdown.get(end..from).unwrap_or_default());
        end = to + SIGN.len();
        comments += 1;
    }
    text.push_str(markdown.get(end..).unwrap_or_default());
    (Cow::Owned(text), comments)
}
