//! Which properties somebody knows, and which one they mean by a name.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::types::Uuid;
use sqlx::{FromRow, PgConnection, PgExecutor};
use zettel_api::{
    AccessListId, ApiErrorCode, OptionId, PageId, Property, PropertyHome, PropertyId, PropertyKind,
    PropertyOption, PropertyRef, WorkspaceId, WorkspaceRole,
};

use crate::access::{as_reader, goes_everywhere, readable_cte};
use crate::codec::decode;
use crate::public::{Visitor, as_visitor, shown_cte};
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
/// each of them stands and which pages may have a value of it: `(id, part, at, everywhere, on_pages)`. Its own values start at
/// `$5`. What was deleted is not among them.
macro_rules! properties {
    ($chosen:expr) => {
        concat!(
            readable_cte!(),
            ", chosen AS MATERIALIZED (",
            $chosen,
            ")
             SELECT t.id, t.name, folded(t.name) AS folded, t.type, t.role, t.database_id, chosen.part,
                    chosen.everywhere, coalesce(chosen.on_pages, '{}') AS on_pages,
                    (home.access_list_id IN (SELECT id FROM readable)) IS TRUE AS home_is_readable, ",
            knows_all!(),
            " AS knows_all,
                    CASE WHEN target.access_list_id IN (SELECT id FROM readable) THEN t.points_at END AS points_at,
                    o.ids AS option_ids, o.names AS option_names, o.colors AS option_colors,
                    o.positions AS option_positions
               FROM chosen JOIN properties t ON t.workspace_id = $1 AND t.id = chosen.id AND t.deleted_at IS NULL
               LEFT JOIN pages home ON home.workspace_id = $1 AND home.id = t.database_id
               LEFT JOIN pages target ON target.workspace_id = $1 AND target.id = t.points_at
               LEFT JOIN LATERAL (
                 SELECT array_agg(o.id ORDER BY o.position, o.id) AS ids, array_agg(o.name ORDER BY o.position, o.id) AS names,
                        array_agg(o.color ORDER BY o.position, o.id) AS colors,
                        array_agg(o.position ORDER BY o.position, o.id) AS positions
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
    "SELECT p.id, 1 AS part, '' AS at, TRUE AS everywhere, NULL::uuid[] AS on_pages FROM properties p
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

/// The one `$5`, for whoever knows it: by its database, as a member, or by a page that has a value of it.
const ONE: &str = properties!(concat!(
    "SELECT p.id, 1 AS part, '' AS at, TRUE AS everywhere, NULL::uuid[] AS on_pages FROM properties p
       LEFT JOIN pages d ON d.workspace_id = $1 AND d.id = p.database_id
      WHERE p.workspace_id = $1 AND p.id = $5
        AND (CASE WHEN p.database_id IS NULL THEN ",
    knows_all!(),
    " ELSE (d.access_list_id IN (SELECT id FROM readable)) IS TRUE END
             OR EXISTS (SELECT 1 FROM (SELECT v.workspace_id, v.page_id FROM property_values v
                                        WHERE v.property_id = $5 OFFSET 0) v
                         CROSS JOIN LATERAL (
                            SELECT 1 FROM pages q
                             WHERE q.workspace_id = $1 AND q.id = v.page_id
                               AND (q.access_list_id IN (SELECT id FROM readable)) IS TRUE OFFSET 0) q
                         WHERE v.workspace_id = $1))"
));

/// Those that somebody can name about some pages: the columns of the database `$5`, then what the pages `$6` have values
/// of, and with `$7` those of the workspace too, if they know all of them. The pages are known to be readable. With `$7` they
/// may also name what they have taken off one of the pages: an answer has told them how to put it back.
const HERE: &str = properties!(concat!(
    "SELECT id, min(part) AS part, min(at) AS at, bool_or(page IS NULL) AS everywhere,
            array_agg(page) FILTER (WHERE page IS NOT NULL) AS on_pages FROM (
       SELECT c.property_id AS id, 1 AS part, c.position AS at, NULL::uuid AS page FROM database_columns c
         JOIN pages d ON d.workspace_id = $1 AND d.id = c.database_id
        WHERE c.workspace_id = $1 AND c.database_id = $5 AND (d.access_list_id IN (SELECT id FROM readable)) IS TRUE
       UNION ALL
       SELECT v.property_id, 2, '~', v.page_id FROM property_values v WHERE v.workspace_id = $1 AND v.page_id = ANY($6)
       UNION ALL
       SELECT t.property_id, 2, '~', t.page_id FROM taken_values t
        WHERE $7 AND t.workspace_id = $1 AND t.page_id = ANY($6) AND t.user_id = $2
          AND ($8 = '00000000-0000-0000-0000-000000000000'::uuid OR t.token_id = $8)
       UNION ALL
       SELECT p.id, 3, '~', NULL FROM properties p
        WHERE $7 AND p.workspace_id = $1 AND p.database_id IS NULL AND ",
    knows_all!(),
    ") AS all_of GROUP BY id"
));

/// The columns of the database `$7` for somebody with a public link that shows values, and the database too. Where a property is at
/// home and where a relation leads is nothing to them.
const VISITED: &str = concat!(
    shown_cte!("ARRAY[$7::uuid]"),
    "SELECT t.id, t.name, folded(t.name) AS folded, t.type, t.role, NULL::uuid AS database_id, 1 AS part,
            TRUE AS everywhere, '{}'::uuid[] AS on_pages, FALSE AS home_is_readable, FALSE AS knows_all, NULL::uuid AS points_at,
            o.ids AS option_ids, o.names AS option_names, o.colors AS option_colors, o.positions AS option_positions
       FROM shown JOIN link ON link.has_values
       JOIN database_columns c ON c.workspace_id = $1 AND c.database_id = shown.id
       JOIN properties t ON t.workspace_id = $1 AND t.id = c.property_id AND t.deleted_at IS NULL
       LEFT JOIN LATERAL (
         SELECT array_agg(o.id ORDER BY o.position, o.id) AS ids, array_agg(o.name ORDER BY o.position, o.id) AS names,
                array_agg(o.color ORDER BY o.position, o.id) AS colors,
                array_agg(o.position ORDER BY o.position, o.id) AS positions
           FROM property_options o
          WHERE o.workspace_id = $1 AND o.property_id = t.id AND t.role IS NULL
       ) o ON TRUE
      ORDER BY c.position COLLATE \"C\", lower(t.name), t.id"
);

#[derive(FromRow)]
struct PropertyRow {
    id: Uuid,
    name: String,
    folded: String,
    r#type: String,
    role: Option<String>,
    database_id: Option<Uuid>,
    part: i32,
    everywhere: bool,
    on_pages: Vec<Uuid>,
    home_is_readable: bool,
    knows_all: bool,
    points_at: Option<Uuid>,
    option_ids: Option<Vec<Uuid>>,
    option_names: Option<Vec<String>>,
    option_colors: Option<Vec<String>>,
    option_positions: Option<Vec<String>>,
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
    /// Whether every page that was asked about may have a value of it, and not only those that have one.
    everywhere: bool,
    on_pages: BTreeSet<PageId>,
    /// Where each of its options stands among them, by which rows are sorted.
    option_places: BTreeMap<OptionId, String>,
}

impl Known {
    /// How much a name means this property where `page` is meant: the less, the more. `None` if the page may have no value of
    /// it. **The one place that says which page may have a value of which property**: of a column of the database that it is a row
    /// of, of one of the workspace that whoever asks knows, and of whatever else it has a value of already.
    fn rank(&self, page: PageId) -> Option<u8> {
        if self.stands == Stands::AsColumn {
            Some(0)
        } else if self.on_pages.contains(&page) {
            Some(1)
        } else {
            self.everywhere.then_some(2)
        }
    }
}

impl TryFrom<PropertyRow> for Known {
    type Error = DbError;

    fn try_from(mut row: PropertyRow) -> Result<Self, DbError> {
        let kind = kind_of(&row.r#type, row.role.as_deref())?;
        let has_options = matches!(kind, PropertyKind::Select | PropertyKind::MultiSelect);
        let options = options(&mut row)?;
        let positions = row.option_positions.take().unwrap_or_default();
        let ids = options.iter().map(|option| option.id);
        let option_places = ids.zip(positions).collect();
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
            everywhere: row.everywhere,
            on_pages: row.on_pages.into_iter().map(PageId).collect(),
            option_places,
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

    /// One of them. `None` if the caller does not know it.
    pub(crate) async fn one(
        conn: impl PgExecutor<'_>,
        scope: &Scope,
        id: PropertyId,
    ) -> Result<Option<Property>, DbError> {
        let rows = as_reader::<PropertyRow>(ONE, scope).bind(id.0);
        let found = Self::read(rows.fetch_all(conn).await?)?;
        Ok(found.into_properties().into_iter().next())
    }

    pub(crate) async fn here(
        conn: impl PgExecutor<'_>,
        scope: &Scope,
        here: Here<'_>,
    ) -> Result<Self, DbError> {
        let rows = as_reader::<PropertyRow>(HERE, scope)
            .bind(here.database.map(|page| page.0))
            .bind(crate::codec::uuids(here.pages))
            .bind(here.and_others)
            .bind(super::store::taker(scope));
        Self::read(rows.fetch_all(conn).await?)
    }

    /// The columns of a database that a public link shows, none for any other page and for a link that shows no values.
    pub(crate) async fn visited(
        conn: impl PgExecutor<'_>,
        visitor: &Visitor,
        database: PageId,
    ) -> Result<Self, DbError> {
        let rows = as_visitor::<PropertyRow>(VISITED, visitor).bind(database.0);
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

    /// Where each option stands among those of its property, as the table has it.
    pub(crate) fn places_of_options(&self) -> BTreeMap<OptionId, String> {
        let all = self.0.iter().flat_map(|known| &known.option_places);
        all.map(|(option, place)| (*option, place.clone()))
            .collect()
    }

    /// Whether the page is known to have this property by nothing but its value.
    pub(crate) fn is_only_by_value(&self, page: PageId, property: PropertyId) -> bool {
        let known = self.0.iter().find(|known| known.property.id == property);
        known.is_some_and(|known| known.rank(page) == Some(1) && !known.everywhere)
    }

    /// The property that a request means about a page. An id means one alone, and a name the first that is called so, whatever
    /// its case and its accents: `folded` is the name as [`fold`] writes it.
    ///
    /// # Errors
    ///
    /// [`Refusal::UNKNOWN_PROPERTY`] with the names of those that the page may have.
    pub(crate) fn meant_on(
        &self,
        page: PageId,
        (name, folded, field): (&PropertyRef, &str, &'static str),
    ) -> Result<&Property, DbError> {
        let ranked = self
            .0
            .iter()
            .filter_map(|known| Some((known.rank(page)?, known)));
        let ranked: Vec<(u8, &Known)> = ranked.collect();
        let is_meant = |known: &Known| match name.id() {
            Some(id) => known.property.id == id,
            None => known.folded == folded,
        };
        let meant = ranked.iter().filter(|(_, known)| is_meant(known));
        let found = meant.min_by_key(|(rank, _)| *rank);
        found.map(|(_, known)| &known.property).ok_or_else(|| {
            let there = ranked.iter().map(|(_, known)| &known.property);
            unknown(name, field, there)
        })
    }

    /// The same among the columns of a database, or among whatever else these are.
    pub(crate) fn meant(
        &self,
        (name, folded, field): (&PropertyRef, &str, &'static str),
    ) -> Result<&Property, DbError> {
        let found = match name.id() {
            Some(id) => self.get(id),
            None => {
                let called = self.0.iter().find(|known| known.folded == folded);
                called.map(|known| &known.property)
            }
        };
        found.ok_or_else(|| unknown(name, field, self.iter()))
    }
}

fn unknown<'a>(
    name: &PropertyRef,
    field: &'static str,
    there: impl Iterator<Item = &'a Property>,
) -> DbError {
    Refusal::UNKNOWN_PROPERTY.about(Named::Said {
        words: format!("\"{}\"", name.as_str()),
        field,
        choices: there.map(|it| it.name.as_str().to_owned()).collect(),
    })
}

/// Names of properties as Postgres compares them, each beside the name that it was made of. Without a query if all of them are
/// ids.
pub(crate) async fn fold_names<'a>(
    conn: &mut PgConnection,
    names: impl Iterator<Item = &'a PropertyRef>,
) -> Result<BTreeMap<&'a str, String>, DbError> {
    let names = names.filter(|name| name.id().is_none());
    let names: BTreeSet<&str> = names.map(PropertyRef::as_str).collect();
    let names: Vec<&str> = names.into_iter().collect();
    if names.is_empty() {
        return Ok(BTreeMap::new());
    }
    let folded = fold(conn, &names).await?;
    Ok(names.into_iter().zip(folded).collect())
}

/// Names as Postgres compares them.
pub(crate) async fn fold(conn: &mut PgConnection, names: &[&str]) -> Result<Vec<String>, DbError> {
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

/// The databases that show a property, or that it belongs to, each with its access list.
pub(crate) async fn databases_showing(
    conn: impl PgExecutor<'_>,
    workspace: WorkspaceId,
    property: PropertyId,
) -> Result<Vec<(PageId, AccessListId)>, DbError> {
    let found: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT p.id, p.access_list_id FROM (
           SELECT c.database_id AS id FROM database_columns c WHERE c.workspace_id = $1 AND c.property_id = $2
           UNION
           SELECT t.database_id FROM properties t WHERE t.workspace_id = $1 AND t.id = $2 AND t.database_id IS NOT NULL
         ) shown CROSS JOIN LATERAL (
           SELECT q.id, q.access_list_id FROM pages q WHERE q.workspace_id = $1 AND q.id = shown.id OFFSET 0) p
          ORDER BY p.id",
    )
    .bind(workspace.0)
    .bind(property.0)
    .fetch_all(conn)
    .await?;
    let found = found.into_iter();
    Ok(found
        .map(|(page, list)| (PageId(page), AccessListId(list)))
        .collect())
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
