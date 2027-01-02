//! What a server writes since 0.3.2: databases with what was taken out of them, answers of the assistant, people who are told
//! of a mention in a page, notes from a folder, what a model makes of every page, and another secret key.

use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use zettel_api::{
    AiConversationList, AiTurnNow, AiTurnState, NotificationAbout, NotificationList, PageId, Space,
    TokenScope,
};
use zettel_e2e::{Member, Person, Stage, shipped, until};
use zettel_test_support::vault::pack;
use zettel_test_support::{Seen, until_within};

use crate::things::{append, import_all};

/// The server waits a minute before it tells somebody of a mention.
const TIME_GOES_BY: &str = "UPDATE page_mentions SET due_at = now() WHERE due_at > now()";

/// Pages that the model has not read as they are now.
const UNREAD: &str = "SELECT p.id::text FROM pages p
       LEFT JOIN page_meaning m ON m.page_id = p.id AND m.search_version = p.search_version
      WHERE p.trashed_at IS NULL AND m.page_id IS NULL";

/// The key from before that nothing is sealed with any more.
const OVER: &str = "SELECT encode(id, 'hex') FROM secret_keys WHERE nothing_left_at IS NOT NULL";

pub(crate) async fn write(stage: &Stage) -> Result<()> {
    let a = &stage.world.a;
    let (owner, member) = (stage.member(&a.owner)?, stage.member(&a.member)?);
    plan_the_garden(stage, &owner).await?;
    ask(stage, &owner, &member).await?;
    let note = pack(&[note()])?;
    import_all(stage, &owner, ("sailing.zip", note), &[]).await?;
    let her = a.guest.id.0;
    let line = format!("{} [@Gus](zettel:user/{her})", shipped::ASKED_FOR);
    append(&owner, stage.pages.extended, &line).await
}

fn note() -> (String, Vec<u8>) {
    let (title, text, (property, value)) = shipped::ANCHOR;
    let markdown = format!("---\n{property}: {value}\n---\n{text}\n");
    (format!("{title}.md"), markdown.into_bytes())
}

/// The owner makes a database with a board and two rows. A program changes the one, and the owner takes themselves off the
/// other and deletes the option that it has.
async fn plan_the_garden(stage: &Stage, owner: &Member) -> Result<()> {
    let (title, rows) = shipped::GARDEN;
    let (status, options) = shipped::STATUS;
    let new = json!({
        "title": title, "space_id": stage.pages.team.id,
        "columns": [
            { "name": status, "kind": "select", "options": options },
            { "name": "Who", "kind": "person" },
        ],
    });
    let made: Value = owner.call("create_database", &[]).body(&new).get().await?;
    let garden: PageId = serde_json::from_value(made["id"].clone())?;
    let board = json!({ "name": shipped::BOARD, "layout": "board", "group_by": status });
    let view = owner.call("create_view", &[&garden]).body(&board);
    view.get::<Value>().await?;
    let mut ids = Vec::new();
    for (row, option) in rows.into_iter().zip([options[1], options[0]]) {
        let row = json!({ "title": row, "values": { status: option, "Who": "me" } });
        let row = owner.call("create_row", &[&garden]).body(&row);
        let row: Value = row.get().await?;
        ids.push(serde_json::from_value::<PageId>(row["id"].clone())?);
    }
    let [seeds, beds] = ids[..] else {
        anyhow::bail!("not two rows");
    };
    let a = &stage.world.a;
    let secret = a.api_token(&stage.db, &a.owner, TokenScope::Write).await?;
    let program = Person::program(stage.server.url(), &secret)?.member_of(a.id);
    let done = json!({ "values": { status: options[2] } });
    let change = program
        .call("change_page_properties", &[&seeds])
        .body(&done);
    change.get::<Value>().await?;
    let nobody = json!({ "values": { "Who": "" } });
    let change = owner.call("change_page_properties", &[&beds]).body(&nobody);
    change.get::<Value>().await?;
    let read: Value = owner.call("get_database", &[&garden]).get().await?;
    let column = &read["columns"][0];
    let property: zettel_api::PropertyId = serde_json::from_value(column["id"].clone())?;
    let option = &column["options"][0];
    ensure!(option["name"] == options[0], "{column}");
    let option: zettel_api::OptionId = serde_json::from_value(option["id"].clone())?;
    let delete = owner.call("delete_option", &[&property, &option]);
    Ok(delete.done().await?)
}

/// The owner opens the space to the assistant, and the member asks about a page there.
async fn ask(stage: &Stage, owner: &Member, member: &Member) -> Result<()> {
    let open = owner.call("set_space_assistant", &[&stage.pages.team.id]);
    open.body(&json!({ "assistant": "open" }))
        .get::<Space>()
        .await?;
    until("the plan is found by its words", async || {
        let words = json!({ "text": shipped::QUESTION });
        let found: Value = member.call("search_pages", &[]).body(&words).get().await?;
        let first = &found["items"][0];
        Ok(first["id"] == json!(stage.pages.root) && !first["snippet"].is_null())
    })
    .await?;
    let begun = member.call("list_assistant_conversations", &[]);
    let begun = begun.get::<AiConversationList>().await?.items;
    let conversation = begun.first().context("no conversation")?.id;
    let ask = member.call("start_assistant_turn", &[&conversation]);
    let asked = ask.body(&json!({ "question": shipped::QUESTION }));
    let asked: AiTurnNow = asked.get().await?;
    until("the question is answered", async || {
        let read = member.call("get_assistant_turn", &[&conversation, &asked.turn.id]);
        let turn = read.get::<AiTurnNow>().await?.turn;
        ensure!(
            matches!(turn.state, AiTurnState::Running | AiTurnState::Done),
            "{turn:?}"
        );
        Ok(turn.state == AiTurnState::Done && !turn.sources.is_empty())
    })
    .await
}

/// Waits for what a server does by itself: it tells the guest of the mention, reads every page with the model, and seals
/// everything with the new key.
pub(crate) async fn settle(stage: &Stage) -> Result<()> {
    let guest = stage.member(&stage.world.a.guest)?;
    until("the guest is told", async || {
        stage.db.run(TIME_GOES_BY, &[]).await?;
        let told: NotificationList = guest.call("list_notifications", &[]).get().await?;
        let mut told = told.items.iter();
        Ok(told.any(|it| matches!(it.about, NotificationAbout::PageMention { .. })))
    })
    .await?;
    until_within(
        "the model has read every page, a minute after somebody wrote there",
        Duration::from_mins(5),
        Duration::from_millis(500),
        async || {
            let unread = stage.db.texts(UNREAD, &[]).await?;
            Ok(if unread.is_empty() {
                Seen::Yes(())
            } else {
                Seen::NotYet(format!("{unread:?}"))
            })
        },
    )
    .await?;
    until("nothing is sealed with the first key", async || {
        Ok(stage.db.texts(OVER, &[]).await?.len() == 1)
    })
    .await
}
