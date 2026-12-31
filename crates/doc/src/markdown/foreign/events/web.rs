//! An address on the web that stands in a text without brackets. Every program shows it as a link, though Markdown says
//! nothing of it.

use std::ops::Range;

use pulldown_cmark::{CowStr, Event, LinkType, Tag, TagEnd};
use zettel_api::{LinkHref, LinkTarget};

use super::super::super::inline::Piece;
use super::super::super::parse::Step;
use super::{At, Reader, text};

const BEGINS: [&str; 2] = ["https://", "http://"];

/// Longer than any that a link can have, in bytes.
const TOO_LONG: usize = 16 << 10;

/// Where the first address in some text is.
fn first(text: &str) -> Option<(Range<usize>, LinkHref)> {
    let mut from = 0;
    for (begin, _) in text.match_indices("http") {
        let (before, rest) = text.split_at(begin);
        if begin < from || !BEGINS.iter().any(|it| rest.starts_with(it)) {
            continue;
        }
        let address = end(before, rest);
        let href = LinkHref::parse(address).ok();
        let href = href.filter(|href| matches!(href.target(), LinkTarget::Web(_)));
        if let Some(href) = href.filter(|_| !before.ends_with(char::is_alphanumeric)) {
            return Some((begin..begin + address.len(), href));
        }
        // Another address in this one is none.
        from = begin + address.len();
    }
    None
}

/// An address without what belongs to the sentence around it.
fn end<'t>(before: &str, rest: &'t str) -> &'t str {
    // No address has these as they are, and a sentence goes on with them without a space.
    let is_sign = |c: char| matches!(c, '…' | '—' | '“'..='”' | '«' | '»' | '\u{3001}'..='\u{3003}' | '\u{3008}'..='\u{301b}' | '\u{ff01}'..='\u{ff0f}' | '\u{ff1a}'..='\u{ff1f}' | '\u{ff3b}'..='\u{ff3d}' | '\u{ff5b}'..='\u{ff65}');
    let is_end = |c: char| c.is_whitespace() || "<>\"`|".contains(c) || is_sign(c);
    let is_lit = before.ends_with("==");
    let ends = |(at, c): &(usize, char)| {
        *at >= TOO_LONG
            || is_end(*c)
            || is_lit && rest.get(*at..).is_some_and(|it| it.starts_with("=="))
    };
    // No further than an address can be: there can be one after the other with nothing between them.
    let end = rest.char_indices().find(ends);
    let mut address = rest
        .get(..end.map_or(rest.len(), |(at, _)| at))
        .unwrap_or_default();
    // How many more of each closing bracket there are than of the one that opens it. No opening one is taken off below.
    let mut further = [('(', ')'), ('[', ']'), ('{', '}')].map(|(open, close)| {
        let (opened, closed) = (
            address.matches(open).count(),
            address.matches(close).count(),
        );
        (close, closed.saturating_sub(opened))
    });
    while let Some(last) = address.chars().next_back() {
        let is_outside = match further.iter_mut().find(|(close, _)| *close == last) {
            Some((_, more)) if *more > 0 => {
                *more -= 1;
                true
            }
            Some(_) => false,
            None => ".,;:!?'*_~”’»。，".contains(last),
        };
        if !is_outside {
            break;
        }
        address = address
            .get(..address.len() - last.len_utf8())
            .unwrap_or_default();
    }
    address
}

impl<'a, I: Iterator<Item = (Event<'a>, At)>> Reader<'a, '_, I> {
    /// Words that are in no link and no code.
    pub(super) fn words_of_text(&mut self, words: CowStr<'a>) {
        if !BEGINS.iter().any(|begin| words.contains(begin)) {
            if !words.is_empty() {
                self.push(Step::Piece(Piece::Text(words)));
            }
            return;
        }
        let mut rest = &*words;
        while let Some((at, href)) = first(rest) {
            let (before, from) = rest.split_at(at.start);
            let (address, after) = from.split_at(at.len());
            if !before.is_empty() {
                self.push(text(before.to_owned()));
            }
            self.event(Event::Start(Tag::Link {
                link_type: LinkType::Autolink,
                dest_url: href.as_str().to_owned().into(),
                title: "".into(),
                id: "".into(),
            }));
            self.push(text(address.to_owned()));
            self.event(Event::End(TagEnd::Link));
            rest = after;
        }
        if !rest.is_empty() {
            self.push(text(rest.to_owned()));
        }
    }
}
