//! Where most tests begin: a server with people and pages.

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
const ROUNDS_OF_A_STAGE: usize = 25;

/// The rounds of a test that repeats what goes wrong only now and then: `usual` of them, or as many as
/// `ZETTEL_E2E_ROUNDS` says. They come in parts, each for a [`Stage`] of its own.
///
/// # Errors
///
/// Fails if that is not a number.
pub fn rounds(usual: u32) -> Result<Vec<Vec<u32>>> {
    let count = match std::env::var_os("ZETTEL_E2E_ROUNDS") {
        None => usual,
        Some(rounds) => rounds
            .to_str()
            .and_then(|rounds| rounds.parse().ok())
            .context("ZETTEL_E2E_ROUNDS is not a number")?,
    };
    let all: Vec<u32> = (0..count).collect();
    Ok(all.chunks(ROUNDS_OF_A_STAGE).map(<[u32]>::to_vec).collect())
}

/// See [`Stage::expect_sound_tree`].
async fn expect_sound_tree(db: &TestDb) -> Result<()> {
    let wrong = db
        .texts("SELECT id::text FROM pages_with_wrong_list", &[])
        .await?;
    anyhow::ensure!(wrong.is_empty(), "with a wrong access list: {wrong:?}");
    Ok(())
}
