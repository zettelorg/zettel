//! Pieces of the Markdown of a page, and other text in their place.

use std::borrow::Cow;
use std::ops::Range;

use zettel_api::{TextExchange, WIRE_LIMITS};

use super::parse::ParseError;
use super::rewrite::RewriteError;
use crate::blocks::clean;
use crate::words::{Likeness, NotOne, Places, Searched, blend};

/// The most pieces that are exchanged at once. Each is looked for in the whole page.
const MAX_PIECES: usize = 50;

/// The most places that are changed at once, for a piece of one letter that is meant wherever it is.
const MAX_PLACES: usize = 100_000;

/// The most bytes of a piece, its old text and its new one, that is looked for leniently. To put the two together
/// word by word takes many times as much.
const MAX_LENIENT: usize = 256 << 10;

/// Which places a piece is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Occurs {
    /// The one that there is. More than one is a mistake.
    Once,
    /// Every one, from the first on, that is written just like the piece. Without any, it names the only place
    /// that is like it, as if it was meant once.
    Everywhere,
}

/// A piece of the Markdown of a page, and what to put in its place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exchange {
    pub old: String,
    pub new: String,
    pub occurs: Occurs,
}

impl From<TextExchange> for Exchange {
    fn from(piece: TextExchange) -> Self {
        Self {
            old: piece.old,
            new: piece.new,
            occurs: Occurs::Once,
        }
    }
}

/// A stretch of the page, and what is written there instead.
struct Change<'a> {
    place: Range<usize>,
    new: Cow<'a, str>,
    /// Which piece wants it, from 1 on.
    piece: usize,
}

/// The page with other pieces in it. Nothing of it is another one outside of the places that were found.
pub(super) fn exchange(page: &str, pieces: &[Exchange]) -> Result<String, RewriteError> {
    if pieces.len() > MAX_PIECES {
        return Err(RewriteError::TooManyPieces {
            found: pieces.len(),
            max: MAX_PIECES,
        });
    }
    let page = Searched::new(page);
    let mut changes = Vec::with_capacity(pieces.len());
    for (piece, exchange) in (1..).zip(pieces) {
        add_changes(&mut changes, &page, piece, exchange)?;
    }
    check_length(&changes)?;
    changes.sort_by_key(|change| change.place.start);
    put_in(page.text(), &changes)
}

/// Each piece can be in many places, so what a request brings says little about what comes of it.
fn check_length(changes: &[Change<'_>]) -> Result<(), ParseError> {
    let max = WIRE_LIMITS.body_request_bytes;
    let bytes = changes.iter().map(|change| change.new.len()).sum();
    match bytes > max {
        true => Err(ParseError::TooLong { bytes, max }),
        false => Ok(()),
    }
}

fn put_in(page: &str, changes: &[Change<'_>]) -> Result<String, RewriteError> {
    let mut exchanged = String::with_capacity(page.len());
    let mut end = 0;
    let mut before = 0;
    for Change { place, new, piece } in changes {
        if place.start < end {
            return Err(RewriteError::Overlap {
                piece: before,
                other: *piece,
            });
        }
        exchanged.push_str(page.get(end..place.start).unwrap_or_default());
        exchanged.push_str(new);
        end = place.end;
        before = *piece;
    }
    exchanged.push_str(page.get(end..).unwrap_or_default());
    Ok(exchanged)
}

fn add_changes<'a>(
    changes: &mut Vec<Change<'a>>,
    page: &Searched<'_>,
    piece: usize,
    exchange: &'a Exchange,
) -> Result<(), RewriteError> {
    let Exchange { old, new, occurs } = exchange;
    let not_one = |why| RewriteError::NotOne { piece, why };
    let as_written = |place| Change {
        place,
        new: Cow::Borrowed(new.as_str()),
        piece,
    };
    match (page.places(old, Likeness::Exact), occurs) {
        (Places::One(place), _) => changes.push(as_written(place)),
        (Places::Several { .. }, Occurs::Everywhere) => {
            let places = page.text().match_indices(old.as_str());
            let places = places.map(|(start, _)| start..start + old.len());
            let room = MAX_PLACES.saturating_sub(changes.len());
            changes.extend(places.clone().take(room).map(as_written));
            let left = places.skip(room).count();
            if left > 0 {
                return Err(RewriteError::TooManyPlaces {
                    found: changes.len() + left,
                    max: MAX_PLACES,
                });
            }
        }
        (Places::Several { found, first }, Occurs::Once) => {
            return Err(not_one(page.several(found, Likeness::Exact, &first)));
        }
        (Places::Nowhere, _) => {
            let (place, new) = leniently(page, old, new).map_err(not_one)?;
            let new = Cow::Owned(new);
            changes.push(Change { place, new, piece });
        }
    }
    Ok(())
}

/// The only place that is like a piece which the page does not have as it is written, and what is written there.
fn leniently(page: &Searched<'_>, old: &str, new: &str) -> Result<(Range<usize>, String), NotOne> {
    if old.len() + new.len() > MAX_LENIENT {
        return Err(page.nowhere(old));
    }
    let (had, has) = (Ends::of(old), Ends::of(new));
    let place = match page.places(had.words, Likeness::Lenient) {
        Places::One(place) => place,
        Places::Nowhere => return Err(page.nowhere(old)),
        Places::Several { found, first } => {
            return Err(page.several(found, Likeness::Lenient, &first));
        }
    };
    let text = page.text();
    let part = |range: Range<usize>| text.get(range).unwrap_or_default();
    let mut around = place.clone();
    let mut written = blend(part(place.clone()), had.words, has.words);
    // White space at an end says what goes along with the words, such as the empty line above them. What stays
    // is left alone, and what is to go or to be another has to be there just as it was named.
    if had.before != has.before {
        let before = clean(had.before);
        if !part(0..place.start).ends_with(&*before) {
            return Err(page.nowhere(old));
        }
        around.start -= before.len();
        written.insert_str(0, has.before);
    }
    if had.after != has.after {
        let after = clean(had.after);
        if !part(place.end..text.len()).starts_with(&*after) {
            return Err(page.nowhere(old));
        }
        around.end += after.len();
        written.push_str(has.after);
    }
    Ok((around, written))
}

/// A text, and the white space at its two ends.
struct Ends<'a> {
    before: &'a str,
    words: &'a str,
    after: &'a str,
}

impl<'a> Ends<'a> {
    fn of(text: &'a str) -> Self {
        let words = text.trim_start();
        let (before, _) = text.split_at(text.len() - words.len());
        let (words, after) = words.split_at(words.trim_end().len());
        Self {
            before,
            words,
            after,
        }
    }
}

#[cfg(test)]
#[path = "exchange_tests.rs"]
mod tests;
