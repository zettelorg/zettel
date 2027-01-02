//! An admin of the server has all pages read by a model of their own. The server is killed while it reads, the model goes away
//! and comes back, and in the end nothing goes there any more.
//!
//! A choice is no change of the writers in `writing/`: it needs a trial that only one server has in its memory, so nobody can send
//! it again to the next one.

use anyhow::{Context as _, Result, ensure};
use serde_json::json;
use zettel_ai_mock::{MEANING, Misbehaviour, MockModels};
use zettel_api::{
    AiConnection, MeaningOverview, MeaningReading, MeaningState, MeaningTrial, SearchResponse,
};
use zettel_e2e::{Member, Person, Stage, until};
use zettel_test_support::TestDb;

use crate::meaning::{add_pages, model, with_model};
use crate::verify::verify;

/// How many pages each model has read, the one with the most first.
const READ: &str =
    "SELECT count(*)::text FROM page_meaning GROUP BY made_by ORDER BY count(*) DESC";

async fn read(db: &TestDb) -> Result<Vec<usize>> {
    let counts = db.texts(READ, &[]).await?;
    let counts = counts.into_iter().flatten();
    counts.map(|count| Ok(count.parse()?)).collect()
}

async fn overview(root: &Person) -> Result<MeaningOverview> {
    Ok(root.call("get_meaning_overview", &[]).get().await?)
}

/// What somebody finds who looks for a page that is called so.
async fn finds(member: &Member, text: &str) -> Result<SearchResponse> {
    let search = json!({ "text": text, "typing": "complete" });
    let call = member.call("search_pages", &[]).body(&search);
    Ok(call.get().await?)
}

/// Connects the program with the model, tries the model, and has it read the pages: from then on it answers only when it is let go.
async fn choose(root: &Person, provider: &MockModels) -> Result<AiConnection> {
    let wanted = json!({
        "name": "At home", "provider": "compatible", "address": provider.address(),
        "key": { "change": "none" }, "models": [], "reach": { "to": "made_by_admins" },
        "person_daily_tokens": 1_000, "workspace_daily_tokens": 1_000,
    });
    let added = root.call("add_assistant_connection", &[]).body(&wanted);
    let added: AiConnection = added.get().await?;
    let wanted = json!({ "connection_id": added.id, "model": MEANING });
    let begun = root.call("start_meaning_trial", &[]).body(&wanted);
    begun.get::<MeaningOverview>().await?;
    until("the model was tried", async || {
        let trial = overview(root).await?.trial;
        Ok(!matches!(trial, MeaningTrial::Running { .. }))
    })
    .await?;
    let trial = overview(root).await?.trial;
    let MeaningTrial::Fit { fit, .. } = trial else {
        anyhow::bail!("{trial:?}");
    };
    let chosen =
        json!({ "reader": "tried", "trial_id": fit.id, "origin": fit.model.destination.origin });
    provider.hold();
    let chosen = root.call("set_meaning_model", &[]).body(&chosen);
    chosen.get::<MeaningOverview>().await?;
    Ok(added)
}

#[tokio::test]
async fn a_model_of_ones_own_reads_all_pages_whatever_happens_to_the_server() -> Result<()> {
    let model = model()?;
    let provider = MockModels::start_without_a_key().await?;
    let mut stage = Stage::new().await?;
    let settings = with_model(stage.server.settings().clone(), model.path()).unset("ZETTEL_AI");
    stage.server.kill().await?;
    add_pages(&stage, 1, 200).await?;
    let open = "UPDATE spaces SET assistant = 'open' WHERE kind = 'team'";
    stage.db.run(open, &[]).await?;
    let all = "SELECT count(*)::text FROM pages WHERE trashed_at IS NULL";
    let all = stage.db.texts(all, &[]).await?;
    let all: usize = all[0].as_ref().context("no count")?.parse()?;
    stage.server = settings.start().await?;
    let before = vec![all];
    until("the model of the server has read everything", async || {
        Ok(read(&stage.db).await? == before)
    })
    .await?;

    // Killed in the middle, and the one before has lost nothing by it.
    let root = Person::signed_in(stage.server.url(), &stage.world.instance_admin)?;
    let connection = choose(&root, &provider).await?;
    until("the other one is in the middle of it", async || {
        let counts = read(&stage.db).await?;
        if counts.len() == 2 && counts[1] > 20 {
            return Ok(true);
        }
        // Each request waits until it is let go here, so it gets no further than this.
        if provider.held() > 0 {
            provider.let_go();
        }
        Ok(false)
    })
    .await?;
    stage.server.kill().await?;
    let counts = read(&stage.db).await?;
    ensure!(
        counts.len() == 2 && counts[0] == all && counts[1] < all,
        "{counts:?}"
    );
    provider.let_go_of_all();
    stage.server = settings.start().await?;
    let root = Person::signed_in(stage.server.url(), &stage.world.instance_admin)?;
    until("it has read all that it may", async || {
        Ok(overview(&root).await?.reading == MeaningReading::Ready)
    })
    .await?;
    until("what the one before has made is gone", async || {
        Ok(read(&stage.db).await?.len() == 1)
    })
    .await?;
    let sent: String = provider
        .got()
        .iter()
        .map(|it| it.body.to_string())
        .collect();
    ensure!(
        !sent.contains("Diary"),
        "a private space that nobody has opened"
    );
    let looked = verify(stage.server.settings(), &[]).await?;
    ensure!(looked.code == 0, "{looked:?}");

    // It is away: whoever searches finds words.
    provider.misbehave(Misbehaviour::Refuse(503));
    let owner = stage.member(&stage.world.a.owner)?;
    let found = finds(&owner, "Budget").await?;
    ensure!(
        found.items.iter().any(|hit| hit.title.as_str() == "Budget"),
        "{found:?}"
    );
    until("an admin is told why", async || {
        finds(&owner, "Budget").await?;
        Ok(overview(&root).await?.trouble.is_some())
    })
    .await?;
    provider.misbehave(None);

    // Without the connection nothing goes there, and the one of the server reads everything once more.
    let gone = root.call("delete_assistant_connection", &[&connection.id]);
    gone.done().await?;
    let asked = provider.got().len();
    until("the one of the server has read everything", async || {
        Ok(read(&stage.db).await? == before)
    })
    .await?;
    // There is much to read and somebody who searches, also for a server that starts anew: and all of it is for the one here.
    stage.server.kill().await?;
    add_pages(&stage, 2, 50).await?;
    stage.server = settings.start().await?;
    until("the new pages are read", async || {
        Ok(read(&stage.db).await? == [all + 50])
    })
    .await?;
    let owner = stage.member(&stage.world.a.owner)?;
    until("a question was understood", async || {
        let found = finds(&owner, "what does the budget say").await?;
        Ok(found.meaning == MeaningState::Ready)
    })
    .await?;
    let root = Person::signed_in(stage.server.url(), &stage.world.instance_admin)?;
    let now = overview(&root).await?;
    ensure!(
        now.model.is_none() && now.reading == MeaningReading::Ready,
        "{now:?}"
    );
    ensure!(provider.got().len() == asked, "something was sent there");
    stage.end().await
}
