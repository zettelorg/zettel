//! What a member has asked the assistant, as they read it afterwards: only they do, an answer is text without
//! an address in it, and a page that it rests on is told as the reader may see it now.

use anyhow::{Context as _, Result, ensure};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{
    AiConversation, AiConversationId, AiConversationTurns, ApiErrorCode, WIRE_LIMITS,
};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{AssistantWorld, PageWorld, Tree, World};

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

    // The page as the member sees it now: which it is and what it is called.
    let child = stage.pages.child.0.to_string();
    let page = json!({ "kind": "readable", "id": child, "title": "Budget", "icon": null });
    let source = json!({ "number": 1, "page": page, "from_earlier": false });
    assert_eq!(turn["sources"], json!([source]));
    let looked_up = json!({ "at": "search", "words": "rent due" });
    assert_eq!(turn["looked_up"][0], looked_up);
    assert_eq!(turn["looked_up"][1], json!({ "at": "page", "page": page }));

    // An answer that was written with this one before it rests on the page as well, and says so.
    let next = "WITH next AS (
                  INSERT INTO ai_turns (workspace_id, id, conversation_id, question, answer, state,
                                        connection_id, origin, agreed_at, model, ended_at)
                  SELECT t.workspace_id, uuidv7(), t.conversation_id, 'Shorter', 'The third [[s1]].', 'done',
                         t.connection_id, t.origin, t.agreed_at, t.model, now()
                    FROM ai_turns t RETURNING workspace_id, conversation_id, id
                ) INSERT INTO ai_sources (workspace_id, conversation_id, turn_id, page_id, number, from_before)
                  SELECT next.workspace_id, next.conversation_id, next.id, s.page_id, s.number, TRUE
                    FROM next, ai_sources s";
    assert_eq!(stage.db.run(next, &[]).await?, 1);
    let read = stage.read("").await?;
    let shorter = &read["turns"][1];
    let source = json!({ "number": 1, "page": page, "from_earlier": true });
    assert_eq!(shorter["sources"], json!([source]));
    let cite = json!({ "type": "cite", "number": 1 });
    assert_eq!(shorter["answer"][0]["content"]["text"][1], cite);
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

    let uri = stage.one(stage.conversation) + "?before=soon";
    let member = &stage.world.a.member;
    let bad = send(&stage.app, member, Method::GET, &uri, Value::Null).await?;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST, "{bad:?}");
    stage.db.close().await
}

/// More questions of the one conversation, each with an answer of `chars` characters: `Question 2` and so on.
const MORE: &str = "INSERT INTO ai_turns (workspace_id, id, conversation_id, question, answer, state,
                                          connection_id, origin, agreed_at, model, ended_at)
                    SELECT t.workspace_id, uuidv7(), t.conversation_id, 'Question ' || n,
                           repeat('x', $2::int), 'done', t.connection_id, t.origin, t.agreed_at, t.model, now()
                      FROM ai_turns t, generate_series(2, $1::int) n
                     WHERE t.question = 'When is the rent due?' ORDER BY n";

/// The first and the last question of a part, and where the one before it ends.
fn ends(part: &Value) -> Result<(String, String, Option<String>)> {
    let turns = part["turns"].as_array().context("no turns")?;
    let asked = |turn: Option<&Value>| {
        let question = turn.and_then(|turn| turn["question"].as_str());
        question.map(str::to_owned).context("no question")
    };
    let earlier = part["earlier"].as_str().map(str::to_owned);
    Ok((asked(turns.first())?, asked(turns.last())?, earlier))
}

/// A part has as many questions as weigh no more than it may: an answer by its characters, and whatever it
/// names by what a page takes at most.
#[tokio::test]
async fn a_part_of_a_conversation_is_no_longer_than_it_may_weigh() -> Result<()> {
    let stage = Stage::new().await?;
    let part = WIRE_LIMITS.assistant_part_chars;
    let (turns, each) = (
        WIRE_LIMITS.assistant_part_turns,
        part / WIRE_LIMITS.assistant_part_turns,
    );
    let more = (turns + 6).to_string();
    stage.db.run(MORE, &[&more, &each.to_string()]).await?;
    // As many as a part has at most, which together weigh exactly what it may.
    let (first, last, _) = ends(&stage.read("").await?)?;
    assert_eq!(
        (first.as_str(), last.as_str()),
        ("Question 7", "Question 26")
    );

    // One character more, and the oldest of them waits for the next part.
    let longer = "UPDATE ai_turns SET answer = answer || 'x' WHERE question = 'Question 26'";
    stage.db.run(longer, &[]).await?;
    let (first, _, earlier) = ends(&stage.read("").await?)?;
    assert_eq!(first, "Question 8");
    let earlier = earlier.context("there are more")?;
    let (first, last, earlier) = ends(&stage.read(&format!("?before={earlier}")).await?)?;
    assert_eq!(
        (first.as_str(), last.as_str()),
        ("When is the rent due?", "Question 7")
    );
    assert_eq!(earlier, None);

    // A question that names many pages is as heavy as a long answer. The last one comes whatever it weighs.
    let heavy = "WITH heavy AS (
                   INSERT INTO ai_turns (workspace_id, id, conversation_id, question, answer, state,
                                         connection_id, origin, agreed_at, model, ended_at)
                   SELECT t.workspace_id, uuidv7(), t.conversation_id, 'Everything', 'Here.', 'done',
                          t.connection_id, t.origin, t.agreed_at, t.model, now()
                     FROM ai_turns t WHERE t.question = 'Question 2'
                   RETURNING workspace_id, conversation_id, id
                 ) INSERT INTO ai_sources (workspace_id, conversation_id, turn_id, page_id, number)
                   SELECT heavy.workspace_id, heavy.conversation_id, heavy.id, uuidv7(), n
                     FROM heavy, generate_series(1, 300) n";
    assert_eq!(stage.db.run(heavy, &[]).await?, 300);
    let last = stage.read("").await?;
    let (first, _, earlier) = ends(&last)?;
    assert_eq!(
        (first.as_str(), last["turns"].as_array().map(Vec::len)),
        ("Everything", Some(1))
    );
    let earlier = earlier.context("there are more")?;
    let (_, last, _) = ends(&stage.read(&format!("?before={earlier}")).await?)?;
    assert_eq!(last, "Question 26");
    stage.db.close().await
}

/// The most that one answer of the server about a conversation takes, in bytes. An answer of the assistant is
/// sent as blocks, which take more than its text: a letter with a mark of its own is a piece by itself.
const LARGEST_PART: usize = 8 << 20;

/// The longest answer that is stored, written so that it takes the most on its way, which names as many pages
/// as a question can, each with the longest title.
#[tokio::test]
async fn the_largest_part_of_a_conversation_is_as_large_as_it_is_said_to_be() -> Result<()> {
    let stage = Stage::new().await?;
    let tree = Tree::new(&stage.db, &stage.world.a);
    tree.many(stage.pages.root, 600).await?;
    for emptied in ["DELETE FROM ai_sources", "DELETE FROM ai_lookups"] {
        stage.db.run(emptied, &[]).await?;
    }
    // The model was given 300 of them, and the turn has 300 from the answers before it. It read 200.
    let named = "WITH many AS (
                   SELECT p.workspace_id, p.id, row_number() OVER (ORDER BY p.id) AS n
                     FROM pages p WHERE p.title LIKE 'Page %'
                 ), read AS (
                   INSERT INTO ai_lookups (workspace_id, turn_id, step, kind, page_id)
                   SELECT many.workspace_id, t.id, many.n, 'page', many.id FROM many, ai_turns t WHERE many.n <= 200
                 ) INSERT INTO ai_sources (workspace_id, conversation_id, turn_id, page_id, number,
                                           from_before, numbered)
                   SELECT many.workspace_id, t.conversation_id, t.id, many.id, many.n, many.n > 300,
                          many.n <= 300
                     FROM many, ai_turns t";
    assert_eq!(stage.db.run(named, &[]).await?, 600);
    // The longest title and the longest icon, of characters that take four bytes each.
    let long = "UPDATE pages SET title = repeat('𝄞', 500), icon = repeat('𝄞', 16)
                 WHERE title LIKE 'Page %'";
    assert_eq!(stage.db.run(long, &[]).await?, 600);
    // It names each page that it has from before, and every letter after that has a mark of its own.
    let cites: String = (301..=600).map(|n| format!("[[s{n}]] ")).collect();
    let most = WIRE_LIMITS.assistant_answer_chars;
    let marked = "*a* ".repeat((most - cites.chars().count()) / 4);
    let answer = format!("{cites}{marked}");
    ensure!(most - answer.chars().count() < 4, "it is not the longest");
    stage.answered(&answer).await?;

    let uri = stage.one(stage.conversation);
    let member = &stage.world.a.member;
    let read = send(&stage.app, member, Method::GET, &uri, Value::Null).await?;
    ensure!(read.status == StatusCode::OK, "{}", read.status);
    let size = read.body.len();
    let turns: AiConversationTurns = read.json()?;
    let turn = turns.turns.first().context("no turn")?;
    assert_eq!((turn.sources.len(), turn.looked_up.len()), (600, 200));
    let text = String::from_utf8_lossy(&read.body);
    assert_eq!(text.matches(r#""type":"cite""#).count(), 300);
    assert_eq!(text.matches(r#""kind":"readable""#).count(), 800);
    assert!(
        (LARGEST_PART / 2..=LARGEST_PART).contains(&size),
        "one part takes {size} bytes"
    );
    stage.db.close().await
}
