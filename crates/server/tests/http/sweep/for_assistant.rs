//! The assistant of the server as one more caller of every route. It gets in where a token for one space gets in
//! that only reads, and nowhere else. Where it gets in it shows nothing of a space that is closed to it, and
//! wherever it asks, nothing is different afterwards.
//!
//! It asks for somebody who may do everything in both workspaces, so only what it is can be the reason.

use anyhow::{Context as _, Result, ensure};
use zettel_api::{ApiErrorCode, TokenScope};
use zettel_ops::{Answer as Documented, Audience, Effect};
use zettel_test_support::fixtures::AssistantWorld;

use super::world::Credential;
use super::{Case, Promise, Sweep, confined, effects};

pub(super) async fn check(case: &Case, promise: &Promise) -> Result<()> {
    let mut sweep = Sweep::new(case, promise).await?;
    sweep.app = sweep.app.as_the_assistant();
    let checked = asks(&sweep).await;
    sweep.db.close().await?;
    checked.context("as the assistant")
}

/// Whether the document says of a route what it says of those that the assistant may ask. Nothing in the
/// server reads it this way: there the gate of each route decides.
fn gets_in(promise: &Promise) -> bool {
    let Some(operation) = promise.operation else {
        return false;
    };
    let is_for_members = match operation.audience {
        Audience::Member
        | Audience::FullMember
        | Audience::WorkspaceAdmin
        | Audience::WorkspaceOwner => true,
        Audience::Public
        | Audience::Session
        | Audience::InstanceAdmin
        | Audience::WorkspaceMaker
        | Audience::Token => false,
    };
    // It keeps nothing open: what it may read is asked anew with each request.
    let ends = match operation.answer {
        Documented::Socket => false,
        Documented::Nothing
        | Documented::Json(_)
        | Documented::Bytes(_)
        | Documented::Events(_)
        | Documented::Redirect => true,
    };
    is_for_members && ends && promise.in_space() && promise.token == Some(TokenScope::Read)
}

async fn asks(sweep: &Sweep<'_>) -> Result<()> {
    let world = &sweep.world;
    let (a, both) = (&world.a, &world.both);
    world.assistant.agree(&sweep.db, a, both).await?;
    AssistantWorld::open(&sweep.db, world.pages.team.id).await?;
    let person = Credential::cookie(both);
    let before = effects::Rows::read(&sweep.db).await?;
    if gets_in(sweep.promise) {
        reads_what_is_open(sweep, &person).await?;
    } else {
        let call = person.add_to(sweep.call(&sweep.params())?);
        let answer = call.undescribed().await?;
        let refused = answer.refused_as().context("it is not refused")?;
        ensure!(
            refused == (403, ApiErrorCode::Forbidden),
            "it gets in: {answer:?}"
        );
    }
    let after = effects::Rows::read(&sweep.db).await?;
    effects::check(Some(Effect::Read), &before, &after).context("it changed something")?;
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
