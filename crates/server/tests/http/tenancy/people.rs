//! Members and groups, and the log of what is done to them.

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{
    AfterGroup, ApiErrorCode, AuditAction, AuditPage, Group, GroupList, Member, MemberList,
    RemovedFromGroup, TokenScope, WorkspaceRole,
};

use super::{send, send_with_token, uri, world};

#[tokio::test]
async fn members_change_roles_leave_and_are_removed() -> Result<()> {
    let (db, world, app) = world().await?;
    let a = &world.a;
    let list = send(
        &app,
        &a.member,
        Method::GET,
        &uri(a, "/members"),
        Value::Null,
    )
    .await?;
    assert_eq!(list.json::<MemberList>()?.items.len(), 5);

    let of =
        |actor: &zettel_test_support::fixtures::Actor| uri(a, &format!("/members/{}", actor.id.0));
    let guest = json!({ "role": "guest" });
    let changed = send(&app, &a.admin, Method::PATCH, &of(&a.member), guest.clone()).await?;
    let changed: Member = changed.json()?;
    assert_eq!(
        (changed.user_id, changed.role),
        (a.member.id, WorkspaceRole::Guest)
    );
    let refused = send(&app, &a.admin, Method::PATCH, &of(&a.owner), guest.clone()).await?;
    assert_eq!(refused.refused_as()?, (403, ApiErrorCode::Forbidden));

    let left = send(
        &app,
        &world.both,
        Method::DELETE,
        &of(&world.both),
        Value::Null,
    )
    .await?;
    assert_eq!(left.status, StatusCode::NO_CONTENT);
    for (method, body) in [(Method::PATCH, guest), (Method::DELETE, Value::Null)] {
        let last = send(&app, &a.owner, method, &of(&a.owner), body).await?;
        assert_eq!(last.refused_as()?, (409, ApiErrorCode::LastOwner));
    }
    let removed = send(&app, &a.admin, Method::DELETE, &of(&a.guest), Value::Null).await?;
    assert_eq!(removed.status, StatusCode::NO_CONTENT);
    let out = send(&app, &a.guest, Method::GET, &uri(a, ""), Value::Null).await?;
    assert_eq!(out.refused_as()?, (404, ApiErrorCode::NotFound));
    db.close().await
}

/// A token of an owner manages people, but decides nothing about owners.
#[tokio::test]
async fn an_admin_token_stops_at_owners() -> Result<()> {
    let (db, world, app) = world().await?;
    let secret = world
        .a
        .api_token(&db, &world.a.owner, TokenScope::Admin)
        .await?;
    let member = uri(&world.a, &format!("/members/{}", world.a.member.id.0));
    let both = uri(&world.a, &format!("/members/{}", world.both.id.0));
    for (path, role, status) in [
        (&member, "admin", 200),
        (&member, "owner", 403),
        (&both, "admin", 403),
    ] {
        let body = json!({ "role": role });
        let answer = send_with_token(&app, &secret, Method::PATCH, path, body).await?;
        assert_eq!(answer.status.as_u16(), status, "{path} {role}");
    }
    db.close().await
}

#[tokio::test]
async fn groups_are_made_filled_and_deleted() -> Result<()> {
    let (db, world, app) = world().await?;
    let (a, admin) = (&world.a, &world.a.admin);
    let groups = uri(a, "/groups");
    let name = json!({ "name": "Children" });
    let made = send(&app, admin, Method::POST, &groups, name).await?;
    assert_eq!(made.status, StatusCode::CREATED);
    let made: Group = made.json()?;
    let taken = json!({ "name": "FRIENDS" });
    let one = format!("{groups}/{}", made.id.0);
    for (method, path) in [(Method::POST, &groups), (Method::PATCH, &one)] {
        let refused = send(&app, admin, method, path, taken.clone()).await?;
        assert_eq!(refused.refused_as()?, (409, ApiErrorCode::Conflict));
        assert_eq!(refused.error()?.field.as_deref(), Some("name"));
    }
    let renamed = send(&app, admin, Method::PATCH, &one, json!({ "name": "Kids" })).await?;
    assert_eq!(renamed.json::<Group>()?.name.as_str(), "Kids");

    let place = format!("{one}/members/{}", a.guest.id.0);
    for (method, members) in [(Method::PUT, vec![a.guest.id]), (Method::DELETE, vec![])] {
        for time in ["once", "twice"] {
            let done = send(&app, admin, method.clone(), &place, Value::Null).await?;
            if method == Method::DELETE {
                let next = done.json::<RemovedFromGroup>()?.afterwards;
                assert_eq!(next, AfterGroup::StaysOut, "{time}");
            } else {
                assert_eq!(done.json::<Group>()?.member_ids, members, "{time}");
            }
        }
        let list = send(&app, &a.member, Method::GET, &groups, Value::Null).await?;
        let list = list.json::<GroupList>()?.items;
        let kids = list.iter().find(|group| group.id == made.id);
        assert_eq!(kids.context("not listed")?.member_ids, members);
    }
    let stranger = format!("{one}/members/{}", world.b.member.id.0);
    let unknown = send(&app, admin, Method::PUT, &stranger, Value::Null).await?;
    assert_eq!(unknown.refused_as()?, (404, ApiErrorCode::NotFound));
    let deleted = send(&app, admin, Method::DELETE, &one, Value::Null).await?;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);

    let log = send(&app, admin, Method::GET, &uri(a, "/audit"), Value::Null).await?;
    let actions: Vec<_> = log
        .json::<AuditPage>()?
        .items
        .iter()
        .map(|entry| entry.action)
        .collect();
    assert_eq!(
        actions,
        [
            AuditAction::GroupDeleted,
            AuditAction::GroupMemberRemoved,
            AuditAction::GroupMemberAdded,
            AuditAction::GroupRenamed,
            AuditAction::GroupCreated,
        ]
    );
    db.close().await
}

#[tokio::test]
async fn the_log_is_read_page_by_page() -> Result<()> {
    let (db, world, app) = world().await?;
    let admin = &world.a.admin;
    db.run(
        "INSERT INTO audit_log (workspace_id, id, action, via)
         SELECT $1::uuid, uuidv7(), 'member_left', 'session'
           FROM generate_series(1, 101)",
        &[&world.a.id.0.to_string()],
    )
    .await?;
    let path = uri(&world.a, "/audit");
    let first: AuditPage = send(&app, admin, Method::GET, &path, Value::Null)
        .await?
        .json()?;
    let next = first.next.context("one page only")?.0;
    let next = format!("{path}?after={next}");
    let second: AuditPage = send(&app, admin, Method::GET, &next, Value::Null)
        .await?
        .json()?;
    assert_eq!(
        (first.items.len(), second.items.len(), second.next),
        (100, 1, None)
    );
    let junk = format!("{path}?after=junk");
    let refused = send(&app, admin, Method::GET, &junk, Value::Null).await?;
    assert_eq!(refused.refused_as()?, (400, ApiErrorCode::BadRequest));
    db.close().await
}
