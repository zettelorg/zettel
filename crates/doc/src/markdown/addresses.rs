//! Finding the addresses that somebody has written in a line, for [`Masked`](super::Masked): what a model gets has a number in the
//! place of each.

use std::ops::Range;

use zettel_api::{Inline, LinkHref, Mark};

/// What stands for an address: where it leads, and the words if these are the address themselves. An address that is
/// only written in the text leads nowhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Address {
    pub(super) href: Option<LinkHref>,
    pub(super) said: Option<String>,
}

fn href_of(piece: &Inline) -> Option<&LinkHref> {
    let Inline::Text { marks, .. } = piece else {
        return None;
    };
    marks.iter().find_map(|mark| {
        if let Mark::Link { href } = mark {
            return Some(href);
        }
        None
    })
}

fn text_of(piece: &Inline) -> &str {
    if let Inline::Text { text, .. } = piece {
        return text;
    }
    ""
}

/// Whether addresses are looked for in a piece: code that is no link stays as it is, to the letter.
pub(super) fn is_words(piece: &Inline) -> bool {
    match piece {
        Inline::Text { marks, .. } => !marks.contains(&Mark::Code) || href_of(piece).is_some(),
        Inline::Mention { .. } | Inline::PageLink { .. } | Inline::LineBreak => false,
    }
}

/// Where the addresses are in the words of these pieces, in bytes from the beginning of the first one.
pub(super) fn in_words(pieces: &[Inline]) -> Vec<Range<usize>> {
    if !pieces.iter().all(is_words) {
        return Vec::new();
    }
    let all: String = pieces.iter().map(text_of).collect();
    let mut found = Vec::new();
    let mut start = 0;
    for link in pieces.chunk_by(|one, next| href_of(one) == href_of(next)) {
        let end = start + link.iter().map(|piece| text_of(piece).len()).sum::<usize>();
        let href = link.first().and_then(href_of);
        if href.is_some_and(|href| is_address_of(&all[start..end], href)) {
            found.push(start..end);
        }
        start = end;
    }
    let written = written(&all).into_iter();
    let apart = written.filter(|one| {
        !found
            .iter()
            .any(|it| it.start < one.end && one.start < it.end)
    });
    let mut all: Vec<_> = apart.chain(found.iter().cloned()).collect();
    all.sort_by_key(|span| span.start);
    all
}

/// Whether the words of a link are its address, as somebody has typed it: with or without what it begins with.
fn is_address_of(words: &str, href: &LinkHref) -> bool {
    let bare = |text: &str| {
        let text = text.trim().to_lowercase();
        let text = text
            .split_once("://")
            .map_or(text.as_str(), |(_, rest)| rest);
        let text = text.strip_prefix("mailto:").unwrap_or(text);
        let text = text.strip_prefix("www.").unwrap_or(text);
        text.trim_end_matches('/').to_owned()
    };
    let (words, address) = (bare(words), bare(href.as_str()));
    !words.is_empty() && (words == address || words.contains('.') && address.starts_with(&words))
}

/// The addresses that a text has: `https://…` and whatever else begins with the name of a protocol, `www.…`, and those of
/// mail. `example.org/plan` has nothing that tells it from other words.
fn written(text: &str) -> Vec<Range<usize>> {
    let is_apart = |c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"');
    let mut found = Vec::new();
    let mut at = 0;
    for word in text.split_inclusive(is_apart) {
        let bare = word.trim_end_matches(is_apart);
        let mut done = 0;
        while let Some(span) = first_in(&bare[done..]) {
            found.push(at + done + span.start..at + done + span.end);
            done += span.end;
        }
        at += word.len();
    }
    found
}

fn first_in(word: &str) -> Option<Range<usize>> {
    let begins = beginning(word);
    let mail = mail_in(word);
    match (begins, mail) {
        // The name of somebody can stand in front of a server: `ftp://ana@example.org`.
        (Some(start), mail) if mail.as_ref().is_none_or(|mail| start <= mail.start) => {
            // What ends a sentence is not a part of it.
            let end = word
                .trim_end_matches(|c: char| ".,;:!?)]}*_'\u{2019}\u{201d}\u{bb}".contains(c))
                .len();
            (end > start).then_some(start..end)
        }
        (_, mail) => mail,
    }
}

/// Where something begins that leads somewhere, up to the end of the word.
fn beginning(word: &str) -> Option<usize> {
    let is_scheme = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.');
    let scheme = word.find("://").and_then(|colon| {
        let before = &word[..colon];
        let start = before.trim_end_matches(is_scheme).len();
        (start < colon && word.len() > colon + 3).then_some(start)
    });
    let lower = word.to_ascii_lowercase();
    let www = lower.match_indices("www.").find_map(|(at, _)| {
        let stands_alone = !word[..at].ends_with(char::is_alphanumeric);
        let goes_on = word[at + 4..].starts_with(char::is_alphanumeric);
        (stands_alone && goes_on).then_some(at)
    });
    [scheme, www].into_iter().flatten().min()
}

fn mail_in(word: &str) -> Option<Range<usize>> {
    word.match_indices('@').find_map(|(at, _)| {
        let is_name = |c: char| c.is_alphanumeric() || "._%+-'".contains(c);
        let start = word[..at].trim_end_matches(is_name).len();
        let host = &word[at + 1..];
        let is_host = |c: char| c.is_alphanumeric() || matches!(c, '.' | '-');
        let host = &host[..host.find(|c| !is_host(c)).unwrap_or(host.len())];
        let host = host.trim_end_matches(['.', '-']);
        let is_mail = start < at && host.contains('.');
        is_mail.then(|| start..at + 1 + host.len())
    })
}
