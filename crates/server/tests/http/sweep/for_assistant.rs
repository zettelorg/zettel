//! The assistant of the server as one more caller of every route. It gets in where a list says so, and nowhere
//! else. Where it gets in it shows nothing of a space that is closed to it, and wherever it asks, no row of
//! any table is different afterwards.
//!
//! It asks for somebody who may do everything in both workspaces, so only what it is can be the reason.

use anyhow::{Context as _, Result, ensure};
use zettel_api::{ApiErrorCode, TokenScope};
use zettel_test_support::fixtures::AssistantWorld;

use super::world::Credential;
use super::{Case, Origin, Promise, Sweep, confined};
use crate::support::{App, whole_rows};

/// The routes that answer the assistant, by the ids of their operations, one in a line. Every other route
/// refuses it. It is written down here so that one more is a decision: the sweep fails on a route that answers
/// and is not in the list, and on a line whose route refuses.
const ANSWERS: &str = include_str!("assistant.txt");

/// What every route but those says to it.
const ONLY_READS: &str = "the assistant reads pages and does nothing else";

pub(super) async fn check(origin: &Origin, case: &Case, promise: &Promise) -> Result<()> {
    let mut sweep = Sweep::new(origin, case, promise).await?;
    // One with connections of its own: what it writes after an answer is waited for below.
    let apart = App::apart(&sweep.db).await?.as_the_assistant();
    std::mem::replace(&mut sweep.app, apart).stop().await;
    let checked = asks(&mut sweep).await;
    sweep.db.close().await?;
    checked.context("as the assistant")
}

/// Whether the list has the route of this case.
fn gets_in(promise: &Promise) -> bool {
    let id = promise.operation.map(|operation| operation.id.as_str());
    id.is_some_and(|id| ANSWERS.lines().any(|line| line == id))
}

#[test]
fn every_line_of_the_list_is_a_route_that_a_program_for_one_space_may_read() -> Result<()> {
    let lines: Vec<_> = ANSWERS.lines().collect();
    ensure!(lines.is_sorted(), "sort the list");
    let promises = super::promises()?;
    for line in lines {
        let mut named = promises.values().filter(|promise| {
            let id = promise.operation.map(|operation| operation.id.as_str());
            id == Some(line)
        });
        let promise = named
            .next()
            .with_context(|| format!("{line} is no route"))?;
        // It is the rule that the gate of the route has for a token, and the assistant passes no other.
        let reads = promise.in_space() && promise.token == Some(TokenScope::Read);
        ensure!(reads, "{line} is not for a program that reads in one space");
    }
    Ok(())
}

async fn asks(sweep: &mut Sweep<'_>) -> Result<()> {
    let world = sweep.world.clone();
    let (a, both) = (&world.a, &world.both);
    world.assistant.agree(&sweep.db, a, both).await?;
    AssistantWorld::open(&sweep.db, world.pages.team.id).await?;
    // Long enough ago that the server writes down the next use of a session.
    let unused = "UPDATE sessions SET last_seen_at = now() - interval '2 hours'";
    sweep.db.run(unused, &[]).await?;
    let person = Credential::cookie(both);
    let before = whole_rows(&sweep.db).await?;
    if gets_in(sweep.promise) {
        reads_what_is_open(sweep, &person).await?;
    } else {
        let call = person.add_to(sweep.call(&sweep.params())?);
        let answer = call.undescribed().await?;
        let refused = answer.refused_as().context("it is not refused")?;
        let words = answer.error()?.message;
        ensure!(
            refused == (403, ApiErrorCode::Forbidden) && words == ONLY_READS,
            "it gets as far as the route: {answer:?}"
        );
    }
    // Not the smallest thing is different, also of what a server writes once the answer is out: when and
    // from where a session was last used.
    let asked = std::mem::replace(&mut sweep.app, App::new(&sweep.db).as_the_assistant());
    asked.settled().await;
    let after = whole_rows(&sweep.db).await?;
    let different: Vec<_> = before.symmetric_difference(&after).collect();
    ensure!(different.is_empty(), "a row is different: {different:?}");
    if gets_in(sweep.promise) {
        // Its person takes back that their text goes to the provider.
        let withdrawn = "DELETE FROM ai_agreements WHERE user_id = $1::uuid";
        sweep.db.run(withdrawn, &[&both.id.0.to_string()]).await?;
        let who = "without the agreement of its person";
        sweep.refuses(&person, ApiErrorCode::Forbidden, who).await?;
    }
    Ok(())
}

async fn reads_what_is_open(sweep: &Sweep<'_>, person: &Credential) -> Result<()> {
    let pages = &sweep.world.pages;
    for (what, page) in [
        ("a page of a closed space", pages.shared),
        ("a page of a private space that is closed", pages.diary),
    ] {
        let world = confined::with_page(&sweep.world, page);
        confined::what_is_outside_is_unknown(sweep, person, &world, what).await?;
    }
    let mut elsewhere = sweep.world.clone();
    elsewhere.pages.team = pages.closed;
    confined::what_is_outside_is_unknown(sweep, person, &elsewhere, "a closed space").await?;

    let answer = sweep.send_as(person).await?;
    let is_right = answer.status == sweep.case.success || sweep.is_stub(&answer);
    ensure!(is_right, "not {}: {answer:?}", sweep.case.success);
    let body = String::from_utf8_lossy(&answer.body);
    for marker in closed(sweep).await? {
        ensure!(!body.contains(&marker), "{marker} is closed: {body}");
    }
    Ok(())
}

/// Ids, names and titles of everything in the workspace that is in a closed space, as they are in JSON.
async fn closed(sweep: &Sweep<'_>) -> Result<Vec<String>> {
    let pages = &sweep.world.pages;
    let found = sweep
        .db
        .texts(
            "SELECT unnest(ARRAY[to_json(id)::text, to_json(title)::text]) FROM pages
              WHERE workspace_id = $1::uuid AND space_id <> $2::uuid
             UNION SELECT unnest(ARRAY[to_json(id)::text, to_json(name)::text]) FROM spaces
              WHERE workspace_id = $1::uuid AND id <> $2::uuid",
            &[
                &sweep.world.a.id.0.to_string(),
                &pages.team.id.0.to_string(),
            ],
        )
        .await?;
    ensure!(found.len() > 6, "too little is closed: {found:?}");
    Ok(found.into_iter().flatten().collect())
}
