//! A server with pages that people have open while programs read and write them.

use std::net::SocketAddr;

use anyhow::{Context as _, Result, ensure};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::task::JoinSet;
use zettel_api::{
    ApiErrorCode, Block, BlockContent, Inline, MarkdownBody, PageBody, PageId, PageVersion,
};
use zettel_test_support::fixtures::{Actor, BodyWorld, PageWorld, World};
use zettel_test_support::page_client::Address;
use zettel_test_support::{Browser, PageClient, TestDb};

use crate::support::{Answer, App};
use crate::tenancy::{send, send_with_token, uri};

pub(super) struct Stage {
    pub(super) db: TestDb,
    pub(super) world: World,
    pub(super) pages: PageWorld,
    pub(super) bodies: BodyWorld,
    pub(super) app: App,
    address: SocketAddr,
    _serving: JoinSet<std::io::Result<()>>,
}

impl Stage {
    pub(super) async fn new() -> Result<Self> {
        let db = TestDb::new().await?;
        let world = World::create(&db).await?;
        let pages = PageWorld::create(&db, &world.a).await?;
        let bodies = BodyWorld::create(&db, &world.a, &pages).await?;
        let app = App::with_rooms(&db).await?;
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let address = listener.local_addr()?;
        let router = zettel_server::router(app.state()?.clone());
        let router = router.into_make_service_with_connect_info::<SocketAddr>();
        let mut serving = JoinSet::new();
        serving.spawn(async move { axum::serve(listener, router).await });
        Ok(Self {
            db,
            world,
            pages,
            bodies,
            app,
            address,
            _serving: serving,
        })
    }

    pub(super) async fn close(self) -> Result<()> {
        self.app.stop().await;
        self.db.close().await
    }

    /// The member, who can edit most pages.
    pub(super) fn member(&self) -> &Actor {
        &self.world.a.member
    }

    pub(super) fn uri(&self, page: PageId, rest: &str) -> String {
        uri(&self.world.a, &format!("/pages/{}{rest}", page.0))
    }

    /// A request about a page by somebody at a browser.
    pub(super) async fn ask(
        &self,
        who: &Actor,
        method: Method,
        (page, rest): (PageId, &str),
        body: Value,
    ) -> Result<Answer> {
        send(&self.app, who, method, &self.uri(page, rest), body).await
    }

    /// The same by a program.
    pub(super) async fn ask_with(
        &self,
        secret: &str,
        method: Method,
        (page, rest): (PageId, &str),
        body: Value,
    ) -> Result<Answer> {
        send_with_token(&self.app, secret, method, &self.uri(page, rest), body).await
    }

    pub(super) async fn markdown(&self, page: PageId) -> Result<MarkdownBody> {
        let read = self.ask(self.member(), Method::GET, (page, "/markdown"), Value::Null);
        read.await?.json()
    }

    /// The same once the server has looked at the last edit, which it does some time after its answer. When the page was
    /// edited is the time of that edit then, and moves no more until somebody edits it.
    pub(super) async fn settled(&self, page: PageId) -> Result<MarkdownBody> {
        let behind = "SELECT 1::text FROM page_doc d LEFT JOIN page_projection p USING (workspace_id, page_id)
                       WHERE d.page_id = $1::uuid
                         AND (p.generation, p.seq) IS DISTINCT FROM (d.generation, GREATEST(d.snapshot_seq, (
                             SELECT max(u.seq) FROM page_doc_update u
                              WHERE u.page_id = d.page_id AND u.generation = d.generation)))";
        until(async || {
            let rows = self.db.texts(behind, &[&page.0.to_string()]).await?;
            Ok(rows.is_empty())
        })
        .await?;
        self.markdown(page).await
    }

    pub(super) async fn blocks(&self, page: PageId) -> Result<PageBody> {
        let read = self.ask(self.member(), Method::GET, (page, "/body"), Value::Null);
        read.await?.json()
    }

    /// The text of each block, as a program reads it.
    pub(super) async fn lines(&self, page: PageId) -> Result<Vec<String>> {
        let body = self.blocks(page).await?;
        Ok(body.blocks.iter().map(|it| text_of(&it.content)).collect())
    }

    pub(super) async fn write(&self, page: PageId, body: Value) -> Result<Answer> {
        self.ask(self.member(), Method::PUT, (page, "/markdown"), body)
            .await
    }

    pub(super) async fn write_blocks(&self, page: PageId, body: Value) -> Result<Answer> {
        self.ask(self.member(), Method::PUT, (page, "/body"), body)
            .await
    }

    pub(super) fn at(&self, page: PageId) -> Address {
        Address {
            server: self.address,
            workspace: self.world.a.id,
            page,
        }
    }

    /// Somebody opens a page and may type.
    pub(super) async fn open(&self, page: PageId, who: &Actor, client: u32) -> Result<PageClient> {
        PageClient::open(self.at(page), who, Browser::new(client)?).await
    }

    /// What is kept of this version of a page, to go back to. The server also keeps one from time to time by
    /// itself.
    pub(super) async fn kept(
        &self,
        page: PageId,
        version: PageVersion,
    ) -> Result<Option<Vec<Block>>> {
        let (generation, seq, _) = version.on(page).parts();
        let kept = "SELECT blocks::text FROM page_revision
                     WHERE page_id = $1::uuid AND (generation::text, seq::text) = ($2, $3)";
        let (page, generation) = (page.0.to_string(), generation.to_string());
        let seq = seq.to_string();
        let at = [page.as_str(), generation.as_str(), seq.as_str()];
        let kept = self.db.texts(kept, &at).await?.into_iter();
        let kept = kept.flatten().next();
        Ok(kept
            .map(|blocks| serde_json::from_str(&blocks))
            .transpose()?)
    }

    /// Entries in the log of a page.
    pub(super) async fn entries(&self, page: PageId) -> Result<usize> {
        let count = "SELECT count(*)::text FROM page_doc_update WHERE page_id = $1::uuid";
        let count = self.db.texts(count, &[&page.0.to_string()]).await?;
        Ok(count
            .into_iter()
            .flatten()
            .next()
            .context("no row")?
            .parse()?)
    }
}

pub(super) fn text_of(content: &BlockContent) -> String {
    let Some((_, line)) = content.as_line() else {
        return format!("{content:?}");
    };
    let text = line.iter().map(|inline| match inline {
        Inline::Text { text, .. } => text.as_str(),
        Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => "·",
    });
    text.collect()
}

pub(super) fn append(markdown: &str) -> Value {
    json!({ "mode": "append", "markdown": markdown })
}

pub(super) fn replace(markdown: &str, expected: impl Into<Value>) -> Value {
    json!({ "mode": "replace", "markdown": markdown, "expected": expected.into() })
}

/// One piece.
pub(super) fn exchange(old: &str, new: &str, read: &MarkdownBody) -> Value {
    json!({
        "mode": "exchange",
        "pieces": [{ "old": old, "new": new }],
        "expected": read.version,
    })
}

/// Fails unless it was refused like this, with a message that has the words.
pub(super) fn refused(answer: &Answer, code: ApiErrorCode, words: &str) -> Result<()> {
    let error = answer.error()?;
    ensure!(error.code == code, "{error:?}");
    ensure!(error.message.contains(words), "{error:?}");
    ensure!(answer.status != StatusCode::OK);
    Ok(())
}

pub(super) fn version_of(answer: &Answer) -> Result<Value> {
    Ok(answer.json::<Value>()?["version"].take())
}

pub(super) async fn until(done: impl AsyncFn() -> Result<bool>) -> Result<()> {
    zettel_test_support::until("it has happened", done).await
}
