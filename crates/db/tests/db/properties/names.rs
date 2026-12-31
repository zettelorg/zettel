//! Which property a name means: always one that its page may have, and never one of two.

use anyhow::Result;
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, ChangeRows, NewColumn, PropertyId};
use zettel_test_support::fixtures::{Databases, Stored};

use super::Stage;
use crate::support::refused_as;

/// One of two rows has a value of a property of another database, from the time when it was there. That says nothing about the
/// other row.
#[tokio::test]
async fn a_row_gets_no_value_of_a_property_that_only_its_neighbour_has() -> Result<()> {
    let stage = Stage::new().await?;
    let made = &stage.made;
    let fixture = Databases::new(&stage.test_db, &stage.world.a);
    fixture
        .value(made.beds, made.genre, Stored::Option(made.fiction))
        .await?;
    let change = async |of_seeds: Value| {
        let rows = json!({ "rows": [
            { "page_id": made.beds, "values": { "Genre": "Fiction", "Estimate": 3 } },
            { "page_id": made.seeds, "values": of_seeds },
        ] });
        let rows: ChangeRows = serde_json::from_value(rows)?;
        let rows = rows.read()?;
        let changed = stage.db.change_rows(&stage.member, made.tasks, &rows);
        anyhow::Ok(changed.await)
    };
    for foreign in [
        json!({ "Genre": "Fiction" }),
        json!({ made.genre.0.to_string(): "Fiction" }),
    ] {
        let refused = change(foreign.clone()).await?;
        assert_eq!(
            refused_as(refused),
            Some(ApiErrorCode::BadRequest),
            "{foreign}"
        );
    }
    change(json!({ "Estimate": 4 })).await??;
    stage.end().await
}

async fn rename(stage: &Stage, id: PropertyId, name: &str) -> Result<Option<ApiErrorCode>> {
    let change = serde_json::from_value(json!({ "name": name }))?;
    let changed = stage.db.change_property(&stage.owner, id, &change).await;
    Ok(match changed {
        Ok(_) => None,
        refused => refused_as(refused),
    })
}

/// `Motto` belongs to the workspace, and is a column beside `Genre`, which belongs to the database.
#[tokio::test]
async fn no_database_ever_has_two_columns_of_one_name() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, owner) = (&stage.made, &stage.owner);
    let motto: NewColumn = serde_json::from_value(json!({ "property": "Motto" }))?;
    let motto = motto.try_into()?;
    stage.db.add_column(owner, made.reading, &motto).await?;
    let taken = Some(ApiErrorCode::Conflict);
    assert_eq!(rename(&stage, made.genre, "MOTTO").await?, taken);
    assert_eq!(rename(&stage, made.unused, "genré").await?, taken);
    stage.db.delete_property(owner, made.genre).await?;
    assert_eq!(rename(&stage, made.unused, "Genre").await?, None);
    let restored = stage.db.restore_property(owner, made.genre).await;
    assert_eq!(refused_as(restored), taken);
    assert_eq!(rename(&stage, made.unused, "Motto").await?, None);
    stage.db.restore_property(owner, made.genre).await?;
    stage.end().await
}
