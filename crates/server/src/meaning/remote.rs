//! A model that somebody else runs, over a connection of the assistant: at home, or at a provider.
//!
//! - **One request for pages at a time**, of as many pieces as take it a part of a second. Whoever asks something does not wait
//!   for pages: questions go at once, and the next pieces wait for them.
//! - **A program for models at home takes a model out of memory** when nobody has used it for some minutes, and the first
//!   answer after that takes long. So a question goes on when nobody waits for it any more, and [`Theirs::wake`] has the model
//!   loaded before somebody asks.
//! - **When it does not answer** it is left alone for a while, and longer each time. Nobody waits for it then.
//! - **Another model can be behind the same name**, and its numbers say nothing beside those that are stored. So from time to
//!   time a fixed text goes along, of which is known what this model makes of it.
//!
//! What it writes in a refusal can have the text in it that it was sent. So that is in no log.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use time::OffsetDateTime;
use tokio::sync::watch;
use tokio::time::{Instant, timeout};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use zettel_ai::{Broken, Endpoint, Trouble as Why};
use zettel_db::meaning::TriedModel;
use zettel_embed::{NoVector, Read};
use zettel_meaning::{MadeBy, PassageVector, QueryVector, Said};

use super::NotUnderstood;
use super::reader::Readings;
use super::sample;
use crate::assistant::way::NoWay;

/// How long it may take to answer. It may have to load its model first, and a large one takes a minute.
const FOR_PAGES: Duration = Duration::from_mins(3);
const FOR_A_QUESTION: Duration = Duration::from_mins(1);
/// How long pages wait for questions, if there is always one.
const MAKES_WAY: Duration = Duration::from_secs(5);
/// How many pieces go in one request: first, and at most.
const FIRST: usize = 4;
const MOST: usize = 16;
/// A request that takes longer than the second has fewer pieces the next time, and one that is quicker than the first has more.
const QUICK: Duration = Duration::from_millis(250);
const SLOW: Duration = Duration::from_millis(600);
/// How long it is left alone after the first failure, twice as long after each further one, and the longest.
const REST: Duration = if cfg!(test) {
    Duration::from_millis(50)
} else {
    Duration::from_secs(5)
};
const LONGEST_REST: Duration = Duration::from_mins(5);
/// The longest that it is left alone because it asks for that.
const LONGEST_WAIT: Duration = Duration::from_hours(1);
/// How often the fixed text goes along.
const LOOKED_AT: Duration = Duration::from_hours(1);
/// It has its model in memory for so long after an answer. Less than any program that takes it out by itself.
const AWAKE: Duration = Duration::from_mins(3);

/// Why a model does not answer as it did when it was tried.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Stuck {
    #[error(transparent)]
    Provider(#[from] Broken),
    /// Its key was sealed with another secret key than the server has now.
    #[error("the key of the connection cannot be read with ZETTEL_SECRET_KEY")]
    KeyClosed,
    #[error("the address of the connection is no address")]
    NoAddress,
    /// It gives so many numbers for a text, and gave others.
    #[error("the model gives {0} numbers, and another count when it was tried")]
    OtherSize(usize),
    #[error("another model answers under the same name")]
    OtherModel,
}

impl From<NoWay> for Stuck {
    fn from(why: NoWay) -> Self {
        match why {
            NoWay::KeyClosed => Self::KeyClosed,
            NoWay::NoAddress(_) => Self::NoAddress,
            NoWay::Broken(broken) => Self::Provider(broken),
        }
    }
}

impl Stuck {
    /// Whether another text could go well. `None` if this was not about the text.
    fn about_the_text(&self) -> Option<Blamed> {
        match self {
            Self::Provider(broken) => match broken.trouble {
                Why::TooLong => Some(Blamed::TooLong),
                Why::Refused => Some(Blamed::Maybe),
                Why::NotReached
                | Why::AddressNotAllowed
                | Why::LeadsOutside
                | Why::KeyRefused
                | Why::NoCredit
                | Why::Busy
                | Why::ModelUnknown
                | Why::BadAnswer => None,
            },
            Self::KeyClosed | Self::NoAddress | Self::OtherSize(_) | Self::OtherModel => None,
        }
    }

    fn wait(&self) -> Option<Duration> {
        match self {
            Self::Provider(broken) => broken.wait,
            Self::KeyClosed | Self::NoAddress | Self::OtherSize(_) | Self::OtherModel => None,
        }
    }
}

enum Blamed {
    TooLong,
    /// It says no in its own words. Nobody but the next text can say what about.
    Maybe,
}

/// How it has been answering.
#[derive(Debug)]
struct Course {
    at_once: usize,
    /// How often it has failed since it answered last.
    failures: u32,
    rests_until: Option<Instant>,
    trouble: Option<(OffsetDateTime, Stuck)>,
    /// When it was asked to have its model in memory, or had it.
    awake: Option<Instant>,
    looked_at: Option<Instant>,
}

#[derive(Debug)]
pub(super) struct Theirs {
    tried: TriedModel,
    /// What it made of the fixed text when it was tried.
    sample: Option<PassageVector>,
    endpoint: Result<Endpoint, Stuck>,
    course: Mutex<Course>,
    /// How many questions are on their way.
    questions: watch::Sender<usize>,
    tasks: TaskTracker,
    stop: CancellationToken,
}

/// A question that is on its way.
struct Question<'a>(&'a watch::Sender<usize>);

impl<'a> Question<'a> {
    fn begin(questions: &'a watch::Sender<usize>) -> Self {
        questions.send_modify(|count| *count += 1);
        Self(questions)
    }
}

impl Drop for Question<'_> {
    fn drop(&mut self) {
        self.0.send_modify(|count| *count -= 1);
    }
}

impl Theirs {
    /// Questions go on in `tasks` until `stop`.
    pub(super) fn new(
        tried: TriedModel,
        endpoint: Result<Endpoint, NoWay>,
        (tasks, stop): (TaskTracker, CancellationToken),
    ) -> Self {
        Self {
            sample: sample::read(&tried.sample, tried.made_by()),
            tried,
            endpoint: endpoint.map_err(Stuck::from),
            course: Mutex::new(Course {
                at_once: FIRST,
                failures: 0,
                rests_until: None,
                trouble: None,
                awake: None,
                looked_at: None,
            }),
            questions: watch::Sender::new(0),
            tasks,
            stop,
        }
    }

    /// Nothing that holds the lock can leave it half changed, so a panic does not spoil it.
    fn course(&self) -> MutexGuard<'_, Course> {
        self.course.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn made_by(&self) -> MadeBy {
        self.tried.made_by()
    }

    pub(super) fn least(&self) -> f32 {
        self.tried.least
    }

    pub(super) fn at_once(&self) -> usize {
        self.course().at_once
    }

    pub(super) fn is_too_long(&self, said: &Said) -> bool {
        let longest = self.tried.longest.and_then(|it| usize::try_from(it).ok());
        longest.is_some_and(|longest| said.weight() > longest)
    }

    pub(super) fn rests_until(&self) -> Option<Instant> {
        self.course().rests_until.filter(|at| *at > Instant::now())
    }

    /// Why it does not answer, and since when nobody knows better. `None` if it does.
    pub(super) fn trouble(&self) -> Option<(OffsetDateTime, Stuck)> {
        self.course().trouble.clone()
    }

    /// Sends these texts, and the fixed one if it is time for it. Only what goes well is noted.
    async fn ask(&self, mut texts: Vec<String>, limit: Duration) -> Result<Vec<Vec<f32>>, Stuck> {
        let endpoint = self.endpoint.as_ref().map_err(Clone::clone)?;
        let is_due = {
            let looked_at = self.course().looked_at;
            looked_at.is_none_or(|at| at.elapsed() > LOOKED_AT)
        };
        if is_due {
            texts.push(sample::text(&self.tried.before_page));
        }
        let size = self.tried.size.numbers();
        let wanted = self.tried.sends_size.then_some(size);
        let model = self.tried.model.as_str();
        let (began, count) = (Instant::now(), texts.len());
        let mut vectors = endpoint.vectors(model, &texts, wanted, limit).await?;
        if let Some(other) = vectors.iter().map(Vec::len).find(|len| *len != size) {
            return Err(Stuck::OtherSize(other));
        }
        if is_due {
            let sample = vectors.pop().unwrap_or_default();
            if !self.is_still(&sample) {
                return Err(Stuck::OtherModel);
            }
        }
        self.has_answered(is_due, (count, began.elapsed()));
        Ok(vectors)
    }

    fn is_still(&self, sample: &[f32]) -> bool {
        let before = self.sample.as_ref();
        before.is_some_and(|before| sample::is_the_same(before, sample))
    }

    fn has_answered(&self, was_looked_at: bool, (count, took): (usize, Duration)) {
        let mut course = self.course();
        let now = Instant::now();
        (course.failures, course.rests_until, course.trouble) = (0, None, None);
        course.awake = Some(now);
        if was_looked_at {
            course.looked_at = Some(now);
        }
        if took > SLOW {
            course.at_once = (count / 2).clamp(1, course.at_once);
        } else if took < QUICK && count >= course.at_once {
            course.at_once = (course.at_once * 2).min(MOST);
        }
    }

    /// Leaves it alone for a while.
    fn fails(&self, why: Stuck) -> Stuck {
        let mut course = self.course();
        course.failures += 1;
        let times = 2_u32.saturating_pow(course.failures - 1);
        let rest = REST.saturating_mul(times).min(LONGEST_REST);
        let rest = why.wait().map_or(rest, |it| it.min(LONGEST_WAIT).max(rest));
        course.rests_until = Some(Instant::now() + rest);
        // It is looked at before anything else, whatever it is then.
        course.looked_at = None;
        course.trouble = Some((OffsetDateTime::now_utc(), why.clone()));
        why
    }

    /// Sends the fixed text alone.
    async fn look_at(&self) -> Result<(), Stuck> {
        self.course().looked_at = None;
        let looked = self.ask(Vec::new(), FOR_PAGES).await;
        looked.map_err(|why| self.fails(why))?;
        Ok(())
    }

    /// Waits until nobody asks anything, for a moment.
    async fn make_way(&self) {
        let mut questions = self.questions.subscribe();
        let quiet = questions.wait_for(|count| *count == 0);
        // Whoever asks without an end gets no more than that.
        let _: Result<_, _> = timeout(MAKES_WAY, quiet).await;
    }

    pub(super) async fn read(&self, said: &[Said]) -> Result<Readings, Stuck> {
        self.make_way().await;
        let text = |said: &Said| format!("{}{said}", self.tried.before_page);
        let texts: Vec<String> = said.iter().map(text).collect();
        if texts.len() > 1 {
            match self.ask(texts.clone(), FOR_PAGES).await {
                Ok(vectors) => return Ok(vectors.iter().map(|it| self.whole(it)).collect()),
                Err(why) if why.about_the_text().is_none() => return Err(self.fails(why)),
                // About one of them, and nobody knows which.
                Err(_) => {}
            }
        }
        let mut readings = Vec::new();
        for text in texts {
            readings.push(self.read_one(text).await?);
        }
        Ok(readings)
    }

    async fn read_one(&self, text: String) -> Result<Result<Read, NoVector>, Stuck> {
        let why = match self.ask(vec![text], FOR_PAGES).await {
            Ok(vectors) => {
                let read = vectors.first().map(|it| self.whole(it));
                return read.ok_or_else(|| Stuck::Provider(Why::BadAnswer.into()));
            }
            Err(why) => why,
        };
        match why.about_the_text() {
            None => Err(self.fails(why)),
            Some(Blamed::TooLong) => Ok(Ok(Read::TooLong)),
            Some(Blamed::Maybe) => {
                // If it refuses that as well, this one is not to blame.
                self.look_at().await?;
                Ok(Err(NoVector::Failed("it refuses this text".to_owned())))
            }
        }
    }

    fn whole(&self, numbers: &[f32]) -> Result<Read, NoVector> {
        let passage = PassageVector::of(self.made_by(), numbers)?;
        Ok(Read::Whole(Box::new(passage)))
    }

    pub(super) async fn query(
        self: &Arc<Self>,
        asked: String,
        place: impl Send + 'static,
    ) -> Result<QueryVector, NotUnderstood> {
        if self.rests_until().is_some() {
            return Err(NotUnderstood::Away);
        }
        let (theirs, stop) = (Arc::clone(self), self.stop.clone());
        let work = async move {
            let _question = Question::begin(&theirs.questions);
            let _place = place;
            let text = format!("{}{asked}", theirs.tried.before_question);
            let vectors = theirs.ask(vec![text], FOR_A_QUESTION).await;
            let vectors = vectors.map_err(|why| match why.about_the_text() {
                None => theirs.fails(why),
                Some(_) => why,
            });
            let numbers = vectors?.into_iter().next().unwrap_or_default();
            Ok(QueryVector::of(theirs.made_by(), &numbers).map_err(NoVector::from)?)
        };
        let work = async move { stop.run_until_cancelled(work).await };
        let read = self.tasks.spawn(work).await;
        // The server stops, or there is a fault in here, which the log has.
        read.ok().flatten().unwrap_or(Err(NotUnderstood::NotReady))
    }

    /// Has the model in memory soon, if nobody has used it for some minutes. Somebody is about to search.
    pub(super) fn wake(self: &Arc<Self>) {
        let is_awake = |at: Instant| at.elapsed() < AWAKE;
        if self.rests_until().is_some() || self.course().awake.is_some_and(is_awake) {
            return;
        }
        // Whoever comes next need not ask again.
        self.course().awake = Some(Instant::now());
        let (theirs, stop) = (Arc::clone(self), self.stop.clone());
        self.tasks.spawn(async move {
            let _: Option<Result<(), Stuck>> = stop.run_until_cancelled(theirs.look_at()).await;
        });
    }
}

#[cfg(test)]
#[path = "remote_tests.rs"]
pub(super) mod tests;
