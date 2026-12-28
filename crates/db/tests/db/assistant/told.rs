//! What a workspace learns of what an admin of the server does to the connection that it uses.

use anyhow::Result;
use tokio::sync::broadcast::Receiver;
use zettel_api::{AiChoice, AiConnectionId, AiReach, WorkspaceId};
use zettel_db::assistant::NewKey;
use zettel_db::{Committed, WorkspaceSignal};
use zettel_test_support::TestDb;

use super::{CLOUD, HOME, Wish, address, admin_of_the_server, is_on, model};
use crate::support::{scope, world};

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
