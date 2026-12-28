//! A provider of language models, from the secret key of the server to a member who agrees, and what is left of it
//! when the server starts without that key.

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use zettel_ai_mock::{KEY, MODEL, MockModels};
use zettel_api::{
    AiAgreement, AiCheck, AiConnection, AiKeyState, AiModelResult, AiOverview, AiStanding, AiTools,
    ApiErrorCode, Space, SpaceAssistant,
};
use zettel_e2e::{CallError, Person, Settings, Stage, refused, until};
use zettel_test_support::TestDb;

const SECRET: &str = "7c1f0e5b9d3a48266fb2c4d801e97a5310f8be6d24c79a03e5d1b84f6a90c2e7";
/// Of another server, onto which somebody restores a backup of this one.
const OTHER_SECRET: &str = "e41b7a90c6d25f38a1047c9be2d653f0897ab4c1d60e3f52b7a8c94d1e06f273";

async fn overview(root: &Person) -> Result<AiOverview, CallError> {
    root.call("get_assistant_overview", &[]).get().await
}

/// The one connection that there is.
async fn connection(root: &Person) -> Result<AiConnection> {
    let mut all = overview(root).await?.connections;
    all.pop().context("no connection")
}

fn paid(provider: &MockModels, key: Value) -> Value {
    json!({
        "name": "Paid",
        "provider": "claude",
        "address": provider.origin(),
        "key": key,
        "models": [MODEL],
        "reach": { "to": "made_by_admins" },
        "person_daily_tokens": 300_000,
        "workspace_daily_tokens": 3_000_000,
    })
}

#[tokio::test]
async fn a_provider_is_connected_and_nothing_goes_there_unasked() -> Result<()> {
    let provider = MockModels::start().await?;
    let db = TestDb::new().await?;
    let settings = Settings::new(&db.url())?;
    let sealed = settings.clone().set("ZETTEL_SECRET_KEY", SECRET);
    let mut stage = Stage::with(db, &sealed).await?;
    let a = stage.world.a.clone();
    let root = |stage: &Stage| Person::signed_in(stage.server.url(), &stage.world.instance_admin);

    // The admin of the server, who alone enters an address.
    let admin = root(&stage)?;
    let wanted = paid(&provider, json!({ "change": "set", "key": KEY }));
    let owner = stage.member(&a.owner)?;
    let theirs = owner.person().call("add_assistant_connection", &[]);
    let theirs = theirs.body(&wanted).get::<AiConnection>().await;
    assert_eq!(refused(theirs)?, ApiErrorCode::Forbidden);
    let added = admin.call("add_assistant_connection", &[]).body(&wanted);
    let id = added.get::<AiConnection>().await?.id;
    assert!(provider.got().is_empty(), "nobody has asked for a check");
    let check = admin.call("start_assistant_check", &[&id]);
    check.body(&json!({ "model": MODEL })).done().await?;
    until("the check is over", async || {
        Ok(connection(&admin).await?.check != AiCheck::Running)
    })
    .await?;
    let checked = connection(&admin).await?;
    let AiCheck::Done {
        model: Some(model), ..
    } = &checked.check
    else {
        anyhow::bail!("{checked:?}");
    };
    assert!(
        matches!(
            model.result,
            AiModelResult::Answered {
                tools: AiTools::Yes,
                ..
            }
        ),
        "{checked:?}"
    );
    let sent = provider.got().len();

    // The workspace, and each member for themselves.
    let choice = json!({ "choice": { "connection_id": id, "model": MODEL } });
    let on = owner.call("set_assistant_settings", &[]).body(&choice);
    on.done().await?;
    let member = stage.member(&a.member)?;
    let standing = member.call("get_assistant", &[]);
    let AiStanding::On {
        destination,
        agreement,
        ..
    } = standing.get().await?
    else {
        anyhow::bail!("it is off");
    };
    assert_eq!(agreement, AiAgreement::Missing);
    let shown = json!({ "origin": destination.origin });
    member
        .call("confirm_assistant", &[])
        .body(&shown)
        .done()
        .await?;
    let open = json!({ "assistant": SpaceAssistant::Open });
    let private = stage.pages.private.id;
    let opened = member.call("set_space_assistant", &[&private]);
    let opened: Space = opened.body(&open).get().await?;
    assert_eq!(opened.assistant, SpaceAssistant::Open);
    assert_eq!(provider.got().len(), sent, "no note has gone anywhere");

    // The server says nothing of the key, and without its own it cannot read it.
    let log = stage.server.log();
    assert!(!log.contains(&KEY[..12]) && !log.contains(SECRET), "{log}");
    stage.server.terminate()?;
    stage.server.ends().await?;
    stage.server = settings.start().await?;
    let admin = root(&stage)?;
    assert_eq!(connection(&admin).await?.key, AiKeyState::Unreadable);
    let check = admin.call("start_assistant_check", &[&id]);
    let check = check.body(&json!({ "model": null })).done().await;
    assert_eq!(refused(check)?, ApiErrorCode::Conflict);
    // Everything else is as it was.
    let member = stage.member(&a.member)?;
    let standing = member.call("get_assistant", &[]).get::<AiStanding>();
    let AiStanding::On { agreement, .. } = standing.await? else {
        anyhow::bail!("it is off");
    };
    assert_ne!(agreement, AiAgreement::Missing);

    // A backup that is put back onto a server with another secret key: the same on the page, and `verify` says so.
    let elsewhere = settings.clone().set("ZETTEL_SECRET_KEY", OTHER_SECRET);
    stage.server.terminate()?;
    stage.server.ends().await?;
    stage.server = elsewhere.clone().start().await?;
    assert_eq!(
        connection(&root(&stage)?).await?.key,
        AiKeyState::Unreadable
    );
    let does_not_open = format!(
        "Connection {} to a provider of language models: its key does not open.\n",
        id.0
    );
    let not_looked_at = "Keys of connections to providers: 1. They are not looked at, because \
                         ZETTEL_SECRET_KEY is not set here.";
    for (with, code, says) in [
        (
            &sealed,
            0,
            "Keys of connections to providers: 1. All of them open.\n",
        ),
        (&elsewhere, 1, does_not_open.as_str()),
        (
            &elsewhere,
            1,
            "Keys of connections to providers: 1. Do not open: 1.\n",
        ),
        (
            &elsewhere,
            1,
            "enter the key again under Server admin, Assistant",
        ),
        (&settings, 0, not_looked_at),
    ] {
        let ran = with.run(&["verify"]).await?;
        ensure!(
            ran.code == code && ran.out.contains(says),
            "{says}: {ran:?}"
        );
        let all = format!("{}{}", ran.out, ran.err);
        let told = [&KEY[..12], SECRET, OTHER_SECRET, "Paid"];
        ensure!(!told.iter().any(|it| all.contains(it)), "{ran:?}");
    }
    stage.end().await
}
