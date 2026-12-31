//! In what order a request is refused, on one route that can refuse in every way.

use anyhow::Result;
use axum::http::{Method, header};
use zettel_api::{ApiErrorCode, TokenScope, WorkspaceId};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::World;

use crate::support::App;

/// Everything about the first request is wrong; each later one gets one more thing right.
#[tokio::test]
async fn who_comes_before_where_before_whether_before_what() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    let (own, junk) = (
        format!("/api/workspaces/{}/members/junk", world.a.id.0),
        "/api/workspaces/junk/members/junk",
    );
    let change = |uri: &str| app.call(Method::PATCH, uri).json("not json");

    let nobody = change(junk).send().await?;
    assert_eq!(nobody.refused_as()?, (401, ApiErrorCode::Unauthenticated));
    let nowhere = change(junk).cookie(&world.a.guest).send().await?;
    assert_eq!(nowhere.refused_as()?, (404, ApiErrorCode::NotFound));
    let guest = change(&own).cookie(&world.a.guest).send().await?;
    assert_eq!(guest.refused_as()?, (403, ApiErrorCode::Forbidden));
    let bad_path = change(&own).cookie(&world.a.admin).send().await?;
    assert_eq!(bad_path.refused_as()?, (400, ApiErrorCode::BadRequest));
    let error = bad_path.error()?;
    assert_eq!(error.field.as_deref(), Some("user_id"));
    assert!(error.message.contains("an id looks like"), "{error:?}");
    let good_path = own.replace("junk", &world.a.member.id.0.to_string());
    let bad_body = change(&good_path).cookie(&world.a.admin).send().await?;
    assert_eq!(bad_body.refused_as()?, (400, ApiErrorCode::BadRequest));
    assert!(bad_body.error()?.message.contains("line 1"), "{bad_body:?}");
    db.close().await
}

#[tokio::test]
async fn a_malformed_workspace_id_is_like_an_unknown_one() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    let mut bodies = Vec::new();
    let unknown = WorkspaceId::generate().0.to_string();
    let braced = format!("%7B{}%7D", world.a.id.0);
    for id in [unknown.as_str(), "junk", "%00", "%ff", &braced] {
        let uri = format!("/api/workspaces/{id}");
        let answer = app
            .call(Method::GET, &uri)
            .cookie(&world.a.owner)
            .send()
            .await?;
        assert_eq!(answer.refused_as()?, (404, ApiErrorCode::NotFound), "{id}");
        bodies.push(answer.body);
    }
    bodies.dedup();
    assert_eq!(bodies.len(), 1, "{bodies:?}");
    db.close().await
}

/// The cookie of an owner next to a header that is no use.
#[tokio::test]
async fn a_cookie_next_to_an_authorization_header_does_not_open_a_workspace() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    for uri in ["/api/me", &format!("/api/workspaces/{}", world.a.id.0)] {
        let call = app.call(Method::PATCH, uri).cookie(&world.a.owner);
        let answer = call.header(header::AUTHORIZATION, "junk").send().await?;
        assert_eq!(
            answer.refused_as()?,
            (401, ApiErrorCode::Unauthenticated),
            "{uri}"
        );
    }
    db.close().await
}

/// A token of an owner who was demoted no longer manages the workspace, whatever its scope.
#[tokio::test]
async fn a_token_never_does_more_than_its_owner() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let secret = world
        .a
        .api_token(&db, &world.a.member, TokenScope::Admin)
        .await?;
    let uri = format!("/api/workspaces/{}/invites", world.a.id.0);
    let call = App::new(&db).call(Method::GET, &uri);
    let answer = call
        .header(header::AUTHORIZATION, format!("Bearer {secret}"))
        .send()
        .await?;
    assert_eq!(answer.refused_as()?, (403, ApiErrorCode::Forbidden));
    db.close().await
}
