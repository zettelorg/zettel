//! What the migration makes of names from before the server composed them.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result};
use uuid::Uuid;
use zettel_api::{KnownTitles, PageEdit, PageId, PageTitle};
use zettel_db::Db;
use zettel_test_support::fixtures::{Imports, PageWorld, Tags, World};
use zettel_test_support::{MIGRATOR, TestDb};

use crate::support::scope;

const COMPOSES: i64 = 20_261_227_000_400;

/// `Café` as macOS writes it, and as everybody else does.
const APART: &str = "Cafe\u{301}";
const TOGETHER: &str = "Caf\u{e9}";

/// It leaves the tables as they are, so it can do its work a second time here, on whatever the tests make today.
async fn migrate(db: &TestDb) -> Result<()> {
    let step = MIGRATOR.iter().find(|step| step.version == COMPOSES);
    let step = step.context("the migration is gone")?;
    sqlx::raw_sql(step.sql.clone()).execute(db.pool()).await?;
    Ok(())
}

/// How to write one name into every row that has one, how to read what is there then, and how long it may be.
macro_rules! column {
    ($table:literal, $column:literal, $most:literal) => {
        (
            concat!(
                "UPDATE ",
                $table,
                " SET ",
                $column,
                " = $1 WHERE ",
                $column,
                " IS NOT NULL"
            ),
            concat!(
                "SELECT DISTINCT ",
                $column,
                " FROM ",
                $table,
                " WHERE ",
                $column,
                " IS NOT NULL"
            ),
            $most,
        )
    };
}

#[tokio::test]
async fn every_name_that_is_stored_gets_the_spelling_that_the_server_shows() -> Result<()> {
    let test_db = TestDb::new().await?;
    let world = World::create(&test_db).await?;
    let a = &world.a;
    let pages = PageWorld::create(&test_db, a).await?;
    Imports::new(&test_db, a)
        .ready(&a.member, "notes.zip")
        .await?;
    let ids = [a.id.0, a.member.id.0, a.token.0, pages.root.0].map(|id| id.to_string());
    let [workspace, member, token, page] = ids.each_ref().map(String::as_str);
    for (sql, with) in [
        (
            "INSERT INTO audit_log (workspace_id, id, action, via, token_id, token_name)
             VALUES ($1::uuid, uuidv7(), 'member_left', 'rest', $2::uuid, 'x')",
            vec![workspace, token],
        ),
        (
            "INSERT INTO token_activity (workspace_id, id, user_id, token_id, token_name, via, operation)
             VALUES ($1::uuid, uuidv7(), $2::uuid, $3::uuid, 'x', 'rest', 'create_page')",
            vec![workspace, member, token],
        ),
        (
            "INSERT INTO token_reads (workspace_id, token_id, day, user_id, token_name)
             VALUES ($1::uuid, $3::uuid, '2026-12-01', $2::uuid, 'x')",
            vec![workspace, member, token],
        ),
        (
            "INSERT INTO page_revision (workspace_id, id, page_id, generation, seq, writer, schema_version,
                                        cause, title, blocks, contributors)
             VALUES ($1::uuid, uuidv7(), $2::uuid, 1, 1, uuidv7(), 1, 'auto', 'x', '[]', '{}')",
            vec![workspace, page],
        ),
    ] {
        test_db.run(sql, &with).await?;
    }
    let columns = [
        column!("users", "display_name", 100),
        column!("workspaces", "name", 100),
        column!("spaces", "name", 100),
        column!("api_tokens", "name", 100),
        column!("audit_log", "token_name", 100),
        column!("token_activity", "token_name", 100),
        column!("token_reads", "token_name", 100),
        column!("pages", "title", 500),
        column!("page_revision", "title", 500),
        column!("import_items", "title", 500),
    ];
    // The second one is two characters long once it is composed, and must not get over the limit.
    let long = |most| ("\u{958}".repeat(most), "\u{915}\u{93c}".repeat(most / 2));
    for (write, read, most) in columns {
        let (before, after) = long(most);
        for (before, after) in [(APART, TOGETHER), (&before, &after), (TOGETHER, TOGETHER)] {
            assert_ne!(test_db.run(write, &[before]).await?, 0, "{write}");
            migrate(&test_db).await?;
            let stored = test_db.texts(read, &[]).await?;
            assert_eq!(stored, [Some(after.to_owned())], "{read}");
        }
    }
    let names = "UPDATE pages SET other_names = ARRAY['Tea', $1, 'Zoo'] WHERE id = $2::uuid";
    test_db.run(names, &[APART, page]).await?;
    migrate(&test_db).await?;
    let names = "SELECT unnest(other_names) FROM pages WHERE id = $1::uuid";
    let names = test_db.texts(names, &[page]).await?;
    assert_eq!(
        names,
        ["Tea", TOGETHER, "Zoo"].map(|it| Some(it.to_owned()))
    );
    test_db.close().await
}

/// The browser sends the title that it was shown, which would never be the one that is stored.
#[tokio::test]
async fn a_title_from_before_can_be_changed_and_search_reads_it_again() -> Result<()> {
    let test_db = TestDb::new().await?;
    let world = World::create(&test_db).await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let page = pages.root;
    let title = "UPDATE pages SET title = $1 WHERE id = $2::uuid";
    let changed = [APART, &page.0.to_string()];
    test_db.run(title, &changed).await?;
    let versions = async || {
        let versions = sqlx::query_as("SELECT id, search_version FROM pages");
        let versions: Vec<(Uuid, Uuid)> = versions.fetch_all(test_db.pool()).await?;
        anyhow::Ok(BTreeSet::from_iter(versions))
    };
    let before = versions().await?;
    migrate(&test_db).await?;
    let after = versions().await?;
    let read_again: Vec<_> = after
        .difference(&before)
        .map(|(id, _)| PageId(*id))
        .collect();
    assert_eq!(read_again, [page]);

    let db = Db::from_pool(test_db.pool().clone());
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let title = |text: &str| PageTitle::try_from(text.to_owned());
    let edit = PageEdit::SetTitle {
        title: title("Coffee")?,
        expected: Some(KnownTitles::try_from(vec![title(APART)?])?),
    };
    db.edit_page(&member, page, &edit).await?;
    test_db.close().await
}

/// Two groups, or two tags, may not have the same name, and nobody has said which one was meant.
#[tokio::test]
async fn of_two_spellings_the_later_one_gets_a_number() -> Result<()> {
    let test_db = TestDb::new().await?;
    let world = World::create(&test_db).await?;
    let both = [&world.a, &world.b];
    let long = [APART, TOGETHER].map(|cafe| cafe.to_owned() + &"x".repeat(95));
    let [apart, together] = long.each_ref().map(String::as_str);
    let before = ["CAFÉ (2)", APART, TOGETHER, apart, together];
    // There is no room for the number behind a long one.
    let numbered = format!("{TOGETHER}{} (2)", "x".repeat(88));
    let expected = ["CAFÉ (2)", "Café (3)", TOGETHER, &numbered, together];
    for workspace in both {
        let tags = Tags::new(&test_db, workspace).await?;
        for name in before {
            tags.tag(name, zettel_api::BlockColor::Blue, &[]).await?;
            let group =
                "INSERT INTO groups (workspace_id, id, name) VALUES ($1::uuid, uuidv7(), $2)";
            test_db
                .run(group, &[&workspace.id.0.to_string(), name])
                .await?;
        }
    }
    migrate(&test_db).await?;
    for workspace in both {
        for names in [
            "SELECT name FROM property_options WHERE workspace_id = $1::uuid ORDER BY id",
            "SELECT name FROM groups WHERE workspace_id = $1::uuid AND name ~* '^caf' ORDER BY id",
        ] {
            let names = test_db.texts(names, &[&workspace.id.0.to_string()]).await?;
            let names: Vec<_> = names
                .iter()
                .map(|name| name.as_deref().unwrap_or(""))
                .collect();
            assert_eq!(names, expected);
        }
    }
    test_db.close().await
}
