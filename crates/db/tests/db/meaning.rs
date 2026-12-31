//! What pages mean: which ones a model has to read, what it gets, and what is stored of it.

use anyhow::{Context as _, Result};
use zettel_api::PageId;
use zettel_db::Walk;
use zettel_db::meaning::{NewMeaning, PageToRead};
use zettel_meaning::{CutPiece, MadeBy, PagePassages, Passage, PassageVector, Passages, cut_page};
use zettel_test_support::fixtures::{Bodies, Comments, paragraph, words};

use crate::tree::support::Stage;

fn made_by(model: &str) -> MadeBy {
    MadeBy::model(&[model])
}

/// What a model could have made of a page.
fn passages(page: &PageToRead) -> PagePassages {
    let comments = page.comments.iter().map(String::as_str);
    let pieces = cut_page(&page.title, page.text.lines(), comments);
    PagePassages {
        text: made_of(&pieces.text),
        comments: made_of(&pieces.comments),
    }
}

fn made_of<K: Copy>(pieces: &[CutPiece<K>]) -> Passages<K> {
    let numbers: Vec<f32> = (0_u16..384).map(|n| f32::from(n % 7) - 3.0).collect();
    let passages = pieces.iter().map(|piece| Passage {
        hash: piece.hash,
        vector: PassageVector::of(&numbers).unwrap(),
    });
    Passages(passages.collect())
}

struct Library {
    stage: Stage,
}

impl Library {
    async fn new() -> Result<Self> {
        Ok(Self {
            stage: Stage::new().await?,
        })
    }

    async fn unread(&self, model: &str) -> Result<Vec<PageId>> {
        let db = &self.stage.db;
        Ok(db
            .pages_without_meaning(self.stage.world.a.id, made_by(model), 100)
            .await?)
    }

    async fn to_read(&self, page: PageId) -> Result<PageToRead> {
        let db = &self.stage.db;
        let read = db.page_to_read(self.stage.world.a.id, page, made_by("one"));
        read.await?.context("no such page")
    }

    /// Reads a page and stores what came of it.
    async fn read(&self, page: PageId) -> Result<PagePassages> {
        let read = self.to_read(page).await?;
        let passages = passages(&read);
        let new = NewMeaning {
            version: read.version,
            made_by: made_by("one"),
            passages: &passages,
        };
        let db = &self.stage.db;
        assert!(db.store_meaning(self.stage.world.a.id, page, new).await?);
        Ok(passages)
    }

    async fn run(&self, sql: &'static str, page: PageId) -> Result<()> {
        let changed = self.stage.test_db.run(sql, &[&page.0.to_string()]).await?;
        assert!(changed > 0, "{sql}");
        Ok(())
    }
}

#[tokio::test]
async fn a_model_reads_each_page_once_and_again_when_it_is_another() -> Result<()> {
    let library = Library::new().await?;
    let (stage, page) = (&library.stage, library.stage.pages.child);
    let (db, a) = (&stage.db, &stage.world.a);
    let bodies = Bodies::new(&stage.test_db, a).await?;
    bodies
        .write(page, &[paragraph("First line"), paragraph("second")])
        .await?;
    let comments = Comments::new(&stage.test_db, a);
    let (thread, _) = comments
        .thread(page, &a.owner, &words("Who has the key?"))
        .await?;
    comments
        .answer((page, thread), &a.member, &words("It is on the hook."))
        .await?;

    let edited = "UPDATE pages SET updated_at = now() + interval '1 hour' WHERE id = $1::uuid";
    library.run(edited, page).await?;
    let unread = library.unread("one").await?;
    assert_eq!(unread.first(), Some(&page), "the last edited comes first");
    assert!(!unread.contains(&stage.pages.trashed));
    let newest = db.pages_without_meaning(a.id, made_by("one"), 1).await?;
    assert_eq!(newest, [page]);

    let read = library.to_read(page).await?;
    assert!(!read.is_read && read.before.is_none());
    let lines: Vec<&str> = read.text.lines().map(|line| line.text).collect();
    assert_eq!(
        (read.title.as_str(), lines),
        ("Budget", vec!["First line", "second"])
    );
    assert_eq!(read.comments, ["It is on the hook.", "Who has the key?"]);

    let passages = library.read(page).await?;
    assert_eq!((passages.text.0.len(), passages.comments.0.len()), (1, 2));
    assert!(!library.unread("one").await?.contains(&page));
    assert!(library.unread("another").await?.contains(&page));
    let read = library.to_read(page).await?;
    assert!(read.is_read && read.before.as_ref() == Some(&passages));
    let found = db
        .meanings(a.id, &[page, stage.pages.root], made_by("one"))
        .await?;
    assert_eq!(found.pages, [(page, passages.clone())]);
    let other = db.meanings(a.id, &[page], made_by("another")).await?;
    assert_eq!(other.pages, []);

    // A tag, or another place: the same pieces, and only the version is another one.
    let another = "UPDATE pages SET search_version = gen_random_uuid() WHERE id = $1::uuid";
    library.run(another, page).await?;
    assert!(library.unread("one").await?.contains(&page));
    let read = library.to_read(page).await?;
    assert!(!read.is_read && read.before.as_ref() == Some(&passages));
    db.keep_meaning(a.id, page, read.version, made_by("one"))
        .await?;
    assert!(library.to_read(page).await?.is_read);
    library.stage.close().await
}

#[tokio::test]
async fn nothing_is_known_of_a_page_that_is_gone() -> Result<()> {
    let library = Library::new().await?;
    let (stage, page) = (&library.stage, library.stage.pages.extended);
    let (db, a) = (&stage.db, stage.world.a.id);
    let passages = library.read(page).await?;
    let read = library.to_read(page).await?;
    db.trash_page(&stage.owner, page).await?;
    assert!(db.page_to_read(a, page, made_by("one")).await?.is_none());
    assert_eq!(db.meanings(a, &[page], made_by("one")).await?.pages, []);
    let new = NewMeaning {
        version: read.version,
        made_by: made_by("one"),
        passages: &passages,
    };
    assert!(!db.store_meaning(a, page, new).await?);
    // In another workspace it never was.
    assert!(!db.store_meaning(stage.world.b.id, page, new).await?);
    library
        .run("DELETE FROM pages WHERE id = $1::uuid", page)
        .await?;
    let left = stage
        .test_db
        .texts("SELECT count(*)::text FROM page_meaning", &[])
        .await?;
    assert_eq!(left, [Some("0".to_owned())]);
    library.stage.close().await
}

/// The numbers say much of a text, and are not the text.
#[tokio::test]
async fn what_is_stored_has_no_word_of_the_page_and_is_known_when_it_is_damaged() -> Result<()> {
    let library = Library::new().await?;
    let (stage, page) = (&library.stage, library.stage.pages.child);
    let (db, a) = (&stage.db, stage.world.a.id);
    library.read(page).await?;
    library.read(stage.pages.root).await?;
    let stored =
        "SELECT encode(of_text, 'escape') || encode(of_comments, 'escape') FROM page_meaning
                   WHERE page_id = $1::uuid";
    let stored = stage.test_db.texts(stored, &[&page.0.to_string()]).await?;
    assert!(!stored[0].as_ref().context("nothing")?.contains("Budget"));

    let look = async || -> Result<(u64, Vec<PageId>)> {
        let mut walk = Walk::through(a);
        let (mut looked_at, mut damaged) = (0, Vec::new());
        while let Some(part) = db.inspect_meanings(&mut walk, 1).await? {
            looked_at += part.looked_at;
            damaged.extend(part.damaged);
        }
        Ok((looked_at, damaged))
    };
    assert_eq!(look().await?, (2, Vec::new()));
    let damage =
        "UPDATE page_meaning SET of_text = set_byte(of_text, 30, get_byte(of_text, 30) # 1)
                   WHERE page_id = $1::uuid";
    library.run(damage, page).await?;
    assert_eq!(look().await?, (2, vec![page]));
    let found = db
        .meanings(a, &[page, stage.pages.root], made_by("one"))
        .await?;
    assert_eq!((found.pages.len(), found.damaged), (1, vec![page]));
    let read = library.to_read(page).await?;
    assert!(!read.is_read && read.before.is_none());
    db.forget_meanings(a, &[page]).await?;
    assert!(library.unread("one").await?.contains(&page));
    library.stage.close().await
}
