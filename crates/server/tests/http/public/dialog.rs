//! Making, changing and ending a link, as the share dialog and the settings of the workspace do it.

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, CreatedPublicLink, PagePublicLink, PublicLink, PublicLinksAllowed, PublicPage,
    PublicReach, SecretUrl, WorkspacePublicLinks,
};
use zettel_server::{Config, PublicLinks as Switch};

use super::{Stage, page, visit};
use crate::support::{Answer, App};
use crate::tenancy::{send, uri};

/// The secret in an address, which has to be one of this server.
fn secret(address: &SecretUrl) -> Result<&str> {
    let secret = address
        .expose()
        .strip_prefix("http://localhost:8080/shared/");
    let secret = secret.with_context(|| address.expose().to_owned())?;
    assert_eq!(secret.len(), 64, "it has fewer than 256 bits: {secret}");
    Ok(secret)
}

#[tokio::test]
async fn a_page_is_published_changed_and_taken_back() -> Result<()> {
    let stage = Stage::new().await?;
    let (app, owner) = (&stage.app, &stage.world.a.owner);
    let link = uri(
        &stage.world.a,
        &format!("{}/public-link", page(stage.pages.root)),
    );
    let ask = async |method: Method, body: Value| -> Result<Answer> {
        send(app, owner, method, &link, body).await
    };
    let settings = |shows: &str, ends_at: Value| json!({ "shows": shows, "ends_at": ends_at });
    let now: PagePublicLink = ask(Method::GET, Value::Null).await?.json()?;
    assert_eq!((now.allowed, now.link), (PublicLinksAllowed::Yes, None));
    let none = ask(Method::PUT, settings("page", Value::Null)).await?;
    assert_eq!(none.refused_as()?, (404, ApiErrorCode::NotFound));
    for (body, field) in [
        (settings("page", json!("2020-01-01T00:00:00Z")), "ends_at"),
        (settings("everything", Value::Null), "shows"),
    ] {
        let wrong = ask(Method::POST, body).await?.error()?;
        assert_eq!(
            (wrong.code, wrong.field.as_deref()),
            (ApiErrorCode::BadRequest, Some(field))
        );
    }

    let made = ask(Method::POST, settings("page_and_below", Value::Null)).await?;
    assert_eq!(made.status, StatusCode::CREATED);
    let made: CreatedPublicLink = made.json()?;
    let address = secret(&made.address)?;
    let read: PublicPage = visit(app, address, "").await?.json()?;
    assert_eq!(
        (read.page.title.as_str(), read.shows),
        ("Plan", PublicReach::PageAndBelow)
    );
    let twice = ask(Method::POST, settings("page", Value::Null)).await?;
    assert_eq!(twice.refused_as()?, (409, ApiErrorCode::Conflict));
    // Nobody can read the address again.
    let now = ask(Method::GET, Value::Null).await?;
    assert!(!String::from_utf8(now.body.to_vec())?.contains(address));

    let end = "2126-12-25T00:00:00.000000Z";
    let changed: PublicLink = ask(Method::PUT, settings("page", json!(end)))
        .await?
        .json()?;
    assert_eq!(
        serde_json::to_value(changed.settings)?,
        settings("page", json!(end))
    );
    let read: PublicPage = visit(app, address, "").await?.json()?;
    assert_eq!(read.shows, PublicReach::Page);
    let child = visit(app, address, &page(stage.pages.child)).await?;
    assert_eq!(child.refused_as()?, (404, ApiErrorCode::NotFound));

    let renew = format!("{link}/address");
    let renewed = send(app, owner, Method::POST, &renew, Value::Null).await?;
    let renewed: CreatedPublicLink = renewed.json()?;
    assert_eq!(
        (renewed.link.id, renewed.link.settings),
        (made.link.id, changed.settings)
    );
    let old = visit(app, address, "").await?;
    assert_eq!(old.refused_as()?, (410, ApiErrorCode::LinkInvalid));
    assert!(
        visit(app, secret(&renewed.address)?, "")
            .await?
            .status
            .is_success()
    );

    for _ in 0..2 {
        assert_eq!(
            ask(Method::DELETE, Value::Null).await?.status,
            StatusCode::NO_CONTENT
        );
    }
    let gone = visit(app, secret(&renewed.address)?, "").await?;
    assert_eq!(gone.refused_as()?, (410, ApiErrorCode::LinkInvalid));
    stage.db.close().await
}

/// Off in the workspace ends what there is. Off on the server only closes the door.
#[tokio::test]
async fn links_can_be_turned_off_for_a_workspace_and_for_the_server() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let (link, all) = (
        uri(a, &format!("{}/public-link", page(stage.pages.root))),
        uri(a, "/public-links"),
    );
    let settings = json!({ "shows": "page", "ends_at": null });
    let off = Config {
        public_links: Switch::Off,
        ..Config::for_tests()
    };
    let off = App::with_config(&stage.db, off);
    let overview = async |app: &App| -> Result<WorkspacePublicLinks> {
        send(app, &a.owner, Method::GET, &all, Value::Null)
            .await?
            .json()
    };
    let refuses = async |app: &App| -> Result<()> {
        let made = send(app, &a.owner, Method::POST, &link, settings.clone()).await?;
        assert_eq!(made.refused_as()?, (403, ApiErrorCode::Forbidden));
        anyhow::Ok(())
    };
    refuses(&off).await?;
    let seen = overview(&off).await?;
    assert_eq!(
        (seen.allowed, seen.links.len()),
        (PublicLinksAllowed::OffOnServer, 2)
    );
    let mine = send(&off, &a.owner, Method::GET, &link, Value::Null).await?;
    let mine: PagePublicLink = mine.json()?;
    assert_eq!(mine.allowed, PublicLinksAllowed::OffOnServer);
    assert!(stage.visit("").await?.status.is_success(), "they are kept");

    let switch = json!({ "public_links": "off" });
    let done = send(&stage.app, &a.admin, Method::PUT, &all, switch).await?;
    assert_eq!(done.status, StatusCode::NO_CONTENT);
    refuses(&stage.app).await?;
    let seen = overview(&stage.app).await?;
    assert_eq!(
        (seen.allowed, seen.links.len()),
        (PublicLinksAllowed::OffInWorkspace, 0)
    );
    assert_eq!(
        stage.visit("").await?.refused_as()?,
        (410, ApiErrorCode::LinkInvalid)
    );
    // Not in the other workspace of this server.
    let (b, theirs) = (&stage.world.b, uri(&stage.world.b, "/public-links"));
    let b = send(&stage.app, &b.owner, Method::GET, &theirs, Value::Null).await?;
    let b: WorkspacePublicLinks = b.json()?;
    assert_eq!(b.allowed, PublicLinksAllowed::Yes);
    stage.db.close().await
}
