//! The invented workspace of `zettel-search-eval` in a database.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use zettel_api::{AccessLevel, Block, BlockContent, Grantee, HeadingLevel, IndexState, Inline};
use zettel_db::Db;
use zettel_doc::blocks::SearchText;
use zettel_search_eval::corpus::{Corpus, LISTS, Page, ana_can_read};
use zettel_search_eval::texts::page_id;
use zettel_search_eval::titles::all;
use zettel_server::{AppState, Config, Cpu, Search};
use zettel_test_support::fixtures::{Bodies, Fixture, TestSpace, Tree, World, paragraph};
use zettel_test_support::{Seen, TestDb, until_within};

use super::Asker;

/// How many pages are written with one statement.
const PART: usize = 2_000;

/// How often a test asks whether every page is read.
const LOOK_EVERY: Duration = Duration::from_millis(20);

/// A server on the workspace, for Ana.
pub(super) struct Library {
    pub(super) db: TestDb,
    pub(super) workspace: Fixture,
    pub(super) state: AppState,
    pub(super) ana: Asker,
}

/// A page in one line, for the database.
fn row(page: &Page, parent: Option<u32>, spaces: &[TestSpace], ana: &str) -> Result<Value> {
    let space = spaces
        .get(usize::try_from(page.list)?)
        .context("no such list")?;
    let blocks = page.blocks.iter().map(|block| {
        if block.is_heading {
            let text = vec![Inline::Text {
                text: block.text.clone(),
                marks: Vec::new(),
            }];
            Block::new(BlockContent::Heading {
                level: HeadingLevel::Two,
                text,
            })
        } else {
            paragraph(&block.text)
        }
    });
    let blocks: Vec<Block> = blocks.collect();
    Ok(json!({
        "id": page_id(page.number).0,
        "space": space.id,
        "list": space.list,
        "parent": parent.map(|parent| page_id(parent).0),
        // Its own among those beside it.
        "position": format!("b{:08x}z", page.number),
        "title": page.title,
        "author": format!("{}@example.org", if page.author == "ana" { ana } else { &page.author }),
        "age": page.age,
        "text": SearchText::of(&blocks).to_stored(),
        "visits": page.visits.map(|(count, _)| count),
        "visited": page.visits.map(|(_, days)| days),
        "favourite": page.favourite,
    }))
}

fn serve(db: &TestDb, workspace: &Fixture, cache: Option<&Path>) -> (AppState, Asker) {
    let db = Db::from_pool(db.pool().clone());
    let search = match cache {
        Some(cache) => Search::alone(db.clone(), Cpu::default(), cache.to_owned()),
        None => Search::in_memory(db.clone(), Cpu::default()),
    };
    let state = AppState::new(db, Config::for_tests()).with_search(search);
    let router = zettel_server::router(state.clone());
    (state, Asker::new(router, workspace.id, &workspace.member))
}

impl Library {
    /// With the index in a folder, if there is one.
    pub(super) async fn new(corpus: &Corpus, cache: Option<&Path>) -> Result<Self> {
        let db = TestDb::new().await?;
        let world = World::create(&db).await?;
        let (a, ana) = (&world.a, &world.a.member);
        let tree = Tree::new(&db, a);
        let mut spaces = Vec::new();
        for list in 0..LISTS {
            let space = tree.team_space(&format!("Space {list}")).await?;
            let reader = if ana_can_read(list) { ana } else { &a.owner };
            let reader = Grantee::User { user_id: reader.id };
            tree.grant(space.list, reader, AccessLevel::Edit).await?;
            spaces.push(space);
        }
        let ana_is = ana.email.trim_end_matches("@example.org");
        let workspace = a.id.0.to_string();
        // Whose pages they are. A name in a query means what they wrote.
        let authors: BTreeSet<String> = all(corpus).map(|page| page.author).collect();
        let others: Vec<&String> = authors.iter().filter(|name| *name != "ana").collect();
        db.run(
            "WITH made AS (
               INSERT INTO users (id, email, display_name, instance_role)
               SELECT uuidv7(), name || '@example.org', name, 'user'
                 FROM jsonb_array_elements_text($2::jsonb) AS name RETURNING id
             ) INSERT INTO memberships (workspace_id, user_id, role)
               SELECT $1::uuid, id, 'member' FROM made",
            &[&workspace, &json!(others).to_string()],
        )
        .await?;
        let rename = "UPDATE users SET display_name = 'ana' WHERE id = $1::uuid";
        db.run(rename, &[&ana.id.0.to_string()]).await?;
        Bodies::new(&db, a).await?;
        write(
            &db,
            corpus,
            (&spaces, ana_is),
            (&workspace, &ana.id.0.to_string()),
        )
        .await?;
        // As on a server that has run for a while.
        db.run("ANALYZE", &[]).await?;

        let (state, ana) = serve(&db, &world.a, cache);
        Ok(Self {
            db,
            workspace: world.a,
            state,
            ana,
        })
    }

    /// The first answer comes before all pages are read, and says so.
    ///
    /// Reading takes as long as the corpus is large, so the caller says how long that may be. It looks seldom,
    /// because each look is a search beside the reading that is measured.
    pub(super) async fn until_ready(&self, limit: Duration) -> Result<()> {
        until_within("the index is ready", limit, LOOK_EVERY, async || {
            let index = self.ana.search("plan").await?.0.index;
            Ok(if index == IndexState::Ready {
                Seen::Yes(())
            } else {
                Seen::NotYet(format!("{index:?}"))
            })
        })
        .await
    }

    /// Another server takes its place.
    pub(super) async fn restart(&mut self, cache: Option<&Path>) {
        self.state.search().stop().await;
        (self.state, self.ana) = serve(&self.db, &self.workspace, cache);
    }

    pub(super) async fn close(self) -> Result<()> {
        self.state.search().stop().await;
        self.db.close().await
    }
}

/// Every page goes below one of its list that is one level higher, so that it stands as deep as the corpus says.
async fn write(
    db: &TestDb,
    corpus: &Corpus,
    (spaces, ana_is): (&[TestSpace], &str),
    (workspace, ana): (&str, &str),
) -> Result<()> {
    let mut places: Vec<_> = all(corpus)
        .map(|page| (page.depth, page.list, page.number))
        .collect();
    // Those above are there first.
    places.sort_unstable();
    let mut levels: BTreeMap<(u32, u32), u32> = BTreeMap::new();
    for part in places.chunks(PART) {
        let mut rows = Vec::new();
        for (depth, list, number) in part {
            let above = (1..*depth).rev();
            let parent = above
                .filter_map(|depth| levels.get(&(*list, depth)).copied())
                .next();
            levels.entry((*list, *depth)).or_insert(*number);
            rows.push(row(&corpus.page(*number), parent, spaces, ana_is)?);
        }
        let part = Value::Array(rows).to_string();
        let written = db.run(INSERT, &[workspace, &part, ana]).await?;
        ensure!(written > 0, "nothing was written");
    }
    Ok(())
}

const INSERT: &str = "
  WITH sent AS MATERIALIZED (
    SELECT * FROM jsonb_to_recordset($2::jsonb) AS s (
      id uuid, space uuid, list uuid, parent uuid, position text, title text, author text, age float8,
      text text, visits float4, visited float8, favourite bool)
  ), visited AS (
    INSERT INTO page_visits (workspace_id, user_id, page_id, visited_at, score)
    SELECT $1::uuid, $3::uuid, id, now() - make_interval(secs => visited * 86400), visits
      FROM sent WHERE visits > 0
  ), marked AS (
    INSERT INTO page_favorites (workspace_id, user_id, page_id, position)
    SELECT $1::uuid, $3::uuid, id, position FROM sent WHERE favourite
  ), projected AS (
    INSERT INTO page_projection (workspace_id, page_id, generation, seq, writer, projector_version, blocks,
                                 search_text)
    SELECT $1::uuid, s.id, 1, 1, w.epoch, 3, '[]', s.text FROM sent s, server_writer w
  )
  INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id, title, created_by,
                     created_at, updated_at)
  SELECT $1::uuid, s.id, s.space, s.parent, s.position, s.list, s.title, u.id,
         now() - make_interval(secs => s.age * 86400), now() - make_interval(secs => s.age * 86400)
    FROM sent s LEFT JOIN users u ON u.email = s.author";
