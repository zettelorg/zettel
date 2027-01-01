//! A provider of language models, from the secret key of the server to a member who agrees, and what is left of it
//! when the server starts without that key. And what a member has asked the assistant: whose that is, and what
//! becomes of a question that a server was killed in.

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use zettel_ai_mock::{KEY, MODEL, MockModels};
use zettel_api::{
    AiAgreement, AiCheck, AiConnection, AiConversation, AiConversationList, AiConversationTurns,
    AiKeyState, AiModelResult, AiOverview, AiStanding, AiTools, AiTurnState, ApiErrorCode, Space,
    SpaceAssistant,
};
use zettel_e2e::{CallError, Person, Settings, Stage, refused, until};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::AssistantWorld;

use crate::command_line::{json, sign_in};

const SECRET: &str = "7c1f0e5b9d3a48266fb2c4d801e97a5310f8be6d24c79a03e5d1b84f6a90c2e7";
/// Of another server, onto which somebody restores a backup of this one.
const OTHER_SECRET: &str = "e41b7a90c6d25f38a1047c9be2d653f0897ab4c1d60e3f52b7a8c94d1e06f273";

async fn overview(root: &Person) -> Result<AiOverview, CallError> {
    root.call("get_assistant_overview", &[]).get().await
}

/// The one connection that there is.
pub(super) async fn connection(root: &Person) -> Result<AiConnection> {
    let mut all = overview(root).await?.connections;
    all.pop().context("no connection")
}

pub(super) fn paid(provider: &MockModels, key: Value) -> Value {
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

/// With `ztl` at a shell, as the member. Nothing here goes to a provider: there is none.
#[tokio::test]
async fn what_somebody_asked_is_theirs_and_a_killed_server_leaves_a_question_that_says_so()
-> Result<()> {
    let mut stage = Stage::new().await?;
    let a = stage.world.a.clone();
    let shell = sign_in(&stage.server, &a.member.email, &a.slug).await?;
    let begun = "assistant create-conversation --title Owed";
    let begun: AiConversation = json(&shell, begun).await?;
    let renamed = format!("assistant rename-conversation {} --title Rent", begun.id.0);
    let renamed: AiConversation = json(&shell, &renamed).await?;
    assert_eq!(renamed.title.as_str(), "Rent");
    let listed = json::<AiConversationList>(&shell, "assistant list-conversations")
        .await?
        .items;
    assert_eq!(listed, [renamed]);

    // Nobody else has it, whatever they are in the workspace, and no program of its person.
    let owner = stage.member(&a.owner)?;
    let theirs = owner.call("list_assistant_conversations", &[]);
    assert_eq!(theirs.get::<AiConversationList>().await?.items, []);
    let opened = owner.call("get_assistant_conversation", &[&begun.id]);
    let opened = opened.get::<AiConversationTurns>().await;
    assert_eq!(refused(opened)?, ApiErrorCode::NotFound);
    let token = "tokens create --name script --scope read --lifetime week --reach.kind workspace \
                 --yes";
    let token: zettel_api::CreatedApiToken = json(&shell, token).await?;
    let program = Person::program(stage.server.url(), token.secret.expose())?.member_of(a.id);
    let listed = program.call("list_assistant_conversations", &[]);
    let listed = listed.get::<AiConversationList>().await;
    assert_eq!(refused(listed)?, ApiErrorCode::Forbidden);

    // A question that was being answered when the server was killed: its row says that it is running.
    AssistantWorld::create(&stage.db, &a).await?;
    let asked = AssistantWorld::talk(&stage.db, &a, &a.member, stage.pages.child).await?;
    // A question that has ended never runs again, so the row is made anew.
    let running = "UPDATE ai_turns SET state = 'running', ended_at = NULL, answer = ''";
    for (sql, rows) in [
        ("ALTER TABLE ai_turns DISABLE TRIGGER ai_turns_end_once", 0),
        (running, 1),
        ("ALTER TABLE ai_turns ENABLE TRIGGER ai_turns_end_once", 0),
    ] {
        assert_eq!(stage.db.run(sql, &[]).await?, rows, "{sql}");
    }
    stage.server.kill().await?;
    stage.server = stage.server.settings().clone().start().await?;
    let member = stage.member(&a.member)?;
    let read = member.call("get_assistant_conversation", &[&asked]);
    let read: AiConversationTurns = read.get().await?;
    assert_eq!(read.items.len(), 1);
    assert_eq!(read.items[0].state, AiTurnState::Interrupted);
    assert!(read.items[0].answer.is_empty(), "{read:?}");
    // The log says how many there were, and nothing of what was asked.
    let log = stage.server.log();
    assert!(log.contains("questions to the assistant that the last server stopped in"));
    assert!(
        !log.contains("rent due") && !log.contains("**third**"),
        "{log}"
    );
    // What was made before is still there, and is deleted by its person.
    let kept = json::<AiConversationList>(&shell, "assistant list-conversations")
        .await?
        .items;
    assert_eq!(kept.len(), 2);
    let deleted = format!("assistant delete-conversation {} --yes", begun.id.0);
    shell.run(&deleted).await?.printed();
    let kept = json::<AiConversationList>(&shell, "assistant list-conversations")
        .await?
        .items;
    let kept: Vec<_> = kept.iter().map(|it| it.id).collect();
    assert_eq!(kept, [asked]);

    // Whoever leaves the workspace leaves nothing behind of what they asked. How much of the day they used
    // stays, so that nobody has a new day by leaving and coming back.
    owner.call("remove_member", &[&a.member.id]).done().await?;
    let left = "SELECT 'left' FROM ai_conversations UNION ALL SELECT 'left' FROM ai_turns
                UNION ALL SELECT 'left' FROM ai_sources UNION ALL SELECT 'left' FROM ai_lookups";
    assert_eq!(stage.db.texts(left, &[]).await?, []);
    let used = "SELECT counted::text FROM ai_usage";
    assert_eq!(stage.db.texts(used, &[]).await?, [Some("1500".to_owned())]);
    stage.end().await
}
