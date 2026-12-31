//! How many statements a change and an answer take: as many for a hundred as for one. Everybody else in the workspace waits
//! while a change is under way.

use anyhow::Result;
use serde_json::{Value, json};
use zettel_api::{ChangeRows, PageId, ViewId};
use zettel_db::Db;

use super::heard::{Heard, Plans, telling};
use crate::properties::Stage;
use crate::support::scope;

/// People, by their ids and by their addresses, and pages, on some rows.
fn change(rows: &[PageId], values: &Value) -> Result<ChangeRows> {
    let rows = rows
        .iter()
        .map(|row| json!({ "page_id": row, "values": values }));
    Ok(serde_json::from_value(
        json!({ "rows": rows.collect::<Vec<_>>() }),
    )?)
}

/// The views of a database, each with a filter for a page and one for a tag.
const VIEWS: &str = "INSERT INTO database_views (workspace_id, id, database_id, name, position, setup, version)
     SELECT v.workspace_id, uuidv7(), v.database_id, 'View ' || n, 'b' || lpad(n::text, 2, '1'), v.setup || jsonb_build_object('filters',
              jsonb_build_array(jsonb_build_object('property', $2::uuid, 'is', 'any_of', 'value', jsonb_build_array($3::uuid)))), uuidv7()
       FROM database_views v, generate_series(1, $4::int) AS n WHERE v.id = $1::uuid";

#[tokio::test]
async fn many_take_no_more_statements_than_few() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, made) = (&stage.world.a, &stage.made);
    let db: Db = telling(&stage.test_db, Plans::ForAllValues).await?;
    let member = scope(&db, &a.member, a.id).await?;
    let heard = Heard::default();
    let listening = tracing::subscriber::set_default(heard.clone());

    let everybody = json!([a.owner.id, a.admin.id, a.guest.id, a.member.id]);
    let few = json!({ "Who": [a.owner.id], "Goes with": [made.seeds] });
    let many = json!({
        "Who": everybody, "Goes with": [stage.pages.root, stage.pages.child, stage.pages.extended, made.seeds],
    });
    let mut counts = Vec::new();
    for (rows, values) in [
        (vec![made.seeds], few),
        (vec![made.seeds, made.beds, made.payroll], many),
    ] {
        let rows = change(&rows, &values)?.read()?;
        heard.statements()?;
        db.change_rows(&member, made.tasks, &rows).await?;
        counts.push(heard.statements()?.len());
    }
    // The first change takes something away as well.
    assert!(counts[1] <= counts[0], "to change rows: {counts:?}");

    counts.clear();
    let access = db
        .page_access(&member, made.tasks, zettel_api::AccessLevel::View)
        .await?;
    let ids = [made.table, ViewId(made.related.0), ViewId(made.seeds.0)];
    let ids = ids.map(|id| id.0.to_string());
    for more in ["1", "9"] {
        let values = [&ids[0], &ids[1], &ids[2], more];
        stage.test_db.run(VIEWS, &values).await?;
        heard.statements()?;
        let views = db.database(&access).await?.views;
        assert!(views.iter().all(|view| !view.in_part));
        counts.push(heard.statements()?.len());
    }
    assert_eq!(counts[0], counts[1], "to read views");
    drop(listening);
    db.close().await;
    stage.end().await
}
