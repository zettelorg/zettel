//! An admin through the provider's group, as the routes see one.

use anyhow::{Result, bail};
use axum::http::{Method, header};
use zettel_api::{ApiErrorCode, InstanceRole, SessionState, TokenScope};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{ISSUER, World};

use crate::support::{Answer, App};

fn is_forbidden(answer: &Answer) -> Result<bool> {
    Ok(!answer.is_stub
        && !answer.status.is_success()
        && answer.refused_as()? == (403, ApiErrorCode::Forbidden))
}

/// `crates/db` has the whole table of roles and sessions. This shows that the routes ask it.
#[tokio::test]
async fn the_group_opens_admin_routes_only_to_sessions_from_the_provider() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    let with_password = &world.a.owner;
    with_password
        .connect(db.pool(), ISSUER, Some("admins"))
        .await?;
    let at_provider = with_password.elsewhere(db.pool()).await?;
    at_provider.began_at(db.pool(), ISSUER).await?;

    for (actor, role) in [
        (with_password, InstanceRole::User),
        (&at_provider, InstanceRole::Admin),
        (&world.instance_admin, InstanceRole::Admin),
    ] {
        let session = app.call(Method::GET, "/api/session").cookie(actor);
        let SessionState::Authenticated { me } = session.send().await?.json()? else {
            bail!("not signed in");
        };
        assert_eq!(me.instance_role, role, "{}", actor.email);
        let users = app.call(Method::GET, "/api/admin/users").cookie(actor);
        let forbidden = is_forbidden(&users.send().await?)?;
        assert_eq!(forbidden, role == InstanceRole::User, "{}", actor.email);
    }

    // The person's API token is never an admin of the server.
    let token = world
        .a
        .api_token(&db, with_password, TokenScope::Admin)
        .await?;
    let users = app
        .call(Method::GET, "/api/admin/users")
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    assert!(is_forbidden(&users.send().await?)?);
    db.close().await
}
