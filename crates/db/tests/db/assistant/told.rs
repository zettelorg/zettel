//! What a workspace learns of what an admin of the server does to the connection that it uses.

use anyhow::Result;
use tokio::sync::broadcast::Receiver;
use zettel_api::{AiChoice, AiConnectionId, AiReach, WorkspaceId};
use zettel_api::{AiModel, AiProvider, AiTools};
use zettel_db::assistant::{NewKey, SealedKey};
use zettel_db::{Committed, WorkspaceSignal};
use zettel_test_support::TestDb;

use super::{CLOUD, HOME, Wish, address, admin_of_the_server, is_on, model};
use crate::support::{scope, world};
use crate::tenancy::until_waiting;

/// The lines about the assistant in the log of a workspace that nobody in it wrote.
async fn by_nobody(test_db: &TestDb, workspace: WorkspaceId) -> Result<Vec<String>> {
    let sql = "SELECT concat_ws(' ', action, detail) FROM audit_log
                WHERE workspace_id = $1::uuid AND actor_id IS NULL AND action LIKE 'assistant%'
                ORDER BY id";
    let lines = test_db.texts(sql, &[&workspace.0.to_string()]).await?;
    Ok(lines.into_iter().flatten().collect())
}

/// The workspaces that were told to look again since the last time, in the order of their ids.
fn told(signals: &mut Receiver<std::sync::Arc<Committed>>) -> Vec<WorkspaceId> {
    let mut told = Vec::new();
    while let Ok(committed) = signals.try_recv() {
        if let Committed::Workspace { id, signals } = &*committed
            && *signals == [WorkspaceSignal::WorkspaceChanged]
        {
            told.push(*id);
        }
    }
    told.sort();
    told
}

#[tokio::test]
async fn a_workspace_has_it_in_its_log_and_is_told_when_its_assistant_goes_or_moves() -> Result<()>
{
    let (test_db, world, db) = world().await?;
    let root = admin_of_the_server(&db, &world.instance_admin).await?;
    let id = AiConnectionId::generate();
    let mut wish = Wish::at(CLOUD, AiReach::MadeByAdmins)?;
    db.add_ai_connection(&root, id, wish.with(NewKey::None))
        .await?;
    let (a, b) = (world.a.id, world.b.id);
    let in_a = scope(&db, &world.a.admin, a).await?;
    let in_b = scope(&db, &world.b.admin, b).await?;
    let choice = |name: &str| {
        anyhow::Ok(AiChoice {
            connection_id: id,
            model: model(name)?,
        })
    };
    db.choose_assistant(&in_a, Some(&choice("large")?)).await?;
    db.choose_assistant(&in_b, Some(&choice("small")?)).await?;
    let mut signals = db.signals();
    let mut both = vec![a, b];
    both.sort();

    // Another name changes nothing for them.
    wish.name = "Other".to_owned().try_into()?;
    db.change_ai_connection(&root, id, wish.with(NewKey::Keep))
        .await?;
    assert_eq!(told(&mut signals), []);
    assert_eq!(by_nobody(&test_db, a).await?, [""; 0]);

    // Another address: both go on, and both learn where their text goes now.
    let mut wish = Wish::at(HOME, AiReach::MadeByAdmins)?;
    db.change_ai_connection(&root, id, wish.with(NewKey::None))
        .await?;
    let used = db.assistant(&in_a).await?.map(|used| used.origin);
    assert_eq!(used, Some(address(HOME)?));
    assert_eq!(told(&mut signals), both);
    let moved = |model: &str| format!("assistant_moved {model} ({HOME})");
    assert_eq!(by_nobody(&test_db, a).await?, [moved("large")]);
    assert_eq!(by_nobody(&test_db, b).await?, [moved("small")]);

    // A model goes, and with it the assistant of whoever used it.
    wish.models.remove(0);
    db.change_ai_connection(&root, id, wish.with(NewKey::None))
        .await?;
    assert!(!is_on(&db, &in_a).await? && is_on(&db, &in_b).await?);
    assert_eq!(told(&mut signals), [a]);
    let away = |model: &str| format!("assistant_taken_away {model} ({HOME})");
    assert_eq!(
        by_nobody(&test_db, a).await?,
        [moved("large"), away("large")]
    );

    // The connection goes.
    db.delete_ai_connection(&root, id).await?;
    assert!(!is_on(&db, &in_b).await?);
    assert_eq!(told(&mut signals), [b]);
    assert_eq!(
        by_nobody(&test_db, b).await?,
        [moved("small"), away("small")]
    );
    assert_eq!(by_nobody(&test_db, a).await?.len(), 2, "nothing new");
    test_db.close().await
}

/// The admin of a workspace is about to choose another connection when the admin of the server takes the first one
/// away: the choice is not stored yet, and the change of the connection has begun. Nobody took anything away from
/// that workspace.
#[tokio::test]
async fn a_workspace_that_goes_elsewhere_at_that_moment_is_not_told_that_its_assistant_was_taken()
-> Result<()> {
    let (test_db, world, db) = world().await?;
    let root = admin_of_the_server(&db, &world.instance_admin).await?;
    let (first, second) = (AiConnectionId::generate(), AiConnectionId::generate());
    let wish = Wish::at(CLOUD, AiReach::MadeByAdmins)?;
    let other = Wish::at(HOME, AiReach::MadeByAdmins)?;
    db.add_ai_connection(&root, first, wish.with(NewKey::None))
        .await?;
    db.add_ai_connection(&root, second, other.with(NewKey::None))
        .await?;
    let a = world.a.id;
    let in_a = scope(&db, &world.a.admin, a).await?;
    let choice = |connection_id| {
        anyhow::Ok(AiChoice {
            connection_id,
            model: model("large")?,
        })
    };

    for (round, takes_away) in ["delete", "change"].into_iter().enumerate() {
        db.choose_assistant(&in_a, Some(&choice(first)?)).await?;
        // As the choice of the other one stores it, just before its `COMMIT`.
        let mut choosing = test_db.pool().begin().await?;
        sqlx::query("UPDATE ai_workspaces SET connection_id = $2 WHERE workspace_id = $1")
            .bind(a.0)
            .bind(second.0)
            .execute(&mut *choosing)
            .await?;
        let mut nowhere = Wish::at(CLOUD, AiReach::MadeByAdmins)?;
        nowhere.models.remove(0);
        let taking = async {
            match takes_away {
                "delete" => db.delete_ai_connection(&root, first).await?,
                _ => {
                    let wanted = nowhere.with(NewKey::None);
                    db.change_ai_connection(&root, first, wanted).await?;
                }
            }
            anyhow::Ok(())
        };
        let chosen = async {
            until_waiting(&test_db, 1).await?;
            choosing.commit().await?;
            anyhow::Ok(())
        };
        tokio::try_join!(taking, chosen)?;
        assert_eq!(by_nobody(&test_db, a).await?, [""; 0], "{takes_away}");
        let used = db.assistant(&in_a).await?.map(|used| used.choice);
        assert_eq!(used, Some(choice(second)?), "{takes_away}");
        if round == 0 {
            db.add_ai_connection(&root, first, wish.with(NewKey::None))
                .await?;
        }
    }
    test_db.close().await
}

/// What a check finds out is about the connection that it asked: another key or another kind of provider at the same
/// address is another one.
#[tokio::test]
async fn what_a_check_found_out_is_noted_only_while_the_connection_is_the_same() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let root = admin_of_the_server(&db, &world.instance_admin).await?;
    let id = AiConnectionId::generate();
    let mut wish = Wish::at(CLOUD, AiReach::MadeByAdmins)?;
    let keys = [1, 2].map(|byte| SealedKey::new(vec![byte; 60]));
    let added = db.add_ai_connection(&root, id, wish.with(NewKey::Sealed(&keys[0])));
    let checked = added.await?;
    let found = [AiModel {
        name: model("large")?,
        tools: AiTools::Yes,
        context_tokens: Some(200_000),
    }];

    // Another name changes nothing about it.
    wish.name = "Other".to_owned().try_into()?;
    let renamed = db.change_ai_connection(&root, id, wish.with(NewKey::Keep));
    assert!(renamed.await?.is_the_way_of(&checked));

    let mut another = wish.with(NewKey::Sealed(&keys[0]));
    another.provider = AiProvider::Claude;
    for wanted in [wish.with(NewKey::Sealed(&keys[1])), another] {
        let changed = db.change_ai_connection(&root, id, wanted).await?;
        assert!(!changed.is_the_way_of(&checked));
        assert!(!db.note_ai_models(&root, &checked, &found).await?);
        let stored = db.ai_connection(&root, id).await?;
        assert_eq!(stored.models[0].tools, AiTools::Unknown);
        assert!(db.note_ai_models(&root, &changed, &[]).await?);
    }
    db.delete_ai_connection(&root, id).await?;
    assert!(!db.note_ai_models(&root, &checked, &found).await?);
    test_db.close().await
}
