//! Titles, names and ids that must not reach somebody.
//!
//! Every page is called `SECRET-<number>.`, also by its other name, every space `ROOM-<number>.`, and so on: see
//! `NAMES`. And every page has the word `TEXT-<number>.` on it, wherever something of its text is kept, and comments
//! that say `SAID-<number>.`. So an answer that names one of them can be seen, whatever the rest of it is. Who may open which page
//! is worked out a second time in [`truth`], and everything a route says is held against that.

mod archives;
mod assistants;
pub(crate) mod chance;
mod complete;
mod databases;
mod inbox;
mod known;
mod links;
mod may;
mod people;
mod properties;
mod random;
mod reads;
mod removed;
mod rows;
mod said;
mod steps;
mod texts;
mod truth;
mod visitors;

use anyhow::{Context as _, Result, ensure};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::task::JoinSet;
use zettel_api::{AccessLevel, ApiErrorCode, Grantee, PublicReach};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{
    AssistantWorld, BodyWorld, DatabaseWorld, Fixture, ImportWorld, PageWorld, PublicLinks,
    PublicWorld, TagWorld, Tree,
};

use self::people::Stage;
use self::random::{Changes, world};
use self::reads::{Tally, everything, routes_with_titles};
use self::truth::{EDIT, Truth};
use crate::support::App;
use crate::tenancy::{send, uri, world as two_workspaces};

/// Gives every page, older version, space, file, tag, property, option, view, archive, imported note and person
/// a name that is a mark, and every text that a page has as a value.
const NAMES: [&str; 15] = [
    "UPDATE users u SET display_name = 'PERSON-' || n.number || '.'
       FROM (SELECT id, row_number() OVER (ORDER BY id) AS number FROM users) n WHERE n.id = u.id",
    "UPDATE pages p SET title = 'SECRET-' || n.number || '.', other_names = ARRAY['SECRET-' || n.number || '.']
       FROM (SELECT id, row_number() OVER (ORDER BY id) AS number FROM pages) n WHERE n.id = p.id",
    "UPDATE pages p SET edited_by = p.created_by, edited_via = 'mcp', edited_token = 'TOKEN-' || n.number || '.'
       FROM (SELECT id, row_number() OVER (ORDER BY id) AS number FROM pages) n WHERE n.id = p.id",
    "UPDATE page_revision r SET contributor_vias = array_fill('rest'::text, ARRAY[cardinality(contributors)]),
            contributor_tokens = array_fill('TOKEN-' || 100000 + n.number || '.', ARRAY[cardinality(contributors)])
       FROM (SELECT id, row_number() OVER (ORDER BY id) AS number FROM page_revision) n WHERE n.id = r.id",
    "UPDATE page_revision r SET title = 'OLD-' || 100000 + n.number || '.', name = 'OLD-' || 200000 + n.number || '.'
       FROM (SELECT id, row_number() OVER (ORDER BY id) AS number FROM page_revision) n WHERE n.id = r.id",
    "UPDATE spaces s SET name = 'ROOM-' || n.number || '.'
       FROM (SELECT id, row_number() OVER (ORDER BY id) AS number FROM spaces) n WHERE n.id = s.id",
    "UPDATE files f SET name = 'FILE-' || n.number || '.'
       FROM (SELECT id, row_number() OVER (ORDER BY id) AS number FROM files) n WHERE n.id = f.id",
    // One more link on each page.
    "INSERT INTO link_previews (workspace_id, id, page_id, href, href_sha256, state, fetched_at, host)
     SELECT workspace_id, uuidv7(), id, 'https://example.org/one', sha256('https://example.org/one'), 'ready', now(),
            'example.org' FROM pages",
    "UPDATE link_previews p SET title = 'LINK-' || n.number || '.'
       FROM (SELECT id, row_number() OVER (ORDER BY id) AS number FROM link_previews) n WHERE n.id = p.id",
    // A tag is an option of the property of its workspace that has the role `tags`.
    "UPDATE property_options o
        SET name = CASE WHEN n.role = 'tags' THEN 'TAG-' ELSE 'OPTION-' END || n.number || '.'
       FROM (SELECT o.id, t.role, row_number() OVER (ORDER BY o.id) AS number FROM property_options o
               JOIN properties t ON t.workspace_id = o.workspace_id AND t.id = o.property_id) n
      WHERE n.id = o.id",
    "UPDATE properties p SET name = 'PROP-' || n.number || '.'
       FROM (SELECT id, row_number() OVER (ORDER BY id) AS number FROM properties) n WHERE n.id = p.id",
    "UPDATE database_views v SET name = 'VIEW-' || n.number || '.'
       FROM (SELECT id, row_number() OVER (ORDER BY id) AS number FROM database_views) n WHERE n.id = v.id",
    // A text, or the address of a link.
    "UPDATE property_values v
        SET text_value = CASE type WHEN 'url' THEN 'https://example.org/' ELSE '' END || 'CELL-' || n.number || '.'
       FROM (SELECT ctid, row_number() OVER (ORDER BY page_id, property_id) AS number FROM property_values
              WHERE text_value IS NOT NULL) n WHERE n.ctid = v.ctid",
    "UPDATE imports i SET file_name = 'ZIP-' || n.number || '.'
       FROM (SELECT id, row_number() OVER (ORDER BY id) AS number FROM imports) n WHERE n.id = i.id",
    "UPDATE import_items i SET title = 'NOTE-' || n.number || '.'
       FROM (SELECT import_id, ordinal, row_number() OVER (ORDER BY import_id, ordinal) AS number
               FROM import_items) n WHERE n.import_id = i.import_id AND n.ordinal = i.ordinal",
];

/// Every member has asked the assistant once, and the answer rests on every page there is, in whichever
/// workspace: a conversation names all of them, and may tell its reader of those that they can open.
const TALKS: &str = "WITH talks AS (
    INSERT INTO ai_conversations (workspace_id, id, user_id, title)
    SELECT workspace_id, uuidv7(), user_id, 'What is there' FROM memberships
    RETURNING workspace_id, id
), turns AS (
    INSERT INTO ai_turns (workspace_id, id, conversation_id, question, answer, state, connection_id, origin,
                          agreed_at, model, ended_at)
    SELECT t.workspace_id, uuidv7(), t.id, 'What is there?', 'All of it [[s1]].', 'done', w.connection_id,
           c.origin, now(), w.model, now()
      FROM talks t JOIN ai_workspaces w ON w.workspace_id = t.workspace_id
      JOIN ai_connections c ON c.id = w.connection_id
    RETURNING workspace_id, conversation_id, id
), sources AS (
    INSERT INTO ai_sources (workspace_id, conversation_id, turn_id, page_id, number, numbered)
    SELECT t.workspace_id, t.conversation_id, t.id, p.id,
           row_number() OVER (PARTITION BY t.id ORDER BY p.id), TRUE
      FROM turns t CROSS JOIN pages p
) INSERT INTO ai_lookups (workspace_id, turn_id, step, kind, page_id)
  SELECT t.workspace_id, t.id, row_number() OVER (PARTITION BY t.id ORDER BY p.id), 'page', p.id
    FROM turns t CROSS JOIN pages p";

async fn mark(stage: &Stage) -> Result<()> {
    let db = &stage.db;
    ensure!(db.run(TALKS, &[]).await? > 20, "nobody has asked anything");
    let last = texts::mark(db, &stage.world.a, 0).await?;
    texts::mark(db, &stage.world.b, last).await?;
    for sql in NAMES {
        db.run(sql, &[]).await?;
    }
    said::mark(db).await?;
    inbox::mark(db).await?;
    said::mark_not_there(db).await?;
    // What the server writes when a space is made. Nobody is named as the one who did it.
    db.run(
        "INSERT INTO audit_log (workspace_id, id, action, subject_id, detail, via)
         SELECT workspace_id, uuidv7(), 'space_created', id, name, 'session' FROM spaces",
        &[],
    )
    .await?;
    // And when the text of a page is put back.
    db.run(
        "INSERT INTO audit_log (workspace_id, id, action, subject_id, via)
         SELECT workspace_id, uuidv7(), 'page_version_restored', id, 'session' FROM pages",
        &[],
    )
    .await?;
    Ok(())
}

/// Fills a workspace.
async fn furnish(db: &TestDb, workspace: &Fixture) -> Result<PageWorld> {
    let pages = PageWorld::create(db, workspace).await?;
    BodyWorld::create(db, workspace, &pages).await?;
    TagWorld::create(db, workspace, &pages).await?;
    let made = DatabaseWorld::create(db, workspace, &pages).await?;
    // The guest gets one row of a database that they cannot open. It stays in their tree, where a page is that
    // was shared with them alone: without such a reader nothing here would ask for that.
    let guest = Grantee::User {
        user_id: workspace.guest.id,
    };
    let tree = Tree::new(db, workspace);
    tree.grant(made.payroll_list, guest, AccessLevel::View)
        .await?;
    AssistantWorld::create(db, workspace).await?;
    PublicWorld::create(db, workspace, &pages).await?;
    let links = PublicLinks::new(db, workspace);
    let (below, alone) = (PublicReach::PageAndBelow, PublicReach::Page);
    links.publish(pages.root, &workspace.owner, below).await?;
    links.publish(pages.shared, &workspace.admin, alone).await?;
    Ok(pages)
}

/// Asks every route about everything there is, in the workspace whose number this is.
async fn nobody_is_told(workspace: usize) -> Result<()> {
    let mut stage = Stage::new().await?;
    let pages = furnish(&stage.db, &stage.world.a).await?;
    let elsewhere = furnish(&stage.db, &stage.world.b).await?;
    // The first workspace is one that somebody made for themselves: nothing offers it this connection. Its admins
    // are in no other workspace, so they know of it from nowhere else.
    AssistantWorld::for_what_admins_made(&stage.db, &stage.world.a).await?;
    ImportWorld::create(&stage.db, &stage.world.a, &pages).await?;
    ImportWorld::create(&stage.db, &stage.world.b, &elsewhere).await?;
    stage.add_programs(pages.closed.id).await?;
    // The member of A opens their own space, and one team space of each workspace is open.
    let open = [pages.team.id, pages.private.id, elsewhere.team.id];
    stage.let_the_assistant_read(&open).await?;
    links::keep_addresses(&stage).await?;
    mark(&stage).await?;
    let truth = Truth::read(&stage.db).await?;
    truth.properties.is_marked()?;
    truth.databases.has_a_row_alone(&truth, &stage.callers)?;
    let mut tally = Tally::default();
    let workspace = [stage.world.a.id.0, stage.world.b.id.0][workspace];
    everything(&stage, workspace, &truth, &mut tally).await?;
    for route in routes_with_titles(&tally) {
        let shown = tally.shown.get(&route).copied().unwrap_or(0);
        ensure!(shown > 0, "nobody read anything at {route}: {tally:?}");
    }
    ensure!(tally.refusals > 500, "{tally:?}");
    let handed = links::everybody_asks(&stage, workspace, &truth).await?;
    ensure!(handed > 0, "nobody was shown the address of a link again");
    let commented = visitors::everything(&stage, &truth).await?;
    ensure!(commented > 0, "no visitor was asked after a comment");
    stage.db.close().await
}

// Two tests, because one takes a while.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_route_names_what_its_reader_cannot_open() -> Result<()> {
    nobody_is_told(0).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nor_does_one_when_it_is_asked_in_another_workspace() -> Result<()> {
    nobody_is_told(1).await
}

/// A number from the environment, for a longer run by hand.
fn setting(name: &str, usual: u64) -> Result<u64> {
    let Ok(value) = std::env::var(name) else {
        return Ok(usual);
    };
    value.parse().with_context(|| format!("{name}={value}"))
}

/// How many more worlds there may be, until every kind of change was made.
const MORE_WORLDS: u64 = 4;

/// How many worlds at a time, in each of the two tests.
const AT_ONCE: usize = 2;

/// Goes through these worlds, some at a time: each has a database of its own.
async fn go_through(mut worlds: impl Iterator<Item = u64>, changes: &mut Changes) -> Result<()> {
    let mut going = JoinSet::new();
    loop {
        while going.len() < AT_ONCE
            && let Some(seed) = worlds.next()
        {
            going.spawn(async move {
                let mut changes = Changes::new();
                world(seed, 80, &mut changes).await?;
                anyhow::Ok(changes)
            });
        }
        let Some(more) = going.join_next().await else {
            return Ok(());
        };
        for (what, (made, refused)) in more?? {
            let all = changes.entry(what).or_default();
            *all = (all.0 + made, all.1 + refused);
        }
    }
}

/// Kinds of change that matter for access. Each has to be made, so that a mistake in how the requests are written does
/// not go unseen.
const KINDS: [&str; 15] = [
    "create",
    "move",
    "share",
    "restrict",
    "trash",
    "come in",
    "tag",
    "untag",
    "publish",
    "delete a tag",
    "write",
    "write anew",
    "duplicate",
    "name a version",
    "restore a version",
];
/// Those that the odd worlds may leave to the even ones, and the other way round. None is in both.
const LEFT_BY_ODD: [&str; 2] = ["come in", "write anew"];
const LEFT_BY_EVEN: [&str; 1] = ["move"];

/// `ZETTEL_LEAK_WORLDS=200 mise run test:leaks` goes through more worlds, from `ZETTEL_LEAK_FIRST` on. A world
/// that failed is made again by its number.
///
/// This is every second one of them, and says what was made and refused there.
async fn half_of_the_worlds(rest: u64, left: &[&str]) -> Result<Changes> {
    let first = setting("ZETTEL_LEAK_FIRST", 1)?;
    let last = first + setting("ZETTEL_LEAK_WORLDS", 2)?;
    let is_mine = |seed: &u64| seed % 2 == rest;
    let mut changes = Changes::new();
    if !(first..last).any(|seed| is_mine(&seed)) {
        return Ok(changes);
    }
    go_through((first..last).filter(is_mine), &mut changes).await?;
    if stage_is_varied(&changes, left).is_err() {
        // What is rare may not happen in the first ones, and any change to the fixtures shuffles them.
        let more = last..last + MORE_WORLDS;
        go_through(more.filter(is_mine), &mut changes).await?;
    }
    let made: u32 = changes.values().map(|(made, _)| made).sum();
    let refused: u32 = changes.values().map(|(_, refused)| refused).sum();
    ensure!(made > 20 && refused > 10, "{changes:?} proves little");
    stage_is_varied(&changes, left)?;
    Ok(changes)
}

// Two tests, because the worlds take a runner minutes: names that follow each other are for different jobs of CI.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn whatever_happens_nobody_learns_what_they_cannot_open() -> Result<()> {
    let changes = half_of_the_worlds(1, &LEFT_BY_ODD).await?;
    println!("made and refused: {changes:?}");
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn whatever_happens_nobody_learns_it_in_the_even_worlds() -> Result<()> {
    let changes = half_of_the_worlds(0, &LEFT_BY_EVEN).await?;
    println!("made and refused: {changes:?}");
    Ok(())
}

#[test]
fn every_kind_of_change_is_made_in_one_half_at_least() {
    for kind in LEFT_BY_ODD {
        assert!(!LEFT_BY_EVEN.contains(&kind), "nobody makes `{kind}`");
    }
}

/// Fails if a kind of change was never made that is not `left` to other worlds.
fn stage_is_varied(changes: &Changes, left: &[&str]) -> Result<()> {
    for what in KINDS.iter().filter(|kind| !left.contains(kind)) {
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
