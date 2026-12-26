//! `GET /api/session`, and which credentials count as being signed in.

use anyhow::{Result, bail};
use axum::http::{Method, StatusCode, header};
use zettel_api::{ApiErrorCode, InstanceRole, SessionState, TokenScope};
use zettel_server::{Config, PublicUrl};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, World};

use crate::support::App;

#[tokio::test]
async fn the_state_goes_from_setup_to_signed_in() -> Result<()> {
    let db = TestDb::new().await?;
    let app = App::new(&db);
    let fresh = app.get("/api/session").await?;
    assert_eq!(fresh.status, StatusCode::OK);
    assert_eq!(&fresh.body[..], br#"{"state":"setup_required"}"#);

    let world = World::create(&db).await?;
    let anonymous = app.get("/api/session").await?;
    assert_eq!(&anonymous.body[..], br#"{"state":"anonymous"}"#);

    let answer = app.call(Method::GET, "/api/session").cookie(&world.both);
    let SessionState::Authenticated { me } = answer.send().await?.json()? else {
        bail!("not signed in");
    };
    assert_eq!(me.user_id, world.both.id);
    assert_eq!(me.email.as_str(), world.both.email);
    let slugs: Vec<&str> = me.workspaces.iter().map(|w| w.slug.as_str()).collect();
    assert_eq!(slugs, ["a", "b"]);
    db.close().await
}

#[tokio::test]
async fn without_a_database_it_is_503() -> Result<()> {
    let answer = App::without_database()?.get("/api/session").await?;
    assert_eq!(answer.refused_as()?, (503, ApiErrorCode::Unavailable));
    Ok(())
}

#[tokio::test]
async fn test_databases_do_not_share_a_session() -> Result<()> {
    let (one, two) = (TestDb::new().await?, TestDb::new().await?);
    assert_ne!(one.name(), two.name());
    let ana = Actor::create(one.pool(), "Ana", InstanceRole::User).await?;
    for (db, signed_in) in [(&one, true), (&two, false)] {
        let session = App::new(db).call(Method::GET, "/api/session").cookie(&ana);
        let state: SessionState = session.send().await?.json()?;
        assert_eq!(
            matches!(state, SessionState::Authenticated { .. }),
            signed_in
        );
    }
    one.close().await?;
    two.close().await
}

/// The cross-site rule lets a request with an `Authorization` header pass. If its cookie counted,
/// any junk in that header would switch the rule off.
#[tokio::test]
async fn an_authorization_header_hides_the_cookie() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    for junk in ["", "x", "Basic YTpi", "Bearer", "Bearer ztl_pat_00"] {
        let session = app
            .call(Method::GET, "/api/session")
            .cookie(&world.a.owner)
            .header(header::AUTHORIZATION, junk);
        let state: SessionState = session.send().await?.json()?;
        assert_eq!(state, SessionState::Anonymous, "{junk:?}");
    }
    db.close().await
}

/// A leaked token must not act as the person.
#[tokio::test]
async fn an_api_token_does_not_count_as_a_person() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let token = world
        .a
        .api_token(&db, &world.a.owner, TokenScope::Admin)
        .await?;
    let session = App::new(&db)
        .call(Method::GET, "/api/session")
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    let state: SessionState = session.send().await?.json()?;
    assert_eq!(state, SessionState::Anonymous);
    db.close().await
}

#[tokio::test]
async fn over_https_only_the_secure_cookie_counts() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let config = Config {
        public_url: PublicUrl::parse("https://notes.example.org")?,
        ..Config::for_tests()
    };
    let app = App::with_config(&db, config);
    let secret = &world.a.owner.session_token;
    for (name, signed_in) in [("__Host-zettel_session", true), ("zettel_session", false)] {
        let session = app
            .call(Method::GET, "/api/session")
            .header(header::COOKIE, format!("{name}={secret}"));
        let state: SessionState = session.send().await?.json()?;
        assert_eq!(
            matches!(state, SessionState::Authenticated { .. }),
            signed_in,
            "{name}"
        );
    }
    db.close().await
}

/// The response is encoded after the handler has run, so an encoding the server cannot offer must
/// not turn an answer into an error.
#[tokio::test]
async fn refusing_every_encoding_still_gets_an_answer() -> Result<()> {
    let db = TestDb::new().await?;
    for refusal in ["*;q=0", "identity;q=0"] {
        let session = App::new(&db)
            .call(Method::GET, "/api/session")
            .header(header::ACCEPT_ENCODING, refusal);
        assert_eq!(session.send().await?.status, StatusCode::OK, "{refusal}");
    }
    db.close().await
}
