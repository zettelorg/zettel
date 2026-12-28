//! Which workspaces a connection is for: those that an admin of the server made, or those that are chosen by name.

use anyhow::{Context as _, Result};
use zettel_api::{
    AiChoice, AiConnectionId, AiMaker, AiReach, ApiErrorCode, PasswordSignIn, UserChange,
    WorkspaceId,
};
use zettel_db::Db;
use zettel_db::assistant::NewKey;
use zettel_test_support::fixtures::Actor;

use super::{CLOUD, Wish, admin_of_the_server, is_on, model, only};
use crate::support::{refused_as, scope, session, world};

/// Makes a workspace as `actor`, who is its owner then.
async fn own_workspace(db: &Db, actor: &Actor, address: &str) -> Result<WorkspaceId> {
    let person = session(db, actor).await?.context("not signed in")?;
    let new = serde_json::json!({ "name": format!("The {address}"), "slug": address });
    let new = serde_json::from_value(new)?;
    Ok(db.create_workspace(&person, &new).await?.id)
}

#[tokio::test]
async fn a_connection_for_all_is_for_what_an_admin_of_the_server_made_and_for_nothing_else()
-> Result<()> {
    let (test_db, world, db) = world().await?;
    let root = admin_of_the_server(&db, &world.instance_admin).await?;
    let id = AiConnectionId::generate();
    let mut wish = Wish::at(CLOUD, AiReach::MadeByAdmins)?;
    db.add_ai_connection(&root, id, wish.with(NewKey::None))
        .await?;
    let large = AiChoice {
        connection_id: id,
        model: model("large")?,
    };

    // Somebody makes a workspace of their own, and an admin of the server makes one after the connection.
    let maker = &world.a.member;
    let own = own_workspace(&db, maker, "own").await?;
    let later = own_workspace(&db, &world.instance_admin, "later").await?;
    let in_own = scope(&db, maker, own).await?;
    let in_later = scope(&db, &world.instance_admin, later).await?;
    let in_a = scope(&db, &world.a.admin, world.a.id).await?;
    for (scope, offered) in [(&in_a, 1), (&in_later, 1), (&in_own, 0)] {
        let offers = db.offered_ai_connections(scope).await?;
        assert_eq!(offers.len(), offered, "{:?}", scope.workspace_id());
    }
    let refused = db.choose_assistant(&in_own, Some(&large)).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::NotFound));
    db.choose_assistant(&in_later, Some(&large)).await?;
    assert!(is_on(&db, &in_later).await? && !is_on(&db, &in_own).await?);

    // The admin of the server sees who made which.
    let all = db.workspaces_for_ai(&root).await?;
    let maker_of = |id: WorkspaceId| all.iter().find(|it| it.id == id).map(|it| it.maker);
    assert_eq!(maker_of(world.a.id), Some(AiMaker::ServerAdmin));
    assert_eq!(maker_of(later), Some(AiMaker::ServerAdmin));
    assert_eq!(maker_of(own), Some(AiMaker::SomebodyElse));

    // Its maker becomes an admin of the server. The workspace stays what it was when it was made.
    let policy = PasswordSignIn::Everyone;
    db.change_user(&root, maker.id, UserChange::MakeAdmin, policy)
        .await?;
    let in_own = scope(&db, maker, own).await?;
    assert!(db.offered_ai_connections(&in_own).await?.is_empty());
    let refused = db.choose_assistant(&in_own, Some(&large)).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::NotFound));
    let all = db.workspaces_for_ai(&root).await?;
    let still = all.iter().find(|it| it.id == own).map(|it| it.maker);
    assert_eq!(still, Some(AiMaker::SomebodyElse));

    // Chosen by name, it has the connection, and the others have it no more.
    wish.reach = only(own);
    let changed = db
        .change_ai_connection(&root, id, wish.with(NewKey::Keep))
        .await?;
    // The answer of a change is what is stored, and needs no look after it.
    let read = db.ai_connection(&root, id).await?;
    assert_eq!(format!("{changed:?}"), format!("{read:?}"));
    assert_eq!(changed.reach, only(own));
    assert_eq!(db.offered_ai_connections(&in_own).await?.len(), 1);
    db.choose_assistant(&in_own, Some(&large)).await?;
    assert!(is_on(&db, &in_own).await? && !is_on(&db, &in_later).await?);
    assert!(db.offered_ai_connections(&in_a).await?.is_empty());

    // What is stored says the same as the rule.
    let stored = test_db
        .texts("SELECT reach FROM ai_connections", &[])
        .await?;
    assert_eq!(stored, [Some("chosen".to_owned())]);
    test_db.close().await
}
