//! What the tests of files have in common.

use anyhow::Result;
use axum::http::{HeaderName, Method, StatusCode};
use zettel_api::{FileId, PageId, StoredFile};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, BodyWorld, PageWorld, World};

use crate::support::{Answer, App, Call};

pub(super) const PNG: &[u8] = b"\x89PNG\r\n\x1a\n0123456789";
pub(super) const SVG: &[u8] = b"<svg xmlns='http://www.w3.org/2000/svg'><script>1</script></svg>";

pub(super) struct Stage {
    pub(super) db: TestDb,
    pub(super) app: App,
    pub(super) world: World,
    pub(super) pages: PageWorld,
    pub(super) bodies: BodyWorld,
}

impl Stage {
    pub(super) async fn new() -> Result<Self> {
        let db = TestDb::new().await?;
        let world = World::create(&db).await?;
        let pages = PageWorld::create(&db, &world.a).await?;
        Ok(Self {
            bodies: BodyWorld::create(&db, &world.a, &pages).await?,
            pages,
            app: App::new(&db),
            world,
            db,
        })
    }

    /// A request by somebody at a browser about the files of a page.
    pub(super) fn call(&self, who: &Actor, method: Method, page: PageId, rest: &str) -> Call {
        let (workspace, page) = (self.world.a.id.0, page.0);
        let uri = format!("/api/workspaces/{workspace}/pages/{page}/files{rest}");
        self.app.call(method, &uri).cookie(who)
    }

    pub(super) async fn get(&self, who: &Actor, page: PageId, rest: &str) -> Result<Answer> {
        self.call(who, Method::GET, page, rest).send().await
    }

    /// Puts a file on a page as the member, who may write on it.
    pub(super) async fn upload(
        &self,
        page: PageId,
        name: &str,
        bytes: &[u8],
    ) -> Result<StoredFile> {
        let query = format!("?name={name}");
        let call = self.call(&self.world.a.member, Method::POST, page, &query);
        let answer = call.bytes(bytes).send().await?;
        assert_eq!(answer.status, StatusCode::CREATED);
        answer.json()
    }

    /// Downloads a file as the member.
    pub(super) async fn download(
        &self,
        (page, file): (PageId, FileId),
        query: &str,
        headers: &[(HeaderName, &str)],
    ) -> Result<Answer> {
        let rest = format!("/{}{query}", file.0);
        let mut call = self.call(&self.world.a.member, Method::GET, page, &rest);
        for (name, value) in headers {
            call = call.header(name.clone(), *value);
        }
        call.send().await
    }
}

/// The value of a header, or `None` if it is not there.
pub(super) fn header<'a>(answer: &'a Answer, name: &str) -> Option<&'a str> {
    answer.headers.get(name)?.to_str().ok()
}
