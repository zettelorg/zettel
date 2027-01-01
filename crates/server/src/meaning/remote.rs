//! A model that somebody else runs, over a connection of the assistant: at home, or at a provider.
//!
//! - **One request for pages at a time**, of as many pieces as take it a part of a second. Whoever asks something does not wait
//!   for pages: questions go at once, and the next pieces wait for them.
//! - **A program for models at home takes a model out of memory** when nobody has used it for some minutes, and the first
//!   answer after that takes long. So a question goes on when nobody waits for it any more, and [`Theirs::wake`] has the model
//!   loaded before somebody asks.
//! - **When it does not answer** it is left alone for a while, and longer each time. Nobody waits for it then.
//! - **Another model can be behind the same name**, and its numbers say nothing beside those that are stored. So from time to
//!   time a fixed text goes along with a question, and with every piece of a page, because what comes of that is stored.
//! - **Before each request the database is asked** whether it may go: an admin can have turned to another model, and somebody can
//!   have closed the space of the page, while a long page is read.
//! - **A text that it fails at is no reason to leave it alone.** If it has numbers for the fixed text, it is there. Then the text
//!   is tried again later, and everything else goes on.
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
use zettel_api::{PageId, WorkspaceId};
use zettel_db::meaning::{MayGo, ToSend, TriedModel};
use zettel_db::{Db, DbError, in_time};
use zettel_embed::NoVector;
use zettel_meaning::{MadeBy, NoDirection, PassageVector, QueryVector, Said};

use super::NotUnderstood;
use super::reader::Reading;
use super::sample;
use crate::assistant::way::NoWay;

/// How long it may take to answer. It may have to load its model first, and a large one takes a minute.
const FOR_THE_FIRST: Duration = Duration::from_mins(3);
/// For one that has answered a moment ago.
const FOR_PAGES: Duration = if cfg!(test) {
    Duration::from_secs(3)
} else {
    Duration::from_mins(1)
};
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
/// How often the fixed text goes along with a question.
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
    /// Whether the model itself is not there, whatever it is asked. Otherwise the text can be to blame.
    fn is_clear(&self) -> bool {
        match self {
            Self::Provider(broken) => match broken.trouble {
                Why::AddressNotAllowed
                | Why::LeadsOutside
                | Why::KeyRefused
                | Why::NoCredit
                | Why::Busy
                | Why::ModelUnknown => true,
                // An answer that is none, or none in time, can be that of one text: numbers that are no numbers, or a
                // program that hangs at it.
                Why::NotReached | Why::BadAnswer | Why::Refused | Why::TooLong => false,
            },
            Self::KeyClosed | Self::NoAddress | Self::OtherSize(_) | Self::OtherModel => true,
        }
    }

    fn is_too_long(&self) -> bool {
        matches!(self, Self::Provider(broken) if broken.trouble == Why::TooLong)
    }

    fn wait(&self) -> Option<Duration> {
        match self {
            Self::Provider(broken) => broken.wait,
            Self::KeyClosed | Self::NoAddress | Self::OtherSize(_) | Self::OtherModel => None,
        }
    }
}

/// Why nothing came of a request.
#[derive(Debug, thiserror::Error)]
pub(super) enum Refused {
    #[error(transparent)]
    Stuck(#[from] Stuck),
    /// Nothing was sent: no admin wants that any more.
    #[error("nothing goes to this model any more")]
    NotWanted,
    /// Nothing was sent: the page is in the trash, or its space is closed to the assistant.
    #[error("this page does not go to a model of somebody else")]
    NotThisPage,
    /// Nothing was sent, because nobody could say whether it may be.
    #[error(transparent)]
    Database(#[from] DbError),
}

impl From<Refused> for NotUnderstood {
    fn from(refused: Refused) -> Self {
        match refused {
            Refused::Stuck(stuck) => Self::Stuck(stuck),
            Refused::NotWanted | Refused::NotThisPage => Self::NotWanted,
            Refused::Database(error) => Self::Database(error),
        }
    }
}

/// Whether the fixed text goes along.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sample {
    Always,
    FromTimeToTime,
}

/// How it has been answering.
#[derive(Debug)]
struct Course {
    at_once: usize,
    /// How often it has failed since it answered last.
    failures: u32,
    rests_until: Option<Instant>,
    trouble: Option<(OffsetDateTime, Stuck)>,
    /// When it was asked to have its model in memory.
    woken: Option<Instant>,
    answered: Option<Instant>,
    looked_at: Option<Instant>,
}

#[derive(Debug)]
pub(super) struct Theirs {
    db: Db,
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
        db: Db,
        tried: TriedModel,
        endpoint: Result<Endpoint, NoWay>,
        (tasks, stop): (TaskTracker, CancellationToken),
    ) -> Self {
        Self {
            db,
            sample: sample::read(&tried.sample, tried.made_by()),
            tried,
            endpoint: endpoint.map_err(Stuck::from),
            course: Mutex::new(Course {
                at_once: FIRST,
                failures: 0,
                rests_until: None,
                trouble: None,
                woken: None,
                answered: None,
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

    /// How long it may take.
    fn limit(&self) -> Duration {
        let is_awake = |at: Instant| at.elapsed() < AWAKE;
        if self.course().answered.is_some_and(is_awake) {
            FOR_PAGES
        } else {
            FOR_THE_FIRST
        }
    }

    /// Sends these texts, if they may go. Only what goes well is noted.
    async fn ask(
        &self,
        what: ToSend,
        mut texts: Vec<String>,
        (with, limit): (Sample, Duration),
    ) -> Result<Vec<Vec<f32>>, Refused> {
        let endpoint = self.endpoint.as_ref().map_err(Clone::clone)?;
        match in_time(self.db.may_go(self.tried.series, what)).await? {
            MayGo::Yes => {}
            MayGo::NotThisPage => return Err(Refused::NotThisPage),
            MayGo::NotThere => return Err(Refused::NotWanted),
        }
        let looked_at = self.course().looked_at;
        let is_due = with == Sample::Always || looked_at.is_none_or(|at| at.elapsed() > LOOKED_AT);
        if is_due {
            texts.push(sample::text(&self.tried.before_page));
        }
        let size = self.tried.size.numbers();
        let wanted = self.tried.sends_size.then_some(size);
        let model = self.tried.model.as_str();
        let (began, count) = (Instant::now(), texts.len());
        let vectors = endpoint.vectors(model, &texts, wanted, limit).await;
        let mut vectors = vectors.map_err(Stuck::from)?;
        if let Some(other) = vectors.iter().map(Vec::len).find(|len| *len != size) {
            return Err(Stuck::OtherSize(other).into());
        }
        if is_due {
            let sample = vectors.pop().unwrap_or_default();
            if !self.is_still(&sample) {
                return Err(Stuck::OtherModel.into());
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
        course.answered = Some(now);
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

    /// Sends the fixed text alone: whether the model is there.
    async fn look_at(&self) -> Result<(), Refused> {
        let with = (Sample::Always, self.limit());
        match self.ask(ToSend::NoPage, Vec::new(), with).await {
            Ok(_) => Ok(()),
            Err(Refused::Stuck(why)) => Err(self.fails(why).into()),
            Err(refused) => Err(refused),
        }
    }

    /// Waits until nobody asks anything, for a moment.
    async fn make_way(&self) {
        let mut questions = self.questions.subscribe();
        let quiet = questions.wait_for(|count| *count == 0);
        // Whoever asks without an end gets no more than that.
        let _: Result<_, _> = timeout(MAKES_WAY, quiet).await;
    }

    /// Reads pieces of a page.
    pub(super) async fn read(
        &self,
        (workspace, page): (WorkspaceId, PageId),
        said: &[Said],
    ) -> Result<Vec<Reading>, Refused> {
        self.make_way().await;
        let of = ToSend::OfPage(workspace, page);
        let text = |said: &Said| format!("{}{said}", self.tried.before_page);
        let texts: Vec<String> = said.iter().map(text).collect();
        let with = (Sample::Always, self.limit());
        let why = match self.ask(of, texts.clone(), with).await {
            Ok(vectors) => return Ok(vectors.iter().map(|it| self.whole(it)).collect()),
            Err(Refused::Stuck(why)) => why,
            Err(refused) => return Err(refused),
        };
        if why.is_clear() {
            return Err(self.fails(why).into());
        }
        if let [_] = texts.as_slice() {
            return Ok(vec![self.blame(&why).await?]);
        }
        // About one of them, and nobody knows which. Unless the model is away, which the first one tells.
        self.look_at().await?;
        let mut readings = Vec::new();
        for text in texts {
            readings.push(self.read_one(of, text).await?);
        }
        Ok(readings)
    }

    async fn read_one(&self, of: ToSend, text: String) -> Result<Reading, Refused> {
        let with = (Sample::Always, self.limit());
        match self.ask(of, vec![text], with).await {
            Ok(vectors) => {
                let read = vectors.first().map(|it| self.whole(it));
                Ok(read.unwrap_or(Reading::Failed))
            }
            Err(Refused::Stuck(why)) if why.is_clear() => Err(self.fails(why).into()),
            Err(Refused::Stuck(why)) => self.blame(&why).await,
            Err(refused) => Err(refused),
        }
    }

    /// What is to be thought of a text that there are no numbers for. If there are none for the fixed text either, this one is not
    /// to blame.
    async fn blame(&self, why: &Stuck) -> Result<Reading, Refused> {
        if why.is_too_long() {
            return Ok(Reading::TooLong);
        }
        self.look_at().await?;
        Ok(Reading::Failed)
    }

    fn whole(&self, numbers: &[f32]) -> Reading {
        match PassageVector::of(self.made_by(), numbers) {
            Ok(passage) => Reading::Whole(Box::new(passage)),
            Err(NoDirection) => Reading::Failed,
        }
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
            let with = (Sample::FromTimeToTime, FOR_A_QUESTION);
            let vectors = theirs.ask(ToSend::NoPage, vec![text], with).await;
            let vectors = vectors.map_err(|refused| match refused {
                Refused::Stuck(why) if why.is_clear() => theirs.fails(why).into(),
                Refused::Stuck(_)
                | Refused::NotWanted
                | Refused::NotThisPage
                | Refused::Database(_) => refused,
            });
            if matches!(vectors, Err(Refused::Stuck(_))) && theirs.rests_until().is_none() {
                // One question is no reason to leave it alone, and the next one should not wait as long.
                theirs.look_soon();
            }
            let numbers = vectors?.into_iter().next().unwrap_or_default();
            Ok(QueryVector::of(theirs.made_by(), &numbers).map_err(NoVector::from)?)
        };
        let work = async move { stop.run_until_cancelled(work).await };
        let read = self.tasks.spawn(work).await;
        // The server stops, or there is a fault in here, which the log has.
        read.ok().flatten().unwrap_or(Err(NotUnderstood::NotReady))
    }

    /// Finds out in the background whether the model is there.
    fn look_soon(self: &Arc<Self>) {
        let (theirs, stop) = (Arc::clone(self), self.stop.clone());
        self.tasks.spawn(async move {
            let _: Option<Result<(), Refused>> = stop.run_until_cancelled(theirs.look_at()).await;
        });
    }

    /// Has the model in memory soon, if nobody has used it for some minutes. Somebody is about to search.
    pub(super) fn wake(self: &Arc<Self>) {
        let is_recent = |at: Instant| at.elapsed() < AWAKE;
        let (answered, woken) = {
            let course = self.course();
            (course.answered, course.woken)
        };
        let is_awake = [answered, woken].into_iter().flatten().any(is_recent);
        if self.rests_until().is_some() || is_awake {
            return;
        }
        // Whoever comes next need not ask again.
        self.course().woken = Some(Instant::now());
        self.look_soon();
    }
}

#[cfg(test)]
#[path = "remote_tests.rs"]
pub(super) mod tests;
