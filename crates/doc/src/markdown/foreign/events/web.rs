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
    let mut address = rest.split(is_end).next().unwrap_or_default();
    if before.ends_with("==") {
        address = address.split("==").next().unwrap_or_default();
    }
    // Nobody can follow it, and whoever writes it has done so to keep this busy.
    while address.len() < TOO_LONG {
        let has_more = |open: char, close: char| {
            address.matches(close).count() > address.matches(open).count()
        };
        let Some(last) = address.chars().next_back() else {
            return address;
        };
        let is_outside = match last {
            ')' => has_more('(', ')'),
            ']' => has_more('[', ']'),
            '}' => has_more('{', '}'),
            last => ".,;:!?'*_~”’»。，".contains(last),
        };
        if !is_outside {
            return address;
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
