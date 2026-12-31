//! The worker on a real database, with a model that a test has made.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result};
use zettel_api::{Block, BlockContent, HeadingLevel, Inline, PageId, RestrictKeep};
use zettel_db::{ClientInfo, Db, Scope, SecretHash, SessionSecret};
use zettel_embed_mock::MockModel;
use zettel_test_support::fixtures::{Bodies, Comments, PageWorld, World, paragraph, words};
use zettel_test_support::{TestDb, until};

use super::queue::{PATIENCE, Patience};
use super::{Meaning, MeaningRoom, ModelSource, NotUnderstood};
use crate::Cpu;

/// So that a page is read as soon as it was changed.
const IMPATIENT: Patience = Patience {
    quiet: Duration::ZERO,
    ..PATIENCE
};

struct Stage {
    test_db: TestDb,
    world: World,
    pages: PageWorld,
    db: Db,
}

impl Stage {
    async fn new() -> Result<Self> {
        let test_db = TestDb::new().await?;
        let world = World::create(&test_db).await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        let db = Db::from_pool(test_db.pool().clone());
        Ok(Self {
            test_db,
            world,
            pages,
            db,
        })
    }

    fn meaning(&self) -> Meaning {
        let room = MeaningRoom::for_tests(1 << 20);
        Meaning::with(self.db.clone(), Cpu::default(), &room, (IMPATIENT, false))
    }

    /// A server with this model, which has read all that there is.
    async fn started(&self, model: &Arc<MockModel>) -> Result<Meaning> {
        let meaning = self.meaning();
        let model: Arc<dyn zettel_embed::Embed> = Arc::clone(model) as _;
        meaning.begin(ModelSource::Ready(model));
        self.settle(&meaning).await?;
        Ok(meaning)
    }

    /// Every live page was read as it is now, by this model, and nothing waits.
    async fn settle(&self, meaning: &Meaning) -> Result<()> {
        let behind = "SELECT count(*)::text FROM pages p LEFT JOIN page_meaning m ON m.page_id = p.id
                       WHERE p.trashed_at IS NULL AND (m.search_version IS DISTINCT FROM p.search_version
                             OR encode(m.made_by, 'hex') IS DISTINCT FROM $1)";
        until("every page was read", async || {
            let model = meaning.shared.model.get();
            let made_by = model.map(|model| format!("{:?}", model.made_by()));
            let made_by = made_by.unwrap_or_default();
            let behind = self.test_db.texts(behind, &[&made_by]).await?;
            Ok(behind == [Some("0".to_owned())] && meaning.is_settled())
        })
        .await
    }

    /// Behind the back of the server, which hears of it as of an edit.
    async fn write(&self, meaning: &Meaning, page: PageId, blocks: &[Block]) -> Result<()> {
        for was in [
            "DELETE FROM page_projection WHERE page_id = $1::uuid",
            "DELETE FROM page_doc WHERE page_id = $1::uuid",
        ] {
            self.test_db.run(was, &[&page.0.to_string()]).await?;
        }
        let bodies = Bodies::new(&self.test_db, &self.world.a).await?;
        bodies.write(page, blocks).await?;
        self.changed(meaning, page).await
    }

    async fn changed(&self, meaning: &Meaning, page: PageId) -> Result<()> {
        let change = "UPDATE pages SET search_version = gen_random_uuid() WHERE id = $1::uuid";
        self.test_db.run(change, &[&page.0.to_string()]).await?;
        let shared = &meaning.shared;
        let pages = [page];
        shared.queue().edited(self.world.a.id, &pages, super::now());
        shared.more.notify_one();
        self.settle(meaning).await
    }

    async fn owner(&self) -> Result<Scope> {
        let secret = &self.world.a.owner.session_token;
        let secret = SessionSecret::parse(secret).context("not a secret")?;
        let secret = SecretHash::of(&secret);
        let caller = self.db.principal_by_session(&secret, ClientInfo::default());
        let caller = caller.await?.context("not signed in")?.into();
        Ok(self.db.enter(&caller, self.world.a.id).await?)
    }

    /// How many passages the text of a page has, and what people say about it.
    async fn counts(&self, meaning: &Meaning, page: PageId) -> Result<(usize, usize)> {
        let found = meaning.passages(self.world.a.id, &[page]).await?;
        let found = found[0].as_ref().context("nobody has read it")?;
        Ok((found.text.0.len(), found.comments.0.len()))
    }

    async fn end(self, meaning: Meaning) -> Result<()> {
        meaning.stop().await;
        self.test_db.close().await
    }
}

fn heading(text: &str) -> Block {
    let text = Inline::Text {
        text: text.to_owned(),
        marks: Vec::new(),
    };
    Block::new(BlockContent::Heading {
        level: HeadingLevel::Two,
        text: vec![text],
    })
}

/// Three sections.
fn sections(second: &str) -> Vec<Block> {
    vec![
        heading("Soup"),
        paragraph("Boil it."),
        heading("Bread"),
        paragraph(second),
        heading("Wine"),
        paragraph("Red."),
    ]
}

#[tokio::test]
async fn only_what_is_new_is_computed() -> Result<()> {
    let stage = Stage::new().await?;
    let (workspace, page) = (stage.world.a.id, stage.pages.child);
    let model = Arc::new(MockModel::new());
    let meaning = stage.started(&model).await?;
    stage.write(&meaning, page, &sections("Bake it.")).await?;
    assert_eq!(stage.counts(&meaning, page).await?, (3, 0));
    let read = model.passages();
    stage
        .write(&meaning, page, &sections("Let it rest first."))
        .await?;
    assert_eq!(model.passages(), read + 1);
    // The same page with another version, as after a move: nothing is computed.
    stage.changed(&meaning, page).await?;
    assert_eq!(model.passages(), read + 1);

    let comments = Comments::new(&stage.test_db, &stage.world.a);
    comments
        .thread(page, &stage.world.a.owner, &words("Too much salt."))
        .await?;
    stage.changed(&meaning, page).await?;
    assert_eq!(model.passages(), read + 2);
    assert_eq!(stage.counts(&meaning, page).await?, (3, 1));

    // The next server with this model computes nothing, and one with another model everything.
    meaning.stop().await;
    let same = Arc::new(MockModel::new());
    let meaning = stage.started(&same).await?;
    assert_eq!(same.passages(), 0);
    meaning.stop().await;
    let other = Arc::new(MockModel::named("other"));
    let meaning = stage.started(&other).await?;
    assert_eq!(other.passages(), model_reads_all(&stage).await?);
    // What the first one has made is there for nobody.
    let made_by = zettel_embed::Embed::made_by(&*model);
    let old = stage.db.meanings(workspace, &[page], made_by).await?;
    assert_eq!(old.pages, []);
    stage.end(meaning).await
}

/// How many pieces all live pages have, as far as they are stored.
async fn model_reads_all(stage: &Stage) -> Result<usize> {
    let count = "SELECT sum((octet_length(of_text) + octet_length(of_comments) - 12) / 400)::text FROM page_meaning";
    let count = stage.test_db.texts(count, &[]).await?;
    Ok(count[0].as_ref().context("nothing")?.parse()?)
}

/// A piece in a script that takes a model many steps is read in parts, and nothing of it is left out.
#[tokio::test]
async fn a_piece_that_is_too_long_for_the_model_is_read_in_parts() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let model = Arc::new(MockModel::new().reading_at_most(20));
    let meaning = stage.started(&model).await?;
    let text = (0..60).map(|n| format!("word{n} ")).collect::<String>();
    stage.write(&meaning, page, &[paragraph(&text)]).await?;
    let found = meaning.passages(stage.world.a.id, &[page]).await?;
    let found = found[0].as_ref().context("nobody has read it")?;
    let first = found.text.0[0].hash;
    assert!(found.text.0.len() >= 4 && found.text.0.iter().all(|it| it.hash == first));
    for word in ["word0", "word33", "word59"] {
        let asked = meaning.query(word.to_owned()).await?;
        // This one test compares by itself: whether the word is in there is what it asks.
        let near = found.text.0.iter().map(|it| asked.cosine(&it.vector));
        assert!(near.fold(-1.0, f32::max) > 0.15, "{word} was left out");
    }
    let read = model.passages();
    stage.changed(&meaning, page).await?;
    assert_eq!(model.passages(), read, "the parts are known by their piece");
    stage.end(meaning).await
}

/// The page is there for the others, and no piece makes the server try for ever.
#[tokio::test]
async fn a_piece_that_the_model_fails_at_is_left_out() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let model = Arc::new(MockModel::new().failing_at("poison"));
    let meaning = stage.started(&model).await?;
    stage
        .write(&meaning, page, &sections("Some poison."))
        .await?;
    assert_eq!(stage.counts(&meaning, page).await?, (2, 0));
    stage.end(meaning).await
}

/// What is deleted, and what somebody may have lost, is in the memory of the server no longer than the news takes.
#[tokio::test]
async fn a_page_that_is_deleted_or_moved_leaves_the_memory() -> Result<()> {
    let stage = Stage::new().await?;
    let (workspace, p) = (stage.world.a.id, &stage.pages);
    let model = Arc::new(MockModel::new());
    let meaning = stage.started(&model).await?;
    let owner = stage.owner().await?;
    let pages = [p.child, p.restricted, p.extended];
    let has = |page| meaning.shared.cache.has(workspace, page);
    let found = meaning.passages(workspace, &pages).await?;
    assert!(found.iter().all(Option::is_some) && pages.into_iter().all(has));
    stage.db.trash_page(&owner, p.extended).await?;
    until("the deleted page is gone", async || Ok(!has(p.extended))).await?;
    assert!(meaning.passages(workspace, &[p.extended]).await?[0].is_none());
    stage
        .db
        .restrict_page(&owner, p.child, RestrictKeep::OnlyMe)
        .await?;
    until("the page of the owner alone is gone", async || {
        Ok(!has(p.child))
    })
    .await?;
    assert!(has(p.restricted));
    // Whoever can still read it gets it again.
    assert!(meaning.passages(workspace, &[p.child]).await?[0].is_some());
    stage.end(meaning).await
}

#[tokio::test]
async fn whatever_is_damaged_is_made_anew() -> Result<()> {
    let stage = Stage::new().await?;
    let model = Arc::new(MockModel::new());
    stage.started(&model).await?.stop().await;
    let damage =
        "UPDATE page_meaning SET of_text = set_byte(of_text, 30, get_byte(of_text, 30) # 1)
                   WHERE page_id = $1::uuid";
    let page = stage.pages.child;
    stage.test_db.run(damage, &[&page.0.to_string()]).await?;
    let model = Arc::new(MockModel::new());
    let meaning = stage.started(&model).await?;
    assert_eq!(
        (model.passages(), stage.counts(&meaning, page).await?),
        (1, (1, 0))
    );
    stage.end(meaning).await
}

/// Search goes on without: there is nothing to wait for.
#[tokio::test]
async fn without_a_model_nothing_is_known_and_nothing_is_read() -> Result<()> {
    let stage = Stage::new().await?;
    let meaning = stage.meaning();
    let nowhere = tempfile::tempdir()?;
    meaning.begin(ModelSource::Folder(nowhere.path().to_owned()));
    let asked = meaning.query("soup".to_owned()).await;
    assert!(matches!(asked, Err(NotUnderstood::NotReady)), "{asked:?}");
    let found = meaning
        .passages(stage.world.a.id, &[stage.pages.child])
        .await?;
    assert_eq!(found, [None]);
    meaning.stop().await;
    let stored = stage
        .test_db
        .texts("SELECT count(*)::text FROM page_meaning", &[]);
    assert_eq!(stored.await?, [Some("0".to_owned())]);
    stage.end(meaning).await
}
