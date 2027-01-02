//! Which provider a workspace uses, who has agreed, and which spaces are open.

mod again;
pub(crate) mod asked;
mod asks;
mod at_once;
mod goes;
mod helping;
mod limits;
mod nobody;
mod page_readers;
mod reach;
mod stale;
mod talks;
mod told;
mod turns;

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessLevel, AiAddress, AiChoice, AiConnectionId, AiConnectionName, AiModel, AiModelName,
    AiProvider, AiReach, AiTools, ApiErrorCode, Grantee, SpaceAssistant, SpaceId, WorkspaceId,
    WorkspaceRole,
};
use zettel_db::assistant::{AssistantFor, NewKey, SealedKey, StoredConnection, WantedConnection};
use zettel_db::{Db, InstanceAdmin, Refusal, Scope};
use zettel_test_support::fixtures::{Actor, AssistantWorld, PageWorld, Tree, World};
use zettel_test_support::{MIGRATOR, TestDb};

use crate::support::{refusal, refused_as, run, scope, session, world};

const CLOUD: &str = "https://api.example.org";
const HOME: &str = "http://192.168.1.20:11434";

/// A connection to `origin` with two models, without a key.
struct Wish {
    name: AiConnectionName,
    address: AiAddress,
    origin: AiAddress,
    models: Vec<AiModelName>,
    reach: AiReach,
}

fn model(name: &str) -> Result<AiModelName> {
    Ok(AiModelName::try_from(name.to_owned())?)
}

fn address(raw: &str) -> Result<AiAddress> {
    Ok(AiAddress::try_from(raw.to_owned())?)
}

impl Wish {
    fn at(origin: &str, reach: AiReach) -> Result<Self> {
        Ok(Self {
            name: "Models".to_owned().try_into()?,
            address: address(&format!("{origin}/v1"))?,
            origin: address(origin)?,
            models: vec![model("large")?, model("small")?],
            reach,
        })
    }

    fn with<'a>(&'a self, key: NewKey<'a>) -> WantedConnection<'a> {
        WantedConnection {
            name: &self.name,
            provider: AiProvider::Compatible,
            address: &self.address,
            origin: &self.origin,
            key,
            models: &self.models,
            reach: &self.reach,
            person_daily_tokens: 300_000,
            workspace_daily_tokens: u32::MAX,
        }
    }
}

fn only(workspace: WorkspaceId) -> AiReach {
    AiReach::Chosen {
        workspace_ids: vec![workspace],
    }
}

async fn admin_of_the_server(db: &Db, actor: &Actor) -> Result<InstanceAdmin> {
    let session = session(db, actor).await?.context("not signed in")?;
    session.instance_admin().context("not an admin")
}

async fn is_on(db: &Db, scope: &Scope) -> Result<bool> {
    Ok(db.assistant(scope).await?.is_some())
}

async fn log(test_db: &TestDb, table: &str) -> Result<Vec<String>> {
    let sql = match table {
        "server" => {
            "SELECT concat_ws(' ', action, detail) FROM instance_audit_log
              WHERE action LIKE 'ai_%' ORDER BY id"
        }
        _ => {
            "SELECT concat_ws(' ', action, detail) FROM audit_log
              WHERE action LIKE '%assistant%' OR action LIKE 'assistant%' ORDER BY id"
        }
    };
    let lines = test_db.texts(sql, &[]).await?;
    Ok(lines.into_iter().flatten().collect())
}

#[tokio::test]
async fn a_connection_keeps_its_key_only_where_it_was_entered_for() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let root = admin_of_the_server(&db, &world.instance_admin).await?;
    let id = AiConnectionId::generate();
    let mut wish = Wish::at(CLOUD, AiReach::MadeByAdmins)?;
    let sealed = SealedKey::new(vec![7; 60]);

    let nothing_to_keep = db.add_ai_connection(&root, id, wish.with(NewKey::Keep));
    assert_eq!(
        refusal(nothing_to_keep.await)?,
        Refusal::KEY_IS_FOR_ANOTHER_ADDRESS
    );
    let key = NewKey::Sealed(&sealed);
    db.add_ai_connection(&root, id, wish.with(key)).await?;
    let large = AiModel {
        name: model("large")?,
        tools: AiTools::Yes,
        context_tokens: Some(200_000),
    };
    let unlisted = AiModel {
        name: model("another")?,
        ..large.clone()
    };
    let found = [large.clone(), unlisted];
    let elsewhere = address("https://api.example.org/v2")?;
    let checked = db.ai_connection(&root, id).await?;
    let another = StoredConnection {
        address: elsewhere.clone(),
        ..checked.clone()
    };
    assert!(!db.note_ai_models(&root, &another, &found).await?);
    assert_eq!(
        db.ai_connection(&root, id).await?.models[0].tools,
        AiTools::Unknown
    );
    assert!(db.note_ai_models(&root, &checked, &found).await?);

    // Another path of the same provider.
    wish.address = elsewhere;
    db.change_ai_connection(&root, id, wish.with(NewKey::Keep))
        .await?;
    let stored = db.ai_connection(&root, id).await?;
    assert_eq!(stored.key.as_ref(), Some(&sealed));
    let names: Vec<_> = stored.models.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(names, ["large", "small"]);
    assert_eq!(stored.models[0], large);

    // Somebody else's server, or the same one spoken to in another way.
    let mut moved = Wish::at("https://api.example.org.example.net", AiReach::MadeByAdmins)?;
    let refused = db.change_ai_connection(&root, id, moved.with(NewKey::Keep));
    assert_eq!(refusal(refused.await)?, Refusal::KEY_IS_FOR_ANOTHER_ADDRESS);
    let claude = WantedConnection {
        provider: AiProvider::Claude,
        ..wish.with(NewKey::Keep)
    };
    let refused = db.change_ai_connection(&root, id, claude).await;
    assert_eq!(refusal(refused)?, Refusal::KEY_IS_FOR_ANOTHER_ADDRESS);

    moved.models.pop();
    db.change_ai_connection(&root, id, moved.with(NewKey::None))
        .await?;
    let stored = db.ai_connection(&root, id).await?;
    assert_eq!(stored.key, None);
    // What was found out about the model of the same name was about another one.
    assert_eq!(stored.models.len(), 1);
    assert_eq!(stored.models[0].tools, AiTools::Unknown);
    assert_eq!(stored.models[0].context_tokens, None);

    db.delete_ai_connection(&root, id).await?;
    let gone = db.delete_ai_connection(&root, id).await;
    assert_eq!(refusal(gone)?, Refusal::NO_AI_CONNECTION);
    assert_eq!(
        log(&test_db, "server").await?,
        [
            "ai_connection_added Models (https://api.example.org)",
            "ai_connection_changed Models (https://api.example.org)",
            "ai_connection_changed Models (https://api.example.org.example.net)",
            "ai_connection_key_changed Models",
            "ai_connection_deleted Models",
        ]
    );
    test_db.close().await
}

#[tokio::test]
async fn somebody_who_is_no_admin_any_more_connects_nothing() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let root = admin_of_the_server(&db, &world.instance_admin).await?;
    let id = AiConnectionId::generate();
    let wish = Wish::at(CLOUD, AiReach::MadeByAdmins)?;
    db.add_ai_connection(&root, id, wish.with(NewKey::None))
        .await?;
    let nowhere = Wish::at(CLOUD, only(WorkspaceId::generate()))?;
    let refused = db
        .add_ai_connection(
            &root,
            AiConnectionId::generate(),
            nowhere.with(NewKey::None),
        )
        .await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::BadRequest));

    let checked = db.ai_connection(&root, id).await?;
    let demoted = "UPDATE users SET instance_role = 'user' WHERE id = $1";
    run(test_db.pool(), demoted, &world.instance_admin).await?;
    let wanted = wish.with(NewKey::None);
    let another = AiConnectionId::generate();
    for refused in [
        db.add_ai_connection(&root, another, wanted).await.map(drop),
        db.change_ai_connection(&root, id, wanted).await.map(drop),
        db.delete_ai_connection(&root, id).await,
        db.note_ai_models(&root, &checked, &[]).await.map(drop),
    ] {
        assert_eq!(refused_as(refused), Some(ApiErrorCode::Forbidden));
    }
    let left = test_db
        .texts("SELECT name FROM ai_connections", &[])
        .await?;
    assert_eq!(left.len(), 1);
    test_db.close().await
}

#[tokio::test]
async fn a_workspace_uses_what_it_was_offered_for_as_long_as_it_is() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let root = admin_of_the_server(&db, &world.instance_admin).await?;
    let id = AiConnectionId::generate();
    let mut wish = Wish::at(CLOUD, only(world.a.id))?;
    db.add_ai_connection(&root, id, wish.with(NewKey::None))
        .await?;
    let ada = scope(&db, &world.a.admin, world.a.id).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let other = scope(&db, &world.b.admin, world.b.id).await?;
    let choice = |name: &str| {
        anyhow::Ok(AiChoice {
            connection_id: id,
            model: model(name)?,
        })
    };
    let large = choice("large")?;

    assert_eq!(db.offered_ai_connections(&ada).await?.len(), 1);
    assert!(db.offered_ai_connections(&other).await?.is_empty());
    for (scope, choice, code) in [
        (&other, &large, ApiErrorCode::NotFound),
        (&ada, &choice("another")?, ApiErrorCode::NotFound),
        (&member, &large, ApiErrorCode::Forbidden),
    ] {
        let refused = db.choose_assistant(scope, Some(choice)).await;
        assert_eq!(refused_as(refused), Some(code));
    }
    let hidden = db.offered_ai_connections(&member).await;
    assert_eq!(refused_as(hidden), Some(ApiErrorCode::Forbidden));
    assert!(!is_on(&db, &member).await?);

    db.choose_assistant(&ada, Some(&large)).await?;
    let used = db.assistant(&member).await?.context("off")?;
    assert_eq!((used.choice, used.origin), (large.clone(), address(CLOUD)?));

    // Taken away, and given back: its admins choose again.
    wish.reach = only(world.b.id);
    db.change_ai_connection(&root, id, wish.with(NewKey::Keep))
        .await?;
    assert!(!is_on(&db, &member).await?);
    wish.reach = AiReach::MadeByAdmins;
    db.change_ai_connection(&root, id, wish.with(NewKey::Keep))
        .await?;
    assert!(!is_on(&db, &member).await?);
    assert_eq!(db.offered_ai_connections(&ada).await?.len(), 1);
    db.choose_assistant(&ada, Some(&large)).await?;
    assert!(is_on(&db, &member).await?);
    // The same without its model.
    let large_model = wish.models.remove(0);
    db.change_ai_connection(&root, id, wish.with(NewKey::Keep))
        .await?;
    wish.models.push(large_model);
    db.change_ai_connection(&root, id, wish.with(NewKey::Keep))
        .await?;
    assert!(!is_on(&db, &member).await?);

    db.choose_assistant(&ada, Some(&large)).await?;
    db.choose_assistant(&ada, None).await?;
    db.choose_assistant(&ada, None).await?;
    assert!(!is_on(&db, &member).await?);
    let on = "assistant_switched_on large (https://api.example.org)";
    let away = "assistant_taken_away large (https://api.example.org)";
    assert_eq!(
        log(&test_db, "workspace").await?,
        [on, away, on, away, on, "assistant_switched_off"]
    );
    db.choose_assistant(&ada, Some(&large)).await?;
    db.delete_ai_connection(&root, id).await?;
    assert!(!is_on(&db, &member).await?);
    test_db.close().await
}

#[tokio::test]
async fn everybody_agrees_for_themselves_and_for_one_address() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let root = admin_of_the_server(&db, &world.instance_admin).await?;
    let id = AiConnectionId::generate();
    let wish = Wish::at(CLOUD, AiReach::MadeByAdmins)?;
    db.add_ai_connection(&root, id, wish.with(NewKey::None))
        .await?;
    let (cloud, home) = (address(CLOUD)?, address(HOME)?);
    let in_a = scope(&db, &world.both, world.a.id).await?;
    let in_b = scope(&db, &world.both, world.b.id).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let off = db.agree_to_ai(&in_a, &cloud).await;
    assert_eq!(refused_as(off), Some(ApiErrorCode::Conflict));
    let choice = AiChoice {
        connection_id: id,
        model: model("large")?,
    };
    for scope in [&in_a, &in_b] {
        db.choose_assistant(scope, Some(&choice)).await?;
    }
    db.agree_to_ai(&in_a, &cloud).await?;
    db.agree_to_ai(&in_a, &cloud).await?;
    let agreed = async |scope: &Scope, origin: &AiAddress| {
        anyhow::Ok(agreed_to(&db, scope).await?.as_ref() == Some(origin))
    };
    assert!(agreed(&in_a, &cloud).await?);
    assert!(!agreed(&in_b, &cloud).await?, "another workspace");
    assert!(!agreed(&member, &cloud).await?, "somebody else");

    // The server's admin sends everything elsewhere. What people were shown does not hold for that.
    let moved = Wish::at(HOME, AiReach::MadeByAdmins)?;
    db.change_ai_connection(&root, id, moved.with(NewKey::None))
        .await?;
    assert!(!agreed(&in_a, &home).await?);
    let as_shown_before = db.agree_to_ai(&member, &cloud).await;
    assert_eq!(refused_as(as_shown_before), Some(ApiErrorCode::Conflict));

    db.agree_to_ai(&in_a, &home).await?;
    db.withdraw_from_ai(&in_a).await?;
    assert!(!agreed(&in_a, &home).await?);
    assert!(!agreed(&in_a, &cloud).await?);

    db.agree_to_ai(&member, &home).await?;
    db.remove_member(&in_a, world.a.member.id).await?;
    let left = test_db
        .texts("SELECT origin FROM ai_agreements", &[])
        .await?;
    assert!(left.is_empty(), "of somebody who has left: {left:?}");
    test_db.close().await
}

/// Where the text of the caller goes with their agreement, as the one function says that everything asks.
async fn agreed_to(db: &Db, scope: &Scope) -> Result<Option<AiAddress>> {
    Ok(match db.assistant_for(scope).await? {
        AssistantFor::Off | AssistantFor::NotForGuests | AssistantFor::NotAgreed { .. } => None,
        AssistantFor::Agreed { used, .. } => Some(used.origin),
    })
}

/// What a reader is told about a space.
async fn told(db: &Db, scope: &Scope, space: SpaceId) -> Result<SpaceAssistant> {
    let spaces = db.spaces(scope).await?;
    let space = spaces.iter().find(|found| found.id == space);
    Ok(space.context("no such space")?.assistant)
}

#[tokio::test]
async fn a_private_space_is_closed_until_its_owner_opens_it() -> Result<()> {
    use SpaceAssistant::{Closed, Open};

    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let (team, private) = (pages.team.id, pages.private.id);
    db.set_space_assistant(&owner, team, Open).await?;
    assert_eq!(told(&db, &member, team).await?, Open);
    assert_eq!(told(&db, &member, private).await?, Closed);

    for (scope, space, code) in [
        (&member, team, ApiErrorCode::Forbidden),
        (&admin, private, ApiErrorCode::NotFound),
        (&owner, pages.closed.id, ApiErrorCode::NotFound),
    ] {
        let refused = db.set_space_assistant(scope, space, Open).await;
        assert_eq!(refused_as(refused), Some(code));
    }
    let closed = db.set_space_assistant(&owner, team, Closed).await?;
    assert_eq!(closed.assistant, Closed);
    db.set_space_assistant(&owner, team, Closed).await?;
    assert_eq!(told(&db, &member, team).await?, Closed);
    db.set_space_assistant(&owner, team, Open).await?;
    db.set_space_assistant(&member, private, Open).await?;
    assert_eq!(told(&db, &member, private).await?, Open);
    // Nothing about the private one, which would tell the admins of it.
    assert_eq!(
        log(&test_db, "workspace").await?,
        [
            "space_opened_to_assistant",
            "space_closed_to_assistant",
            "space_opened_to_assistant"
        ]
    );

    // Somebody who can read it by now, with full access, is not whose it is.
    let taken_over = Grantee::User {
        user_id: world.a.admin.id,
    };
    Tree::new(&test_db, &world.a)
        .grant(pages.private.list, taken_over, AccessLevel::Full)
        .await?;
    let refused = db.set_space_assistant(&admin, private, Closed).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Conflict));
    db.remove_member(&owner, world.a.member.id).await?;
    assert_eq!(told(&db, &admin, private).await?, Closed);
    let refused = db.set_space_assistant(&admin, private, Open).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Conflict));
    test_db.close().await
}

/// Somebody else may take it over meanwhile, and what they agreed to as a member was about their own questions.
#[tokio::test]
async fn whoever_becomes_a_guest_has_opened_nothing_and_agreed_to_nothing() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let assistant = AssistantWorld::create(&test_db, &world.a).await?;
    let cloud = address(AssistantWorld::ORIGIN)?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let member = &world.a.member;
    assistant.agree(&test_db, &world.a, member).await?;
    let inside = scope(&db, member, world.a.id).await?;
    let private = pages.private.id;
    db.set_space_assistant(&inside, private, SpaceAssistant::Open)
        .await?;
    for role in [WorkspaceRole::Guest, WorkspaceRole::Member] {
        db.change_role(&owner, member.id, role).await?;
    }
    let again = scope(&db, member, world.a.id).await?;
    assert_eq!(told(&db, &again, private).await?, SpaceAssistant::Closed);
    assert_eq!(agreed_to(&db, &again).await?, None);
    assert_eq!(agreed_to(&db, &owner).await?, Some(cloud));
    test_db.close().await
}

/// The world is only there to have two workspaces.
#[tokio::test]
async fn a_space_that_somebody_makes_is_open_and_the_one_that_comes_with_them_is_not() -> Result<()>
{
    let (test_db, world, db): (TestDb, World, Db) = world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let new = serde_json::json!({ "name": "Garden", "icon": null, "everyone": null });
    let space = db
        .create_space(&admin, &serde_json::from_value(new)?)
        .await?;
    assert_eq!(space.assistant, SpaceAssistant::Open);
    let root = session(&db, &world.instance_admin).await?;
    let root = root.context("not signed in")?;
    let new = serde_json::json!({ "name": "Family", "slug": "family" });
    let made = db
        .create_workspace(&root, &serde_json::from_value(new)?)
        .await?;
    let inside = scope(&db, &world.instance_admin, made.id).await?;
    let spaces = db.spaces(&inside).await?;
    let told: Vec<_> = spaces.iter().map(|space| space.assistant).collect();
    assert_eq!(told, [SpaceAssistant::Open, SpaceAssistant::Closed]);
    test_db.close().await
}

/// The last migration before the one of the assistant.
const BEFORE: i64 = 20_261_228_003_000;

#[tokio::test]
async fn what_was_there_before_is_open_unless_it_is_private() -> Result<()> {
    let db = TestDb::new().await?;
    sqlx::raw_sql("DROP SCHEMA public CASCADE; CREATE SCHEMA public")
        .execute(db.pool())
        .await?;
    MIGRATOR.run_to(BEFORE, db.pool()).await?;
    let world = World::create(&db).await?;
    PageWorld::create(&db, &world.a).await?;
    MIGRATOR.run(db.pool()).await?;
    let sql = "SELECT DISTINCT kind || ' ' || assistant FROM spaces ORDER BY 1";
    let spaces: Vec<_> = db.texts(sql, &[]).await?.into_iter().flatten().collect();
    assert_eq!(spaces, ["private closed", "team open"]);
    db.close().await
}
