//! Making a database from nothing, and of a page that is there.

use anyhow::Result;
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, Database, DatabaseDraft, NewDatabase, PageKind, PropertyHome, SearchRows,
};
use zettel_db::{DbError, Scope};

use super::{columns, found};
use crate::properties::Stage;
use crate::support::{copy_pages, refused_as};

async fn make(stage: &Stage, by: &Scope, body: Value) -> Result<Database, DbError> {
    let new: NewDatabase = serde_json::from_value(body).unwrap();
    let draft = DatabaseDraft::try_from(new).unwrap();
    stage.db.create_database(by, &draft).await
}

#[tokio::test]
async fn a_database_is_there_with_its_columns_and_a_table() -> Result<()> {
    let stage = Stage::new().await?;
    let made = make(
        &stage,
        &stage.member,
        json!({
            "title": "Books",
            "parent_page_id": stage.pages.root,
            "columns": [
                { "name": "Status", "kind": "select", "options": ["To read", "Read"] },
                { "name": "Pages", "kind": "number" },
                { "name": "Of", "kind": "relation", "relates_to": stage.made.reading },
            ],
        }),
    )
    .await?;
    assert_eq!(made.kind, PageKind::Database);
    assert_eq!(made.parent_page_id, Some(stage.pages.root));
    assert_eq!(columns(&made), ["Status", "Pages", "Of"]);
    assert!(
        made.columns
            .iter()
            .all(|it| it.home == PropertyHome::Database && it.database_id == Some(made.id))
    );
    let [table] = made.views.as_slice() else {
        anyhow::bail!("one view: {:?}", made.views);
    };
    assert_eq!(
        (table.name.as_str(), table.column_order.len()),
        ("Table", 0)
    );
    assert_eq!(found(&stage, &stage.member, made.id).await?, made);
    let access = stage.access(&stage.member, made.id).await?;
    let rows = stage
        .db
        .search_rows(&access, &SearchRows::default())
        .await?;
    assert_eq!((rows.items.len(), rows.count, rows.next), (0, 0, None));
    stage.end().await
}

/// All of it, or nothing.
#[tokio::test]
async fn one_wrong_column_makes_no_database() -> Result<()> {
    let stage = Stage::new().await?;
    let pages = "SELECT count(*)::text FROM pages";
    let before = stage.stored(pages).await?;
    for (columns, code) in [
        (
            json!([{ "name": "A", "kind": "text" }, { "name": "a", "kind": "date" }]),
            ApiErrorCode::Conflict,
        ),
        (
            json!([{ "name": "A", "kind": "relation", "relates_to": stage.made.ledger }]),
            ApiErrorCode::BadRequest,
        ),
    ] {
        let body =
            json!({ "title": "Books", "parent_page_id": stage.pages.root, "columns": columns });
        assert_eq!(
            refused_as(make(&stage, &stage.member, body).await),
            Some(code)
        );
    }
    let hidden = json!({ "title": "Books", "space_id": stage.pages.closed.id });
    assert_eq!(
        refused_as(make(&stage, &stage.member, hidden).await),
        Some(ApiErrorCode::NotFound)
    );
    assert_eq!(stage.stored(pages).await?, before);
    stage.end().await
}

/// What is right below the page are its rows from then on, and its text stays.
#[tokio::test]
async fn a_page_becomes_a_database_once() -> Result<()> {
    let stage = Stage::new().await?;
    let (root, owner) = (stage.pages.root, &stage.owner);
    let refused = stage.db.turn_into_database(&stage.member, root).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Forbidden));
    let made = stage.db.turn_into_database(owner, root).await?;
    assert_eq!((made.kind, made.views.len()), (PageKind::Database, 1));
    let again = stage.db.turn_into_database(owner, root).await?;
    assert_eq!(again.views, made.views);
    let access = stage.access(owner, root).await?;
    let rows = stage
        .db
        .search_rows(&access, &SearchRows::default())
        .await?;
    let rows: Vec<_> = rows.items.into_iter().map(|row| row.id).collect();
    assert!(rows.contains(&stage.pages.child), "{rows:?}");
    // A page that is none is no database to read, or to look for rows in.
    let page = stage.access(owner, stage.pages.child).await?;
    assert_eq!(
        refused_as(stage.db.database(&page).await),
        Some(ApiErrorCode::NotFound)
    );
    let rows = stage.db.search_rows(&page, &SearchRows::default()).await;
    assert_eq!(refused_as(rows), Some(ApiErrorCode::NotFound));
    stage.end().await
}

/// A copy is what the original is: with columns, options and views of its own, and with rows that have the same values. What
/// somebody changes about one of them is nothing to the other.
#[tokio::test]
async fn a_copy_of_a_database_is_one_of_its_own() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member) = (&stage.made, &stage.member);
    let copy = copy_pages(&stage.db, member, made.tasks, zettel_api::SubpageCopy::All).await?;
    let (old, new) = (
        found(&stage, member, made.tasks).await?,
        found(&stage, member, copy.id).await?,
    );
    assert_eq!(columns(&new), columns(&old));
    for (old, new) in old.columns.iter().zip(&new.columns) {
        let is_of_the_workspace = old.home == PropertyHome::Workspace;
        assert_eq!(
            old.id == new.id,
            is_of_the_workspace,
            "{}",
            old.name.as_str()
        );
        let names = |it: &zettel_api::Property| {
            it.options
                .iter()
                .flatten()
                .map(|it| it.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(old), names(new));
    }
    let names: Vec<_> = new.views.iter().map(|view| view.name.as_str()).collect();
    assert_eq!(names, ["All tasks", "By status"]);
    // A text that was copied with it finds them by these ids.
    for (old, new) in old.views.iter().zip(&new.views) {
        assert_eq!(new.id, zettel_doc::blocks::view_in(copy.id, old.id));
    }
    let status = new.columns.first().map(|column| column.id);
    assert_eq!(new.views[1].group_by, status);
    assert_eq!(
        new.views[0].column_order.len(),
        old.views[0].column_order.len()
    );
    let access = stage.access(member, copy.id).await?;
    let sorted = serde_json::from_value(
        json!({ "sorts": [{ "field": "title", "direction": "descending" }] }),
    )?;
    let rows = stage.db.search_rows(&access, &sorted).await?.items;
    let titles: Vec<_> = rows.iter().map(|row| row.title.as_str()).collect();
    assert_eq!(titles, ["Order seeds", "Dig the beds"]);
    // A relation leads to the copies of what was copied with it, and to whatever else as before.
    let mut of_seeds = stage.values(member, made.seeds).await?;
    let mut of_copy = stage.values(member, rows[0].id).await?;
    for values in [&mut of_seeds, &mut of_copy] {
        values["Status"] = values["Status"]["option"]["name"].take();
        values["Kind"] = values["Kind"]["options"].as_array().map(Vec::len).into();
        let related = values["Goes with"]["pages"].take();
        let related = related.as_array().cloned().unwrap_or_default();
        values["Goes with"] = related.iter().map(|page| page["title"].clone()).collect();
    }
    assert_eq!(of_copy, of_seeds);
    let beds = &stage.values(member, rows[0].id).await?["Goes with"]["pages"][0]["id"];
    assert_eq!(*beds, json!(rows[1].id));
    stage.db.delete_property(&stage.owner, made.status).await?;
    assert_eq!(
        columns(&found(&stage, member, copy.id).await?).len(),
        new.columns.len()
    );
    stage.end().await
}
