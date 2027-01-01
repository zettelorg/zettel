//! What pages have values of. The same for a page that is made and for a value that has waited.

use std::collections::{BTreeSet, HashMap, HashSet};

use sqlx::PgConnection;
use sqlx::types::Uuid;
use zettel_api::{
    AccessLevel, ImportWarning, ItemOrdinal, PageId, PropertyId, PropertyKind, WorkspaceId,
};

use super::options::{Placed, Selects};
use super::waiting::Waiting;
use super::{ImportedCell, Told};
use crate::DbError;
use crate::imports::ImportJob;
use crate::properties::{Cell, FirstValue, insert_first, kind_of};
use crate::write::WorkspaceTx;

/// A value that is to be stored.
#[derive(Debug, Clone)]
pub(super) struct Pending {
    pub(super) note: ItemOrdinal,
    pub(super) page: PageId,
    /// As it is called here.
    pub(super) property: PropertyId,
    /// The database that it belongs to. `None`: the workspace.
    pub(super) home: Option<PageId>,
    pub(super) cell: ImportedCell,
}

/// What values name, as far as it is there.
struct There {
    properties: HashMap<PropertyId, PropertyKind>,
    pages: HashSet<PageId>,
    people: HashSet<Uuid>,
}

impl There {
    async fn read(
        conn: &mut PgConnection,
        workspace: WorkspaceId,
        values: &[Pending],
    ) -> Result<Self, DbError> {
        let properties: BTreeSet<Uuid> = values.iter().map(|value| value.property.0).collect();
        let properties: Vec<(Uuid, String, Option<String>)> = sqlx::query_as(
            "SELECT id, type, role FROM properties WHERE workspace_id = $1 AND id = ANY($2) AND deleted_at IS NULL",
        )
        .bind(workspace.0)
        .bind(properties.into_iter().collect::<Vec<_>>())
        .fetch_all(&mut *conn)
        .await?;
        let named = values.iter().flat_map(|value| {
            let own = std::iter::once(&value.page).chain(&value.home);
            own.chain(value.cell.pages())
        });
        let pages: BTreeSet<Uuid> = named.map(|page| page.0).collect();
        let pages: Vec<Uuid> =
            sqlx::query_scalar("SELECT id FROM pages WHERE workspace_id = $1 AND id = ANY($2)")
                .bind(workspace.0)
                .bind(pages.into_iter().collect::<Vec<_>>())
                .fetch_all(&mut *conn)
                .await?;
        let people = values.iter().filter_map(|value| value.cell.person());
        let people = people.map(|person| person.0);
        let people: BTreeSet<Uuid> = people.collect();
        let people: Vec<Uuid> = match people.is_empty() {
            true => Vec::new(),
            false => {
                sqlx::query_scalar("SELECT id FROM users WHERE id = ANY($1)")
                    .bind(people.into_iter().collect::<Vec<_>>())
                    .fetch_all(&mut *conn)
                    .await?
            }
        };
        let kinds = properties
            .into_iter()
            .map(|(id, stored, role)| Ok((PropertyId(id), kind_of(&stored, role.as_deref())?)));
        Ok(Self {
            properties: kinds.collect::<Result<_, DbError>>()?,
            pages: pages.into_iter().map(PageId).collect(),
            people: people.into_iter().collect(),
        })
    }
}

/// What a cell becomes, and what of it has to wait.
struct Written {
    cell: Cell,
    later: Vec<PageId>,
    added: usize,
    /// Options that could not be added.
    lost: usize,
}

fn written(value: &Pending, there: &There, options: &mut Selects) -> Result<Written, DbError> {
    let mut written = Written {
        cell: Cell::Empty,
        later: Vec::new(),
        added: 0,
        lost: 0,
    };
    let mut ids = BTreeSet::new();
    for option in value.cell.options() {
        let placed = options.find_or_add(value.property, option)?;
        written.added += usize::from(matches!(placed, Placed::Added(_)));
        written.lost += usize::from(placed == Placed::Refused);
        ids.extend(placed.id().map(|id| id.0));
    }
    written.cell = match &value.cell {
        ImportedCell::Text(text) => Cell::Text(text.clone()),
        ImportedCell::Url(url) => Cell::Url(url.clone()),
        ImportedCell::Number(number) => Cell::Number(*number),
        ImportedCell::Ticked => Cell::Ticked,
        ImportedCell::Days(first, last) => Cell::Days(*first, *last),
        ImportedCell::Select(_) => ids.into_iter().next().map_or(Cell::Empty, Cell::One),
        ImportedCell::MultiSelect(_) => Cell::of_things(ids),
        ImportedCell::Importer(person) => {
            let person = Some(person.0).filter(|id| there.people.contains(id));
            Cell::of_things(person.into_iter().collect())
        }
        ImportedCell::Pages(pages) => {
            let (now, later) = pages.iter().partition(|page| there.pages.contains(page));
            written.later = later;
            let now: Vec<PageId> = now;
            Cell::of_things(now.into_iter().map(|page| page.0).collect())
        }
    };
    Ok(written)
}

/// The databases whose properties somebody may give an option more.
type Open = HashSet<PageId>;

fn homes_with_options(values: &[Pending]) -> Vec<Uuid> {
    let values = values.iter();
    let homes = values.filter(|value| !value.cell.options().is_empty());
    let homes: BTreeSet<Uuid> = homes.filter_map(|value| Some(value.home?.0)).collect();
    homes.into_iter().collect()
}

/// Those that this import makes.
pub(super) async fn made_by(
    conn: &mut PgConnection,
    job: &ImportJob,
    values: &[Pending],
) -> Result<Open, DbError> {
    let made: Vec<Uuid> = sqlx::query_scalar(
        "SELECT page_id FROM import_items
          WHERE workspace_id = $1 AND import_id = $2 AND page_id = ANY($3) AND state <> 'existing'",
    )
    .bind(job.workspace.0)
    .bind(job.import.0)
    .bind(homes_with_options(values))
    .fetch_all(conn)
    .await?;
    Ok(made.into_iter().map(PageId).collect())
}

/// And those that were there and that whoever imports this can edit, as for everybody who adds an option.
pub(super) async fn may_edit(
    tx: &mut WorkspaceTx,
    values: &[Pending],
    open: &mut Open,
) -> Result<(), DbError> {
    for home in homes_with_options(values).into_iter().map(PageId) {
        if open.contains(&home) {
            continue;
        }
        match tx.live_page(home, AccessLevel::Edit).await {
            Ok(_) => {
                open.insert(home);
            }
            Err(DbError::Refused(_)) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// What came of storing values.
#[derive(Debug, Default)]
pub(super) struct Stored {
    pub(super) waiting: Vec<(ItemOrdinal, Waiting)>,
    /// The pages that have a value more.
    pub(super) pages: BTreeSet<Uuid>,
    /// The properties that have got an option.
    pub(super) added: BTreeSet<PropertyId>,
}

/// Stores values, and says which wait for something. Only a property of a database that is `open` gets an option that it does
/// not have, and one of the workspace: whoever may not make those has none of these.
pub(super) async fn put_values(
    (conn, workspace): (&mut PgConnection, WorkspaceId),
    (values, open): (Vec<Pending>, &Open),
    told: &mut Told,
) -> Result<Stored, DbError> {
    if values.is_empty() {
        return Ok(Stored::default());
    }
    let there = There::read(&mut *conn, workspace, &values).await?;
    let selects = there
        .properties
        .iter()
        .filter(|(_, kind)| matches!(kind, PropertyKind::Select | PropertyKind::MultiSelect));
    let selects: Vec<Uuid> = selects.map(|(id, _)| id.0).collect();
    let named = values.iter().flat_map(|value| value.cell.options());
    let named: Vec<_> = named.collect();
    let mut options = Selects::read((&mut *conn, workspace), &selects, &named).await?;
    for value in &values {
        if value.home.is_some_and(|home| !open.contains(&home)) {
            options.close(value.property);
        }
    }
    let (mut new, mut waiting) = (Vec::new(), Vec::new());
    let mut seen = HashSet::new();
    for value in values {
        // Somebody has deleted it since.
        if !there.pages.contains(&value.page) {
            continue;
        }
        match there.properties.get(&value.property) {
            Some(kind) if *kind == value.cell.kind() => {}
            None if value.home.is_some_and(|home| !there.pages.contains(&home)) => {
                waiting.push((value.note, Waiting::Value(value.into())));
                continue;
            }
            Some(_) | None => {
                told.tell(value.note, ImportWarning::PropertiesLeftOut, 1);
                continue;
            }
        }
        if !seen.insert((value.page, value.property)) {
            // It has one already, by another property of the export that is the same one here.
            told.tell(value.note, ImportWarning::PropertiesLeftOut, 1);
            continue;
        }
        let Written {
            cell,
            later,
            added,
            lost,
        } = written(&value, &there, &mut options)?;
        told.tell(value.note, ImportWarning::OptionAdded, added);
        told.tell(value.note, ImportWarning::PropertiesLeftOut, lost);
        new.push(FirstValue {
            page: value.page,
            property: value.property,
            kind: value.cell.kind(),
            cell,
        });
        if !later.is_empty() {
            let cell = ImportedCell::Pages(later);
            waiting.push((value.note, Waiting::Value(Pending { cell, ..value }.into())));
        }
    }
    let added = options.store(&mut *conn, workspace).await?;
    let pages = new.iter().filter(|value| value.cell != Cell::Empty);
    let pages = pages.map(|value| value.page.0).collect();
    insert_first(conn, workspace, new).await?;
    Ok(Stored {
        waiting,
        pages,
        added,
    })
}
