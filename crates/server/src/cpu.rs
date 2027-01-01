//! Work for the processor that takes longer than a moment, away from the threads that serve requests.
//!
//! Each kind of work has a lane with a number of places of its own, so that an import, or an index that is
//! built anew, never makes somebody wait who opens a page. Hashing passwords has a queue of its own: see
//! [`PasswordHasher`](crate::auth::PasswordHasher).

use std::num::NonZero;
use std::sync::Arc;
use std::thread::available_parallelism;

use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot};
use tokio::task::{JoinError, spawn_blocking};

/// Who waits for the work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lane {
    /// Somebody at a browser, or a program that has asked for something.
    Interactive,
    /// Somebody who searches. A heavy search takes a tenth of a second, and nobody who opens a page waits for it.
    Search,
    /// Nobody: what is made from a page after it was edited.
    Settle,
    /// Nobody: the search index, which can take many seconds when it is made anew.
    Index,
    /// Somebody who has gone to do something else: an import.
    Bulk,
    /// The model behind search by meaning. It reads one piece of text at a time, and whoever waits goes in the order in which
    /// they came: a question of somebody before the next piece of a page.
    Meaning,
}

/// The processor. Clones share its places.
#[derive(Debug, Clone)]
pub struct Cpu {
    interactive: Arc<Semaphore>,
    search: Arc<Semaphore>,
    settle: Arc<Semaphore>,
    index: Arc<Semaphore>,
    bulk: Arc<Semaphore>,
    meaning: Arc<Semaphore>,
}

/// The work panicked. The panic itself is on stderr already.
#[derive(Debug, thiserror::Error)]
#[error("work on the processor failed")]
pub struct CpuPanic(#[source] anyhow::Error);

impl From<JoinError> for CpuPanic {
    fn from(error: JoinError) -> Self {
        Self(error.into())
    }
}

impl Default for Cpu {
    fn default() -> Self {
        Self::with_cores(available_parallelism().map_or(1, NonZero::get))
    }
}

impl Cpu {
    /// For a machine with this many cores.
    #[must_use]
    pub fn with_cores(cores: usize) -> Self {
        let places = |count| Arc::new(Semaphore::new(count));
        Self {
            interactive: places(cores.clamp(1, 8)),
            search: places(cores.clamp(1, 8)),
            settle: places((cores / 4).max(1)),
            index: places(1),
            bulk: places(1),
            meaning: places(1),
        }
    }

    fn lane(&self, lane: Lane) -> &Arc<Semaphore> {
        match lane {
            Lane::Interactive => &self.interactive,
            Lane::Search => &self.search,
            Lane::Settle => &self.settle,
            Lane::Index => &self.index,
            Lane::Bulk => &self.bulk,
            Lane::Meaning => &self.meaning,
        }
    }

    /// Waits for a place in `lane`, and does `work` there. Hold neither a lock nor a connection to the
    /// database meanwhile.
    ///
    /// Work that has begun goes on when nobody waits for it any more, and keeps its place until it is done.
    ///
    /// # Errors
    ///
    /// Fails if `work` panics.
    pub async fn run<T, F>(&self, lane: Lane, work: F) -> Result<T, CpuPanic>
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
    {
        let place = self.place(lane).await?;
        let done = spawn_blocking(move || {
            let done = work();
            drop(place);
            done
        });
        Ok(done.await?)
    }

    async fn place(&self, lane: Lane) -> Result<OwnedSemaphorePermit, CpuPanic> {
        let place = Arc::clone(self.lane(lane)).acquire_owned().await;
        place.map_err(|closed| CpuPanic(closed.into()))
    }

    /// The same for work that has to ask for something on its way, such as the database. `answer` does that,
    /// and the work gives its place to others until it has the answer.
    ///
    /// Work that asks when nobody waits for it any more is told so.
    ///
    /// # Errors
    ///
    /// Fails if `work` panics, or `answer` fails.
    pub(crate) async fn converse<Q, A, T, E, Answered>(
        &self,
        lane: Lane,
        work: impl FnOnce(&mut Asking<Q, A>) -> T + Send + 'static,
        answer: impl Fn(Q) -> Answered,
    ) -> Result<T, E>
    where
        Q: Send + 'static,
        A: Send + 'static,
        T: Send + 'static,
        E: From<CpuPanic>,
        Answered: Future<Output = Result<A, E>>,
    {
        let place = self.place(lane).await?;
        let (questions, mut asked) = mpsc::channel(1);
        let done = spawn_blocking(move || {
            let mut asking = Asking {
                questions,
                place: Some(place),
            };
            work(&mut asking)
        });
        // Ends when the work does, which has the other end.
        while let Some((question, tell)) = asked.recv().await {
            let answer = answer(question).await?;
            let place = self.place(lane).await?;
            // The work waits for it, so it is there.
            let _ = tell.send((answer, place));
        }
        Ok(done.await.map_err(CpuPanic::from)?)
    }
}

type Question<Q, A> = (Q, oneshot::Sender<(A, OwnedSemaphorePermit)>);

/// The way from work on the processor to whoever waits for it.
#[derive(Debug)]
pub(crate) struct Asking<Q, A> {
    questions: mpsc::Sender<Question<Q, A>>,
    place: Option<OwnedSemaphorePermit>,
}

/// Nobody waits for the work any more: whoever asked for it is gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct InVain;

impl<Q, A> Asking<Q, A> {
    /// Waits for an answer, without a place. Call it from the thread of the work.
    pub(crate) fn ask(&mut self, question: Q) -> Result<A, InVain> {
        self.place = None;
        let (tell, told) = oneshot::channel();
        let asked = self.questions.blocking_send((question, tell));
        asked.map_err(|_unasked| InVain)?;
        let (answer, place) = told.blocking_recv().map_err(|_gone| InVain)?;
        self.place = Some(place);
        Ok(answer)
    }

    /// Whether it is any use to go on.
    pub(crate) fn go_on(&self) -> Result<(), InVain> {
        if self.questions.is_closed() {
            Err(InVain)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::sync_channel;
    use std::time::Duration;

    use tokio::sync::Notify;
    use tokio::time::timeout;

    use super::*;

    const A_MOMENT: Duration = Duration::from_millis(50);

    #[tokio::test]
    async fn a_panic_is_an_error_and_gives_its_place_back() {
        let cpu = Cpu::with_cores(1);
        for _ in 0..3 {
            let failed = cpu.run(Lane::Bulk, || panic!("a bug")).await;
            assert!(failed.is_err());
        }
        assert_eq!(cpu.run(Lane::Bulk, || 7).await.unwrap(), 7);
    }

    #[tokio::test]
    async fn a_full_lane_keeps_nobody_waiting_in_another() {
        let cpu = Cpu::with_cores(1);
        let lanes = [
            Lane::Interactive,
            Lane::Search,
            Lane::Settle,
            Lane::Index,
            Lane::Bulk,
            Lane::Meaning,
        ];
        for busy in lanes {
            let (finish, finished) = sync_channel::<()>(1);
            let work = cpu.run(busy, move || finished.recv().ok());
            let mut work = Box::pin(work);
            assert!(timeout(A_MOMENT, &mut work).await.is_err());
            for other in lanes {
                let waits = timeout(A_MOMENT, cpu.run(other, || ())).await.is_err();
                assert_eq!(waits, other == busy, "{other:?} beside {busy:?}");
            }
            finish.send(()).unwrap();
            work.await.unwrap();
        }
    }

    /// Whoever reads page after page asks for a turn for each piece. A question that came meanwhile has asked before.
    #[tokio::test]
    async fn a_question_goes_before_the_next_piece() {
        let cpu = Cpu::with_cores(1);
        let done = Arc::new(std::sync::Mutex::new(Vec::new()));
        let does = |what: &'static str| {
            let done = Arc::clone(&done);
            move || done.lock().unwrap().push(what)
        };
        let (began, asked) = (Notify::new(), Notify::new());
        let pages = async {
            let (finish, finished) = sync_channel::<()>(1);
            let mut piece = Box::pin(cpu.run(Lane::Meaning, move || finished.recv().ok()));
            assert!(timeout(A_MOMENT, &mut piece).await.is_err());
            began.notify_one();
            asked.notified().await;
            finish.send(()).unwrap();
            piece.await.unwrap();
            cpu.run(Lane::Meaning, does("piece")).await.unwrap();
        };
        let question = async {
            began.notified().await;
            let mut question = Box::pin(cpu.run(Lane::Meaning, does("question")));
            assert!(timeout(A_MOMENT, &mut question).await.is_err());
            asked.notify_one();
            question.await.unwrap();
        };
        tokio::join!(pages, question);
        assert_eq!(*done.lock().unwrap(), ["question", "piece"]);
    }

    #[tokio::test]
    async fn whoever_stops_waiting_takes_no_place() {
        let cpu = Cpu::with_cores(1);
        let (finish, finished) = sync_channel::<()>(1);
        // Given up while it runs: it goes on, and its place is taken until it is done.
        let work = cpu.run(Lane::Index, move || finished.recv().ok());
        assert!(timeout(A_MOMENT, work).await.is_err());
        // Given up before it runs.
        let never = cpu.run(Lane::Index, || panic!("nobody waits for this"));
        assert!(timeout(A_MOMENT, never).await.is_err());
        finish.send(()).unwrap();
        cpu.run(Lane::Index, || ()).await.unwrap();
    }

    /// One place, and two that ask each other's questions: they would wait for ever if either kept it.
    #[tokio::test]
    async fn whoever_asks_gives_its_place_away_meanwhile() {
        let cpu = Cpu::with_cores(1);
        let double = |number: u32| async move { Ok::<_, CpuPanic>(number * 2) };
        let sum = |asking: &mut Asking<u32, u32>| {
            let answers: Result<Vec<u32>, InVain> = (1..=3).map(|n| asking.ask(n)).collect();
            answers.unwrap().iter().sum::<u32>()
        };
        let through_the_lane = |number: u32| {
            let cpu = cpu.clone();
            async move { cpu.run(Lane::Search, move || number * 2).await }
        };
        let (one, other) = tokio::join!(
            cpu.converse(Lane::Search, sum, double),
            cpu.converse(Lane::Search, sum, through_the_lane),
        );
        assert_eq!((one.unwrap(), other.unwrap()), (12, 12));
        assert_eq!(cpu.search.available_permits(), 1);
    }

    #[tokio::test]
    async fn work_that_nobody_waits_for_is_told_when_it_asks() {
        let cpu = Cpu::with_cores(1);
        let (tell, told) = sync_channel(1);
        let was_asked = Notify::new();
        let work = cpu.converse(
            Lane::Search,
            move |asking: &mut Asking<(), ()>| {
                assert_eq!(asking.go_on(), Ok(()));
                tell.send(asking.ask(())).unwrap();
                // Whoever goes takes the question with them first, and the way to them a moment later.
                while asking.go_on().is_ok() {
                    std::thread::yield_now();
                }
                tell.send(asking.go_on()).unwrap();
            },
            |()| {
                was_asked.notify_one();
                std::future::pending::<Result<(), CpuPanic>>()
            },
        );
        tokio::select! {
            _ = work => panic!("nobody has answered"),
            () = was_asked.notified() => {}
        }
        let after = spawn_blocking(move || [told.recv().unwrap(), told.recv().unwrap()]);
        assert_eq!(after.await.unwrap(), [Err(InVain), Err(InVain)]);
        cpu.run(Lane::Search, || ()).await.unwrap();

        let fails = cpu.converse(
            Lane::Search,
            |asking: &mut Asking<(), ()>| asking.ask(()),
            |()| async { Err::<(), _>(anyhow::anyhow!("no database")) },
        );
        assert!(fails.await.is_err());
        let panics = cpu.converse(
            Lane::Search,
            |_: &mut Asking<(), ()>| panic!("a bug"),
            |()| async { Ok::<_, CpuPanic>(()) },
        );
        assert!(panics.await.is_err());
        cpu.run(Lane::Search, || ()).await.unwrap();
    }

    #[test]
    fn every_lane_has_a_place_on_the_smallest_machine_and_a_large_one_has_a_limit() {
        for (cores, interactive, settle) in [(1, 1, 1), (4, 4, 1), (16, 8, 4)] {
            let cpu = Cpu::with_cores(cores);
            assert_eq!(cpu.interactive.available_permits(), interactive);
            assert_eq!(cpu.search.available_permits(), interactive);
            assert_eq!(cpu.settle.available_permits(), settle);
            assert_eq!(cpu.index.available_permits(), 1);
            assert_eq!(cpu.bulk.available_permits(), 1);
            assert_eq!(cpu.meaning.available_permits(), 1);
        }
    }
}
