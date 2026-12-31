//! The rows of a view as a file for a spreadsheet.

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse as _, Response};
use bytes::Bytes;
use futures_util::stream;
use serde::Deserialize;
use zettel_api::{
    AccessLevel, Day, FileDisposition, FileName, NamedValue, PageId, Property, PropertyValue,
    ViewId, WorkspaceId,
};
use zettel_db::Db;
use zettel_db::rows::{RowsToSave, SavedRow};

use super::DatabasePath;
use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::files::content_disposition;
use crate::http::{PathParams, Query};

/// `?view_id=&today=`.
#[derive(Debug, Deserialize)]
pub(crate) struct OfView {
    view_id: Option<ViewId>,
    today: Option<Day>,
}

/// Downloads the rows of a view that the caller can open as CSV, with the names of options, people and
/// pages.
///
/// The first line has the names of the columns, the title first. Several things in one cell have a comma between them, and days from
/// one to another a `/`. A text that a spreadsheet would take for a formula begins with a `'`. The file is in UTF-8 and says so at
/// its beginning. `not_found`: the page is no database, or there is no such view.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/csv",
    tag = "databases",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("view_id" = Option<ViewId>, Query, description = "The view whose filter, order and columns the file has. Left out, it has all rows and all columns"),
        ("today" = Option<Day>, Query, description = "The day that the filters of the view mean by `today`, for whoever asks. Left out, it is the day in UTC"),
    ),
    responses(
        (status = 200, description = "The rows", content(("text/csv"))),
        Refusals,
    )
)]
pub(crate) async fn download_rows(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(DatabasePath { page_id }): PathParams<DatabasePath>,
    Query(OfView { view_id, today }): Query<OfView>,
) -> Result<Response, AppError> {
    let db = state.db();
    let page = db.page_access(&scope, page_id, AccessLevel::View).await?;
    let file = db.rows_to_save(&page, (view_id, today)).await?;
    let title = db.page(&page).await?.title;
    let name = content_disposition(FileDisposition::Attachment, &file_name(title.as_str())?);
    let name = HeaderValue::try_from(name).map_err(|error| AppError::Internal(error.into()))?;
    let fixed = HeaderValue::from_static;
    let headers = [
        (header::CONTENT_TYPE, fixed("text/csv; charset=utf-8")),
        (header::CONTENT_DISPOSITION, name),
        // It is as its reader may see things now, and another one may sit at the same browser later.
        (header::CACHE_CONTROL, fixed("private, no-store")),
    ];
    Ok((headers, body(db.clone(), file)).into_response())
}

fn file_name(title: &str) -> Result<FileName, AppError> {
    let title = if title.is_empty() { "Database" } else { title };
    let name = FileName::nearest(&format!("{title}.csv"));
    name.ok_or_else(|| AppError::Internal(anyhow::anyhow!("a title makes no name of a file")))
}

/// Whoever takes the file slowly makes the server wait and not keep: the next rows are read when these are taken.
fn body(db: Db, file: RowsToSave) -> Body {
    let head = Some(head(file.columns()));
    Body::from_stream(stream::try_unfold(
        (db, file, head),
        |(db, mut file, head)| async move {
            if let Some(head) = head {
                return Ok::<_, AppError>(Some((Bytes::from(head), (db, file, None))));
            }
            let Some(rows) = db.next_rows_to_save(&mut file).await? else {
                return Ok(None);
            };
            let lines = rows.iter().map(|row| line(file.columns(), row));
            let lines = Bytes::from(lines.collect::<String>());
            Ok(Some((lines, (db, file, None))))
        },
    ))
}

/// A spreadsheet reads the file as UTF-8 because of the mark at its beginning, and the names of the columns.
fn head(columns: &[Property]) -> String {
    let names = columns.iter().map(|column| safe(column.name.as_str()));
    let cells: Vec<String> = [cell("Title")]
        .into_iter()
        .chain(names.map(|name| cell(&name)))
        .collect();
    format!("\u{feff}{}\r\n", cells.join(","))
}

fn line(columns: &[Property], row: &SavedRow) -> String {
    let title = cell(&safe(row.title.as_str()));
    let of = |column: &Property| -> Option<&NamedValue> {
        row.values
            .iter()
            .find(|value| value.property_id == column.id)
    };
    let values = columns.iter().map(|column| {
        let value = of(column).and_then(|named| named.value.as_ref());
        value.map(|value| cell(&words(value))).unwrap_or_default()
    });
    let cells: Vec<String> = [title].into_iter().chain(values).collect();
    format!("{}\r\n", cells.join(","))
}

/// A value as people read it.
fn words(value: &PropertyValue) -> String {
    fn several<'a>(names: impl Iterator<Item = &'a str>) -> String {
        safe(&names.collect::<Vec<_>>().join(", "))
    }
    match value {
        PropertyValue::Text { text } => safe(text.as_str()),
        PropertyValue::Url { url } => safe(url.as_str()),
        PropertyValue::Number { number } => f64::from(*number).to_string(),
        PropertyValue::Checkbox { ticked } => ticked.to_string(),
        PropertyValue::Date { day, last_day } => match last_day {
            None => day.to_string(),
            Some(last) => format!("{day}/{last}"),
        },
        PropertyValue::Select { option } => safe(option.name.as_str()),
        PropertyValue::MultiSelect { options } => {
            several(options.iter().map(|option| option.name.as_str()))
        }
        PropertyValue::Tags { tags } => several(tags.iter().map(|tag| tag.name.as_str())),
        PropertyValue::Person { people } => {
            several(people.iter().map(|person| person.display_name.as_str()))
        }
        PropertyValue::Relation { pages, .. } => {
            several(pages.iter().map(|page| page.title.as_str()))
        }
    }
}

/// What people wrote, so that no spreadsheet runs it: a text that begins as a formula does is a text.
fn safe(text: &str) -> String {
    if text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{text}")
    } else {
        text.to_owned()
    }
}

/// A cell in quotes, if it needs them.
fn cell(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r', ';']) || text != text.trim() {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use zettel_api::{PropertyHome, PropertyId, PropertyKind};

    use super::*;

    #[test]
    fn a_cell_is_one_cell_whatever_is_in_it() {
        for (text, written) in [
            ("Doing", "Doing"),
            ("a, b", "\"a, b\""),
            ("say \"yes\"", "\"say \"\"yes\"\"\""),
            ("one\ntwo", "\"one\ntwo\""),
            (" x", "\" x\""),
        ] {
            assert_eq!(cell(text), written);
        }
    }

    /// Whoever opens the file on their machine did not write what is in it.
    #[test]
    fn no_text_is_a_formula() {
        for text in ["=1+1", "+1", "-1", "@SUM(A1)", "\t=1"] {
            assert!(safe(text).starts_with('\''), "{text}");
        }
        assert_eq!(safe("1=1"), "1=1");
    }

    #[test]
    fn a_line_has_a_cell_for_every_column() {
        let column = |name: &str, kind| Property {
            id: PropertyId::generate(),
            name: name.to_owned().try_into().unwrap(),
            kind,
            options: None,
            relates_to: None,
            home: PropertyHome::Workspace,
            database_id: None,
        };
        let columns = [
            column("Notes, all", PropertyKind::Text),
            column("Effort", PropertyKind::Number),
        ];
        assert_eq!(head(&columns), "\u{feff}Title,\"Notes, all\",Effort\r\n");
        let number = zettel_api::CellNumber::try_from(-2.5).unwrap();
        let row = SavedRow {
            title: "Order seeds".to_owned().try_into().unwrap(),
            values: vec![NamedValue {
                property_id: columns[1].id,
                name: columns[1].name.clone(),
                value: Some(PropertyValue::Number { number }),
            }],
        };
        // A number is one, also below zero.
        assert_eq!(line(&columns, &row), "Order seeds,,-2.5\r\n");
    }
}
