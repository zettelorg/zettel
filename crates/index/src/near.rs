//! How near the words stand to each other. That takes longer to find out, so it is done for a few pages.

use std::collections::HashMap;
use std::sync::Arc;

use tantivy::DocId;
use zettel_find::constants::PLACES;
use zettel_find::{Seen, Share, Term, TermSet, Terms, WordEnd, nearness, passage, presence};

use crate::answers::{Answers, inside};
use crate::docs::Docs;
use crate::forms::{Stored, stored};
use crate::matches::Expected;
use crate::segment::{Part, Segment};
use crate::view::ReadableView;

/// How the words of a page stand to each other.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Near {
    pub(crate) nearness: Share,
    /// See [`passage`].
    pub(crate) passage: TermSet,
    /// How much of the query the page has, now that this is known.
    pub(crate) present: Share,
}

/// How near the terms are on each of `pages`, by segment and page.
pub(crate) fn all_nearness(
    view: &ReadableView,
    terms: &Terms,
    (pages, answers): (&[Expected], &[Answers]),
) -> tantivy::Result<HashMap<(usize, DocId), Near>> {
    let mut near = HashMap::new();
    for segment in &view.segments {
        let mut docs = segment.no_docs();
        let is_here = |page: &&Expected| page.segment == segment.number;
        let here = pages.iter().filter(is_here);
        let with_text = here.filter(|page| page.outlook.body.is_some());
        with_text.for_each(|page| docs.insert(page.doc));
        let mut sight = Sight::new(&docs);
        for (number, term) in terms.terms.iter().enumerate() {
            sight.look_for(view, segment, number, term)?;
        }
        let answers = answers.get(segment.number);
        for (doc, seen) in sight.on {
            let mut loose = TermSet::NONE;
            seen.iter().for_each(|seen| loose.insert(seen.term));
            let passage = passage(seen.clone(), segment.columns.words(doc), terms);
            let elsewhere = answers.map_or(TermSet::NONE, |answers| answers.outside_text(doc));
            let found = Near {
                nearness: nearness(seen, terms),
                passage: passage.with(by_person(answers, doc)),
                // What stands for a term is looked at once the page is read.
                present: presence(passage.with(elsewhere), loose, terms, |_| 1.0),
            };
            near.insert((segment.number, doc), found);
        }
    }
    Ok(near)
}

/// The terms that are the name of whoever made a page. They stand nowhere in it.
fn by_person(answers: Option<&Answers>, doc: DocId) -> TermSet {
    let mut found = TermSet::NONE;
    let terms = answers.into_iter().flat_map(|answers| &answers.terms);
    for (number, term) in terms.enumerate() {
        if term.by_person.has(doc) {
            found.insert(number);
        }
    }
    found
}

/// Where the terms are seen on some pages of a segment.
struct Sight<'d> {
    docs: &'d Docs,
    on: HashMap<DocId, Vec<Seen>>,
}

impl<'d> Sight<'d> {
    fn new(docs: &'d Docs) -> Self {
        let on = docs.iter().map(|doc| (doc, Vec::new()));
        Self {
            docs,
            on: on.collect(),
        }
    }

    fn look_for(
        &mut self,
        view: &ReadableView,
        segment: &Segment,
        number: usize,
        term: &Term,
    ) -> tantivy::Result<()> {
        let docs = self.docs;
        for alternative in &term.alternatives {
            let form = &alternative.form;
            match stored(form, inside(term)) {
                Stored::Any(tokens) => {
                    for (token, end) in tokens {
                        self.look_for_token(view, segment, number, docs, &token, end)?;
                    }
                }
                Stored::All(words) => {
                    // One of the words alone is nothing of the term. Which pages have all of them is asked
                    // where their strength is asked, so that the two cannot say different things.
                    let times = view.times(segment, Part::Text, form, inside(term))?;
                    let mut with_all = segment.docs_of(&times);
                    with_all.keep(docs);
                    for word in words {
                        let (text, end) = (&word.text, word.end);
                        self.look_for_token(view, segment, number, &with_all, text, end)?;
                    }
                }
                Stored::Phrase(words) => {
                    let places = view.sequences(segment, Part::Text, words)?;
                    let of_pages = places.chunk_by(|a, b| a.0 == b.0);
                    let first = of_pages.flat_map(|places| places.iter().take(PLACES));
                    first.for_each(|(doc, at)| self.see(*doc, *at, number));
                }
            }
        }
        Ok(())
    }

    /// Sees where a token stands on those of `docs`, as a place of the term with that number.
    fn look_for_token(
        &mut self,
        view: &ReadableView,
        segment: &Segment,
        number: usize,
        docs: &Docs,
        token: &str,
        end: WordEnd,
    ) -> tantivy::Result<()> {
        let tokens = match end {
            WordEnd::Whole => Arc::from([token.to_owned()]),
            WordEnd::Open => view.beginning_with(token)?,
        };
        for token in tokens.iter() {
            segment.each_places(Part::Text, token, WordEnd::Whole, docs, |mut places| {
                for doc in docs.iter() {
                    for at in places.on(doc)?.iter().take(PLACES) {
                        self.see(doc, *at, number);
                    }
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    fn see(&mut self, doc: DocId, at: u32, term: usize) {
        if let Some(seen) = self.on.get_mut(&doc) {
            seen.push(Seen { at, term });
        }
    }
}
