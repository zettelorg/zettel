//! What is searched for, and what a search says beside the pages that it finds: spaces by their names, and nothing about
//! people whom its reader may not know.

use anyhow::{Context as _, Result, ensure};
use axum::http::Method;
use serde_json::{Value, json};
use uuid::Uuid;
use zettel_api::{ApiErrorCode, SearchResponse};

use super::complete::is_in;
use super::people::{Caller, Stage};
use super::truth::{Truth, VIEW};
use crate::support::Answer;

/// For everything there is, by its name and by its id.
pub(super) fn questions(truth: &Truth) -> Vec<(Option<Uuid>, Value)> {
    let search = |text: &str, field: &str, named: Value| json!({ "text": text, "typing": "in_progress", field: named, "sort": "best" });
    let words = ["", "SECRET", "secret", "SECRE", "SECRTE", "ROOM"].into_iter();
    let titles = truth.pages.iter().map(|page| page.title.as_str());
    let spaces = truth.spaces.iter().map(|space| space.name.as_str());
    let mut searches: Vec<_> = words
        .chain(titles)
        .chain(spaces)
        .map(|text| (None, search(text, "tags", json!([]))))
        .collect();
    let people = truth.accounts.iter();
    searches.extend(people.map(|user| (None, search("", "created_by_ids", json!([user])))));
    searches.push((None, search("", "created_by", json!(["me"]))));
    // Also of a workspace that the caller is not in.
    let tags = truth.tags.iter();
    searches.extend(tags.map(|tag| (None, search("", "tags", json!([tag.name])))));
    let mut about = |id: Uuid, field: &str| {
        searches.push((Some(id), search("", field, json!([id]))));
    };
    for page in &truth.pages {
        about(page.id, "below_page_ids");
    }
    for space in &truth.spaces {
        about(space.id, "space_ids");
    }
    for tag in &truth.tags {
        about(tag.id, "tag_ids");
    }
    about(Uuid::now_v7(), "below_page_ids");
    searches
}

/// Somebody with an account here, as a search can name them.
struct Somebody {
    id: Uuid,
    email: String,
    name: String,
}

async fn everybody(stage: &Stage) -> Result<Vec<Somebody>> {
    let all = "SELECT id::text || '|' || email || '|' || display_name FROM users ORDER BY id";
    let mut people = Vec::new();
    for line in stage.db.texts(all, &[]).await?.into_iter().flatten() {
        let mut parts = line.splitn(3, '|').map(str::to_owned);
        let mut part = || parts.next().context("it has three parts");
        people.push(Somebody {
            id: part()?.parse()?,
            email: part()?,
            name: part()?,
        });
    }
    Ok(people)
}

/// Every space that `caller` can open is found by its name, and nobody learns from a name or an address whether somebody has
/// an account here, if they may not read the list of the members.
pub(super) async fn check(
    stage: &Stage,
    workspace: Uuid,
    truth: &Truth,
    caller: &Caller,
) -> Result<()> {
    if !is_in(truth, workspace, caller) {
        return Ok(());
    }
    let at = format!("/api/workspaces/{workspace}/search");
    let ask = async |search: Value| -> Result<Answer> {
        caller.send(&stage.app, Method::POST, &at, &search).await
    };
    for space in &truth.spaces {
        let is_theirs = space.workspace == workspace && truth.on_space(caller, space) >= VIEW;
        let found = ask(json!({ "text": space.name })).await?;
        let found: SearchResponse = found.json().context("a search for a space")?;
        let is_found = found.spaces.iter().any(|it| it.id.0 == space.id);
        ensure!(is_found == is_theirs, "{}: {:?}", space.name, found.spaces);
    }

    let made_by = async |who: &str| ask(json!({ "created_by": [who] })).await;
    let people = everybody(stage).await?;
    let members = people
        .iter()
        .filter(|it| truth.role(workspace, it.id).is_some());
    let members: Vec<_> = members.map(|it| it.id).collect();
    let knows_people = caller.only_in.is_none()
        && !caller.is_assistant
        && truth.role(workspace, caller.user) != Some("guest");
    let nobody = made_by("nobody@example.org").await?;
    for somebody in &people {
        let (by_email, by_name) = (
            made_by(&somebody.email).await?,
            made_by(&somebody.name).await?,
        );
        if !knows_people {
            for answer in [by_email, by_name] {
                let refused = answer.refused_as()?;
                ensure!(refused == (403, ApiErrorCode::Forbidden), "{answer:?}");
                ensure!(answer.body == nobody.body, "{answer:?}");
            }
            continue;
        }
        if members.contains(&somebody.id) {
            by_email.json::<Value>().context("a member")?;
            continue;
        }
        let said = by_email
            .error()?
            .message
            .replace(&somebody.email, "nobody@example.org");
        ensure!(said == nobody.error()?.message, "{by_email:?}");
        // Whoever is called alike can be listed, and they are not one of those.
        let said = String::from_utf8(by_name.body.to_vec())?;
        ensure!(!said.contains(&somebody.email), "{said}");
    }
    Ok(())
}
