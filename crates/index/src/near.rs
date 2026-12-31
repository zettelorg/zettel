//! How near the words stand to each other. That takes longer to find out, so it is done for a few pages.

use std::collections::HashMap;
use std::sync::Arc;

use tantivy::DocId;
use zettel_find::constants::{FIRST_PLACES, PASSAGE, PLACES};
use zettel_find::{
    Seen, Share, Step, Stretch, Term, TermSet, Terms, WordEnd, nearness, passage, presence,
};

use crate::answers::{Answers, inside};
use crate::docs::Docs;
use crate::forms::{Stored, stored};
use crate::matches::Expected;
use crate::runs::Verbatim;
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
    step: &Step,
    (pages, answers): (&[Expected], &[Answers]),
) -> tantivy::Result<HashMap<(usize, DocId), Near>> {
    let terms = &step.terms;
    let typed = step.wording.as_ref().map_or(0, |it| it.words().len());
    // What was typed stands together if a page has all of it, however long it is.
    let together = PASSAGE.max(u32::try_from(typed).unwrap_or(u32::MAX));
    let mut near = HashMap::new();
    for segment in &view.segments {
        let mut docs = segment.no_docs();
        let is_here = |page: &&Expected| page.segment == segment.number;
        let here = pages.iter().filter(is_here);
        let with_text = here.filter(|page| page.outlook.body.is_some());
        with_text.for_each(|page| docs.insert(page.doc));
        let answers = answers.get(segment.number);
        let runs = answers.map_or(&[][..], |answers| &answers.runs);
        let mut sight = Sight::new(&docs, runs);
        for (number, term) in by_rarity(terms) {
            sight.look_for(view, segment, number, term)?;
        }
        for (doc, On { seen, .. }) in sight.on {
            let mut loose = TermSet::NONE;
            seen.iter().for_each(|seen| loose.insert(seen.term));
            let length = segment.columns.words(doc);
            let of = Stretch {
                words: length,
                together,
                everywhere: answers.map_or(TermSet::NONE, |it| it.about(doc)),
            };
            let passage = passage(seen.clone(), of, terms);
            let elsewhere = answers.map_or(TermSet::NONE, |answers| answers.outside_text(doc));
            let found = Near {
                nearness: nearness(seen, terms),
                passage,
                // What stands for a term is looked at once the page is read.
                present: presence(passage.with(elsewhere), loose, terms, |_| 1.0),
            };
            near.insert((segment.number, doc), found);
        }
    }
    Ok(near)
}

/// The terms that a page has to have first, the rarest before the others, each with its number.
fn by_rarity(terms: &Terms) -> Vec<(usize, &Term)> {
    let mut all: Vec<_> = terms.terms.iter().enumerate().collect();
    all.sort_by(|(_, one), (_, other)| {
        let rarity = other.rarity.get().total_cmp(&one.rarity.get());
        other.is_required().cmp(&one.is_required()).then(rarity)
    });
    all
}

/// Where the terms are seen on some pages of a segment.
struct Sight<'d> {
    docs: &'d Docs,
    on: HashMap<DocId, On>,
    /// Every place of the term that is looked for now.
    here: HashMap<DocId, Vec<u32>>,
}

/// What was seen on one page.
#[derive(Debug, Default)]
struct On {
    seen: Vec<Seen>,
    /// Where the rarest of the terms is, in order, and where the page says something as it was typed.
    around: Vec<u32>,
}

impl On {
    /// Sees a term at some of its places. A common word is on a long page a thousand times, and most of those places are
    /// nowhere near a rarer one: so of all but the rarest those places count that are next to it, and the first few.
    fn see(&mut self, term: usize, mut places: Vec<u32>) {
        places.sort_unstable();
        places.dedup();
        let is_rarest = self.seen.is_empty();
        let first = places
            .iter()
            .take(if is_rarest { PLACES } else { FIRST_PLACES });
        let mut chosen: Vec<u32> = first.copied().collect();
        for near in &self.around {
            let after = places.partition_point(|at| at < near);
            chosen.extend(places.get(after));
            chosen.extend(after.checked_sub(1).and_then(|before| places.get(before)));
        }
        chosen.sort_unstable();
        chosen.dedup();
        if is_rarest {
            self.around.extend(&chosen);
            self.around.sort_unstable();
        }
        self.seen
            .extend(chosen.into_iter().map(|at| Seen { at, term }));
    }
}

impl<'d> Sight<'d> {
    fn new(docs: &'d Docs, runs: &[(DocId, Verbatim)]) -> Self {
        let on = docs.iter().map(|doc| {
            let run = runs.binary_search_by_key(&doc, |(doc, _)| *doc);
            let run = run.ok().and_then(|at| runs.get(at));
            let around = run.map(|(_, run)| run.at).into_iter().collect();
            let seen = Vec::new();
            (doc, On { seen, around })
        });
        Self {
            docs,
            on: on.collect(),
            here: HashMap::new(),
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
                        self.look_for_token(view, segment, docs, (&token, end))?;
                    }
                }
                Stored::All(words) => {
                    // One of the words alone is nothing of the term. Which pages have all of them is asked
                    // where their strength is asked, so that the two cannot say different things.
                    let times = view.times(segment, Part::Text, form, inside(term))?;
                    let mut with_all = segment.docs_of(&times);
                    with_all.keep(docs);
                    for word in words {
                        self.look_for_token(view, segment, &with_all, (&word.text, word.end))?;
                    }
                }
                Stored::Phrase(words) => {
                    let places = view.sequences(segment, Part::Text, words)?;
                    let places = places.iter().filter(|(doc, _)| docs.has(*doc));
                    places.for_each(|(doc, at)| self.here.entry(*doc).or_default().push(*at));
                }
            }
        }
        for (doc, places) in self.here.drain() {
            if let Some(on) = self.on.get_mut(&doc) {
                on.see(number, places);
            }
        }
        Ok(())
    }

    /// Finds where a token stands on those of `docs`.
    fn look_for_token(
        &mut self,
        view: &ReadableView,
        segment: &Segment,
        docs: &Docs,
        (token, end): (&str, WordEnd),
    ) -> tantivy::Result<()> {
        let tokens = match end {
            WordEnd::Whole => Arc::from([token.to_owned()]),
            WordEnd::Open => view.beginning_with(token)?,
        };
        for token in tokens.iter() {
            segment.each_places(Part::Text, token, WordEnd::Whole, docs, |mut places| {
                for doc in docs.iter() {
                    let places = places.on(doc)?;
                    if !places.is_empty() {
                        self.here.entry(doc).or_default().extend(places);
                    }
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}
