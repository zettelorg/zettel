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
        let mut sight = Sight::new(&docs, terms);
        for (number, term) in terms.terms.iter().enumerate() {
            sight.look_for(view, segment, number, term)?;
        }
        for (doc, places) in sight.on {
            let run = runs.binary_search_by_key(&doc, |(doc, _)| *doc);
            let run = run.ok().and_then(|at| runs.get(at));
            let on = On {
                places,
                before_text: segment.columns.before_text(doc),
                run: run.map(|(_, run)| run.at),
            };
            let seen = on.seen(terms);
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

/// The places of the terms on one page.
struct On {
    /// By the number of the term.
    places: Vec<Vec<u32>>,
    /// The last place of a title, of another name or of a tag. What a page is called stands at its top, and says nothing about
    /// where in the text it is about something.
    before_text: u32,
    /// Where the page says something as it was typed.
    run: Option<u32>,
}

impl On {
    /// The places of a term that are in the text.
    fn in_text(&self, term: usize) -> &[u32] {
        let all = self.places.get(term).map_or(&[][..], Vec::as_slice);
        let first = all.partition_point(|at| *at <= self.before_text);
        all.get(first..).unwrap_or_default()
    }

    /// The places to look at. A common word is on a long page a thousand times, and most of those places are nowhere near
    /// another word. So the term that this page has least often says where to look, whatever other pages have, and of each
    /// other one those places count that are next to what was seen before, and the first few.
    fn seen(mut self, terms: &Terms) -> Vec<Seen> {
        for places in &mut self.places {
            places.sort_unstable();
            places.dedup();
        }
        let mut order: Vec<usize> = (0..self.places.len()).collect();
        order.retain(|term| self.places.get(*term).is_some_and(|all| !all.is_empty()));
        order.sort_by_key(|term| {
            let is_required = terms.terms.get(*term).is_some_and(Term::is_required);
            let times = self.in_text(*term).len();
            (times == 0, !is_required, times)
        });
        let mut seen = Vec::new();
        let mut around: Vec<u32> = self.run.into_iter().collect();
        for (at, term) in order.iter().enumerate() {
            let places = self.in_text(*term);
            let near = if at == 0 {
                self.anchors(*term, &order)
            } else {
                around
                    .iter()
                    .flat_map(|near| next_to(places, *near))
                    .collect()
            };
            let all = self.places.get(*term).into_iter().flatten();
            let first = all.take(FIRST_PLACES);
            let mut chosen: Vec<u32> = near.iter().chain(first).copied().collect();
            chosen.sort_unstable();
            chosen.dedup();
            seen.extend(chosen.into_iter().map(|at| Seen { at, term: *term }));
            let first = places.iter().take(FIRST_PLACES);
            let more = near
                .iter()
                .chain(first)
                .take(PLACES.saturating_sub(around.len()));
            around.extend(more);
            around.sort_unstable();
            around.dedup();
        }
        seen
    }

    /// The places of the first term. If there are too many of them, those that have the others nearest.
    fn anchors(&self, term: usize, order: &[usize]) -> Vec<u32> {
        let mut places = self.in_text(term).to_vec();
        if places.len() > PLACES {
            let others = order.iter().filter(|other| **other != term);
            let others: Vec<&[u32]> = others.map(|other| self.in_text(*other)).collect();
            places.sort_by_cached_key(|at| {
                let far = others.iter().map(|other| {
                    let near = next_to(other, *at).map(|near| near.abs_diff(*at)).min();
                    u64::from(near.unwrap_or(0))
                });
                far.sum::<u64>()
            });
            places.truncate(PLACES);
        }
        places
    }
}

/// The last of these places before another one, and the first from there on.
fn next_to(places: &[u32], at: u32) -> impl Iterator<Item = u32> {
    let after = places.partition_point(|place| *place < at);
    let before = after.checked_sub(1).and_then(|before| places.get(before));
    before.into_iter().chain(places.get(after)).copied()
}

/// Where the terms are on some pages of a segment.
struct Sight<'d> {
    docs: &'d Docs,
    /// Every place of each term, by its number.
    on: HashMap<DocId, Vec<Vec<u32>>>,
}

impl<'d> Sight<'d> {
    fn new(docs: &'d Docs, terms: &Terms) -> Self {
        let nothing = vec![Vec::new(); terms.terms.len()];
        Self {
            docs,
            on: docs.iter().map(|doc| (doc, nothing.clone())).collect(),
        }
    }

    fn add(&mut self, number: usize, doc: DocId, places: impl IntoIterator<Item = u32>) {
        let of_page = self.on.get_mut(&doc);
        if let Some(of_term) = of_page.and_then(|terms| terms.get_mut(number)) {
            of_term.extend(places);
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
                        self.look_for_token(view, segment, number, (docs, &token, end))?;
                    }
                }
                Stored::All(words) => {
                    // One of the words alone is nothing of the term. Which pages have all of them is asked
                    // where their strength is asked, so that the two cannot say different things.
                    let times = view.times(segment, Part::Text, form, inside(term))?;
                    let mut with_all = segment.docs_of(&times);
                    with_all.keep(docs);
                    for word in words {
                        self.look_for_token(
                            view,
                            segment,
                            number,
                            (&with_all, &word.text, word.end),
                        )?;
                    }
                }
                Stored::Phrase(words) => {
                    let places = view.sequences(segment, Part::Text, words)?;
                    let places = places.iter().filter(|(doc, _)| docs.has(*doc));
                    places.for_each(|(doc, at)| self.add(number, *doc, [*at]));
                }
            }
        }
        Ok(())
    }

    /// Finds where a token stands on those of `docs`.
    fn look_for_token(
        &mut self,
        view: &ReadableView,
        segment: &Segment,
        number: usize,
        (docs, token, end): (&Docs, &str, WordEnd),
    ) -> tantivy::Result<()> {
        let tokens = match end {
            WordEnd::Whole => Arc::from([token.to_owned()]),
            WordEnd::Open => view.beginning_with(token)?,
        };
        for token in tokens.iter() {
            segment.each_places(Part::Text, token, WordEnd::Whole, docs, |mut places| {
                for doc in docs.iter() {
                    self.add(number, doc, places.on(doc)?.iter().copied());
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}
