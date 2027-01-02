//! What a copy of pages takes along of databases and of values.
//!
//! The copy of a database is one of its own: it has properties, options and views of its own, so that whoever changes one of
//! the two changes nothing about the other. A property of the workspace stays the one that it is, and so does that of a database
//! which is not copied: the copy of a row is a row beside it. A relation leads to the copies of what was copied with it, and to
//! whatever else as before. Tags stay behind, as they do for every page.

use std::collections::BTreeMap;

use sqlx::types::Uuid;
use zettel_api::{PageId, ViewId};
use zettel_doc::blocks::view_in;

use crate::write::WorkspaceTx;
use crate::{DbError, codec::uuids};

/// Each thing with its copy.
#[derive(Debug, Default)]
struct Copies(BTreeMap<Uuid, Uuid>);

impl Copies {
    /// A new id for each of these.
    fn of(originals: Vec<Uuid>) -> Self {
        let copies = originals.into_iter().map(|id| (id, Uuid::now_v7()));
        Self(copies.collect())
    }

    /// The two columns of it, for a statement.
    fn columns(&self) -> (Vec<Uuid>, Vec<Uuid>) {
        self.0.iter().map(|(id, copy)| (*id, *copy)).unzip()
    }

    /// `text` with the copy of each thing in the place of it. An id is in no text by accident.
    fn put_into(&self, text: String) -> String {
        let all = self.0.iter();
        all.fold(text, |text, (id, copy)| {
            text.replace(&id.to_string(), &copy.to_string())
        })
    }
}

/// The databases among some pages, each with its copy.
async fn copy_databases(tx: &mut WorkspaceTx, pages: &Copies) -> Result<Copies, DbError> {
    let (ids, copies) = pages.columns();
    let made: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "WITH page AS (SELECT * FROM unnest($2::uuid[], $3::uuid[]) AS page (id, copy)),
              made AS (INSERT INTO databases (workspace_id, page_id)
                       SELECT $1, page.copy FROM page JOIN databases d ON d.workspace_id = $1 AND d.page_id = page.id
                       RETURNING page_id)
         SELECT page.id, page.copy FROM made JOIN page ON page.copy = made.page_id",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(ids)
    .bind(copies)
    .fetch_all(tx.conn())
    .await?;
    Ok(Copies(made.into_iter().collect()))
}

/// The properties of these databases, but for those that were deleted.
async fn copy_properties(tx: &mut WorkspaceTx, databases: &Copies) -> Result<Copies, DbError> {
    let (ids, copies) = databases.columns();
    let workspace = tx.scope().workspace_id().0;
    let properties: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM properties WHERE workspace_id = $1 AND database_id = ANY($2) AND deleted_at IS NULL",
    )
    .bind(workspace)
    .bind(&ids)
    .fetch_all(tx.conn())
    .await?;
    let properties = Copies::of(properties);
    let (originals, new) = properties.columns();
    sqlx::query(
        "INSERT INTO properties (workspace_id, id, name, type, database_id, points_at)
         SELECT $1, new.copy, t.name, t.type, home.copy, coalesce(target.copy, t.points_at)
           FROM unnest($4::uuid[], $5::uuid[]) AS new (id, copy)
           JOIN properties t ON t.workspace_id = $1 AND t.id = new.id
           JOIN unnest($2::uuid[], $3::uuid[]) AS home (id, copy) ON home.id = t.database_id
           LEFT JOIN unnest($2::uuid[], $3::uuid[]) AS target (id, copy) ON target.id = t.points_at",
    )
    .bind(workspace)
    .bind(&ids)
    .bind(&copies)
    .bind(&originals)
    .bind(&new)
    .execute(tx.conn())
    .await?;
    sqlx::query(
        "INSERT INTO database_columns (workspace_id, database_id, property_id, home, position)
         SELECT $1, home.copy, coalesce(new.copy, c.property_id),
                CASE WHEN new.copy IS NULL THEN c.home ELSE home.copy END, c.position
           FROM unnest($2::uuid[], $3::uuid[]) AS home (id, copy)
           JOIN database_columns c ON c.workspace_id = $1 AND c.database_id = home.id
           LEFT JOIN unnest($4::uuid[], $5::uuid[]) AS new (id, copy) ON new.id = c.property_id",
    )
    .bind(workspace)
    .bind(ids)
    .bind(copies)
    .bind(originals)
    .bind(new)
    .execute(tx.conn())
    .await?;
    Ok(properties)
}

/// The options of these properties.
async fn copy_options(tx: &mut WorkspaceTx, properties: &Copies) -> Result<Copies, DbError> {
    let (ids, copies) = properties.columns();
    let workspace = tx.scope().workspace_id().0;
    let options: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM property_options WHERE workspace_id = $1 AND property_id = ANY($2)",
    )
    .bind(workspace)
    .bind(&ids)
    .fetch_all(tx.conn())
    .await?;
    let options = Copies::of(options);
    let (originals, new) = options.columns();
    sqlx::query(
        "INSERT INTO property_options (workspace_id, property_id, id, name, color, position)
         SELECT $1, property.copy, new.copy, o.name, o.color, o.position
           FROM unnest($2::uuid[], $3::uuid[]) AS property (id, copy)
           JOIN property_options o ON o.workspace_id = $1 AND o.property_id = property.id
           JOIN unnest($4::uuid[], $5::uuid[]) AS new (id, copy) ON new.id = o.id",
    )
    .bind(workspace)
    .bind(ids)
    .bind(copies)
    .bind(originals)
    .bind(new)
    .execute(tx.conn())
    .await?;
    Ok(options)
}

/// The views of these databases. A setup names things by their ids, and those of the copy name the copies.
async fn copy_views(
    tx: &mut WorkspaceTx,
    databases: &Copies,
    things: [&Copies; 3],
) -> Result<(), DbError> {
    let (ids, _) = databases.columns();
    let workspace = tx.scope().workspace_id().0;
    let views: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT id, database_id, setup::text FROM database_views WHERE workspace_id = $1 AND database_id = ANY($2)",
    )
    .bind(workspace)
    .bind(ids)
    .fetch_all(tx.conn())
    .await?;
    let (mut originals, mut names, mut homes, mut setups) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (id, database, setup) in views {
        let Some(copy) = databases.0.get(&database) else {
            continue;
        };
        let setup = things.iter().fold(setup, |setup, all| all.put_into(setup));
        originals.push(id);
        // A text that was copied as well calls it this.
        names.push(view_in(PageId(*copy), ViewId(id)).0);
        homes.push(*copy);
        setups.push(setup);
    }
    sqlx::query(
        "INSERT INTO database_views (workspace_id, id, database_id, name, position, setup, version)
         SELECT $1, new.copy, new.home, v.name, v.position, new.setup::jsonb, uuidv7()
           FROM unnest($2::uuid[], $3::uuid[], $4::text[], $5::uuid[]) AS new (id, home, setup, copy)
           JOIN database_views v ON v.workspace_id = $1 AND v.id = new.id",
    )
    .bind(workspace)
    .bind(originals)
    .bind(homes)
    .bind(setups)
    .bind(names)
    .execute(tx.conn())
    .await?;
    Ok(())
}

async fn copy_values(tx: &mut WorkspaceTx, things: [&Copies; 3]) -> Result<(), DbError> {
    let [
        (pages, new_pages),
        (properties, new_properties),
        (options, new_options),
    ] = things.map(Copies::columns);
    sqlx::query(
        "INSERT INTO property_values (workspace_id, page_id, property_id, slot, type, option_id, text_value, number_value,
                                      first_day, last_day, person_id, target_page_id)
         SELECT $1, page.copy, coalesce(property.copy, v.property_id),
                CASE WHEN v.slot = v.option_id THEN coalesce(choice.copy, v.slot)
                     WHEN v.slot = v.target_page_id THEN coalesce(target.copy, v.slot) ELSE v.slot END,
                v.type, coalesce(choice.copy, v.option_id), v.text_value, v.number_value, v.first_day, v.last_day,
                v.person_id, coalesce(target.copy, v.target_page_id)
           FROM unnest($2::uuid[], $3::uuid[]) AS page (id, copy)
           JOIN property_values v ON v.workspace_id = $1 AND v.page_id = page.id
           JOIN properties t ON t.workspace_id = $1 AND t.id = v.property_id AND t.role IS NULL AND t.deleted_at IS NULL
           LEFT JOIN unnest($4::uuid[], $5::uuid[]) AS property (id, copy) ON property.id = v.property_id
           LEFT JOIN unnest($6::uuid[], $7::uuid[]) AS choice (id, copy) ON choice.id = v.option_id
           LEFT JOIN unnest($2::uuid[], $3::uuid[]) AS target (id, copy) ON target.id = v.target_page_id",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(pages)
    .bind(new_pages)
    .bind(properties)
    .bind(new_properties)
    .bind(options)
    .bind(new_options)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Gives the copies of pages, which are there already, what the originals have of properties, and makes a database of the copy
/// of each.
///
/// # Errors
///
/// Fails if a query fails.
pub(crate) async fn copy_with_values(
    tx: &mut WorkspaceTx,
    pages: &BTreeMap<PageId, PageId>,
) -> Result<(), DbError> {
    let originals: Vec<PageId> = pages.keys().copied().collect();
    let copies: Vec<PageId> = pages.values().copied().collect();
    let pages = uuids(&originals).into_iter().zip(uuids(&copies));
    let pages = Copies(pages.collect());
    let databases = copy_databases(tx, &pages).await?;
    let (mut properties, mut options) = (Copies::default(), Copies::default());
    if !databases.0.is_empty() {
        properties = copy_properties(tx, &databases).await?;
        options = copy_options(tx, &properties).await?;
        copy_views(tx, &databases, [&pages, &properties, &options]).await?;
    }
    copy_values(tx, [&pages, &properties, &options]).await
}
