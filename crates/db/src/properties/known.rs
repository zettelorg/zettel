//! Which properties somebody knows, and which one they mean by a name.

use sqlx::types::Uuid;
use sqlx::{FromRow, PgConnection, PgExecutor};
use zettel_api::{
    AccessListId, ApiErrorCode, OptionId, PageId, Property, PropertyHome, PropertyId, PropertyKind,
    PropertyOption, PropertyRef, WorkspaceId, WorkspaceRole,
};

use crate::access::{as_reader, goes_everywhere, readable_cte};
use crate::codec::decode;
use crate::{DbError, KnownTo, Named, Refusal, Scope};

impl Refusal {
    /// For a name or an id in the body of a request. It says the same of one that the caller does not know of.
    pub(crate) const UNKNOWN_PROPERTY: Self = Self::new(
        ApiErrorCode::BadRequest,
        "you can see no property here that is called so",
    );

    /// For one in the address of a request.
    pub(crate) const NO_PROPERTY: Self = Self::new(ApiErrorCode::NotFound, "no such property");
}

/// Whether the reader of a statement that begins with [`readable_cte`] knows every property of the workspace: a member who
/// is no guest, and no program for one space.
macro_rules! knows_all {
    () => {
        concat!(
            "(",
            goes_everywhere!(),
            " AND EXISTS (SELECT 1 FROM me WHERE me.role <> 'guest'))"
        )
    };
}

/// A statement for properties as their reader may know them: [`PropertyRow`]. `$chosen` is a query for their ids, with where
/// each of them stands: `(id, part, at)`. Its own values start at `$5`. What was deleted is not among them.
macro_rules! properties {
    ($chosen:expr) => {
        concat!(
            readable_cte!(),
            ", chosen AS MATERIALIZED (",
            $chosen,
            ")
             SELECT t.id, t.name, folded(t.name) AS folded, t.type, t.role, t.database_id, chosen.part,
                    (home.access_list_id IN (SELECT id FROM readable)) IS TRUE AS home_is_readable, ",
            knows_all!(),
            " AS knows_all,
                    CASE WHEN target.access_list_id IN (SELECT id FROM readable) THEN t.points_at END AS points_at,
                    o.ids AS option_ids, o.names AS option_names, o.colors AS option_colors
               FROM chosen JOIN properties t ON t.workspace_id = $1 AND t.id = chosen.id AND t.deleted_at IS NULL
               LEFT JOIN pages home ON home.workspace_id = $1 AND home.id = t.database_id
               LEFT JOIN pages target ON target.workspace_id = $1 AND target.id = t.points_at
               LEFT JOIN LATERAL (
                 SELECT array_agg(o.id ORDER BY o.position, o.id) AS ids, array_agg(o.name ORDER BY o.position, o.id) AS names,
                        array_agg(o.color ORDER BY o.position, o.id) AS colors
                   FROM property_options o
                  WHERE o.workspace_id = $1 AND o.property_id = t.id AND t.role IS NULL
               ) o ON TRUE
              ORDER BY chosen.part, chosen.at COLLATE \"C\", lower(t.name), t.id"
        )
    };
}

/// Those of the workspace: all of them for whoever knows all, and for everybody else those that a page has a value of which
/// they can read. It goes through the values one by one, until one of them can be read, as `seen_tags!` does.
const OF_WORKSPACE: &str = properties!(concat!(
    "SELECT p.id, 1 AS part, '' AS at FROM properties p
      WHERE p.workspace_id = $1 AND p.database_id IS NULL AND p.deleted_at IS NULL
        AND (",
    knows_all!(),
    " OR EXISTS (SELECT 1 FROM (SELECT v.workspace_id, v.page_id FROM property_values v
                                 WHERE v.property_id = p.id OFFSET 0) v
                  CROSS JOIN LATERAL (
                     SELECT 1 FROM pages q
                      WHERE q.workspace_id = $1 AND q.id = v.page_id
                        AND (q.access_list_id IN (SELECT id FROM readable)) IS TRUE OFFSET 0) q
                  WHERE v.workspace_id = $1))"
));

/// Those that somebody can name about some pages: the columns of the database `$5`, then what the pages `$6` have values
/// of, and with `$7` those of the workspace too, if they know all of them. The pages are known to be readable.
const HERE: &str = properties!(concat!(
    "SELECT id, min(part) AS part, min(at) AS at FROM (
       SELECT c.property_id AS id, 1 AS part, c.position AS at FROM database_columns c
         JOIN pages d ON d.workspace_id = $1 AND d.id = c.database_id
        WHERE c.workspace_id = $1 AND c.database_id = $5 AND (d.access_list_id IN (SELECT id FROM readable)) IS TRUE
       UNION ALL
       SELECT v.property_id, 2, '~' FROM property_values v WHERE v.workspace_id = $1 AND v.page_id = ANY($6)
       UNION ALL
       SELECT p.id, 3, '~' FROM properties p
        WHERE $7 AND p.workspace_id = $1 AND p.database_id IS NULL AND ",
    knows_all!(),
    ") AS all_of GROUP BY id"
));

#[derive(FromRow)]
struct PropertyRow {
    id: Uuid,
    name: String,
    folded: String,
    r#type: String,
    role: Option<String>,
    database_id: Option<Uuid>,
    part: i32,
    home_is_readable: bool,
    knows_all: bool,
    points_at: Option<Uuid>,
    option_ids: Option<Vec<Uuid>>,
    option_names: Option<Vec<String>>,
    option_colors: Option<Vec<String>>,
}

/// The kind of a property as its two columns say it.
pub(crate) fn kind_of(stored: &str, role: Option<&str>) -> Result<PropertyKind, DbError> {
    Ok(match (stored, role) {
        ("multi_select", Some("tags")) => PropertyKind::Tags,
        ("multi_select", _) => PropertyKind::MultiSelect,
        ("select", _) => PropertyKind::Select,
        ("text", _) => PropertyKind::Text,
        ("number", _) => PropertyKind::Number,
        ("checkbox", _) => PropertyKind::Checkbox,
        ("date", _) => PropertyKind::Date,
        ("person", _) => PropertyKind::Person,
        ("relation", _) => PropertyKind::Relation,
        ("url", _) => PropertyKind::Url,
        (other, _) => {
            let error = anyhow::anyhow!("{other:?} is no kind of property");
            return Err(DbError::Internal(error));
        }
    })
}

/// The other way round.
pub(crate) fn stored_kind(kind: PropertyKind) -> &'static str {
    match kind {
        PropertyKind::Tags | PropertyKind::MultiSelect => "multi_select",
        PropertyKind::Select => "select",
        PropertyKind::Text => "text",
        PropertyKind::Number => "number",
        PropertyKind::Checkbox => "checkbox",
        PropertyKind::Date => "date",
        PropertyKind::Person => "person",
        PropertyKind::Relation => "relation",
        PropertyKind::Url => "url",
    }
}

fn options(row: &mut PropertyRow) -> Result<Vec<PropertyOption>, DbError> {
    let ids = row.option_ids.take().unwrap_or_default().into_iter();
    let names = row.option_names.take().unwrap_or_default().into_iter();
    let colors = row.option_colors.take().unwrap_or_default().into_iter();
    let options = ids.zip(names).zip(colors).map(|((id, name), color)| {
        Ok(PropertyOption {
            id: OptionId(id),
            name: decode(name)?,
            color: decode(color.as_str())?,
        })
    });
    options.collect()
}

/// How a property is there where somebody looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stands {
    /// It is a column of the database.
    AsColumn,
    /// Only a page has a value of it, or it is one of the workspace.
    Beside,
}

/// One property that somebody knows.
#[derive(Debug, Clone)]
pub(crate) struct Known {
    pub(crate) property: Property,
    folded: String,
    pub(crate) stands: Stands,
}

impl TryFrom<PropertyRow> for Known {
    type Error = DbError;

    fn try_from(mut row: PropertyRow) -> Result<Self, DbError> {
        let kind = kind_of(&row.r#type, row.role.as_deref())?;
        let has_options = matches!(kind, PropertyKind::Select | PropertyKind::MultiSelect);
        let options = options(&mut row)?;
        let (home, database_id) = match row.database_id {
            Some(database) if row.home_is_readable => {
                (PropertyHome::Database, Some(PageId(database)))
            }
            None if row.knows_all => (PropertyHome::Workspace, None),
            Some(_) | None => (PropertyHome::NotTold, None),
        };
        Ok(Self {
            property: Property {
                id: PropertyId(row.id),
                name: decode(row.name)?,
                kind,
                options: has_options.then_some(options),
                relates_to: row.points_at.map(PageId),
                home,
                database_id,
            },
            folded: row.folded,
            stands: if row.part == 1 {
                Stands::AsColumn
            } else {
                Stands::Beside
            },
        })
    }
}

/// The properties that somebody can name in one place, those first that a name means first.
#[derive(Debug, Clone, Default)]
pub(crate) struct KnownProperties(Vec<Known>);

/// About what properties are asked.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Here<'a> {
    /// The database whose columns count.
    pub(crate) database: Option<PageId>,
    /// Pages that the caller can read, with whatever they have values of.
    pub(crate) pages: &'a [PageId],
    /// Whether those of the workspace count, of which nothing has a value here yet.
    pub(crate) and_others: bool,
}

impl KnownProperties {
    /// Those of the workspace.
    pub(crate) async fn of_workspace(
        conn: impl PgExecutor<'_>,
        scope: &Scope,
    ) -> Result<Self, DbError> {
        let rows = as_reader::<PropertyRow>(OF_WORKSPACE, scope);
        Self::read(rows.fetch_all(conn).await?)
    }

    pub(crate) async fn here(
        conn: impl PgExecutor<'_>,
        scope: &Scope,
        here: Here<'_>,
    ) -> Result<Self, DbError> {
        let rows = as_reader::<PropertyRow>(HERE, scope)
            .bind(here.database.map(|page| page.0))
            .bind(crate::codec::uuids(here.pages))
            .bind(here.and_others);
        Self::read(rows.fetch_all(conn).await?)
    }

    fn read(rows: Vec<PropertyRow>) -> Result<Self, DbError> {
        let all = rows.into_iter().map(Known::try_from);
        all.collect::<Result<_, _>>().map(Self)
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &Property> {
        self.0.iter().map(|known| &known.property)
    }

    /// Those that are columns of the database, in their order.
    pub(crate) fn columns(&self) -> impl Iterator<Item = &Property> {
        let columns = self.0.iter();
        let columns = columns.filter(|known| known.stands == Stands::AsColumn);
        columns.map(|known| &known.property)
    }

    pub(crate) fn get(&self, id: PropertyId) -> Option<&Property> {
        self.iter().find(|property| property.id == id)
    }

    pub(crate) fn into_properties(self) -> Vec<Property> {
        self.0.into_iter().map(|known| known.property).collect()
    }

    /// The properties that these mean, in the same order. An id means one alone, and a name the first that is called so,
    /// whatever its case and its accents.
    ///
    /// # Errors
    ///
    /// [`Refusal::UNKNOWN_PROPERTY`] about the first that means none, with the names of those that there are. Otherwise fails if
    /// the query fails.
    pub(crate) async fn meant_by(
        &self,
        conn: &mut PgConnection,
        said: &[(&PropertyRef, &'static str)],
    ) -> Result<Vec<&Property>, DbError> {
        let names: Vec<&str> = said.iter().map(|(name, _)| name.as_str()).collect();
        let is_named = said.iter().any(|(name, _)| name.id().is_none());
        let folded = if is_named {
            fold(conn, &names).await?
        } else {
            vec![String::new(); names.len()]
        };
        let found = said.iter().zip(&folded).map(|((name, field), folded)| {
            let found = match name.id() {
                Some(id) => self.get(id),
                None => self.called(folded),
            };
            found.ok_or_else(|| {
                Refusal::UNKNOWN_PROPERTY.about(Named::Said {
                    words: format!("\"{}\"", name.as_str()),
                    field,
                    choices: self.iter().map(|it| it.name.as_str().to_owned()).collect(),
                })
            })
        });
        found.collect()
    }

    fn called(&self, folded: &str) -> Option<&Property> {
        let found = self.0.iter().find(|known| known.folded == folded);
        found.map(|known| &known.property)
    }
}

/// Names as Postgres compares them.
async fn fold(conn: &mut PgConnection, names: &[&str]) -> Result<Vec<String>, DbError> {
    let folded = "SELECT folded(said.name) FROM unnest($1::text[]) WITH ORDINALITY AS said (name, nth) ORDER BY said.nth";
    Ok(sqlx::query_scalar(folded)
        .bind(names)
        .fetch_all(conn)
        .await?)
}

/// Whether somebody who does not know all properties of the workspace knows this one, by a page that has a value of it.
pub(crate) async fn is_known_by_a_page(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    property: PropertyId,
) -> Result<bool, DbError> {
    let sql = concat!(
        readable_cte!(),
        "SELECT EXISTS (
           SELECT 1 FROM (SELECT v.workspace_id, v.page_id FROM property_values v WHERE v.property_id = $5 OFFSET 0) v
            CROSS JOIN LATERAL (
               SELECT 1 FROM pages q WHERE q.workspace_id = $1 AND q.id = v.page_id
                  AND (q.access_list_id IN (SELECT id FROM readable)) IS TRUE OFFSET 0) q
            WHERE v.workspace_id = $1)"
    );
    let found: (bool,) = as_reader(sql, scope)
        .bind(property.0)
        .fetch_one(conn)
        .await?;
    Ok(found.0)
}

/// Whether the caller knows every property of the workspace.
pub(crate) fn knows_all(scope: &Scope) -> bool {
    !scope.is_confined() && scope.require(WorkspaceRole::Member).is_ok()
}

/// Who hears of a change to a property that is at home there.
pub(crate) fn known_to(database: Option<PageId>) -> KnownTo {
    match database {
        None => KnownTo::Members,
        Some(_) => KnownTo::Readers,
    }
}

/// The access lists of whatever shows a property: the pages that have a value of it, in the trash or not, and the
/// databases with a column of it.
pub(crate) async fn lists_showing(
    conn: impl PgExecutor<'_>,
    workspace: WorkspaceId,
    property: PropertyId,
) -> Result<Vec<AccessListId>, DbError> {
    let lists: Vec<Uuid> = sqlx::query_scalar(
        // Each page is looked up by itself: beside a join, one plan for all values reads every page of the workspace.
        "SELECT DISTINCT (SELECT p.access_list_id FROM pages p WHERE p.workspace_id = $1 AND p.id = shown.id) FROM (
           SELECT v.page_id AS id FROM property_values v WHERE v.workspace_id = $1 AND v.property_id = $2
           UNION ALL
           SELECT c.database_id FROM database_columns c WHERE c.workspace_id = $1 AND c.property_id = $2
           UNION ALL
           SELECT t.database_id FROM properties t WHERE t.workspace_id = $1 AND t.id = $2 AND t.database_id IS NOT NULL
         ) shown",
    )
    .bind(workspace.0)
    .bind(property.0)
    .fetch_all(conn)
    .await?;
    Ok(lists.into_iter().map(AccessListId).collect())
}
