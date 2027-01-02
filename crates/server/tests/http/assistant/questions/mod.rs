//! A question to the assistant from the moment it is asked to its end, over HTTP and with a made-up provider: what
//! goes to that provider and when, what comes back, and that each question ends once and says how.

mod cut;
mod databases;
mod ends;
mod large;
mod links;
mod meaning;
mod nobody;
mod provider;
mod reads;
mod spent;
mod unasked;

use anyhow::{Context as _, Result, ensure};
use axum::http::Method;
use serde_json::{Value, json};
use zettel_ai_mock::{MockModels, Step};
use zettel_api::{
    AiConversation, AiConversationId, AiRevision, AiTurnId, AiTurnNow, AiTurnState, PageId,
    SearchResponse,
};
use zettel_test_support::fixtures::{Actor, AssistantWorld, PageWorld, World};
use zettel_test_support::{TestDb, until};

use crate::support::{Answer, App};
use crate::tenancy::{send, uri};

/// What the page `root` says, which every member reads.
const RENT: &str = "The rent is due on the third of each month.";

/// A server with rooms and a search index, in whose first workspace the member has the assistant. The provider is a
/// made-up one that asks for no key.
pub(super) struct Stage {
    pub(super) db: TestDb,
    pub(super) world: World,
    pub(super) pages: PageWorld,
    pub(super) app: App,
    pub(super) provider: MockModels,
    conversation: AiConversationId,
}

impl Stage {
    pub(super) async fn new() -> Result<Self> {
        let db = TestDb::new().await?;
        let world = World::create(&db).await?;
        let pages = PageWorld::create(&db, &world.a).await?;
        let assistant = AssistantWorld::create(&db, &world.a).await?;
        AssistantWorld::open(&db, pages.team.id).await?;
        assistant.agree(&db, &world.a, &world.a.member).await?;
        let provider = MockModels::start_without_a_key().await?;
        for sql in [
            "UPDATE ai_connections SET origin = $1, address = $1 || '/v1'",
            "UPDATE ai_agreements SET origin = $1",
        ] {
            db.run(sql, &[&provider.origin()]).await?;
        }
        let app = App::with_rooms(&db).await?;
        let mut stage = Self {
            conversation: AiConversationId::generate(),
            db,
            world,
            pages,
            app,
            provider,
        };
        stage.conversation = stage.talk(&stage.world.a.member).await?;
        stage.write(stage.pages.root, RENT).await?;
        stage.until_found("rent", stage.pages.root).await?;
        Ok(stage)
    }

    /// Whether the provider speaks the Messages API or chat completions.
    pub(super) async fn speaks(&self, provider: &str) -> Result<()> {
        let sql = "UPDATE ai_connections SET provider = $1";
        ensure!(self.db.run(sql, &[provider]).await? == 1, "no connection");
        Ok(())
    }

    pub(super) fn uri(&self, rest: &str) -> String {
        uri(&self.world.a, rest)
    }

    pub(super) async fn as_member(
        &self,
        method: Method,
        rest: &str,
        body: Value,
    ) -> Result<Answer> {
        let member = &self.world.a.member;
        send(&self.app, member, method, &self.uri(rest), body).await
    }

    async fn talk(&self, actor: &Actor) -> Result<AiConversationId> {
        let (uri, new) = (
            self.uri("/assistant/conversations"),
            json!({ "title": "Rent" }),
        );
        let begun = send(&self.app, actor, Method::POST, &uri, new);
        Ok(begun.await?.json::<AiConversation>()?.id)
    }

    /// Makes this all that the page says.
    async fn write(&self, page: PageId, markdown: &str) -> Result<()> {
        let rest = format!("/pages/{}/markdown", page.0);
        let body = json!({ "mode": "append", "markdown": markdown });
        let written = self.as_member(Method::PUT, &rest, body).await?;
        ensure!(written.status.is_success(), "{written:?}");
        Ok(())
    }

    async fn until_found(&self, words: &str, page: PageId) -> Result<()> {
        until("the page is found", async || {
            let asked = json!({ "text": words });
            let found = self.as_member(Method::POST, "/search", asked).await?;
            let found: SearchResponse = found.json()?;
            Ok(found
                .items
                .iter()
                .any(|hit| hit.id == page && hit.snippet.is_some()))
        })
        .await
    }

    async fn until_found_by_title(&self, title: &str) -> Result<()> {
        until("the page is found by its title", async || {
            let asked = json!({ "text": title });
            let found = self.as_member(Method::POST, "/search", asked).await?;
            let found: SearchResponse = found.json()?;
            Ok(found.items.iter().any(|hit| hit.title.as_str() == title))
        })
        .await
    }

    pub(super) fn turns(&self) -> String {
        format!("/assistant/conversations/{}/turns", self.conversation.0)
    }

    async fn ask(&self, body: Value) -> Result<Answer> {
        self.as_member(Method::POST, &self.turns(), body).await
    }

    /// Asks, and is told that it is being answered.
    async fn begin(&self, question: &str) -> Result<AiTurnId> {
        let begun = self.ask(json!({ "question": question })).await?;
        ensure!(begun.status == 202, "{begun:?}");
        let begun: AiTurnNow = begun.json()?;
        ensure!(begun.turn.state == AiTurnState::Running, "{begun:?}");
        Ok(begun.turn.id)
    }

    /// The question as it is, once there is something else than in the state `seen`.
    async fn read(&self, turn: AiTurnId, seen: Option<AiRevision>) -> Result<AiTurnNow> {
        let seen = seen.map_or_else(String::new, |seen| format!("?seen={}", seen.get()));
        let rest = format!("{}/{}{seen}", self.turns(), turn.0);
        self.as_member(Method::GET, &rest, Value::Null)
            .await?
            .json()
    }

    /// Reads along to the end. Every state on the way is one of a question that is running.
    async fn follow(&self, turn: AiTurnId) -> Result<AiTurnNow> {
        let mut now = self.read(turn, None).await?;
        while now.turn.state == AiTurnState::Running {
            now = self.read(turn, Some(now.revision)).await?;
        }
        Ok(now)
    }

    async fn answered(&self, question: &str) -> Result<AiTurnNow> {
        self.follow(self.begin(question).await?).await
    }

    /// The questions that the provider was asked, each with all that came with it, as text.
    pub(super) fn sent(&self) -> Vec<String> {
        let got = self.provider.got().into_iter();
        got.map(|got| got.body.to_string()).collect()
    }

    /// Waits until the provider has a question before it that it does not answer.
    async fn until_held(&self) -> Result<()> {
        until("the provider is asked", async || {
            Ok(self.provider.held() == 1)
        })
        .await
    }

    /// Nothing is left behind that says a question is running.
    pub(super) async fn close(self) -> Result<()> {
        let running = "SELECT id::text FROM ai_turns WHERE state = 'running'";
        let running = self.db.texts(running, &[]).await?;
        ensure!(running.is_empty(), "these never ended: {running:?}");
        self.app.stop().await;
        self.db.close().await
    }
}

/// All that a person reads of an answer, with a page as its number.
fn words(now: &AiTurnNow) -> Result<String> {
    fn add(value: &Value, text: &mut String) {
        if value["type"] == "cite" {
            *text += &format!("[{}]", value["number"]);
        }
        if let Some(words) = value["text"].as_str() {
            *text += words;
        }
        let fields = value.as_object().into_iter().flat_map(|it| it.values());
        let items = value.as_array().into_iter().flatten();
        fields.chain(items).for_each(|inside| add(inside, text));
    }
    let mut text = String::new();
    add(&serde_json::to_value(&now.turn.answer)?, &mut text);
    Ok(text)
}

fn call(name: &str, input: Value) -> Step {
    Step::Call {
        name: name.to_owned(),
        input,
    }
}

fn say(text: &str) -> Step {
    Step::Say(text.to_owned())
}

fn one<T>(mut items: Vec<T>) -> Result<T> {
    ensure!(items.len() == 1, "{} and not one", items.len());
    items.pop().context("none")
}
