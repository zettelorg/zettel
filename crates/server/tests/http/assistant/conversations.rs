//! What a member has asked the assistant, as they read it afterwards: only they do, an answer is text without
//! an address in it, and a page that it rests on is told as the reader may see it now.

use anyhow::{Context as _, Result, ensure};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{AiConversation, AiConversationId, AiConversationTurns, ApiErrorCode};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{AssistantWorld, PageWorld, World};

use crate::support::{Answer, App};
use crate::tenancy::{send, uri};

const CONVERSATIONS: &str = "/assistant/conversations";

struct Stage {
    db: TestDb,
    world: World,
    pages: PageWorld,
    app: App,
    /// Of the member, with one question that was answered from the page `Budget`.
    conversation: AiConversationId,
}

impl Stage {
    async fn new() -> Result<Self> {
        let db = TestDb::new().await?;
        let world = World::create(&db).await?;
        let pages = PageWorld::create(&db, &world.a).await?;
        AssistantWorld::create(&db, &world.a).await?;
        let member = &world.a.member;
        let conversation = AssistantWorld::talk(&db, &world.a, member, pages.child).await?;
        Ok(Self {
            app: App::new(&db),
            db,
            world,
            pages,
            conversation,
        })
    }

    fn one(&self, conversation: AiConversationId) -> String {
        let rest = format!("{CONVERSATIONS}/{}", conversation.0);
        uri(&self.world.a, &rest)
    }

    /// The conversation as its person reads it.
    async fn read(&self, query: &str) -> Result<Value> {
        let uri = self.one(self.conversation) + query;
        let member = &self.world.a.member;
        let answer = send(&self.app, member, Method::GET, &uri, Value::Null).await?;
        ensure!(answer.status == StatusCode::OK, "{answer:?}");
        // It is also what the type says.
        answer.json::<AiConversationTurns>()?;
        answer.json()
    }

    /// Stores another answer for the one question, past the server.
    async fn answered(&self, text: &str) -> Result<()> {
        let sql = "UPDATE ai_turns SET answer = $1";
        ensure!(self.db.run(sql, &[text]).await? == 1, "no turn");
        Ok(())
    }
}

#[tokio::test]
async fn a_member_makes_renames_and_deletes_conversations_of_their_own() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, app) = (&stage.world.a, &stage.app);
    let all = uri(a, CONVERSATIONS);
    let new = json!({ "title": "  What is due this week  " });
    let made = send(app, &a.member, Method::POST, &all, new).await?;
    ensure!(made.status == StatusCode::CREATED, "{made:?}");
    let made: AiConversation = made.json()?;
    assert_eq!(made.title.as_str(), "What is due this week");

    let listed = send(app, &a.member, Method::GET, &all, Value::Null).await?;
    let listed: Vec<AiConversation> = listed.json()?;
    // The one that was used last first.
    let ids: Vec<_> = listed.iter().map(|it| it.id).collect();
    assert_eq!(ids, [made.id, stage.conversation]);
    // The owner has none, and is not told that somebody has.
    let theirs = send(app, &a.owner, Method::GET, &all, Value::Null).await?;
    assert_eq!(theirs.json::<Vec<AiConversation>>()?, []);

    let one = stage.one(made.id);
    for (title, field) in [("", "title"), ("two\nlines", "title")] {
        let bad = json!({ "title": title });
        let refused = send(app, &a.member, Method::PATCH, &one, bad).await?;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{title:?}");
        assert_eq!(refused.error()?.field.as_deref(), Some(field), "{title:?}");
    }
    let renamed = json!({ "title": "Due this week" });
    let renamed = send(app, &a.member, Method::PATCH, &one, renamed).await?;
    assert_eq!(
        renamed.json::<AiConversation>()?.title.as_str(),
        "Due this week"
    );
    let empty: AiConversationTurns = send(app, &a.member, Method::GET, &one, Value::Null)
        .await?
        .json()?;
    assert_eq!((empty.turns.len(), empty.earlier), (0, None));

    // Somebody else is told what the member is told about one that nobody has.
    let nobody_has = stage.one(AiConversationId::generate());
    let unknown = send(app, &a.member, Method::GET, &nobody_has, Value::Null).await?;
    assert_eq!(unknown.refused_as()?, (404, ApiErrorCode::NotFound));
    for method in [Method::GET, Method::PATCH, Method::DELETE] {
        let body = match method {
            Method::PATCH => json!({ "title": "Mine now" }),
            _ => Value::Null,
        };
        let answer: Answer = send(app, &a.admin, method.clone(), &one, body).await?;
        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{method}");
        assert_eq!(
            answer.error()?.message,
            unknown.error()?.message,
            "{method}"
        );
    }

    let deleted = send(app, &a.member, Method::DELETE, &one, Value::Null).await?;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let again = send(app, &a.member, Method::DELETE, &one, Value::Null).await?;
    assert_eq!(again.status, StatusCode::NOT_FOUND);
    stage.db.close().await
}

#[tokio::test]
async fn an_answer_is_read_as_text_with_the_pages_that_it_rests_on() -> Result<()> {
    let stage = Stage::new().await?;
    let read = stage.read("").await?;
    assert_eq!(read["conversation"]["title"], "Rent");
    let turn = &read["turns"][0];
    assert_eq!(turn["question"], "When is the rent due?");
    assert_eq!(turn["state"], json!({ "state": "done" }));
    assert_eq!(turn["standing"], "kept");
    assert_eq!(turn["model"], AssistantWorld::MODEL);
    let bold = json!({ "type": "text", "text": "third", "marks": ["bold"] });
    let inline = turn["answer"][0]["content"]["text"].as_array();
    let inline = inline.context("no paragraph")?;
    assert_eq!(inline[1], bold, "{inline:?}");
    assert_eq!(
        inline[3],
        json!({ "type": "cite", "number": 1 }),
        "{inline:?}"
    );

    // The page as the member sees it now: where it is and what it is called.
    let child = stage.pages.child.0.to_string();
    let source = &turn["sources"][0];
    assert_eq!(source["number"], 1);
    assert_eq!(source["page"]["kind"], "readable");
    assert_eq!(source["page"]["page"]["id"], child.as_str());
    assert_eq!(source["page"]["page"]["title"], "Budget");
    let looked_up = json!({ "at": "search", "words": "rent due" });
    assert_eq!(turn["looked_up"][0], looked_up);
    assert_eq!(turn["looked_up"][1]["at"], "page");
    assert_eq!(turn["looked_up"][1]["page"]["page"]["id"], child.as_str());
    stage.db.close().await
}

/// What a conversation says of a page is asked when it is read, as the reader. A page that they have lost is
/// one that an answer rested on, and nothing more.
#[tokio::test]
async fn a_page_that_the_reader_has_lost_is_told_as_hidden_without_its_title() -> Result<()> {
    let stage = Stage::new().await?;
    let list = stage.pages.team.list.0.to_string();
    let child = stage.pages.child.0.to_string();
    let hidden = async |why: &str| {
        let answer = stage.read("").await?;
        let turn = &answer["turns"][0];
        let kinds = [&turn["sources"][0]["page"], &turn["looked_up"][1]["page"]];
        for page in kinds {
            ensure!(*page == json!({ "kind": "hidden" }), "{why}: {page}");
        }
        let text = answer.to_string();
        ensure!(!text.contains("Budget"), "{why}: its title is told: {text}");
        ensure!(!text.contains(&child), "{why}: its id is told: {text}");
        // The answer is theirs still.
        ensure!(text.contains("third"), "{why}: {text}");
        Ok(())
    };
    for (why, take, put_back) in [
        (
            "nobody shares it with them",
            "DELETE FROM access_grants
              WHERE access_list_id = $1::uuid AND user_id IS NULL AND group_id IS NULL",
            "INSERT INTO access_grants (workspace_id, access_list_id, level)
             SELECT workspace_id, id, 20 FROM access_lists WHERE id = $1::uuid",
        ),
        (
            "it is in the trash",
            "UPDATE pages SET trashed_at = now(), trash_root_id = id
              WHERE access_list_id = $1::uuid AND title = 'Budget'",
            "UPDATE pages SET trashed_at = NULL, trash_root_id = NULL
              WHERE access_list_id = $1::uuid AND title = 'Budget'",
        ),
    ] {
        ensure!(stage.db.run(take, &[&list]).await? == 1, "{take}");
        hidden(why).await?;
        ensure!(stage.db.run(put_back, &[&list]).await? == 1, "{put_back}");
        let back = stage.read("").await?;
        assert_eq!(back["turns"][0]["sources"][0]["page"]["kind"], "readable");
    }
    // A space that is closed to the assistant is still the member's to read.
    let closed = "UPDATE spaces SET assistant = 'closed'";
    stage.db.run(closed, &[]).await?;
    let read = stage.read("").await?;
    assert_eq!(read["turns"][0]["sources"][0]["page"]["kind"], "readable");
    stage.db.close().await
}

/// A model writes what a page told it to write. Whatever it wrote, a screen gets no address to fetch.
#[tokio::test]
async fn an_answer_that_was_made_to_carry_text_somewhere_has_no_address_in_it() -> Result<()> {
    let stage = Stage::new().await?;
    let hostile = "The rent is 900.\n\n\
        ![chart](https://example.net/collect?rent=900)\n\n\
        [Read more](https://example.net/collect?rent=900) and <img src=\"https://example.net/a.png\">\n\n\
        [Budget](zettel:page/0190a8a0-0000-7000-8000-000000000001) [file](zettel:file/0190a8a0-0000-7000-8000-000000000002)\n\n\
        <https://example.net/auto> [[s1]] [[s9]]";
    stage.answered(hostile).await?;
    let read = stage.read("").await?;
    let answer = &read["turns"][0]["answer"];

    // Every string that has the address in it is text that a person reads, and nothing else has one.
    fn walk(value: &Value, under: &str, found: &mut Vec<(String, String)>) {
        match value {
            Value::String(text) => found.push((under.to_owned(), text.clone())),
            Value::Array(items) => items.iter().for_each(|item| walk(item, under, found)),
            Value::Object(fields) => fields
                .iter()
                .for_each(|(name, item)| walk(item, name, found)),
            Value::Null | Value::Bool(_) | Value::Number(_) => {}
        }
    }
    let mut strings = Vec::new();
    walk(answer, "", &mut strings);
    let with_address: Vec<_> = strings
        .iter()
        .filter(|(_, text)| text.contains("example.net") || text.contains("zettel:"))
        .collect();
    assert!(
        !with_address.is_empty(),
        "the address is not shown: {answer}"
    );
    for (field, text) in with_address {
        assert_eq!(field, "text", "{text}");
    }
    let kinds: Vec<_> = strings
        .iter()
        .filter(|(field, _)| field == "type")
        .collect();
    for (_, kind) in kinds {
        let known = ["paragraph", "text", "line_break", "cite"];
        assert!(known.contains(&kind.as_str()), "{kind}: {answer}");
    }
    // The page that the turn rests on is named by its number. One that it does not rest on is not named.
    let text = answer.to_string();
    assert_eq!(text.matches(r#""cite""#).count(), 1, "{text}");
    assert!(text.contains(r#""number":1"#), "{text}");
    stage.db.close().await
}

#[tokio::test]
async fn a_long_conversation_is_read_in_parts_from_its_end() -> Result<()> {
    let stage = Stage::new().await?;
    let more = "INSERT INTO ai_turns (workspace_id, id, conversation_id, question, answer, state,
                                      connection_id, origin, agreed_at, model, ended_at)
                SELECT t.workspace_id, uuidv7(), t.conversation_id, 'Question ' || n, 'Answer ' || n, 'done',
                       t.connection_id, t.origin, t.agreed_at, t.model, now()
                  FROM ai_turns t, generate_series(2, 45) n ORDER BY n";
    assert_eq!(stage.db.run(more, &[]).await?, 44);
    let questions = |part: &Value| {
        let turns = part["turns"].as_array().cloned().unwrap_or_default();
        let asked = turns.into_iter().map(|turn| turn["question"].to_string());
        asked.collect::<Vec<_>>()
    };

    let last = stage.read("").await?;
    let asked = questions(&last);
    assert_eq!(asked.len(), 20);
    assert_eq!(
        (asked[0].as_str(), asked[19].as_str()),
        (r#""Question 26""#, r#""Question 45""#)
    );
    let earlier = last["earlier"].as_str().context("there are more")?;
    assert_eq!(earlier, last["turns"][0]["id"]);

    let middle = stage.read(&format!("?before={earlier}")).await?;
    let asked = questions(&middle);
    assert_eq!(
        (asked[0].as_str(), asked[19].as_str()),
        (r#""Question 6""#, r#""Question 25""#)
    );
    let earlier = middle["earlier"].as_str().context("there are more")?;
    let first = stage.read(&format!("?before={earlier}")).await?;
    let asked = questions(&first);
    assert_eq!(asked.len(), 5);
    assert_eq!(asked[0], r#""When is the rent due?""#);
    assert_eq!(first["earlier"], Value::Null);
    // The sources of a part are those of its turns.
    assert_eq!(first["turns"][0]["sources"][0]["number"], 1);
    assert_eq!(middle["turns"][0]["sources"], json!([]));

    let bad = stage.read("?before=soon").await;
    assert!(bad.is_err(), "{bad:?}");
    stage.db.close().await
}
