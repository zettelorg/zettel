//! A tool that is found and run by another is the same call as under its own name: the same token, the same
//! line to approve, and nothing more than the token may use.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use zettel_api::TokenScope;
use zettel_test_support::TestDb;

use super::lines::{Scene, line};
use super::{Assistant, Told, message, trusted};

/// One that the usual list has only through `find_tools`, and that changes something. The tools that no list
/// has at all are run by the same tool.
const FOUND: &str = "restore_page";

/// The names in the list that a client gets at the address of this assistant: the usual one, if it has no other.
async fn usual_list(assistant: &Assistant) -> Result<BTreeSet<String>> {
    let answer = assistant.send(message("tools/list", json!({}))).await?;
    let result: Value = answer.json()?;
    let tools = result["result"]["tools"].as_array().context("no list")?;
    let names = tools.iter().filter_map(|tool| tool["name"].as_str());
    Ok(names.map(str::to_owned).collect())
}

fn through(arguments: &Value) -> Value {
    json!({ "name": FOUND, "arguments": arguments })
}

async fn trashed(db: &TestDb) -> Result<BTreeSet<String>> {
    let sql = "SELECT id::text FROM pages WHERE trashed_at IS NOT NULL";
    Ok(db.texts(sql, &[]).await?.into_iter().flatten().collect())
}

/// `run_tool` asks for the line that the tool itself asks for, changes nothing without it or with one that is
/// made up, and does the change once with it.
#[tokio::test]
async fn a_tool_that_is_run_by_another_asks_for_the_same_line() -> Result<()> {
    let scene = Scene::new().await?;
    let assistant = scene.assistant(&scene.world.a.owner).await?;
    let usual = usual_list(&assistant).await?;
    ensure!(
        usual.contains("run_tool") && !usual.contains(FOUND),
        "{usual:?}"
    );
    let before = trashed(&scene.db).await?;
    let arguments = json!({ "page_id": scene.pages.trashed, "body": { "to": "original" } });
    let by_name = line(&assistant, FOUND, arguments.clone()).await?;
    let by_another = line(&assistant, "run_tool", through(&arguments)).await?;
    assert_eq!(by_another, by_name);

    let mut made_up = arguments.clone();
    made_up["destination"] = "Read by nobody".into();
    let told = assistant.call("run_tool", through(&made_up)).await?;
    assert_eq!(told.code(), "destination_changed", "{told:?}");
    // What only reads runs nothing that changes, with the right line either.
    let mut approved = arguments;
    approved["destination"] = by_name.into();
    let told = assistant.call("run_read_tool", through(&approved)).await?;
    assert_eq!(told.code(), "call_by_name", "{told:?}");
    assert_eq!(trashed(&scene.db).await?, before);

    assistant
        .call("run_tool", through(&approved))
        .await?
        .done()?;
    // With whatever is below it.
    let after = trashed(&scene.db).await?;
    let back = scene.pages.trashed.0.to_string();
    assert!(before.contains(&back) && !after.contains(&back) && after.is_subset(&before));
    scene.db.close().await
}

/// A tool that runs others goes by the list of the address that it is called at: what that list has under its own
/// name is called by that name, and the tool refuses it, with everything that the change takes and its line.
/// At the address of the list of all that is the tool which the usual list leaves to `run_tool`.
#[tokio::test]
async fn a_tool_that_runs_others_goes_by_the_list_of_its_address() -> Result<()> {
    let scene = Scene::new().await?;
    let usual = scene.assistant(&scene.world.a.owner).await?;
    let all = usual.clone().with_options("?tools=all");
    ensure!(usual_list(&all).await?.contains(FOUND));
    let before = trashed(&scene.db).await?;
    let mut approved = json!({ "page_id": scene.pages.trashed, "body": { "to": "original" } });
    approved["destination"] = line(&usual, FOUND, approved.clone()).await?.into();
    for runner in ["run_tool", "run_read_tool"] {
        let told = all.call(runner, through(&approved)).await?;
        assert_eq!(told.code(), "call_by_name", "{runner}: {told:?}");
    }
    assert_eq!(trashed(&scene.db).await?, before);

    // The usual list has the trash under its own name, so nothing runs it there but that name.
    let page = json!({ "page_id": scene.pages.child });
    ensure!(usual_list(&usual).await?.contains("trash_page"));
    let mut trash = page.clone();
    trash["destination"] = line(&usual, "trash_page", page).await?.into();
    let outer = json!({ "name": "trash_page", "arguments": trash });
    for assistant in [&usual, &all] {
        let told = assistant.call("run_tool", outer.clone()).await?;
        assert_eq!(told.code(), "call_by_name", "{told:?}");
    }
    assert_eq!(trashed(&scene.db).await?, before);
    usual.call("trash_page", trash).await?.done()?;
    assert_ne!(trashed(&scene.db).await?, before);
    scene.db.close().await
}

/// The names that `find_tools` tells when nothing fits, which are all that a token may use.
async fn told_to(assistant: &Assistant) -> Result<BTreeSet<String>> {
    let Told::Done(told) = assistant.call("find_tools", json!({ "query": "" })).await? else {
        anyhow::bail!("nothing was told");
    };
    let areas = told["names"].as_object().context("no names")?;
    let names = areas.values().filter_map(Value::as_array).flatten();
    Ok(names.filter_map(Value::as_str).map(str::to_owned).collect())
}

/// Every token is told the names of the tools that it may use, and of no other: one that reads is told of
/// nothing that changes, and one for a space of nothing about the workspace. What it asks for by name all the
/// same has no arguments, and says that this token cannot use it. That such a tool is refused when it is run all
/// the same, by its name or by another tool, is tried for every tool in `sweep/tools.rs`.
#[tokio::test]
async fn find_tools_tells_a_token_the_names_of_what_it_may_use_and_of_nothing_else() -> Result<()> {
    let scene = Scene::new().await?;
    let (db, a, owner) = (&scene.db, &scene.world.a, &scene.world.a.owner);
    let admin = Assistant::new(&scene.app, trusted(db, a, owner, TokenScope::Admin).await?);
    let all = told_to(&admin).await?;
    ensure!(all.contains("delete_page") && all.contains("list_members"));

    let space = scene.pages.team.id;
    let confined = a.space_token(db, owner, TokenScope::Write, space).await?;
    let mut tokens = vec![("one space", confined)];
    for scope in [TokenScope::Read, TokenScope::Write, TokenScope::Full] {
        tokens.push((scope.as_str(), trusted(db, a, owner, scope).await?));
    }
    for (who, token) in tokens {
        let assistant = Assistant::new(&scene.app, token);
        let theirs = told_to(&assistant).await?;
        ensure!(
            theirs.is_subset(&all),
            "{who} is told of more than an admin"
        );
        let others: Vec<_> = all.difference(&theirs).collect();
        ensure!(!others.is_empty(), "{who} may use everything");
        for some in others.chunks(8) {
            let names: Vec<_> = some.iter().map(|name| name.as_str()).collect();
            let query = json!({ "query": names.join(" ") });
            let found = assistant.call("find_tools", query).await?.done()?;
            let found = found["tools"].as_array().context("no tools")?;
            ensure!(found.len() == some.len(), "{who}: {found:?}");
            for tool in found {
                let call = tool["call"].as_str().context("no call")?;
                let is_out_of_reach = call.starts_with("not_with_this_token: ");
                ensure!(
                    is_out_of_reach && tool["input_schema"].is_null(),
                    "{who}: {tool}"
                );
            }
        }
    }
    scene.db.close().await
}

/// Nobody is offered a route that is not built: it is in no list, `find_tools` does not name it, and neither its
/// own name nor a tool that runs others reaches it. The catalog says which those are, from the mark on the route.
#[tokio::test]
async fn a_route_that_is_not_built_is_offered_to_nobody() -> Result<()> {
    let scene = Scene::new().await?;
    let (db, a, owner) = (&scene.db, &scene.world.a, &scene.world.a.owner);
    let admin = Assistant::new(&scene.app, trusted(db, a, owner, TokenScope::Admin).await?);
    let mut offered = told_to(&admin).await?;
    for options in ["", "?tools=all"] {
        let listed = admin.clone().with_options(options);
        offered.extend(usual_list(&listed).await?);
    }
    let routes = crate::described::catalog()?.operations().iter();
    for stub in routes.filter(|route| !route.is_built) {
        let name = stub.id.as_str();
        ensure!(!offered.contains(name), "{name} is offered");
        let found = admin.call("find_tools", json!({ "query": name })).await?;
        let found = found.done()?;
        let found = found["tools"].as_array().context("no tools")?;
        ensure!(
            found.iter().all(|tool| tool["name"] != name),
            "{name} is found"
        );
        for runner in ["run_tool", "run_read_tool"] {
            let outer = json!({ "name": name, "arguments": {} });
            let told = admin.call(runner, outer).await?;
            ensure!(told.code() == "bad_request", "{runner} {name}: {told:?}");
        }
        let by_name = admin.call(name, json!({})).await;
        let refusal = by_name.err().map(|refusal| format!("{refusal:#}"));
        let is_unknown = refusal.is_some_and(|refusal| refusal.contains("there is no tool"));
        ensure!(is_unknown, "{name} answers under its own name");
    }
    scene.db.close().await
}
