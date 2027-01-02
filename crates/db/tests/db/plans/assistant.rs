//! What is asked before a call to the provider of the assistant.

use anyhow::{Context as _, Result, bail, ensure};
use zettel_api::{AiQuestion, NewAiConversation};
use zettel_db::Scope;
use zettel_db::assistant::{AskedTurn, GoOn};

use super::Round;
use super::filled::Filled;

/// What the assistant is asked, before each call to its provider.
pub(super) async fn asks(round: &mut Round, filled: &Filled, member: &Scope) -> Result<()> {
    let db = round.db().clone();
    let new = NewAiConversation {
        title: "Rent".to_owned().try_into()?,
    };
    let conversation = db.create_ai_conversation(member, &new).await?.id;
    let question = AiQuestion::try_from("When is the rent due?".to_owned())?;
    let asked = AskedTurn {
        conversation,
        question: &question,
        instead_of: None,
    };
    let mut turn = match db
        .begin_ai_turn(member, asked, crate::assistant::asked::answered_here())
        .await?
    {
        Ok(turn) => turn,
        Err(why) => bail!("not begun: {why:?}"),
    };
    turn.give(filled.sheet(7)?).context("too many pages")?;
    let next = round
        .ask(
            ("the assistant", "a call"),
            db.go_on_with_ai_turn(&turn, |_| 100),
        )
        .await?;
    ensure!(matches!(next, Some(GoOn::Send(_))), "{next:?}");
    let page = db.text_to_change(member, filled.sheet(7)?).await?;
    let help = round.ask(
        ("the assistant", "help with a text"),
        db.begin_text_help(&page, |_| 100),
    );
    let helping = match help.await? {
        Some(Ok(begun)) => begun,
        other => bail!("no help: {other:?}"),
    };
    let may = round.ask(
        ("the assistant", "the go-ahead for help"),
        db.go_on_with_text_help(&helping, 100),
    );
    ensure!(may.await?.is_some_and(|may| may.is_ok()));
    round
        .ask(
            ("the assistant", "whether help goes on"),
            db.is_text_help_over(&helping),
        )
        .await?;
    let named = (1..=10).map(|n| filled.sheet(n));
    let named = named.collect::<Result<_>>()?;
    let there = round.ask(
        ("the assistant", "the pages that one names"),
        db.pages_for_ai_turn(&turn, &named),
    );
    ensure!(there.await?.is_some_and(|there| !there.is_empty()));
    Ok(())
}
