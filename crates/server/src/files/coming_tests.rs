use std::sync::Mutex as Shared;

use tokio::sync::oneshot;
use zettel_api::{ApiErrorCode, ApiTokenId, FileId, FileKind, PageId};
use zettel_db::NamedChange;
use zettel_test_support::passes;

use super::super::patience::{A_MOMENT, PATIENT, Patience};
use super::super::put::Showing;
use super::*;

/// As `fetch_file` has them.
type Asked = Wanted<(PageId, Showing)>;
type Fetches = Coming<Asked, NamedChange, UploadedFile>;
type Fetching = Fetch<NamedChange, UploadedFile>;

const LINE: Room = Room {
    running: 1,
    waiting: 1,
};

const HERE: &str = "https://example.org/a";

/// What the request of somebody has time for.
const LONG: Duration = Duration::from_secs(20);

fn wanted(address: &str) -> Asked {
    Wanted {
        user: UserId(uuid::Uuid::nil()),
        came_with: CameWith::Token(ApiTokenId(uuid::Uuid::nil())),
        workspace: WorkspaceId(uuid::Uuid::nil()),
        goes: (PageId(uuid::Uuid::nil()), Showing::AtTheEnd),
        url: address.parse().unwrap(),
        name: None,
    }
}

fn file() -> UploadedFile {
    UploadedFile {
        id: FileId::generate(),
        name: FileName::try_from("a.txt".to_owned()).unwrap(),
        kind: FileKind::Document,
        size_bytes: 1,
        markdown: "[a.txt](zettel:file/x)".to_owned(),
    }
}

fn gone() -> AppError {
    AppError::bad_request("it is gone").about("url")
}

/// The places of a test, and the names of the fetches that have begun there.
struct Desk {
    coming: Fetches,
    patience: Patience,
    tasks: TaskTracker,
    begun: Shared<Vec<NamedChange>>,
}

impl Desk {
    fn new() -> Self {
        Self {
            coming: Coming::for_line(LINE),
            patience: Patience::default(),
            tasks: TaskTracker::new(),
            begun: Shared::default(),
        }
    }

    /// Asks for something, with a name of its own, whose fetch does this if there is to be one.
    fn ask<F>(&self, wanted: Asked, fetch: F) -> Result<Arc<Fetching>, AppError>
    where
        F: Future<Output = Result<UploadedFile, AppError>> + Send + 'static,
    {
        let asked = (wanted, NamedChange::generate());
        self.coming.ask(asked, &self.tasks, |name| {
            self.begun.lock().unwrap().push(name);
            Ok(fetch)
        })
    }

    /// Joins the fetch that is there.
    fn join(&self, wanted: Asked) -> Arc<Fetching> {
        let before = self.begun().len();
        let fetch = self.ask(wanted, std::future::pending()).unwrap();
        assert_eq!(self.begun().len(), before, "it is fetched a second time");
        fetch
    }

    async fn told(&self, fetch: &Fetching) -> Option<Told<UploadedFile>> {
        self.told_to(wanted(HERE).user, fetch).await
    }

    async fn told_to(&self, user: UserId, fetch: &Fetching) -> Option<Told<UploadedFile>> {
        let waits = self.patience.begin(user, Instant::now() + LONG);
        waits.told(fetch).await
    }

    fn begun(&self) -> Vec<NamedChange> {
        self.begun.lock().unwrap().clone()
    }
}

/// A fetch that ends when the test says how.
fn held() -> (
    oneshot::Sender<Result<UploadedFile, AppError>>,
    impl Future<Output = Result<UploadedFile, AppError>> + Send + 'static,
) {
    let (tell, told) = oneshot::channel();
    (tell, async move { told.await.unwrap() })
}

#[tokio::test(start_paused = true)]
async fn whoever_asks_for_the_same_waits_for_the_one_that_is_coming() {
    let desk = Desk::new();
    let (tell, fetch) = held();
    // Whoever asked first has given up.
    drop(desk.ask(wanted(HERE), fetch).unwrap());
    assert_eq!(desk.coming.waiting(), 0);
    let waits = [(); 2].map(|()| desk.join(wanted(HERE)));
    assert_eq!(desk.coming.waiting(), 2);
    let file = file();
    assert!(tell.send(Ok(file.clone())).is_ok());
    for fetch in &waits {
        assert_eq!(desk.told(fetch).await.unwrap().unwrap(), file);
        assert_eq!(fetch.name(), desk.begun()[0]);
    }
}

/// Three slow files would take all the places that the programs of an account have.
#[tokio::test(start_paused = true)]
async fn one_of_an_account_waits_long_and_the_others_a_moment() {
    let desk = Desk::new();
    let fetch = desk.ask(wanted(HERE), std::future::pending()).unwrap();
    let after = async |user: UserId| {
        let began = Instant::now();
        assert!(desk.told_to(user, &fetch).await.is_none());
        began.elapsed()
    };
    let (ana, ben) = (UserId::generate(), UserId::generate());
    let long = LONG;
    let waited = tokio::join!(after(ana), after(ana), after(ana), after(ben));
    assert_eq!(waited, (long, A_MOMENT, A_MOMENT, long));
    // The place is free again.
    assert_eq!(after(ana).await, long);

    // Nor do many accounts take all connections.
    let many = (0..=PATIENT).map(|_| after(UserId::generate()));
    let waited = futures_util::future::join_all(many).await;
    let patient = waited.iter().filter(|it| **it == long).count();
    assert_eq!((patient, waited.len()), (PATIENT, PATIENT + 1));
}

/// A file often comes after its request was given up and before the next one.
#[tokio::test(start_paused = true)]
async fn what_nobody_has_heard_is_kept_for_a_while() {
    let desk = Desk::new();
    let file = file();
    let done = |file: &UploadedFile| std::future::ready(Ok(file.clone()));
    let first = desk.ask(wanted(HERE), done(&file)).unwrap();
    assert!(desk.told(&first).await.is_some());
    // They were cut off before they could say that they have heard it.
    drop(first);
    passes(FILE_KEPT / 2).await;
    let second = desk.join(wanted(HERE));
    assert_eq!(desk.told(&second).await.unwrap().unwrap(), file);
    second.mark_heard();
    // So this is a wish for another one, under a name of its own.
    let third = desk.ask(wanted(HERE), done(&file)).unwrap();
    assert!(desk.told(&third).await.is_some());
    passes(FILE_KEPT).await;
    drop(desk.ask(wanted(HERE), done(&file)).unwrap());
    let begun = desk.begun();
    assert_eq!(begun.len(), 3);
    assert!(begun[0] != begun[1] && begun[1] != begun[2]);
}

/// One of two waits longer and hears of the file. The other one was told to ask again, and must not get a second file then.
#[tokio::test(start_paused = true)]
async fn whoever_was_told_to_ask_again_finds_the_file_that_somebody_else_has_heard_of() {
    let desk = Desk::new();
    let (tell, fetch) = held();
    let one = desk.ask(wanted(HERE), fetch).unwrap();
    let other = desk.join(wanted(HERE));
    let file = file();
    let (first, second) = tokio::join!(desk.told(&one), async {
        let second = desk.told(&other).await;
        assert!(tell.send(Ok(file.clone())).is_ok());
        second
    });
    assert_eq!(first.unwrap().unwrap(), file);
    one.mark_heard();
    assert_eq!(second, None);
    drop(other);
    // They were busy with something else, and come twice.
    passes(FILE_KEPT / 2).await;
    for _ in 0..2 {
        let again = desk.join(wanted(HERE));
        assert_eq!(desk.told(&again).await.unwrap().unwrap(), file);
        again.mark_heard();
    }
    passes(FILE_KEPT).await;
    drop(desk.ask(wanted(HERE), std::future::pending()).unwrap());
    assert_eq!(desk.begun().len(), 2);
}

/// Something may be stored under that name, so whoever asks again gets only what is missing.
#[tokio::test(start_paused = true)]
async fn what_came_to_nothing_begins_again_under_the_same_name() {
    let desk = Desk::new();
    let (tell, fetch) = held();
    let one = desk.ask(wanted(HERE), fetch).unwrap();
    let other = desk.join(wanted(HERE));
    assert!(tell.send(Err(gone())).is_ok());
    let expected = ApiError::bad_request("it is gone").about("url".to_owned());
    for fetch in [&one, &other] {
        assert_eq!(desk.told(fetch).await.unwrap().unwrap_err(), expected);
    }
    // Not before somebody has heard why.
    desk.join(wanted(HERE)).mark_heard();
    let (tell, fetch) = held();
    let again = desk.ask(wanted(HERE), fetch).unwrap();
    // That somebody else has heard of the first one says nothing about this one.
    other.mark_heard();
    let joined = desk.join(wanted(HERE));
    let file = file();
    assert!(tell.send(Ok(file.clone())).is_ok());
    for fetch in [&again, &joined] {
        assert_eq!(desk.told(fetch).await.unwrap().unwrap(), file);
    }
    let begun = desk.begun();
    assert_eq!(begun.len(), 2);
    assert_eq!(begun[0], begun[1]);
}

#[tokio::test]
async fn what_differs_in_anything_is_another_request() {
    let desk = Desk::new();
    let same = || wanted(HERE);
    let name = FileName::try_from("b".to_owned()).ok();
    let session = zettel_api::SessionId::generate();
    for other in [
        same(),
        wanted("https://example.org/a?b"),
        Wanted {
            user: UserId::generate(),
            ..same()
        },
        Wanted {
            came_with: CameWith::Token(ApiTokenId::generate()),
            ..same()
        },
        Wanted {
            came_with: CameWith::Session(session),
            ..same()
        },
        // The same person at another browser: the first one may sign out meanwhile.
        Wanted {
            came_with: CameWith::Session(zettel_api::SessionId::generate()),
            ..same()
        },
        Wanted {
            workspace: WorkspaceId::generate(),
            ..same()
        },
        Wanted {
            goes: (PageId::generate(), Showing::AtTheEnd),
            ..same()
        },
        Wanted { name, ..same() },
        Wanted {
            goes: (same().goes.0, Showing::NotYet),
            ..same()
        },
    ] {
        drop(desk.ask(other, std::future::pending()).unwrap());
    }
    assert_eq!(desk.begun().len(), 10);
}

/// Whatever becomes of a fetch, nobody waits for one that is not there.
#[tokio::test(start_paused = true)]
async fn a_fetch_that_panics_is_forgotten() {
    let desk = Desk::new();
    let asked = desk.ask(wanted(HERE), async { panic!("a bug") }).unwrap();
    let refused = desk.told(&asked).await.unwrap().unwrap_err();
    assert_eq!(refused.code(), ApiErrorCode::Internal);
    drop(desk.ask(wanted(HERE), std::future::pending()).unwrap());
    assert_eq!(desk.begun().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn there_are_only_so_many_and_the_oldest_that_has_ended_goes_first() {
    let desk = Desk::new();
    let one = |number: usize| wanted(&format!("https://example.org/{number}"));
    let most = desk.coming.most;
    // The first two end, one after the other, and all others go on.
    for number in 0..2 {
        let fetch = desk.ask(one(number), std::future::ready(Err(gone())));
        assert!(desk.told(&fetch.unwrap()).await.is_some());
        passes(Duration::from_secs(1)).await;
    }
    for number in 2..=most {
        drop(desk.ask(one(number), std::future::pending()).unwrap());
    }
    // The second one is still known, and goes for the next.
    drop(desk.join(one(1)));
    drop(desk.ask(one(most + 1), std::future::pending()).unwrap());
    let full = desk.ask(one(0), std::future::pending());
    assert!(matches!(full, Err(AppError::RateLimited { .. })));
    // Whoever waits for one that is there takes no place.
    drop(desk.join(one(2)));

    let desk = Desk::new();
    let refuses = |_: NamedChange| Err::<std::future::Pending<_>, _>(AppError::PageBusy);
    let asked = (one(0), NamedChange::generate());
    let refused = desk.coming.ask(asked, &desk.tasks, refuses);
    assert!(matches!(refused, Err(AppError::PageBusy)));
    assert!(desk.coming.fetches().is_empty());
}
