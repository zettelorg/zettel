//! `x-in-space`: a token for one space. A route without it refuses such a token. A route with it shows
//! nothing from outside the space, changes nothing there, and puts nothing where people read it who
//! cannot read the space.
//!
//! The token belongs to somebody who may do everything, so only its reach can be the reason.

use anyhow::{Context as _, Result, ensure};
use axum::http::{Method, StatusCode};
use zettel_api::{AccessLevel, ApiErrorCode, PageId, ParentRef, TokenScope};
use zettel_test_support::fixtures::Tree;

use super::world::{Credential, World};
use super::{Case, Origin, Promise, Sweep, cases_pages, levels, promises};
use crate::support::Answer;

/// For the space `team`, which holds most of the pages that cases are about.
async fn confined(sweep: &Sweep<'_>) -> Result<Credential> {
    let (world, space) = (&sweep.world, sweep.world.pages.team.id);
    let scope = TokenScope::Write;
    let secret = world
        .a
        .space_token(&sweep.db, &world.both, scope, space)
        .await?;
    Ok(Credential::Token(secret))
}

/// For a route that does not say `x-in-space`.
pub(super) async fn is_refused(sweep: &Sweep<'_>) -> Result<()> {
    let token = confined(sweep).await?;
    let who = "a token for one space";
    sweep.refuses(&token, ApiErrorCode::Forbidden, who).await
}

/// For a route that does.
pub(super) async fn check(origin: &Origin, case: &Case, promise: &Promise) -> Result<()> {
    let sweep = Sweep::new(origin, case, promise).await?;
    let checked = stays_inside(&sweep).await;
    sweep.db.close().await?;
    checked
}

async fn stays_inside(sweep: &Sweep<'_>) -> Result<()> {
    let token = confined(sweep).await?;
    let before = rows_outside(sweep).await?;
    let pages = &sweep.world.pages;
    for (what, page) in [
        ("a page of another space", pages.shared),
        ("a restricted page", pages.restricted),
    ] {
        let world = with_page(&sweep.world, page);
        what_is_outside_is_unknown(sweep, &token, &world, what).await?;
    }
    let mut elsewhere = sweep.world.clone();
    elsewhere.pages.team = pages.closed;
    what_is_outside_is_unknown(sweep, &token, &elsewhere, "another space").await?;
    let writes = matches!(
        sweep.promise.level,
        Some(AccessLevel::Comment | AccessLevel::Edit)
    );
    if sweep.method()? != Method::GET && writes {
        let world = with_page(&sweep.world, pages.extended);
        let answer = send(sweep, &token, (sweep.case.path)(&world), &world).await?;
        let is_refused = answer.status == StatusCode::FORBIDDEN;
        ensure!(
            is_refused || sweep.is_stub(&answer),
            "it writes where more people read than in the space: {answer:?}"
        );
    }

    let answer = send(sweep, &token, sweep.params(), &sweep.world).await?;
    // Below the page of this case is a restricted one, which would go along: see the test below.
    let expected = match sweep.case.op {
        TRASH | TRASH_SEVERAL => StatusCode::FORBIDDEN,
        _ => sweep.case.success,
    };
    let is_right = answer.status == expected || sweep.is_stub(&answer);
    ensure!(is_right, "not {expected}: {answer:?}");
    let body = String::from_utf8_lossy(&answer.body);
    for marker in markers(sweep).await? {
        ensure!(
            !body.contains(&marker),
            "{marker} is not in the space: {body}"
        );
    }
    ensure!(
        rows_outside(sweep).await? == before,
        "something outside the space has changed"
    );
    Ok(())
}

/// The same world in which every page that a case is about is `page`.
///
/// A case about a database is then about the one below `extended`, if that is the page, and its row, column,
/// option and view. Any other page is no database, and the column and the view are those of a database in
/// another space.
pub(super) fn with_page(world: &World, page: PageId) -> World {
    let mut world = world.clone();
    let about = &mut world.databases;
    if page == world.pages.extended {
        (about.tasks, about.seeds) = (about.reading, about.novel);
        (about.status, about.doing, about.table) = (about.genre, about.fiction, about.shelf);
    } else {
        for database in [&mut about.tasks, &mut about.reading] {
            *database = page;
        }
        for row in [&mut about.seeds, &mut about.novel] {
            *row = page;
        }
        (about.status, about.genre) = (about.amount, about.amount);
        (about.table, about.shelf) = (about.book, about.book);
    }
    let pages = &mut world.pages;
    for about in [
        &mut world.bodies.damaged,
        &mut pages.root,
        &mut pages.child,
        &mut pages.extended,
        &mut pages.trashed,
    ] {
        *about = page;
    }
    world
}

async fn send(
    sweep: &Sweep<'_>,
    token: &Credential,
    path: Vec<(&'static str, String)>,
    world: &World,
) -> Result<Answer> {
    token.add_to(sweep.call_about(&path, world)?).send().await
}

/// Names what `world` names, first in the path and everywhere, then only after it.
pub(super) async fn what_is_outside_is_unknown(
    sweep: &Sweep<'_>,
    token: &Credential,
    world: &World,
    what: &str,
) -> Result<()> {
    let Case {
        path, query, body, ..
    } = sweep.case;
    let sends_ids = (query(world), body(world)) != (query(&sweep.world), body(&sweep.world));
    let mut paths = Vec::new();
    if path(world) != sweep.params() {
        paths.push(path(world));
    }
    if sends_ids {
        paths.push(sweep.params());
    }
    for path in paths {
        let answer = send(sweep, token, path, world).await?;
        let is_unknown = match answer.status {
            StatusCode::NOT_FOUND | StatusCode::BAD_REQUEST => true,
            StatusCode::OK => levels::is_empty_list(&answer.body),
            _ => false,
        };
        ensure!(
            is_unknown || sweep.is_stub(&answer),
            "{what} is not in the space: {answer:?}"
        );
    }
    Ok(())
}

/// Ids, names and titles of everything that a token for `team` must not see, as they are in JSON.
async fn markers(sweep: &Sweep<'_>) -> Result<Vec<String>> {
    let pages = &sweep.world.pages;
    let found = sweep
        .db
        .texts(
            "SELECT unnest(ARRAY[to_json(id)::text, to_json(title)::text]) FROM pages
              WHERE workspace_id = $1::uuid AND access_list_id NOT IN ($2::uuid, $3::uuid)
             UNION SELECT unnest(ARRAY[to_json(id)::text, to_json(name)::text]) FROM spaces
              WHERE workspace_id = $1::uuid AND id <> $4::uuid",
            &[
                &sweep.world.a.id.0.to_string(),
                &pages.team.list.0.to_string(),
                &pages.extended_list.0.to_string(),
                &pages.team.id.0.to_string(),
            ],
        )
        .await?;
    ensure!(found.len() > 8, "there is too little outside: {found:?}");
    Ok(found.into_iter().flatten().collect())
}

/// Every row about pages and spaces that such a token cannot see: those of other spaces, and the
/// restricted pages of `team`.
async fn rows_outside(sweep: &Sweep<'_>) -> Result<Vec<Option<String>>> {
    let pages = &sweep.world.pages;
    sweep
        .db
        .texts(
            "WITH seen AS (SELECT unnest(ARRAY[$1::uuid, $2::uuid]) AS list),
                  hidden AS (SELECT * FROM pages WHERE access_list_id NOT IN (SELECT list FROM seen))
             SELECT to_jsonb(p)::text FROM hidden p
             UNION ALL SELECT to_jsonb(s)::text FROM spaces s WHERE id <> $3::uuid
             UNION ALL SELECT to_jsonb(l)::text FROM access_lists l
              WHERE id NOT IN (SELECT list FROM seen)
             UNION ALL SELECT to_jsonb(g)::text FROM access_grants g
              WHERE access_list_id NOT IN (SELECT list FROM seen)
             UNION ALL SELECT to_jsonb(v)::text FROM page_visits v
              WHERE page_id IN (SELECT id FROM hidden)
             UNION ALL SELECT to_jsonb(f)::text FROM page_favorites f
              WHERE page_id IN (SELECT id FROM hidden)
             UNION ALL SELECT to_jsonb(n)::text FROM notifications n
              WHERE page_id IN (SELECT id FROM hidden)
              ORDER BY 1",
            &[
                &pages.team.list.0.to_string(),
                &pages.extended_list.0.to_string(),
                &pages.team.id.0.to_string(),
            ],
        )
        .await
}

const TRASH: &str = "POST /api/workspaces/{workspace_id}/pages/{page_id}/trash";
const TRASH_SEVERAL: &str = "POST /api/workspaces/{workspace_id}/trash";

/// Everything below a page goes into the trash with it. So such a token can do that only where it sees all
/// of it.
#[tokio::test]
async fn a_page_goes_into_the_trash_unless_something_hidden_goes_along() -> Result<()> {
    let promises = promises()?;
    let cases = cases_pages::cases();
    let case = cases.iter().find(|case| case.op == TRASH);
    let case = case.context("no such case")?;
    let origin = Origin::new().await?;
    let sweep = Sweep::new(&origin, case, &promises[TRASH]).await?;
    let token = confined(&sweep).await?;
    let tree = Tree::new(&sweep.db, &sweep.world.a);
    let (parent, team) = (sweep.world.pages.child, sweep.world.pages.team.list);
    let page = tree
        .page(ParentRef::Page { page_id: parent }, "Leaf")
        .await?;
    tree.page(ParentRef::Page { page_id: page }, "Below")
        .await?;
    let before = rows_outside(&sweep).await?;
    for (page, expected) in [(parent, StatusCode::FORBIDDEN), (page, case.success)] {
        let world = with_page(&sweep.world, page);
        let answer = send(&sweep, &token, (case.path)(&world), &world).await?;
        assert_eq!(answer.status, expected, "{answer:?}");
    }
    assert_eq!(rows_outside(&sweep).await?, before);
    let trashed =
        "SELECT title FROM pages WHERE access_list_id = $1::uuid AND trashed_at IS NOT NULL
                    AND title IN ('Leaf', 'Below')";
    assert_eq!(
        sweep.db.texts(trashed, &[&team.0.to_string()]).await?.len(),
        2
    );
    sweep.db.close().await?;
    origin.close().await
}

/// `move` and `restore` are for tokens that write, but not where other people read the page then.
#[tokio::test]
async fn showing_a_page_to_other_people_takes_a_token_that_may_share() -> Result<()> {
    let (promises, origin) = (promises()?, Origin::new().await?);
    for case in &cases_pages::consenting() {
        let sweep = Sweep::new(&origin, case, &promises[case.op]).await?;
        let (a, both) = (&sweep.world.a, &sweep.world.both);
        for (scope, status) in [
            (TokenScope::Write, StatusCode::FORBIDDEN),
            (TokenScope::Full, case.success),
        ] {
            let token = Credential::Token(a.api_token(&sweep.db, both, scope).await?);
            let answer = sweep.send_as(&token).await?;
            ensure!(
                answer.status == status,
                "{} with the scope {scope:?}: {answer:?}",
                case.op
            );
        }
        sweep.db.close().await?;
    }
    origin.close().await
}

/// What such a token cannot see must not change behind its back either, though it is in the space.
#[tokio::test]
async fn a_change_of_a_restricted_page_in_the_space_is_noticed() -> Result<()> {
    let promises = promises()?;
    let cases = cases_pages::cases();
    let is_change = |case: &&Case| case.op.starts_with("PATCH");
    let case = cases.iter().find(is_change).context("no case")?;
    let origin = Origin::new().await?;
    let sweep = Sweep::new(&origin, case, &promises[case.op]).await?;
    let pages = &sweep.world.pages;
    let title = "UPDATE pages SET title = title || '!' WHERE id = $1::uuid";
    let grant = "UPDATE access_grants SET level = 10 WHERE access_list_id = $1::uuid";
    let outside = [
        (title, pages.restricted.0),
        (title, pages.orphaned.0),
        (title, pages.shared.0),
        (grant, pages.restricted_list.0),
    ];
    let inside = [(title, pages.child.0), (title, pages.extended.0)];
    let all = outside.map(|change| (change, true)).into_iter();
    for ((sql, id), is_outside) in all.chain(inside.map(|change| (change, false))) {
        let before = rows_outside(&sweep).await?;
        ensure!(sweep.db.run(sql, &[&id.to_string()]).await? > 0, "{sql}");
        let is_noticed = rows_outside(&sweep).await? != before;
        ensure!(is_noticed == is_outside, "{sql} {id}: {is_noticed}");
    }
    sweep.db.close().await?;
    origin.close().await
}
