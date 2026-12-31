//! Sharing pages, inviting guests and taking over, as a client sees them. What each person may do is
//! tested with the database, in `crates/db/tests/db/{access,tenancy}`.

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, CopyableLink, CreatedInvite, GivenLevel, InviteList, LevelNow, LevelSet,
    OrphanedAccessList, PageSharing, SharingMode, SpaceList, TokenScope, WorkspaceRole,
    WorkspaceSummary,
};
use zettel_test_support::fixtures::PageWorld;

use crate::tenancy::{send, send_with_token, uri, world};

const PREVIEW: &str = "/api/auth/invites/preview";
const ACCEPT: &str = "/api/auth/invites/accept";

fn secret(link: &CopyableLink) -> Result<&str> {
    link.url
        .expose()
        .split_once('#')
        .map(|(_, secret)| secret)
        .context("no secret in it")
}

#[tokio::test]
async fn a_page_is_shared_restricted_and_opened_again() -> Result<()> {
    let (db, world, app) = world().await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let (owner, member) = (&world.a.owner, &world.a.member);
    let access = uri(&world.a, &format!("/pages/{}/access", pages.root.0));
    let sharing = async || -> Result<PageSharing> {
        send(&app, owner, Method::GET, &access, Value::Null)
            .await?
            .json()
    };
    let set = |level: &str| json!({ "user_id": world.a.guest.id, "level": level });
    let shared = send(&app, owner, Method::PUT, &access, set("comment")).await?;
    assert_eq!(shared.status, StatusCode::OK);
    let now = shared.json::<LevelSet>()?.now;
    let LevelNow { level, readers } = now.context("nothing about it")?;
    assert_eq!(level, GivenLevel::Comment);
    assert_eq!(
        (readers.more.people.len(), readers.less.people.len()),
        (1, 0)
    );
    assert_eq!(readers.more.people[0].person.user_id, world.a.guest.id);
    let now = sharing().await?;
    assert_eq!((now.mode, now.entries.len()), (SharingMode::Extended, 3));
    // The only `conflict` of this route.
    let full = send(&app, owner, Method::PUT, &access, set("full")).await?;
    assert_eq!(full.refused_as()?, (409, ApiErrorCode::Conflict));
    let everyone = json!({ "everyone": true, "level": "view" });
    let wider = send(&app, owner, Method::PUT, &access, everyone).await?;
    assert_eq!(
        wider.refused_as()?,
        (409, ApiErrorCode::InheritedAccessIsWider)
    );
    // Nor can it be taken away here from somebody who has it from the space.
    let nothing = json!({ "user_id": member.id, "level": "none" });
    let kept = send(&app, owner, Method::PUT, &access, nothing).await?;
    assert_eq!(
        kept.refused_as()?,
        (409, ApiErrorCode::InheritedAccessIsWider)
    );
    assert!(kept.error()?.message.contains("restrict the page"));

    let restrict = format!("{access}/restrict");
    let done = send(
        &app,
        owner,
        Method::POST,
        &restrict,
        json!({ "keep": "only_me" }),
    )
    .await?;
    assert_eq!(done.status, StatusCode::OK);
    let now = sharing().await?;
    assert_eq!((now.mode, now.entries.len()), (SharingMode::Restricted, 1));
    let gone = send(&app, member, Method::GET, &access, Value::Null).await?;
    assert_eq!(gone.refused_as()?, (404, ApiErrorCode::NotFound));
    let inherit = format!("{access}/inherit");
    let done = send(&app, owner, Method::POST, &inherit, Value::Null).await?;
    assert_eq!(done.status, StatusCode::OK);
    let back = send(&app, member, Method::GET, &access, Value::Null).await?;
    let back: PageSharing = back.json()?;
    assert_eq!(
        (back.mode, back.entries.len()),
        (SharingMode::Inherited, 2),
        "the grants are gone"
    );
    db.close().await
}

/// With the field to change, and by an address or a name for whoever has no id.
#[tokio::test]
async fn whom_a_page_is_shared_with_is_said_once_and_clearly() -> Result<()> {
    let (db, world, app) = world().await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let owner = &world.a.owner;
    let access = uri(&world.a, &format!("/pages/{}/access", pages.root.0));
    let guest = &world.a.guest;
    let set = async |body: Value| send(&app, owner, Method::PUT, &access, body).await;
    for (body, status, field) in [
        (json!({ "level": "view" }), 400, "user_id"),
        (
            json!({ "user_id": guest.id, "everyone": true, "level": "view" }),
            400,
            "everyone",
        ),
        (json!({ "user_id": guest.id }), 400, "level"),
        (
            json!({ "email": "nobody@example.org", "level": "view" }),
            404,
            "email",
        ),
        (
            json!({ "person": "Nobody", "level": "view" }),
            404,
            "person",
        ),
    ] {
        let refused = set(body.clone()).await?;
        assert_eq!(refused.status.as_u16(), status, "{body}");
        assert_eq!(refused.error()?.field.as_deref(), Some(field), "{body}");
    }
    let shared = set(json!({ "email": guest.email.to_uppercase(), "level": "view" })).await?;
    assert_eq!(shared.status, StatusCode::OK);
    let removed = set(json!({ "user_id": guest.id, "level": "none" })).await?;
    let now = removed.json::<LevelSet>()?.now.context("nothing")?;
    assert_eq!(now.level, GivenLevel::None);
    assert_eq!(now.readers.less.people.len(), 1);
    db.close().await
}

#[tokio::test]
async fn the_answer_does_not_name_what_the_reader_cannot_open() -> Result<()> {
    let (db, world, app) = world().await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let access = uri(&world.a, &format!("/pages/{}/access", pages.shared.0));
    let seen = send(&app, &world.a.member, Method::GET, &access, Value::Null).await?;
    let text = String::from_utf8(seen.body.to_vec())?;
    assert!(text.contains(r#"{"from":"hidden_space"}"#), "{text}");
    for hidden in [
        "Board",
        &pages.closed.id.0.to_string(),
        &pages.closed.list.0.to_string(),
    ] {
        assert!(!text.contains(hidden), "{hidden} is in {text}");
    }
    db.close().await
}

#[tokio::test]
async fn a_guest_comes_in_with_a_link_to_one_page() -> Result<()> {
    let (db, world, app) = world().await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let member = &world.a.member;
    let invites = uri(
        &world.a,
        &format!("/pages/{}/guest-invites", pages.restricted.0),
    );
    let new = json!({ "level": "comment", "label": "Gus", "lifetime": "week" });
    let made = send(&app, member, Method::POST, &invites, new).await?;
    assert_eq!(made.status, StatusCode::CREATED);
    let made: CreatedInvite = made.json()?;
    let one = format!("{invites}/{}", made.invite.id.0);
    let renewed = send(
        &app,
        member,
        Method::POST,
        &format!("{one}/link"),
        Value::Null,
    )
    .await?;
    let renewed: CopyableLink = renewed.json()?;
    assert_ne!(secret(&renewed)?, secret(&made.link)?);

    // Neither the admins' list nor their routes know it.
    let theirs = uri(&world.a, "/invites");
    let listed = send(&app, &world.a.admin, Method::GET, &theirs, Value::Null).await?;
    assert!(
        listed
            .json::<InviteList>()?
            .items
            .iter()
            .all(|invite| invite.id != made.invite.id)
    );
    for (method, rest) in [(Method::DELETE, ""), (Method::POST, "/link")] {
        let id = made.invite.id.0;
        let uri = format!("{theirs}/{id}{rest}");
        let refused = send(&app, &world.a.admin, method, &uri, Value::Null).await?;
        assert_eq!(refused.refused_as()?, (404, ApiErrorCode::NotFound));
    }

    let token = json!({ "token": secret(&renewed)? });
    let shown = send(&app, &world.outsider, Method::POST, PREVIEW, token).await?;
    let text = String::from_utf8(shown.body.to_vec())?;
    assert!(
        !text.contains("Salaries") && !text.contains(&pages.restricted.0.to_string()),
        "{text}"
    );
    let shown: Value = shown.json()?;
    assert_eq!(shown["grant"], json!({ "kind": "page" }));
    let accept = json!({ "token": secret(&renewed)?, "account": { "kind": "current" } });
    let joined = send(&app, &world.outsider, Method::POST, ACCEPT, accept.clone()).await?;
    assert_eq!(
        joined.json::<WorkspaceSummary>()?.role,
        WorkspaceRole::Guest
    );
    let again = send(&app, &world.outsider, Method::POST, ACCEPT, accept).await?;
    assert_eq!(again.refused_as()?, (410, ApiErrorCode::LinkInvalid));

    for rest in ["/members", "/groups", "/invites", "/orphans"] {
        let refused = send(
            &app,
            &world.outsider,
            Method::GET,
            &uri(&world.a, rest),
            Value::Null,
        )
        .await?;
        assert_eq!(
            refused.refused_as()?,
            (403, ApiErrorCode::Forbidden),
            "{rest}"
        );
    }
    let spaces = send(
        &app,
        &world.outsider,
        Method::GET,
        &uri(&world.a, "/spaces"),
        Value::Null,
    )
    .await?;
    assert_eq!(spaces.json::<SpaceList>()?.items.len(), 0);
    let accepted = send(&app, member, Method::DELETE, &one, Value::Null).await?;
    assert_eq!(accepted.refused_as()?, (409, ApiErrorCode::Conflict));
    db.close().await
}

/// It is in the list for 30 days, and can be taken off it.
#[tokio::test]
async fn an_expired_invite_is_listed_and_can_be_removed() -> Result<()> {
    let (db, world, app) = world().await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    db.run(
        "UPDATE invites SET expires_at = now() WHERE page_id IS NOT NULL",
        &[],
    )
    .await?;
    let invites = uri(
        &world.a,
        &format!("/pages/{}/guest-invites", pages.restricted.0),
    );
    let listed = send(&app, &world.a.member, Method::GET, &invites, Value::Null).await?;
    let listed = listed.json::<InviteList>()?.items;
    let states: Vec<_> = listed.iter().map(|invite| json!(invite.status)).collect();
    assert_eq!(states.len(), 1);
    assert_eq!(states[0]["status"], "expired");
    let one = format!("{invites}/{}", pages.page_invite.0);
    let renewed = send(
        &app,
        &world.a.member,
        Method::POST,
        &format!("{one}/link"),
        Value::Null,
    )
    .await?;
    assert_eq!(renewed.refused_as()?, (409, ApiErrorCode::Conflict));
    let removed = send(&app, &world.a.member, Method::DELETE, &one, Value::Null).await?;
    assert_eq!(removed.status, StatusCode::NO_CONTENT);
    db.close().await
}

#[tokio::test]
async fn an_admin_takes_over_a_page_that_nobody_has() -> Result<()> {
    let (db, world, app) = world().await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let admin = &world.a.admin;
    let orphans = uri(&world.a, "/orphans");
    let listed = send(&app, admin, Method::GET, &orphans, Value::Null).await?;
    let text = String::from_utf8(listed.body.to_vec())?;
    assert!(!text.contains("Left behind"), "{text}");
    let listed = listed.json::<OrphanedAccessList>()?.items;
    assert_eq!(listed.len(), 1);
    let access = uri(&world.a, &format!("/pages/{}/access", pages.orphaned.0));
    let before = send(&app, admin, Method::GET, &access, Value::Null).await?;
    assert_eq!(before.refused_as()?, (404, ApiErrorCode::NotFound));

    let take = format!("{orphans}/{}/takeover", listed[0].access_list_id.0);
    let reason = json!({ "reason": "Ana has left" });
    let secret = world.a.api_token(&db, admin, TokenScope::Admin).await?;
    let program = send_with_token(&app, &secret, Method::POST, &take, reason.clone()).await?;
    assert_eq!(program.refused_as()?, (403, ApiErrorCode::Forbidden));
    let taken = send(&app, admin, Method::POST, &take, reason).await?;
    assert_eq!(taken.status, StatusCode::NO_CONTENT);
    let after = send(&app, admin, Method::GET, &access, Value::Null).await?;
    assert_eq!(after.json::<PageSharing>()?.entries.len(), 1);
    let again = send(
        &app,
        admin,
        Method::POST,
        &take,
        json!({ "reason": "Again" }),
    )
    .await?;
    assert_eq!(again.refused_as()?, (404, ApiErrorCode::NotFound));
    db.close().await
}

/// A form puts the message next to the field that is named.
#[tokio::test]
async fn a_bad_label_and_a_missing_reason_are_named() -> Result<()> {
    let (db, world, app) = world().await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let invites = format!("/pages/{}/guest-invites", pages.restricted.0);
    let take = format!("/orphans/{}/takeover", pages.orphaned_list.0);
    let long = "x".repeat(101);
    for (actor, rest, field, body) in [
        (
            &world.a.member,
            invites,
            "label",
            json!({ "level": "view", "label": long, "lifetime": "week" }),
        ),
        (&world.a.admin, take, "reason", json!({ "reason": " " })),
    ] {
        let refused = send(&app, actor, Method::POST, &uri(&world.a, &rest), body).await?;
        assert_eq!(refused.refused_as()?, (400, ApiErrorCode::BadRequest));
        assert_eq!(refused.error()?.field.as_deref(), Some(field));
    }
    db.close().await
}
