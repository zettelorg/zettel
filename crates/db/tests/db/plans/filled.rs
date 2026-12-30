//! A workspace in which people have worked for a while, and everybody who asks for something in it.

use std::collections::HashMap;

use anyhow::{Context as _, Result};
use zettel_api::{PageId, ParentRef, TagId, TokenScope};
use zettel_db::body::{Started, start};
use zettel_db::{Db, Principal, Scope};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{AssistantWorld, PageWorld, PublicWorld, Tags, Tree, World};

use crate::support::{principal, program, scope, session_hash};

/// See its comments for how much there is of each thing.
const FILL: &str = include_str!("filled.sql");

const HERE: &str =
    "INSERT INTO here SELECT $1::uuid, $2::uuid, $3::uuid, $4::uuid, $5::uuid, $6::uuid, $7::uuid,
                                            $8::uuid, $9::uuid, $10::uuid, $11::uuid";

/// So long that nothing fits behind the first of them and before the second, and everything there gets a new position.
const NO_ROOM: &str = "UPDATE pages SET position = 'h' || repeat('0', 62) || CASE WHEN id = $1::uuid THEN '1' ELSE '2' END
                        WHERE id IN ($1::uuid, $2::uuid)";

pub(super) struct Filled {
    pub(super) test_db: TestDb,
    pub(super) world: World,
    pub(super) pages: PageWorld,
    pub(super) public: PublicWorld,
    /// It is the server, and may write what is on pages. What is asked is asked by another handle.
    pub(super) server: Started,
    /// The pages of the script, by their number there.
    sheets: HashMap<String, PageId>,
    labels: HashMap<String, TagId>,
}

impl Filled {
    pub(super) async fn new() -> Result<Self> {
        let test_db = TestDb::new().await?;
        let world = World::create(&test_db).await?;
        let a = &world.a;
        let pages = PageWorld::create(&test_db, a).await?;
        let public = PublicWorld::create(&test_db, a, &pages).await?;
        let tags = Tags::new(&test_db, a).await?.property();
        let assistant = AssistantWorld::create(&test_db, a).await?;
        assistant.agree(&test_db, a, &a.member).await?;
        AssistantWorld::open(&test_db, pages.team.id).await?;
        let table = "CREATE TABLE here (workspace uuid, owner uuid, member uuid, guest uuid, root uuid, tags uuid,
                                        team uuid, team_list uuid, closed uuid, closed_list uuid, token uuid)";
        test_db.run(table, &[]).await?;
        let ids = [
            a.id.0,
            a.owner.id.0,
            a.member.id.0,
            a.guest.id.0,
            pages.root.0,
            tags,
            pages.team.id.0,
            pages.team.list.0,
            pages.closed.id.0,
            pages.closed.list.0,
            a.token.0,
        ];
        let ids = ids.map(|id| id.to_string());
        test_db
            .run(HERE, &ids.each_ref().map(String::as_str))
            .await?;
        test_db.load(FILL).await?;
        let tree = Tree::new(&test_db, a);
        let [low, high] = [
            tree.page(pages.team.top(), "Low").await?,
            tree.page(pages.team.top(), "High").await?,
        ];
        test_db
            .run(NO_ROOM, &[&low.0.to_string(), &high.0.to_string()])
            .await?;
        let mut filled = Self {
            sheets: numbered(
                &test_db,
                "SELECT n::text || ' ' || id::text FROM sheet",
                PageId,
            )
            .await?,
            labels: numbered(
                &test_db,
                "SELECT n::text || ' ' || id::text FROM label",
                TagId,
            )
            .await?,
            server: start(&test_db.url()).await?,
            test_db,
            world,
            pages,
            public,
        };
        filled.sheets.insert("low".to_owned(), low);
        filled.test_db.run("VACUUM ANALYZE", &[]).await?;
        Ok(filled)
    }

    pub(super) async fn end(self) -> Result<()> {
        self.server.db.close().await;
        drop(self.server.lock);
        self.test_db.close().await
    }

    pub(super) fn sheet(&self, n: u32) -> Result<PageId> {
        self.sheets
            .get(&n.to_string())
            .copied()
            .context("no such sheet")
    }

    /// A page after which there is no room for another one.
    pub(super) fn crowded(&self) -> Result<PageId> {
        self.sheets.get("low").copied().context("no such page")
    }

    pub(super) fn sheets(&self, all: impl IntoIterator<Item = u32>) -> Result<Vec<PageId>> {
        all.into_iter().map(|n| self.sheet(n)).collect()
    }

    pub(super) fn label(&self, n: u32) -> Result<TagId> {
        self.labels
            .get(&n.to_string())
            .copied()
            .context("no such tag")
    }

    /// Everybody who reads: by each role, by a token for one space, and the assistant.
    pub(super) async fn readers(&self, db: &Db) -> Result<Vec<(&'static str, Principal, Scope)>> {
        let a = &self.world.a;
        let mut readers = Vec::new();
        for (name, actor) in [
            ("owner", &a.owner),
            ("admin", &a.admin),
            ("member", &a.member),
            ("guest", &a.guest),
        ] {
            let caller = principal(db, actor).await?;
            readers.push((name, caller, scope(db, actor, a.id).await?));
        }
        let secret = a.space_token(
            &self.test_db,
            &a.member,
            TokenScope::Write,
            self.pages.team.id,
        );
        let secret = secret.await?;
        // That it was used is written down after an answer, whenever there is time.
        let used = "UPDATE api_tokens SET last_used_at = now()";
        self.test_db.run(used, &[]).await?;
        let confined = program(db, a, secret).await?;
        readers.push(("program", principal(db, &a.member).await?, confined));
        let assistant = db.assistant_by_session(&session_hash(&a.member)?).await?;
        let assistant = assistant.context("no assistant")?;
        let reads = db.enter(&assistant, a.id).await?;
        readers.push(("assistant", assistant, reads));
        Ok(readers)
    }
}

pub(super) fn below(page_id: PageId) -> ParentRef {
    ParentRef::Page { page_id }
}

async fn numbered<Id>(
    test_db: &TestDb,
    sql: &'static str,
    id: impl Fn(uuid::Uuid) -> Id,
) -> Result<HashMap<String, Id>> {
    let lines = test_db.texts(sql, &[]).await?.into_iter().flatten();
    let line = |line: String| {
        let (n, raw) = line.split_once(' ').context("two of them")?;
        Ok((n.to_owned(), id(raw.parse()?)))
    };
    lines.map(line).collect()
}
