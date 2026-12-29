//! What the tables of databases and of values refuse, whatever a function that writes to them forgets.

use anyhow::Result;
use uuid::Uuid;
use zettel_api::{Day, PageId};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{DatabaseWorld, Databases, PageWorld, Stored, Tree};

use crate::support::world;

/// Fails unless the statement was refused by this constraint.
fn refused_by<T: std::fmt::Debug>(result: Result<T>, constraint: &str) -> Result<()> {
    let refused = match result {
        Ok(stored) => anyhow::bail!("{constraint} let it in: {stored:?}"),
        Err(refused) => format!("{refused:#}"),
    };
    anyhow::ensure!(refused.contains(constraint), "{refused}");
    Ok(())
}

/// What one query counts.
async fn count(db: &TestDb, sql: &'static str, of: Uuid) -> Result<usize> {
    let found = db.texts(sql, &[&of.to_string()]).await?;
    Ok(found
        .into_iter()
        .flatten()
        .next()
        .unwrap_or_default()
        .parse()?)
}

#[tokio::test]
async fn a_column_is_a_property_of_its_database_or_of_the_workspace() -> Result<()> {
    let (db, world, _) = world().await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let made = DatabaseWorld::create(&db, &world.a, &pages).await?;
    let make = Databases::new(&db, &world.a);
    // `genre` is at home in `reading`, so `tasks` does not get it,
    let other = make.column(made.tasks, made.genre).await;
    refused_by(other, "database_columns_home_check")?;
    // whatever the row says of its home: the workspace, or a database which is not the one of the property.
    let column =
        "INSERT INTO database_columns (workspace_id, database_id, property_id, home, position)
                  VALUES ($1::uuid, $2::uuid, $3::uuid, $4::uuid, 'zz')";
    let text = |id: Uuid| id.to_string();
    let (workspace, tasks, nil) = (text(world.a.id.0), text(made.tasks.0), text(Uuid::nil()));
    for (property, home) in [
        (made.genre, &nil),
        (made.unused, &tasks),
        (made.amount, &tasks),
    ] {
        let property = text(property.0);
        let lied = [&workspace, &tasks, &property, home].map(String::as_str);
        let lied = db.run(column, &lied).await;
        refused_by(lied, "database_columns_property_fkey")?;
    }
    // A property of the workspace is a column of every database that takes it, and one of a database of its own.
    make.column(made.ledger, made.priority).await?;
    make.column(made.reading, made.unused).await?;
    let of_priority = "SELECT count(*)::text FROM database_columns WHERE property_id = $1::uuid";
    assert_eq!(count(&db, of_priority, made.priority.0).await?, 3);
    db.close().await
}

/// In the trash a database keeps its properties. Deleted for good it takes them along, with every value of them.
#[tokio::test]
async fn a_property_is_at_home_in_a_database_that_is_there() -> Result<()> {
    let (db, world, _) = world().await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let made = DatabaseWorld::create(&db, &world.a, &pages).await?;
    let make = Databases::new(&db, &world.a);
    // No page that is no database is a home, nor one that there is not, nor a database of another workspace.
    let there = PageWorld::create(&db, &world.b).await?;
    Databases::new(&db, &world.b).database(there.child).await?;
    for home in [pages.child, PageId::generate(), there.child] {
        let stray = make.property(Some(home), "Stray", "text").await;
        refused_by(stray, "properties_home_fkey")?;
    }

    // A page that was moved out of `ledger` has a value of its column, as its row has.
    make.value(pages.extended, made.amount, Stored::Number(3.0))
        .await?;
    let (ledger, amount) = (made.ledger.0, made.amount.0);
    let left = async || -> Result<[usize; 4]> {
        let properties = "SELECT count(*)::text FROM properties WHERE database_id = $1::uuid";
        let columns = "SELECT count(*)::text FROM database_columns WHERE database_id = $1::uuid";
        let views = "SELECT count(*)::text FROM database_views WHERE database_id = $1::uuid";
        let values = "SELECT count(*)::text FROM property_values WHERE property_id = $1::uuid";
        Ok([
            count(&db, properties, ledger).await?,
            count(&db, columns, ledger).await?,
            count(&db, views, ledger).await?,
            count(&db, values, amount).await?,
        ])
    };
    assert_eq!(left().await?, [1, 1, 1, 2]);
    // In the trash, and back from it: nothing happens to them.
    Tree::new(&db, &world.a)
        .by(&world.a.admin)
        .trash(made.ledger)
        .await?;
    assert_eq!(left().await?, [1, 1, 1, 2]);
    let back = "UPDATE pages SET trashed_at = NULL, trash_root_id = NULL, trashed_by = NULL
                 WHERE trash_root_id = $1::uuid";
    assert_eq!(db.run(back, &[&ledger.to_string()]).await?, 2);
    assert_eq!(left().await?, [1, 1, 1, 2]);
    // Deleted for good: the row first, as the server does it.
    let gone = "DELETE FROM pages WHERE id = $1::uuid";
    for page in [made.entry, made.ledger] {
        db.run(gone, &[&page.0.to_string()]).await?;
    }
    assert_eq!(left().await?, [0, 0, 0, 0]);
    // The page that was moved out is there, with what it has of other properties.
    let on_page = "SELECT count(*)::text FROM property_values WHERE page_id = $1::uuid";
    assert_eq!(count(&db, on_page, pages.extended.0).await?, 1);
    db.close().await
}

/// A day that is stored is one that the API can say, so reading a value never fails on its day.
#[tokio::test]
async fn a_day_is_one_that_the_api_can_say() -> Result<()> {
    let (db, world, _) = world().await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let made = DatabaseWorld::create(&db, &world.a, &pages).await?;
    let make = Databases::new(&db, &world.a);
    for day in ["infinity", "-infinity", "0002-01-01 BC", "10000-01-01"] {
        let odd = make.value(made.payroll, made.due, Stored::Day(day)).await;
        refused_by(odd, "property_values_day_check")?;
    }
    for (first, last) in [("2026-05-01", "infinity"), ("-infinity", "2026-05-01")] {
        let odd = Stored::Span(first, last);
        let odd = make.value(made.payroll, made.due, odd).await;
        refused_by(odd, "property_values_day_check")?;
    }
    // The first and the last that there are. Postgres calls the year 0 the year 1 before Christ.
    let widest = Stored::Span("0001-01-01 BC", "9999-12-31");
    make.value(made.payroll, made.due, widest).await?;
    for end in ["0000-01-01", "9999-12-31"] {
        serde_json::from_value::<Day>(end.into())?;
    }
    db.close().await
}

#[tokio::test]
async fn the_setup_of_a_view_is_an_object() -> Result<()> {
    let (db, world, _) = world().await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let made = DatabaseWorld::create(&db, &world.a, &pages).await?;
    let view =
        "INSERT INTO database_views (workspace_id, id, database_id, name, position, setup, version)
                VALUES ($1::uuid, uuidv7(), $2::uuid, 'Odd', 'zz', $3::jsonb, uuidv7())";
    let (workspace, tasks) = (world.a.id.0.to_string(), made.tasks.0.to_string());
    for setup in ["null", "[]", "\"table\"", "7", "true"] {
        let odd = db.run(view, &[&workspace, &tasks, setup]).await;
        refused_by(odd, "database_views_setup_check")?;
    }
    db.run(view, &[&workspace, &tasks, "{}"]).await?;
    db.close().await
}

/// Two properties of one home are two names as `folded` makes them: whatever their case, their accents and the
/// width of their letters, and whatever the locale of the database, which `lower` goes by. In the locale `C` it
/// knows the case of ASCII alone, and held `École` and `école` apart.
#[tokio::test]
async fn names_of_one_home_differ_however_the_database_was_made() -> Result<()> {
    let usual = TestDb::new().await?;
    let plain = TestDb::in_the_locale_c().await?;
    let knows = "SELECT (lower('École') = lower('école'))::text";
    assert_eq!(usual.texts(knows, &[]).await?, [Some("true".to_owned())]);
    assert_eq!(plain.texts(knows, &[]).await?, [Some("false".to_owned())]);
    for db in [plain, usual] {
        let world = zettel_test_support::fixtures::World::create(&db).await?;
        let pages = PageWorld::create(&db, &world.a).await?;
        let made = DatabaseWorld::create(&db, &world.a, &pages).await?;
        let make = Databases::new(&db, &world.a);
        for home in [None, Some(made.tasks)] {
            make.property(home, "École", "text").await?;
            make.property(home, "Straße", "text").await?;
            for same in [
                "école",
                "ÉCOLE",
                "Ecole",
                "ｅｃｏｌｅ",
                "STRASSE",
                "strasse",
            ] {
                let taken = make.property(home, same, "text").await;
                let locale =
                    "SELECT datctype::text FROM pg_database WHERE datname = current_database()";
                let locale = db.texts(locale, &[]).await?;
                refused_by(taken, "properties_name_key")
                    .map_err(|it| it.context(format!("{same} in {locale:?}")))?;
            }
        }
        // The name of the tags is theirs in the workspace, however it is written, and free in a database.
        for tags in ["Tags", "TAGS", "Ｔａｇｓ", "Tágs"] {
            let taken = make.property(None, tags, "text").await;
            refused_by(taken, "properties_tags_name_check")?;
        }
        make.property(Some(made.tasks), "Tags", "text").await?;
        // In another home, and when the first is deleted, the name is free.
        make.property(Some(made.ledger), "école", "text").await?;
        let gone = "UPDATE properties SET deleted_at = now() WHERE workspace_id = $1::uuid AND name = 'École'";
        assert_eq!(db.run(gone, &[&world.a.id.0.to_string()]).await?, 2);
        make.property(None, "école", "text").await?;
        db.close().await?;
    }
    Ok(())
}

/// The nil UUID says "of the workspace" where a column names the home of its property. A database with that id
/// would have properties that every other database takes as columns, so there is none, whatever page there is.
#[tokio::test]
async fn no_database_has_the_id_that_stands_for_the_workspace() -> Result<()> {
    let (db, world, _) = world().await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    // No route makes a page with this id. A statement can, beside another page.
    let page = "INSERT INTO pages (workspace_id, id, space_id, position, access_list_id, title)
                SELECT workspace_id, $2::uuid, space_id, 'zz', access_list_id, 'Nil'
                  FROM pages WHERE workspace_id = $1::uuid AND id = $3::uuid";
    let database = "INSERT INTO databases (workspace_id, page_id) VALUES ($1::uuid, $2::uuid)";
    let (workspace, nil) = (world.a.id.0.to_string(), Uuid::nil().to_string());
    let beside = pages.child.0.to_string();
    assert_eq!(db.run(page, &[&workspace, &nil, &beside]).await?, 1);
    let made = db.run(database, &[&workspace, &nil]).await;
    refused_by(made, "databases_page_check")?;
    db.close().await
}
