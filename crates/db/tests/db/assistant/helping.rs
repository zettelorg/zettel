//! Help with the text of a page: who gets a go-ahead, for which page, and when it does not hold any more.

use anyhow::{Result, anyhow, bail, ensure};
use zettel_api::{AiTurnFailure, ApiErrorCode, Offered, PageId, WorkspaceRole};
use zettel_db::assistant::{Helping, MaySend, NotBegun, Tokens, TurnEnd};
use zettel_db::{Db, DbError, Refusal, Scope};

use super::asked::Asking;
use crate::support::{refusal, refused_as, scope};

/// The member asks for help with a page, which sends about so many tokens.
async fn begin(
    db: &Db,
    scope: &Scope,
    page: PageId,
    tokens: u32,
) -> Result<Result<Helping, NotBegun>, DbError> {
    let page = db.text_to_change(scope, page).await?;
    db.begin_text_help(&page, |_| tokens).await
}

async fn begun(t: &Asking, page: PageId) -> Result<(Helping, Box<MaySend>)> {
    let helping = match begin(&t.db, &t.member, page, 1_000).await? {
        Ok(begun) => begun,
        Err(why) => bail!("not begun: {why:?}"),
    };
    // To ask for it takes nothing: that is for the call.
    assert!(counted(t).await?.is_empty());
    let may = t.db.go_on_with_text_help(&helping, 1_000).await?;
    let may = may.map_err(|end| anyhow!("no go-ahead: {end:?}"))?;
    Ok((helping, may))
}

const fn failed(why: AiTurnFailure) -> TurnEnd {
    TurnEnd::Failed { why }
}

async fn counted(t: &Asking) -> Result<Vec<Option<String>>> {
    t.test_db
        .texts("SELECT counted::text FROM ai_usage", &[])
        .await
}

#[tokio::test]
async fn help_goes_by_the_rules_of_a_question_and_leaves_nothing_but_what_it_took() -> Result<()> {
    let t = Asking::begin().await?;
    let (_helping, may) = begun(&t, t.pages.root).await?;
    assert_eq!(counted(&t).await?, [Some("5000".to_owned())]);
    assert!(may.earlier().is_empty() && may.from_before().is_empty());
    let used = Tokens {
        input: 900,
        cached: 0,
        output: 100,
    };
    t.db.settle_ai_usage(*may, used).await?;
    assert_eq!(counted(&t).await?, [Some("1000".to_owned())]);
    // One conversation, which the test has begun, and nothing in it: help with a text is stored nowhere.
    assert_eq!(t.kept().await?, [Some("1 0 0 0 1".to_owned())]);

    // Whoever has not agreed, and a guest, send nothing.
    let admin = scope(&t.db, &t.world.a.admin, t.world.a.id).await?;
    let refused = begin(&t.db, &admin, t.pages.root, 1_000).await?;
    assert_eq!(refused.err(), Some(NotBegun::NotAgreed));
    t.db.change_role(&t.owner, t.world.a.member.id, WorkspaceRole::Guest)
        .await?;
    let guest = begin(&t.db, &t.member, t.pages.root, 1_000).await;
    assert!(guest.is_err(), "{guest:?}");
    assert_eq!(counted(&t).await?, [Some("1000".to_owned())]);
    t.test_db.close().await
}

#[tokio::test]
async fn a_page_that_nobody_may_change_or_that_is_closed_gives_no_go_ahead() -> Result<()> {
    let t = Asking::begin().await?;
    // Their own diary, in a space that they have not opened to the assistant.
    let closed = begin(&t.db, &t.member, t.pages.diary, 1_000).await;
    assert_eq!(refusal(closed)?, Refusal::SPACE_CLOSED_TO_ASSISTANT);
    // One that somebody else has for themselves is not there at all.
    let gone = begin(&t.db, &t.member, PageId::generate(), 1_000).await;
    assert_eq!(refused_as(gone), Some(ApiErrorCode::NotFound));
    let level = "UPDATE access_grants SET level = 10";
    t.test_db.run(level, &[]).await?;
    let read_only = begin(&t.db, &t.member, t.pages.root, 1_000).await;
    assert_eq!(refused_as(read_only), Some(ApiErrorCode::Forbidden));
    assert!(counted(&t).await?.is_empty());
    t.test_db.close().await
}

#[tokio::test]
async fn help_ends_with_whatever_it_rests_on() -> Result<()> {
    let t = Asking::begin().await?;
    let (helping, _may) = begun(&t, t.pages.root).await?;
    assert_eq!(t.db.is_text_help_over(&helping).await?, None);
    let space = t.pages.team.id.0.to_string();
    let root = t.pages.root.0.to_string();
    for (take, back, value) in [
        (
            "UPDATE spaces SET assistant = 'closed' WHERE id = $1::uuid",
            "UPDATE spaces SET assistant = 'open' WHERE id = $1::uuid",
            space.as_str(),
        ),
        (
            "UPDATE pages SET trashed_at = now(), trash_root_id = id WHERE id = $1::uuid",
            "UPDATE pages SET trashed_at = NULL, trash_root_id = NULL WHERE id = $1::uuid",
            root.as_str(),
        ),
        // They may only read it from now on.
        (
            "UPDATE access_grants SET level = 10 WHERE access_list_id = (SELECT access_list_id FROM pages WHERE id = $1::uuid)",
            "UPDATE access_grants SET level = 30 WHERE access_list_id = (SELECT access_list_id FROM pages WHERE id = $1::uuid)",
            root.as_str(),
        ),
    ] {
        ensure!(t.test_db.run(take, &[value]).await? > 0, "{take}");
        let over = t.db.is_text_help_over(&helping).await?;
        assert_eq!(over, Some(failed(AiTurnFailure::SwitchedOff)), "{take}");
        // Whoever has waited for a place meanwhile gets no go-ahead, and nothing of the day is taken.
        let before = counted(&t).await?;
        let may = t.db.go_on_with_text_help(&helping, 1_000).await?;
        assert_eq!(may.err(), over, "{take}");
        assert_eq!(counted(&t).await?, before);
        t.test_db.run(back, &[value]).await?;
        assert_eq!(t.db.is_text_help_over(&helping).await?, None, "{back}");
    }
    let off = t.db.clone().with_ai(Offered::Off);
    assert_eq!(
        off.is_text_help_over(&helping).await?,
        Some(failed(AiTurnFailure::SwitchedOff))
    );
    let refused = begin(&off, &t.member, t.pages.root, 1_000).await?;
    assert_eq!(refused.err(), Some(NotBegun::Off));
    // An agreement that is given again is another one.
    t.db.withdraw_from_ai(&t.member).await?;
    t.assistant
        .agree(&t.test_db, &t.world.a, &t.world.a.member)
        .await?;
    assert_eq!(
        t.db.is_text_help_over(&helping).await?,
        Some(failed(AiTurnFailure::NotAgreed))
    );
    t.test_db.close().await
}

/// Several at the same moment take their part of the day one after the other, and what does not fit is told apart from what
/// never does.
#[tokio::test]
async fn several_at_once_do_not_pass_the_limit_of_a_day_together() -> Result<()> {
    let t = Asking::begin().await?;
    let limit = "UPDATE ai_connections SET person_daily_tokens = 12000";
    t.test_db.run(limit, &[]).await?;
    let ask = async || {
        let helping = begin(&t.db, &t.member, t.pages.root, 1_000).await?;
        let helping = helping.map_err(|why| anyhow!("not begun: {why:?}"))?;
        Ok::<_, anyhow::Error>(helping)
    };
    // All of them fit into the day when they are asked for. When their turn comes two do.
    let helping = [ask().await?, ask().await?, ask().await?, ask().await?];
    let go = |n: usize| t.db.go_on_with_text_help(&helping[n], 1_000);
    let asked = tokio::join!(go(0), go(1), go(2), go(3));
    let asked = [asked.0?, asked.1?, asked.2?, asked.3?];
    let through = asked.iter().filter(|it| it.is_ok()).count();
    assert_eq!(through, 2, "{asked:?}");
    let is_over = |it: &std::result::Result<Box<MaySend>, TurnEnd>| {
        matches!(it, Err(TurnEnd::OverLimit { .. }))
    };
    assert_eq!(asked.iter().filter(|it| is_over(it)).count(), 2);
    // Whoever asks now does not have to wait to be told.
    let late = begin(&t.db, &t.member, t.pages.root, 1_000).await?;
    let late = late.err();
    assert!(matches!(late, Some(NotBegun::OverLimit { .. })), "{late:?}");
    let never = begin(&t.db, &t.member, t.pages.root, 9_000).await?;
    assert_eq!(never.err(), Some(NotBegun::LimitTooSmall));
    t.test_db.close().await
}
