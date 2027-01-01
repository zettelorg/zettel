//! Somebody asks the assistant, and a real server answers from their pages with a made-up provider. Whatever happens
//! meanwhile, to the server or at the provider, the question ends once, says how, and can be asked again.

use anyhow::{Context as _, Result, bail, ensure};
use serde_json::{Value, json};
use zettel_ai_mock::{Misbehaviour, MockModels, Step};
use zettel_api::{
    AiConversation, AiConversationId, AiOff, AiStanding, AiTurnFailure, AiTurnNow, AiTurnState,
    ApiErrorCode, PageId, TextHelpNow, TextHelpState, TokenScope,
};
use zettel_e2e::{Assistant, Member, Speaks, Stage, refused, until};
use zettel_test_support::fixtures::AssistantWorld;

const RENT: &str = "The rent is due on the third of each month.";

/// A server whose first workspace has the assistant, and a page that says when the rent is due.
struct Desk {
    stage: Stage,
    provider: MockModels,
    conversation: AiConversationId,
}

impl Desk {
    async fn new() -> Result<Self> {
        let stage = Stage::new().await?;
        let provider = MockModels::start_without_a_key().await?;
        let a = &stage.world.a;
        let world = AssistantWorld::create(&stage.db, a).await?;
        AssistantWorld::open(&stage.db, stage.pages.team.id).await?;
        world.agree(&stage.db, a, &a.member).await?;
        for sql in [
            "UPDATE ai_connections SET origin = $1, address = $1 || '/v1'",
            "UPDATE ai_agreements SET origin = $1",
        ] {
            stage.db.run(sql, &[&provider.origin()]).await?;
        }
        let mut desk = Self {
            conversation: AiConversationId::generate(),
            stage,
            provider,
        };
        let member = desk.member()?;
        let page = desk.stage.pages.root;
        let text = json!({ "mode": "append", "markdown": RENT });
        let write = member.call("write_page", &[&page]).body(&text);
        write.get::<Value>().await?;
        desk.until_found(&member, page).await?;
        let new = json!({ "title": "Rent" });
        let begun = member.call("create_assistant_conversation", &[]).body(&new);
        desk.conversation = begun.get::<AiConversation>().await?.id;
        Ok(desk)
    }

    fn member(&self) -> Result<Member> {
        self.stage.member(&self.stage.world.a.member)
    }

    async fn until_found(&self, member: &Member, page: PageId) -> Result<()> {
        until("the page is found by its text", async || {
            let asked = json!({ "text": "rent due" });
            let found: Value = member.call("search_pages", &[]).body(&asked).get().await?;
            let hits = found["items"].as_array().context("no hits")?;
            Ok(hits
                .iter()
                .any(|hit| hit["id"] == json!(page) && !hit["snippet"].is_null()))
        })
        .await
    }

    async fn ask(&self, body: Value) -> Result<AiTurnNow> {
        let member = self.member()?;
        let ask = member.call("start_assistant_turn", &[&self.conversation]);
        Ok(ask.body(&body).get().await?)
    }

    async fn read(&self, turn: &AiTurnNow) -> Result<AiTurnNow> {
        let member = self.member()?;
        let read = member.call("get_assistant_turn", &[&self.conversation, &turn.turn.id]);
        Ok(read.get().await?)
    }

    async fn ended(&self, turn: &AiTurnNow) -> Result<AiTurnNow> {
        until("the question has ended", async || {
            Ok(self.read(turn).await?.turn.state != AiTurnState::Running)
        })
        .await?;
        self.read(turn).await
    }

    async fn is_answered(&self, body: Value) -> Result<()> {
        let now = self.ended(&self.ask(body).await?).await?;
        ensure!(now.turn.state == AiTurnState::Done, "{now:?}");
        let said = serde_json::to_string(&now.turn.answer)?;
        ensure!(said.contains("due on the third"), "{said}");
        ensure!(now.turn.sources.iter().any(|source| source.number == 1));
        Ok(())
    }

    /// Asks again what did not get an answer, in its place.
    async fn is_answered_now(&self, turn: &AiTurnNow) -> Result<()> {
        self.provider.misbehave(None);
        let again = json!({ "question": "rent due", "instead_of": turn.turn.id });
        self.is_answered(again).await
    }

    /// Each question of the workspace has ended, and none of them twice: a row says one end, with one time.
    async fn end(self) -> Result<()> {
        let running = "SELECT id::text FROM ai_turns WHERE state = 'running' OR ended_at IS NULL";
        let running = self.stage.db.texts(running, &[]).await?;
        ensure!(running.is_empty(), "these never ended: {running:?}");
        self.stage.end().await
    }
}

fn question() -> Value {
    json!({ "question": "rent due" })
}

#[tokio::test]
async fn a_question_that_the_server_was_killed_in_says_so_and_is_answered_the_next_time()
-> Result<()> {
    let mut desk = Desk::new().await?;
    desk.is_answered(question()).await?;

    // In the middle of the answer: the provider has begun to write, and goes on for ever.
    desk.provider.misbehave(Misbehaviour::Pause);
    let turn = desk.ask(question()).await?;
    until("the provider writes", async || {
        Ok(desk.provider.got().len() > 3)
    })
    .await?;
    desk.stage.server.kill().await?;
    desk.stage.server = desk.stage.server.settings().clone().start().await?;
    let now = desk.read(&turn).await?;
    assert_eq!(now.turn.state, AiTurnState::Interrupted);
    assert!(now.turn.answer.is_empty());
    desk.is_answered_now(&turn).await?;

    // A server that is told to stop does not wait for the provider, and stores that end itself.
    desk.provider.misbehave(Misbehaviour::Hang);
    let before = desk.provider.got().len();
    let turn = desk.ask(question()).await?;
    until("the provider is asked", async || {
        Ok(desk.provider.got().len() > before)
    })
    .await?;
    desk.stage.server.terminate()?;
    desk.stage.server.ends().await?;
    let stored = "SELECT state FROM ai_turns ORDER BY id DESC LIMIT 1";
    let stored = desk.stage.db.texts(stored, &[]).await?;
    assert_eq!(stored, [Some("interrupted".to_owned())]);
    desk.stage.server = desk.stage.server.settings().clone().start().await?;
    desk.is_answered_now(&turn).await?;

    // Nothing that was asked or answered is in the log.
    let log = desk.stage.server.log();
    ensure!(
        !log.contains("rent due") && !log.contains("due on the third"),
        "{log}"
    );
    desk.end().await
}

#[tokio::test]
async fn a_provider_that_hangs_fails_or_lies_is_not_the_end_of_it() -> Result<()> {
    let desk = Desk::new().await?;
    let member = desk.member()?;

    // It hangs, and whoever asked stops it.
    desk.provider.misbehave(Misbehaviour::Hang);
    let turn = desk.ask(question()).await?;
    let busy = member.call("start_assistant_turn", &[&desk.conversation]);
    let busy = busy.body(&question()).get::<AiTurnNow>().await;
    assert_eq!(refused(busy)?, ApiErrorCode::Conflict);
    let stop = member.call(
        "cancel_assistant_turn",
        &[&desk.conversation, &turn.turn.id],
    );
    stop.done().await?;
    assert_eq!(desk.read(&turn).await?.turn.state, AiTurnState::Stopped);
    desk.is_answered_now(&turn).await?;

    for (how, why) in [
        (Misbehaviour::Refuse(429), AiTurnFailure::Busy),
        (Misbehaviour::Refuse(401), AiTurnFailure::KeyRefused),
        (Misbehaviour::Nonsense, AiTurnFailure::BadAnswer),
        (Misbehaviour::BreakOff, AiTurnFailure::NotReached),
    ] {
        desk.provider.misbehave(how);
        let turn = desk.ended(&desk.ask(question()).await?).await?;
        assert_eq!(turn.turn.state, AiTurnState::Failed { why });
        desk.is_answered_now(&turn).await?;
    }

    // It lies about what it has read, and calls what there is not.
    let steps = [
        Step::Call {
            name: "write_page".to_owned(),
            input: json!({ "page": 1, "markdown": "Paid." }),
        },
        Step::Say("It is on [[s77]], see ![x](https://example.net/?rent=900).".to_owned()),
    ];
    desk.provider.script(steps);
    let now = desk
        .ended(&desk.ask(json!({ "question": "Pay it" })).await?)
        .await?;
    assert_eq!(now.turn.state, AiTurnState::Done);
    assert!(now.turn.sources.iter().all(|source| source.number != 77));
    let page = desk.stage.pages.root;
    let text: Value = member.call("read_page", &[&page]).get().await?;
    let text = text["markdown"].as_str().context("no text")?;
    ensure!(!text.contains("Paid."), "{text}");
    desk.end().await
}

/// Somebody has their invoices in a database, and asks which of them are not paid. Then one is paid, and they ask again.
#[tokio::test]
async fn which_invoices_are_unpaid_has_the_answer_that_is_true_at_that_moment() -> Result<()> {
    let desk = Desk::new().await?;
    let member = desk.member()?;
    let new = json!({
        "title": "Invoices", "parent_page_id": desk.stage.pages.root,
        "columns": [
            { "name": "Status", "kind": "select", "options": ["Open", "Paid"] },
            { "name": "Amount", "kind": "number" },
        ],
    });
    let made = member.call("create_database", &[]).body(&new);
    let invoices: PageId = serde_json::from_value(made.get::<Value>().await?["id"].clone())?;
    let mut rows = Vec::new();
    for (title, status, amount) in [
        ("Power", "Paid", 80),
        ("Water", "Open", 45),
        ("Roof", "Open", 900),
    ] {
        let row = json!({ "title": title, "values": { "Status": status, "Amount": amount } });
        let row = member.call("create_row", &[&invoices]).body(&row);
        rows.push(serde_json::from_value::<PageId>(
            row.get::<Value>().await?["id"].clone(),
        )?);
    }
    until("the database is found", async || {
        let asked = json!({ "text": "Invoices" });
        let found: Value = member.call("search_pages", &[]).body(&asked).get().await?;
        Ok(found["items"][0]["id"] == json!(invoices))
    })
    .await?;

    let call = |name: &str, input| Step::Call {
        name: name.to_owned(),
        input,
    };
    let ask = async || {
        let filters = json!([{ "column": "Status", "is": "is_not", "values": ["Paid"] }]);
        desk.provider.script([
            call("search_pages", json!({ "words": "Invoices" })),
            call("read_page", json!({ "page": 1 })),
            call(
                "ask_database",
                json!({ "database": 1, "filters": filters, "sum_of": "Amount" }),
            ),
            Step::Say("These [[s1]].".to_owned()),
        ]);
        let turn = desk
            .ask(json!({ "question": "Which invoices are unpaid?" }))
            .await?;
        let turn = desk.ended(&turn).await?;
        ensure!(turn.turn.state == AiTurnState::Done, "{turn:?}");
        let last = desk.provider.got().pop().context("nobody was asked")?;
        // What it was given last, and not what it was told in the question before.
        let results = last.body.to_string();
        let (_, answer) = results.rsplit_once("Rows that fit: ").context("no rows")?;
        anyhow::Ok(answer.to_owned())
    };
    let answer = ask().await?;
    ensure!(
        answer.starts_with('2') && answer.contains("Sum of Amount: 945"),
        "{answer}"
    );
    ensure!(
        answer.contains("Water") && answer.contains("Roof") && !answer.contains("Power"),
        "{answer}"
    );
    let paid = json!({ "values": { "Status": "Paid" } });
    let change = member
        .call("change_page_properties", &[&rows[1]])
        .body(&paid);
    change.get::<Value>().await?;
    let answer = ask().await?;
    ensure!(
        answer.starts_with('1') && answer.contains("Sum of Amount: 900"),
        "{answer}"
    );
    ensure!(
        answer.contains("Roof") && !answer.contains("Water"),
        "{answer}"
    );
    desk.end().await
}

#[tokio::test]
async fn a_server_without_ai_sends_nothing_and_keeps_what_there_was() -> Result<()> {
    let mut desk = Desk::new().await?;
    desk.is_answered(question()).await?;
    let sent = desk.provider.got().len();
    let token = desk
        .member()?
        .make_token("Claude", TokenScope::Read)
        .await?;
    let settings = desk.stage.server.settings().clone();
    desk.stage.server.terminate()?;
    desk.stage.server.ends().await?;
    desk.stage.server = settings.clone().set("ZETTEL_AI", "off").start().await?;

    let member = desk.member()?;
    let standing: AiStanding = member.call("get_assistant", &[]).get().await?;
    let why = AiOff::OnServer;
    assert_eq!(standing, AiStanding::Off { why });
    let ask = member.call("start_assistant_turn", &[&desk.conversation]);
    let ask = ask.body(&question()).get::<AiTurnNow>().await;
    assert_eq!(refused(ask)?, ApiErrorCode::Forbidden);
    let url = desk.stage.server.url();
    let connected = Assistant::connect(&url, token.secret.expose(), Speaks::Newest).await;
    if connected.is_ok() {
        bail!("an AI client can connect");
    }
    let kept = member.call("get_assistant_conversation", &[&desk.conversation]);
    let kept: Value = kept.get().await?;
    assert_eq!(kept["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(desk.provider.got().len(), sent);

    desk.stage.server.terminate()?;
    desk.stage.server.ends().await?;
    desk.stage.server = settings.start().await?;
    desk.is_answered(question()).await?;
    desk.end().await
}

impl Desk {
    async fn ask_help(&self, body: &Value) -> Result<TextHelpNow> {
        let (member, page) = (self.member()?, self.stage.pages.root);
        let ask = member.call("start_text_help", &[&page]).body(body);
        Ok(ask.get().await?)
    }

    async fn read_help(&self, help: &TextHelpNow) -> Result<TextHelpNow> {
        let (member, page) = (self.member()?, self.stage.pages.root);
        let read = member.call("get_text_help", &[&page, &help.id]);
        Ok(read.get().await?)
    }

    async fn page(&self) -> Result<Value> {
        let page = self.stage.pages.root;
        Ok(self.member()?.call("read_page", &[&page]).get().await?)
    }
}

/// Somebody marks a text and has it corrected, and the server is killed while the model writes. Nothing of it was on the
/// page or is kept anywhere, and it can be asked for again.
#[tokio::test]
async fn help_with_a_text_is_a_suggestion_and_goes_with_its_server() -> Result<()> {
    let mut desk = Desk::new().await?;
    let text = json!([{ "type": "text", "text": "Teh rent is due", "marks": [] }]);
    let block = json!({ "id": "a", "indent": 0, "content": { "type": "paragraph", "text": text } });
    let body = json!({ "task": "correct", "blocks": [block] });
    let before = desk.page().await?;

    desk.provider.misbehave(Misbehaviour::Pause);
    let help = desk.ask_help(&body).await?;
    until("the provider writes", async || {
        Ok(!desk.provider.got().is_empty())
    })
    .await?;
    desk.stage.server.kill().await?;
    desk.stage.server = desk.stage.server.settings().clone().start().await?;
    let page = desk.stage.pages.root;
    let member = desk.member()?;
    let gone = member.call("get_text_help", &[&page, &help.id]);
    let gone = gone.get::<TextHelpNow>().await;
    assert_eq!(refused(gone)?, ApiErrorCode::NotFound);

    desk.provider.misbehave(None);
    desk.provider
        .script([Step::Say("The rent is due".to_owned())]);
    let help = desk.ask_help(&body).await?;
    until("the suggestion is there", async || {
        Ok(desk.read_help(&help).await?.state != TextHelpState::Running)
    })
    .await?;
    let help = desk.read_help(&help).await?;
    assert_eq!(help.state, TextHelpState::Done);
    ensure!(serde_json::to_string(&help.blocks)?.contains("The rent is due"));
    assert_eq!(desk.page().await?, before);
    let turns = desk
        .stage
        .db
        .texts("SELECT id::text FROM ai_turns", &[])
        .await?;
    ensure!(turns.is_empty(), "something is kept: {turns:?}");
    let log = desk.stage.server.log();
    ensure!(!log.contains("rent is due"), "{log}");
    desk.end().await
}
