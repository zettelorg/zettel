//! Pieces of the Markdown of a page, and other text in their place.

use std::ops::Range;

use zettel_api::{TextExchange, WIRE_LIMITS};

use super::parse::ParseError;
use super::rewrite::RewriteError;
use super::signs::Signs;
use crate::words::{Likeness, NotOne, Places, Searched, Written, split_ends};

/// The most pieces that are exchanged at once. Each is looked for in the whole page.
const MAX_PIECES: usize = 50;

/// The most places that are changed at once, for a piece of one letter that is meant wherever it is.
const MAX_PLACES: usize = 100_000;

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
    fn from(TextExchange { old, new, all }: TextExchange) -> Self {
        let occurs = match all {
            true => Occurs::Everywhere,
            false => Occurs::Once,
        };
        Self { old, new, occurs }
    }
}

/// What became of a piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exchanged {
    /// The one place that it named is another now.
    Once,
    Everywhere {
        /// How many places are another now.
        places: usize,
        /// How many others are only like the piece, written with other escapes, quotes or spaces. They are as they
        /// were.
        alike: usize,
    },
}

impl Exchanged {
    /// How many places are another now.
    #[must_use]
    pub fn places(self) -> usize {
        match self {
            Self::Once => 1,
            Self::Everywhere { places, .. } => places,
        }
    }

    /// How many others are only like the piece. Nobody has counted them for a piece that is meant once.
    #[must_use]
    pub fn alike(self) -> usize {
        match self {
            Self::Once => 0,
            Self::Everywhere { alike, .. } => alike,
        }
    }
}

/// A stretch of the page, and what is written there instead.
struct Change<'a> {
    place: Range<usize>,
    new: &'a str,
    /// Which piece wants it, from 1 on.
    piece: usize,
    occurs: Occurs,
}

/// Where a piece is.
enum Found {
    /// Just as it is written.
    Exactly(Vec<Range<usize>>),
    /// Only here, and written in another way.
    Alike(Range<usize>),
}

/// The places of all pieces, and what is to become of them.
struct Plan<'a> {
    page: Page<'a>,
    /// In the order of the page, and none overlaps another one.
    changes: Vec<Change<'a>>,
    /// Where the page is not written like a piece: that piece in its place. In the order of the page too.
    claims: Vec<Change<'a>>,
    exchanged: Vec<Exchanged>,
}

impl<'a> Plan<'a> {
    /// Looks for each piece. Whether one that is written in another way means the same there is still to be asked.
    fn of(page: &'a str, pieces: &'a [Exchange]) -> Result<Self, RewriteError> {
        if pieces.len() > MAX_PIECES {
            return Err(RewriteError::TooManyPieces {
                found: pieces.len(),
                max: MAX_PIECES,
            });
        }
        let page = Page::of(page);
        let mut changes = Vec::with_capacity(pieces.len());
        let mut claims = Vec::new();
        let mut exchanged = Vec::with_capacity(pieces.len());
        for (piece, exchange) in (1..).zip(pieces) {
            let Exchange { old, new, occurs } = exchange;
            let occurs = *occurs;
            let change = |place, new| Change {
                place,
                new,
                piece,
                occurs,
            };
            let (places, alike) = match page.find(piece, exchange, changes.len())? {
                Found::Exactly(places) => {
                    let alike = match occurs {
                        Occurs::Once => 0,
                        Occurs::Everywhere => page.text.count_beside(old, &places),
                    };
                    (places, alike)
                }
                Found::Alike(place) => {
                    claims.push(change(place.clone(), old));
                    (vec![place], 0)
                }
            };
            exchanged.push(match occurs {
                Occurs::Once => Exchanged::Once,
                Occurs::Everywhere => Exchanged::Everywhere {
                    places: places.len(),
                    alike,
                },
            });
            changes.extend(places.into_iter().map(|place| change(place, new)));
        }
        check_length(&changes)?;
        changes.sort_by_key(|change| change.place.start);
        check_overlaps(&changes)?;
        claims.sort_by_key(|claim| claim.place.start);
        Ok(Self {
            page,
            changes,
            claims,
            exchanged,
        })
    }
}

/// What would become of each piece, in the order in which they are given: how many places it has. It is refused for all
/// that [`exchange`] refuses, but for a piece that the page writes in another way and that means something else there.
pub(super) fn count(page: &str, pieces: &[Exchange]) -> Result<Vec<Exchanged>, RewriteError> {
    Ok(Plan::of(page, pieces)?.exchanged)
}

/// The page with other pieces in it, and what became of each. Every place has the new text to the letter, and nothing
/// of the page is another one outside of the places that were found.
///
/// `is_same_page` says whether Markdown is read as the same blocks as that of the page.
pub(super) fn exchange(
    page: &str,
    pieces: &[Exchange],
    is_same_page: impl Fn(&str) -> bool,
) -> Result<(String, Vec<Exchanged>), RewriteError> {
    let Plan {
        page,
        changes,
        claims,
        exchanged,
    } = Plan::of(page, pieces)?;
    let put_in = |changes: &[Change<'_>]| put_in(page.text.text(), changes);
    match first_wrong(&claims, |claims| is_same_page(&put_in(claims))) {
        Some(claim) => Err(page.unlike(&claim.place, claim.piece, claim.occurs)),
        None => Ok((put_in(&changes), exchanged)),
    }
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

/// `changes` are in the order of the page, here and below.
fn check_overlaps(changes: &[Change<'_>]) -> Result<(), RewriteError> {
    let mut pairs = changes.array_windows::<2>();
    match pairs.find(|[one, next]| next.place.start < one.place.end) {
        Some([one, next]) => Err(RewriteError::Overlap {
            piece: one.piece,
            other: next.piece,
        }),
        None => Ok(()),
    }
}

fn put_in(page: &str, changes: &[Change<'_>]) -> String {
    let mut exchanged = String::with_capacity(page.len());
    let mut end = 0;
    for Change { place, new, .. } in changes {
        exchanged.push_str(page.get(end..place.start).unwrap_or_default());
        exchanged.push_str(new);
        end = place.end;
    }
    exchanged.push_str(page.get(end..).unwrap_or_default());
    exchanged
}

/// The first claim with which those before it do not mean the page any more. `None` if all of them together do.
///
/// To read a page takes long, so it is read once if all is well, and only a few times to find out which one is wrong.
fn first_wrong<'c, 'a>(
    claims: &'c [Change<'a>],
    mean_the_page: impl Fn(&[Change<'a>]) -> bool,
) -> Option<&'c Change<'a>> {
    if claims.is_empty() || mean_the_page(claims) {
        return None;
    }
    // With so many of them it is the page, and with so many it is not.
    let (mut right, mut wrong) = (0, claims.len());
    while wrong - right > 1 {
        let middle = right.midpoint(wrong);
        match claims.get(..middle).is_none_or(&mean_the_page) {
            true => right = middle,
            false => wrong = middle,
        }
    }
    claims.get(right)
}

/// The Markdown of a page, in which pieces are looked for.
struct Page<'a> {
    text: Searched<'a>,
    signs: Signs,
}

impl<'a> Page<'a> {
    fn of(markdown: &'a str) -> Self {
        Self {
            text: Searched::new(markdown),
            signs: Signs::of(markdown),
        }
    }

    /// Where the words are as they are written. The `lt` of a `&lt;` is no word of the page, and neither is the `*` of
    /// a `\*`: whoever puts something else there leaves the backslash.
    fn exactly(&self, words: &str) -> Places {
        let is_whole = |place: &Range<usize>| self.signs.are_whole_in(place);
        self.text.exact_places(words, is_whole)
    }

    /// `taken` is how many places others have.
    fn find(&self, piece: usize, exchange: &Exchange, taken: usize) -> Result<Found, RewriteError> {
        let Exchange { old, occurs, .. } = exchange;
        match (self.exactly(old), occurs) {
            (Places::One(place), _) => Ok(Found::Exactly(vec![place])),
            (Places::Several { .. }, Occurs::Everywhere) => {
                self.everywhere(old, taken).map(Found::Exactly)
            }
            (Places::Several { found, first }, Occurs::Once) => {
                let why = self.text.several(found, Likeness::Exact, &first);
                Err(RewriteError::NotOne { piece, why })
            }
            (Places::Nowhere, _) => self.alike(piece, old).map(Found::Alike),
        }
    }

    fn everywhere(&self, old: &str, taken: usize) -> Result<Vec<Range<usize>>, RewriteError> {
        let places = self.text.text().match_indices(old);
        let mut places = places
            .map(|(start, _)| start..start + old.len())
            .filter(|place| self.signs.are_whole_in(place));
        let room = MAX_PLACES.saturating_sub(taken);
        let found: Vec<_> = places.by_ref().take(room).collect();
        match places.count() {
            0 => Ok(found),
            left => Err(RewriteError::TooManyPlaces {
                found: taken + found.len() + left,
                max: MAX_PLACES,
            }),
        }
    }

    /// The only place that is like a piece which the page does not have as it is written. Whether the piece means the
    /// same there is still to be asked.
    ///
    /// Only what is between its ends can be written in another way. The white space that it begins and ends with is
    /// there to the letter, and what the page has beyond that is not in the place: so the new text goes with the page
    /// just as it goes with the piece.
    fn alike(&self, piece: usize, old: &str) -> Result<Range<usize>, RewriteError> {
        let not_one = |why: NotOne| RewriteError::NotOne { piece, why };
        let page = self.text.text();
        let [before, words, after] = split_ends(old);
        let place = match self.text.places(words, Likeness::Lenient) {
            Places::One(Range { start, end }) => {
                let begins = page.get(..start).is_some_and(|it| it.ends_with(before));
                let ends = page.get(end..).is_some_and(|it| it.starts_with(after));
                if !(begins && ends) {
                    return Err(RewriteError::OtherEnds { piece });
                }
                start - before.len()..end + after.len()
            }
            Places::Several { found, first } => {
                let why = self.text.several(found, Likeness::Lenient, &first);
                return Err(not_one(why));
            }
            // What is there to the letter and was not found has only a part of how the page writes a character.
            Places::Nowhere => match page.find(old).filter(|_| !old.is_empty()) {
                Some(start) => start..start + old.len(),
                None => return Err(not_one(self.text.nowhere(old))),
            },
        };
        match self.signs.cut_by(&place) {
            Some(sign) => Err(RewriteError::Cut {
                piece,
                sign: page.get(sign).unwrap_or_default().to_owned(),
            }),
            None => Ok(place),
        }
    }

    /// Says how the page writes the place that a piece seems to name. It has the same white space at its ends as the
    /// piece, so whoever sends it with the same new text changes just this place, or is told that there are several.
    fn unlike(&self, place: &Range<usize>, piece: usize, occurs: Occurs) -> RewriteError {
        let written = self.text.text().get(place.clone()).unwrap_or_default();
        match (self.exactly(written), occurs) {
            (Places::Several { found, first }, Occurs::Once) => RewriteError::NotOne {
                piece,
                why: self.text.several(found, Likeness::Exact, &first),
            },
            (Places::Several { .. }, Occurs::Everywhere)
            | (Places::One(_) | Places::Nowhere, _) => RewriteError::Unlike {
                piece,
                written: Written::of(written),
            },
        }
    }
}

#[cfg(test)]
#[path = "exchange_tests.rs"]
mod tests;
