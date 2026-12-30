//! Every tool of the MCP endpoint with everybody who must not get through, with the arguments of the cases.
//!
//! A tool is refused exactly as its route is: the same request is made both ways, with the same token, and
//! what comes back has the same code. A new route is covered without a new test.
//!
//! And whoever made a token reads afterwards what a program tried with it and may not do: every tool that
//! changes something is called with every token that is not enough for it, and has to leave its line.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result, ensure};
use axum::http::StatusCode;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value, json};
use zettel_api::{SpaceId, TokenScope};
use zettel_ops::{Exposure, Operation};
use zettel_test_support::{TestDb, until_equal};

use super::world::{Credential, World, swapped, tenant_rows};
use super::{Case, Promise, Sweep, promises};
use crate::mcp::{Assistant, Told, runner_of, trusted};
use crate::support::App;

/// The cases of one area. Each area is a test of its own, so that they run side by side: together they would
/// take longer with every new route.
type Area = fn() -> Vec<Case>;

const AREAS: [Area; 19] = [
    super::cases_tenancy::cases,
    super::cases_spaces::cases,
    super::cases_pages::cases,
    super::cases_live::cases,
    super::cases_identity::cases,
    super::cases_sso::cases,
    super::cases_bodies::cases,
    super::cases_files::cases,
    super::cases_tags::cases,
    super::cases_imports::cases,
    super::cases_search::cases,
    super::cases_previews::cases,
    super::cases_versions::cases,
    super::cases_comments::cases,
    super::cases_properties::cases,
    super::cases_rows::cases,
    super::cases_databases::cases,
    super::cases_many::cases,
    super::cases_inbox::cases,
];

fn is_tool(operation: &Operation) -> bool {
    match operation.tool {
        Exposure::Core | Exposure::Listed | Exposure::ByName => true,
        Exposure::Off(_) => false,
    }
}

/// The arguments of a tool for what `case` sends about `world`, by the definition of the tool.
fn arguments(case: &Case, world: &World, definition: &Value) -> Result<Value> {
    let properties = &definition["inputSchema"]["properties"];
    let mut arguments = Map::new();
    for (name, value) in (case.path)(world) {
        if name != "workspace_id" {
            arguments.insert(name.to_owned(), value.into());
        }
    }
    let query = (case.query)(world);
    for pair in query.trim_start_matches('?').split('&') {
        let Some((name, value)) = pair.split_once('=') else {
            continue;
        };
        // Only a person can say this, so no tool has it.
        if name == "public" {
            ensure!(properties[name].is_null(), "a program is asked");
            continue;
        }
        let value = match properties[name]["type"].as_str() {
            Some("array") => value.split(',').map(Value::from).collect::<Value>(),
            Some("integer") => value.parse::<i64>()?.into(),
            Some(_) | None => value.into(),
        };
        arguments.insert(name.to_owned(), value);
    }
    let mut body = (case.body)(world);
    // Of a route that takes bytes, these are the bytes.
    if let Some(bytes) = body.as_str() {
        arguments.insert("content".to_owned(), STANDARD.encode(bytes).into());
    }
    if let Some(body) = body.as_object_mut() {
        // The tool answers this itself.
        body.remove("access_change");
        // No program is still typing.
        body.remove("typing");
        // A body whose fields are no arguments is one argument as a whole. A field can be called `body` too.
        let is_whole = body.keys().any(|field| properties[field].is_null());
        if is_whole {
            arguments.insert("body".to_owned(), Value::Object(body.clone()));
        } else {
            arguments.append(body);
        }
    }
    let known = properties.as_object().context("no properties")?;
    let unknown = arguments.keys().find(|name| !known.contains_key(*name));
    ensure!(
        unknown.is_none(),
        "the definition does not know {unknown:?}"
    );
    Ok(Value::Object(arguments))
}

/// The definitions that a token with every right gets: all tools there are.
async fn definitions(sweep: &Sweep<'_>) -> Result<Vec<Value>> {
    let (a, both) = (&sweep.world.a, &sweep.world.both);
    let token = trusted(&sweep.db, a, both, TokenScope::Admin).await?;
    Assistant::new(&sweep.app, token).tools().await
}

fn definition(all: &[Value], name: &str) -> Result<Value> {
    let mut found = all.iter().filter(|tool| tool["name"] == name);
    found.next().cloned().context("it is not in the list")
}

/// Somebody who must not get through, or not as far as the case goes.
struct Attempt {
    who: String,
    token: String,
    /// Whose ids it sends.
    about: World,
    /// Why not.
    why: Why,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    /// The token may not use the tool, whatever it is called with. Its owner reads that it was tried.
    TheToken,
    /// What it names is not in its reach, which looks as if it were not there.
    ItsReach,
}

/// The tokens that are not enough for a tool that takes `needed`, in one space or not: by their scope,
/// without the consent for AI clients, and for one space where the tool is for none.
async fn too_weak(sweep: &Sweep<'_>, needed: TokenScope, in_space: bool) -> Result<Vec<Attempt>> {
    let (db, world, both) = (&sweep.db, &*sweep.world, &sweep.world.both);
    let attempt = |who: String, token| Attempt {
        who,
        token,
        about: world.clone(),
        why: Why::TheToken,
    };
    let mut attempts = Vec::new();
    for scope in TokenScope::ALL.iter().filter(|scope| **scope < needed) {
        let token = trusted(db, &world.a, both, *scope).await?;
        attempts.push(attempt(format!("the scope {}", scope.as_str()), token));
    }
    if needed > TokenScope::Read {
        let token = world.a.api_token(db, both, TokenScope::Admin).await?;
        attempts.push(attempt("no consent".to_owned(), token));
    }
    if !in_space {
        let space = world.pages.team.id;
        let confined = world
            .a
            .space_token(db, both, TokenScope::Write, space)
            .await?;
        attempts.push(attempt("one space".to_owned(), confined));
    }
    Ok(attempts)
}

/// Everybody who must not get through, or not as far as the case goes: a token, and whose ids it sends.
async fn attempts(sweep: &Sweep<'_>) -> Result<Vec<Attempt>> {
    let (db, world, both) = (&sweep.db, &*sweep.world, &sweep.world.both);
    let needed = sweep.promise.token.context("it takes no token")?;
    let mut attempts = too_weak(sweep, needed, sweep.promise.in_space()).await?;
    let elsewhere = |who: &str, token, about| Attempt {
        who: who.to_owned(),
        token,
        about,
        why: Why::ItsReach,
    };
    let names_something = {
        let (here, there) = (world, &swapped(world));
        let ids = |world: &World| {
            let path = (sweep.case.path)(world).into_iter();
            let path: Vec<_> = path.filter(|(name, _)| *name != "workspace_id").collect();
            (path, (sweep.case.query)(world), (sweep.case.body)(world))
        };
        ids(here) != ids(there)
    };
    if names_something {
        let of_b = trusted(db, &world.b, both, TokenScope::Admin).await?;
        attempts.push(elsewhere("a token of B", of_b, world.clone()));
        let of_a = trusted(db, &world.a, both, TokenScope::Admin).await?;
        attempts.push(elsewhere("ids of B", of_a, swapped(world)));
        let space: SpaceId = world.pages.closed.id;
        let scope = needed.min(TokenScope::Write);
        let other = world.a.space_token(db, both, scope, space).await?;
        attempts.push(elsewhere("another space", other, world.clone()));
    }
    Ok(attempts)
}

/// What the route answers to the same token, for the workspace the token is for: a code, or `done`.
async fn by_rest(sweep: &Sweep<'_>, token: &str, about: &World) -> Result<String> {
    let workspace = workspace_of(&sweep.db, token).await?;
    let mut path = (sweep.case.path)(about);
    for (name, value) in &mut path {
        if *name == "workspace_id" {
            value.clone_from(&workspace);
        }
    }
    let call = sweep.call_on(&App::for_ai_clients(&sweep.db), &path, about)?;
    let answer = Credential::Token(token.to_owned())
        .add_to(call)
        .send()
        .await?;
    if answer.status.is_success() {
        return Ok("done".to_owned());
    }
    let (_, code) = answer.refused_as()?;
    Ok(code.as_str().to_owned())
}

async fn workspace_of(db: &TestDb, token: &str) -> Result<String> {
    let sql =
        "SELECT workspace_id::text FROM api_tokens WHERE token_sha256 = sha256($1::text::bytea)";
    let found = db.texts(sql, &[token]).await?;
    found.into_iter().flatten().next().context("no such token")
}

async fn check(case: &Case, promise: &Promise, name: &str) -> Result<()> {
    let sweep = Sweep::new(case, promise).await?;
    let checked = route_and_twin(&sweep, name).await;
    sweep.db.close().await?;
    checked
}

/// The tool of a route, and the one beside it that agrees to new readers of the page, if there is one.
async fn route_and_twin(sweep: &Sweep<'_>, name: &str) -> Result<()> {
    let all = definitions(sweep).await?;
    let twin = format!("{name}{AGREEING}");
    if let Ok(definition) = definition(&all, &twin) {
        in_vain_and_listed(sweep, &twin, &definition).await?;
    }
    refused_as_its_route_is(sweep, name, &definition(&all, name)?).await
}

/// A tool that is no route, and not the twin of one, is called by nobody here: it needs its own test that
/// what a token may not do with it is listed. (The tools that find and run the others are not among the
/// definitions: what they run is refused and listed as the tool that it is.)
#[tokio::test]
async fn every_tool_is_a_route_or_the_twin_of_one() -> Result<()> {
    let promises = promises()?;
    let cases = super::cases_pages::cases();
    let case = cases.first().context("no case")?;
    let promise = promises.get(case.op).context("no promise")?;
    let sweep = Sweep::new(case, promise).await?;
    let all = definitions(&sweep).await;
    sweep.db.close().await?;
    let documented = promises.values().filter_map(|promise| promise.operation);
    let routes: BTreeSet<_> = documented.map(|operation| operation.id.as_str()).collect();
    let (all, mut twins) = (all?, 0);
    for tool in &all {
        let name = tool["name"].as_str().context("no name")?;
        let route = name.strip_suffix(AGREEING);
        twins += usize::from(route.is_some());
        let is_called = routes.contains(route.unwrap_or(name));
        assert!(is_called, "a tool that no test here calls: {name}");
    }
    assert!(twins > 0, "no tool agrees to new readers");
    // Those that the usual list lacks are tried through the tool that runs them: a client has no other way.
    let found = all.iter().filter(|tool| runner_of(tool).is_some()).count();
    assert!(found > 20, "{found} tools are not in the usual list");
    Ok(())
}

/// How a tool is called that agrees that other people read the page afterwards.
const AGREEING: &str = "_changing_access";

/// Such a tool takes a token that may share, for the whole workspace. With any other it is refused before
/// its route is asked what the call would do, and its owner reads all the same that it was tried: nothing
/// that a program may not do says more about it than this.
async fn in_vain_and_listed(sweep: &Sweep<'_>, twin: &str, definition: &Value) -> Result<()> {
    let arguments = arguments(sweep.case, &sweep.world, definition)?;
    for attempt in too_weak(sweep, TokenScope::Full, false).await? {
        let Attempt { who, token, .. } = &attempt;
        let assistant = Assistant::new(&sweep.app, token);
        // As a model calls it first, and then with a line, as one that made the line up.
        let mut with_line = arguments.clone();
        with_line["consequence"] = "Share it with everybody".into();
        for arguments in [arguments.clone(), with_line] {
            let told = assistant.call(twin, arguments).await?;
            ensure!(
                told.code() == "not_with_this_token",
                "{who}: {twin} says {told:?}"
            );
        }
        let listed = was_tried(&sweep.db, token, twin, "forbidden", 2).await;
        listed.with_context(|| format!("{who}: what it tried is not listed"))?;
    }
    Ok(())
}

async fn refused_as_its_route_is(sweep: &Sweep<'_>, name: &str, definition: &Value) -> Result<()> {
    let definition = definition.clone();
    let (a, b) = (&sweep.world.a, &sweep.world.b);
    let rows = async || {
        let (a, b) = (
            tenant_rows(&sweep.db, a).await?,
            tenant_rows(&sweep.db, b).await?,
        );
        anyhow::Ok((rows_that_count(a), rows_that_count(b)))
    };
    let attempts = attempts(sweep).await?;
    let before = rows().await?;
    let changes = definition["annotations"]["readOnlyHint"] != true;
    for Attempt {
        who,
        token,
        about,
        why,
    } in attempts
    {
        let assistant = Assistant::new(&sweep.app, &token);
        // A tool that the usual list lacks is tried as a client reaches it: through the tool that runs it.
        let arguments = arguments(sweep.case, &about, &definition)?;
        let told = assistant
            .insist_through(runner_of(&definition), name, arguments)
            .await?;
        let expected = by_rest(sweep, &token, &about).await?;
        ensure!(
            told.code() == expected,
            "{who}: the route says {expected}, and the tool {told:?}"
        );
        let is_harmless = match &told {
            Told::Refused(_) => true,
            // Deleting what is not there succeeds, and so does listing nothing.
            Told::Done(answer) => {
                *answer == json!({ "done": true })
                    || answer["items"] == json!([])
                    || answer["hits"] == json!([])
            }
        };
        ensure!(is_harmless, "{who}: {told:?}");
        if changes && why == Why::TheToken {
            // Once as a tool, and once the same request to the route.
            let listed = was_tried(&sweep.db, &token, name, told.code(), 2).await;
            listed.with_context(|| format!("{who}: what it tried is not listed"))?;
        }
    }
    let after = rows().await?;
    ensure!(
        before == after,
        "something changed: {before:?} became {after:?}"
    );

    let needed = sweep.promise.token.context("it takes no token")?;
    let token = trusted(&sweep.db, a, &sweep.world.both, needed).await?;
    let assistant = Assistant::new(&sweep.app, &token);
    let arguments = arguments(sweep.case, &sweep.world, &definition)?;
    // The way that a client goes, also for what succeeds: its line and its place in the activity are those of
    // the tool, whatever ran it.
    let through = runner_of(&definition);
    let reads = definition["annotations"]["readOnlyHint"] == true;
    if !reads {
        let asked = async || {
            assistant
                .call_through(through, name, arguments.clone())
                .await
        };
        only_says_what_it_would_do(sweep, asked).await?;
    }
    let told = assistant.insist_through(through, name, arguments).await?;
    ensure!(told.code() == "done", "it does not succeed: {told:?}");
    let expected = if reads {
        Vec::new()
    } else {
        vec![format!("{name} done 1")]
    };
    has_activity(&sweep.db, &token, &expected).await?;
    if sweep.case.success == StatusCode::NO_CONTENT {
        ensure!(told == Told::Done(json!({ "done": true })), "{told:?}");
    }
    Ok(())
}

/// Without the line that says what it does, a tool answers with the line, and nothing has happened. A route
/// that commits without asking whether that was approved fails here.
async fn only_says_what_it_would_do(
    sweep: &Sweep<'_>,
    asked: impl AsyncFn() -> Result<Told>,
) -> Result<()> {
    let rows = async || {
        let rows = tenant_rows(&sweep.db, &sweep.world.a).await?;
        anyhow::Ok(rows_that_count(rows))
    };
    let before = rows().await?;
    let mut lines = Vec::new();
    for _ in 0..2 {
        let told = asked().await?;
        ensure!(
            told.code() == "destination_needed",
            "nobody is asked: {told:?}"
        );
        let Told::Refused(error) = told else {
            continue;
        };
        let argument = error["field"].as_str().context("no field")?;
        let line = error[argument].as_str().context("no line")?;
        lines.push(line.to_owned());
    }
    ensure!(lines[0].len() > 10 && lines[0] == lines[1], "{lines:?}");
    let after = rows().await?;
    ensure!(before == after, "asking changed {before:?} to {after:?}");
    Ok(())
}

/// Waits until the owner of `token` reads this about it, each with how often: the operation, what became of
/// it, and the number of attempts that the line counts. The line about a question goes away after the answer.
async fn has_activity(db: &TestDb, token: &str, expected: &[String]) -> Result<()> {
    let lines = "SELECT operation || ' ' || coalesce(outcome, 'open') || ' ' || attempts FROM token_activity
                  WHERE token_id = (SELECT id FROM api_tokens WHERE token_sha256 = sha256($1::text::bytea))
                  ORDER BY id";
    until_equal(
        "the activity is written down",
        &expected.to_vec(),
        async || {
            let found = db.texts(lines, &[token]).await?;
            Ok(found.into_iter().flatten().collect::<Vec<_>>())
        },
    )
    .await
}

/// Waits until the owner of `token` reads that it tried `tool` so often and was refused for this reason, and
/// nothing else about it. Attempts that are alike are counted into one line, so the lines are added up.
async fn was_tried(db: &TestDb, token: &str, tool: &str, code: &str, times: u32) -> Result<()> {
    let counted = "SELECT operation || ' ' || coalesce(outcome, 'open') || ' ' || sum(attempts)
                     FROM token_activity
                    WHERE token_id = (SELECT id FROM api_tokens WHERE token_sha256 = sha256($1::text::bytea))
                    GROUP BY operation, outcome";
    let expected = [Some(format!("{tool} {code} {times}"))];
    until_equal("the activity is counted", &expected.to_vec(), async || {
        db.texts(counted, &[token]).await
    })
    .await
}

/// All but what is remembered of every attempt.
fn rows_that_count(rows: Vec<Option<String>>) -> Vec<String> {
    let rows = rows.into_iter().flatten();
    rows.filter(|row| !row.starts_with("token_activity "))
        .collect()
}

async fn refused_as_their_routes_are(area: Area) -> Result<()> {
    let promises = promises()?;
    let mut problems = Vec::new();
    for case in area() {
        let promise = promises.get(case.op).with_context(|| case.op.to_owned())?;
        let Some(operation) = promise.operation.filter(|operation| is_tool(operation)) else {
            continue;
        };
        let name = operation.id.as_str();
        if let Err(problem) = check(&case, promise, name).await {
            problems.push(format!("{name}: {problem:#}"));
        }
    }
    ensure!(problems.is_empty(), "\n{}", problems.join("\n"));
    Ok(())
}

macro_rules! each_area {
    ($($name:ident = $index:literal),* $(,)?) => {
        $(
            #[tokio::test]
            async fn $name() -> Result<()> {
                refused_as_their_routes_are(AREAS[$index]).await
            }
        )*

        /// That every tool is in an area with a test.
        #[test]
        fn every_tool_is_in_a_test() -> Result<()> {
            assert_eq!([$($index),*], std::array::from_fn::<usize, { AREAS.len() }, _>(|index| index));
            let promises = promises()?;
            let documented = promises.values().filter_map(|promise| promise.operation);
            let mut expected: Vec<_> = documented.filter(|it| is_tool(it)).map(|it| it.id.as_str()).collect();
            expected.sort_unstable();
            let cases = AREAS.iter().flat_map(|area| area());
            let operations = cases.filter_map(|case| promises.get(case.op)?.operation);
            let mut tried: Vec<_> = operations.filter(|it| is_tool(it)).map(|it| it.id.as_str()).collect();
            tried.sort_unstable();
            assert_eq!(tried, expected);
            Ok(())
        }
    };
}

each_area! {
    tools_of_the_workspace_are_refused_as_their_routes_are = 0,
    tools_of_spaces_are_refused_as_their_routes_are = 1,
    tools_of_pages_are_refused_as_their_routes_are = 2,
    tools_of_live_events_are_refused_as_their_routes_are = 3,
    tools_of_accounts_are_refused_as_their_routes_are = 4,
    tools_of_single_sign_on_are_refused_as_their_routes_are = 5,
    tools_of_texts_are_refused_as_their_routes_are = 6,
    tools_of_files_are_refused_as_their_routes_are = 7,
    tools_of_tags_are_refused_as_their_routes_are = 8,
    tools_of_imports_are_refused_as_their_routes_are = 9,
    tools_of_search_are_refused_as_their_routes_are = 10,
    tools_of_previews_are_refused_as_their_routes_are = 11,
    tools_of_versions_are_refused_as_their_routes_are = 12,
    tools_of_comments_are_refused_as_their_routes_are = 13,
    tools_of_properties_are_refused_as_their_routes_are = 14,
    tools_of_rows_are_refused_as_their_routes_are = 15,
    tools_of_databases_are_refused_as_their_routes_are = 16,
    tools_of_many_rows_are_refused_as_their_routes_are = 17,
    tools_of_the_inbox_are_refused_as_their_routes_are = 18,
}
