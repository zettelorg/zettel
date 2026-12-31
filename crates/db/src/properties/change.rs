//! Changing what pages have of their properties. [`change_values`] is the only function that writes a value but for tags: a
//! change on one page, a new row with values, a row that is dragged into a group and many rows at once all come here.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::types::Uuid;
use sqlx::types::time::Date;
use zettel_api::{
    AccessLevel, AccessListId, ApiErrorCode, ChangedValues, PageId, Property, PropertyId,
    PropertyKind, SaidValue, ValueChange, ValueEdit, ValuesWere,
};

use super::cell::{Cell, names_things};
use super::known::{Here, KnownProperties, knows_all, stored_kind};
use super::named::{Finder, For, Words, the_only};
use super::read::Values;
use crate::search::touch_search;
use crate::tags::make_property;
use crate::tree::{LivePage, announce_changed};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Named, Refusal, Scope, WorkspaceSignal};

impl Refusal {
    const TOO_MANY_IN_A_CELL: Self =
        Self::new(ApiErrorCode::Conflict, "it holds at most 100 things");
    const VALUE_CHANGED: Self = Self::new(
        ApiErrorCode::ValueChanged,
        "it has another value by now than the one that was expected",
    );
    const SAID_TWICE: Self = Self::new(
        ApiErrorCode::BadRequest,
        "the property is named twice, once by its name and once by its id",
    );
}

/// What is to change on one page. The caller has read under the lock that they may edit it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PageChange<'a> {
    pub(crate) page: &'a LivePage,
    pub(crate) edits: &'a [ValueEdit],
}

/// How the request says its changes, for a refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SaidIn {
    /// In the fields of the request itself.
    Fields,
    /// In a list of rows.
    Rows,
}

impl SaidIn {
    fn field(self, edit: &ValueEdit) -> &'static str {
        match self {
            Self::Fields => edit.field(),
            Self::Rows => "rows",
        }
    }
}

/// One edit, with the property that it means.
struct Meant<'a> {
    page: &'a LivePage,
    property: &'a Property,
    edit: &'a ValueEdit,
    field: &'static str,
}

impl Meant<'_> {
    fn cell(&self) -> (PageId, PropertyId) {
        (self.page.page_id(), self.property.id)
    }

    /// The same refusal about this cell.
    fn refused(&self, refusal: Refusal) -> DbError {
        let name = self.property.name.as_str();
        let words = if self.field == "rows" {
            format!("\"{name}\" of the page {}", self.page.page_id().0)
        } else {
            format!("\"{name}\"")
        };
        refusal.about(Named::Said {
            words,
            field: self.field,
            choices: Vec::new(),
        })
    }

    /// The cell that somebody says.
    async fn read(
        &self,
        tx: &mut WorkspaceTx,
        finder: &mut Finder,
        (said, why, field): (&SaidValue, For, &'static str),
        there: &BTreeSet<Uuid>,
    ) -> Result<Cell, DbError> {
        let kind = self.property.kind;
        if !names_things(kind) {
            return Cell::read(kind, said).map_err(|refusal| self.refused(refusal));
        }
        let is_one = kind == PropertyKind::Select;
        let wrong = if is_one {
            Refusal::ONE_OPTION
        } else {
            Refusal::NO_NAMES
        };
        let words = Words {
            property: self.property,
            words: said.listed().ok_or_else(|| self.refused(wrong))?,
            why,
            field,
        };
        let things = finder.things(tx, words, there).await?;
        if is_one {
            return the_only(&things).map_err(|refusal| self.refused(refusal));
        }
        Ok(Cell::of_things(things))
    }

    /// What the cell holds after the change.
    async fn after(
        &self,
        tx: &mut WorkspaceTx,
        finder: &mut Finder,
        before: &Cell,
    ) -> Result<Cell, DbError> {
        let there = before.things();
        let after = match &self.edit.change {
            ValueChange::Set(said) => {
                let said = (said, For::Having, self.field);
                self.read(tx, finder, said, &there).await?
            }
            ValueChange::Adjust { add, remove } => {
                if !names_things(self.property.kind) || self.property.kind == PropertyKind::Select {
                    return Err(self.refused(Refusal::HOLDS_ONE));
                }
                let words = |words, why| Words {
                    property: self.property,
                    words,
                    why,
                    field: self.field,
                };
                let add = finder.things(tx, words(add, For::Having), &there).await?;
                let lost = finder
                    .things(tx, words(remove, For::Losing), &there)
                    .await?;
                let left = there.difference(&lost).copied();
                Cell::of_things(left.chain(add).collect())
            }
        };
        if after.things().len() > SaidValue::MAX_IN_A_CELL {
            return Err(self.refused(Refusal::TOO_MANY_IN_A_CELL));
        }
        if let Some(expected) = &self.edit.expected {
            let field = if self.field == "rows" {
                self.field
            } else {
                "expected"
            };
            let expected = (expected, For::Losing, field);
            let expected = self.read(tx, finder, expected, &there).await?;
            if expected != *before && after != *before {
                return Err(self.refused(Refusal::VALUE_CHANGED));
            }
        }
        Ok(after)
    }
}

/// What one property of one page was, and what it becomes.
struct Swap {
    page: PageId,
    property: PropertyId,
    kind: PropertyKind,
    before: Cell,
    after: Cell,
}

/// Rows of `property_values`, a column at a time.
#[derive(Debug, Default)]
struct NewValues {
    pages: Vec<Uuid>,
    properties: Vec<Uuid>,
    kinds: Vec<&'static str>,
    options: Vec<Option<Uuid>>,
    texts: Vec<Option<String>>,
    numbers: Vec<Option<f64>>,
    first_days: Vec<Option<Date>>,
    last_days: Vec<Option<Date>>,
    people: Vec<Option<Uuid>>,
    targets: Vec<Option<Uuid>>,
}

impl NewValues {
    /// One row for a value, or one for each thing that is new in it.
    fn add(&mut self, swap: &Swap) {
        let new = swap
            .after
            .things()
            .difference(&swap.before.things())
            .copied()
            .map(Some)
            .collect::<Vec<_>>();
        let things = match &swap.after {
            Cell::Empty => return,
            Cell::Several(_) => new,
            Cell::One(id) => vec![Some(*id)],
            Cell::Text(_) | Cell::Url(_) | Cell::Number(_) | Cell::Ticked | Cell::Days(..) => {
                vec![None]
            }
        };
        for thing in things {
            self.pages.push(swap.page.0);
            self.properties.push(swap.property.0);
            self.kinds.push(stored_kind(swap.kind));
            self.texts.push(match &swap.after {
                Cell::Text(text) => Some(text.as_str().to_owned()),
                Cell::Url(url) => Some(url.as_str().to_owned()),
                Cell::Empty
                | Cell::Number(_)
                | Cell::Ticked
                | Cell::Days(..)
                | Cell::One(_)
                | Cell::Several(_) => None,
            });
            self.numbers.push(match &swap.after {
                Cell::Number(number) => Some(f64::from(*number)),
                Cell::Empty
                | Cell::Text(_)
                | Cell::Url(_)
                | Cell::Ticked
                | Cell::Days(..)
                | Cell::One(_)
                | Cell::Several(_) => None,
            });
            let (first, last) = match &swap.after {
                Cell::Days(first, last) => (Some(*first), *last),
                Cell::Empty
                | Cell::Text(_)
                | Cell::Url(_)
                | Cell::Number(_)
                | Cell::Ticked
                | Cell::One(_)
                | Cell::Several(_) => (None, None),
            };
            self.first_days.push(first.map(Date::from));
            self.last_days.push(last.map(Date::from));
            let only = |is_so: bool| thing.filter(|_| is_so);
            self.people.push(only(swap.kind == PropertyKind::Person));
            self.targets.push(only(swap.kind == PropertyKind::Relation));
            self.options.push(only(matches!(
                swap.kind,
                PropertyKind::Select | PropertyKind::MultiSelect | PropertyKind::Tags
            )));
        }
    }

    async fn insert(self, tx: &mut WorkspaceTx) -> Result<(), DbError> {
        if self.pages.is_empty() {
            return Ok(());
        }
        sqlx::query(
            "INSERT INTO property_values (workspace_id, page_id, property_id, slot, type, option_id, text_value,
                                          number_value, first_day, last_day, person_id, target_page_id)
             SELECT $1, page_id, property_id,
                    CASE WHEN type IN ('multi_select', 'person', 'relation') THEN coalesce(option_id, person_id, target_id)
                         ELSE '00000000-0000-0000-0000-000000000000' END,
                    type, option_id, words, number, first_day, last_day, person_id, target_id
               FROM unnest($2::uuid[], $3::uuid[], $4::text[], $5::uuid[], $6::text[], $7::float8[], $8::date[],
                           $9::date[], $10::uuid[], $11::uuid[])
                      AS new (page_id, property_id, type, option_id, words, number, first_day, last_day, person_id, target_id)",
        )
        .bind(tx.scope().workspace_id().0)
        .bind(self.pages)
        .bind(self.properties)
        .bind(self.kinds)
        .bind(self.options)
        .bind(self.texts)
        .bind(self.numbers)
        .bind(self.first_days)
        .bind(self.last_days)
        .bind(self.people)
        .bind(self.targets)
        .execute(tx.conn())
        .await?;
        Ok(())
    }
}

/// Takes away what goes: of what holds one value, whatever was there, and otherwise only the things that are named, so that a
/// page which the caller cannot open stays in a relation.
async fn take_away(tx: &mut WorkspaceTx, swaps: &[Swap]) -> Result<(), DbError> {
    let (mut pages, mut properties, mut slots) = (Vec::new(), Vec::new(), Vec::new());
    for swap in swaps {
        let gone: Vec<Uuid> = match (&swap.before, &swap.after) {
            (Cell::Empty, _) => Vec::new(),
            (Cell::Several(before), after) => before.difference(&after.things()).copied().collect(),
            _ => vec![Uuid::nil()],
        };
        for slot in gone {
            pages.push(swap.page.0);
            properties.push(swap.property.0);
            slots.push(slot);
        }
    }
    if pages.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "DELETE FROM property_values v USING unnest($2::uuid[], $3::uuid[], $4::uuid[]) AS gone (page_id, property_id, slot)
          WHERE v.workspace_id = $1 AND v.page_id = gone.page_id AND v.property_id = gone.property_id AND v.slot = gone.slot",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(pages)
    .bind(properties)
    .bind(slots)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Tells everybody who reads the pages. A tag is in the index of search, and is told of as tags are.
async fn tell(
    tx: &mut WorkspaceTx,
    changes: &[PageChange<'_>],
    swaps: &[Swap],
) -> Result<(), DbError> {
    let lists: BTreeMap<PageId, AccessListId> = changes
        .iter()
        .map(|change| (change.page.page_id(), change.page.list().effective()))
        .collect();
    let (tags, others): (Vec<&Swap>, Vec<&Swap>) = swaps
        .iter()
        .partition(|swap| swap.kind == PropertyKind::Tags);
    let tagged: BTreeSet<PageId> = tags.iter().map(|swap| swap.page).collect();
    if !tagged.is_empty() {
        let pages: Vec<PageId> = tagged.iter().copied().collect();
        touch_search(tx, &pages).await?;
        let on = tagged.iter();
        let on: Vec<_> = on
            .filter_map(|page| Some((*page, *lists.get(page)?)))
            .collect();
        announce_changed(tx, on);
    }
    let mut by_list: BTreeMap<AccessListId, BTreeSet<PageId>> = BTreeMap::new();
    for swap in others {
        if let Some(list) = lists.get(&swap.page) {
            by_list.entry(*list).or_default().insert(swap.page);
        }
    }
    for (list, pages) in by_list {
        tx.signal(WorkspaceSignal::Values {
            list,
            page_ids: pages.into_iter().collect(),
        });
    }
    Ok(())
}

/// Every edit with the property that it means, in the order of the request.
async fn meant<'a>(
    tx: &mut WorkspaceTx,
    known: &'a KnownProperties,
    (changes, said_in): (&[PageChange<'a>], SaidIn),
) -> Result<Vec<Meant<'a>>, DbError> {
    let edits = changes
        .iter()
        .flat_map(|change| change.edits.iter().map(|edit| (change.page, edit)));
    let edits: Vec<_> = edits.collect();
    let said = edits.iter();
    let said: Vec<_> = said
        .map(|(_, edit)| (&edit.property, said_in.field(edit)))
        .collect();
    let properties = known.meant_by(tx.conn(), &said).await?;
    let mut seen = BTreeSet::new();
    let mut all = Vec::with_capacity(edits.len());
    for ((page, edit), property) in edits.into_iter().zip(properties) {
        page.belongs_to(tx)?;
        let field = said_in.field(edit);
        let one = Meant {
            page,
            property,
            edit,
            field,
        };
        if !seen.insert(one.cell()) {
            return Err(one.refused(Refusal::SAID_TWICE));
        }
        all.push(one);
    }
    Ok(all)
}

/// Whether one of the edits is about the tags, which a workspace has from its first one on.
fn names_tags(changes: &[PageChange<'_>]) -> bool {
    let mut edits = changes.iter().flat_map(|change| change.edits);
    edits.any(|edit| edit.property.as_str().eq_ignore_ascii_case("tags"))
}

/// Changes the values of some pages, in the transaction of the caller: all of them, or none. `database` is the one whose
/// columns can be named, if the pages are rows of one. Says for each page, in their order, what it has then of the properties
/// that the change was about, and what it had before.
///
/// # Errors
///
/// `bad_request` about a property, an option, a person or a page that the caller does not know, and about a value that does not
/// fit its property. `value_changed` if something else was expected. `conflict` for a cell of more than 100 things. As for tags
/// if one is new. Otherwise fails if a query fails.
pub(crate) async fn change_values(
    tx: &mut WorkspaceTx,
    database: Option<PageId>,
    changes: &[PageChange<'_>],
    said_in: SaidIn,
) -> Result<Vec<ChangedValues>, DbError> {
    let scope = tx.scope().clone();
    if names_tags(changes) && knows_all(&scope) {
        make_property(tx).await?;
    }
    let pages: Vec<PageId> = changes.iter().map(|change| change.page.page_id()).collect();
    let here = Here {
        database,
        pages: &pages,
        and_others: true,
    };
    let known = KnownProperties::here(tx.conn(), &scope, here).await?;
    let edits = meant(tx, &known, (changes, said_in)).await?;
    let used: Vec<&Property> = edits.iter().map(|edit| edit.property).collect();
    let before = Values::read(tx.conn(), &scope, &pages, used.iter().copied()).await?;
    let mut finder = Finder::default();
    let mut swaps = Vec::new();
    for edit in &edits {
        let (page, property) = edit.cell();
        let was = before.get(page, property).map_or(Cell::Empty, Cell::of);
        let after = edit.after(tx, &mut finder, &was).await?;
        if after != was {
            swaps.push(Swap {
                page,
                property,
                kind: edit.property.kind,
                before: was,
                after,
            });
        }
    }
    let mut new = NewValues::default();
    swaps.iter().for_each(|swap| new.add(swap));
    take_away(tx, &swaps).await?;
    new.insert(tx).await?;
    tell(tx, changes, &swaps).await?;
    let now = if swaps.is_empty() {
        before
    } else {
        Values::read(tx.conn(), &scope, &pages, used).await?
    };
    Ok(answers(&pages, &edits, &swaps, &now))
}

fn answers(
    pages: &[PageId],
    edits: &[Meant<'_>],
    swaps: &[Swap],
    now: &Values,
) -> Vec<ChangedValues> {
    let of_page = |page: &PageId| {
        let mut was = ValuesWere::default();
        for swap in swaps.iter().filter(|swap| swap.page == *page) {
            was.note(swap.property, swap.before.said(), swap.after.said());
        }
        let edits = edits.iter().filter(|edit| edit.page.page_id() == *page);
        let values = edits.map(|edit| zettel_api::NamedValue {
            property_id: edit.property.id,
            name: edit.property.name.clone(),
            value: now.get(*page, edit.property.id).cloned(),
        });
        ChangedValues {
            id: *page,
            values: values.collect(),
            was: was.if_any(),
        }
    };
    pages.iter().map(of_page).collect()
}

impl Db {
    /// Changes what a page has of some properties: all that is said, or nothing.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit`, and for [`change_values`].
    pub async fn change_page_values(
        &self,
        scope: &Scope,
        page: PageId,
        edits: &[ValueEdit],
    ) -> Result<ChangedValues, DbError> {
        retry(|| self.change_page_values_once(scope, page, edits)).await
    }

    async fn change_page_values_once(
        &self,
        scope: &Scope,
        page: PageId,
        edits: &[ValueEdit],
    ) -> Result<ChangedValues, DbError> {
        let mut tx = self.write_in(scope).await?;
        let live = tx.live_page(page, AccessLevel::Edit).await?;
        let change = [PageChange { page: &live, edits }];
        let changed = change_values(&mut tx, live.parent_id(), &change, SaidIn::Fields);
        let changed = changed.await?.pop();
        tx.commit().await?;
        changed.ok_or_else(|| DbError::Internal(anyhow::anyhow!("one page and no answer")))
    }
}
