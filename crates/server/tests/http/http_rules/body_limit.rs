//! How large the body of a request may be.

use anyhow::Result;
use axum::http::Method;
use zettel_api::ApiErrorCode;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, World};

use crate::support::App;

/// The largest body the server reads: 1 MiB.
pub(super) const LIMIT: usize = 1024 * 1024;

#[tokio::test]
async fn a_body_over_the_limit_is_a_typed_413() -> Result<()> {
    let db = TestDb::new().await?;
    let app = App::new(&db);
    let login = |size: usize| {
        let call = app.call(Method::POST, "/api/auth/login");
        // White space is valid JSON, so only the size and the missing value can be wrong.
        call.json(" ".repeat(size)).send()
    };
    let fits = login(LIMIT).await?;
    assert_eq!(fits.refused_as()?, (400, ApiErrorCode::BadRequest));
    let too_large = login(LIMIT + 1).await?;
    assert_eq!(
        too_large.refused_as()?,
        (413, ApiErrorCode::PayloadTooLarge)
    );
    assert_eq!(too_large.error()?.message, "the request body is too large");
    db.close().await
}

/// The content of a page, in blocks or as Markdown.
const PAGE_LIMIT: usize = 8 * LIMIT;

#[tokio::test]
async fn a_page_and_a_file_may_be_larger() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let app = App::new(&db);
    let (workspace, page) = (world.a.id.0, pages.root.0);
    let page = format!("/api/workspaces/{workspace}/pages/{page}");
    let is_too_large = async |method: Method, route: &str, size: usize| {
        let call = app.call(method, &format!("{page}/{route}"));
        let call = call.cookie(&world.a.member);
        let sent = if route.starts_with("files?") {
            call.bytes(vec![b'x'; size])
        } else {
            call.json(" ".repeat(size))
        };
        let answer = sent.send().await?;
        let is_too_large = answer.status == 413;
        if is_too_large {
            assert_eq!(answer.refused_as()?.1, ApiErrorCode::PayloadTooLarge);
        }
        anyhow::Ok(is_too_large)
    };
    for route in ["body", "markdown"] {
        assert!(
            !is_too_large(Method::PUT, route, PAGE_LIMIT).await?,
            "{route}"
        );
        assert!(
            is_too_large(Method::PUT, route, PAGE_LIMIT + 1).await?,
            "{route}"
        );
    }
    let upload = "files?name=notes.txt";
    assert!(!is_too_large(Method::POST, upload, 2 * LIMIT).await?);
    for route in ["files/copy", "body/recover", "move"] {
        assert!(
            is_too_large(Method::POST, route, LIMIT + 1).await?,
            "{route}"
        );
    }
    db.close().await
}
