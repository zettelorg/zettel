//! A server that is killed in the middle of its work, again and again.
//!
//! `ZETTEL_E2E_ROUNDS` says how many times, for a long run by hand. Each round writes something else.

use anyhow::{Context as _, Result};
use zettel_e2e::{Rounds, Stage, rounds};

use crate::writing::{Fate, Writer, everybody_writes};

#[tokio::test]
async fn nothing_that_was_answered_is_lost_and_nothing_is_half_done() -> Result<()> {
    for rounds in rounds(12)? {
        is_killed(rounds).await?;
    }
    Ok(())
}

async fn is_killed(rounds: Rounds) -> Result<()> {
    let mut stage = Stage::new().await?;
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
            stage.server = stage.server.settings().clone().start().await?;
            for writer in &writers {
                writer.read().await?;
            }
            anyhow::Ok(())
        };
        killed.await.with_context(|| format!("round {round}"))?;
    }
    // Otherwise it was never killed at a moment that matters.
    assert!(fates.contains(&Fate::Undone), "{fates:?}");
    stage.end().await
}
