//! One part of the rows of a database.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::PgConnection;
use sqlx::types::Uuid;
use sqlx::types::time::OffsetDateTime;
use zettel_api::{
    ApiErrorCode, Day, GroupKey, PageId, PageNode, Property, PropertyId, PropertyKind, Row,
    RowGroup, RowList, RowPlace, RowsGroup, SearchRows, ShownDays, UserId, ViewId,
};

use super::facts::{self, Facts};
use super::judge::{Asker, is_shown, is_tick};
use super::order::{ListName, Sorting, Standing, groups_of};
use crate::access::{as_reader, named, readable_cte};
use crate::databases::{Resolved, Resolver, Structure};
use crate::properties::Values;
use crate::tree::read_nodes;
use crate::{Db, DbError, PageAccess, Refusal, Scope};

impl Refusal {
    const NO_GROUPS: Self = Self::new(
        ApiErrorCode::BadRequest,
        "these rows are in no groups: say `group_by` as well, or a view that has one",
    )
    .in_field("group");
    const NO_DAYS_TO_SHOW: Self = Self::new(
        ApiErrorCode::BadRequest,
        "say with `date_property` which date the days are about",
    )
    .in_field("date_property");
    const WHICH_GROUP: Self = Self::new(
        ApiErrorCode::BadRequest,
        "these rows are in groups, and each goes on by itself: say with `group` which one",
    )
    .in_field("after");
}

/// The setup that a request means: that of a view, or a table of everything, with what else it says in its place.
pub(super) async fn asked_for(
    conn: &mut PgConnection,
    scope: &Scope,
    structure: &Structure,
    (view, said): (Option<ViewId>, &zettel_api::SaidSetup),
) -> Result<Resolved, DbError> {
    let base = match view {
        Some(view) => {
            let setup = &structure.view(view)?.setup;
            structure.resolved(&mut *conn, scope, setup).await?
        }
        None => Resolved::default(),
    };
    let resolver = Resolver::new(scope, &structure.columns);
    resolver.said(conn, base, said).await
}

/// The columns that a setup shows: those that it names, or all of them.
pub(super) fn shown_columns<'a>(structure: &'a Structure, setup: &Resolved) -> Vec<&'a Property> {
    if setup.columns.is_empty() {
        return structure.columns.columns().collect();
    }
    let named = setup.columns.iter();
    named
        .filter_map(|(id, _)| structure.columns.get(*id))
        .collect()
}

/// The day that it is in UTC, for whoever does not say which one it is for them.
fn today() -> Day {
    OffsetDateTime::now_utc().date().into()
}

/// Which rows are meant, beside the setup.
struct Which<'a> {
    asker: Asker,
    days: Option<ShownDays>,
    only: Option<BTreeSet<PageId>>,
    setup: &'a Resolved,
}

impl Which<'_> {
    fn has(&self, row: &Facts) -> bool {
        let is_named = self.only.as_ref().is_none_or(|only| only.contains(&row.id));
        let is_shown = self.days.is_none_or(|days| is_shown(self.setup, days, row));
        is_named && is_shown && self.asker.fits(self.setup, row)
    }
}

/// All rows of a list in their order, each with where it stands.
type Sorted = Vec<(Standing, Facts)>;

/// Reads the rows that fit, and puts them in their order.
async fn sorted(
    conn: &mut PgConnection,
    (scope, database): (&Scope, PageId),
    which: &Which<'_>,
    sorting: &Sorting<'_>,
) -> Result<Sorted, DbError> {
    let rows = facts::read(conn, scope, database, which.setup).await?;
    let fitting = rows.into_iter().filter(|row| which.has(row));
    let mut rows: Sorted = fitting.map(|row| (sorting.standing(&row), row)).collect();
    rows.sort_unstable_by(|(one, _), (other, _)| sorting.compare(one, other));
    Ok(rows)
}

/// The same for whoever wants all rows of a view, such as a file with them.
pub(super) async fn every_row(
    conn: &mut PgConnection,
    (scope, database): (&Scope, PageId),
    structure: &Structure,
    setup: &Resolved,
) -> Result<Vec<PageId>, DbError> {
    let which = Which {
        asker: Asker {
            me: scope.user_id().0,
            today: today(),
        },
        days: None,
        only: None,
        setup,
    };
    let sorting = Sorting::new(setup, structure.columns.columns());
    let rows = sorted(conn, (scope, database), &which, &sorting).await?;
    Ok(rows.into_iter().map(|(_, row)| row.id).collect())
}

/// Some rows one after the other, and where they go on.
#[derive(Debug, Default)]
struct Part {
    rows: Vec<(PageId, Option<GroupKey>)>,
    next: Option<RowPlace>,
}

/// The rows of `list` after a place, `most` of them.
fn part(
    list: &[&(Standing, Facts)],
    (after, most): (Option<&Standing>, usize),
    (name, sorting, group): (&ListName, &Sorting<'_>, Option<RowGroup>),
) -> Result<Part, DbError> {
    let begin = after.map_or(0, |after| {
        list.partition_point(|(standing, _)| sorting.compare(standing, after).is_le())
    });
    let rest = list.get(begin..).unwrap_or_default();
    let rows = rest.get(..most.min(rest.len())).unwrap_or_default();
    let last = rows.last().filter(|_| rest.len() > rows.len());
    let next = last.map(|(standing, _)| name.after(standing));
    let key = group.map(GroupKey::from);
    Ok(Part {
        rows: rows.iter().map(|(_, row)| (row.id, key)).collect(),
        next: next.transpose()?,
    })
}

/// A group with the rows of a list that are under it.
struct Grouped<'a> {
    group: RowGroup,
    name: Option<String>,
    rows: Vec<&'a (Standing, Facts)>,
}

/// The groups of a list with their rows, in the order in which they are shown: the options in that of their property, people
/// by name, and the rows without a value at the end.
fn in_groups<'a>(
    rows: &'a Sorted,
    setup: &Resolved,
    names: &[(RowGroup, Option<String>)],
) -> Vec<Grouped<'a>> {
    let mut by_group: BTreeMap<String, Vec<&(Standing, Facts)>> = BTreeMap::new();
    for row in rows {
        for group in groups_of(setup, &row.1) {
            let key = String::from(GroupKey::from(group));
            by_group.entry(key).or_default().push(row);
        }
    }
    let groups = names.iter().map(|(group, name)| {
        let key = String::from(GroupKey::from(*group));
        Grouped {
            group: *group,
            name: name.clone(),
            rows: by_group.remove(&key).unwrap_or_default(),
        }
    });
    groups.collect()
}

/// What every group is called that a list can have, in their order.
async fn names_of_groups(
    conn: &mut PgConnection,
    scope: &Scope,
    (property, kind): (&Property, PropertyKind),
    rows: &Sorted,
) -> Result<Vec<(RowGroup, Option<String>)>, DbError> {
    if is_tick(kind) {
        return Ok(vec![(RowGroup::Unticked, None), (RowGroup::Ticked, None)]);
    }
    let mut names = match &property.options {
        Some(options) => {
            let options = options.iter();
            let name = |option: &zettel_api::PropertyOption| option.name.as_str().to_owned();
            options
                .map(|option| (RowGroup::Thing(option.id.0), Some(name(option))))
                .collect()
        }
        None => people(conn, scope, (property.id, rows)).await?,
    };
    names.push((RowGroup::None, None));
    Ok(names)
}

/// Everybody whom one of the rows names, by name.
async fn people(
    conn: &mut PgConnection,
    scope: &Scope,
    (property, rows): (PropertyId, &Sorted),
) -> Result<Vec<(RowGroup, Option<String>)>, DbError> {
    let named = rows.iter().filter_map(|(_, row)| row.of.get(&property));
    let ids: BTreeSet<Uuid> = named.flat_map(|fact| fact.things.iter().copied()).collect();
    let ids: Vec<Uuid> = ids.into_iter().collect();
    let sql = concat!(
        readable_cte!(among "SELECT NULL::uuid"),
        "SELECT asked.id, somebody.display_name FROM unnest($5::uuid[]) AS asked (id) ",
        named!("somebody", "asked.id"),
        " ORDER BY lower(somebody.display_name), asked.id"
    );
    let found = as_reader::<(Uuid, Option<String>)>(sql, scope).bind(ids);
    let found = found.fetch_all(conn).await?.into_iter();
    Ok(found
        .map(|(id, name)| (RowGroup::Thing(UserId(id).0), name))
        .collect())
}

/// The rows that were chosen, with their pages and their values.
async fn show(
    conn: &mut PgConnection,
    scope: &Scope,
    chosen: Vec<(PageId, Option<GroupKey>)>,
    columns: &[&Property],
) -> Result<Vec<Row>, DbError> {
    let ids: BTreeSet<PageId> = chosen.iter().map(|(id, _)| *id).collect();
    let ids: Vec<PageId> = ids.into_iter().collect();
    let pages = read_nodes(&mut *conn, scope, crate::codec::uuids(&ids)).await?;
    let pages: BTreeMap<PageId, PageNode> = pages.into_iter().map(|page| (page.id, page)).collect();
    let values = Values::read(conn, scope, &ids, columns.iter().copied()).await?;
    let rows = chosen.into_iter().filter_map(|(id, group)| {
        let page = pages.get(&id)?.clone();
        let values = values.of_page(id, columns.iter().copied());
        Some(Row::new(page, values, group))
    });
    Ok(rows.collect())
}

/// How many rows a number says at most: nobody has more pages than it can count.
fn count(rows: usize) -> u32 {
    u32::try_from(rows).unwrap_or(u32::MAX)
}

impl Db {
    /// The rows of a database that the caller can open, as a request asks for them: a part of them.
    ///
    /// # Errors
    ///
    /// `not_found` if the page is no database, the caller cannot open it any more, or it has no such view. `bad_request` for
    /// whatever in the request is not there or does not fit, and for a place from another list. Otherwise fails if a query
    /// fails.
    pub async fn search_rows(
        &self,
        page: &PageAccess,
        asked: &SearchRows,
    ) -> Result<RowList, DbError> {
        // All of it is of one moment, so that no row is missing that has moved in between.
        let mut now = self.one_moment().await?;
        let found = rows_of(&mut now, (page.scope(), page.page_id()), asked).await?;
        now.commit().await?;
        Ok(found)
    }
}

async fn rows_of(
    conn: &mut PgConnection,
    (scope, database): (&Scope, PageId),
    asked: &SearchRows,
) -> Result<RowList, DbError> {
    let structure = Structure::read(&mut *conn, scope, database).await?;
    let said = (asked.view_id, &asked.said_setup());
    let setup = asked_for(&mut *conn, scope, &structure, said).await?;
    let days = asked.days().map_err(|wrong| {
        Refusal::new(ApiErrorCode::BadRequest, wrong.message).in_field(wrong.field)
    })?;
    if days.is_some() && setup.date_property.is_none() {
        return Err(Refusal::NO_DAYS_TO_SHOW.into());
    }
    let group = asked.group.map(GroupKey::group);
    if group.is_some() && setup.group_by.is_none() {
        return Err(Refusal::NO_GROUPS.into());
    }
    let which = Which {
        asker: Asker {
            me: scope.user_id().0,
            today: asked.today.unwrap_or_else(today),
        },
        days,
        only: asked
            .page_ids
            .as_ref()
            .map(|pages| pages.iter().copied().collect()),
        setup: &setup,
    };
    let sorting = Sorting::new(&setup, structure.columns.columns());
    let name = ListName::new(&setup, group, days)?;
    let after = asked.after.as_ref();
    let after = after.map(|place| name.read(place, setup.sorts.len()));
    let after = after.transpose()?;
    let rows = sorted(&mut *conn, (scope, database), &which, &sorting).await?;
    let limit = asked.limit.map(|limit| usize::from(limit.get()));
    let found = match (setup.group_by, group) {
        (Some(_), None) if after.is_some() => return Err(Refusal::WHICH_GROUP.into()),
        (Some((property, kind)), None) => {
            let property = structure.columns.get(property);
            let property = property.ok_or(Refusal::NO_GROUPS)?;
            let names = names_of_groups(&mut *conn, scope, (property, kind), &rows).await?;
            let most = limit.unwrap_or(RowList::OF_EACH_GROUP);
            let grouped = in_groups(&rows, &setup, &names);
            let groups = overview_of(grouped, most, (&setup, &sorting, days))?;
            Chosen {
                count: rows.len(),
                ..groups
            }
        }
        (_, group) => {
            let is_in = |(_, row): &&(Standing, Facts)| {
                group.is_none_or(|group| groups_of(&setup, row).contains(&group))
            };
            let list: Vec<&(Standing, Facts)> = rows.iter().filter(is_in).collect();
            let from = (after.as_ref(), limit.unwrap_or(USUAL));
            let part = part(&list, from, (&name, &sorting, group))?;
            Chosen {
                count: list.len(),
                groups: Vec::new(),
                part,
            }
        }
    };
    let columns = shown_columns(&structure, &setup);
    Ok(RowList {
        items: show(conn, scope, found.part.rows, &columns).await?,
        count: count(found.count),
        groups: found.groups,
        next: found.part.next,
    })
}

/// The rows to show, and what there is besides.
struct Chosen {
    part: Part,
    count: usize,
    groups: Vec<RowsGroup>,
}

/// How many rows come if nobody says how many.
const USUAL: usize = 100;

/// The first rows of the first groups, one group after the other, and every group with where it goes on.
fn overview_of(
    grouped: Vec<Grouped<'_>>,
    most: usize,
    (setup, sorting, days): (&Resolved, &Sorting<'_>, Option<ShownDays>),
) -> Result<Chosen, DbError> {
    let most = most.min(RowList::OF_EACH_GROUP);
    let (mut chosen, mut groups, mut with_rows) = (Vec::new(), Vec::new(), 0);
    for Grouped { group, name, rows } in grouped {
        let of_group = ListName::new(setup, Some(group), days)?;
        let has_room = with_rows < RowList::GROUPS_WITH_ROWS;
        with_rows += usize::from(!rows.is_empty());
        let shown = if has_room { most } else { 0 };
        let part = part(&rows, (None, shown), (&of_group, sorting, Some(group)))?;
        chosen.extend(part.rows);
        groups.push(RowsGroup {
            group: group.into(),
            name,
            count: count(rows.len()),
            next: part.next,
        });
    }
    Ok(Chosen {
        part: Part {
            rows: chosen,
            next: None,
        },
        count: 0,
        groups,
    })
}
