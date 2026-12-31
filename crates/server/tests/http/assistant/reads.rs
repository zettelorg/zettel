//! The assistant of the server asks the routes of the API for the person who asked it. Only the server says that a
//! request is the assistant's, and what the person may do and has agreed to counts anew with each request.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context as _, Result, ensure};
use axum::http::{HeaderName, Method, StatusCode, header};
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, PageId, TokenScope};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, AssistantWorld, Fixture, PageWorld, World};

use crate::support::{Answer, App};
use crate::tenancy::uri;

/// Workspace A with the assistant, to which its first team space is open. The owner and the member have agreed.
async fn stage() -> Result<(TestDb, World, PageWorld, App)> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let assistant = AssistantWorld::create(&db, &world.a).await?;
    assistant.agree(&db, &world.a, &world.a.member).await?;
    AssistantWorld::open(&db, pages.team.id).await?;
    let app = App::new(&db);
    Ok((db, world, pages, app))
}

/// The live pages that an answer of `/tree` has.
fn pages_in(answer: &Answer) -> Result<BTreeSet<PageId>> {
    let tree: Value = answer.json()?;
    let pages = tree["items"].as_array().context("no pages")?;
    let ids = pages.iter().map(|page| page["id"].clone());
    Ok(ids.map(serde_json::from_value).collect::<Result<_, _>>()?)
}

/// What the assistant gets when it asks for the pages of `actor`.
async fn asked(app: &App, workspace: &Fixture, actor: &Actor) -> Result<Answer> {
    let call = app
        .as_the_assistant()
        .call(Method::GET, &uri(workspace, "/tree"));
    call.cookie(actor).undescribed().await
}

#[tokio::test]
async fn nothing_that_a_client_sends_makes_a_request_the_assistants() -> Result<()> {
    let (db, world, pages, app) = stage().await?;
    let (a, owner) = (&world.a, &world.a.owner);
    let board = "INSERT INTO access_grants (workspace_id, access_list_id, user_id, level)
                 SELECT workspace_id, id, $1::uuid, 40 FROM access_lists WHERE id = $2::uuid";
    let ids = [owner.id.0.to_string(), pages.closed.list.0.to_string()];
    db.run(board, &[&ids[0], &ids[1]]).await?;
    // The assistant does not see the page of the closed space, and its person does.
    let for_the_assistant = pages_in(&asked(&app, a, owner).await?)?;
    assert!(for_the_assistant.contains(&pages.root) && !for_the_assistant.contains(&pages.shared));

    let names = [
        "channel",
        "x-channel",
        "x-zettel-channel",
        "x-zettel-assistant",
        "x-assistant",
        "x-forwarded-channel",
        "x-internal",
        "via",
        "forwarded",
        "from",
        "user-agent",
    ];
    let words = ["assistant", "Assistant", "Channel::Assistant", "1", "true"];
    for query in [
        "?channel=assistant",
        "?assistant=true",
        "?via=assistant",
        "?as=assistant",
    ] {
        let call = app.call(Method::GET, &(uri(a, "/tree") + query));
        let answer = call.cookie(owner).undescribed().await?;
        assert_eq!(answer.refused_as()?, (400, ApiErrorCode::BadRequest));
    }
    for word in words {
        let mut call = app.call(Method::GET, &uri(a, "/tree"));
        for name in names {
            call = call.header(HeaderName::from_static(name), word);
        }
        let cookie = format!("{}; channel={word}; assistant={word}", owner.cookie());
        let answer = call.header(header::COOKIE, cookie).undescribed().await?;
        let seen = pages_in(&answer)?;
        assert!(
            seen.contains(&pages.shared),
            "{word}: it is no person any more"
        );

        // And it still changes things, which the assistant never does.
        let favorite = uri(a, &format!("/pages/{}/favorite", pages.root.0));
        let mut call = app.call(Method::PUT, &favorite);
        for name in names {
            call = call.header(HeaderName::from_static(name), word);
        }
        let body = json!({ "order": { "to": "first" } });
        let call = call.cookie(owner).json(body.to_string());
        let answer = call.undescribed().await?;
        assert_eq!(answer.status, StatusCode::NO_CONTENT, "{word}: {answer:?}");
        // A body that says so has a field too many.
        let body = json!({ "order": { "to": "first" }, "channel": word, "assistant": true });
        let call = app.call(Method::PUT, &favorite).cookie(owner);
        let answer = call.json(body.to_string()).undescribed().await?;
        assert_eq!(answer.refused_as()?, (400, ApiErrorCode::BadRequest));
    }
    let kept = "SELECT page_id::text FROM page_favorites WHERE user_id = $1::uuid";
    let kept = db.texts(kept, &[&ids[0]]).await?;
    assert!(
        !kept.is_empty(),
        "nothing was changed, so nothing was tried"
    );
    db.close().await
}

/// Where the sources of the server name the way of the assistant. Whatever sends a request this way is the one
/// place that makes a request the assistant's: it gets its line here, with what it is.
const NAMED_IN: [&str; 4] = [
    // Makes it so: a request that the server itself makes for a question, with the session of whoever asked it. The
    // router that it goes into is in the extensions of a request, which nobody fills from outside.
    MAKES_IT,
    // Reads it from the extensions of a request, and makes the credential of it.
    "auth/principal.rs",
    // Refuses it whatever is not on the list of its routes, which is there.
    "http/assistant.rs",
    // Lets it pass without a turn, which its person holds.
    "http/callers.rs",
];

const MAKES_IT: &str = "assistant/inside.rs";

fn sources(folder: &Path, found: &mut Vec<(String, String)>) -> Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            sources(&path, found)?;
        } else if path.extension().is_some_and(|it| it == "rs") {
            let name = path.to_string_lossy().replace('\\', "/");
            found.push((name, std::fs::read_to_string(&path)?));
        }
    }
    Ok(())
}

#[test]
fn only_the_listed_places_of_the_server_name_the_way_of_the_assistant() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut found = Vec::new();
    for crate_sources in ["server/src", "mcp/src", "tools/src", "ai/src"] {
        sources(&root.join(crate_sources), &mut found)?;
    }
    ensure!(found.len() > 100, "too few sources: {}", found.len());
    let way = ["Channel", "Assistant"].join("::");
    let mut naming = BTreeSet::new();
    for (name, text) in &found {
        if !text.contains(&way) {
            continue;
        }
        let (_, rest) = name.split_once("/src/").context("no source")?;
        naming.insert(rest.to_owned());
        if rest == MAKES_IT {
            // Once, around a clone of the application that no request from outside gets into.
            let made = text.matches("Extension(").count();
            let around = "Inside(app.clone().layer(assistant))";
            ensure!(
                made == 2 && text.contains(around),
                "{name} makes more of it"
            );
            continue;
        }
        // A request becomes the assistant's by its extensions alone. Nothing else may put the way there.
        for making in [
            format!("Extension({way})"),
            format!("insert({way})"),
            format!("Some({way})"),
        ] {
            ensure!(
                !text.contains(&making),
                "{name} makes a request the assistant's"
            );
        }
    }
    let listed: BTreeSet<_> = NAMED_IN.iter().map(|name| (*name).to_owned()).collect();
    ensure!(naming == listed, "{naming:?} name it, and not {listed:?}");
    Ok(())
}

#[tokio::test]
async fn the_assistant_stops_with_the_session_the_agreement_the_switch_and_the_offer() -> Result<()>
{
    let (db, world, pages, app) = stage().await?;
    let (a, owner, member) = (&world.a, &world.a.owner, &world.a.member);
    let workspace = a.id.0.to_string();
    let refused = async |actor: &Actor| {
        let answer = asked(&app, a, actor).await?;
        anyhow::Ok(answer.refused_as()?)
    };
    let forbidden = (403, ApiErrorCode::Forbidden);
    for (take, put_back) in [
        (
            "DELETE FROM ai_agreements WHERE workspace_id = $1::uuid",
            "INSERT INTO ai_agreements (workspace_id, user_id, origin)
             SELECT m.workspace_id, m.user_id, c.origin FROM memberships m, ai_connections c
              WHERE m.workspace_id = $1::uuid AND m.role <> 'guest'",
        ),
        (
            "DELETE FROM ai_workspaces WHERE workspace_id = $1::uuid",
            "INSERT INTO ai_workspaces (workspace_id, connection_id, model)
             SELECT $1::uuid, connection_id, model FROM ai_models",
        ),
        (
            "DELETE FROM ai_connection_workspaces WHERE workspace_id = $1::uuid",
            "INSERT INTO ai_connection_workspaces (workspace_id, connection_id)
             SELECT $1::uuid, id FROM ai_connections",
        ),
        (
            "UPDATE ai_connections SET origin = 'http://127.0.0.1:10', address = 'http://127.0.0.1:10/v1'
              WHERE id IN (SELECT connection_id FROM ai_workspaces WHERE workspace_id = $1::uuid)",
            "UPDATE ai_connections SET origin = 'http://127.0.0.1:9', address = 'http://127.0.0.1:9/v1'
              WHERE id IN (SELECT connection_id FROM ai_workspaces WHERE workspace_id = $1::uuid)",
        ),
    ] {
        assert!(pages_in(&asked(&app, a, owner).await?)?.contains(&pages.root));
        ensure!(db.run(take, &[&workspace]).await? > 0, "{take}");
        assert_eq!(refused(owner).await?, forbidden, "{take}");
        ensure!(db.run(put_back, &[&workspace]).await? > 0, "{put_back}");
    }

    // What its person can open counts as it is now: a page that is shared away, a role, a space that is closed.
    let seen = pages_in(&asked(&app, a, member).await?)?;
    assert!(seen.contains(&pages.restricted) && seen.contains(&pages.root));
    let list = pages.restricted_list.0.to_string();
    let unshared = "DELETE FROM access_grants WHERE access_list_id = $1::uuid";
    ensure!(db.run(unshared, &[&list]).await? > 0, "nothing was shared");
    let seen = pages_in(&asked(&app, a, member).await?)?;
    assert!(!seen.contains(&pages.restricted) && seen.contains(&pages.root));
    let role = "UPDATE memberships SET role = 'guest' WHERE workspace_id = $1::uuid AND user_id = $2::uuid";
    db.run(role, &[&workspace, &member.id.0.to_string()])
        .await?;
    // A guest has no assistant, whatever they agreed to before.
    assert_eq!(refused(member).await?, forbidden);
    let closed = "UPDATE spaces SET assistant = 'closed' WHERE id = $1::uuid";
    db.run(closed, &[&pages.team.id.0.to_string()]).await?;
    assert_eq!(pages_in(&asked(&app, a, owner).await?)?, BTreeSet::new());

    // It has the session of its person and nothing else: no token, and nobody without a session.
    let secret = a.api_token(&db, owner, TokenScope::Admin).await?;
    let as_the_assistant = app.as_the_assistant();
    let with_a_token = as_the_assistant.call(Method::GET, &uri(a, "/tree"));
    let with_a_token = with_a_token.header(header::AUTHORIZATION, format!("Bearer {secret}"));
    let nobody = (401, ApiErrorCode::Unauthenticated);
    assert_eq!(with_a_token.undescribed().await?.refused_as()?, nobody);
    let ended = "DELETE FROM sessions WHERE user_id = $1::uuid";
    db.run(ended, &[&owner.id.0.to_string()]).await?;
    assert_eq!(refused(owner).await?, nobody);
    db.close().await
}

/// It reads for a person, and is none: whatever takes the person at the browser refuses it.
#[tokio::test]
async fn the_assistant_is_nobody_outside_of_a_workspace() -> Result<()> {
    let (db, world, _pages, app) = stage().await?;
    let app = app.as_the_assistant();
    let forbidden = (403, ApiErrorCode::Forbidden);
    for (method, path) in [
        (Method::GET, "/api/session"),
        (Method::GET, "/api/me"),
        (Method::GET, "/api/workspaces"),
        (Method::POST, "/api/auth/logout"),
        (Method::GET, "/api/health"),
        (Method::GET, "/api/openapi.json"),
        (Method::GET, "/api/no-such-route"),
        (Method::GET, "/api/admin/assistant"),
        (Method::GET, "/"),
        // The endpoint for AI clients is beside the application, and no way in either.
        (Method::GET, "/api/mcp"),
        (Method::POST, "/api/mcp"),
    ] {
        for actor in [&world.a.owner, &world.instance_admin] {
            let call = app.call(method.clone(), path).cookie(actor);
            let answer = call.undescribed().await?;
            let refused = answer.refused_as().with_context(|| path.to_owned())?;
            assert_eq!(refused, forbidden, "{path}");
        }
    }
    let still = "SELECT id::text FROM sessions WHERE user_id = $1::uuid";
    let still = db.texts(still, &[&world.a.owner.id.0.to_string()]).await?;
    assert_eq!(still.len(), 1, "it has signed its person out");
    db.close().await
}
