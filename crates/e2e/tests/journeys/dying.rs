//! A server that is killed in the middle of its work, again and again.
//!
//! `ZETTEL_E2E_ROUNDS` says how many times, for a long run by hand. Each round writes something else.

use anyhow::{Context as _, Result, ensure};
use zettel_e2e::{Rounds, Settings, Stage, rounds, until};
use zettel_test_support::TestDb;

use crate::writing::{Fate, Writer, everybody_writes};

#[tokio::test]
async fn nothing_that_was_answered_is_lost_and_nothing_is_half_done() -> Result<()> {
    for rounds in rounds(12)? {
        is_killed(rounds).await?;
    }
    Ok(())
}

/// Made up, and used by nothing else.
const SECRET_KEY: &str = "9d2c5b7e1f4a60833ce8a1d47b06f5923ad1c4e87f0b6952d3e8a7c14b60f9d5";

/// The mark of a deleted comment thread that is still to be taken off a page which is not in the trash. The
/// server that starts looks for those, whatever stopped the one before it.
const MARKS_LEFT: &str = "SELECT l.thread_id::text FROM comment_marks_left l
    JOIN pages p ON p.id = l.page_id AND p.trashed_at IS NULL";

/// A public link whose address is not stored with it, on a server that keeps addresses.
const WITHOUT_ADDRESS: &str = "SELECT id::text FROM public_links WHERE address_sealed IS NULL";

async fn is_killed(rounds: Rounds) -> Result<()> {
    let db = TestDb::new().await?;
    // With a key, so that the address of every public link that the writers make is stored as well.
    let settings = Settings::new(&db.url())?.set("ZETTEL_SECRET_KEY", SECRET_KEY);
    let mut stage = Stage::with(db, &settings).await?;
    let mut writers = Writer::several(&stage).await?;
    let mut fates = Vec::new();
    for round in rounds {
        let killed = async {
            let server = &mut stage.server;
            let kill = async || server.kill().await;
            writers =
                everybody_writes(&stage.db, std::mem::take(&mut writers), round, kill).await?;
            stage.expect_sound_tree().await?;
            for writer in &mut writers {
                fates.extend(writer.compare(&stage.db).await?);
            }
            let bare = stage.db.texts(WITHOUT_ADDRESS, &[]).await?;
            ensure!(bare.is_empty(), "links without their address: {bare:?}");
            stage.server = stage.server.settings().clone().start().await?;
            for writer in &writers {
                writer.read().await?;
            }
            until(
                "no mark of a deleted thread is left in a text",
                async || Ok(stage.db.texts(MARKS_LEFT, &[]).await?.is_empty()),
            )
            .await?;
            anyhow::Ok(())
        };
        killed.await.with_context(|| format!("round {round}"))?;
    }
    // Otherwise it was never killed at a moment that matters.
    assert!(fates.contains(&Fate::Undone), "{fates:?}");
    stage.end().await
}
