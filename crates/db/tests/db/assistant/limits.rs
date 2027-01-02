//! How much of a connection a member and a workspace use in a day, and what ends when that is used up.

use anyhow::{Result, bail};
use futures_util::future::join_all;
use zettel_api::{AiTurnFailure, AiTurnState, Timestamp};
use zettel_db::assistant::{
    AskedTurn, Earlier, FOR_THE_ANSWER, GoOn, Limit, NotBegun, Tokens, TurnEnd,
};

use super::asked::{Asking, answered_here, question, talk};
use crate::support::{scope, world};

/// What a call that sends 1,000 tokens takes of the day beforehand.
const ONE_CALL: u64 = 5_000;

impl Asking {
    /// Sets what one member and what the whole workspace may use in a day.
    async fn limit(&self, person: u64, workspace: u64) -> Result<()> {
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

    /// Says that the owner has used so much of the connection today.
    async fn used_by_the_owner(&self, counted: u64) -> Result<()> {
        let sql = "INSERT INTO ai_usage (workspace_id, user_id, connection_id, day, counted)
                   VALUES ($1::uuid, $2::uuid, $3::uuid, (now() AT TIME ZONE 'UTC')::date, $4::bigint)";
        let a = &self.world.a;
        let ids = [a.id.0, a.owner.id.0, self.assistant.connection.0].map(|id| id.to_string());
        let values = [&ids[0], &ids[1], &ids[2], &counted.to_string()];
        self.test_db.run(sql, &values.map(String::as_str)).await?;
        Ok(())
    }

    /// The owner asks something in a conversation of their own, if they may.
    async fn owner_asks(&self) -> Result<Option<NotBegun>> {
        let text = question("And mine?")?;
        let asked = AskedTurn {
            conversation: talk(&self.db, &self.owner, "Mine").await?,
            question: &text,
            instead_of: None,
        };
        Ok(self
            .db
            .begin_ai_turn(&self.owner, asked, answered_here())
            .await?
            .err())
    }
}

/// How the turn ends by what it was told, if it ends.
fn end(asked: &GoOn) -> Option<TurnEnd> {
    match asked {
        GoOn::End(end) => Some(*end),
        GoOn::Send(_) | GoOn::NotThere => None,
    }
}

/// Which limit `end` says the day is over by, and at which moment it begins anew.
fn over(end: &GoOn) -> Result<(Limit, Timestamp)> {
    match end {
        GoOn::End(TurnEnd::OverLimit { resets_at, limit }) => Ok((*limit, *resets_at)),
        other @ (GoOn::Send(_) | GoOn::End(_) | GoOn::NotThere) => {
            bail!("not over the limit: {other:?}")
        }
    }
}

const TOO_SMALL: TurnEnd = TurnEnd::Failed {
    why: AiTurnFailure::LimitTooSmall,
};

#[tokio::test]
async fn a_call_takes_its_part_of_the_day_beforehand_and_what_it_used_afterwards() -> Result<()> {
    let t = Asking::begin().await?;
    let turn = t.ask("When is the rent due?").await?;
    let first = t.go_ahead(&turn, 1_000).await?;
    assert_eq!(ONE_CALL, 1_000 + u64::from(FOR_THE_ANSWER));
    assert_eq!(t.counted().await?, [Some(format!("{ONE_CALL} 0 0 0"))]);
    let second = t.go_ahead(&turn, 2_500).await?;
    assert_eq!(
        t.counted().await?,
        [Some(format!("{} 0 0 0", 2 * ONE_CALL + 1_500))]
    );

    // What it read from what the provider had kept does not count.
    let used = Tokens {
        input: 1_200,
        cached: 90_000,
        output: 300,
    };
    t.db.settle_ai_usage(first, used).await?;
    let left = ONE_CALL + 1_500 + used.counted();
    assert_eq!(t.counted().await?, [Some(format!("{left} 1200 90000 300"))]);
    // A call that never got an answer used nothing.
    t.db.settle_ai_usage(second, Tokens::default()).await?;
    let used = [Some("1500 1200 90000 300".to_owned())];
    assert_eq!(t.counted().await?, used);
    // What was used stays counted when its conversation is deleted.
    t.db.delete_ai_conversation(&t.member, t.conversation)
        .await?;
    assert_eq!(t.counted().await?, used);
    t.test_db.close().await
}

/// A call that took nothing leaves nothing behind, as if it had never been, and nothing of another one goes with it.
#[tokio::test]
async fn a_day_in_which_nothing_was_used_has_no_row() -> Result<()> {
    let t = Asking::begin().await?;
    let turn = t.ask("When is the rent due?").await?;
    let (first, second) = (
        t.go_ahead(&turn, 1_000).await?,
        t.go_ahead(&turn, 1_000).await?,
    );
    t.db.settle_ai_usage(first, Tokens::default()).await?;
    assert_eq!(t.counted().await?, [Some(format!("{ONE_CALL} 0 0 0"))]);
    t.db.settle_ai_usage(second, Tokens::default()).await?;
    assert!(t.counted().await?.is_empty());
    t.test_db.close().await
}

/// Nobody knows which earlier answers go along with a call before the database has been asked. So whoever
/// calls says how much the call takes once it is told, and that is taken of the day.
#[tokio::test]
async fn a_call_takes_its_part_of_the_day_with_the_earlier_answers_that_go_along() -> Result<()> {
    let t = Asking::begin().await?;
    let long = "The rent is due on the third [[s1]]. ".repeat(100);
    t.answered(&long, &[t.pages.root]).await?;
    // Nothing was used for it, so the day has no row.
    assert!(t.counted().await?.is_empty());
    let turn = t.ask("Say that again.").await?;
    let with_answers = |earlier: &[Earlier]| {
        let answers = earlier.iter().map(|it| it.answer.as_str().chars().count());
        100 + u32::try_from(answers.sum::<usize>()).unwrap_or(u32::MAX)
    };
    let length = u64::try_from(long.chars().count())?;
    let first = t.db.go_on_with_ai_turn(&turn, with_answers).await?;
    let GoOn::Send(first) = first else {
        bail!("it may not go on: {first:?}");
    };
    assert_eq!(first.earlier().len(), 1);
    let one = u64::from(FOR_THE_ANSWER) + 100;
    assert_eq!(
        t.counted().await?,
        [Some(format!("{} 0 0 0", one + length))]
    );
    t.db.settle_ai_usage(*first, Tokens::default()).await?;

    // An answer that does not go along takes nothing.
    t.db.trash_page(&t.owner, t.pages.root).await?;
    let second = t.db.go_on_with_ai_turn(&turn, with_answers).await?;
    let GoOn::Send(second) = second else {
        bail!("it may not go on: {second:?}");
    };
    assert_eq!((second.earlier().len(), second.left_out()), (0, 1));
    assert_eq!(t.counted().await?, [Some(format!("{one} 0 0 0"))]);
    t.test_db.close().await
}

#[tokio::test]
async fn a_member_who_has_used_up_the_day_ends_there_and_begins_nothing_until_tomorrow()
-> Result<()> {
    let t = Asking::begin().await?;
    t.limit(2 * ONE_CALL, 3_000_000).await?;
    let turn = t.ask("When is the rent due?").await?;
    // The second call takes the day to its last token, and may.
    let calls = [
        t.go_ahead(&turn, 1_000).await?,
        t.go_ahead(&turn, 1_000).await?,
    ];
    // Nothing is left, and the smallest call does not fit.
    let (limit, tomorrow) = over(&t.db.go_on_with_ai_turn(&turn, |_| 0).await?)?;
    assert_eq!(limit, Limit::Person);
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
        limit,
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
    let person = NotBegun::OverLimit {
        resets_at: tomorrow,
        limit: Limit::Person,
    };
    assert_eq!(not_begun.err(), Some(person));
    assert_eq!(t.kept().await?, before, "nothing is stored of it");
    // Somebody else has a day of their own.
    assert_eq!(t.owner_asks().await?, None);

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
    for (workspace, person, of, days_ago) in [
        (a.id, owner.as_str(), connection.as_str(), "1"),
        (a.id, owner.as_str(), elsewhere.as_str(), "0"),
        (b.id, of_b.as_str(), connection.as_str(), "0"),
    ] {
        let workspace = workspace.0.to_string();
        let values = [workspace.as_str(), person, of, days_ago, "900000"];
        t.test_db.run(usage, &values).await?;
    }
    // The owner has used all but one call and one token of what the workspace may.
    t.used_by_the_owner(20_000 - ONE_CALL - 1).await?;
    let turn = t.ask("When is the rent due?").await?;
    let call = t.go_ahead(&turn, 1_000).await?;
    // One token is left, so somebody may begin, and no call fits. It takes nothing.
    assert_eq!(t.owner_asks().await?, None);
    let counted = t.counted().await?;
    let (limit, tomorrow) = over(&t.db.go_on_with_ai_turn(&turn, |_| 1_000).await?)?;
    assert_eq!(limit, Limit::Workspace);
    assert_eq!(t.counted().await?, counted);
    // A call that the provider never answered gives back what it took.
    t.db.settle_ai_usage(call, Tokens::default()).await?;
    let last = t.go_ahead(&turn, 1_001).await?;
    // With the last token gone nobody in the workspace begins anything.
    let workspace = NotBegun::OverLimit {
        resets_at: tomorrow,
        limit: Limit::Workspace,
    };
    let text = question("And now?")?;
    let admin = scope(&t.db, &a.admin, a.id).await?;
    t.assistant.agree(&t.test_db, a, &a.admin).await?;
    let asked = AskedTurn {
        conversation: talk(&t.db, &admin, "Mine").await?,
        question: &text,
        instead_of: None,
    };
    let not_begun = t.db.begin_ai_turn(&admin, asked, answered_here()).await?;
    assert_eq!(not_begun.err(), Some(workspace));
    t.db.settle_ai_usage(last, Tokens::default()).await?;
    t.test_db.close().await
}

/// With one token left of the day no call is made, however small it is, and one that is larger than a whole
/// day never.
#[tokio::test]
async fn a_call_that_does_not_fit_into_what_is_left_of_the_day_is_not_made() -> Result<()> {
    let t = Asking::begin().await?;
    t.limit(10_000, 3_000_000).await?;
    let turn = t.ask("When is the rent due?").await?;
    let used = Tokens {
        input: 9_000,
        cached: 0,
        output: 999,
    };
    let call = t.go_ahead(&turn, 1_000).await?;
    t.db.settle_ai_usage(call, used).await?;
    let counted = [Some("9999 9000 0 999".to_owned())];
    assert_eq!(t.counted().await?, counted);

    for about_to_send in [0, 1_000, 5_999] {
        let asked = t.db.go_on_with_ai_turn(&turn, |_| about_to_send).await?;
        assert_eq!(over(&asked)?.0, Limit::Person, "{about_to_send}");
    }
    // More than a whole day has: that fits tomorrow as little as today.
    for about_to_send in [6_001, 2_000_000, u32::MAX] {
        let asked = t.db.go_on_with_ai_turn(&turn, |_| about_to_send).await?;
        assert_eq!(end(&asked), Some(TOO_SMALL), "{about_to_send}");
    }
    assert_eq!(t.counted().await?, counted, "none of them took anything");
    // The day itself, to the token, is no more than it has.
    t.limit(9_999 + ONE_CALL, 3_000_000).await?;
    t.go_ahead(&turn, 1_000).await?;
    let full = t.db.go_on_with_ai_turn(&turn, |_| 0).await?;
    assert_eq!(over(&full)?.0, Limit::Person);
    t.test_db.close().await
}

/// The limits are read each time, so a change counts from the next call on.
#[tokio::test]
async fn a_limit_that_changes_while_a_question_is_answered_counts_from_the_next_call_on()
-> Result<()> {
    let t = Asking::begin().await?;
    t.limit(2 * ONE_CALL, 3_000_000).await?;
    let turn = t.ask("When is the rent due?").await?;
    t.go_ahead(&turn, 1_000).await?;
    // Lowered by one token: the second call does not fit any more.
    t.limit(2 * ONE_CALL - 1, 3_000_000).await?;
    let lowered = t.db.go_on_with_ai_turn(&turn, |_| 1_000).await?;
    assert_eq!(over(&lowered)?.0, Limit::Person);
    // Raised again, and it does.
    t.limit(2 * ONE_CALL, 3_000_000).await?;
    t.go_ahead(&turn, 1_000).await?;
    // The same for the workspace, which has used as much.
    t.limit(300_000, 2 * ONE_CALL).await?;
    let full = t.db.go_on_with_ai_turn(&turn, |_| 1_000).await?;
    assert_eq!(over(&full)?.0, Limit::Workspace);
    t.limit(300_000, 3 * ONE_CALL).await?;
    t.go_ahead(&turn, 1_000).await?;

    // Below what is used already: nothing begins, and what is running ends at its next call.
    t.limit(300_000, ONE_CALL).await?;
    let below = t.db.go_on_with_ai_turn(&turn, |_| 1_000).await?;
    assert_eq!(over(&below)?.0, Limit::Workspace);
    let not_begun = t.owner_asks().await?;
    assert!(
        matches!(
            not_begun,
            Some(NotBegun::OverLimit {
                limit: Limit::Workspace,
                ..
            })
        ),
        "{not_begun:?}"
    );
    t.test_db.close().await
}

/// A day of one token is the least that a connection can have. A question begins, and its first call is more
/// than the day.
#[tokio::test]
async fn the_least_limit_lets_a_question_begin_and_no_call_be_made() -> Result<()> {
    let t = Asking::begin().await?;
    let none = t.limit(0, 3_000_000).await;
    assert!(
        none.is_err(),
        "a day of nothing is switched off, not stored"
    );
    t.limit(1, 3_000_000).await?;
    let turn = t.ask("When is the rent due?").await?;
    let asked = t.db.go_on_with_ai_turn(&turn, |_| 0).await?;
    assert_eq!(end(&asked), Some(TOO_SMALL));
    assert_eq!(t.counted().await?, []);
    t.end(turn, TOO_SMALL, "").await?;
    // Exactly what one call takes is a day of one call.
    t.limit(ONE_CALL, ONE_CALL).await?;
    let turn = t.ask("When is the rent due?").await?;
    t.go_ahead(&turn, 1_000).await?;
    let asked = t.db.go_on_with_ai_turn(&turn, |_| 1_000).await?;
    assert_eq!(over(&asked)?.0, Limit::Person);
    t.test_db.close().await
}

/// Everybody waits at the lock of the workspace, so calls at the same moment take no more than the day has.
#[tokio::test]
async fn calls_at_the_same_moment_take_no_more_than_the_day_has() -> Result<()> {
    let t = Asking::begin().await?;
    t.limit(2 * ONE_CALL + 2_000, 3_000_000).await?;
    let turn = t.ask("When is the rent due?").await?;
    let asked = (0..20).map(|_| t.db.go_on_with_ai_turn(&turn, |_| 1_000));
    let answers = join_all(asked).await;
    let mut may_go = 0;
    for answer in answers {
        let answer = answer?;
        if matches!(answer, GoOn::Send(_)) {
            may_go += 1;
        } else {
            assert_eq!(over(&answer)?.0, Limit::Person);
        }
    }
    assert_eq!(may_go, 2);
    assert_eq!(
        t.counted().await?,
        [Some(format!("{} 0 0 0", 2 * ONE_CALL))]
    );
    t.test_db.close().await
}

/// What somebody used of a day is their account's and the workspace's, and not their membership's.
#[tokio::test]
async fn whoever_leaves_a_workspace_and_comes_back_has_the_day_that_they_had() -> Result<()> {
    let t = Asking::begin().await?;
    let a = &t.world.a;
    t.limit(2 * ONE_CALL, 3_000_000).await?;
    let turn = t.ask("When is the rent due?").await?;
    for _ in 0..2 {
        t.go_ahead(&turn, 1_000).await?;
    }
    let (_, tomorrow) = over(&t.db.go_on_with_ai_turn(&turn, |_| 1_000).await?)?;
    let used = t.counted().await?;
    assert_eq!(used, [Some(format!("{} 0 0 0", 2 * ONE_CALL))]);

    t.db.remove_member(&t.owner, a.member.id).await?;
    assert_eq!(t.counted().await?, used);
    let ids = [a.id.0, a.member.id.0].map(|id| id.to_string());
    let join = "INSERT INTO memberships (workspace_id, user_id, role) VALUES ($1::uuid, $2::uuid, 'member')";
    t.test_db.run(join, &[&ids[0], &ids[1]]).await?;
    // Their conversations and what they had agreed to went with them. The day did not.
    t.assistant.agree(&t.test_db, a, &a.member).await?;
    let back = scope(&t.db, &a.member, a.id).await?;
    let text = question("When is the rent due?")?;
    let asked = AskedTurn {
        conversation: talk(&t.db, &back, "Rent").await?,
        question: &text,
        instead_of: None,
    };
    let not_begun = t.db.begin_ai_turn(&back, asked, answered_here()).await?;
    let person = NotBegun::OverLimit {
        resets_at: tomorrow,
        limit: Limit::Person,
    };
    assert_eq!(not_begun.err(), Some(person));
    assert_eq!(t.counted().await?, used);

    // Nor has the workspace a new day because somebody left it.
    t.db.remove_member(&t.owner, a.member.id).await?;
    t.limit(300_000, 2 * ONE_CALL).await?;
    let workspace = NotBegun::OverLimit {
        resets_at: tomorrow,
        limit: Limit::Workspace,
    };
    assert_eq!(t.owner_asks().await?, Some(workspace));
    // The numbers go with the account.
    let gone = "DELETE FROM users WHERE id = $1::uuid";
    assert_eq!(t.test_db.run(gone, &[&ids[1]]).await?, 1);
    assert_eq!(t.counted().await?, []);
    t.test_db.close().await
}

/// The rows of an account go with it. They are found by the account then: the key of the table begins with the
/// workspace, and the table has every day of 400 for everybody.
#[tokio::test]
async fn what_an_account_used_is_found_by_the_account() -> Result<()> {
    let (test_db, ..) = world().await?;
    let sql = "SELECT count(*)::text FROM pg_index i
                 JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = i.indkey[0]
                WHERE i.indrelid = 'ai_usage'::regclass AND a.attname = 'user_id'";
    assert_eq!(test_db.texts(sql, &[]).await?, [Some("1".to_owned())]);
    test_db.close().await
}
