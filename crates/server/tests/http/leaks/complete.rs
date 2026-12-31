//! The other side of what is read: nothing is missing from the lists that are supposed to have everything.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context as _, Result, ensure};
use axum::http;
use serde_json::{Value, json};
use uuid::Uuid;

use super::archives;
use super::known::{ids_in, names_only};
use super::page_tree;
use super::people::{Caller, Stage};
use super::rows;
use super::truth::{Truth, VIEW};

/// The id and the level of everything in a list.
fn levels(items: &Value) -> Result<BTreeMap<Uuid, String>> {
    let items = items.as_array().context("it is not a list")?;
    let entry = |item: &Value| {
        let (id, level) = (item["id"].as_str()?, item["level"].as_str()?);
        Some((Uuid::try_parse(id).ok()?, level.to_owned()))
    };
    let entries = items.iter().map(entry);
    entries.collect::<Option<_>>().context("without a level")
}

fn word(level: i16) -> String {
    let word = match level {
        10 => "view",
        20 => "comment",
        30 => "edit",
        40 => "full",
        _ => "nothing",
    };
    word.to_owned()
}

/// Whether `caller` gets into `workspace` at all, with what they show.
pub(super) fn is_in(truth: &Truth, workspace: Uuid, caller: &Caller) -> bool {
    truth.role(workspace, caller.user).is_some()
        && caller.only_with.is_none_or(|only| only == workspace)
        && truth.is_signed_in(caller)
        && truth.is_asked_for(workspace, caller)
}

/// The other side: nothing is missing from the lists that are supposed to have everything, and each thing
/// is there with what the caller may do.
pub(super) async fn complete(
    stage: &Stage,
    workspace: Uuid,
    truth: &Truth,
    caller: &Caller,
) -> Result<()> {
    if !is_in(truth, workspace, caller) {
        return Ok(());
    }
    let list = async |rest: &str| -> Result<Value> {
        let uri = format!("/api/workspaces/{workspace}{rest}");
        let answer = caller.get(&stage.app, &uri).await?;
        answer.json().context(uri)
    };
    let pages = || truth.pages.iter().filter(|it| it.workspace == workspace);
    let level = |page| truth.on_page(caller, page);
    let live: BTreeMap<_, _> = pages()
        .filter(|page| page.trash_root.is_none() && level(page) >= VIEW)
        .map(|page| (page.id, word(level(page))))
        .collect();
    let tree = list("/tree").await?;
    ensure!(tree["next"].is_null(), "the tree has more parts");
    let tree = levels(&tree["items"])?;
    // All of them but the rows of a database that lists them itself.
    let listed = live
        .iter()
        .filter(|(page, _)| !truth.databases.lists(truth, caller, **page));
    let listed: BTreeMap<_, _> = listed.map(|(id, level)| (*id, level.clone())).collect();
    ensure!(tree == listed, "the tree is {tree:?} and not {listed:?}");
    page_tree::is_whole(stage, workspace, caller, live.keys().copied()).await?;
    rows::are_whole(stage, workspace, truth, caller).await?;
    let export = format!("/api/workspaces/{workspace}/export");
    let export = caller.get(&stage.app, &export).await?;
    if caller.is_assistant {
        archives::is_refused(export.status)?;
    } else {
        archives::has_only(&export.body, live.keys().copied().collect())?;
    }

    // The server that has made all changes: its index is behind some of them.
    let search = json!({ "text": "SECRET TEXT", "typing": "in_progress", "sort": "best" });
    let uri = format!("/api/workspaces/{workspace}/search");
    let found = caller
        .send(&stage.app, http::Method::POST, &uri, &search)
        .await?;
    names_only(&truth.known(caller), &found).context("behind")?;
    found.json::<Value>()?;

    let hidden_above = |page: &super::truth::Page| {
        let above = page.parent.and_then(|id| truth.page(id));
        above.is_none_or(|above| level(above) == 0)
    };
    let trashed: BTreeMap<_, _> = pages()
        .filter(|page| page.trash_root.is_some() && level(page) >= VIEW)
        .filter(|page| page.trash_root == Some(page.id) || hidden_above(page))
        .map(|page| (page.id, word(level(page))))
        .collect();
    let trash = levels(&list("/trash").await?["items"])?;
    ensure!(
        trash == trashed,
        "the trash is {trash:?} and not {trashed:?}"
    );

    let mine: BTreeMap<_, _> = (truth.spaces.iter())
        .filter(|space| space.workspace == workspace && truth.on_space(caller, space) >= VIEW)
        .map(|space| (space.id, word(truth.on_space(caller, space))))
        .collect();
    let spaces = levels(&list("/spaces").await?["items"])?;
    ensure!(spaces == mine, "the spaces are {spaces:?} and not {mine:?}");

    // Whoever knows of a tag finds all pages with it that they can read.
    let known: Vec<_> = (truth.tags.iter())
        .filter(|tag| tag.workspace == workspace && truth.knows_tag(caller, tag))
        .collect();
    let tags = ids_in(&list("/tags").await?.to_string());
    let expected: BTreeSet<_> = known.iter().map(|tag| tag.id).collect();
    ensure!(
        tags == expected,
        "the tags are {tags:?} and not {expected:?}"
    );
    for tag in known {
        let found = levels(&list(&format!("/tags/{}/pages", tag.id)).await?["items"])?;
        let has_it = |(page, _): &(&Uuid, &String)| tag.pages.contains(page);
        let expected = live.iter().filter(has_it);
        let expected: BTreeMap<_, _> = expected.map(|(id, level)| (*id, level.clone())).collect();
        ensure!(
            found == expected,
            "{found:?} have the tag, and not {expected:?}"
        );
    }
    Ok(())
}
