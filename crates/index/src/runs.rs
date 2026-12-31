//! Pages that have the typed words side by side, common ones too. No score shows them beforehand, because
//! each of the words is on very many pages.

use tantivy::DocId;
use zettel_find::constants::{SHORTEST_PART, VERBATIM_LEAST};
use zettel_find::{Pattern, Share, WordEnd, Wording};

use crate::docs::Docs;
use crate::places::Places;
use crate::segment::{Part, Segment};
use crate::view::ReadableView;

/// A run of typed words that a page has, up to some word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Run {
    /// Where the last word of the query would be, if all went on like this.
    end: u32,
    /// Its first word among those of the query.
    first: usize,
}

/// The best run of a page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Verbatim {
    pub(crate) share: Share,
    /// Where its last word is.
    pub(crate) at: u32,
}

impl Verbatim {
    const NONE: Self = Self {
        share: Share::NONE,
        at: 0,
    };

    /// The better of two, the first of equal ones.
    fn or(self, other: Self) -> Self {
        if other.share > self.share {
            other
        } else {
            self
        }
    }
}

/// The pages among `docs` that have a run of words that is worth something, in order, with the best of each.
pub(crate) fn runs(
    view: &ReadableView,
    segment: &Segment,
    wording: &Wording,
    docs: &Docs,
) -> tantivy::Result<Vec<(DocId, Verbatim)>> {
    let words = wording.words();
    let mut with = Vec::new();
    for Pattern { text, .. } in words {
        let mut has = segment.no_docs();
        let times = view.token_times(segment, Part::Text, text, WordEnd::Whole)?;
        times.iter().for_each(|(doc, _)| has.insert(*doc));
        has.keep(docs);
        with.push(has);
    }
    let last = words.last().filter(|last| goes_on(last));
    let mut places = Vec::new();
    for (word, has) in words.iter().zip(&with) {
        let mut found = None;
        segment.each_places(Part::Text, &word.text, WordEnd::Whole, has, |places| {
            found = Some(places);
            Ok(())
        })?;
        places.push(found);
    }

    let mut found = Vec::new();
    let mut reader = Reader::default();
    let mut unfinished = Unfinished::default();
    for doc in with_enough(segment, &with, last.is_some()).iter() {
        found.push((doc, reader.read(doc, wording, &with, &mut places)?));
        if last.is_some() {
            unfinished.add(segment, (doc, &reader.before_last), words.len());
        }
    }
    if let Some(last) = last {
        unfinished.finish(segment, wording, last, &mut found)?;
    }
    found.retain(|(_, best): &(DocId, Verbatim)| !best.share.is_none());
    Ok(found)
}

/// Shorter beginnings begin too many words.
fn goes_on(last: &Pattern) -> bool {
    last.end == WordEnd::Open && last.text.chars().nth(SHORTEST_PART - 1).is_some()
}

/// The pages that have enough neighbours among the words for a run, wherever they are. If the last word
/// may go on, one less is enough at the end.
fn with_enough(segment: &Segment, with: &[Docs], goes_on: bool) -> Docs {
    let mut enough = segment.no_docs();
    let ends = with.len().saturating_sub(VERBATIM_LEAST - 1)..with.len();
    let before_last = ends.start..with.len().saturating_sub(1);
    let last = goes_on.then(|| with.get(before_last)).flatten();
    for neighbours in with.windows(VERBATIM_LEAST).chain(last) {
        if let [first, rest @ ..] = neighbours {
            let mut all = first.clone();
            rest.iter().for_each(|docs| all.keep(docs));
            enough.join(&all);
        }
    }
    enough
}

/// Reads one page after the other. A page of common words has hundreds of places, so nothing is made anew
/// for each.
#[derive(Debug, Default)]
struct Reader {
    /// The runs up to the word that was read last, in order.
    runs: Vec<Run>,
    next: Vec<Run>,
    /// The runs that end just before the last word.
    before_last: Vec<Run>,
}

impl Reader {
    /// The best run on a page.
    fn read(
        &mut self,
        doc: DocId,
        wording: &Wording,
        with: &[Docs],
        places: &mut [Option<Places<'_>>],
    ) -> tantivy::Result<Verbatim> {
        let count = places.len();
        let mut best = Verbatim::NONE;
        self.runs.clear();
        self.before_last.clear();
        for (at, (places, has)) in places.iter_mut().zip(with).enumerate() {
            let left = u32::try_from(count - 1 - at).unwrap_or(u32::MAX);
            let here = places.as_mut().filter(|_| has.has(doc));
            let here = here.map_or(Ok(&[][..]), |places| places.on(doc))?;
            self.go_on(at, left, here);
            if left == 1 {
                self.before_last.clone_from(&self.runs);
            }
            let mut longest = 0;
            for run in &self.runs {
                longest = longest.max(at + 1 - run.first);
                best = best.or(Verbatim {
                    share: wording.share(run.first..at + 1),
                    at: run.end.saturating_sub(left),
                });
            }
            if longest + count - 1 - at < VERBATIM_LEAST {
                // Whatever follows is too short.
                break;
            }
        }
        Ok(best)
    }

    /// Takes the places of word number `at`, which has `left` words after it.
    fn go_on(&mut self, at: usize, left: u32, places: &[u32]) {
        self.next.clear();
        let mut before = self.runs.iter().peekable();
        for place in places {
            let end = place.saturating_add(left);
            while before.next_if(|run| run.end < end).is_some() {}
            let first = before.next_if(|run| run.end == end);
            let first = first.map_or(at, |run| run.first);
            self.next.push(Run { end, first });
        }
        std::mem::swap(&mut self.runs, &mut self.next);
    }
}

/// Runs that an unfinished last word may make longer.
#[derive(Debug, Default)]
struct Unfinished {
    docs: Option<Docs>,
    runs: Vec<(DocId, Run)>,
}

impl Unfinished {
    fn add(&mut self, segment: &Segment, (doc, runs): (DocId, &[Run]), count: usize) {
        // One word more makes no run of a single one.
        let mut long = runs
            .iter()
            .filter(|run| run.first + VERBATIM_LEAST <= count)
            .peekable();
        if long.peek().is_some() {
            self.docs
                .get_or_insert_with(|| segment.no_docs())
                .insert(doc);
            self.runs.extend(long.map(|run| (doc, *run)));
        }
    }

    /// Raises the share of the pages that have a word there that begins like the last one.
    fn finish(
        &self,
        segment: &Segment,
        wording: &Wording,
        last: &Pattern,
        found: &mut [(DocId, Verbatim)],
    ) -> tantivy::Result<()> {
        let Some(docs) = &self.docs else {
            return Ok(());
        };
        let count = wording.words().len();
        segment.each_places(Part::Text, &last.text, WordEnd::Open, docs, |places| {
            places.each(docs, |doc, places| {
                let mut best = Verbatim::NONE;
                for place in places {
                    let run = self
                        .runs
                        .binary_search_by_key(&(doc, *place), |(doc, run)| (*doc, run.end));
                    if let Some((_, run)) = run.ok().and_then(|at| self.runs.get(at)) {
                        best = best.or(Verbatim {
                            share: wording.share(run.first..count),
                            at: *place,
                        });
                    }
                }
                let at = found.binary_search_by_key(&doc, |(doc, _)| *doc);
                if let Some((_, known)) = at.ok().and_then(|at| found.get_mut(at)) {
                    *known = known.or(best);
                }
            })
        })
    }
}
