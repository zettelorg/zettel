//! What holds for every request, whatever the route.

mod once;
mod origin;
mod time_limit;

use anyhow::Result;
use axum::http::Method;
use zettel_api::ApiErrorCode;
use zettel_test_support::TestDb;

use crate::support::App;

/// The largest body the server reads: 1 MiB.
const LIMIT: usize = 1024 * 1024;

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
