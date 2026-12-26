//! The order of results.

use std::cmp::Ordering;

use crate::constants::{
    AUTHOR, BODY, DEPTH, DEPTH_MOST, FAVOURITE, LENGTH, MISSING_POWER, PROXIMITY, RECENCY,
    RECENCY_HALF_LIFE, SCORE_STEPS, TITLE, TITLE_COVERAGE, TITLE_ORDER, USUAL_WORDS, VERBATIM,
    VISITS, VISITS_FULL, VISITS_HALF_LIFE, WHOLE, WHOLE_RESPELLED, WHOLE_TITLE,
};
use crate::share::Share;
use crate::stage::Certainty;
use crate::tally::Mean;
use crate::terms::Terms;
use crate::title::TitleMatch;

/// Everything that decides where a page stands among the results of one person.
#[derive(Debug, Clone, PartialEq)]
pub struct Signals {
    pub title: TitleMatch,
    /// `None` where only titles are searched, as in the browser.
    pub body: Option<BodyMatch>,
    pub standing: Standing,
    pub whole: Whole,
}

/// How well the text of a page answers a query.
#[derive(Debug, Clone, PartialEq)]
pub struct BodyMatch {
    /// The strength of each term, in the order of [`Terms::terms`].
    pub per_term: Vec<Share>,
    /// The number of terms over the length of the shortest stretch that has them all.
    pub nearness: Share,
    /// The longest run of typed words in it, as [`Wording::share`](crate::Wording::share) counts it.
    pub verbatim: Share,
    /// The length of the text.
    pub words: u32,
}

/// What a page has going for it whatever is searched for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Standing {
    /// Since the last edit of the title or the text.
    pub age: Days,
    /// Of the person who searches. Nobody else's are ever read.
    pub visits: Option<Visits>,
    pub favourite: Favourite,
    pub author: Authorship,
    /// Levels between the page and the top of its space.
    pub depth: u8,
}

/// A length of time, never negative.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Default)]
pub struct Days(f64);

/// How often and how lately somebody opened a page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Visits {
    /// The number of visits, each halved for every 30 days between it and the last one.
    score: f64,
    since: Days,
}

/// Whether the person who searches marked the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Favourite {
    Yes,
    No,
}

/// Who made the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Authorship {
    /// The person who searches.
    Own,
    Other,
    /// The browser does not know it.
    Unknown,
}

/// How much of a query the page was found by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Whole {
    /// Every word, and the title has no other. Nothing comes before that.
    Title,
    /// Every word as typed.
    AsTyped,
    /// Every word, but some in another spelling, or read on another keyboard layout.
    Respelled,
    /// Not every word.
    WordMissing,
}

/// Where a page stands. A higher score comes first.
///
/// It is rounded far below any difference that matters, because logarithms differ in their last
/// digits between a browser and a server.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Score {
    certainty: Certainty,
    points: f64,
}

impl Days {
    /// Anything below nothing counts as nothing: the clock of a browser may be behind.
    #[must_use]
    pub const fn new(days: f64) -> Self {
        Self(if days > 0.0 { days } else { 0.0 })
    }

    /// What is left of something that is halved every `half_life` days.
    fn left(self, half_life: f64) -> f64 {
        (-self.0 / half_life).exp2()
    }
}

impl Visits {
    /// `score` as it was at the last visit.
    #[must_use]
    pub const fn new(score: f64, since: Days) -> Self {
        Self { score, since }
    }

    /// The score as it is now, after it was halved for the time since the last visit too, in
    /// thousandths. That is how the server tells the browser.
    #[must_use]
    pub fn as_of_now(thousandths: u32, since: Days) -> Self {
        let left = since.left(VISITS_HALF_LIFE).max(f64::MIN_POSITIVE);
        Self::new(f64::from(thousandths) / f64::from(1_000_u32) / left, since)
    }

    fn weight(self) -> f64 {
        let often = self.score.max(0.0).ln_1p() / VISITS_FULL.ln_1p();
        often.min(1.0) * self.since.left(VISITS_HALF_LIFE)
    }
}

impl Standing {
    /// What it adds to the score of the page.
    #[must_use]
    pub fn worth(self) -> f64 {
        let visits = self.visits.map_or(0.0, Visits::weight);
        let favourite = match self.favourite {
            Favourite::Yes => FAVOURITE,
            Favourite::No => 0.0,
        };
        let author = match self.author {
            Authorship::Own => AUTHOR,
            Authorship::Other | Authorship::Unknown => 0.0,
        };
        RECENCY * self.age.left(RECENCY_HALF_LIFE) + VISITS * visits + favourite + author
            - DEPTH * f64::from(self.depth.min(DEPTH_MOST))
    }
}

impl Score {
    fn new(value: f64) -> Self {
        Self {
            certainty: Certainty::Complete,
            points: (value * SCORE_STEPS).round() / SCORE_STEPS,
        }
    }

    #[must_use]
    pub const fn get(self) -> f64 {
        self.points
    }

    /// Whether the page has all that was typed.
    #[must_use]
    pub const fn certainty(self) -> Certainty {
        self.certainty
    }

    pub(crate) const fn with(self, certainty: Certainty) -> Self {
        Self { certainty, ..self }
    }
}

impl Eq for Score {}

impl PartialOrd for Score {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Score {
    fn cmp(&self, other: &Self) -> Ordering {
        let is_surer = other.certainty.cmp(&self.certainty);
        is_surer.then(self.points.total_cmp(&other.points))
    }
}

/// The only scoring function, for the browser and the server.
#[must_use]
pub fn score(signals: &Signals, terms: &Terms) -> Score {
    let whole = match signals.whole {
        Whole::Title => WHOLE_TITLE,
        Whole::AsTyped => WHOLE,
        Whole::Respelled => WHOLE_RESPELLED,
        Whole::WordMissing => 0.0,
    };
    Score::new(whole + relevance(signals, terms) + signals.standing.worth())
}

/// How well the page answers the query, whoever asks.
fn relevance(signals: &Signals, terms: &Terms) -> f64 {
    let (title, body) = (&signals.title, signals.body.as_ref());
    let has = |shares: &[Share], at: usize| shares.get(at).is_some_and(|share| !share.is_none());
    let present: Vec<Share> = (0..terms.terms.len())
        .map(|at| {
            let in_body = body.is_some_and(|body| has(&body.per_term, at));
            if in_body || has(&title.per_term, at) {
                Share::ALL
            } else {
                Share::NONE
            }
        })
        .collect();
    let answered = Answered {
        title: by_rarity(&title.per_term, terms).get(terms),
        coverage: title.coverage,
        order: title.order,
        body: body.map(|body| InText {
            answered: by_rarity(&body.per_term, terms).get(terms),
            nearness: body.nearness,
            verbatim: body.verbatim,
            words: body.words,
        }),
        present: by_rarity(&present, terms).of_required(terms).get(),
    };
    answered.points()
}

/// How well a page answers a query, all terms taken together.
struct Answered {
    title: f64,
    coverage: Share,
    order: Share,
    body: Option<InText>,
    /// How much of the query it has at all.
    present: f64,
}

/// How well the text of a page answers a query, all terms taken together.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InText {
    /// The strength of the terms, as [`Mean`] has it.
    pub answered: f64,
    /// See [`BodyMatch::nearness`].
    pub nearness: Share,
    /// See [`BodyMatch::verbatim`].
    pub verbatim: Share,
    /// The length of the text.
    pub words: u32,
}

impl Answered {
    fn points(&self) -> f64 {
        let in_title = self.title
            * (TITLE + TITLE_COVERAGE * self.coverage.get() + TITLE_ORDER * self.order.get());
        let in_body = self.body.map_or(0.0, |body| {
            let length = 1.0 + LENGTH * (f64::from(body.words) / USUAL_WORDS).ln_1p();
            BODY * body.answered / length
                + PROXIMITY * body.nearness.get()
                + VERBATIM * body.verbatim.get()
        });
        let points = in_title + in_body;
        // Most pages have all of it, and a power takes longer than the rest.
        if self.present < 1.0 {
            points * self.present.powf(MISSING_POWER)
        } else {
            points
        }
    }
}

/// What is known of a page before its title is read, to tell which ones to read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outlook {
    /// How well its names answer the terms, as [`Mean`] has it.
    pub title: f64,
    /// About how much of its title is part of an answer.
    pub coverage: Share,
    pub body: Option<InText>,
    /// How much of the query it has at all, by rarity.
    pub present: Share,
}

/// About the score of such a page. `worth` is that of its [`Standing`].
#[must_use]
pub fn estimate(outlook: &Outlook, worth: f64) -> Score {
    let answered = Answered {
        title: outlook.title,
        coverage: outlook.coverage,
        order: Share::NONE,
        body: outlook.body,
        present: outlook.present.get(),
    };
    Score::new(answered.points() + worth)
}

fn by_rarity(shares: &[Share], terms: &Terms) -> Mean {
    let mut mean = Mean::default();
    for (share, term) in shares.iter().zip(&terms.terms) {
        mean.add(share.get(), term);
    }
    mean
}

#[cfg(test)]
#[path = "score_tests.rs"]
mod tests;
