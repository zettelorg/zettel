//! What a server writes since 0.3.3: an admin has chosen a model of their own for search by meaning.

use std::time::Duration;

use anyhow::Result;
use serde_json::json;
use zettel_ai_mock::{MEANING, MockModels};
use zettel_api::{AiConnection, MeaningOverview, MeaningReading, MeaningTrial};
use zettel_e2e::{Person, Stage, shipped, until};
use zettel_test_support::{Seen, until_within};

/// Each model of which something is stored.
const READERS: &str = "SELECT DISTINCT encode(made_by, 'hex') FROM page_meaning";

/// The admin of the server connects a model, tries it and chooses it. It reads the pages of every space that is open to the
/// assistant, and then nothing is left of what the model that comes with the server had made.
pub(crate) async fn choose_a_model(stage: &Stage, models: &MockModels) -> Result<()> {
    let root = Person::signed_in(stage.server.url(), &stage.world.instance_admin)?;
    let wanted = json!({
        "name": shipped::AT_HOME, "provider": "compatible", "address": models.address(),
        "key": { "change": "none" }, "models": [], "reach": { "to": "made_by_admins" },
        "person_daily_tokens": 1_000, "workspace_daily_tokens": 1_000,
    });
    let added = root.call("add_assistant_connection", &[]).body(&wanted);
    let added: AiConnection = added.get().await?;
    let wanted = json!({ "connection_id": added.id, "model": MEANING });
    let begun = root.call("start_meaning_trial", &[]).body(&wanted);
    begun.get::<MeaningOverview>().await?;
    let overview = async || -> Result<MeaningOverview> {
        Ok(root.call("get_meaning_overview", &[]).get().await?)
    };
    until("the model was tried", async || {
        Ok(!matches!(
            overview().await?.trial,
            MeaningTrial::Running { .. }
        ))
    })
    .await?;
    let trial = overview().await?.trial;
    let MeaningTrial::Fit { fit, .. } = trial else {
        anyhow::bail!("{trial:?}");
    };
    let chosen =
        json!({ "reader": "tried", "trial_id": fit.id, "origin": fit.model.destination.origin });
    let chosen = root.call("set_meaning_model", &[]).body(&chosen);
    chosen.get::<MeaningOverview>().await?;
    until_within(
        "it has read every page that it may",
        Duration::from_mins(5),
        Duration::from_millis(500),
        async || {
            let now = overview().await?.reading;
            let readers = stage.db.texts(READERS, &[]).await?;
            Ok(if now == MeaningReading::Ready && readers.len() == 1 {
                Seen::Yes(())
            } else {
                Seen::NotYet(format!("{now:?}, {readers:?}"))
            })
        },
    )
    .await
}
