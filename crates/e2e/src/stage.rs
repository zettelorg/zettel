//! Where most tests begin: a server with people and pages.

use std::io::Write as _;

use anyhow::{Context as _, Result};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PageWorld, World};

use crate::{Member, Person, Server, Settings};

/// A server on a database of its own, in which people have made two workspaces. The first of them has
/// pages. They were put there with SQL, so none of it depends on what is tested.
#[derive(Debug)]
pub struct Stage {
    pub server: Server,
    pub db: TestDb,
    pub world: World,
    pub pages: PageWorld,
}

impl Stage {
    /// # Errors
    ///
    /// Fails without Postgres, or if the server does not start.
    pub async fn new() -> Result<Self> {
        let db = TestDb::new().await?;
        let settings = Settings::new(&db.url())?;
        Self::with(db, &settings).await
    }

    /// The same with settings of its own. They name the database, perhaps by way of a [`crate::Wire`].
    ///
    /// # Errors
    ///
    /// Fails as [`Stage::new`] does.
    pub async fn with(db: TestDb, settings: &Settings) -> Result<Self> {
        let world = World::create(&db).await?;
        let pages = PageWorld::create(&db, &world.a).await?;
        Ok(Self {
            server: settings.start().await?,
            db,
            world,
            pages,
        })
    }

    /// Somebody of the first workspace, at a browser.
    ///
    /// # Errors
    ///
    /// Fails if there can be no HTTP client.
    pub fn member(&self, actor: &Actor) -> Result<Member> {
        self.member_at(self.server.url(), actor)
    }

    /// The same by way of another address.
    ///
    /// # Errors
    ///
    /// Fails if there can be no HTTP client.
    pub fn member_at(&self, address: String, actor: &Actor) -> Result<Member> {
        Ok(Person::signed_in(address, actor)?.member_of(self.world.a.id))
    }

    /// Fails if a page has another access list than the nearest one above it.
    ///
    /// # Errors
    ///
    /// Fails without the database as well.
    pub async fn expect_sound_tree(&self) -> Result<()> {
        expect_sound_tree(&self.db).await
    }

    /// Stops the server, which has to do so cleanly, and drops the database, which has to be sound.
    ///
    /// # Errors
    ///
    /// Fails if either is not so.
    pub async fn end(self) -> Result<()> {
        self.server.stop().await?;
        expect_sound_tree(&self.db).await?;
        self.db.close().await
    }
}

/// How many rounds one stage is good for. A workspace that only grows gets slow, and meets its limits.
const ROUNDS_OF_A_STAGE: u32 = 25;

/// The rounds of a test that repeats what goes wrong only now and then: `usual` of them, or as many as
/// `ZETTEL_E2E_ROUNDS` says. They come in parts, each for a [`Stage`] of its own.
///
/// `ZETTEL_E2E_ROUND` is one round to run alone, by the number that a test wrote before it failed. Its moment and what
/// is written in it are the same then. Its stage is new, where it had the rounds before it behind it.
///
/// # Errors
///
/// Fails if one of the two is not a number.
pub fn rounds(usual: u32) -> Result<Vec<Rounds>> {
    if let Some(alone) = number("ZETTEL_E2E_ROUND")? {
        return Ok(vec![Rounds(alone..alone.saturating_add(1))]);
    }
    let count = number("ZETTEL_E2E_ROUNDS")?.unwrap_or(usual);
    let mut parts = Vec::new();
    let mut from = 0;
    while from < count {
        let to = count.min(from.saturating_add(ROUNDS_OF_A_STAGE));
        parts.push(Rounds(from..to));
        from = to;
    }
    Ok(parts)
}

fn number(variable: &str) -> Result<Option<u32>> {
    let Some(set) = std::env::var_os(variable) else {
        return Ok(None);
    };
    let number = set.to_str().and_then(|set| set.parse().ok());
    Ok(Some(
        number.with_context(|| format!("{variable} is not a number"))?,
    ))
}

/// The rounds of one stage. Each says its number when it begins, which is the last thing that a test has written when
/// it fails in that round.
#[derive(Debug)]
pub struct Rounds(std::ops::Range<u32>);

impl Iterator for Rounds {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        let round = self.0.next()?;
        // Nobody reads it unless the test fails, and then it does not matter whether this could be written.
        let _ = writeln!(std::io::stderr(), "round {round}");
        Some(round)
    }
}

/// See [`Stage::expect_sound_tree`].
async fn expect_sound_tree(db: &TestDb) -> Result<()> {
    let wrong = db
        .texts("SELECT id::text FROM pages_with_wrong_list", &[])
        .await?;
    anyhow::ensure!(wrong.is_empty(), "with a wrong access list: {wrong:?}");
    Ok(())
}
