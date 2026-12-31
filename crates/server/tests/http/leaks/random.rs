//! Random requests by everybody, one after the other. After each, nobody can do more than they were given,
//! and the answer told its reader nothing they may not know.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result, ensure};
use axum::http::Method;
use serde_json::Value;
use uuid::Uuid;
use zettel_test_support::fixtures::AssistantWorld;

use super::chance::Chance;
use super::known::{ids_in, marks, names_only};
use super::people::{Caller, Readers, Stage};
use super::reads::{Tally, everything};
use super::steps::{Gain, Step, Steps};
use super::together::repeated;
use super::truth::{FULL, Truth};
use super::values;
use crate::support::Answer;

/// How often each kind of change was made, and refused.
pub(super) type Changes = BTreeMap<&'static str, (u32, u32)>;

/// Fails if somebody has more access to a page that was there before, without having been given it.
fn nobody_gained(
    stage: &Stage,
    before: &Truth,
    after: &Truth,
    caller: &Caller,
    gain: Gain,
) -> Result<()> {
    for page in &before.pages {
        let Some(now) = after.page(page.id) else {
            continue;
        };
        let may_give = gain == Gain::ByFullAccess && before.on_page(caller, page) == FULL;
        for person in &stage.callers {
            let had = before.person_on_page(person.user, page);
            let has = after.person_on_page(person.user, now);
            ensure!(
                has <= had || may_give || gain == Gain::Only(person.user),
                "{} goes from {had} to {has} on {}",
                person.name,
                page.title
            );
        }
    }
    Ok(())
}

/// What a person says who agrees that anybody may read a page.
const AGREED: &str = "?public=accept";

/// What may put a page where a public link shows it.
fn may_publish(step: &Step) -> bool {
    matches!(
        step.what,
        "move"
            | "inherit"
            | "restore"
            | "restore elsewhere"
            | "move two"
            | "restore two"
            | "restore two elsewhere"
    )
}

/// Fails if visitors can read a page that was there before, and nobody has said so.
fn nothing_became_public(
    before: &Truth,
    after: &Truth,
    (caller, step): (&Caller, &Step),
) -> Result<()> {
    if matches!(step.what, "publish" | "change a link") {
        return Ok(());
    }
    for page in &before.pages {
        let Some(now) = after.page(page.id) else {
            continue;
        };
        let has_agreed = step.uri.ends_with(AGREED) && caller.token().is_none();
        ensure!(
            !after.is_shown(now) || before.is_shown(page) || (has_agreed && may_publish(step)),
            "{} is public now",
            page.title
        );
    }
    Ok(())
}

/// The same request about something that is not there.
struct Twin {
    step: Step,
    /// What stands in the place of what: the ids, and the names of tags, that `caller` does not know of.
    instead: Vec<(String, String)>,
}

impl Twin {
    /// The answer to the first request, with the words of this one where it repeats what was sent.
    fn answer(&self, answer: &Answer) -> Result<String> {
        let mut text = std::str::from_utf8(&answer.body)?.to_owned();
        for (hidden, nothing) in &self.instead {
            text = text.replace(hidden, nothing);
        }
        Ok(text)
    }
}

/// The same request about ids that nothing has, wherever it names something that `caller` cannot open.
fn about_nothing(step: &Step, truth: &Truth, workspace: Uuid, caller: &Caller) -> Option<Twin> {
    let mut twin = step.clone();
    let mut body = step.body.to_string();
    let mut instead = Vec::new();
    let named = marks(&body);
    for tag in truth.tags.iter().filter(|tag| named.contains(&tag.name)) {
        if step.what == "tag two" && truth.hides(workspace, caller, tag.id) {
            let nothing = "TAG-999999.".to_owned();
            body = body.replace(&tag.name, &nothing);
            instead.push((tag.name.clone(), nothing));
        }
    }
    for id in ids_in(&format!("{} {body}", step.uri)) {
        if truth.hides(workspace, caller, id) && !truth.properties.may_be_put_back(caller, id) {
            let (id, nothing) = (id.to_string(), Uuid::now_v7().to_string());
            twin.uri = twin.uri.replace(&id, &nothing);
            body = body.replace(&id, &nothing);
            instead.push((id, nothing));
        }
    }
    twin.body = serde_json::from_str(&body).ok()?;
    let is_another = twin.uri != step.uri || twin.body != step.body;
    is_another.then_some(Twin {
        step: twin,
        instead,
    })
}

async fn send(stage: &Stage, caller: &Caller, step: &Step) -> Result<Answer> {
    let method = step.method.clone();
    caller.send(&stage.app, method, &step.uri, &step.body).await
}

/// Makes one request and looks at everything it did. What is there afterwards.
async fn take(
    stage: &Stage,
    steps: &mut Steps,
    before: &Truth,
    (caller, step): (&Caller, &Step),
    changes: &mut Changes,
) -> Result<Truth> {
    let answer = send(stage, caller, step).await?;
    ensure!(!answer.status.is_server_error(), "{answer:?}");
    let after = before.next(&stage.db).await?;
    after.every_link_has_somebody_to_answer_for_it()?;
    let (made, refused) = changes.entry(step.what).or_default();
    let twin = about_nothing(step, before, steps.workspace, caller);
    // To take away what is not there succeeds, and so it does when it is hidden.
    let is_nothing_done = twin.is_some() && step.method == Method::DELETE;
    if !answer.status.is_success() || is_nothing_done {
        *refused += 1;
        ensure!(
            before.is_unchanged_in(&after),
            "it was refused, or is about something hidden, and changed something"
        );
        let known = if is_nothing_done && answer.status.is_success() {
            // How the thing is that the hidden one was to be taken off, and that is none of what is hidden.
            before.known(caller)
        } else {
            repeated(step).and(values::choices(before, caller, step))
        };
        names_only(&known, &answer)?;
        if let Some(twin) = twin {
            let nothing = send(stage, caller, &twin.step).await?;
            let is_same = nothing.body == twin.answer(&answer)?.as_bytes();
            ensure!(
                nothing.status == answer.status && is_same,
                "what is hidden can be told from nothing: {answer:?} and {nothing:?}"
            );
        }
        return before.next(&stage.db).await;
    }
    *made += 1;
    ensure!(twin.is_none(), "it was done with something hidden");
    names_only(&before.known(caller).and(after.known(caller)), &answer)?;
    nobody_gained(stage, before, &after, caller, step.gain)?;
    nothing_became_public(before, &after, (caller, step))?;
    if matches!(step.what, "invite" | "invite a guest") {
        let made: Value = answer.json()?;
        let url = made["link"]["url"].as_str().context("no link")?;
        let (_, secret) = url.split_once('#').context("no secret")?;
        steps.links.push(secret.to_owned());
    }
    Ok(after)
}

/// Whether everybody reads everything once it has happened. Each single change is looked at anyway.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reading {
    Never,
    AtTheEnd,
}

/// One world, in which `count` things happen.
pub(super) async fn world(
    seed: u64,
    count: u32,
    reading: Reading,
    changes: &mut Changes,
) -> Result<Tally> {
    let mut stage = Stage::new().await?;
    let pages = super::furnish(&stage.db, &stage.world.a).await?;
    super::furnish(&stage.db, &stage.world.b).await?;
    AssistantWorld::for_what_admins_made(&stage.db, &stage.world.a).await?;
    stage.add_programs(pages.team.id).await?;
    let open = [pages.team.id, pages.private.id, pages.empty.id];
    stage.let_the_assistant_read(&open).await?;
    super::links::keep_addresses(&stage).await?;
    super::mark(&stage).await?;
    stage.open_rooms().await?;
    let mut steps = Steps {
        chance: Chance::new(seed),
        workspace: stage.world.a.id.0,
        links: vec![stage.world.a.invite_token.clone(), pages.page_invite_token],
        named: 1000,
    };
    let mut older = Steps {
        chance: Chance::new(seed),
        links: Vec::new(),
        named: 5000,
        ..steps
    };
    let mut truth = Truth::read(&stage.db).await?;
    truth.databases.has_a_row_alone(&truth, &stage.callers)?;
    for number in 0..count {
        let kind = steps.chance.of(&[0, 0, 0, 1, 1, 2, 3, 4, 5]).copied();
        let next = match kind {
            Some(0) => steps.on_pages(&truth, &stage.callers),
            Some(1) => steps.on_access(&truth, &stage.callers),
            Some(3) => steps.on_tags(&truth, &stage.callers),
            Some(4) => steps.on_texts(&truth, &stage.callers),
            Some(5) => steps.on_several(&truth, &stage.callers),
            Some(_) | None => steps.on_people(&truth, &stage.callers),
        };
        // Beside the others, which are the same ones as without them.
        let on_versions = (number % 8 == 7)
            .then(|| older.on_versions(&truth, &stage.callers))
            .flatten();
        let on_values = (number % 4 == 1)
            .then(|| older.on_values(&truth, &stage.callers))
            .flatten();
        // There may be nothing to do it with, such as a page in the trash.
        for (caller, mut step) in next.into_iter().chain(on_versions).chain(on_values) {
            if may_publish(&step) && !steps.chance.one_in(3) {
                step.uri += AGREED;
            }
            let taken = take(&stage, &mut steps, &truth, (caller, &step), changes).await;
            truth = taken.with_context(|| {
                let Step { uri, body, .. } = &step;
                let who = &caller.name;
                format!(
                    "world {seed}, step {number}: {who} did `{}`: {uri} {body}",
                    step.what
                )
            })?;
        }
    }
    let tally = match reading {
        Reading::Never => Tally::default(),
        Reading::AtTheEnd => everybody_reads(&mut stage, &truth, steps.workspace)
            .await
            .with_context(|| format!("world {seed}, after {count} steps"))?,
    };
    stage.app.stop().await;
    stage.db.close().await?;
    Ok(tally)
}

/// Reads every route about everything, as everybody, and what a visitor with a public link gets.
async fn everybody_reads(stage: &mut Stage, truth: &Truth, workspace: Uuid) -> Result<Tally> {
    let mut tally = Tally::default();
    // What the server does by itself would change what is there while it is read, which takes minutes on a slow machine.
    stage.close_rooms().await?;
    let truth = truth.next(&stage.db).await?;
    let asked = (&*stage, Readers::Everybody);
    everything(asked, workspace, &truth, &mut tally).await?;
    let asked = super::links::everybody_asks(stage, workspace, &truth).await;
    asked.context("addresses")?;
    let read = super::visitors::everything(stage, &truth).await;
    read.context("visitors")?;
    Ok(tally)
}
