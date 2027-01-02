//! A question that is stored as `running` and has nobody who answers it, as after a `COMMIT` whose answer was lost.

use anyhow::{Context as _, Result};
use zettel_api::{AiTurnId, AiTurnState, ApiErrorCode};
use zettel_db::assistant::{AskedTurn, Begins};

use super::asked::{Asking, question, talk};
use crate::support::refused_as;

#[tokio::test]
async fn a_question_that_nobody_answers_ends_when_its_person_asks_the_next() -> Result<()> {
    let t = Asking::begin().await?;
    let text = question("And the deposit?")?;
    let asked = AskedTurn {
        conversation: t.conversation,
        question: &text,
        instead_of: None,
    };
    let first = t.ask("When is the rent due?").await?.id();
    let begins = |is_answered| Begins {
        id: AiTurnId::generate(),
        is_answered,
    };

    // The server knows the one that runs, and not the one that is just asked: that one is not there yet.
    let here = |turn| turn == first;
    let busy = t.db.begin_ai_turn(&t.member, asked, begins(&here)).await;
    assert_eq!(refused_as(busy), Some(ApiErrorCode::Conflict));
    assert_eq!(t.turns().await?[0].state, AiTurnState::Running);

    // What another person asks has nothing to do with it, also at a server that answers nothing.
    let nobody = |_turn| false;
    let of_owner = AskedTurn {
        conversation: talk(&t.db, &t.owner, "Deposits").await?,
        ..asked
    };
    let theirs = t.db.begin_ai_turn(&t.owner, of_owner, begins(&nobody));
    assert!(theirs.await?.is_ok());
    assert_eq!(t.turns().await?[0].state, AiTurnState::Running);

    let next = begins(&nobody);
    let begun = t.db.begin_ai_turn(&t.member, asked, next).await?;
    assert_eq!(begun.ok().context("not begun")?.id(), next.id);
    let states: Vec<_> = t.turns().await?.iter().map(|it| it.state).collect();
    assert_eq!(states, [AiTurnState::Interrupted, AiTurnState::Running]);
    t.test_db.close().await
}
