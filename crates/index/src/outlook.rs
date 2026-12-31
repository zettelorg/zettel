//! What is to be expected of each page, from what the index knows of it.

use std::ops::Range;

use tantivy::DocId;
use zettel_find::constants::BY_PERSON;
use zettel_find::{Evidence, InText, Mean, Outlook, Proof, Share, Tally, Term, Terms};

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
    /// The title of a page above has it.
    is_above: bool,
}

/// The answers of one page to all terms.
#[derive(Debug, Clone, Copy, Default)]
struct Sum {
    title: Tally,
    text: Mean,
    /// What the pages above it have.
    above: Mean,
    present: Mean,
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
                visit(doc, sum.outlook(segment, doc, (answers.look_in, terms)));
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
        for (number, (answers, term)) in (1..).zip(self.terms.iter().zip(&terms.terms)) {
            best.fill(Best::default());
            answers.best(range, &mut best);
            for (sum, best) in sums.iter_mut().zip(&best) {
                sum.add(number, term, *best);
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
    pub(crate) fn strengths(&self, doc: DocId) -> Vec<Option<Proof>> {
        self.terms.iter().map(|term| term.strength(doc)).collect()
    }
}

impl TermAnswers {
    /// Finds the best answers of the pages in `range`.
    fn best(&self, range: &Range<DocId>, best: &mut [Best]) {
        for (doc, proof) in within(&self.words, range) {
            on(best, range, *doc, |best| best.in_title(proof.share(), 1));
        }
        for (times, proof, words) in &self.in_titles {
            for (doc, _) in within(times, range) {
                on(best, range, *doc, |best| {
                    best.in_title(proof.share(), *words)
                });
            }
        }
        for in_texts in &self.in_texts {
            in_texts.each(within(&in_texts.all, range), |doc, proof| {
                on(best, range, doc, |best| {
                    best.text = best.text.max(proof.share())
                });
            });
        }
        let by_person = self.by_person.iter_from(range.start);
        for doc in by_person.take_while(|doc| *doc < range.end) {
            on(best, range, doc, |best| {
                best.text = best.text.max(BY_PERSON)
            });
        }
        let above = self.above.iter_from(range.start);
        for doc in above.take_while(|doc| *doc < range.end) {
            on(best, range, doc, |best| best.is_above = true);
        }
    }

    /// How strong the term is in the text of a page.
    fn strength(&self, doc: DocId) -> Option<Proof> {
        let by_person = self.by_person.has(doc);
        let by_person = by_person.then(|| Proof::new(Evidence::Whole, BY_PERSON));
        let in_texts = self.in_texts.iter().filter_map(|in_texts| in_texts.on(doc));
        in_texts.chain(by_person).reduce(Proof::or)
    }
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
    fn add(&mut self, number: usize, term: &Term, best: Best) {
        self.title.add(number, term, (best.title, best.words));
        self.text.add(best.text.get(), term);
        let is_own = !(best.title.is_none() && best.text.is_none());
        if is_own || best.is_above {
            self.present.add(Share::ALL.get(), term);
        }
        if best.is_above {
            self.above.add(Share::ALL.get(), term);
        }
    }

    fn outlook(
        &self,
        segment: &Segment,
        doc: DocId,
        (look_in, terms): (LookIn, &Terms),
    ) -> Outlook {
        let body = InText {
            answered: self.text.get(terms),
            nearness: Share::NONE,
            verbatim: self.verbatim,
            words: segment.columns.words(doc),
        };
        let body = match look_in {
            LookIn::Everything | LookIn::AllButComments => Some(body),
            LookIn::Titles => None,
        };
        let present = self.present.of_required(terms);
        let named = segment.columns.named(doc);
        self.title
            .outlook(terms, named, (self.above, body), present)
    }
}
