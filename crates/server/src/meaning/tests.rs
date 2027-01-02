//! The worker on a real database, with a model that a test has made.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result};
use zettel_api::{Block, BlockContent, HeadingLevel, Inline, PageId, RestrictKeep, UserId};
use zettel_db::{ClientInfo, Db, Scope, SecretHash, SessionSecret};
use zettel_embed::Embed as _;
use zettel_embed_mock::MockModel;
use zettel_meaning::MadeBy;
use zettel_test_support::fixtures::{Bodies, Comments, PageWorld, Tree, World, paragraph, words};
use zettel_test_support::{TestDb, until};

use super::queue::{PATIENCE, Patience};
use super::{
    Beside, Config, Meaning, MeaningMemory, ModelSource, NotUnderstood, Shared, Sources,
    WaysForPages,
};
use crate::Cpu;

/// So that a page is read as soon as it was changed.
const IMPATIENT: Patience = Patience {
    quiet: Duration::ZERO,
    again: Duration::from_millis(50),
    ..PATIENCE
};

/// Every model of these tests is the same one, but for what it does.
fn of_mock() -> MadeBy {
    MockModel::new().made_by()
}

pub(super) struct Stage {
    pub(super) test_db: TestDb,
    pub(super) world: World,
    pub(super) pages: PageWorld,
    pub(super) db: Db,
}

impl Stage {
    pub(super) async fn new() -> Result<Self> {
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

    pub(super) fn begin(&self, built_in: ModelSource) -> Meaning {
        Meaning::run(self.shared(built_in))
    }

    /// A server that does nothing by itself.
    pub(super) fn shared(&self, built_in: ModelSource) -> Shared {
        let sources = Sources {
            built_in,
            ways: WaysForPages::of(&Config::for_tests()),
            memory: MeaningMemory::Fixed(16 << 20),
            beside: Beside::nothing(),
        };
        Shared::new(self.db.clone(), Cpu::default(), sources, (IMPATIENT, false))
    }

    /// A server with this model, which has read all that there is.
    pub(super) async fn started(&self, model: &Arc<MockModel>) -> Result<Meaning> {
        let model: Arc<dyn zettel_embed::Embed> = Arc::clone(model) as _;
        let meaning = self.begin(ModelSource::Ready(model));
        self.settle(&meaning).await?;
        Ok(meaning)
    }

    /// Every live page was read as it is now, by this model, and nothing waits.
    pub(super) async fn settle(&self, meaning: &Meaning) -> Result<()> {
        let behind = "SELECT count(*)::text FROM pages p
                        LEFT JOIN page_meaning m ON m.page_id = p.id AND encode(m.made_by, 'hex') = $1
                       WHERE p.trashed_at IS NULL AND m.search_version IS DISTINCT FROM p.search_version";
        until("every page was read", async || {
            let model = meaning.shared.readers.now();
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

    pub(super) async fn changed(&self, meaning: &Meaning, page: PageId) -> Result<()> {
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

    /// The same of the model that reads now.
    pub(super) async fn counts_by(
        &self,
        meaning: &Meaning,
        page: PageId,
    ) -> Result<(usize, usize)> {
        let now = meaning.shared.readers.now().context("no model reads")?;
        self.counts_of(meaning, page, now.made_by()).await
    }

    /// How many passages the text of a page has, and what people say about it.
    async fn counts(&self, meaning: &Meaning, page: PageId) -> Result<(usize, usize)> {
        self.counts_of(meaning, page, of_mock()).await
    }

    async fn counts_of(
        &self,
        meaning: &Meaning,
        page: PageId,
        made_by: MadeBy,
    ) -> Result<(usize, usize)> {
        let text = meaning
            .scan(self.world.a.id, made_by)
            .texts(&[page])
            .await?;
        let comments = meaning
            .scan(self.world.a.id, made_by)
            .comments(&[page])
            .await?;
        let text = text[0].as_ref().context("nobody has read it")?;
        let comments = comments[0].as_ref().context("nobody has read it")?;
        Ok((text.len(), comments.len()))
    }

    pub(super) async fn end(self, meaning: Meaning) -> Result<()> {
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
    let pages = [page];
    let old = stage.db.text_meanings(workspace, &pages, made_by, 1_000);
    assert_eq!(old.await?.pages, []);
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
    let found = meaning
        .scan(stage.world.a.id, of_mock())
        .texts(&[page])
        .await?;
    let found = found[0].as_ref().context("nobody has read it")?;
    let first = found.hashes().next().context("no passages")?;
    assert!(found.len() >= 4 && found.hashes().all(|hash| hash == first));
    for word in ["word0", "word33", "word59"] {
        let asked = meaning
            .query(UserId::generate(), stage.world.a.id, word.to_owned())
            .await?;
        // This one test compares by itself: whether the word is in there is what it asks.
        let near = asked.vector.cosines(found).context("of another model")?;
        let near = near.map(|(_, cosine)| cosine);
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
    let shared = &meaning.shared;
    let has = |page| shared.texts.has(workspace, page) || shared.comments.has(workspace, page);
    let found = meaning.scan(workspace, of_mock()).texts(&pages).await?;
    meaning.scan(workspace, of_mock()).comments(&pages).await?;
    assert!(found.iter().all(Option::is_some) && pages.into_iter().all(has));
    stage.db.trash_page(&owner, p.extended).await?;
    until("the deleted page is gone", async || Ok(!has(p.extended))).await?;
    assert!(
        meaning
            .scan(workspace, of_mock())
            .texts(&[p.extended])
            .await?[0]
            .is_none()
    );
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
    assert!(meaning.scan(workspace, of_mock()).texts(&[p.child]).await?[0].is_some());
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
    let nowhere = tempfile::tempdir()?;
    let meaning = stage.begin(ModelSource::Folder(nowhere.path().to_owned()));
    until("the model cannot be opened", async || Ok(meaning.is_off())).await?;
    let asked = meaning
        .query(UserId::generate(), stage.world.a.id, "soup".to_owned())
        .await;
    assert!(matches!(asked, Err(NotUnderstood::NotReady)), "{asked:?}");
    let found = meaning
        .scan(stage.world.a.id, of_mock())
        .texts(&[stage.pages.child])
        .await?;
    assert_eq!(found, [None]);
    meaning.stop().await;
    let stored = stage
        .test_db
        .texts("SELECT count(*)::text FROM page_meaning", &[]);
    assert_eq!(stored.await?, [Some("0".to_owned())]);
    stage.end(meaning).await
}

/// What is stored of all pages, byte for byte.
async fn stored(stage: &Stage) -> Result<Vec<Option<String>>> {
    let all = "SELECT page_id || encode(of_text, 'hex') || ' ' || encode(of_comments, 'hex')
                 FROM page_meaning ORDER BY page_id";
    stage.test_db.texts(all, &[]).await
}

/// People say "Done" more than once, and have several headings without a text. Every page here is made of few words, so that
/// most of its pieces are there twice.
#[tokio::test]
async fn a_page_that_is_read_again_is_the_same() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let model = Arc::new(MockModel::new().reading_at_most(12));
    let meaning = stage.started(&model).await?;
    let comments = Comments::new(&stage.test_db, &stage.world.a);
    for _ in 0..5 {
        comments
            .thread(page, &stage.world.a.owner, &words("Done"))
            .await?;
    }
    let long = "one long line of words ".repeat(12);
    let mut number = 7_u32;
    let mut some = |of: u32| {
        number = number.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (number >> 16) % of
    };
    for round in 0..12 {
        let blocks: Vec<Block> = (0..some(9))
            .map(|_| match some(5) {
                0 => heading("Open"),
                1 => heading(""),
                2 => paragraph("Done"),
                3 => paragraph(&long),
                _ => heading("Done"),
            })
            .collect();
        stage.write(&meaning, page, &blocks).await?;
        let first = stored(&stage).await?;
        let read = model.passages();
        for _ in 0..3 {
            stage.changed(&meaning, page).await?;
            assert!(stored(&stage).await? == first, "round {round} grows");
        }
        assert_eq!(model.passages(), read, "round {round}");
        assert_eq!(
            stage.counts(&meaning, page).await?.1,
            1,
            "five times the same"
        );
    }
    stage.end(meaning).await
}

/// Whatever is wrong with one page, the others are read, and it is tried again.
#[tokio::test]
async fn a_page_that_cannot_be_stored_keeps_nobody_waiting() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    for sql in [
        "CREATE TABLE kept_out (page_id UUID)",
        "CREATE FUNCTION keep_out() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
           IF EXISTS (SELECT 1 FROM kept_out k WHERE k.page_id = NEW.page_id) THEN
             RAISE 'as the test wants it' USING ERRCODE = 'P0001';
           END IF; RETURN NEW; END $$",
        "CREATE TRIGGER keep_out BEFORE INSERT ON page_meaning FOR EACH ROW EXECUTE FUNCTION keep_out()",
    ] {
        stage.test_db.run(sql, &[]).await?;
    }
    let keep_out = "INSERT INTO kept_out VALUES ($1::uuid)";
    stage.test_db.run(keep_out, &[&page.0.to_string()]).await?;
    let meaning = stage.begin(ModelSource::Ready(Arc::new(MockModel::new())));
    let left = "SELECT id::text FROM pages p WHERE trashed_at IS NULL
                   AND NOT EXISTS (SELECT 1 FROM page_meaning m WHERE m.page_id = p.id)";
    until("all others are read", async || {
        Ok(stage.test_db.texts(left, &[]).await? == [Some(page.0.to_string())])
    })
    .await?;
    stage.test_db.run("DELETE FROM kept_out", &[]).await?;
    stage.settle(&meaning).await?;
    stage.end(meaning).await
}

/// The disk of the database has lost a block of the table, or of what is kept beside it. Postgres gives every statement up
/// that comes by it.
#[tokio::test]
async fn what_the_disk_has_lost_is_in_the_way_of_nothing_else() -> Result<()> {
    for is_beside in [false, true] {
        let stage = Stage::new().await?;
        let (workspace, page) = (stage.world.a.id, stage.pages.child);
        let tree = Tree::new(&stage.test_db, &stage.world.a);
        // So many that the table has several blocks, and one page of which something is kept beside it.
        tree.many(stage.pages.root, 100).await?;
        let meaning = stage.started(&Arc::new(MockModel::new())).await?;
        let sections: Vec<Block> = (0..30).map(|n| heading(&format!("Part {n}"))).collect();
        stage.write(&meaning, page, &sections).await?;
        meaning.stop().await;
        let table = "SELECT CASE WHEN $1 = 'true' THEN reltoastrelid ELSE oid END::regclass::text
                       FROM pg_class WHERE relname = 'page_meaning'";
        let table = stage
            .test_db
            .texts(table, &[&is_beside.to_string()])
            .await?;
        let table = table[0].clone().context("no table")?;
        // The first one has room for new rows, so Postgres would want to write each of them there, and could not.
        let block = if is_beside { 0 } else { 1 };
        stage.test_db.break_block(&table, block).await?;
        let new = tree.page(stage.pages.team.top(), "A new page").await?;
        let meaning = stage.begin(ModelSource::Ready(Arc::new(MockModel::new())));
        until("the new page is read", async || {
            Ok(stage.counts(&meaning, new).await.is_ok())
        })
        .await?;
        // Whatever is lost is as good as never read, and all others are given to whoever searches.
        let all = "SELECT id::text FROM pages WHERE workspace_id = $1::uuid AND trashed_at IS NULL";
        let all = stage
            .test_db
            .texts(all, &[&workspace.0.to_string()])
            .await?;
        let all = all.into_iter().flatten().map(|id| Ok(PageId(id.parse()?)));
        let all: Vec<PageId> = all.collect::<Result<_>>()?;
        let mut known = Vec::new();
        while let Some(left) = all.get(known.len()..).filter(|left| !left.is_empty()) {
            known.extend(meaning.scan(workspace, of_mock()).texts(left).await?);
        }
        let read = known.iter().flatten().count();
        assert!(read >= 60 && read < all.len(), "{read} of {}", all.len());
        stage.end(meaning).await?;
    }
    Ok(())
}

/// Whoever searches again finds all in memory: also that nothing is known of a page.
#[tokio::test]
async fn the_second_search_asks_the_database_nothing() -> Result<()> {
    let stage = Stage::new().await?;
    let (workspace, p) = (stage.world.a.id, &stage.pages);
    let meaning = stage.started(&Arc::new(MockModel::new())).await?;
    let nobody = PageId::generate();
    let pages = [p.child, nobody, p.restricted, p.extended];
    let scan = meaning.scan(workspace, of_mock());
    let first = (scan.texts(&pages).await?, scan.comments(&pages).await?);
    let known: Vec<bool> = first.0.iter().map(Option::is_some).collect();
    assert_eq!(known, [true, false, true, true]);
    let away = "ALTER TABLE page_meaning RENAME TO nowhere";
    stage.test_db.run(away, &[]).await?;
    let scan = meaning.scan(workspace, of_mock());
    assert_eq!(
        (scan.texts(&pages).await?, scan.comments(&pages).await?),
        first
    );
    assert!(scan.texts(&[p.root]).await.is_err());
    stage.end(meaning).await
}

/// A workspace that somebody has made while commits were missed.
#[tokio::test]
async fn whoever_has_missed_something_looks_for_new_workspaces() -> Result<()> {
    let stage = Stage::new().await?;
    let meaning = stage.started(&Arc::new(MockModel::new())).await?;
    let shared = &meaning.shared;
    shared.queue().forget(stage.world.b.id);
    PageWorld::create(&stage.test_db, &stage.world.b).await?;
    super::listen::begin_anew(shared);
    shared.more.notify_one();
    stage.settle(&meaning).await?;
    stage.end(meaning).await
}

/// Somebody with many questions is before nobody else for longer than one of them takes.
#[tokio::test]
async fn whoever_asks_a_lot_keeps_nobody_else_waiting() -> Result<()> {
    let stage = Stage::new().await?;
    let model = Arc::new(MockModel::new());
    let meaning = stage.started(&model).await?;
    let (many, one) = (UserId::generate(), UserId::generate());
    let workspace = stage.world.a.id;
    model.shut();
    let mut asking = tokio::task::JoinSet::new();
    let ask = |asker, asked: &str| {
        let (meaning, asked) = (meaning.clone(), asked.to_owned());
        async move { (asker, meaning.query(asker, workspace, asked).await.is_ok()) }
    };
    for _ in 0..6 {
        asking.spawn(ask(many, "a lot"));
    }
    until("the first is asked", async || Ok(model.queries() == 1)).await?;
    asking.spawn(ask(one, "a word"));
    until("everybody waits", async || {
        Ok(meaning.shared.asking.waiting() == 5)
    })
    .await?;
    model.open();
    let mut order = Vec::new();
    while let Some(done) = asking.join_next().await {
        order.push(done?);
    }
    assert!(order.iter().all(|(_, is_read)| *is_read));
    let place = order.iter().position(|(asker, _)| *asker == one);
    assert!(place < Some(3), "{place:?}");
    stage.end(meaning).await
}

/// A page whose numbers are damaged, and Postgres does not take them away: the others are compared all the same, and it is
/// read again.
#[tokio::test]
async fn what_is_damaged_and_stays_is_in_nobodys_way() -> Result<()> {
    let stage = Stage::new().await?;
    let (workspace, p) = (stage.world.a.id, &stage.pages);
    let meaning = stage.started(&Arc::new(MockModel::new())).await?;
    for sql in [
        "CREATE FUNCTION stays() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE 'it stays'; END $$",
        "CREATE TRIGGER stays BEFORE DELETE ON page_meaning FOR EACH ROW EXECUTE FUNCTION stays()",
    ] {
        stage.test_db.run(sql, &[]).await?;
    }
    let damage = "UPDATE page_meaning SET of_text = set_byte(of_text, 30, get_byte(of_text, 30) # 1) WHERE page_id = $1::uuid";
    stage.test_db.run(damage, &[&p.child.0.to_string()]).await?;
    let found = meaning
        .scan(workspace, of_mock())
        .texts(&[p.child, p.extended])
        .await?;
    assert!(found[0].is_none() && found[1].is_some());
    until("it was read again", async || {
        let found = meaning.scan(workspace, of_mock()).texts(&[p.child]).await?;
        Ok(found[0].is_some())
    })
    .await?;
    stage.end(meaning).await
}
