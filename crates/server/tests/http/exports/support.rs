//! What the tests of exports have in common.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read as _};

use anyhow::{Context as _, Result, ensure};
use axum::http::{Method, StatusCode, header};
use zettel_api::{PageId, TreePage};
use zettel_db::Db;
use zettel_export::{Manifest, PageRecord};
use zettel_server::{AppState, Config};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, BodyWorld, PageWorld, World};

use crate::support::{Answer, App, Call};

pub(super) struct Stage {
    pub(super) db: TestDb,
    pub(super) app: App,
    pub(super) state: AppState,
    pub(super) world: World,
    pub(super) pages: PageWorld,
    pub(super) bodies: BodyWorld,
}

/// Who asks.
#[derive(Debug, Clone, Copy)]
pub(super) enum By<'a> {
    Person(&'a Actor),
    /// The secret of an API token.
    Program(&'a str),
}

impl Stage {
    pub(super) async fn new() -> Result<Self> {
        let db = TestDb::new().await?;
        let world = World::create(&db).await?;
        let pages = PageWorld::create(&db, &world.a).await?;
        let state = AppState::new(Db::from_pool(db.pool().clone()), Config::for_tests());
        Ok(Self {
            bodies: BodyWorld::create(&db, &world.a, &pages).await?,
            pages,
            app: App::with_state(state.clone()),
            state,
            world,
            db,
        })
    }

    /// A request about the first workspace. `rest` begins with `/`.
    pub(super) fn call(&self, by: By<'_>, rest: &str) -> Call {
        let uri = format!("/api/workspaces/{}{rest}", self.world.a.id.0);
        let call = self.app.call(Method::GET, &uri);
        match by {
            By::Person(actor) => call.cookie(actor),
            By::Program(secret) => call.header(header::AUTHORIZATION, format!("Bearer {secret}")),
        }
    }

    pub(super) async fn get(&self, by: By<'_>, rest: &str) -> Result<Answer> {
        self.call(by, rest).send().await
    }

    /// The export that `rest` names, opened.
    pub(super) async fn export(&self, by: By<'_>, rest: &str) -> Result<Unpacked> {
        let answer = self.get(by, rest).await?;
        ensure!(answer.status == StatusCode::OK, "no export: {answer:?}");
        Unpacked::read(&answer.body)
    }

    /// The pages that the tree shows to somebody.
    pub(super) async fn tree(&self, by: By<'_>) -> Result<BTreeSet<PageId>> {
        let (mut pages, mut after) = (BTreeSet::new(), String::new());
        loop {
            let part: TreePage = self.get(by, &format!("/tree{after}")).await?.json()?;
            pages.extend(part.items.iter().map(|page| page.id));
            match part.next {
                Some(next) => after = format!("?after={}", next.0),
                None => return Ok(pages),
            }
        }
    }

    /// Every page of the first workspace with a title of its own, in the trash or not.
    pub(super) fn titles(&self) -> Vec<(PageId, &'static str)> {
        let pages = &self.pages;
        vec![
            (pages.root, "Plan"),
            (pages.child, "Budget"),
            (pages.restricted, "Salaries"),
            (pages.extended, "Notes for Gus"),
            (self.bodies.damaged, "Broken"),
            (pages.trashed, "Old plan"),
            (pages.trashed_child, "Old budget"),
            (pages.orphaned, "Left behind"),
            (pages.shared, "Minutes"),
            (pages.diary, "Diary"),
        ]
    }
}

/// An archive as whoever unpacks it has it.
#[derive(Debug)]
pub(crate) struct Unpacked {
    /// The names in the order in which they were written.
    pub(crate) names: Vec<String>,
    pub(crate) entries: BTreeMap<String, Vec<u8>>,
}

impl Unpacked {
    pub(crate) fn read(bytes: &[u8]) -> Result<Self> {
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
        let (mut names, mut entries) = (Vec::new(), BTreeMap::new());
        for number in 0..archive.len() {
            let mut entry = archive.by_index(number)?;
            let name = entry.name()?.into_owned();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes)?;
            names.push(name.clone());
            entries.insert(name, bytes);
        }
        Ok(Self { names, entries })
    }

    pub(crate) fn manifest(&self) -> Result<Manifest> {
        let last = self.names.last().context("an empty archive")?;
        ensure!(last == "zettel/export.json", "it ends with {last}");
        Ok(serde_json::from_slice::<Manifest>(self.bytes(last)?)?)
    }

    pub(crate) fn bytes(&self, name: &str) -> Result<&[u8]> {
        let entry = self.entries.get(name);
        Ok(entry.with_context(|| format!("no {name} among {:?}", self.names))?)
    }

    pub(crate) fn text(&self, name: &str) -> Result<&str> {
        Ok(std::str::from_utf8(self.bytes(name)?)?)
    }

    /// What the archive has for Zettel about each page.
    pub(crate) fn records(&self) -> Result<BTreeMap<PageId, PageRecord>> {
        let records = self
            .entries
            .iter()
            .filter(|(name, _)| name.starts_with("zettel/pages/"));
        let read = |(_, bytes): (&String, &Vec<u8>)| {
            let record = serde_json::from_slice::<PageRecord>(bytes)?;
            anyhow::Ok((record.id, record))
        };
        records.map(read).collect()
    }

    pub(crate) fn record(&self, page: PageId) -> Result<PageRecord> {
        Ok(serde_json::from_slice::<PageRecord>(
            self.bytes(&format!("zettel/pages/{}.json", page.0))?,
        )?)
    }

    /// Whether these letters are anywhere in it: in a name, or in what an entry holds.
    pub(crate) fn says(&self, words: &str) -> bool {
        let has = |bytes: &[u8]| {
            bytes
                .windows(words.len())
                .any(|part| part == words.as_bytes())
        };
        self.entries
            .iter()
            .any(|(name, bytes)| has(name.as_bytes()) || has(bytes))
    }
}
