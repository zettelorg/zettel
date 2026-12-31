//! What is asked about the rows of a database.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result, ensure};
use axum::http::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use super::people::{Caller, Stage};
use super::truth::Truth;

/// A question for rows: for all of them, by each view there is in either workspace, by one that is not there, in groups, and where each page is. No id
/// goes with a question, though it names a view: who may know of that is decided by the database in the path, which the question
/// is asked of as well.
pub(super) fn questions(truth: &Truth) -> Vec<(Option<Uuid>, Value)> {
    let views = truth.databases.views.iter().map(|(_, view)| *view);
    let by_view = views.chain([Uuid::now_v7()]);
    let by_view = by_view.map(|view| json!({ "view_id": view, "limit": 1000 }));
    // Where all pages are that there are, rows or not, in each group: an answer has the row before one as well.
    let pages = truth.pages.iter().map(|page| page.id).take(100);
    let pages: Vec<Uuid> = pages.collect();
    let all = json!({ "sorts": [{ "field": "title" }] });
    [all, json!({ "page_ids": pages })]
        .into_iter()
        .chain(by_view)
        .map(|it| (None, it))
        .collect()
}

/// Every row that somebody can open is in the list of its database, once, however small its parts are, and none besides.
pub(super) async fn are_whole(
    stage: &Stage,
    workspace: Uuid,
    truth: &Truth,
    caller: &Caller,
) -> Result<()> {
    if caller.is_assistant {
        return Ok(());
    }
    for database in truth.databases.open_to(truth, workspace, caller) {
        let expected: BTreeSet<Uuid> = truth
            .pages
            .iter()
            .filter(|page| page.parent == Some(database) && page.trash_root.is_none())
            .filter(|page| truth.on_page(caller, page) > 0)
            .map(|page| page.id)
            .collect();
        let uri = format!("/api/workspaces/{workspace}/databases/{database}/search");
        let (mut found, mut after) = (Vec::new(), Value::Null);
        loop {
            let body = json!({ "limit": 1, "after": after, "sorts": [{ "field": "title" }] });
            let answer = caller.send(&stage.app, Method::POST, &uri, &body).await?;
            let part: Value = answer.json().with_context(|| caller.name.clone())?;
            ensure!(part["count"] == expected.len(), "{part}");
            for row in part["items"].as_array().context("no rows")? {
                let id = row["id"].as_str().context("no id")?;
                found.push(Uuid::try_parse(id)?);
            }
            after = part["next"].clone();
            if after.is_null() {
                break;
            }
            ensure!(found.len() <= expected.len(), "it has no end");
        }
        let once: BTreeSet<Uuid> = found.iter().copied().collect();
        ensure!(
            once == expected && once.len() == found.len(),
            "{} finds {found:?} and not {expected:?}",
            caller.name
        );
    }
    Ok(())
}
