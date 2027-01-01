//! Searching over HTTP: what is found, what an answer says, and what it never says.

mod access;
mod answers;
mod freshness;
mod index;
mod places;
mod similar;
mod theirs;

use std::time::Duration;

use anyhow::Result;
use axum::http::Method;
use serde_json::{Value, json};
use zettel_api::{PageId, ParentRef, SearchHit, SearchResponse};
use zettel_test_support::fixtures::{Actor, Bodies, PageWorld, Tree, World, paragraph};
use zettel_test_support::{Seen, TestDb, until_within};

use crate::support::{Answer, App};
use crate::tenancy::{send, uri, world};

/// Two workspaces, pages in the first, and a server.
struct Library {
    db: TestDb,
    world: World,
    app: App,
    pages: PageWorld,
}

impl Library {
    async fn new() -> Result<Self> {
        let (db, world, app) = world().await?;
        let pages = PageWorld::create(&db, &world.a).await?;
        Ok(Self {
            db,
            world,
            app,
            pages,
        })
    }

    fn member(&self) -> &Actor {
        &self.world.a.member
    }

    /// A page with some lines on it, by the owner, as if it had been there before the server started.
    async fn page(&self, parent: ParentRef, title: &str, lines: &[&str]) -> Result<PageId> {
        let page = Tree::new(&self.db, &self.world.a)
            .page(parent, title)
            .await?;
        self.write(page, lines).await?;
        Ok(page)
    }

    async fn write(&self, page: PageId, lines: &[&str]) -> Result<()> {
        if !lines.is_empty() {
            let blocks: Vec<_> = lines.iter().map(|line| paragraph(line)).collect();
            let bodies = Bodies::new(&self.db, &self.world.a).await?;
            bodies.write(page, &blocks).await?;
        }
        Ok(())
    }

    async fn ask(&self, who: &Actor, search: &Value) -> Result<Answer> {
        let at = uri(&self.world.a, "/search");
        send(&self.app, who, Method::POST, &at, search.clone()).await
    }

    async fn search(&self, who: &Actor, search: &Value) -> Result<SearchResponse> {
        self.ask(who, search).await?.json()
    }

    /// The titles of what somebody finds, in order.
    async fn titles(&self, who: &Actor, search: &Value) -> Result<Vec<String>> {
        Ok(titles(&self.search(who, search).await?))
    }

    /// Something that a member does with the workspace.
    async fn act(&self, who: &Actor, method: Method, rest: &str, body: Value) -> Result<Answer> {
        let answer = send(&self.app, who, method, &uri(&self.world.a, rest), body).await?;
        assert!(answer.status.is_success(), "{answer:?}");
        Ok(answer)
    }

    /// Asks again and again, until the answer is as wanted.
    async fn until(
        &self,
        who: &Actor,
        search: &Value,
        is_there: impl Fn(&SearchResponse) -> bool,
    ) -> Result<SearchResponse> {
        // An index that is made beside many other tests can take a minute. The test runner has the last word on time.
        let (limit, pause) = (Duration::from_secs(150), Duration::from_millis(25));
        until_within("the answer is as wanted", limit, pause, async || {
            let answer = self.search(who, search).await?;
            Ok(if is_there(&answer) {
                Seen::Yes(answer)
            } else {
                Seen::NotYet(format!("{answer:?}"))
            })
        })
        .await
    }

    /// What the server does by itself a little later, for what very many pages have.
    async fn read_again(&self) -> Result<()> {
        while self.app.database().read_again_step().await? {}
        Ok(())
    }

    async fn close(self) -> Result<()> {
        self.app.stop().await;
        self.db.close().await
    }
}

fn titles(answer: &SearchResponse) -> Vec<String> {
    let title = |hit: &SearchHit| hit.title.as_str().to_owned();
    answer.items.iter().map(title).collect()
}

fn query(text: &str) -> Value {
    json!({ "text": text, "typing": "in_progress", "sort": "best" })
}

/// `search` with these fields instead.
fn with(mut search: Value, fields: &Value) -> Value {
    if let (Some(search), Some(fields)) = (search.as_object_mut(), fields.as_object()) {
        search.extend(fields.clone());
    }
    search
}

/// The same with what narrows it.
fn filtered(text: &str, filters: &Value) -> Value {
    with(query(text), filters)
}

/// What is marked in a text, and all of it.
fn shown(parts: &[zettel_api::TextPart]) -> (String, Vec<&str>) {
    let whole = parts.iter().map(|part| part.text.as_str()).collect();
    let marked = parts
        .iter()
        .filter(|part| part.emphasis == zettel_api::Emphasis::Matched);
    (whole, marked.map(|part| part.text.as_str()).collect())
}
