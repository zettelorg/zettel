//! A database as somebody with a public link gets it: its saved views, their rows and the values of those.
//!
//! Which rows a view has is decided by the same code as for a member, of what this link shows. So nothing else has to be thought of
//! here: a page that the link does not show is in no count, no group and no order, and a filter that names it finds nothing. What a
//! view asks of its rows is not told, and a list goes on after a row and not after a place, because a place says by what the row
//! before is sorted.

use std::collections::BTreeSet;

use sqlx::PgConnection;
use sqlx::types::Uuid;
use zettel_api::{
    Day, GroupKey, PageId, PartOf, Property, PropertyId, PropertyKind, PublicCell, PublicColumn,
    PublicDatabase, PublicGrouping, PublicNamedValue, PublicRow, PublicRowList, PublicRowsGroup,
    PublicView, RowGroup, UserId, ViewId, ViewLayout, ViewSetup,
};

use super::facts::{self, Facts};
use super::judge::Asker;
use super::list::{Grouped, Sorted, Which, count, in_groups, names_without_people, sort, today};
use super::order::{Sorting, Standing};
use crate::databases::{Resolved, Resolver, Structure, Wide};
use crate::properties::VisitedValues;
use crate::public::{Visitor, names_of_people, pages_shown};
use crate::{Db, DbError, Refusal};

/// Which rows a visitor asks for.
#[derive(Debug, Clone)]
pub struct VisitedRows {
    pub view: ViewId,
    /// One group alone, as an answer has named it.
    pub group: Option<GroupKey>,
    /// Which day it is for them. That in UTC if they do not say.
    pub today: Option<Day>,
    pub part: PartOf<PublicRowList>,
}

/// How many rows of each group come together, and of how many groups. That is the most of one part.
const OF_EACH_GROUP: usize = 10;
const GROUPS_WITH_ROWS: usize = 20;

const _: () = assert!(
    OF_EACH_GROUP * GROUPS_WITH_ROWS <= <PublicRowList as zettel_api::InParts>::MOST as usize
);

/// A view with everything in it found. A calendar is in no groups, as for a member.
fn setup_of(resolver: &Resolver<'_>, view: &ViewSetup) -> Resolved {
    let mut setup = resolver.stored(view);
    if setup.layout == ViewLayout::Calendar && setup.missing().is_none() {
        setup.group_by = None;
    }
    setup
}

fn column(setup: &Resolved, property: &Property) -> PublicColumn {
    let width = setup.widths.iter();
    let mut width = width.filter(|(what, _)| *what == Wide::Column(property.id));
    PublicColumn {
        property_id: property.id,
        name: property.name.clone(),
        kind: property.kind,
        width: width.next().map(|(_, width)| *width),
    }
}

/// What stands for a group outside of this crate: of a person, nothing that says who it is.
fn key_of(visitor: &Visitor, kind: PropertyKind, group: RowGroup) -> GroupKey {
    match group {
        RowGroup::Thing(person) if kind == PropertyKind::Person => {
            RowGroup::Thing(visitor.in_place_of(person))
        }
        RowGroup::Thing(_) | RowGroup::None | RowGroup::Ticked | RowGroup::Unticked => group,
    }
    .into()
}

/// Everybody whom one of the rows names, by name, and then whoever is not in the workspace, as one.
async fn people(
    conn: &mut PgConnection,
    visitor: &Visitor,
    (property, rows): (PropertyId, &Sorted),
) -> Result<Vec<(RowGroup, Option<String>)>, DbError> {
    let named = rows.iter().filter_map(|(_, row)| row.of.get(&property));
    let ids: BTreeSet<Uuid> = named.flat_map(|fact| fact.things.iter().copied()).collect();
    let ids: BTreeSet<UserId> = ids.into_iter().map(UserId).collect();
    let mut names = names_of_people(conn, visitor, &ids).await?;
    names.sort_by_key(|(id, name)| (name.as_str().to_lowercase(), *id));
    let names = names.into_iter();
    let names = names.map(|(id, name)| (RowGroup::Thing(id.0), Some(name.into())));
    let nobody = [(RowGroup::Thing(Uuid::nil()), None), (RowGroup::None, None)];
    Ok(names.chain(nobody).collect())
}

/// Some rows of a list, and the one after which it goes on.
struct Part {
    rows: Vec<PageId>,
    next: Option<PageId>,
}

/// `most` rows after the row `after`, which has to be one of them.
fn part_of(
    list: &[&(Standing, Facts)],
    (after, most): (Option<PageId>, usize),
) -> Result<Part, DbError> {
    let begin = match after {
        None => 0,
        Some(after) => {
            let at = list.iter().position(|(_, row)| row.id == after);
            at.ok_or(Refusal::NO_PAGE)? + 1
        }
    };
    let rest = list.get(begin..).unwrap_or_default();
    let rows: Vec<PageId> = rest.iter().take(most).map(|(_, row)| row.id).collect();
    Ok(Part {
        next: rows.last().copied().filter(|_| rest.len() > rows.len()),
        rows,
    })
}

/// The rows that an answer has, each with its group, and what it says beside them.
#[derive(Default)]
struct Chosen {
    rows: Vec<(PageId, Option<GroupKey>)>,
    count: usize,
    groups: Vec<PublicRowsGroup>,
    next: Option<PageId>,
}

/// The first rows of the first groups, one group after the other.
fn overview(grouped: &[(GroupKey, Grouped<'_>)], most: usize) -> Result<Chosen, DbError> {
    let mut chosen = Chosen::default();
    for (at, (key, one)) in grouped.iter().enumerate() {
        let most = if at < GROUPS_WITH_ROWS { most } else { 0 };
        let part = part_of(&one.rows, (None, most))?;
        let rows = part.rows.into_iter().map(|row| (row, Some(*key)));
        chosen.rows.extend(rows);
        chosen.groups.push(PublicRowsGroup {
            group: *key,
            name: one.name.clone(),
            count: count(one.rows.len()),
            next: part.next,
        });
    }
    Ok(chosen)
}

/// The rows that were asked for, of all that the view has.
fn choose(
    rows: &Sorted,
    grouped: Option<Vec<(GroupKey, Grouped<'_>)>>,
    asked: &VisitedRows,
) -> Result<Chosen, DbError> {
    let (after, most) = (asked.part.after, usize::from(asked.part.limit.get()));
    let (list, group) = match (grouped, asked.group) {
        (None, None) => (rows.iter().collect(), None),
        (None, Some(_)) => return Err(Refusal::NO_GROUPS.into()),
        (Some(_), None) if after.is_some() => return Err(Refusal::WHICH_GROUP.into()),
        (Some(grouped), None) => {
            return Ok(Chosen {
                count: rows.len(),
                ..overview(&grouped, most.min(OF_EACH_GROUP))?
            });
        }
        (Some(grouped), Some(group)) => {
            let one = grouped.into_iter().find(|(key, _)| *key == group);
            // One that nobody is in any more.
            (
                one.map(|(_, one)| one.rows).unwrap_or_default(),
                Some(group),
            )
        }
    };
    let part = part_of(&list, (after, most))?;
    Ok(Chosen {
        rows: part.rows.into_iter().map(|row| (row, group)).collect(),
        count: list.len(),
        groups: Vec::new(),
        next: part.next,
    })
}

/// The groups of a view that have a row: which others there could be is not said.
async fn grouped<'r>(
    conn: &mut PgConnection,
    (visitor, structure): (&Visitor, &Structure),
    setup: &Resolved,
    rows: &'r Sorted,
) -> Result<Option<Vec<(GroupKey, Grouped<'r>)>>, DbError> {
    let Some((id, kind)) = setup.group_by else {
        return Ok(None);
    };
    let property = structure.columns.get(id).ok_or(Refusal::NO_GROUPS)?;
    let names = match names_without_people(property) {
        Some(names) => names,
        None => people(conn, visitor, (id, rows)).await?,
    };
    let groups = in_groups(rows, setup, &names).into_iter();
    let groups = groups.filter(|one| !one.rows.is_empty());
    Ok(Some(
        groups
            .map(|one| (key_of(visitor, kind, one.group), one))
            .collect(),
    ))
}

async fn rows_of(
    conn: &mut PgConnection,
    (visitor, database): (&Visitor, PageId),
    asked: &VisitedRows,
) -> Result<PublicRowList, DbError> {
    let structure = Structure::visited(&mut *conn, visitor, database).await?;
    let structure = structure.ok_or(Refusal::NO_PAGE)?;
    let view = structure.views.iter().find(|view| view.id == asked.view);
    let view = &view.ok_or(Refusal::NO_PAGE)?.setup;
    let resolver = [view].into_iter();
    let resolver = Resolver::visited(&mut *conn, visitor, &structure.columns, resolver).await?;
    let setup = setup_of(&resolver, view);
    let sorting = Sorting::new(&setup, structure.columns.places_of_options());
    let which = Which {
        asker: Asker {
            // They are nobody here, and no value names them.
            me: Uuid::max(),
            today: asked.today.unwrap_or_else(today),
        },
        days: None,
        setup: &setup,
    };
    let rows = facts::visited(&mut *conn, visitor, database, &setup).await?;
    let rows = sort(rows, &which, &sorting);
    let groups = grouped(&mut *conn, (visitor, &structure), &setup, &rows).await?;
    let chosen = choose(&rows, groups, asked)?;
    let columns = setup.columns(&structure.columns);
    Ok(PublicRowList {
        items: show(conn, visitor, chosen.rows, &columns).await?,
        count: count(chosen.count),
        groups: chosen.groups,
        next: chosen.next,
    })
}

async fn show(
    conn: &mut PgConnection,
    visitor: &Visitor,
    chosen: Vec<(PageId, Option<GroupKey>)>,
    columns: &[&Property],
) -> Result<Vec<PublicRow>, DbError> {
    let ids: BTreeSet<PageId> = chosen.iter().map(|(id, _)| *id).collect();
    let pages = pages_shown(&mut *conn, visitor, &ids).await?;
    let ids: Vec<PageId> = ids.into_iter().collect();
    let values = VisitedValues::read(conn, visitor, &ids, columns.iter().copied()).await?;
    let rows = chosen.into_iter().filter_map(|(id, group)| {
        let page = pages.iter().find(|page| page.page_id == id)?.clone();
        let cells = columns.iter().filter_map(|column| {
            Some(PublicCell {
                property_id: column.id,
                value: values.get(id, column.id)?.clone(),
            })
        });
        Some(PublicRow {
            page_id: page.page_id,
            title: page.title,
            icon: page.icon,
            kind: page.kind,
            values: cells.collect(),
            group,
        })
    });
    Ok(rows.collect())
}

impl Db {
    /// What a database is made of, for a link that shows its page, and values. `None` for everything else.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn visited_database(
        &self,
        visitor: &Visitor,
        page: PageId,
    ) -> Result<Option<PublicDatabase>, DbError> {
        let mut now = self.one_moment().await?;
        let Some(structure) = Structure::visited(&mut now, visitor, page).await? else {
            return Ok(None);
        };
        let setups = structure.views.iter().map(|view| &view.setup);
        let resolver = Resolver::visited(&mut now, visitor, &structure.columns, setups).await?;
        now.commit().await?;
        let views = structure.views.iter().map(|view| {
            let setup = setup_of(&resolver, &view.setup);
            let by = setup.group_by.and_then(|(id, _)| structure.columns.get(id));
            let title = setup.widths.iter().find(|(what, _)| *what == Wide::Title);
            let columns = setup.columns(&structure.columns).into_iter();
            PublicView {
                id: view.id,
                name: view.name.clone(),
                layout: setup.said().layout,
                title_width: title.map(|(_, width)| *width),
                columns: columns.map(|it| column(&setup, it)).collect(),
                group_by: by.map(|property| PublicGrouping {
                    name: property.name.clone(),
                    kind: property.kind,
                }),
            }
        });
        Ok(Some(PublicDatabase {
            views: views.collect(),
        }))
    }

    /// The rows that a view of a database has, of those that the link shows: a part of them.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`] if the link shows no database with this id, or no values, if the database has no such view, and if `after`
    /// is no row of the list any more. `bad_request` for a group of a view without groups, and for `after` in one with
    /// groups without saying which. Otherwise fails if a query fails.
    pub async fn visited_rows(
        &self,
        visitor: &Visitor,
        page: PageId,
        asked: &VisitedRows,
    ) -> Result<PublicRowList, DbError> {
        let mut now = self.one_moment().await?;
        let found = rows_of(&mut now, (visitor, page), asked).await?;
        now.commit().await?;
        Ok(found)
    }

    /// What a page has in the columns of `database`, the page right above it, in their order. Nothing if the link does not show that,
    /// or shows no values.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn visited_values(
        &self,
        visitor: &Visitor,
        page: PageId,
        database: PageId,
    ) -> Result<Vec<PublicNamedValue>, DbError> {
        let mut now = self.one_moment().await?;
        let Some(structure) = Structure::visited(&mut now, visitor, database).await? else {
            return Ok(Vec::new());
        };
        let columns = || structure.columns.columns();
        let values = VisitedValues::read(&mut now, visitor, &[page], columns()).await?;
        now.commit().await?;
        let named = columns().filter_map(|column| {
            Some(PublicNamedValue {
                name: column.name.clone(),
                value: values.get(page, column.id)?.clone(),
            })
        });
        Ok(named.collect())
    }
}
