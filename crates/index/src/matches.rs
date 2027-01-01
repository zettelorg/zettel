//! The pages that a step finds, those first that are likely to score best.

use std::cmp::{Ordering, Reverse};

use tantivy::DocId;
use zettel_api::PageId;
use zettel_find::constants::{CANDIDATES, ROUNDS};
use zettel_find::{
    BodyMatch, Content, Form, Outlook, Pattern, Score, Step, TermSet, WordEnd, estimate,
};

use crate::answers::Answers;
use crate::bounds::Coverage;
use crate::broken::{Broken, reading};
use crate::columns::{Key, page_of};
use crate::forms::Inside;
use crate::near::all_nearness;
use crate::outlook::each_outlook;
use crate::search::Search;
use crate::segment::Part;
use crate::top::Top;
use crate::wanted::LookIn;

/// The pages that a step finds, in the order that the index expects them to have. It does not know the
/// titles, so only [`Step::judge`] can tell what is a result and where it belongs.
#[derive(Debug)]
pub struct Matches<'s> {
    search: &'s Search<'s>,
    step: Step,
    /// One for each segment.
    answers: Vec<Answers>,
    /// The best first.
    expected: Vec<Expected>,
    /// Whether there were more than are kept.
    is_cut: bool,
    given: usize,
}

/// A page that may be a result.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub page: PageId,
    /// `None` if only titles were asked.
    pub body: Option<BodyMatch>,
    /// The terms that the title of a page above it has.
    pub above: TermSet,
    /// Whether all of the page is searched.
    pub coverage: Coverage,
    /// The words on the page that were taken for a misspelled one.
    pub respelled: Vec<Respelling>,
    /// Where else than in its names and its text something was found.
    pub elsewhere: Elsewhere,
    /// The length of its text.
    pub words: u32,
    /// The same as that of another page if the two are copies.
    pub content: Option<Content>,
}

/// Where on a page something was found, besides names and text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Elsewhere {
    pub in_heading: bool,
    pub in_tag: bool,
    pub in_comment: bool,
    /// By the name of whoever made it.
    pub by_person: bool,
}

/// A word that was understood instead of what was typed.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Respelling {
    pub typed: String,
    pub word: String,
}

/// A page by the score that is expected of it. Of two with one score the one with the lower id comes first.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Expected {
    score: Score,
    key: Key,
    /// Its place: the number of the segment, and the page in there.
    pub(crate) segment: usize,
    pub(crate) doc: DocId,
    pub(crate) outlook: Outlook,
    pub(crate) passage: TermSet,
}

impl Expected {
    fn place(&self) -> (Reverse<Score>, Key) {
        (Reverse(self.score), self.key)
    }
}

impl PartialEq for Expected {
    fn eq(&self, other: &Self) -> bool {
        self.place() == other.place()
    }
}

impl Eq for Expected {}

impl PartialOrd for Expected {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Expected {
    fn cmp(&self, other: &Self) -> Ordering {
        self.place().cmp(&other.place())
    }
}

impl<'s> Matches<'s> {
    pub(crate) fn new(
        search: &'s Search<'s>,
        answers: Vec<Answers>,
        step: &Step,
    ) -> tantivy::Result<Self> {
        let mut top = Top::new(CANDIDATES * ROUNDS);
        let mut count = 0_usize;
        let segments = search.view.segments.iter().zip(&search.within);
        for ((segment, within), answers) in segments.zip(&answers) {
            each_outlook(segment, answers, &step.terms, |doc, outlook| {
                count += 1;
                let score = estimate(&outlook, within.standing(segment, doc).worth());
                // Most pages of a common word are out here, before anything else of them is read.
                if top
                    .bound()
                    .is_some_and(|bound: &Expected| score < bound.score)
                {
                    return;
                }
                top.add(Expected {
                    score,
                    key: segment.columns.key(doc),
                    segment: segment.number,
                    doc,
                    outlook,
                    passage: TermSet::ALL,
                });
            });
        }
        let mut matches = Self {
            search,
            step: step.clone(),
            answers,
            expected: top.sorted(),
            is_cut: count > CANDIDATES * ROUNDS,
            given: 0,
        };
        matches.look_closer()?;
        Ok(matches)
    }

    /// Orders the pages again, now that they are few, by how near the words stand to each other as well.
    fn look_closer(&mut self) -> tantivy::Result<()> {
        if self.step.terms.terms.len() < 2 {
            return Ok(());
        }
        let view = self.search.view;
        let near = all_nearness(view, &self.step, (&self.expected, &self.answers))?;
        for expected in &mut self.expected {
            let place = (expected.segment, expected.doc);
            let segment = view.segments.get(expected.segment);
            let within = self.search.within.get(expected.segment);
            if let Some(body) = &mut expected.outlook.body
                && let Some((segment, within)) = segment.zip(within)
            {
                if let Some(near) = near.get(&place) {
                    body.nearness = near.nearness;
                    expected.passage = near.passage;
                    expected.outlook.present = near.present;
                }
                let worth = within.standing(segment, expected.doc).worth();
                expected.score = estimate(&expected.outlook, worth);
            }
        }
        self.expected.sort_unstable();
        Ok(())
    }

    /// The next candidates, at most [`CANDIDATES`]. None if there are no more, or if [`ROUNDS`] times as
    /// many were given.
    pub fn next_candidates(&mut self) -> Result<Vec<Candidate>, Broken> {
        let left = self.expected.get(self.given..).unwrap_or_default();
        let next = left.get(..CANDIDATES).unwrap_or(left);
        let candidate = |expected| self.candidate(expected);
        let candidates: Vec<Candidate> = reading(|| next.iter().map(candidate).collect())?;
        self.given += candidates.len();
        Ok(candidates)
    }

    fn candidate(&self, expected: &Expected) -> tantivy::Result<Candidate> {
        let answers = self.answers.get(expected.segment);
        let body = expected
            .outlook
            .body
            .zip(answers)
            .map(|(body, answers)| BodyMatch {
                per_term: answers.strengths(expected.doc),
                nearness: body.nearness,
                verbatim: body.verbatim,
                words: body.words,
                passage: expected.passage,
            });
        let segment = self.search.view.segments.get(expected.segment);
        let coverage = segment.map(|segment| segment.columns.coverage(expected.doc));
        Ok(Candidate {
            coverage: coverage.unwrap_or(Coverage::Whole),
            words: segment.map_or(0, |segment| segment.columns.words(expected.doc)),
            content: segment.map(|segment| segment.columns.content(expected.doc)),
            page: page_of(expected.key),
            body,
            above: answers.map_or(TermSet::NONE, |answers| answers.above(expected.doc)),
            respelled: self.respelled(expected)?,
            elsewhere: answers.map_or_else(Elsewhere::default, |it| it.elsewhere(expected.doc)),
        })
    }

    /// The words of a page that were taken for a misspelled one.
    fn respelled(&self, page: &Expected) -> tantivy::Result<Vec<Respelling>> {
        let mut found = Vec::new();
        let view = self.search.view;
        let here = view
            .segments
            .get(page.segment)
            .zip(self.answers.get(page.segment));
        let Some((segment, answers)) = here else {
            return Ok(found);
        };
        for spelling in self.step.spellings() {
            let word = Form::Word(Pattern {
                text: spelling.word.to_owned(),
                end: WordEnd::Whole,
            });
            let part = match answers.look_in {
                LookIn::Titles => Part::Title,
                LookIn::Everything => Part::Text,
            };
            let times = view.times(segment, part, &word, Inside::Not)?;
            if times
                .binary_search_by_key(&page.doc, |(doc, _)| *doc)
                .is_ok()
            {
                found.push(Respelling {
                    typed: spelling.typed.to_owned(),
                    word: spelling.word.to_owned(),
                });
            }
        }
        Ok(found)
    }

    /// The required terms that no page has as they were typed. All pages that this person can read count, also those
    /// that the filters of the search leave out.
    #[must_use]
    pub fn unanswered(&self) -> TermSet {
        let mut unanswered = TermSet::NONE;
        for (at, term) in self.step.terms.terms.iter().enumerate() {
            let is_there = |answers: &Answers| answers.has_surely(at);
            if term.is_required() && !self.answers.iter().any(is_there) {
                unanswered.insert(at);
            }
        }
        unanswered
    }

    /// Whether [`Self::next_candidates`] has more.
    #[must_use]
    pub fn has_more(&self) -> bool {
        self.given < self.expected.len()
    }

    /// Whether more pages match than [`Self::next_candidates`] ever gives.
    #[must_use]
    pub fn is_cut(&self) -> bool {
        self.is_cut
    }
}
