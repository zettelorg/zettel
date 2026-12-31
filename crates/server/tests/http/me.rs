//! How a request body is refused, on `PATCH /api/me`.

use anyhow::Result;
use axum::http::Method;
use zettel_api::{ApiErrorCode, InstanceRole};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::Actor;

use crate::support::App;

#[tokio::test]
async fn a_body_that_is_not_acceptable_is_400_and_says_why() -> Result<()> {
    let db = TestDb::new().await?;
    let ana = Actor::create(db.pool(), "Ana", InstanceRole::User).await?;
    let app = App::new(&db);
    let too_long = format!(r#"{{"display_name":"{}"}}"#, "x".repeat(101));
    let name = Some("display_name");
    // Where no part of it can be named.
    let all = Some("body");
    for (body, why, field) in [
        (r#"{"display_name":"   "}"#, "must not be empty", name),
        (r#"{"display_name":"a\u0000b"}"#, "control characters", name),
        (too_long.as_str(), "at most 100 characters", name),
        ("{}", "missing field `display_name`", name),
        (
            r#"{"display_nam":"x"}"#,
            "did you mean `display_name`?",
            Some("display_nam"),
        ),
        (
            r#"{"display_name":"x","title":"y"}"#,
            "`title` is not known here",
            Some("title"),
        ),
        (r#"{"display_name":"x"} y"#, "trailing characters", all),
        ("not json", "expected", all),
        ("", "EOF", all),
    ] {
        let call = app.call(Method::PATCH, "/api/me").cookie(&ana).json(body);
        let answer = call.send().await?;
        assert_eq!(
            answer.refused_as()?,
            (400, ApiErrorCode::BadRequest),
            "{body}"
        );
        let error = answer.error()?;
        assert!(error.message.contains(why), "{body}: {error:?}");
        assert_eq!(error.field.as_deref(), field, "{body}");
    }
    let names = db.texts("SELECT display_name FROM users", &[]).await?;
    assert_eq!(names, [Some("Ana".to_owned())], "nothing was stored");
    db.close().await
}

/// Someone who is not signed in learns nothing from their body.
#[tokio::test]
async fn being_signed_out_is_reported_before_a_bad_body() -> Result<()> {
    let db = TestDb::new().await?;
    let call = App::new(&db)
        .call(Method::PATCH, "/api/me")
        .json("not json");
    let answer = call.send().await?;
    assert_eq!(answer.refused_as()?, (401, ApiErrorCode::Unauthenticated));
    db.close().await
}

/// The path has to reach into the tagged part of a body.
#[tokio::test]
async fn an_error_inside_an_account_names_the_whole_path() -> Result<()> {
    let db = TestDb::new().await?;
    let app = App::new(&db);
    let token = "ab".repeat(32);
    let with = r#""with":{"email":"no address","display_name":"Ana","password":"correct horse"}"#;
    let body = format!(r#"{{"token":"{token}","account":{{"kind":"new",{with}}}}}"#);
    let call = app
        .call(Method::POST, "/api/auth/invites/accept")
        .json(body);
    let error = call.send().await?.error()?;
    assert_eq!(error.code, ApiErrorCode::BadRequest);
    assert_eq!(
        error.field.as_deref(),
        Some("account.with.email"),
        "{error:?}"
    );
    db.close().await
}

#[tokio::test]
async fn a_body_that_is_too_large_is_413() -> Result<()> {
    let db = TestDb::new().await?;
    let ana = Actor::create(db.pool(), "Ana", InstanceRole::User).await?;
    let body = format!(r#"{{"display_name":"{}"}}"#, "x".repeat(3 * 1024 * 1024));
    let call = App::new(&db).call(Method::PATCH, "/api/me").cookie(&ana);
    let answer = call.json(body).send().await?;
    assert_eq!(answer.refused_as()?, (413, ApiErrorCode::PayloadTooLarge));
    db.close().await
}
