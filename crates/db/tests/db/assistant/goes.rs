//! Where a call to a provider goes: to the connection as it was when the call was decided about.

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{AiConnectionId, AiProvider, AiTurnFailure};
use zettel_db::assistant::{GoOn, MaySend, TurnEnd};
use zettel_test_support::fixtures::AssistantWorld;

use super::asked::Asking;
use crate::support::eventually;

/// The connection, how it is spoken to, its address, the model, and the key as it is sealed.
type Place = (AiConnectionId, AiProvider, String, String, Option<Vec<u8>>);

fn place(may: &MaySend) -> Place {
    let to = may.to();
    (
        to.connection(),
        to.provider(),
        to.address().as_str().to_owned(),
        to.model().as_str().to_owned(),
        to.key().map(|key| key.as_bytes().to_vec()),
    )
}

/// Another path and a key at the origin that everybody has agreed to.
const ANOTHER_PATH: &str = "UPDATE ai_connections
                               SET address = origin || '/v2', key_sealed = decode(repeat('07', 60), 'hex')
                             WHERE id = $1::uuid";

const WAITING: &str = "SELECT pid::text FROM pg_stat_activity
                        WHERE datname = current_database() AND wait_event_type = 'Lock'";

#[tokio::test]
async fn a_call_goes_where_it_was_decided_about_and_the_next_one_is_decided_about_anew()
-> Result<()> {
    let t = Asking::begin().await?;
    let connection = t.assistant.connection;
    let turn = t.ask("When is the rent due?").await?;
    let first = t.go_ahead(&turn, 100).await?;
    let model = AssistantWorld::MODEL.to_owned();
    let at = |path: &str, key| {
        let address = format!("{}{path}", AssistantWorld::ORIGIN);
        (
            connection,
            AiProvider::Compatible,
            address,
            model.clone(),
            key,
        )
    };
    assert_eq!(place(&first), at("/v1", None));
    assert_eq!(first.to().origin().as_str(), AssistantWorld::ORIGIN);

    // An admin of the server changes the connection while the call is under way.
    let id = connection.0.to_string();
    assert_eq!(t.test_db.run(ANOTHER_PATH, &[&id]).await?, 1);
    assert_eq!(place(&first), at("/v1", None), "it was decided about that");
    let second = t.go_ahead(&turn, 100).await?;
    assert_eq!(place(&second), at("/v2", Some(vec![7; 60])));
    t.test_db.close().await
}

/// A change of a connection and a decision about a call do not overlap. So the address, the key and what
/// the person has agreed to are of one moment in what a call is given.
#[tokio::test]
async fn a_call_is_decided_about_after_a_change_of_its_connection_that_is_under_way() -> Result<()>
{
    let t = Asking::begin().await?;
    let connection = t.assistant.connection;
    let turn = t.ask("When is the rent due?").await?;

    // Somebody is about to move the connection, and gives it up.
    let moved = "UPDATE ai_connections SET origin = $2, address = $2 || '/v1' WHERE id = $1";
    let elsewhere = "http://127.0.0.1:10";
    let mut change = t.test_db.pool().begin().await?;
    let there = sqlx::query(moved).bind(connection.0).bind(elsewhere);
    there.execute(&mut *change).await?;
    let mut asking = JoinSet::new();
    let db = t.db.clone();
    asking.spawn(async move {
        let asked = db.go_on_with_ai_turn(&turn, |_| 100).await;
        (turn, asked)
    });
    eventually(async || Ok(!t.test_db.texts(WAITING, &[]).await?.is_empty())).await?;
    change.rollback().await?;
    let (turn, asked) = asking.join_next().await.context("nobody asked")??;
    let GoOn::Send(may) = asked? else {
        anyhow::bail!("it may not go on");
    };
    let stayed = format!("{}/v1", AssistantWorld::ORIGIN);
    assert_eq!(may.to().address().as_str(), stayed);

    // Somebody moves it. The call that would have gone to the old address is not made.
    let mut change = t.test_db.pool().begin().await?;
    let there = sqlx::query(moved).bind(connection.0).bind(elsewhere);
    there.execute(&mut *change).await?;
    let db = t.db.clone();
    asking.spawn(async move {
        let asked = db.go_on_with_ai_turn(&turn, |_| 100).await;
        (turn, asked)
    });
    eventually(async || Ok(!t.test_db.texts(WAITING, &[]).await?.is_empty())).await?;
    change.commit().await?;
    let (_, asked) = asking.join_next().await.context("nobody asked")??;
    let not_agreed = TurnEnd::Failed {
        why: AiTurnFailure::NotAgreed,
    };
    let GoOn::End(end) = asked? else {
        anyhow::bail!("it goes on, or is not there");
    };
    assert_eq!(end, not_agreed);
    t.test_db.close().await
}
