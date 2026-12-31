//! Writes the data of a small server to standard output, as SQL for the schema as it is now.
//! `scripts/dev/ship-migrations.sh` keeps it for `tests/journeys/upgrade.rs`.
//!
//! The server is the real one, and its people do what people do: they type, upload, tag, comment, publish, import,
//! paste a link, switch the assistant on and come in through a sign-in provider. So the rows are those that a server
//! of this version writes. What the test reads back by name is in `zettel_e2e::shipped`.

mod moved;
mod people;
mod rest;
mod text;
mod things;

use std::process::Stdio;

use anyhow::{Result, ensure};
use tokio::process::Command;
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

/// Lets the people of a server do everything once, and leaves the database as a server does that was killed a
/// moment after somebody typed.
async fn fill(db: TestDb) -> Result<TestDb> {
    let site = Site::start().await?;
    let settings = Settings::new(&db.url())?
        .set("ZETTEL_SECRET_KEY", shipped::SECRET_KEY)
        .set("ZETTEL_LINK_PREVIEWS_ALLOW", site.address().to_string());
    let mut provider = Provider::start(&settings, &people::AT_THE_PROVIDER).await?;
    let settings = people::by_rules(provider.known_to(settings));
    let mut stage = Stage::with(db, &settings).await?;
    people::come(&stage, &mut provider).await?;
    text::write(&stage).await?;
    things::add(&stage, &site).await?;
    moved::talk_and_move(&stage).await?;
    stop(&mut stage).await?;

    // The operator has forgotten the key for a while.
    let without_key = settings.clone().unset("ZETTEL_SECRET_KEY");
    stage.server = without_key.start().await?;
    moved::publish_without_a_key(&stage).await?;
    stop(&mut stage).await?;

    // Something writes over what is stored of a page while the server is off, and its people get it back.
    text::damage(&stage).await?;
    stage.server = settings.start().await?;
    text::recover(&stage).await?;
    text::end_with_unseen_words(&mut stage).await?;
    rest::write(&stage).await?;
    Ok(stage.db)
}

#[tokio::main]
async fn main() -> Result<()> {
    let db = fill(TestDb::new().await?).await?;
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
