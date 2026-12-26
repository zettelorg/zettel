//! Asks the judged queries as Ana and compares what is found with what she wants.

use crate::corpus::{Corpus, ana_can_read};
use crate::data::Query;
use crate::score::{Report, rank};

/// How many results a person looks at.
const SHOWN: usize = 20;

#[derive(Debug, Default)]
pub struct Outcome {
    pub report: Report,
    /// Results Ana may not see, by query. Anything but an empty list is a security bug.
    pub leaks: Vec<(String, u32)>,
    /// The queries whose page was not among the first three, with its rank from 0.
    pub misses: Vec<(String, Option<usize>)>,
}

/// `search` gives the numbers of the pages found, the best first, for what was typed so far.
pub fn judge<'q>(
    queries: impl IntoIterator<Item = &'q Query>,
    corpus: &Corpus,
    mut search: impl FnMut(&str) -> Vec<u32>,
) -> Outcome {
    let mut outcome = Outcome::default();
    for query in queries {
        let found = search(&query.text);
        let hidden = found.iter().filter(|number| {
            let page = corpus.page(**number);
            page.workspace != 0 || !ana_can_read(page.list)
        });
        outcome
            .leaks
            .extend(hidden.map(|number| (query.text.clone(), *number)));
        let shown = found.iter().take(SHOWN);
        let ids: Vec<_> = shown.map(|number| corpus.written_id(*number)).collect();
        let rank = rank(query, &ids);
        if rank.is_none_or(|rank| rank >= 3) {
            outcome.misses.push((query.text.clone(), rank));
        }
        outcome.report.add(query, rank);
    }
    outcome
}
