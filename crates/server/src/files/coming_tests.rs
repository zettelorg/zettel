use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::sync::oneshot;
use zettel_api::{ApiErrorCode, FileId, FileKind};

use super::*;

const LINE: Room = Room {
    running: 1,
    waiting: 1,
};

fn wanted(address: &str) -> Wanted {
    Wanted {
        user: UserId(uuid::Uuid::nil()),
        token: None,
        workspace: WorkspaceId(uuid::Uuid::nil()),
        page: PageId(uuid::Uuid::nil()),
        url: address.parse().unwrap(),
        name: None,
        showing: Showing::AtTheEnd,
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

/// The places of a test, and how many fetches have begun there.
struct Desk {
    coming: Coming,
    tasks: TaskTracker,
    begun: AtomicUsize,
}

impl Desk {
    fn new() -> Self {
        Self {
            coming: Coming::for_line(LINE),
            tasks: TaskTracker::new(),
            begun: AtomicUsize::new(0),
        }
    }

    /// Asks for something whose fetch does this, if there is one.
    fn ask<F>(&self, wanted: Wanted, fetch: F) -> Result<Asked, AppError>
    where
        F: Future<Output = Result<UploadedFile, AppError>> + Send + 'static,
    {
        self.coming.ask(wanted, &self.tasks, || {
            self.begun.fetch_add(1, Ordering::Relaxed);
            Ok(fetch)
        })
    }

    fn begun(&self) -> usize {
        self.begun.load(Ordering::Relaxed)
    }

    fn is_empty(&self) -> bool {
        self.coming.fetches().is_empty()
    }
}

fn first(asked: Result<Asked, AppError>) -> Answer {
    match asked.unwrap() {
        Asked::First(answer) => answer,
        Asked::Again(_) => panic!("somebody has asked for it before"),
    }
}

fn again(asked: Result<Asked, AppError>) -> Answer {
    match asked.unwrap() {
        Asked::Again(answer) => answer,
        Asked::First(_) => panic!("it is fetched a second time"),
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

#[tokio::test]
async fn whoever_asks_for_the_same_waits_for_the_one_that_is_coming() {
    let desk = Desk::new();
    let (tell, fetch) = held();
    // Whoever asked first has given up.
    drop(first(desk.ask(wanted("https://example.org/a"), fetch)));
    assert_eq!(desk.coming.waiting(), 0);
    let waits = [(); 2].map(|()| {
        let nothing = std::future::pending();
        again(desk.ask(wanted("https://example.org/a"), nothing))
    });
    assert_eq!((desk.begun(), desk.coming.waiting()), (1, 2));
    let file = file();
    assert!(tell.send(Ok(file.clone())).is_ok());
    for answer in waits {
        assert_eq!(answer.told().await.unwrap(), file);
    }
    assert!(desk.is_empty());
    // It is over, so this is another one.
    drop(first(
        desk.ask(wanted("https://example.org/a"), async { Ok(file) }),
    ));
}

#[tokio::test]
async fn everybody_hears_why_nothing_came() {
    let desk = Desk::new();
    let (tell, fetch) = held();
    let one = first(desk.ask(wanted("https://example.org/a"), fetch));
    let other = again(desk.ask(wanted("https://example.org/a"), std::future::pending()));
    assert!(
        tell.send(Err(AppError::bad_request("it is gone").about("url")))
            .is_ok()
    );
    let expected = ApiError::bad_request("it is gone").about("url".to_owned());
    for answer in [one, other] {
        assert_eq!(answer.told().await.unwrap_err(), expected);
    }
}

#[tokio::test]
async fn what_differs_in_anything_is_another_request() {
    let desk = Desk::new();
    let same = || wanted("https://example.org/a");
    let name = FileName::try_from("b".to_owned()).ok();
    for other in [
        same(),
        wanted("https://example.org/a?b"),
        Wanted {
            user: UserId::generate(),
            ..same()
        },
        Wanted {
            token: Some(ApiTokenId::generate()),
            ..same()
        },
        Wanted {
            workspace: WorkspaceId::generate(),
            ..same()
        },
        Wanted {
            page: PageId::generate(),
            ..same()
        },
        Wanted { name, ..same() },
        Wanted {
            showing: Showing::NotYet,
            ..same()
        },
    ] {
        drop(first(desk.ask(other, std::future::pending())));
    }
    assert_eq!(desk.begun(), 8);
}

/// Whatever becomes of a fetch, nobody waits for one that is not there.
#[tokio::test]
async fn a_fetch_that_panics_is_forgotten() {
    let desk = Desk::new();
    let asked = desk.ask(wanted("https://example.org/a"), async { panic!("a bug") });
    let refused = first(asked).told().await.unwrap_err();
    assert_eq!(refused.code(), ApiErrorCode::Internal);
    assert!(desk.is_empty());
}

#[tokio::test]
async fn there_are_only_so_many_and_one_that_is_refused_leaves_nothing() {
    let desk = Desk::new();
    let one = |number: usize| wanted(&format!("https://example.org/{number}"));
    for number in 0..desk.coming.most {
        drop(first(desk.ask(one(number), std::future::pending())));
    }
    let full = desk.ask(one(desk.coming.most), std::future::pending());
    assert!(matches!(full, Err(AppError::RateLimited { .. })));
    // Whoever waits for one that is there takes no place.
    drop(again(desk.ask(one(0), std::future::pending())));

    let desk = Desk::new();
    let refuses = || Err::<std::future::Pending<_>, _>(AppError::PageBusy);
    let refused = desk.coming.ask(one(0), &desk.tasks, refuses);
    assert!(matches!(refused, Err(AppError::PageBusy)));
    assert!(desk.is_empty());
}
