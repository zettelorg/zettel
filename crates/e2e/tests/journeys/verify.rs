//! `zettel verify`: what whoever runs a server learns about what is stored, and how it ends.

use anyhow::{Result, ensure};
use zettel_api::NotificationKind;
use zettel_e2e::{Settings, Stage, until};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{BodyWorld, Comments, PageWorld, World, words};
use zettel_test_support::shell::Ran;

const SECRET: &str = "Not for the log";

pub(crate) async fn verify(settings: &Settings, arguments: &[&str]) -> Result<Ran> {
    let all: Vec<&str> = [&["verify"], arguments].concat();
    settings.run(&all).await
}

/// A workspace with pages of every kind, and no server.
pub(crate) async fn filled() -> Result<(TestDb, World, PageWorld, BodyWorld)> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let bodies = BodyWorld::create(&db, &world.a, &pages).await?;
    Ok((db, world, pages, bodies))
}

/// The page that the fixtures have broken.
const RECOVER: &str = "DELETE FROM page_doc WHERE damage IS NOT NULL";
const FORGET: &str = "DELETE FROM page_projection p WHERE NOT EXISTS
    (SELECT 1 FROM page_doc d WHERE d.page_id = p.page_id)";
const FORGET_OLD: &str = "DELETE FROM page_revision r WHERE NOT EXISTS
    (SELECT 1 FROM page_doc d WHERE d.page_id = r.page_id)";

#[tokio::test]
async fn a_whole_server_is_said_to_be_so_beside_the_running_one_and_without_a_title() -> Result<()>
{
    let stage = Stage::new().await?;
    let owner = stage.member(&stage.world.a.owner)?;
    owner.write_page(stage.pages.team.top(), SECRET).await?;
    let settings = stage.server.settings();
    let ran = verify(settings, &[]).await?;
    ensure!(ran.code == 0, "{ran:?}");
    let pages = stage
        .db
        .texts("SELECT count(*)::text FROM pages", &[])
        .await?;
    let pages = pages[0].clone().unwrap_or_default();
    let expected = format!(
        ". All of them can be read.\nPages: {pages}. All of them open.\nFiles: 0, 0 bytes. All of them are whole.\n"
    );
    assert!(
        ran.out.starts_with("Tables: ") && ran.out.ends_with(&expected),
        "{ran:?}"
    );
    assert_eq!((ran.out.lines().count(), ran.err.as_str()), (3, ""));
    stage.end().await
}

#[tokio::test]
async fn what_is_damaged_is_named_and_the_command_fails() -> Result<()> {
    let (db, world, pages, bodies) = filled().await?;
    let settings = Settings::new(&db.url())?;
    let ran = verify(&settings, &[]).await?;
    ensure!(ran.code == 1, "{ran:?}");
    let broken = format!("Page {}: its text cannot be read.\n", bodies.damaged.0);
    assert!(ran.out.contains(&broken), "{ran:?}");
    assert!(ran.out.contains("Cannot be opened: 1.\n"), "{ran:?}");
    assert!(ran.out.contains("All of them are whole."), "{ran:?}");
    // `child` and `shared`, which no server has looked after.
    assert!(ran.out.contains("still has work to do for: 2."), "{ran:?}");
    for sql in [RECOVER, FORGET, FORGET_OLD] {
        assert!(db.run(sql, &[]).await? > 0, "{sql}");
    }
    let ran = verify(&settings, &[]).await?;
    ensure!(ran.code == 0, "{ran:?}");

    // One fault after the other, with what is said about it. The files first: as long as every page opens, only they
    // make the command fail.
    let (child, root) = (pages.child.0.to_string(), pages.root.0.to_string());
    let file = bodies.file.0.to_string();
    let page = |id: &str, wrong: &str| format!("Page {id}: {wrong}.\n");
    let on = format!("File {file} on page {}", pages.extended.0);
    for (break_it, id, said) in [
        (
            "UPDATE blob_chunks SET data = set_byte(data, 0, 0) WHERE blob_id =
               (SELECT blob_id FROM files WHERE id = $1::uuid)",
            &file,
            format!("{on}: its content is not what was stored.\n"),
        ),
        (
            "DELETE FROM blob_chunks WHERE blob_id = (SELECT blob_id FROM files WHERE id = $1::uuid)",
            &file,
            format!("{on}: a part of it is missing.\n"),
        ),
        (
            "DELETE FROM page_doc_update WHERE page_id = $1::uuid AND seq = 1",
            &child,
            page(&child, "a part of its text is missing"),
        ),
        (
            // The hash is made of what is there, so only the engine can notice.
            "UPDATE page_doc SET snapshot = substring(snapshot FOR octet_length(snapshot) - 5)
              WHERE page_id = $1::uuid",
            &root,
            page(&root, "its text cannot be read"),
        ),
    ] {
        assert_eq!(db.run(break_it, &[id]).await?, 1, "{break_it}");
        let ran = verify(&settings, &[]).await?;
        assert_eq!(ran.code, 1, "{ran:?}");
        assert!(ran.out.contains(&said), "{said}: {ran:?}");
        assert!(ran.out.contains("Damaged: 1.\n"), "{ran:?}");
    }
    // Only the other workspace, in which nothing is wrong.
    let ran = verify(&settings, &["--workspace", world.b.slug.as_str()]).await?;
    ensure!(ran.code == 0, "{ran:?}");
    let ran = verify(&settings, &["--workspace", world.a.slug.as_str()]).await?;
    ensure!(ran.code == 1, "{ran:?}");
    db.close().await
}

/// No function leaves a notification that names a comment on a page where that comment is not. A disk can.
#[tokio::test]
async fn a_notification_about_a_comment_that_is_not_there_is_named() -> Result<()> {
    let (db, world, pages, _) = filled().await?;
    let settings = Settings::new(&db.url())?;
    for sql in [RECOVER, FORGET, FORGET_OLD] {
        assert!(db.run(sql, &[]).await? > 0, "{sql}");
    }
    let a = &world.a;
    let comments = Comments::new(&db, a);
    let said = words("Who brings the map?");
    let (thread, comment) = comments.thread(pages.child, &a.owner, &said).await?;
    let (at, kind) = (
        (pages.child, thread, comment),
        NotificationKind::CommentMention,
    );
    comments.tell(at, &a.member, kind, &a.owner).await?;
    let ran = verify(&settings, &[]).await?;
    ensure!(ran.code == 0, "{ran:?}");

    let moved = "UPDATE notifications SET page_id = $1::uuid";
    assert_eq!(db.run(moved, &[&pages.root.0.to_string()]).await?, 1);
    let ran = verify(&settings, &[]).await?;
    assert_eq!(ran.code, 1, "{ran:?}");
    let named = format!(
        "Comment {} in thread {} on page {}: a notification names it there, and it is not there.\n",
        comment.0, thread.0, pages.root.0
    );
    assert!(ran.out.contains(&named), "{ran:?}");
    // The comment itself can be read, and the last lines say so.
    let counted = "All of them can be read.\nNotifications about a comment that is not where they say: 1. No \
                   comment is lost with them.\n";
    assert!(ran.out.contains(counted), "{ran:?}");
    db.close().await
}

/// A script that asks every night must not take one for the other.
#[tokio::test]
async fn not_being_able_to_look_is_another_end_than_damage() -> Result<()> {
    let db = TestDb::new().await?;
    let settings = Settings::new(&db.url())?;
    let empty = verify(&settings, &[]).await?;
    assert_eq!((empty.code, empty.out.as_str()), (2, ""), "{empty:?}");
    assert!(
        empty.err.contains("no account in this database"),
        "{empty:?}"
    );
    let nowhere = Settings::new("postgres://zettel:hunter2@127.0.0.1:1/none")?;
    for (settings, arguments, why) in [
        (&settings, &["--all"][..], "usage: zettel verify"),
        (&settings, &["--workspace"], "usage: zettel verify"),
        (
            &settings,
            &["--workspace", "nobody"],
            "no workspace with the address",
        ),
        (&nowhere, &[], "nothing answers at 127.0.0.1:1"),
        (
            &settings.clone().unset("DATABASE_URL"),
            &[],
            "DATABASE_URL must be set",
        ),
    ] {
        let ran = verify(settings, arguments).await?;
        assert_eq!((ran.code, ran.out.as_str()), (2, ""), "{ran:?}");
        assert!(ran.err.contains(why), "{ran:?}");
        assert!(!ran.err.contains("hunter2"), "{ran:?}");
    }
    db.run("DROP SCHEMA public CASCADE", &[]).await?;
    let ran = verify(&settings, &[]).await?;
    assert_eq!(ran.code, 2, "{ran:?}");
    assert!(ran.err.contains("nothing of Zettel"), "{ran:?}");
    // It did not make any tables either.
    let tables = "SELECT count(*)::text FROM pg_tables WHERE schemaname NOT IN ('pg_catalog', 'information_schema')";
    assert_eq!(db.texts(tables, &[]).await?, [Some("0".to_owned())]);
    db.close().await
}

/// As a backup from before an update, when nobody has started the new server on it yet.
#[tokio::test]
async fn a_backup_of_an_older_version_is_brought_up_to_date_without_a_server() -> Result<()> {
    let first = zettel_test_support::MIGRATOR.iter().next();
    let first = first.map(|migration| migration.version);
    let db = TestDb::left_at(first).await?;
    let settings = Settings::new(&db.url())?;
    let ran = verify(&settings, &[]).await?;
    assert_eq!(ran.code, 2, "{ran:?}");
    assert!(ran.err.contains("zettel migrate"), "{ran:?}");
    // As in the image, where nobody has set an address for people.
    let bare = settings.clone().unset("ZETTEL_PUBLIC_URL");
    let bare = bare.set("ZETTEL_BIND", "0.0.0.0:8080");
    let ran = bare.run(&["migrate"]).await?;
    assert_eq!(ran.printed(), "The database is up to date.\n");
    // It is of this version now, and nobody has used it.
    let ran = verify(&bare, &[]).await?;
    assert!(ran.err.contains("no account"), "{ran:?}");
    db.close().await
}

#[tokio::test]
async fn the_health_check_says_whether_the_server_answers() -> Result<()> {
    let stage = Stage::new().await?;
    let settings = stage.server.settings().clone();
    let ran = settings.run(&["health"]).await?;
    ensure!(ran.code == 0 && ran.out.is_empty(), "{ran:?}");
    // It needs no more than the address to ask.
    let bare = settings.clone().unset("DATABASE_URL");
    let bare = bare.set("ZETTEL_PUBLIC_URL", "nowhere");
    assert_eq!(bare.run(&["health"]).await?.printed(), "");
    stage.end().await?;
    until("it notices", async || {
        Ok(settings.run(&["health"]).await?.code == 1)
    })
    .await
}
