//! Titles, names and ids that must not reach somebody.
//!
//! Every page is called `SECRET-<number>.` and every space `ROOM-<number>.`, so an answer that names one
//! of them can be seen, whatever the rest of it is. Who may open which page is worked out a second time in
//! [`truth`], and everything a route says is held against that.

mod people;
mod random;
mod reads;
mod steps;
mod truth;

use anyhow::{Context as _, Result, ensure};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, PageId};
use zettel_test_support::fixtures::{Bodies, PageWorld};

use self::people::Stage;
use self::random::{Changes, world};
use self::reads::{Tally, everything, routes_with_titles};
use self::truth::{EDIT, Truth};
use crate::support::App;
use crate::tenancy::{send, uri, world as two_workspaces};

/// Gives everything in the database that has a title one that is a mark.
async fn mark(stage: &Stage) -> Result<()> {
    let db = &stage.db;
    db.run(
        "UPDATE pages p SET title = 'SECRET-' || n.number || '.'
           FROM (SELECT id, row_number() OVER (ORDER BY id) AS number FROM pages) n WHERE n.id = p.id",
        &[],
    )
    .await?;
    db.run(
        "UPDATE spaces s SET name = 'ROOM-' || n.number || '.'
           FROM (SELECT id, row_number() OVER (ORDER BY id) AS number FROM spaces) n WHERE n.id = s.id",
        &[],
    )
    .await?;
    // What the server writes when a space is made. Nobody is named as the one who did it.
    db.run(
        "INSERT INTO audit_log (workspace_id, id, action, subject_id, detail, via)
         SELECT workspace_id, uuidv7(), 'space_created', id, name, 'session' FROM spaces",
        &[],
    )
    .await?;
    Ok(())
}

/// One on every page, with the mark of the page as its name and in its bytes.
async fn put_files(stage: &Stage) -> Result<()> {
    let pages = "SELECT id || ' ' || title FROM pages WHERE workspace_id = $1::uuid";
    for workspace in [&stage.world.a, &stage.world.b] {
        let bodies = Bodies::new(&stage.db, workspace).await?;
        let pages = stage
            .db
            .texts(pages, &[&workspace.id.0.to_string()])
            .await?;
        for page in pages.into_iter().flatten() {
            let (id, title) = page.split_once(' ').context("no title")?;
            let content = ("text/plain", title.as_bytes());
            bodies.file(PageId(id.parse()?), title, content).await?;
        }
    }
    Ok(())
}

#[tokio::test]
async fn no_route_names_what_its_reader_cannot_open() -> Result<()> {
    let mut stage = Stage::new().await?;
    let pages = PageWorld::create(&stage.db, &stage.world.a).await?;
    PageWorld::create(&stage.db, &stage.world.b).await?;
    stage.add_programs(pages.closed.id).await?;
    mark(&stage).await?;
    put_files(&stage).await?;
    let truth = Truth::read(&stage.db).await?;
    let mut tally = Tally::default();
    for workspace in [stage.world.a.id.0, stage.world.b.id.0] {
        everything(&stage, workspace, &truth, &mut tally).await?;
    }
    for route in routes_with_titles() {
        let shown = tally.shown.get(&route).copied().unwrap_or(0);
        ensure!(shown > 0, "nobody read anything at {route}: {tally:?}");
    }
    ensure!(tally.refusals > 500, "{tally:?}");
    stage.db.close().await
}

/// A number from the environment, for a longer run by hand.
fn setting(name: &str, usual: u64) -> Result<u64> {
    let Ok(value) = std::env::var(name) else {
        return Ok(usual);
    };
    value.parse().with_context(|| format!("{name}={value}"))
}

/// `ZETTEL_LEAK_WORLDS=200 mise run test:leaks` goes through more worlds, from `ZETTEL_LEAK_FIRST` on. A world
/// that failed is made again by its number.
#[tokio::test]
async fn whatever_happens_nobody_learns_what_they_cannot_open() -> Result<()> {
    let first = setting("ZETTEL_LEAK_FIRST", 1)?;
    let worlds = setting("ZETTEL_LEAK_WORLDS", 2)?;
    let mut changes = Changes::new();
    for seed in first..first + worlds {
        world(seed, 80, &mut changes).await?;
    }
    println!("made and refused: {changes:?}");
    let made: u32 = changes.values().map(|(made, _)| made).sum();
    let refused: u32 = changes.values().map(|(_, refused)| refused).sum();
    ensure!(made > 40 && refused > 20, "{changes:?} proves little");
    stage_is_varied(&changes)
}

/// Fails if a kind of change that matters for access was never made, so that a mistake in how the requests
/// are written does not go unseen.
fn stage_is_varied(changes: &Changes) -> Result<()> {
    for what in ["create", "move", "share", "restrict", "trash", "come in"] {
        let made = changes.get(what).is_some_and(|(made, _)| *made > 0);
        ensure!(made, "no `{what}` succeeded: {changes:?}");
    }
    Ok(())
}

/// Whoever may edit a page may put it in the trash and take it out again. That must not be a way to a page of
/// their own, with full access for them and for nobody else.
#[tokio::test]
async fn an_editor_cannot_take_a_page_through_the_trash() -> Result<()> {
    let (db, people, app) = two_workspaces().await?;
    let (a, pages) = (&people.a, PageWorld::create(&db, &people.a).await?);
    let editor = &a.member;
    let page = uri(a, &format!("/pages/{}", pages.root.0));
    let trash = format!("{page}/trash");
    let trashed = send(&app, editor, Method::POST, &trash, Value::Null).await?;
    assert_eq!(trashed.status, StatusCode::NO_CONTENT);

    let before = Truth::read(&db).await?;
    // Agreeing to the change is for people with full access.
    for consent in ["ask", "accept"] {
        let into = json!({
            "to": "into",
            "parent": { "in": "space", "space_id": pages.private.id },
            "access_change": consent,
        });
        let restore = format!("{page}/restore");
        let answer = send(&app, editor, Method::POST, &restore, into).await?;
        assert_eq!(answer.refused_as()?, (403, ApiErrorCode::Forbidden));
        assert_eq!(Truth::read(&db).await?, before);
    }
    let root = before.page(pages.root.0).context("the page is gone")?;
    assert_eq!(before.person_on_page(editor.id.0, root), EDIT);
    db.close().await
}

/// An admin knows from the log that there is an invite to some page. Neither the page nor the link can be found
/// out from there, and nobody else's page takes the invite for one of its own.
#[tokio::test]
async fn an_admin_does_not_get_at_the_link_of_a_guest_invite() -> Result<()> {
    let (db, people, app) = two_workspaces().await?;
    let (a, pages) = (&people.a, PageWorld::create(&db, &people.a).await?);
    let invite = pages.page_invite.0.to_string();
    let before = Truth::read(&db).await?;
    let hidden = format!("/pages/{}/guest-invites", pages.restricted.0);
    let own = format!("/pages/{}/guest-invites", pages.shared.0);
    for (method, rest) in [
        (Method::GET, hidden.clone()),
        (Method::POST, format!("{hidden}/{invite}/link")),
        (Method::DELETE, format!("{hidden}/{invite}")),
        (Method::POST, format!("{own}/{invite}/link")),
        (Method::POST, format!("/invites/{invite}/link")),
    ] {
        let answer = send(&app, &a.admin, method, &uri(a, &rest), Value::Null).await?;
        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{rest}: {answer:?}");
    }
    for rest in ["/invites", "/audit", own.as_str()] {
        let answer = send(&app, &a.admin, Method::GET, &uri(a, rest), Value::Null).await?;
        assert_eq!(answer.status, StatusCode::OK);
        let text = String::from_utf8(answer.body.to_vec())?;
        assert!(!text.contains(&pages.restricted.0.to_string()), "{text}");
        assert!(rest == "/audit" || !text.contains(&invite), "{text}");
    }
    assert_eq!(Truth::read(&db).await?, before);
    assert!(link_works(&app, &pages.page_invite_token).await?);
    db.close().await
}

async fn link_works(app: &App, secret: &str) -> Result<bool> {
    let preview = app.call(Method::POST, "/api/auth/invites/preview");
    let preview = preview.json(json!({ "token": secret }).to_string());
    Ok(preview.send().await?.status == StatusCode::OK)
}
