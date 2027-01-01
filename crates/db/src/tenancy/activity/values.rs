//! What a program made of the values of pages, and what they were.

use std::collections::BTreeMap;

use zettel_api::{ChangeRows, PageId, PropertyId, RowValues, SaidValue, ValuesWere};

use crate::DbError;
use crate::write::WorkspaceTx;

/// A value that a change made another one.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NotedValue {
    pub(crate) page: PageId,
    pub(crate) property: PropertyId,
    pub(crate) was: SaidValue,
    pub(crate) became: SaidValue,
}

/// How much of values one line keeps, in characters. A hundred of them come in one answer.
const MOST_OF_VALUES: usize = 100_000;

/// Adds to the line about a change what pages had of their properties, in the transaction that changes it: all of it or none,
/// because half of a change cannot be put back.
pub(crate) async fn note_values(
    tx: &mut WorkspaceTx,
    values: &[NotedValue],
) -> Result<(), DbError> {
    let Some(line) = tx.scope().activity().filter(|_| !values.is_empty()) else {
        return Ok(());
    };
    let as_json = |value: &SaidValue| {
        serde_json::to_string(value).map_err(|error| DbError::Internal(error.into()))
    };
    let was = values.iter().map(|it| as_json(&it.was));
    let was: Vec<String> = was.collect::<Result<_, _>>()?;
    let became = values.iter().map(|it| as_json(&it.became));
    let became: Vec<String> = became.collect::<Result<_, _>>()?;
    let size = was.iter().chain(&became).map(String::len).sum::<usize>();
    // A cell can have more than a request can say: whoever adds to it does not see all of it. Nobody could read that back.
    let is_too_long = |value: &SaidValue| {
        value
            .listed()
            .is_some_and(|all| all.len() > SaidValue::MAX_IN_A_CELL)
    };
    let mut all = values.iter().flat_map(|it| [&it.was, &it.became]);
    if size > MOST_OF_VALUES || all.any(is_too_long) {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO token_activity_values (workspace_id, activity_id, page_id, property_id, was, became)
         SELECT $1, $2, new.page_id, new.property_id, new.was::jsonb, new.became::jsonb
           FROM unnest($3::uuid[], $4::uuid[], $5::text[], $6::text[]) AS new (page_id, property_id, was, became)
         ON CONFLICT (workspace_id, activity_id, page_id, property_id) DO UPDATE SET was = EXCLUDED.was, became = EXCLUDED.became",
    )
    .bind(line.workspace.0)
    .bind(line.id.0)
    .bind(values.iter().map(|it| it.page.0).collect::<Vec<_>>())
    .bind(values.iter().map(|it| it.property.0).collect::<Vec<_>>())
    .bind(was)
    .bind(became)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Values as [`note_values`] has stored them, as one request that puts all of them back.
pub(super) fn read(stored: &str) -> Result<ChangeRows, DbError> {
    let read = || -> serde_json::Result<ChangeRows> {
        let stored: Vec<(PageId, PropertyId, SaidValue, SaidValue)> = serde_json::from_str(stored)?;
        let mut rows: BTreeMap<PageId, ValuesWere> = BTreeMap::new();
        for (page, property, was, became) in stored {
            rows.entry(page).or_default().note(property, was, became);
        }
        let rows = rows
            .into_iter()
            .map(|(page, were)| RowValues::undo(page, were));
        Ok(ChangeRows {
            rows: rows.collect(),
        })
    };
    read().map_err(|error| DbError::Internal(anyhow::Error::from(error)))
}
