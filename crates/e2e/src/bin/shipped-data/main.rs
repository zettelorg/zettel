//! Writes the data of a small server to standard output, as SQL for the schema as it is now.
//! `scripts/dev/ship-migrations.sh` keeps it for `tests/journeys/upgrade.rs`. Its one argument is the folder with the model
//! behind search by meaning: the real one, because what it makes of a page is stored.
//!
//! The server is the real one, and its people do what people do: they type, upload, tag, comment, publish, import,
//! paste a link, switch the assistant on and come in through a sign-in provider. So the rows are those that a server
//! of this version writes. What the test reads back by name is in `zettel_e2e::shipped`.

mod after_0_3_3;
mod moved;
mod people;
mod rest;
mod since_0_3_2;
mod since_0_3_3;
mod text;
mod things;

use std::path::Path;
use std::process::Stdio;

use anyhow::{Context as _, Result, ensure};
use tokio::process::Command;
use zettel_ai_mock::MockModels;
use zettel_e2e::{Provider, Settings, Site, Stage, shipped};
use zettel_test_support::TestDb;
use zettel_test_support::container::POSTGRES_TAG;

/// Stops the server as an operator does, so that it writes down what it writes when it stops.
async fn stop(stage: &mut Stage) -> Result<()> {
    stage.server.terminate()?;
    let ended = stage.server.ends().await?;
    ensure!(ended.success(), "it ended with {ended}");
    Ok(())
}

/// The key of the small server before [`shipped::SECRET_KEY`], made up as well. Nothing is sealed with it in the end.
const FIRST_KEY: &str = "b7e04d915c2f68a3307be1dd94c05f8261aa7c3e0f9d48b25613c7e80da49f52";

/// Lets the people of a server do everything once, and leaves the database as a server does that was killed a
/// moment after somebody typed.
async fn fill(db: TestDb, model: &Path) -> Result<TestDb> {
    let site = Site::start().await?;
    // It takes every key.
    let models = MockModels::start_without_a_key().await?;
    let settings = Settings::new(&db.url())?
        .set("ZETTEL_SECRET_KEY", FIRST_KEY)
        .set("ZETTEL_MEANING", "on")
        .set("ZETTEL_MEANING_MODEL", model)
        .set("ZETTEL_LINK_PREVIEWS_ALLOW", site.address().to_string());
    let mut provider = Provider::start(&settings, &people::AT_THE_PROVIDER).await?;
    let settings = people::by_rules(provider.known_to(settings));
    let mut stage = Stage::with(db, &settings).await?;
    people::come(&stage, &mut provider).await?;
    text::write(&stage).await?;
    things::add(&stage, &site, &models).await?;
    moved::talk_and_move(&stage).await?;
    since_0_3_2::write(&stage).await?;
    after_0_3_3::write(&stage).await?;
    stop(&mut stage).await?;

    // The operator has forgotten the key for a while.
    let without_key = settings.clone().unset("ZETTEL_SECRET_KEY");
    stage.server = without_key.start().await?;
    moved::publish_without_a_key(&stage).await?;
    stop(&mut stage).await?;

    // Something writes over what is stored of a page while the server is off, and its people get it back. The operator
    // has another key by then, and everything is sealed with that one.
    text::damage(&stage).await?;
    let settings = settings
        .set("ZETTEL_SECRET_KEY", shipped::SECRET_KEY)
        .set("ZETTEL_SECRET_KEY_BEFORE", FIRST_KEY);
    stage.server = settings.start().await?;
    text::recover(&stage).await?;
    since_0_3_2::settle(&stage).await?;
    since_0_3_3::choose_a_model(&stage, &models).await?;
    text::end_with_unseen_words(&mut stage).await?;
    rest::write(&stage).await?;
    Ok(stage.db)
}

#[tokio::main]
async fn main() -> Result<()> {
    let model = std::env::args_os().nth(1);
    let model =
        model.context("say where the model behind search by meaning is: mise run fetch:model")?;
    let db = fill(TestDb::new().await?, Path::new(&model)).await?;
    // What comes after it is for our driver.
    let url = db.url();
    let url = url.split_once('?').map_or(url.as_str(), |(url, _)| url);
    let dumped = Command::new("docker")
        .args(["run", "--rm", "--network", "host"])
        .arg(format!("postgres:{POSTGRES_TAG}"))
        .args(["pg_dump", "--data-only", "--disable-triggers", "--inserts"])
        .args(["--exclude-table=_sqlx_migrations", url])
        .stdin(Stdio::null())
        .status()
        .await?;
    ensure!(dumped.success(), "pg_dump: {dumped}");
    db.close().await
}
