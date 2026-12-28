//! Snapshots, the clean-up of the log, revisions, and what was left undone.

use std::collections::HashMap;

use anyhow::{Context as _, Result};
use uuid::Uuid;
use zettel_api::{PageId, VersionCause};
use zettel_collab::{Generation, LogEntry, LogSeq, WriterEpoch};
use zettel_db::DbError;
use zettel_db::body::{
    Damage, DamagedBody, Needs, NewRevision, NewSnapshot, PageContent, Projection, ReadBody,
};
use zettel_doc::engine::{ClientId, DocEngine as _};
use zettel_test_support::fixtures::paragraph;
use zettel_test_support::open_page::{lines, load};

use super::support::{FIRST, Server, end, whole};

/// The snapshot of everything that was read.
fn snapshot_of(read: &ReadBody, replaces: u32) -> Result<NewSnapshot> {
    Ok(NewSnapshot {
        generation: read.body.generation,
        replaces: LogSeq::new(replaces),
        through: read.last,
        snapshot: load(&read.content, ClientId::random())?.encode_snapshot()?,
    })
}

async fn store(server: &Server, page: PageId, new: &NewSnapshot) -> Result<bool> {
    let body = server.body(page).await?;
    Ok(server
        .db()
        .store_snapshot(server.writer(), &body, new)
        .await?)
}

#[tokio::test]
async fn a_snapshot_takes_the_place_of_the_very_one_it_was_made_from() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    let content = server.lines(page).await?;
    let read = server.read(page).await?;
    let new = snapshot_of(&read, 0)?;

    for wrong in [
        // Another one is stored, or the page has another document.
        NewSnapshot {
            replaces: LogSeq::new(1),
            ..new.clone()
        },
        NewSnapshot {
            generation: Generation::new(2),
            ..new.clone()
        },
        // It says that it has more than there is, or something else, or nothing new.
        NewSnapshot {
            through: LogEntry {
                seq: LogSeq::new(3),
                ..new.through
            },
            ..new.clone()
        },
        NewSnapshot {
            through: LogEntry {
                writer: WriterEpoch(Uuid::now_v7()),
                ..new.through
            },
            ..new.clone()
        },
        NewSnapshot {
            through: LogEntry {
                seq: LogSeq::START,
                ..new.through
            },
            ..new.clone()
        },
    ] {
        assert!(!store(&server, page, &wrong).await?, "{wrong:?}");
    }
    assert_eq!(
        server.read(page).await?.content.log.len(),
        2,
        "nothing has changed"
    );

    assert!(store(&server, page, &new).await?);
    let after = server.read(page).await?;
    assert_eq!((after.content.log.len(), after.last), (0, read.last));
    assert_eq!(server.lines(page).await?, content);
    assert_eq!(
        server.log(page).await?.len(),
        2,
        "for browsers that come back"
    );
    assert!(!store(&server, page, &new).await?, "it is there already");
    server.close().await
}

/// The page has started over while it was made. The entries of the old document are still there, and the old
/// content must not take the place of the new.
#[tokio::test]
async fn a_snapshot_of_the_old_document_comes_too_late() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    let new = snapshot_of(&server.read(page).await?, 0)?;
    server
        .run(
            "UPDATE page_doc SET generation = 2 WHERE page_id = $1",
            page,
        )
        .await?;
    assert!(!store(&server, page, &new).await?);
    assert_eq!(server.lines(page).await?, [""; 0]);
    server.close().await
}

/// It is made while people go on typing.
#[tokio::test]
async fn entries_that_came_while_a_snapshot_was_made_stay_after_it() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    let new = snapshot_of(&server.read(page).await?, 0)?;
    server.write(page, &["Meanwhile"]).await?;
    assert!(store(&server, page, &new).await?);
    let expected = ["Meanwhile", "The first line", "The second line"];
    assert_eq!(server.lines(page).await?, expected);
    server.close().await
}

#[tokio::test]
async fn a_body_that_cannot_be_read_gets_no_snapshot() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    let new = snapshot_of(&server.read(page).await?, 0)?;
    let body = server.body(page).await?;
    let damaged = DamagedBody {
        generation: FIRST,
        damage: Damage::Log,
    };
    let mark = async |damaged| {
        server
            .db()
            .mark_damaged(server.writer(), &body, damaged)
            .await
    };
    assert!(mark(damaged).await?);
    assert!(!store(&server, page, &new).await?);
    // What was found first stays, and another document has nothing to do with it.
    assert!(
        mark(DamagedBody {
            damage: Damage::Gap,
            ..damaged
        })
        .await?
    );
    assert!(
        !mark(DamagedBody {
            generation: Generation::new(2),
            ..damaged
        })
        .await?
    );
    let word = "SELECT damage FROM page_doc WHERE page_id = $1::uuid";
    let word = server.test_db.texts(word, &[&page.0.to_string()]).await?;
    assert_eq!(word, [Some("log".to_owned())]);
    server.close().await
}

/// Entries of `child`: two in the first document, and those of the `shared` page beside them.
#[tokio::test]
async fn the_clean_up_takes_only_what_is_old_and_needed_by_nobody() -> Result<()> {
    let server = Server::start().await?;
    let pages = &server.pages;
    let (db, writer) = (server.db(), server.writer());
    // Two entries in a snapshot, and one after it.
    let new = snapshot_of(&server.read(pages.child).await?, 0)?;
    server.write(pages.child, &["Three"]).await?;
    assert!(store(&server, pages.child, &new).await?);
    assert_eq!(db.clean_log(writer).await?, 0, "they are not old");

    let age = "UPDATE page_doc_update SET created_at = now() - interval '7 days 1 minute'
                WHERE page_id = $1";
    server.run(age, pages.child).await?;
    server.run(age, pages.shared).await?;
    server
        .run(
            "UPDATE page_doc_update SET created_at = now() - interval '6 days 23 hours'
              WHERE page_id = $1 AND seq = 2",
            pages.child,
        )
        .await?;
    assert_eq!(db.clean_log(writer).await?, 1);
    assert_eq!(server.log(pages.child).await?, [(1, 2), (1, 3)]);
    assert_eq!(server.log(pages.shared).await?, [(1, 1)], "in no snapshot");
    assert_eq!(server.lines(pages.child).await?.len(), 3);

    // Both start over. What is damaged is kept.
    for page in [pages.child, pages.shared] {
        server.run(age, page).await?;
        server
            .run(
                "UPDATE page_doc SET generation = 2, snapshot_seq = 0 WHERE page_id = $1",
                page,
            )
            .await?;
    }
    server
        .run(
            "INSERT INTO page_doc_damaged (workspace_id, page_id, generation, snapshot, snapshot_seq, damage)
             SELECT workspace_id, page_id, 1, '', 0, 'log' FROM page_doc WHERE page_id = $1",
            pages.shared,
        )
        .await?;
    let clients = async || {
        let found =
            "SELECT p.title || c.generation FROM page_doc_client c JOIN pages p ON p.id = c.page_id
                      GROUP BY 1 ORDER BY 1";
        server.test_db.texts(found, &[]).await
    };
    assert_eq!(clients().await?.len(), 2);
    server
        .run(
            "INSERT INTO page_doc_client SELECT workspace_id, page_id, 2, 5, uuidv7() FROM page_doc
              WHERE page_id = $1",
            pages.child,
        )
        .await?;
    assert_eq!(db.clean_log(writer).await?, 2);
    assert_eq!(server.log(pages.child).await?, []);
    assert_eq!(server.log(pages.shared).await?, [(1, 1)]);
    let left = clients().await?;
    assert_eq!(
        left.len(),
        2,
        "of the new document, and of the one that is kept: {left:?}"
    );
    assert_eq!(db.clean_log(writer).await?, 0);
    server.close().await
}

/// The snapshot is broken, and all of the log is there. It is what is left of the page, so the clean-up may
/// not take it, however old it is.
#[tokio::test]
async fn the_log_of_a_page_that_cannot_be_read_is_kept() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    server.write(page, &["Told saved"]).await?;
    let new = snapshot_of(&server.read(page).await?, 0)?;
    assert!(store(&server, page, &new).await?);
    for sql in [
        "UPDATE page_doc SET damage = 'checksum' WHERE page_id = $1",
        "UPDATE page_doc_update SET created_at = now() - interval '8 days' WHERE page_id = $1",
    ] {
        server.run(sql, page).await?;
    }
    assert_eq!(server.db().clean_log(server.writer()).await?, 0);
    assert_eq!(server.log(page).await?.len(), 3);
    server.close().await
}

/// The clock of the server jumps ahead by a year and everything is old at once.
#[tokio::test]
async fn a_clock_that_jumps_deletes_nothing_that_is_only_in_the_log() -> Result<()> {
    let server = Server::start().await?;
    let before = server.lines(server.pages.child).await?;
    sqlx::query("UPDATE page_doc_update SET created_at = now() - interval '1 year'")
        .execute(server.test_db.pool())
        .await?;
    server.db().clean_log(server.writer()).await?;
    assert_eq!(server.lines(server.pages.child).await?, before);
    server.close().await
}

#[tokio::test]
async fn a_revision_is_kept_once_for_an_entry_with_who_wrote_it() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    let body = server.body(page).await?;
    let capture = async |at, cause, text: &str| {
        let content = PageContent::new(vec![paragraph(text)]);
        let revision = NewRevision { at, cause, content };
        server
            .db()
            .capture_revision(server.writer(), &body, &revision)
            .await
    };
    let first = end(&server.read(page).await?);
    let kept = capture(first, VersionCause::Auto, "one").await?;
    let kept = kept.context("the page is gone")?.version;
    // What was there already is now also the way back from something.
    for cause in [VersionCause::BeforeRestore, VersionCause::Auto] {
        let again = capture(first, cause, "again").await?;
        assert_eq!(again.context("the page is gone")?.version, kept);
    }

    // Two people, and the server itself.
    server.write(page, &["Three", "Four", "Five"]).await?;
    let admin = server.world.a.admin.id;
    for (seq, author) in [(4_i64, Some(admin.0)), (5, None)] {
        sqlx::query("UPDATE page_doc_update SET author_id = $3 WHERE page_id = $1 AND seq = $2")
            .bind(page.0)
            .bind(seq)
            .bind(author)
            .execute(server.test_db.pool())
            .await?;
    }
    server
        .run("UPDATE pages SET title = 'Renamed' WHERE id = $1", page)
        .await?;
    // The clock that makes the ids was set back since the first one.
    server
        .run("UPDATE page_revision SET id = 'ffffffff-ffff-7fff-bfff-ffffffffffff' WHERE page_id = $1", page)
        .await?;
    let last = end(&server.read(page).await?);
    capture(last, VersionCause::BeforeReplace, "two").await?;
    let kept: Vec<(i64, String, String, String, Vec<Uuid>)> = sqlx::query_as(
        "SELECT seq, cause, title, blocks::text, contributors FROM page_revision
          WHERE page_id = $1 ORDER BY seq",
    )
    .bind(page.0)
    .fetch_all(server.test_db.pool())
    .await?;
    let [one, two] = &kept[..] else {
        anyhow::bail!("not two: {kept:?}");
    };
    assert_eq!(
        (one.0, one.1.as_str(), one.2.as_str()),
        (2, "before_restore", "Budget")
    );
    assert_eq!(one.4, [server.member().0]);
    assert_eq!(
        (two.0, two.1.as_str(), two.2.as_str()),
        (5, "before_replace", "Renamed")
    );
    let mut both = [server.member().0, admin.0];
    both.sort_unstable();
    assert_eq!(two.4, both);
    assert!(two.3.contains("two"), "{}", two.3);

    let good = server
        .db()
        .last_good(&body)
        .await?
        .context("two revisions")?;
    assert_eq!(good.version.on(page), last.into());
    server.close().await
}

/// Somebody typed before the page could be replaced, so the version is not the way back from anything.
#[tokio::test]
async fn a_version_that_was_kept_for_nothing_is_taken_back() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    let body = server.body(page).await?;
    let (db, writer) = (server.db(), server.writer());
    let at = end(&server.read(page).await?);
    let capture = async |cause| {
        let content = PageContent::new(vec![paragraph("one")]);
        let revision = NewRevision { at, cause, content };
        let kept = db.capture_revision(writer, &body, &revision).await?;
        kept.context("the page is gone")
    };
    let causes = async || {
        let causes = "SELECT cause FROM page_revision WHERE page_id = $1::uuid";
        let causes = server.test_db.texts(causes, &[&page.0.to_string()]).await?;
        anyhow::Ok(causes.into_iter().flatten().collect::<Vec<_>>())
    };
    let kept = capture(VersionCause::BeforeRestore).await?;
    db.forget_revision(writer, &body, kept).await?;
    assert_eq!(causes().await?, [""; 0]);

    capture(VersionCause::Auto).await?;
    let kept = capture(VersionCause::BeforeRestore).await?;
    assert_eq!(causes().await?, ["before_restore"]);
    db.forget_revision(writer, &body, kept).await?;
    assert_eq!(causes().await?, ["auto"]);

    // The page starts over at that moment, which is why the change is refused. What was there is in no other version.
    let kept = capture(VersionCause::BeforeRestore).await?;
    capture(VersionCause::BeforeRestart).await?;
    db.forget_revision(writer, &body, kept).await?;
    assert_eq!(causes().await?, ["before_restart"]);
    server.test_db.run("DELETE FROM page_revision", &[]).await?;
    let kept = capture(VersionCause::BeforeReplace).await?;
    capture(VersionCause::BeforeRestart).await?;
    db.forget_revision(writer, &body, kept).await?;
    assert_eq!(causes().await?, ["before_restart"]);
    server.test_db.run("DELETE FROM page_revision", &[]).await?;

    // It is the way back from a replacement that did happen.
    capture(VersionCause::BeforeReplace).await?;
    let kept = capture(VersionCause::BeforeRestore).await?;
    db.forget_revision(writer, &body, kept).await?;
    assert_eq!(causes().await?, ["before_replace"]);
    server.close().await
}

#[tokio::test]
async fn the_newest_content_that_can_be_read_is_offered() -> Result<()> {
    let server = Server::start().await?;
    let last_good = async |page| {
        let body = server.body(page).await?;
        anyhow::Ok(server.db().last_good(&body).await?)
    };
    let damaged = server.bodies.damaged;
    let good = last_good(damaged).await?.context("both are there")?;
    assert_eq!(good.version.on(damaged), server.bodies.last_good);
    assert_eq!(good.blocks[0].content, paragraph("What was here").content);
    assert_eq!(last_good(server.pages.restricted).await?, None);

    // A revision is newer than the projection, by its entry, and then by its document.
    for (sql, generation, seq) in [
        ("UPDATE page_revision SET seq = 5 WHERE page_id = $1", 1, 5),
        (
            "UPDATE page_projection SET seq = 9 WHERE page_id = $1",
            1,
            9,
        ),
        (
            "UPDATE page_revision SET generation = 2, seq = 0 WHERE page_id = $1",
            2,
            0,
        ),
        (
            "UPDATE page_projection SET generation = 2, seq = 0 WHERE page_id = $1",
            2,
            0,
        ),
        // Written by a version whose blocks this one does not know.
        (
            "UPDATE page_projection SET generation = 3, blocks = '[{\"no\": 1}]' WHERE page_id = $1",
            2,
            0,
        ),
    ] {
        server.run(sql, damaged).await?;
        let (g, s, _) = last_good(damaged)
            .await?
            .context("one is there")?
            .version
            .on(damaged)
            .parts();
        assert_eq!((g, s), (generation, seq), "{sql}");
    }
    server
        .run(
            "UPDATE page_revision SET blocks = '1' WHERE page_id = $1",
            damaged,
        )
        .await?;
    let none = last_good(damaged).await?;
    assert_eq!(none, None, "there is something, and nobody can read it");
    server.close().await
}

#[tokio::test]
async fn a_server_that_starts_finds_the_pages_that_are_not_settled() -> Result<()> {
    let server = Server::start().await?;
    let pages = &server.pages;
    let behind = async || {
        let mut found = HashMap::new();
        let mut after = None;
        // One at a time.
        while let [page] = server.db().bodies_behind(after, 1).await?[..] {
            after = Some(page.body.page_id());
            assert!(found.insert(page.body.page_id(), page.needs).is_none());
        }
        anyhow::Ok(found)
    };
    // Never projected; and a note, whatever else is missing. Not those that are projected or damaged.
    let mut expected = HashMap::from([(pages.child, Needs::Settling), (pages.shared, Needs::Room)]);
    assert_eq!(behind().await?, expected);
    // One that cannot be read cannot be settled either.
    for (set, is_listed) in [
        (
            "UPDATE page_doc SET damage = 'log' WHERE page_id = $1",
            false,
        ),
        ("UPDATE page_doc SET damage = NULL WHERE page_id = $1", true),
    ] {
        server.run(set, pages.child).await?;
        assert_eq!(
            behind().await?.contains_key(&pages.child),
            is_listed,
            "{set}"
        );
    }

    server
        .run(
            "UPDATE page_projection SET projector_version = 0 WHERE page_id = $1",
            pages.extended,
        )
        .await?;
    server.write(pages.root, &["More"]).await?;
    expected.insert(pages.extended, Needs::Settling);
    expected.insert(pages.root, Needs::Settling);
    assert_eq!(behind().await?, expected);

    // The page with a note is projected as well, and still needs its room.
    for page in [pages.extended, pages.root, pages.child, pages.shared] {
        let body = server.body(page).await?;
        let read = whole(server.db().read_body(&body).await?)?;
        let blocks = lines(&read.content)?
            .iter()
            .map(|line| paragraph(line))
            .collect();
        let content = PageContent::new(blocks);
        let projection = Projection {
            at: end(&read),
            content,
        };
        let stored = server
            .db()
            .store_projection(server.writer(), &body, &projection);
        assert!(stored.await?);
    }
    let expected = HashMap::from([(pages.shared, Needs::Room)]);
    assert_eq!(behind().await?, expected);
    server.close().await
}

/// Whatever a server writes in the background, it writes no more once there is another one.
#[tokio::test]
async fn a_server_that_was_replaced_settles_nothing() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    let body = server.body(page).await?;
    let read = server.read(page).await?;
    let snapshot = snapshot_of(&read, 0)?;
    server
        .test_db
        .run("UPDATE server_writer SET epoch = uuidv7()", &[])
        .await?;
    let (db, writer) = (server.db(), server.writer());
    let revision = NewRevision {
        at: end(&read),
        cause: VersionCause::Auto,
        content: PageContent::new(Vec::new()),
    };
    let projection = Projection {
        at: end(&read),
        content: PageContent::new(Vec::new()),
    };
    let damaged = DamagedBody {
        generation: FIRST,
        damage: Damage::Log,
    };
    let refused = [
        db.store_snapshot(writer, &body, &snapshot).await.err(),
        db.store_projection(writer, &body, &projection).await.err(),
        db.capture_revision(writer, &body, &revision).await.err(),
        db.mark_damaged(writer, &body, damaged).await.err(),
        db.clean_log(writer).await.err(),
    ];
    for error in refused {
        let error = error.context("it was done")?;
        let DbError::Internal(cause) = &error else {
            anyhow::bail!("{error:?}");
        };
        assert!(cause.is::<zettel_db::body::Fenced>(), "{error:?}");
    }
    server.close().await
}
