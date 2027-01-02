//! What pages mean: which ones a model has to read, what it gets, and what is stored of it.

use std::collections::HashSet;

use anyhow::{Context as _, Result};
use zettel_api::PageId;
use zettel_db::Walk;
use zettel_db::meaning::{NewMeaning, PageToRead, ReadSpaces};
use zettel_meaning::{
    CutPiece, MadeBy, OfText, PagePassages, PassageVector, Passages, Size, cut_page,
};
use zettel_test_support::fixtures::{Bodies, Comments, Tree, paragraph, words};

use crate::tree::support::Stage;

fn made_by(model: &str) -> MadeBy {
    MadeBy::model(Size::BUILT_IN, &[model])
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
    let mut passages = Passages::none(made_by("one"));
    let vector = PassageVector::of(made_by("one"), &numbers).unwrap();
    for piece in pieces {
        passages.push(piece.hash, &vector).unwrap();
    }
    passages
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
            .pages_without_meaning(
                self.stage.world.a.id,
                (made_by(model), ReadSpaces::All),
                1_000,
            )
            .await?)
    }

    /// By all parts.
    async fn damaged(&self) -> Result<Vec<PageId>> {
        let (db, workspace) = (&self.stage.db, self.stage.world.a.id);
        let (mut after, mut damaged) = (None, Vec::new());
        while let Some((last, some)) = db.damaged_meanings(workspace, after).await? {
            after = Some(last);
            damaged.extend(some);
        }
        Ok(damaged)
    }

    async fn to_read(&self, page: PageId) -> Result<PageToRead> {
        let db = &self.stage.db;
        let read = db.page_to_read(
            self.stage.world.a.id,
            page,
            (made_by("one"), ReadSpaces::All),
        );
        read.await?.context("no such page")
    }

    async fn texts(
        &self,
        pages: &[PageId],
        model: &str,
    ) -> Result<Vec<(PageId, Passages<OfText>)>> {
        let (db, workspace) = (&self.stage.db, self.stage.world.a.id);
        let found = db.text_meanings(workspace, pages, made_by(model), 1 << 20);
        let read = found.await?.pages.into_iter().map(|(page, stored)| {
            let read = stored.read(made_by(model))?;
            Ok((page, read.context("of another model")?))
        });
        read.collect()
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
    let reader = (made_by("one"), ReadSpaces::All);
    let newest = db.pages_without_meaning(a.id, reader, 1).await?;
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
    assert_eq!((passages.text.len(), passages.comments.len()), (1, 2));
    assert!(!library.unread("one").await?.contains(&page));
    assert!(library.unread("another").await?.contains(&page));
    let read = library.to_read(page).await?;
    assert!(read.is_read && read.before.as_ref() == Some(&passages));
    let found = library.texts(&[page, stage.pages.root], "one").await?;
    assert_eq!(found, [(page, passages.text.clone())]);
    assert_eq!(library.texts(&[page], "another").await?, []);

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
    assert!(
        db.page_to_read(a, page, (made_by("one"), ReadSpaces::All))
            .await?
            .is_none()
    );
    assert_eq!(library.texts(&[page], "one").await?, []);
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

/// A model can give ten times as many numbers as another one, and `zettel verify` has no more memory for that.
#[tokio::test]
async fn few_pages_are_looked_at_together_if_there_is_much_of_each() -> Result<()> {
    let library = Library::new().await?;
    let (stage, a) = (&library.stage, library.stage.world.a.id);
    let pages = [stage.pages.root, stage.pages.child, stage.pages.shared];
    for page in pages {
        library.read(page).await?;
    }
    for (bytes, parts) in [
        (8, vec![3]),
        (2 << 20, vec![2, 1]),
        (5 << 20, vec![1, 1, 1]),
    ] {
        let much = "UPDATE page_meaning SET of_comments = '', of_text = decode(repeat('ab', $1::text::int), 'hex')";
        stage.test_db.run(much, &[&bytes.to_string()]).await?;
        let (mut walk, mut looked_at) = (Walk::through(a), Vec::new());
        while let Some(part) = stage.db.inspect_meanings(&mut walk, 500).await? {
            looked_at.push(part.looked_at);
        }
        assert_eq!(looked_at, parts, "{bytes}");
    }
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
    let pages = [page, stage.pages.root];
    let found = db.text_meanings(a, &pages, made_by("one"), 1 << 20).await?;
    let read = found
        .pages
        .iter()
        .map(|(page, it)| (*page, it.read(made_by("one"))));
    for (found, read) in read {
        assert_eq!(read.is_err(), found == page);
    }
    assert_eq!(library.damaged().await?, [page]);
    let read = library.to_read(page).await?;
    assert!(!read.is_read && read.before.is_none());
    db.forget_meanings(a, &[page]).await?;
    assert!(library.unread("one").await?.contains(&page));
    library.stage.close().await
}

/// Whoever asks about many pages gets as much as there is room for, and asks on. Who is told nothing of what people say asks
/// for nothing that has to do with it.
#[tokio::test]
async fn numbers_come_in_parts_of_so_many_bytes() -> Result<()> {
    let library = Library::new().await?;
    let (stage, p) = (&library.stage, &library.stage.pages);
    let (db, a) = (&stage.db, stage.world.a.id);
    for page in [p.root, p.child, p.extended] {
        library.read(page).await?;
    }
    // One of them, the diary, was never read.
    let pages = [p.root, p.diary, p.child, p.extended];
    for (bytes, asked, count) in [(1, 2, 1), (407, 3, 2), (1 << 20, 4, 3)] {
        let found = db.text_meanings(a, &pages, made_by("one"), bytes).await?;
        assert_eq!((found.asked, found.pages.len()), (asked, count), "{bytes}");
    }
    let said = db.comment_meanings(a, &pages, made_by("one"), 1 << 20);
    assert_eq!(said.await?.pages.len(), 3);
    let (_, code) = crate::doors::sources()?
        .into_iter()
        .find(|(name, _)| name == "meaning/stored.rs")
        .context("no such file")?;
    let of_texts = code.split("pub async fn text_meanings").nth(1);
    let of_texts = of_texts.and_then(|it| it.split("pub async fn").next());
    assert!(
        !of_texts
            .context("no such function")?
            .contains("of_comments")
    );
    library.stage.close().await
}

/// See `Halves` in `meaning/walk.rs`. There are more pages than one statement looks at, and something is lost at both ends.
#[tokio::test]
async fn whatever_the_disk_has_lost_is_named_and_the_others_are_looked_at() -> Result<()> {
    let library = Library::new().await?;
    let (stage, page) = (&library.stage, library.stage.pages.child);
    let (db, a) = (&stage.db, stage.world.a.id);
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    tree.many(stage.pages.root, 600).await?;
    for page in library.unread("one").await? {
        library.read(page).await?;
    }
    library.read(page).await?;
    assert_eq!(library.unread("one").await?, []);
    let mut ids = library.stage.test_db.texts(
        "SELECT id::text FROM pages WHERE workspace_id = $1::uuid AND trashed_at IS NULL ORDER BY id",
        &[&a.0.to_string()],
    ).await?.into_iter().flatten().map(|id| Ok(PageId(id.parse()?))).collect::<Result<Vec<_>>>()?;
    let second_part = ids.split_off(500);
    stage.test_db.break_block("page_meaning", 0).await?;
    // They were read from the last one to the first, so this is one of those that come last.
    let near_the_end = "SELECT (pg_relation_size('page_meaning') / 8192 - 3)::text";
    let near_the_end = stage.test_db.texts(near_the_end, &[]).await?;
    let near_the_end = near_the_end[0].as_ref().context("no size")?.parse()?;
    stage
        .test_db
        .break_block("page_meaning", near_the_end)
        .await?;
    let lost = library.unread("one").await?;
    assert!(lost.len() > 10 && lost.len() < 90, "{}", lost.len());
    for part in [&ids, &second_part] {
        assert!(
            lost.iter().any(|page| part.contains(page)),
            "only one part has lost something"
        );
    }
    let damaged = library.damaged().await?;
    let set = |pages: &[PageId]| pages.iter().copied().collect::<HashSet<_>>();
    assert_eq!(set(&damaged), set(&lost));
    let read = db
        .page_to_read(a, lost[0], (made_by("one"), ReadSpaces::All))
        .await?;
    assert!(read.is_some_and(|read| read.before.is_none() && !read.is_read));
    library.stage.close().await
}

/// The pages of a model with many numbers are megabytes each dozen. Postgres writes down here how much each statement reads.
#[tokio::test]
async fn nobody_reads_the_numbers_of_hundreds_of_pages_at_once() -> Result<()> {
    let library = Library::new().await?;
    let (stage, a) = (&library.stage, &library.stage.world.a);
    Tree::new(&stage.test_db, a)
        .many(stage.pages.root, 60)
        .await?;
    for sql in [
        // As much as a page has with 64 pieces of 4,096 numbers.
        "INSERT INTO page_meaning (workspace_id, page_id, search_version, made_by, of_text, of_comments)
         SELECT workspace_id, id, search_version, decode(repeat('07', 16), 'hex'),
                decode(repeat('00', 263000), 'hex'), ''::bytea
           FROM pages WHERE trashed_at IS NULL",
        "ALTER TABLE page_meaning RENAME TO meaning_behind",
        "CREATE TABLE read_by (statement TEXT, at TIMESTAMPTZ, bytes BIGINT)",
        "CREATE FUNCTION noted(bytes BYTEA) RETURNS BYTEA LANGUAGE plpgsql AS $$ BEGIN
           INSERT INTO read_by VALUES (current_query(), statement_timestamp(), octet_length(bytes)); RETURN bytes; END $$",
        "CREATE VIEW page_meaning AS SELECT workspace_id, page_id, search_version, made_by,
                noted(of_text) AS of_text, of_comments FROM meaning_behind",
    ] {
        stage.test_db.run(sql, &[]).await?;
    }
    let damaged = library.damaged().await?;
    assert!(damaged.len() > 60, "none of it can be read");
    // How long a value is Postgres says without reading it.
    let most = "SELECT max(bytes)::text FROM (
                  SELECT sum(bytes) AS bytes FROM read_by WHERE statement NOT LIKE '%octet_length%' GROUP BY at) AS each";
    let most = stage.test_db.texts(most, &[]).await?;
    let most: usize = most[0].as_ref().context("nothing was read")?.parse()?;
    assert!(
        most > 1 << 20 && most <= 4 << 20,
        "{most} bytes in one statement"
    );
    library.stage.close().await
}
