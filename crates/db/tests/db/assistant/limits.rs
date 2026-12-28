//! How much of a connection a member and a workspace use in a day, and what ends when that is used up.

use anyhow::{Result, bail};
use futures_util::future::join_all;
use zettel_api::{AiTurnState, Timestamp};
use zettel_db::assistant::{
    AskedTurn, FOR_THE_ANSWER, GoOn, NotBegun, Reservation, Tokens, TurnEnd,
};

use super::asked::{Asking, question, talk};

impl Asking {
    /// Sets what one member and what the whole workspace may use in a day.
    async fn limit(&self, person: u32, workspace: u32) -> Result<()> {
        let sql = "UPDATE ai_connections
                      SET person_daily_tokens = $2::bigint, workspace_daily_tokens = $3::bigint
                    WHERE id = $1::uuid";
        let connection = self.assistant.connection.0.to_string();
        let limits = [connection, person.to_string(), workspace.to_string()];
        let limits = [limits[0].as_str(), limits[1].as_str(), limits[2].as_str()];
        anyhow::ensure!(self.test_db.run(sql, &limits).await? == 1, "no connection");
        Ok(())
    }

    /// What is counted for each person today, the most first.
    async fn counted(&self) -> Result<Vec<Option<String>>> {
        let sql = "SELECT concat_ws(' ', counted, input_tokens, cached_tokens, output_tokens)
                     FROM ai_usage WHERE day = (now() AT TIME ZONE 'UTC')::date
                    ORDER BY counted DESC";
        self.test_db.texts(sql, &[]).await
    }
}

fn reserved(asked: GoOn) -> Result<Reservation> {
    match asked {
        GoOn::Send(may) => Ok(may.reserved),
        other @ (GoOn::End(_) | GoOn::NotThere) => bail!("it may not go on: {other:?}"),
    }
}

/// The moment that `end` says the day is over at.
fn resets_at(end: &GoOn) -> Result<Timestamp> {
    match end {
        GoOn::End(TurnEnd::OverLimit { resets_at }) => Ok(*resets_at),
        other @ (GoOn::Send(_) | GoOn::End(_) | GoOn::NotThere) => {
            bail!("not over the limit: {other:?}")
        }
    }
}

#[tokio::test]
async fn a_call_takes_its_part_of_the_day_beforehand_and_what_it_used_afterwards() -> Result<()> {
    let t = Asking::begin().await?;
    let turn = t.ask("When is the rent due?").await?;
    let first = reserved(t.db.go_on_with_ai_turn(&turn, 1_000).await?)?;
    let taken = u64::from(FOR_THE_ANSWER) + 1_000;
    assert_eq!(t.counted().await?, [Some(format!("{taken} 0 0 0"))]);
    let second = reserved(t.db.go_on_with_ai_turn(&turn, 2_500).await?)?;
    assert_eq!(
        t.counted().await?,
        [Some(format!("{} 0 0 0", 2 * taken + 1_500))]
    );

    // What it read from what the provider had kept does not count.
    let used = Tokens {
        input: 1_200,
        cached: 90_000,
        output: 300,
    };
    t.db.settle_ai_usage(first, used).await?;
    let left = taken + 1_500 + used.counted();
    assert_eq!(t.counted().await?, [Some(format!("{left} 1200 90000 300"))]);
    // A call that never got an answer used nothing.
    t.db.settle_ai_usage(second, Tokens::default()).await?;
    assert_eq!(t.counted().await?, [Some("1500 1200 90000 300".to_owned())]);
    t.test_db.close().await
}

#[tokio::test]
async fn a_member_who_has_used_up_the_day_ends_there_and_begins_nothing_until_tomorrow()
-> Result<()> {
    let t = Asking::begin().await?;
    t.limit(10_000, 3_000_000).await?;
    let turn = t.ask("When is the rent due?").await?;
    // Twice 5,000 is all of the day.
    let calls = [
        reserved(t.db.go_on_with_ai_turn(&turn, 1_000).await?)?,
        reserved(t.db.go_on_with_ai_turn(&turn, 1_000).await?)?,
    ];
    let over = t.db.go_on_with_ai_turn(&turn, 1_000).await?;
    let tomorrow = resets_at(&over)?;
    // The first moment of the next day in UTC, which is less than a day away.
    let said = serde_json::to_string(&tomorrow)?;
    assert!(said.ends_with("T00:00:00.000000Z\""), "{said}");
    let is_soon =
        "SELECT CASE WHEN $1::timestamptz > now() AND $1::timestamptz <= now() + interval '1 day'
                               THEN 'soon' END";
    let said = said.trim_matches('"');
    assert_eq!(
        t.test_db.texts(is_soon, &[said]).await?,
        [Some("soon".to_owned())]
    );
    let end = TurnEnd::OverLimit {
        resets_at: tomorrow,
    };
    t.end(turn, end, "It is").await?;
    let stored = t.turns().await?;
    assert_eq!(
        stored[0].state,
        AiTurnState::OverLimit {
            resets_at: tomorrow
        }
    );

    let before = t.kept().await?;
    let not_begun = t.try_ask("And the deposit?").await?;
    assert_eq!(
        not_begun.err(),
        Some(NotBegun::OverLimit {
            resets_at: tomorrow
        })
    );
    assert_eq!(t.kept().await?, before, "nothing is stored of it");
    // Somebody else has a day of their own.
    let text = question("And mine?")?;
    let asked = AskedTurn {
        conversation: talk(&t.db, &t.owner, "Mine").await?,
        question: &text,
        instead_of: None,
    };
    let theirs = t.db.begin_ai_turn(&t.owner, asked).await?;
    assert!(theirs.is_ok(), "{theirs:?}");

    // Once the provider has said how little it was, there is room again.
    let used = Tokens {
        input: 700,
        cached: 0,
        output: 200,
    };
    for call in calls {
        t.db.settle_ai_usage(call, used).await?;
    }
    assert_eq!(t.counted().await?, [Some("1800 1400 0 400".to_owned())]);
    t.ask("And the deposit?").await?;
    t.test_db.close().await
}

/// What was used yesterday, by another workspace or of another connection is not looked at.
#[tokio::test]
async fn the_workspace_has_a_day_of_its_own_and_everybody_in_it_ends_with_it() -> Result<()> {
    let t = Asking::begin().await?;
    t.limit(300_000, 20_000).await?;
    let usage = "INSERT INTO ai_usage (workspace_id, user_id, connection_id, day, counted)
                 VALUES ($1::uuid, $2::uuid, $3::uuid, (now() AT TIME ZONE 'UTC')::date - $4::int, $5::bigint)";
    let (a, b) = (&t.world.a, &t.world.b);
    let connection = t.assistant.connection.0.to_string();
    let elsewhere = uuid::Uuid::now_v7().to_string();
    let owner = a.owner.id.0.to_string();
    let of_b = b.owner.id.0.to_string();
    for (workspace, person, of, days_ago, counted) in [
        (a.id, owner.as_str(), connection.as_str(), "1", "900000"),
        (a.id, owner.as_str(), elsewhere.as_str(), "0", "900000"),
        (b.id, of_b.as_str(), connection.as_str(), "0", "900000"),
        (a.id, owner.as_str(), connection.as_str(), "0", "19999"),
    ] {
        let workspace = workspace.0.to_string();
        let values = [workspace.as_str(), person, of, days_ago, counted];
        t.test_db.run(usage, &values).await?;
    }
    // One below what the workspace may: the member, who has used nothing, has one call.
    let turn = t.ask("When is the rent due?").await?;
    let call = reserved(t.db.go_on_with_ai_turn(&turn, 1_000).await?)?;
    let over = t.db.go_on_with_ai_turn(&turn, 1_000).await?;
    resets_at(&over)?;
    t.db.settle_ai_usage(call, Tokens::default()).await?;
    assert!(matches!(
        t.db.go_on_with_ai_turn(&turn, 1).await?,
        GoOn::Send(_)
    ));
    t.test_db.close().await
}

/// Everybody waits at the lock of the workspace, so a limit is passed by what one call takes and no more.
#[tokio::test]
async fn calls_at_the_same_moment_pass_a_limit_by_one_of_them_at_most() -> Result<()> {
    let t = Asking::begin().await?;
    t.limit(12_000, 3_000_000).await?;
    let turn = t.ask("When is the rent due?").await?;
    let asked = (0..20).map(|_| t.db.go_on_with_ai_turn(&turn, 1_000));
    let answers = join_all(asked).await;
    let mut may_go = 0;
    for answer in answers {
        match answer? {
            GoOn::Send(_) => may_go += 1,
            over @ (GoOn::End(_) | GoOn::NotThere) => {
                resets_at(&over)?;
            }
        }
    }
    // 5,000 each: the third one found 10,000 taken, which is below the limit, and the fourth 15,000.
    assert_eq!(may_go, 3);
    assert_eq!(t.counted().await?, [Some("15000 0 0 0".to_owned())]);
    t.test_db.close().await
}
