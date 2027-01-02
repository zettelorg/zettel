//! Finds out whether a model of somebody else is of use for search by meaning, before any page goes there. It gets made-up
//! text alone.
//!
//! 1. How many numbers it gives for a text.
//! 2. How long a text it reads to its end. Many leave out the rest and do not say so: then two texts that differ at the end
//!    alone get the same numbers.
//! 3. With which words in front of a text it finds the most, if its name does not say what it wants.
//! 4. How near is near ([`ruler`](zettel_meaning::ruler)), or that it tells nothing apart. Whether it knows other languages than English as well.
//! 5. What it makes of a fixed text, by which another model under the same name is noticed later.
//!
//! If one search could not compare all pages of this server with so many numbers, it is tried with fewer as well.
//!
//! It runs in the background: a model at home may have to be loaded first. What came of the last one is kept in memory only.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zettel_api::{AiConnectionId, AiModelName, MeaningTrialId};
use zettel_db::assistant::StoredConnection;
use zettel_db::in_time;
use zettel_db::meaning::{PageReader, TriedModel};
use zettel_meaning::ruler::NoThreshold;
use zettel_meaning::{NoDirection, Size};

use super::remote::Stuck;
use super::trying::{Looked, Model};
use super::{Meaning, sample};

/// What an admin of the server wants to try.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wish {
    pub model: AiModelName,
    /// `None` leaves it to the model.
    pub size: Option<Size>,
    /// What stands in front of a question and of a page. `None`: what is known of this model, or nothing.
    pub before_question: Option<String>,
    pub before_page: Option<String>,
}

/// Where the words in front of a text come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Words {
    /// The name of the model says what it wants.
    Known,
    /// Somebody has entered them.
    Entered,
    /// Nobody knows this model. It was tried without any, and with those of each known one, and these have found the most.
    Tried,
}

/// A model that is of use, asked for so many numbers.
#[derive(Debug, Clone, PartialEq)]
pub struct Fit {
    /// Whoever says yes says it to this one.
    pub id: MeaningTrialId,
    pub tried: TriedModel,
    /// So many of the [`ENGLISH`](zettel_meaning::ruler::Judgement::ENGLISH) questions have found their page.
    pub right: usize,
    /// So many of the [`UNANSWERED`](zettel_meaning::ruler::Judgement::UNANSWERED) that no page answers have shown one all the same.
    pub wrong: usize,
    /// The same of the [`FOREIGN`](zettel_meaning::ruler::Judgement::FOREIGN) in other languages.
    pub wrong_elsewhere: usize,
    pub words: Words,
    /// How long it takes for a piece of a page.
    pub for_a_piece: Duration,
}

/// What a trial has found.
#[derive(Debug, Clone, PartialEq)]
pub struct Fits {
    /// With as many numbers as somebody has asked for, or as it gives by itself.
    pub fit: Fit,
    /// The same with fewer, if it can be asked for that, and with the first no search would compare all pages of this server.
    pub fewer: Option<Fit>,
}

impl Fits {
    /// The one that somebody has seen.
    pub(super) fn of(&self, id: MeaningTrialId) -> Option<&Fit> {
        let mut both = std::iter::once(&self.fit).chain(&self.fewer);
        both.find(|fit| fit.id == id)
    }
}

/// Why a model is of no use.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Unfit {
    #[error(transparent)]
    Stuck(#[from] Stuck),
    /// It gives so many numbers.
    #[error("the model gives {0} numbers for a text, which is no size that is understood here")]
    Size(usize),
    /// It was asked for another count, and gives so many all the same.
    #[error("the model gives {0} numbers for a text, whatever it is asked for")]
    OtherSize(usize),
    #[error("the model leaves out the end of a text of a few lines")]
    ReadsTooLittle,
    #[error("the numbers of the model mean nothing")]
    NoDirection,
    #[error(transparent)]
    TellsNothingApart(#[from] NoThreshold),
}

impl From<NoDirection> for Unfit {
    fn from(NoDirection: NoDirection) -> Self {
        Self::NoDirection
    }
}

/// How the last trial stands.
#[derive(Debug, Clone, Default)]
pub enum Trial {
    #[default]
    Never,
    Running(Arc<(StoredConnection, Wish)>),
    Done(Arc<Outcome>),
}

/// What came of it.
#[derive(Debug)]
pub struct Outcome {
    /// As it was when the trial was asked for.
    pub connection: StoredConnection,
    pub wish: Wish,
    pub result: Result<Fits, Unfit>,
}

/// One for the whole server: whoever begins another one ends the one before.
#[derive(Debug, Default)]
pub(super) struct Trials {
    last: Mutex<Last>,
}

#[derive(Debug, Default)]
struct Last {
    trial: Trial,
    /// Ends it if it is running.
    end: CancellationToken,
}

impl Trials {
    /// Nothing that holds the lock can leave it half changed, so a panic does not spoil it.
    fn last(&self) -> MutexGuard<'_, Last> {
        self.last.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn begin(&self, what: Arc<(StoredConnection, Wish)>) -> CancellationToken {
        let end = CancellationToken::new();
        let mut last = self.last();
        last.end.cancel();
        *last = Last {
            trial: Trial::Running(what),
            end: end.clone(),
        };
        end
    }

    /// Nothing goes on over this connection, and nothing that was found out over it is known any more.
    fn forget(&self, id: AiConnectionId) {
        let mut last = self.last();
        let is_over_it = match &last.trial {
            Trial::Never => false,
            Trial::Running(what) => what.0.id == id,
            Trial::Done(outcome) => outcome.connection.id == id,
        };
        if is_over_it {
            last.end.cancel();
            *last = Last::default();
        }
    }

    fn end(&self, own: &CancellationToken, trial: Trial) {
        let mut last = self.last();
        if !own.is_cancelled() {
            last.trial = trial;
        }
    }
}

/// However a trial ends, also by a panic: nobody waits for it for ever.
struct Place<'a>(&'a Trials, CancellationToken);

impl Drop for Place<'_> {
    fn drop(&mut self) {
        let Self(trials, own) = self;
        let mut last = trials.last();
        if !own.is_cancelled() && matches!(last.trial, Trial::Running(_)) {
            last.trial = Trial::Never;
        }
    }
}

impl Meaning {
    /// How the last trial stands.
    pub fn trial(&self) -> Trial {
        self.shared.trials.last().trial.clone()
    }

    /// A connection is another one by now, or gone.
    pub(crate) fn forget_connection(&self, id: AiConnectionId) {
        self.shared.trials.forget(id);
        self.choose_again();
    }

    /// Begins to try a model over this connection. Nothing of any page goes there.
    pub fn try_model(&self, connection: StoredConnection, wish: Wish) {
        let what = Arc::new((connection, wish));
        let end = self.shared.trials.begin(Arc::clone(&what));
        let (shared, stop) = (Arc::clone(&self.shared), self.shared.stop.clone());
        let work = async move {
            let _place = Place(&shared.trials, end.clone());
            let (connection, wish) = &*what;
            let result = end
                .run_until_cancelled(run(&shared, connection, wish))
                .await;
            let Some(result) = result else {
                return;
            };
            let (connection, wish) = (connection.clone(), wish.clone());
            let outcome = Outcome {
                connection,
                wish,
                result,
            };
            shared.trials.end(&end, Trial::Done(Arc::new(outcome)));
        };
        self.shared.tasks.spawn(async move {
            let _: Option<()> = stop.run_until_cancelled(work).await;
        });
    }
}

async fn run(
    shared: &super::Shared,
    connection: &StoredConnection,
    wish: &Wish,
) -> Result<Fits, Unfit> {
    let Some(ways) = &shared.sources.ways else {
        return Err(Stuck::NoAddress.into());
    };
    let endpoint = ways.to_try(connection).map_err(Stuck::from)?;
    let mut model = Model::new(endpoint, wish);
    let first = model.look_at().await?;
    // If nobody can say how many pages there are, all of them are compared, as far as anybody knows.
    let pages = in_time(shared.db.most_pages_for_a_model()).await;
    let fewer = fewer_numbers(first.fit.tried.size, pages.unwrap_or_default(), &|size| {
        shared.pages_compared(size)
    });
    let fewer = match fewer.filter(|_| wish.size.is_none()) {
        Some(size) => match model.with_fewer(&first, size).await {
            Ok(fewer) => Some(fewer),
            Err(why) => {
                tracing::info!(%why, numbers = size.numbers(), "a model is of no use with fewer numbers, and is not offered so");
                None
            }
        },
        None => None,
    };
    // The same model as one that reads already: what that has made can stay.
    let readers = in_time(shared.db.page_readers()).await.ok();
    let readers = readers.map(|it| {
        std::iter::once(it.now)
            .chain(it.earlier)
            .collect::<Vec<_>>()
    });
    let named = |mut looked: Looked| {
        let series = known_series(readers.as_deref()?, connection, &looked);
        looked.fit.tried.series = series.unwrap_or(looked.fit.tried.series);
        Some(looked.fit)
    };
    let fit = first.fit.clone();
    Ok(Fits {
        fit: named(first).unwrap_or(fit),
        fewer: fewer.map(|it| {
            let fit = it.fit.clone();
            named(it).unwrap_or(fit)
        }),
    })
}

/// How many numbers to try beside `given`, so that one search compares all pages: as many as that allows. `None` if it does anyway.
fn fewer_numbers(given: Size, pages: usize, compared: &dyn Fn(Size) -> usize) -> Option<Size> {
    if compared(given) >= pages {
        return None;
    }
    let fewer = [2_048, 1_024, 512, 256].into_iter();
    let fewer: Vec<Size> = fewer
        .filter_map(Size::new)
        .filter(|it| *it < given)
        .collect();
    let all = fewer.iter().find(|size| compared(**size) >= pages);
    // With too many pages for any of them, one that loses little.
    let most = fewer.iter().find(|size| size.numbers() <= 1_024);
    all.or(most).copied()
}

/// The series of the same model if it was chosen before: asked in the same way at the same place, and making the same of
/// the fixed text.
fn known_series(
    readers: &[PageReader],
    connection: &StoredConnection,
    now: &Looked,
) -> Option<Uuid> {
    readers.iter().find_map(|it| {
        let PageReader::Theirs(model) = it else {
            return None;
        };
        let was = &model.tried;
        let asked = |it: &TriedModel| {
            let front = (it.before_question.clone(), it.before_page.clone());
            (it.model.clone(), it.size, it.longest, front)
        };
        let is_same = model.connection.origin == connection.origin;
        let is_same = is_same && asked(was) == asked(&now.fit.tried);
        let before = sample::read(&was.sample, was.made_by())?;
        (is_same && sample::is_the_same(&before, &now.sample)).then_some(was.series)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fewer_numbers_are_as_many_as_all_pages_allow() {
        // As much memory as makes 3,700 pages of 4,096 numbers.
        let compared = |size: Size| 3_700 * 4_096 / size.numbers();
        let size = |numbers| Size::new(numbers).unwrap();
        for (given, pages, fewer) in [
            (4_096, 3_000, None),
            (4_096, 5_000, Some(2_048)),
            (4_096, 10_000, Some(1_024)),
            (4_096, 50_000, Some(256)),
            (4_096, 500_000, Some(1_024)),
            (1_024, 500_000, Some(512)),
            (256, 500_000, None),
        ] {
            let found = fewer_numbers(size(given), pages, &compared);
            assert_eq!(found, fewer.map(size), "{given} {pages}");
        }
    }
}
