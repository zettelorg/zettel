//! A model that reads every page in the background, on a server that is killed, copied and set up in every way. The model is
//! the one of the tests, which the server takes from a folder with the file `mock-model`.

use std::path::Path;

use anyhow::{Context as _, Result, ensure};
use tempfile::TempDir;
use zettel_e2e::{Server, Settings, Stage, until};
use zettel_test_support::TestDb;

use crate::verify::verify;

/// Pages that are read as they are now, and all that there are.
const READ: &str = "SELECT count(*)::text FROM page_meaning m JOIN pages p ON p.id = m.page_id
     WHERE m.search_version = p.search_version AND p.trashed_at IS NULL
     UNION ALL SELECT count(*)::text FROM pages WHERE trashed_at IS NULL";
/// Which transaction has stored each: another one means that it was stored again.
const STORED: &str = "SELECT page_id || ' ' || xmin FROM page_meaning ORDER BY page_id";

pub(super) fn with_model(settings: Settings, model: &Path) -> Settings {
    settings
        .set("ZETTEL_MEANING", "on")
        .set("ZETTEL_MEANING_MODEL", model)
        // Whoever wants nothing of AI providers has this all the same.
        .set("ZETTEL_AI", "off")
}

pub(super) fn model() -> Result<TempDir> {
    let folder = TempDir::new()?;
    std::fs::write(folder.path().join("mock-model"), "")?;
    Ok(folder)
}

async fn read(db: &TestDb) -> Result<(usize, usize)> {
    let counts = db.texts(READ, &[]).await?;
    let count = |at: usize| anyhow::Ok(counts[at].as_ref().context("no count")?.parse()?);
    Ok((count(0)?, count(1)?))
}

async fn until_all_are_read(db: &TestDb) -> Result<()> {
    until("every page was read", async || {
        let (read, all) = read(db).await?;
        Ok(read == all)
    })
    .await
}

async fn stored(db: &TestDb) -> Result<Vec<String>> {
    Ok(db.texts(STORED, &[]).await?.into_iter().flatten().collect())
}

/// Behind the back of a server, so that the next one has to find them.
pub(super) async fn add_pages(stage: &Stage, round: u32, count: u32) -> Result<()> {
    let list = stage.pages.team.list.0.to_string();
    let many = "INSERT INTO pages (workspace_id, id, space_id, position, access_list_id, title)
                SELECT l.workspace_id, uuidv7(), l.space_id,
                       'b' || $1 || lpad(to_hex(n), 5, '0') || 'z', l.id, 'Round ' || $1 || ' page ' || n
                  FROM access_lists l, generate_series(1, $2::int) AS n WHERE l.id = $3::uuid";
    let (round, count) = (round.to_string(), count.to_string());
    stage.db.run(many, &[&round, &count, &list]).await?;
    Ok(())
}

/// Killed at any moment, the server loses what it has computed of one page and no more: the next one goes on, and does nothing
/// twice.
#[tokio::test]
async fn a_server_that_is_killed_while_it_reads_goes_on() -> Result<()> {
    let model = model()?;
    let mut stage = Stage::new().await?;
    let settings = with_model(stage.server.settings().clone(), model.path());
    for round in 0..3 {
        stage.server.kill().await?;
        add_pages(&stage, round, 1_500).await?;
        let (before, all) = read(&stage.db).await?;
        stage.server = settings.start().await?;
        until("it is in the middle of it", async || {
            Ok(read(&stage.db).await?.0 > before + 20)
        })
        .await?;
        stage.server.kill().await?;
        let (half, _) = read(&stage.db).await?;
        ensure!(
            half < all,
            "it was done before it was killed: more pages are needed"
        );
        let kept = stored(&stage.db).await?;
        stage.server = settings.start().await?;
        until_all_are_read(&stage.db).await?;
        let now = stored(&stage.db).await?;
        ensure!(
            kept.iter().all(|page| now.binary_search(page).is_ok()),
            "something was read twice"
        );
    }
    let found = verify(stage.server.settings(), &[]).await?;
    let (_, all) = read(&stage.db).await?;
    let said = "stored for search by meaning: ";
    let line = found
        .out
        .lines()
        .find_map(|line| Some(line.split_once(said)?.1));
    let line = line.context("nothing was said of it")?.replace(',', "");
    ensure!(
        found.code == 0 && line == format!("{all}. All of it can be read."),
        "{found:?}"
    );
    stage.end().await
}

/// A backup has what the model knows, or a restore would cost the hours of the first reading once more.
#[tokio::test]
async fn a_restored_backup_is_not_read_again() -> Result<()> {
    let model = model()?;
    let db = TestDb::new().await?;
    let settings = with_model(Settings::new(&db.url())?, model.path());
    let stage = Stage::with(db, &settings).await?;
    until_all_are_read(&stage.db).await?;
    let before = stored(&stage.db).await?;
    let Stage {
        server, db, pages, ..
    } = stage;
    server.stop().await?;
    let original = db.into_original().await?;
    let restored = original.copy().await?;
    // One page that was made after the backup, so that it is known when the server has looked.
    let child = pages.child.0.to_string();
    let edit = "UPDATE pages SET title = 'Another title' WHERE id = $1::uuid";
    restored.run(edit, &[&child]).await?;
    let settings = with_model(Settings::new(&restored.url())?, model.path());
    let server = settings.start().await?;
    until_all_are_read(&restored).await?;
    let after = stored(&restored).await?;
    let again = after
        .iter()
        .filter(|page| before.binary_search(page).is_err());
    let again: Vec<_> = again.collect();
    ensure!(
        again.len() == 1 && again[0].starts_with(&child),
        "{again:?}"
    );
    server.stop().await?;
    restored.close().await?;
    original.close().await
}

/// Whatever is wrong with it, people can work, and the log says what to do.
#[tokio::test]
async fn a_server_that_cannot_have_the_model_starts_all_the_same() -> Result<()> {
    let model = model()?;
    let empty = TempDir::new()?;
    let db = TestDb::new().await?;
    let settings = with_model(Settings::new(&db.url())?, model.path());
    let starts = async |settings: Settings, says: &str| -> Result<()> {
        let server: Server = settings.start().await?;
        server.says(says).await?;
        server.stop().await
    };
    let little = settings.clone().set("ZETTEL_MEMORY", "256MiB");
    starts(
        little,
        "too little memory for it: it has 256 MiB, and 640 MiB are needed. Search finds words only",
    )
    .await?;
    let nowhere = settings.clone().unset("ZETTEL_MEANING_MODEL");
    starts(
        nowhere,
        "ZETTEL_MEANING_MODEL does not say where the model is",
    )
    .await?;
    let wrong = settings.clone().set("ZETTEL_MEANING_MODEL", empty.path());
    starts(
        wrong,
        "there is no such model where ZETTEL_MEANING_MODEL says",
    )
    .await?;
    starts(
        settings.clone(),
        "the model behind search by meaning is open",
    )
    .await?;
    // Whoever has said nothing has it where it can be, and is told how to be without it.
    let usual = settings.unset("ZETTEL_MEANING");
    starts(usual.clone(), "ZETTEL_MEANING=off turns it off").await?;
    let little = usual.set("ZETTEL_MEMORY", "256MiB");
    starts(little, "ZETTEL_MEANING=off ends this line").await?;
    let nothing = db.texts("SELECT count(*)::text FROM page_meaning", &[]);
    assert_eq!(nothing.await?, [Some("0".to_owned())]);
    db.close().await
}

/// The library that runs the model would have a thread for each core otherwise, for nothing.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn the_server_has_the_model_opened_by_one_thread() -> Result<()> {
    let model = model()?;
    let db = TestDb::new().await?;
    let settings = Settings::new(&db.url())?;
    let one = "RTEN_NUM_THREADS=1";
    for (settings, is_one) in [
        (settings.clone(), false),
        (with_model(settings, model.path()), true),
    ] {
        let server = settings.start().await?;
        let environment = std::fs::read(format!("/proc/{}/environ", server.id()?))?;
        let mut variables = environment.split(|byte| *byte == 0);
        assert_eq!(variables.any(|variable| variable == one.as_bytes()), is_one);
        server.stop().await?;
    }
    db.close().await
}
