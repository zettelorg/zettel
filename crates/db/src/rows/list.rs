//! One part of the rows of a database.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::PgConnection;
use sqlx::types::Uuid;
use sqlx::types::time::OffsetDateTime;
use zettel_api::{
    ApiErrorCode, Day, GroupKey, PageId, PageNode, Property, PropertyId, Row, RowGroup, RowList,
    RowPlace, RowStands, RowsGroup, SaidSetup, SearchRows, ShownDays, UserId, ViewId, ViewLayout,
};

use super::facts::{self, Facts};
use super::judge::{Asker, is_shown, is_tick};
use super::order::{ListName, Sorting, Standing, groups_of};
use crate::access::{as_reader, named, readable_cte};
use crate::databases::{Reading, Resolved, Resolver, Structure};
use crate::properties::Values;
use crate::tree::read_nodes;
use crate::{Db, DbError, PageAccess, Refusal, Scope};

impl Refusal {
    pub(super) const NO_GROUPS: Self = Self::new(
        ApiErrorCode::BadRequest,
        "these rows are in no groups: say `group_by` as well, or a view that has one",
    )
    .in_field("group");
    const NO_DAYS_TO_SHOW: Self = Self::new(
        ApiErrorCode::BadRequest,
        "say with `date_property` which date the days are about",
    )
    .in_field("date_property");
    const TOO_MANY_PLACES: Self = Self::new(
        ApiErrorCode::BadRequest,
        "these rows are in too many groups for one answer: ask for fewer of them",
    )
    .in_field("page_ids");
    pub(super) const WHICH_GROUP: Self = Self::new(
        ApiErrorCode::BadRequest,
        "these rows are in groups, and each goes on by itself: say with `group` which one",
    )
    .in_field("after");
}

/// The setup that a request means: that of a view, or a table of everything, with what else it says in its place. A calendar
/// is in no groups, whatever it keeps for when it is a board again.
pub(super) async fn asked_for(
    conn: &mut PgConnection,
    scope: &Scope,
    structure: &Structure,
    (view, said): (Option<ViewId>, &SaidSetup),
) -> Result<Resolved, DbError> {
    let view = view.map(|view| structure.view(view)).transpose()?;
    let setups = view.iter().map(|view| &view.setup);
    let resolver = Resolver::find(conn, scope, &structure.columns, (setups, said)).await?;
    let mut base = view.map_or_else(Resolved::default, |view| resolver.stored(&view.setup));
    if base.layout == ViewLayout::Calendar && base.missing().is_none() {
        base.group_by = None;
    }
    let mut now = resolver.said_rows(base, &said.rows)?;
    if let Some(columns) = &said.column_order {
        now.column_order = resolver.named(columns, Reading::Said("columns"))?;
    }
    Ok(now)
}

/// The day that it is in UTC, for whoever does not say which one it is for them.
pub(super) fn today() -> Day {
    OffsetDateTime::now_utc().date().into()
}

/// Which rows are meant, beside the setup.
pub(super) struct Which<'a> {
    pub(super) asker: Asker,
    pub(super) days: Option<ShownDays>,
    pub(super) setup: &'a Resolved,
}

impl Which<'_> {
    fn has(&self, row: &Facts) -> bool {
        let is_shown = self.days.is_none_or(|days| is_shown(self.setup, days, row));
        is_shown && self.asker.fits(self.setup, row)
    }
}

/// All rows of a list in their order, each with where it stands.
pub(super) type Sorted = Vec<(Standing, Facts)>;

/// Those of `rows` that fit, in their order.
pub(super) fn sort(rows: Vec<Facts>, which: &Which<'_>, sorting: &Sorting<'_>) -> Sorted {
    let fitting = rows.into_iter().filter(|row| which.has(row));
    let mut rows: Sorted = fitting.map(|row| (sorting.standing(&row), row)).collect();
    rows.sort_unstable_by(|(one, _), (other, _)| sorting.compare(one, other));
    rows
}

/// Reads the rows that fit, and puts them in their order.
async fn sorted(
    conn: &mut PgConnection,
    (scope, database): (&Scope, PageId),
    which: &Which<'_>,
    sorting: &Sorting<'_>,
) -> Result<Sorted, DbError> {
    let rows = facts::read(conn, scope, database, which.setup).await?;
    Ok(sort(rows, which, sorting))
}

/// The same for whoever wants all rows of a view, such as a file with them.
pub(super) async fn every_row(
    conn: &mut PgConnection,
    (scope, database): (&Scope, PageId),
    structure: &Structure,
    (setup, on): (&Resolved, Option<Day>),
) -> Result<Vec<PageId>, DbError> {
    let which = Which {
        asker: Asker {
            me: scope.user_id().0,
            today: on.unwrap_or_else(today),
        },
        days: None,
        setup,
    };
    let sorting = Sorting::new(setup, structure.columns.places_of_options());
    let rows = sorted(conn, (scope, database), &which, &sorting).await?;
    Ok(rows.into_iter().map(|(_, row)| row.id).collect())
}

/// Some rows one after the other, and where they go on.
#[derive(Debug, Default)]
struct Part {
    rows: Vec<(PageId, RowStands)>,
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
    let stands = RowStands {
        group: group.map(GroupKey::from),
        after: None,
    };
    Ok(Part {
        rows: rows.iter().map(|(_, row)| (row.id, stands)).collect(),
        next: next.transpose()?,
    })
}

/// Where these rows are in a list, or in one group of it, each with the row before it.
fn standing_in(
    list: &[&(Standing, Facts)],
    only: &BTreeSet<PageId>,
    group: Option<RowGroup>,
) -> Vec<(PageId, RowStands)> {
    let ids = || list.iter().map(|(_, row)| row.id);
    let before = std::iter::once(None).chain(ids().map(Some));
    let rows = ids().zip(before).filter(|(id, _)| only.contains(id));
    rows.map(|(id, before)| {
        let stands = RowStands {
            group: group.map(GroupKey::from),
            after: Some(before),
        };
        (id, stands)
    })
    .collect()
}

/// A group with the rows of a list that are under it.
pub(super) struct Grouped<'a> {
    pub(super) group: RowGroup,
    pub(super) name: Option<String>,
    pub(super) rows: Vec<&'a (Standing, Facts)>,
}

/// The groups of a list with their rows, in the order in which they are shown: the options in that of their property, people
/// by name, and the rows without a value at the end.
pub(super) fn in_groups<'a>(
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

/// What every group is called that a list can have by this property, in their order. `None` if they are people.
pub(super) fn names_without_people(property: &Property) -> Option<Vec<(RowGroup, Option<String>)>> {
    if is_tick(property.kind) {
        return Some(vec![(RowGroup::Unticked, None), (RowGroup::Ticked, None)]);
    }
    let options = property.options.as_ref()?.iter();
    let names = options.map(|option| {
        let name = option.name.as_str().to_owned();
        (RowGroup::Thing(option.id.0), Some(name))
    });
    Some(names.chain([(RowGroup::None, None)]).collect())
}

/// The same, also for people.
async fn names_of_groups(
    conn: &mut PgConnection,
    scope: &Scope,
    property: &Property,
    rows: &Sorted,
) -> Result<Vec<(RowGroup, Option<String>)>, DbError> {
    if let Some(names) = names_without_people(property) {
        return Ok(names);
    }
    let mut names = people(conn, scope, (property.id, rows)).await?;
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
    chosen: Vec<(PageId, RowStands)>,
    columns: &[&Property],
) -> Result<Vec<Row>, DbError> {
    let ids: BTreeSet<PageId> = chosen.iter().map(|(id, _)| *id).collect();
    let ids: Vec<PageId> = ids.into_iter().collect();
    let pages = read_nodes(&mut *conn, scope, crate::codec::uuids(&ids)).await?;
    let pages: BTreeMap<PageId, PageNode> = pages.into_iter().map(|page| (page.id, page)).collect();
    let values = Values::read(conn, scope, &ids, columns.iter().copied()).await?;
    let rows = chosen.into_iter().filter_map(|(id, stands)| {
        let page = pages.get(&id)?.clone();
        let values = values.of_page(id, columns.iter().copied());
        Some(Row::new(page, values, stands))
    });
    Ok(rows.collect())
}

/// How many rows a number says at most: nobody has more pages than it can count.
pub(super) fn count(rows: usize) -> u32 {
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
    let said = SaidSetup {
        rows: asked.said_rows(),
        column_order: asked.columns.clone(),
        ..SaidSetup::default()
    };
    let mut setup = asked_for(&mut *conn, scope, &structure, (asked.view_id, &said)).await?;
    let days = asked.days().map_err(|wrong| {
        Refusal::new(ApiErrorCode::BadRequest, wrong.message).in_field(wrong.field)
    })?;
    if days.is_some() {
        // Every row of the days is asked for, and none of them twice.
        setup.group_by = None;
        if setup.date_property.is_none() {
            return Err(Refusal::NO_DAYS_TO_SHOW.into());
        }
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
        setup: &setup,
    };
    let sorting = Sorting::new(&setup, structure.columns.places_of_options());
    let name = ListName::new(&setup, group, days)?;
    let after = asked.after.as_ref();
    let after = after.map(|place| name.read(place, setup.sorts.len()));
    let after = after.transpose()?;
    let rows = sorted(&mut *conn, (scope, database), &which, &sorting).await?;
    let list = List {
        setup: &setup,
        sorting: &sorting,
        days,
        rows: &rows,
    };
    let found = match (setup.group_by, group) {
        (Some(_), None) if after.is_some() => return Err(Refusal::WHICH_GROUP.into()),
        (Some((property, _)), None) => {
            let property = structure.columns.get(property);
            let property = property.ok_or(Refusal::NO_GROUPS)?;
            let names = names_of_groups(&mut *conn, scope, property, &rows).await?;
            list.in_all_groups(&names, asked)?
        }
        (_, group) => list.in_one(group, (&name, after), asked)?,
    };
    if found.part.rows.len() > MOST {
        return Err(Refusal::TOO_MANY_PLACES.into());
    }
    let columns = match &asked.columns {
        Some(_) => {
            let named = setup.column_order.iter();
            named.filter_map(|id| structure.columns.get(*id)).collect()
        }
        None => setup.columns(&structure.columns),
    };
    Ok(RowList {
        items: show(conn, scope, found.part.rows, &columns).await?,
        count: count(found.count),
        groups: found.groups,
        next: found.part.next,
    })
}

/// All rows that fit what somebody asks for, in their order.
struct List<'a> {
    setup: &'a Resolved,
    sorting: &'a Sorting<'a>,
    days: Option<ShownDays>,
    rows: &'a Sorted,
}

impl List<'_> {
    /// Where the last row of the part before stands now. Its place by hand can be another one, if only because all rows have got
    /// new ones in the same order.
    fn now(&self, before: Standing) -> Standing {
        let before = self.sorting.now(before);
        let there = self.rows.iter().find(|(_, row)| before.is_of(row.id));
        match there {
            Some((standing, _)) if standing.is_beside(&before) => standing.clone(),
            Some(_) | None => before,
        }
    }

    /// The first rows of each group, or those that are asked for by their ids.
    fn in_all_groups(
        &self,
        names: &[(RowGroup, Option<String>)],
        asked: &SearchRows,
    ) -> Result<Chosen, DbError> {
        let grouped = in_groups(self.rows, self.setup, names);
        let found = match &asked.page_ids {
            Some(only) => places_in(&grouped, &only.iter().copied().collect()),
            None => {
                let limit = asked.limit.map(|limit| usize::from(limit.get()));
                let most = limit.unwrap_or(RowList::OF_EACH_GROUP);
                overview_of(grouped, most, (self.setup, self.sorting, self.days))?
            }
        };
        Ok(Chosen {
            count: self.rows.len(),
            ..found
        })
    }

    /// The rows of one group, or of the whole list.
    fn in_one(
        &self,
        group: Option<RowGroup>,
        (name, after): (&ListName, Option<Standing>),
        asked: &SearchRows,
    ) -> Result<Chosen, DbError> {
        let is_in = |(_, row): &&(Standing, Facts)| {
            group.is_none_or(|group| groups_of(self.setup, row).contains(&group))
        };
        let list: Vec<&(Standing, Facts)> = self.rows.iter().filter(is_in).collect();
        let part = match &asked.page_ids {
            Some(only) => Part {
                rows: standing_in(&list, &only.iter().copied().collect(), group),
                next: None,
            },
            None => {
                let limit = asked.limit.map(|limit| usize::from(limit.get()));
                let after = after.map(|after| self.now(after));
                let from = (after.as_ref(), limit.unwrap_or(USUAL));
                part(&list, from, (name, self.sorting, group))?
            }
        };
        Ok(Chosen {
            count: list.len(),
            groups: Vec::new(),
            part,
        })
    }
}

/// How many rows one answer has at most.
const MOST: usize = <RowList as zettel_api::InParts>::MOST as usize;

/// Every group with how many rows it has now, and where the rows are that somebody asks about.
fn places_in(grouped: &[Grouped<'_>], only: &BTreeSet<PageId>) -> Chosen {
    let rows = grouped
        .iter()
        .flat_map(|it| standing_in(&it.rows, only, Some(it.group)));
    Chosen {
        part: Part {
            rows: rows.collect(),
            next: None,
        },
        count: 0,
        groups: grouped.iter().map(|it| it.head(None)).collect(),
    }
}

impl Grouped<'_> {
    fn head(&self, next: Option<RowPlace>) -> RowsGroup {
        RowsGroup {
            group: self.group.into(),
            value: self.group.value(),
            name: self.name.clone(),
            count: count(self.rows.len()),
            next,
        }
    }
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
    for one in grouped {
        let of_group = ListName::new(setup, Some(one.group), days)?;
        let has_room = with_rows < RowList::GROUPS_WITH_ROWS;
        with_rows += usize::from(!one.rows.is_empty());
        let shown = if has_room { most } else { 0 };
        let of_one = (&of_group, sorting, Some(one.group));
        let part = part(&one.rows, (None, shown), of_one)?;
        chosen.extend(part.rows);
        groups.push(one.head(part.next));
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
