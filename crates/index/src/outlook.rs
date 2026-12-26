//! What is to be expected of each page, from what the index knows of it.

use std::ops::Range;

use tantivy::DocId;
use zettel_find::constants::BY_PERSON;
use zettel_find::{InText, Outlook, Share, Term, Terms, strength};

use crate::answers::{Answers, TermAnswers};
use crate::segment::Segment;
use crate::wanted::LookIn;

/// How many pages are looked at together. They need about 1 MB, whatever the size of the workspace.
const TOGETHER: usize = 16_384;

/// The best answers of one page to one term.
#[derive(Debug, Clone, Copy, Default)]
struct Best {
    title: Share,
    /// Of how many words of the title that answer is made.
    words: usize,
    text: Share,
}

/// The answers of one page to all terms, each times the weight of the term.
#[derive(Debug, Clone, Copy, Default)]
struct Sum {
    title: f64,
    text: f64,
    present: f64,
    words: usize,
    /// The best run of typed words. This one is no sum.
    verbatim: Share,
}

/// Passes on every page that has enough of the terms, with what is to be expected of it.
pub(crate) fn each_outlook(
    segment: &Segment,
    answers: &Answers,
    terms: &Terms,
    mut visit: impl FnMut(DocId, Outlook),
) {
    let all: f64 = terms.terms.iter().map(Term::weight).sum();
    let end = answers.docs.room();
    for start in (0..end).step_by(TOGETHER) {
        let range = doc(start)..doc(end.min(start + TOGETHER));
        let docs = answers.docs.iter_from(range.start);
        let mut docs = docs.take_while(|doc| *doc < range.end).peekable();
        if docs.peek().is_none() {
            continue;
        }
        let sums = answers.sums(&range, terms);
        for doc in docs {
            if let Some(sum) = place(doc, &range).and_then(|at| sums.get(at)) {
                visit(
                    doc,
                    sum.outlook(all, segment, doc, (answers.look_in, terms)),
                );
            }
        }
    }
}

fn doc(place: usize) -> DocId {
    DocId::try_from(place).unwrap_or(DocId::MAX)
}

fn place(doc: DocId, range: &Range<DocId>) -> Option<usize> {
    usize::try_from(doc.checked_sub(range.start)?).ok()
}

fn on(best: &mut [Best], range: &Range<DocId>, doc: DocId, change: impl FnOnce(&mut Best)) {
    if let Some(best) = place(doc, range).and_then(|at| best.get_mut(at)) {
        change(best);
    }
}

/// Those of a list in order that are in a range.
fn within<'l, T>(list: &'l [(DocId, T)], range: &Range<DocId>) -> &'l [(DocId, T)] {
    let at = |doc| list.partition_point(|(other, _)| *other < doc);
    list.get(at(range.start)..at(range.end)).unwrap_or_default()
}

impl Answers {
    /// The answers of each page in `range` to all terms.
    fn sums(&self, range: &Range<DocId>, terms: &Terms) -> Vec<Sum> {
        let mut sums = vec![Sum::default(); range.len()];
        let mut best = vec![Best::default(); range.len()];
        for (answers, term) in self.terms.iter().zip(&terms.terms) {
            best.fill(Best::default());
            answers.best(range, &mut best);
            for (sum, best) in sums.iter_mut().zip(&best) {
                sum.add(*best, term.weight());
            }
        }
        for (doc, share) in within(&self.runs, range) {
            if let Some(sum) = place(*doc, range).and_then(|at| sums.get_mut(at)) {
                sum.verbatim = *share;
            }
        }
        sums
    }

    /// How strong each term is in the text of a page.
    pub(crate) fn strengths(&self, doc: DocId) -> Vec<Share> {
        self.terms.iter().map(|term| term.strength(doc)).collect()
    }
}

impl TermAnswers {
    /// Finds the best answers of the pages in `range`.
    fn best(&self, range: &Range<DocId>, best: &mut [Best]) {
        for (doc, share) in within(&self.words, range) {
            on(best, range, *doc, |best| best.in_title(*share, 1));
        }
        for (times, credit, words) in &self.in_titles {
            for (doc, _) in within(times, range) {
                on(best, range, *doc, |best| best.in_title(*credit, *words));
            }
        }
        for (times, credit) in &self.in_texts {
            for (doc, times) in within(times, range) {
                let strength = of(*times, *credit);
                on(best, range, *doc, |best| {
                    best.text = best.text.max(strength)
                });
            }
        }
        let by_person = self.by_person.iter_from(range.start);
        for doc in by_person.take_while(|doc| *doc < range.end) {
            on(best, range, doc, |best| {
                best.text = best.text.max(BY_PERSON)
            });
        }
    }

    /// How strong the term is in the text of a page.
    fn strength(&self, doc: DocId) -> Share {
        let mut best = Share::NONE;
        for (times, credit) in &self.in_texts {
            if let Ok(at) = times.binary_search_by_key(&doc, |(doc, _)| *doc)
                && let Some((_, times)) = times.get(at)
            {
                best = best.max(of(*times, *credit));
            }
        }
        if self.by_person.has(doc) {
            best = best.max(BY_PERSON);
        }
        best
    }
}

fn of(times: u32, credit: Share) -> Share {
    strength(usize::try_from(times).unwrap_or(usize::MAX), credit)
}

impl Best {
    /// The first of equal answers stays, as in [`zettel_find::match_title`].
    fn in_title(&mut self, share: Share, words: usize) {
        if share > self.title {
            (self.title, self.words) = (share, words);
        }
    }
}

impl Sum {
    fn add(&mut self, best: Best, weight: f64) {
        self.title += best.title.get() * weight;
        self.text += best.text.get() * weight;
        self.words = self.words.saturating_add(best.words);
        if !(best.title.is_none() && best.text.is_none()) {
            self.present += weight;
        }
    }

    /// `all` is the weight of all terms.
    fn outlook(
        &self,
        all: f64,
        segment: &Segment,
        doc: DocId,
        (look_in, terms): (LookIn, &Terms),
    ) -> Outlook {
        let part = |sum: f64| if all > 0.0 { sum / all } else { 0.0 };
        let named = segment.columns.named(doc).max(terms.terms.len());
        let body = InText {
            answered: part(self.text),
            nearness: Share::NONE,
            verbatim: self.verbatim,
            words: segment.columns.words(doc),
        };
        Outlook {
            title: part(self.title),
            coverage: Share::of(self.words, named),
            body: match look_in {
                LookIn::Everything => Some(body),
                LookIn::Titles => None,
            },
            present: Share::new(part(self.present)),
        }
    }
}
