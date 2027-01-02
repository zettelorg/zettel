//! Finds out whether a model of somebody else is of use for search by meaning, before any page goes there. It gets made-up
//! text alone.
//!
//! 1. How many numbers it gives for a text.
//! 2. How long a text it reads to its end. Many leave out the rest and do not say so: then two texts that differ at the end
//!    alone get the same numbers.
//! 3. How near is near ([`ruler`]), or that it tells nothing apart. Whether it knows other languages than English as well.
//! 4. What it makes of a fixed text, by which another model under the same name is noticed later.
//!
//! It runs in the background: a model at home may have to be loaded first. What came of the last one is kept in memory only.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::time::{Instant, sleep};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zettel_ai::{Endpoint, Trouble as Why};
use zettel_api::{AiConnectionId, AiModelName, MeaningTrialId};
use zettel_db::assistant::StoredConnection;
use zettel_db::meaning::{PageReader, PageReaders, TriedModel};
use zettel_db::{DbError, in_time};
use zettel_meaning::ruler::{self, Judgement, NoThreshold};
use zettel_meaning::{MadeBy, NoDirection, PassageVector, QueryVector, Said, Size};

use super::known::{InFront, in_front};
use super::remote::Stuck;
use super::{Meaning, sample};

/// For one request. The first one may have to load the model.
const LIMIT: Duration = Duration::from_mins(3);
/// So many texts go at once.
const AT_ONCE: usize = 8;
/// How often a provider that is busy is asked again, and how long it is waited for at most.
const TRIES: u32 = 5;
const LONGEST_WAIT: Duration = Duration::from_mins(1);
/// How long texts are that it has to read to their end, as [`Said::weight`] counts. The first is as long as any piece of a page.
const LENGTHS: [usize; 7] = [1_400, 1_000, 750, 500, 350, 250, 150];
/// A model for which two texts are as near as this has not read where they differ.
const NOT_READ: f32 = 0.9999;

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

/// A model that is of use.
#[derive(Debug, Clone, PartialEq)]
pub struct Fit {
    pub tried: TriedModel,
    /// So many of the [`Judgement::ENGLISH`] questions have found their page.
    pub right: usize,
    /// So many of the [`Judgement::UNANSWERED`] that no page answers have shown one all the same.
    pub wrong: usize,
    /// The same of the [`Judgement::FOREIGN`] in other languages.
    pub wrong_elsewhere: usize,
    /// Nobody here knows what this model wants in front of a text, and nobody has said it.
    pub is_unknown: bool,
    /// How long it takes for a piece of a page.
    pub for_a_piece: Duration,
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
    pub id: MeaningTrialId,
    /// As it was when the trial was asked for.
    pub connection: StoredConnection,
    pub wish: Wish,
    pub result: Result<Fit, Unfit>,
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
                id: MeaningTrialId::generate(),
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
) -> Result<Fit, Unfit> {
    let Some(ways) = &shared.sources.ways else {
        return Err(Stuck::NoAddress.into());
    };
    let model = Model {
        endpoint: ways.to_try(connection).map_err(Stuck::from)?,
        name: wish.model.as_str(),
        size: None,
    };
    let (mut fit, sample) = model.look_at(wish).await?;
    // The same model as the one that reads already: what that has made can stay.
    let readers = in_time(shared.db.page_readers()).await;
    if let Some(series) = known_series(readers, connection, (&fit.tried, &sample)) {
        fit.tried.series = series;
    }
    Ok(fit)
}

/// The series of the same model if it was chosen before: asked in the same way at the same place, and making the same of
/// the fixed text.
fn known_series(
    readers: Result<PageReaders, DbError>,
    connection: &StoredConnection,
    (now, sample): (&TriedModel, &[f32]),
) -> Option<Uuid> {
    let readers = readers.ok()?;
    let mut readers = std::iter::once(readers.now).chain(readers.earlier);
    readers.find_map(|it| {
        let PageReader::Theirs(model) = it else {
            return None;
        };
        let was = &model.tried;
        let asked = |it: &TriedModel| {
            let front = (it.before_question.clone(), it.before_page.clone());
            (it.model.clone(), it.size, it.longest, front)
        };
        let is_same = model.connection.origin == connection.origin && asked(was) == asked(now);
        let before = sample::read(&was.sample, was.made_by())?;
        (is_same && sample::is_the_same(&before, sample)).then_some(was.series)
    })
}

/// A model that is being tried.
struct Model<'a> {
    endpoint: Endpoint,
    name: &'a str,
    /// How many numbers it is asked for.
    size: Option<Size>,
}

impl Model<'_> {
    /// What was found out, and what it makes of the fixed text.
    async fn look_at(mut self, wish: &Wish) -> Result<(Fit, Vec<f32>), Unfit> {
        let size = self.find_size(wish.size).await?;
        let known = in_front(self.name);
        let is_unknown =
            known.is_none() && wish.before_question.is_none() && wish.before_page.is_none();
        let InFront {
            of_question,
            of_page,
        } = known.unwrap_or(InFront {
            of_question: "",
            of_page: "",
        });
        let before_question = wish
            .before_question
            .clone()
            .unwrap_or_else(|| of_question.to_owned());
        let before_page = wish
            .before_page
            .clone()
            .unwrap_or_else(|| of_page.to_owned());
        let longest = self.find_longest(&before_page).await?;
        let mut tried = TriedModel {
            model: wish.model.clone(),
            series: Uuid::now_v7(),
            size,
            sends_size: self.size.is_some(),
            before_question,
            before_page,
            longest: longest.and_then(|it| u32::try_from(it).ok()),
            least: 0.0,
            sample: Vec::new(),
            english_alone: false,
        };
        let made_by = tried.made_by();
        let (judged, for_a_piece) = self.judge(&tried).await?;
        let sample = self.ask(&[sample::text(&tried.before_page)]).await?;
        let sample = sample.into_iter().next().unwrap_or_default();
        tried.sample = sample::store(made_by, &sample).ok_or(Unfit::NoDirection)?;
        tried.least = judged.least;
        tried.english_alone = judged.knows_english_alone();
        let fit = Fit {
            tried,
            right: judged.right,
            wrong: judged.wrong,
            wrong_elsewhere: judged.wrong_elsewhere,
            is_unknown,
            for_a_piece,
        };
        Ok((fit, sample))
    }

    /// Sends some texts, and once more if it is busy.
    async fn ask(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, Unfit> {
        let mut tries = 0;
        loop {
            tries += 1;
            let size = self.size.map(Size::numbers);
            let broken = match self.endpoint.vectors(self.name, texts, size, LIMIT).await {
                Ok(vectors) => return Ok(vectors),
                Err(broken) => broken,
            };
            if broken.trouble != Why::Busy || tries == TRIES {
                return Err(Stuck::from(broken).into());
            }
            let wait = broken.wait.unwrap_or(Duration::from_secs(5));
            sleep(wait.min(LONGEST_WAIT)).await;
        }
    }

    /// All of them, a few at a time.
    async fn ask_all(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, Unfit> {
        let mut vectors = Vec::new();
        for some in texts.chunks(AT_ONCE) {
            vectors.extend(self.ask(some).await?);
        }
        Ok(vectors)
    }

    async fn find_size(&mut self, wanted: Option<Size>) -> Result<Size, Unfit> {
        let text = [sample::text("")];
        let given = self.ask(&text).await?.first().map_or(0, Vec::len);
        let Some(wanted) = wanted.filter(|wanted| wanted.numbers() != given) else {
            return Size::new(given).ok_or(Unfit::Size(given));
        };
        self.size = Some(wanted);
        let given = self.ask(&text).await?.first().map_or(0, Vec::len);
        (given == wanted.numbers())
            .then_some(wanted)
            .ok_or(Unfit::OtherSize(given))
    }

    /// The longest text that it reads to its end, by weight. `None` if that is every piece of a page.
    async fn find_longest(&self, before: &str) -> Result<Option<usize>, Unfit> {
        for (at, length) in LENGTHS.into_iter().enumerate() {
            if self.reads_to_the_end(before, length).await? {
                return Ok((at > 0).then_some(length));
            }
        }
        Err(Unfit::ReadsTooLittle)
    }

    /// Whether it makes something else of two texts of this length that differ at their ends alone: in a language that has few
    /// letters in a word of a model, and in one that has many.
    async fn reads_to_the_end(&self, before: &str, length: usize) -> Result<bool, Unfit> {
        let ends = [" The boiler is broken.", " We sing in the garden."];
        let texts = [LATIN, JAPANESE].into_iter().flat_map(|(line, weight)| {
            let long = line.repeat(length.saturating_sub(ends[0].len()) / weight);
            ends.map(|end| format!("{before}{long}{end}"))
        });
        let texts: Vec<String> = texts.collect();
        let vectors = match self.ask(&texts).await {
            Ok(vectors) => vectors,
            // One that says so is as good as one that is noticed.
            Err(Unfit::Stuck(Stuck::Provider(broken)))
                if matches!(broken.trouble, Why::TooLong | Why::Refused) =>
            {
                return Ok(false);
            }
            Err(error) => return Err(error),
        };
        let size = Size::new(vectors.first().map_or(0, Vec::len)).ok_or(Unfit::NoDirection)?;
        let made_by = MadeBy::model(size, &["a trial"]);
        let (pairs, _) = vectors.as_chunks::<2>();
        for [one, other] in pairs {
            let query = QueryVector::of(made_by, one)?;
            let passage = PassageVector::of(made_by, other)?;
            if query.cosine(&passage) > Some(NOT_READ) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Has it read the made-up pages and the questions about them. Says how long it took for a piece, too.
    async fn judge(&self, tried: &TriedModel) -> Result<(Judgement, Duration), Unfit> {
        let made_by = tried.made_by();
        let longest = tried.longest.and_then(|it| usize::try_from(it).ok());
        let mut pieces = Vec::new();
        for (page, said) in ruler::passages() {
            divide(said, longest, &mut |said| pieces.push((page, said)));
        }
        let texts = pieces
            .iter()
            .map(|(_, said)| format!("{}{said}", tried.before_page));
        let texts: Vec<String> = texts.collect();
        let began = Instant::now();
        let read = self.ask_all(&texts).await?;
        let took = began.elapsed();
        let passages = pieces.iter().zip(&read);
        let passages = passages.map(|((page, _), it)| Ok((*page, PassageVector::of(made_by, it)?)));
        let passages = passages.collect::<Result<Vec<_>, NoDirection>>()?;
        let asked = ruler::questions();
        let asked = asked
            .iter()
            .map(|it| format!("{}{}", tried.before_question, it.text));
        let asked = self.ask_all(&asked.collect::<Vec<_>>()).await?;
        let asked = asked.iter().map(|it| QueryVector::of(made_by, it));
        let asked = asked.collect::<Result<Vec<_>, _>>()?;
        let judged = ruler::judge(&passages, &asked)?;
        let count = u32::try_from(texts.len()).unwrap_or(u32::MAX).max(1);
        Ok((judged, took / count))
    }
}

/// A line that says nothing, with its weight.
const LATIN: (&str, usize) = ("It was a day like any other, and nobody said much. ", 53);
const JAPANESE: (&str, usize) = ("いつもと同じ一日で、誰もあまり話しませんでした。", 48);

/// As a page is divided for a model that reads no more than this.
fn divide(said: Said, longest: Option<usize>, each: &mut dyn FnMut(Said)) {
    let parts = if longest.is_some_and(|longest| said.weight() > longest) {
        said.divided()
    } else {
        None
    };
    match parts {
        Some(parts) => parts
            .into_iter()
            .for_each(|part| divide(part, longest, each)),
        None => each(said),
    }
}
