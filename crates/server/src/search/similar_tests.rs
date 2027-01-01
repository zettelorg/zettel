//! How long somebody waits for what is similar, and who waits with them.

use anyhow::Result;
use zettel_embed_mock::MockModel;
use zettel_test_support::{passes, until};

use super::super::testing::{Stage, query};
use super::*;
use crate::Cpu;

#[tokio::test(start_paused = true)]
async fn only_the_waiting_for_this_alone_is_counted() {
    let after = |ms| passes(Duration::from_millis(ms));
    let mut left = Patience(PATIENCE);
    // It takes long, and the words take longer.
    let (_, second) = left.beside(after(10_000), after(9_000)).await;
    assert_eq!((second.is_some(), left.0), (true, PATIENCE));
    let (_, second) = left.beside(after(100), after(400)).await;
    assert!(second.is_some());
    assert_eq!(left.0, Duration::from_millis(200));
    let began = Instant::now();
    let (_, second) = left.beside(after(100), after(400)).await;
    assert!(second.is_none());
    assert_eq!(began.elapsed(), Duration::from_millis(300));
    let (_, second) = left.beside(after(100), after(400)).await;
    assert!(second.is_none());
    assert_eq!(began.elapsed(), Duration::from_millis(400));
}

/// A model that is slow takes no place in the line of all searches.
#[tokio::test]
async fn nobody_waits_in_the_line_for_the_model_of_another() -> Result<()> {
    let stage = Stage::new().await?;
    let model = Arc::new(MockModel::new());
    let meaning = Meaning::for_tests(stage.db().clone(), Cpu::default(), Arc::clone(&model) as _);
    let state = stage.state.clone().with_meaning(meaning.clone());
    until("every page was read", async || Ok(meaning.is_settled())).await?;
    let member = stage.scope(&stage.world.a.member).await?;
    model.shut();
    let mut search = query("garden");
    search["typing"] = "complete".into();
    let request = serde_json::from_value(search)?;
    let own = super::super::own::wait(stage.search(), &member).await;
    let own = own.map_err(|error| anyhow::anyhow!("{error:?}"))?;
    let line = &state.search().shared.line;
    let (answer, ()) = tokio::join!(
        super::super::flow::search(&state, &member, request, own),
        async {
            until("the model is asked", async || Ok(model.queries() == 1))
                .await
                .unwrap();
            assert_eq!(line.running(), 0);
        }
    );
    let answer = answer.map_err(|error| anyhow::anyhow!("{error:?}"))?;
    assert_eq!(answer.meaning, MeaningState::Busy);
    model.open();
    meaning.stop().await;
    stage.close().await
}
