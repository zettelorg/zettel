//! The order of results.

use std::cmp::Ordering;

use crate::body::presence;
use crate::constants::{
    ABOVE, ALL_OF_IT, AS_TYPED, AUTHOR, BODY, DEPTH, DEPTH_MOST, FAVOURITE, LENGTH, MISSING_POWER,
    OTHER_ACCENTS, PRESENT, PROXIMITY, RECENCY, RECENCY_HALF_LIFE, SCORE_STEPS, TITLE,
    TITLE_COVERAGE, TITLE_ORDER, USUAL_WORDS, VERBATIM, VISITS, VISITS_FULL, VISITS_HALF_LIFE,
    WHOLE_TITLE,
};
use crate::evidence::Proof;
use crate::share::Share;
use crate::stage::Certainty;
use crate::tally::Mean;
use crate::terms::Terms;
use crate::termset::TermSet;
use crate::title::TitleMatch;

/// Everything that decides where a page stands among the results of one person.
#[derive(Debug, Clone, PartialEq)]
pub struct Signals {
    pub title: TitleMatch,
    /// `None` where only titles are searched, as in the browser.
    pub body: Option<BodyMatch>,
    /// The terms that the title of a page above has.
    pub place: TermSet,
    pub standing: Standing,
    pub whole: Whole,
    pub accents: Accents,
}

/// How well the text of a page answers a query.
#[derive(Debug, Clone, PartialEq)]
pub struct BodyMatch {
    /// How strong each term is in it, in the order of [`Terms::terms`].
    pub per_term: Vec<Option<Proof>>,
    /// See [`nearness`](crate::nearness()).
    pub nearness: Share,
    /// The longest run of typed words in it, as [`Wording::share`](crate::Wording::share) counts it.
    pub verbatim: Share,
    /// The length of the text.
    pub words: u32,
    /// The terms that one passage of it has, see [`passage`](crate::passage()).
    pub passage: TermSet,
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

/// Whether the name of a page has the typed words with the same accents. A text only decides nothing: it is stored without.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Accents {
    AsTyped,
    Otherwise,
}

/// How much of a query the page was found by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Whole {
    /// Every word, and the title has no other. Nothing comes before that.
    Title,
    /// Every word, each certainly the one that was typed.
    AsTyped,
    /// Every word, but something is only taken for one of them.
    Respelled,
    /// Every word, but in a long text they are far apart.
    Scattered,
    /// Not every word.
    WordMissing,
}

/// Where a page stands. A higher score comes first, and nothing else decides: that it is sure is a part of the score.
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
        self.points.total_cmp(&other.points)
    }
}

/// The only scoring function, for the browser and the server.
#[must_use]
pub fn score(signals: &Signals, terms: &Terms) -> Score {
    let whole = match signals.whole {
        Whole::Title => ALL_OF_IT + WHOLE_TITLE,
        Whole::AsTyped => ALL_OF_IT + AS_TYPED,
        Whole::Respelled => ALL_OF_IT,
        Whole::Scattered | Whole::WordMissing => 0.0,
    };
    let accents = match signals.accents {
        Accents::AsTyped => 0.0,
        Accents::Otherwise => OTHER_ACCENTS,
    };
    Score::new(whole + relevance(signals, terms) + signals.standing.worth() - accents)
}

impl Signals {
    /// The terms that the page is about: in its title, in the title of a page above it, or in one passage of its text.
    pub(crate) fn firm(&self) -> TermSet {
        let mut titles = TermSet::NONE;
        for (at, proof) in self.title.per_term.iter().enumerate() {
            if proof.is_some() {
                titles.insert(at);
            }
        }
        let passage = self
            .body
            .as_ref()
            .map_or(TermSet::NONE, |body| body.passage);
        titles.with(self.place).with(passage)
    }
}

/// How well the page answers the query, whoever asks.
fn relevance(signals: &Signals, terms: &Terms) -> f64 {
    let (title, body) = (&signals.title, signals.body.as_ref());
    let proof = |at: usize| {
        let in_body = body.and_then(|body| body.per_term.get(at));
        let all = title.per_term.get(at).into_iter().chain(in_body);
        all.copied().flatten().reduce(Proof::or)
    };
    let own = |at| proof(at).is_some();
    // What only a page above has is there for sure.
    let presence_of = |at| match proof(at) {
        Some(proof) if !signals.place.has(at) => proof.presence(),
        Some(_) | None => Share::ALL.get(),
    };
    let is_there = |is_there: bool| if is_there { Share::ALL } else { Share::NONE };
    let count = 0..terms.terms.len();
    let above: Vec<Share> = count
        .clone()
        .map(|at| is_there(signals.place.has(at)))
        .collect();
    let mut loose = TermSet::NONE;
    count.filter(|at| own(*at)).for_each(|at| loose.insert(at));
    let firm = signals.firm().among(loose.with(signals.place));
    let shares = |proofs: &[Option<Proof>]| -> Vec<Share> {
        let share = |proof: &Option<Proof>| proof.map_or(Share::NONE, Proof::share);
        proofs.iter().map(share).collect()
    };
    let answered = Answered {
        title: by_rarity(&shares(&title.per_term), terms).get(terms),
        coverage: title.coverage,
        order: title.order,
        above: by_rarity(&above, terms).get(terms),
        body: body.map(|body| InText {
            answered: by_rarity(&shares(&body.per_term), terms).get(terms),
            nearness: body.nearness,
            verbatim: body.verbatim,
            words: body.words,
        }),
        present: presence(firm, loose, terms, presence_of).get(),
    };
    answered.points()
}

/// How well a page answers a query, all terms taken together.
struct Answered {
    title: f64,
    coverage: Share,
    order: Share,
    /// What the pages above it have.
    above: f64,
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
        let points = PRESENT + in_title + in_body + ABOVE * self.above;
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
    /// How much of the query the pages above it have, likewise.
    pub above: f64,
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
        above: outlook.above,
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
