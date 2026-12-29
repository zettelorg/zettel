//! Making, changing and ending the links of a page, as the share dialog and the settings of the workspace do it.

use anyhow::Result;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, CreatedPublicLink, PagePublicLinks, PublicLink, PublicLinkAddress,
    PublicLinksAllowed, PublicPage, PublicReach, ShownAddress, WIRE_LIMITS, WorkspacePublicLinks,
};
use zettel_server::{Config, PublicLinks as Switch};

use super::{Stage, links, page, secret_in, visit};
use crate::support::{Answer, App};
use crate::tenancy::{send, uri};

fn settings(name: Value, shows: &str, ends_at: Value) -> Value {
    json!({ "name": name, "shows": shows, "ends_at": ends_at })
}

/// The secret in what the route that shows an address again answers. `None`: it was shown once.
pub(super) fn shown_again(answer: &Answer) -> Result<Option<String>> {
    Ok(match answer.json()? {
        ShownAddress::Address { address } => Some(secret_in(address.expose())?.to_owned()),
        ShownAddress::ShownOnce => None,
    })
}

#[tokio::test]
async fn a_page_gets_links_that_are_changed_and_ended_one_by_one() -> Result<()> {
    let stage = Stage::new().await?;
    let (app, a, owner) = (&stage.app, &stage.world.a, &stage.world.a.owner);
    let root = stage.pages.root;
    let all = links(a, root, None);
    let ask = async |method: Method, uri: &str, body: Value| -> Result<Answer> {
        send(app, owner, method, uri, body).await
    };
    let now: PagePublicLinks = ask(Method::GET, &all, Value::Null).await?.json()?;
    assert_eq!((now.allowed, now.links.len()), (PublicLinksAllowed::Yes, 0));
    let nothing = links(a, root, Some((stage.public.link, "")));
    let none = ask(
        Method::PUT,
        &nothing,
        settings(Value::Null, "page", Value::Null),
    )
    .await?;
    assert_eq!(none.refused_as()?, (404, ApiErrorCode::NotFound));
    for (body, field) in [
        (
            settings(Value::Null, "page", json!("2020-01-01T00:00:00Z")),
            "ends_at",
        ),
        (settings(Value::Null, "everything", Value::Null), "shows"),
        (settings(json!(""), "page", Value::Null), "name"),
        (
            settings(json!("n".repeat(101)), "page", Value::Null),
            "name",
        ),
    ] {
        let wrong = ask(Method::POST, &all, body).await?.error()?;
        assert_eq!(
            (wrong.code, wrong.field.as_deref()),
            (ApiErrorCode::BadRequest, Some(field))
        );
    }

    let made = ask(
        Method::POST,
        &all,
        settings(json!("For the board"), "page_and_below", Value::Null),
    );
    let made = made.await?;
    assert_eq!(made.status, StatusCode::CREATED);
    let made: CreatedPublicLink = made.json()?;
    assert_eq!(made.link.address, PublicLinkAddress::Kept);
    let first = secret_in(made.address.expose())?;
    let read: PublicPage = visit(app, first, "").await?.json()?;
    assert_eq!(
        (read.page.title.as_str(), read.shows),
        ("Plan", PublicReach::PageAndBelow)
    );
    // A second one, for the page alone.
    let other = ask(
        Method::POST,
        &all,
        settings(Value::Null, "page", Value::Null),
    )
    .await?;
    assert_eq!(other.status, StatusCode::CREATED);
    let other: CreatedPublicLink = other.json()?;
    let second = secret_in(other.address.expose())?;
    let child = page(stage.pages.child);
    assert!(visit(app, first, &child).await?.status.is_success());
    let hidden = visit(app, second, &child).await?;
    assert_eq!(hidden.refused_as()?, (404, ApiErrorCode::NotFound));

    // The list has both, the newest first, and the address of neither.
    let now = ask(Method::GET, &all, Value::Null).await?;
    let text = String::from_utf8(now.body.to_vec())?;
    assert!(!text.contains(first) && !text.contains(second), "{text}");
    let now: PagePublicLinks = now.json()?;
    let ids: Vec<_> = now.links.iter().map(|link| link.id).collect();
    assert_eq!(ids, [other.link.id, made.link.id]);
    let name = now.links[1].settings.name.as_ref();
    assert_eq!(name.map(|name| name.as_str()), Some("For the board"));

    let it = links(a, root, Some((made.link.id, "")));
    let end = "2126-12-25T00:00:00.000000Z";
    let wish = settings(json!("For the auditors"), "page", json!(end));
    let changed: PublicLink = ask(Method::PUT, &it, wish.clone()).await?.json()?;
    assert_eq!(serde_json::to_value(&changed.settings)?, wish);
    let read: PublicPage = visit(app, first, "").await?.json()?;
    assert_eq!(read.shows, PublicReach::Page);
    let below = visit(app, first, &child).await?;
    assert_eq!(below.refused_as()?, (404, ApiErrorCode::NotFound));

    // The address from the menu is the one that was shown when the link was made, and it opens the page.
    let address = links(a, root, Some((made.link.id, "/address")));
    let read = links(a, root, Some((made.link.id, "/address/read")));
    let again = ask(Method::POST, &read, Value::Null).await?;
    assert_eq!(shown_again(&again)?.as_deref(), Some(first));
    // After "New address" the old one opens nothing, and the menu has the new one.
    let renewed: CreatedPublicLink = ask(Method::POST, &address, Value::Null).await?.json()?;
    assert_eq!(
        (renewed.link.id, &renewed.link.settings),
        (made.link.id, &changed.settings)
    );
    let new = secret_in(renewed.address.expose())?;
    let old = visit(app, first, "").await?;
    assert_eq!(old.refused_as()?, (410, ApiErrorCode::LinkInvalid));
    assert!(visit(app, new, "").await?.status.is_success());
    let again = ask(Method::POST, &read, Value::Null).await?;
    assert_eq!(shown_again(&again)?.as_deref(), Some(new));
    assert!(visit(app, second, "").await?.status.is_success());

    // One ends, and the other goes on.
    for _ in 0..2 {
        let ended = ask(Method::DELETE, &it, Value::Null).await?;
        assert_eq!(ended.status, StatusCode::NO_CONTENT);
    }
    let gone = visit(app, new, "").await?;
    assert_eq!(gone.refused_as()?, (410, ApiErrorCode::LinkInvalid));
    let none = ask(Method::POST, &read, Value::Null).await?;
    assert_eq!(none.refused_as()?, (404, ApiErrorCode::NotFound));
    assert!(visit(app, second, "").await?.status.is_success());
    for _ in 0..2 {
        let ended = ask(Method::DELETE, &all, Value::Null).await?;
        assert_eq!(ended.status, StatusCode::NO_CONTENT);
    }
    let gone = visit(app, second, "").await?;
    assert_eq!(gone.refused_as()?, (410, ApiErrorCode::LinkInvalid));
    stage.db.close().await
}

#[tokio::test]
async fn the_twenty_first_link_of_a_page_is_refused() -> Result<()> {
    let stage = Stage::new().await?;
    let (app, a) = (&stage.app, &stage.world.a);
    let all = links(a, stage.pages.root, None);
    let one_more = async || {
        let wish = settings(Value::Null, "page", Value::Null);
        send(app, &a.owner, Method::POST, &all, wish).await
    };
    assert_eq!(WIRE_LIMITS.public_links_per_page, 20);
    for _ in 0..WIRE_LIMITS.public_links_per_page {
        assert_eq!(one_more().await?.status, StatusCode::CREATED);
    }
    let refused = one_more().await?.error()?;
    assert_eq!(refused.code, ApiErrorCode::Conflict);
    assert_eq!(
        refused.message,
        "a page has at most 20 public links: end one that is not needed any more"
    );
    let now = send(app, &a.owner, Method::GET, &all, Value::Null).await?;
    let now: PagePublicLinks = now.json()?;
    assert_eq!(now.links.len(), 20);
    let last = links(a, stage.pages.root, Some((now.links[0].id, "")));
    let ended = send(app, &a.owner, Method::DELETE, &last, Value::Null).await?;
    assert_eq!(ended.status, StatusCode::NO_CONTENT);
    assert_eq!(one_more().await?.status, StatusCode::CREATED);
    stage.db.close().await
}

/// Off in the workspace ends what there is. Off on the server only closes the door.
#[tokio::test]
async fn links_can_be_turned_off_for_a_workspace_and_for_the_server() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let (link, all) = (links(a, stage.pages.root, None), uri(a, "/public-links"));
    let settings = settings(Value::Null, "page", Value::Null);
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
        (PublicLinksAllowed::OffOnServer, 3)
    );
    let mine = send(&off, &a.owner, Method::GET, &link, Value::Null).await?;
    let mine: PagePublicLinks = mine.json()?;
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

/// "Keep it yourself" names a link and says nothing else. The dialog reads its list every few seconds, and
/// somebody narrows the link between that and the click: the click changes who keeps the link, and what was
/// decided about it meanwhile stays.
#[tokio::test]
async fn taking_a_link_over_leaves_what_was_decided_about_it_meanwhile() -> Result<()> {
    let stage = Stage::new().await?;
    let (app, a) = (&stage.app, &stage.world.a);
    let root = stage.pages.root;
    let all = links(a, root, None);
    let wide = settings(json!("For the club"), "page_and_below", Value::Null);
    let made = send(app, &a.owner, Method::POST, &all, wide).await?;
    let made: CreatedPublicLink = made.json()?;
    let secret = secret_in(made.address.expose())?.to_owned();
    let child = page(stage.pages.child);
    assert!(visit(app, &secret, &child).await?.status.is_success());

    // The member has full access to the page too, and has the dialog open: its row says "with the pages below".
    let access = uri(a, &format!("/pages/{}/access", root.0));
    let full = json!({ "grantee": { "kind": "user", "user_id": a.member.id.0 },
                       "change": { "change": "set", "level": "full" } });
    let granted = send(app, &a.owner, Method::PUT, &access, full).await?;
    assert!(granted.status.is_success(), "{granted:?}");
    let listed = send(app, &a.member, Method::GET, &all, Value::Null).await?;
    let listed: PagePublicLinks = listed.json()?;
    assert_eq!(listed.links[0].settings.shows, PublicReach::PageAndBelow);

    // The owner decides that the pages below are not for everybody after all.
    let one = links(a, root, Some((made.link.id, "")));
    let narrow = settings(json!("For the club"), "page", Value::Null);
    let narrowed = send(app, &a.owner, Method::PUT, &one, narrow).await?;
    assert_eq!(narrowed.status, StatusCode::OK);
    let hidden = StatusCode::NOT_FOUND;
    assert_eq!(visit(app, &secret, &child).await?.status, hidden);

    let keeper = links(a, root, Some((made.link.id, "/keeper")));
    let kept = send(app, &a.member, Method::POST, &keeper, Value::Null).await?;
    assert_eq!(kept.status, StatusCode::OK, "{kept:?}");
    let kept: PublicLink = kept.json()?;
    assert_eq!(kept.kept_by.user_id, a.member.id);
    assert_eq!(kept.settings.shows, PublicReach::Page);
    assert_eq!(visit(app, &secret, &child).await?.status, hidden);
    assert!(visit(app, &secret, "").await?.status.is_success());
    // Whoever cannot do everything with the page takes nothing over.
    let other = send(app, &a.guest, Method::POST, &keeper, Value::Null).await?;
    assert!(other.status.is_client_error(), "{other:?}");
    let now = send(app, &a.owner, Method::GET, &all, Value::Null).await?;
    let now: PagePublicLinks = now.json()?;
    assert_eq!(now.links[0].kept_by.user_id, a.member.id);
    stage.db.close().await
}
