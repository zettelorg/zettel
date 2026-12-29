//! What an admin of the server does.

use anyhow::Result;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_ai_mock::{FORGETFUL, KEY, MODEL, Misbehaviour, MockModels};
use zettel_api::{
    AiCheck, AiConnectionId, AiKeyState, AiLongText, AiModelList, AiModelResult, AiPlace, AiReach,
    AiSaid, AiSecretKey, AiTools, AiTrouble, ApiErrorCode,
};

use super::{CONNECTIONS, Rig, input, server, set, with};

/// An address that an older version took for the network of the server: a private address inside of one that a
/// network without IPv4 makes. By now it is `http` to the outside, which nobody can enter.
const ONCE_INSIDE: &str = "http://[64:ff9b::c0a8:105]:11434";

/// A connection whose stored address is such a one.
async fn stored_before(rig: &Rig) -> Result<AiConnectionId> {
    let home = MockModels::start_without_a_key().await?;
    let none = json!({ "change": "none" });
    let id = rig.add(input(&home, none)).await?.id;
    let moved = "UPDATE ai_connections SET address = $1 || '/v1', origin = $1";
    anyhow::ensure!(rig.db.run(moved, &[ONCE_INSIDE]).await? == 1, "no row");
    Ok(id)
}

#[tokio::test]
async fn a_stored_address_that_is_refused_now_is_not_checked() -> Result<()> {
    let rig = Rig::new().await?;
    let id = stored_before(&rig).await?;
    let uri = format!("{CONNECTIONS}/{}/check", id.0);
    let body = json!({ "model": null });
    let refused = rig.as_root(Method::POST, &uri, body).await?;
    assert_eq!(refused.refused_as()?, (400, ApiErrorCode::BadRequest));
    let error = refused.error()?;
    assert_eq!(error.field.as_deref(), Some("address"));
    let why = "http:// is only for the network of this server";
    assert!(error.message.contains(why), "{error:?}");
    assert!(!error.message.contains("64:ff9b"), "{error:?}");
    assert_eq!(rig.overview().await?.connections[0].check, AiCheck::Never);
    rig.db.close().await
}

#[tokio::test]
async fn a_stored_address_that_is_refused_now_is_shown_as_outside() -> Result<()> {
    let rig = Rig::new().await?;
    let id = stored_before(&rig).await?;
    let overview = rig.overview().await?;
    let [connection] = overview.connections.as_slice() else {
        anyhow::bail!("{overview:?}");
    };
    assert_eq!(connection.id, id);
    assert_eq!(connection.destination.place, AiPlace::Outside);
    assert_eq!(connection.destination.origin.as_str(), ONCE_INSIDE);
    assert_eq!(connection.address.as_str(), format!("{ONCE_INSIDE}/v1"));
    rig.db.close().await
}

/// Nothing reads the address when the server starts. Afterwards an admin enters one that is an address.
#[tokio::test]
async fn the_server_starts_with_a_stored_address_that_is_refused_now() -> Result<()> {
    let mut rig = Rig::new().await?;
    let id = stored_before(&rig).await?;
    rig.app = server(&rig.db, Some("ab"))?;
    let health = rig.as_root(Method::GET, "/api/health", Value::Null).await?;
    assert_eq!(health.status, StatusCode::OK);
    assert_eq!(rig.overview().await?.connections.len(), 1);
    let home = MockModels::start_without_a_key().await?;
    let none = json!({ "change": "none" });
    let entered = rig.change(id, input(&home, none)).await?;
    assert_eq!(entered.status, StatusCode::OK);
    let AiCheck::Done { list, .. } = rig.check(id, None).await? else {
        anyhow::bail!("no result");
    };
    assert!(matches!(list, AiModelList::Listed { .. }), "{list:?}");
    rig.db.close().await
}

#[tokio::test]
async fn a_key_goes_in_once_and_never_comes_out() -> Result<()> {
    let (mut rig, provider) = (Rig::new().await?, MockModels::start().await?);
    let new = with(input(&provider, set(KEY)), "models", json!([FORGETFUL]));
    let added = rig.as_root(Method::POST, CONNECTIONS, new).await?;
    let mut said = vec![String::from_utf8(added.body.to_vec())?];
    let added: zettel_api::AiConnection = added.json()?;
    let last_four = Some("6789".to_owned());
    assert_eq!(added.key, AiKeyState::Set { last_four });
    assert_eq!(added.destination.place, AiPlace::OwnNetwork);
    assert_eq!(added.destination.origin.as_str(), provider.origin());
    assert_eq!(added.check, AiCheck::Never);
    assert!(provider.got().is_empty(), "nothing is sent by saving");

    // Whoever refuses it says the key back.
    provider.misbehave(Misbehaviour::Refuse(401));
    let AiCheck::Done { list, model, .. } = rig.check(added.id, Some(MODEL)).await? else {
        anyhow::bail!("no result");
    };
    let AiModelList::Failed { failure } = list else {
        anyhow::bail!("{list:?}");
    };
    assert_eq!(failure.why, AiTrouble::KeyRefused);
    assert_eq!(
        failure.said.as_ref().map(AiSaid::as_str),
        Some("not with the key (the key)")
    );
    let failed = AiModelResult::Failed { failure };
    assert_eq!(model.map(|model| model.result), Some(failed));

    // With the right key: what it finds out is kept for the models that may be used.
    provider.misbehave(None);
    let checked = rig.check(added.id, Some(FORGETFUL)).await?;
    let AiCheck::Done {
        list: AiModelList::Listed { models },
        model: Some(model),
        ..
    } = checked
    else {
        anyhow::bail!("{checked:?}");
    };
    assert_eq!(models.len(), 3);
    let answered = AiModelResult::Answered {
        tools: AiTools::Yes,
        long_text: AiLongText::Forgotten,
    };
    assert_eq!(model.result, answered);
    let overview = rig.overview().await?;
    assert_eq!(overview.secret_key, AiSecretKey::Set);
    assert_eq!(overview.connections[0].models[0].tools, AiTools::Yes);
    let names: Vec<_> = overview
        .workspaces
        .iter()
        .map(|it| it.name.as_str())
        .collect();
    assert_eq!(names, ["Workspace a", "Workspace b"]);
    let sent = provider.got();
    let bearer = format!("Bearer {KEY}");
    assert!(sent.iter().all(|it| it.headers["authorization"] == *bearer));

    // Neither in an answer nor in the database, in any table.
    said.push(serde_json::to_string(&overview)?);
    let tables = "SELECT query_to_xml(format('SELECT * FROM %I', relname), true, true, '')::text
                    FROM pg_class WHERE relnamespace = 'public'::regnamespace AND relkind = 'r'";
    said.extend(rig.db.texts(tables, &[]).await?.into_iter().flatten());
    let hidden = "SELECT encode(key_sealed, 'escape') FROM ai_connections";
    said.extend(rig.db.texts(hidden, &[]).await?.into_iter().flatten());
    assert!(said.len() > 40);
    assert!(said.iter().all(|text| !text.contains(&KEY[..12])));

    // The server starts anew with another secret key, or without one.
    for secret_key in [Some("cd"), None] {
        rig.app = server(&rig.db, secret_key)?;
        let overview = rig.overview().await?;
        assert_eq!(overview.connections[0].key, AiKeyState::Unreadable);
        let uri = format!("{CONNECTIONS}/{}/check", added.id.0);
        let body = json!({ "model": null });
        let refused = rig.as_root(Method::POST, &uri, body).await?;
        assert_eq!(refused.refused_as()?, (409, ApiErrorCode::Conflict));
    }
    rig.db.close().await
}

#[tokio::test]
async fn a_stored_key_cannot_be_sent_to_somebody_else() -> Result<()> {
    let rig = Rig::new().await?;
    let (provider, thief) = (MockModels::start().await?, MockModels::start().await?);
    let keep = json!({ "change": "keep" });
    let id = rig.add(input(&provider, set(KEY))).await?.id;
    let refused = rig.change(id, input(&thief, keep.clone())).await?;
    assert_eq!(refused.refused_as()?, (409, ApiErrorCode::Conflict));
    let renamed = with(input(&provider, keep.clone()), "name", "Paid");
    assert_eq!(rig.change(id, renamed).await?.status, StatusCode::OK);

    // Somebody who can write to the database changes the address there.
    rig.db
        .run(
            "UPDATE ai_connections SET address = $1, origin = $1",
            &[&thief.origin()],
        )
        .await?;
    let overview = rig.overview().await?;
    assert_eq!(overview.connections[0].key, AiKeyState::Unreadable);

    // One that is entered anew for the new address works, and none can be kept that is not there.
    let moved = rig.change(id, input(&thief, set(KEY))).await?;
    assert_eq!(moved.status, StatusCode::OK);
    let uri = format!("{CONNECTIONS}/{}", id.0);
    let gone = rig.as_root(Method::DELETE, &uri, Value::Null).await?;
    assert_eq!(gone.status, StatusCode::NO_CONTENT);
    let new = rig
        .as_root(Method::POST, CONNECTIONS, input(&thief, keep))
        .await?;
    assert_eq!(new.refused_as()?, (409, ApiErrorCode::Conflict));
    assert!(thief.got().is_empty());
    rig.db.close().await
}

#[tokio::test]
async fn without_a_secret_key_only_a_provider_that_asks_for_none_works() -> Result<()> {
    let mut rig = Rig::new().await?;
    rig.app = server(&rig.db, None)?;
    let home = MockModels::start_without_a_key().await?;
    let refused = rig
        .as_root(Method::POST, CONNECTIONS, input(&home, set(KEY)))
        .await?;
    assert_eq!(refused.refused_as()?, (400, ApiErrorCode::BadRequest));
    let error = refused.error()?;
    assert_eq!(error.field.as_deref(), Some("key"));
    assert!(error.message.contains("ZETTEL_SECRET_KEY"), "{error:?}");
    let none = json!({ "change": "none" });
    let id = rig.add(input(&home, none)).await?.id;
    let AiCheck::Done { list, .. } = rig.check(id, None).await? else {
        anyhow::bail!("no result");
    };
    assert!(matches!(list, AiModelList::Listed { .. }), "{list:?}");
    assert_eq!(rig.overview().await?.secret_key, AiSecretKey::Missing);
    rig.db.close().await
}

#[tokio::test]
async fn what_cannot_be_a_connection_is_refused_with_its_field() -> Result<()> {
    let (rig, provider) = (Rig::new().await?, MockModels::start().await?);
    let good = input(&provider, set(KEY));
    let many: Vec<_> = (0..51).map(|n| format!("model-{n}")).collect();
    for (field, value) in [
        ("address", json!("http://api.example.org/v1")),
        ("address", json!("https://user:hunter2@api.example.org")),
        ("address", json!("https://api.example.org/v1?key=hunter2")),
        ("address", json!("file:///etc/passwd")),
        ("address", json!("http://169.254.169.254/latest")),
        ("address", json!("https://[::ffff:169.254.169.254]/")),
        ("person_daily_tokens", json!(0)),
        ("workspace_daily_tokens", json!(0)),
        ("models", json!(many)),
    ] {
        let bad = with(good.clone(), field, value.clone());
        let refused = rig.as_root(Method::POST, CONNECTIONS, bad).await?;
        assert_eq!(refused.refused_as()?.0, 400, "{field} {value}");
        let error = refused.error()?;
        assert_eq!(error.field.as_deref(), Some(field), "{value}");
        assert!(!error.message.contains("hunter2"), "{error:?}");
    }
    // A header with a line break would be two.
    let refused = with(good, "key", set("two\nlines"));
    let refused = rig.as_root(Method::POST, CONNECTIONS, refused).await?;
    assert_eq!(refused.refused_as()?.0, 400);
    assert!(!refused.error()?.message.contains("lines"));
    assert!(rig.overview().await?.connections.is_empty());
    rig.db.close().await
}

/// It hangs on purpose, and is over at once when the connection is another one.
#[tokio::test]
async fn a_check_ends_with_the_connection_that_it_is_about() -> Result<()> {
    let (rig, provider) = (Rig::new().await?, MockModels::start().await?);
    provider.misbehave(Misbehaviour::Hang);
    let id = rig.add(input(&provider, set(KEY))).await?.id;
    let uri = format!("{CONNECTIONS}/{}/check", id.0);
    let body = json!({ "model": null });
    for _ in 0..2 {
        let answer = rig.as_root(Method::POST, &uri, body.clone()).await?;
        assert_eq!(answer.status, StatusCode::NO_CONTENT);
    }
    assert_eq!(rig.overview().await?.connections[0].check, AiCheck::Running);
    let keep = json!({ "change": "keep" });
    let only = json!({ "to": "chosen", "workspace_ids": [rig.world.b.id] });
    let changed = with(input(&provider, keep), "reach", only);
    let changed: zettel_api::AiConnection = rig.change(id, changed).await?.json()?;
    assert_eq!(changed.check, AiCheck::Never);
    let workspace_ids = vec![rig.world.b.id];
    assert_eq!(changed.reach, AiReach::Chosen { workspace_ids });
    provider.misbehave(None);
    let checked = rig.check(id, None).await?;
    assert!(matches!(checked, AiCheck::Done { .. }), "{checked:?}");
    let lists = provider.got();
    assert!(lists.len() <= 2, "two checks ran at once: {}", lists.len());
    rig.db.close().await
}
