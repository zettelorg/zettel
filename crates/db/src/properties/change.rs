//! Changing what pages have of their properties. [`change_values`] is the only function that writes a value but for tags: a
//! change on one page, a new row with values, a row that is dragged into a group and many rows at once all come here. It says what
//! becomes of each cell, and `store.rs` stores that.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::types::Uuid;
use zettel_api::{
    AccessLevel, AccessListId, ApiErrorCode, ChangedValues, PageId, Property, PropertyId,
    PropertyKind, SaidValue, ValueChange, ValueEdit, ValuesWere,
};

use super::cell::{Cell, names_things};
use super::known::{Here, KnownProperties, fold_names, knows_all};
use super::named::{Finder, For, SaidOf, Words, the_only};
use super::read::Values;
use super::store::{Swap, store};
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

    /// Some words for this cell.
    fn words<'w>(
        &'w self,
        (words, why, field): (&'w [String], For, &'static str),
        there: &'w BTreeSet<Uuid>,
    ) -> SaidOf<'w> {
        SaidOf {
            words: Words {
                property: self.property,
                words,
                why,
                field,
            },
            cell: self.cell(),
            there,
        }
    }

    /// Where the request says what it expects.
    fn expected_field(&self) -> &'static str {
        if self.field == "rows" {
            self.field
        } else {
            "expected"
        }
    }

    /// Everything that the request names about this cell, for [`Finder::of`].
    fn names<'w>(&'w self, there: &'w BTreeSet<Uuid>) -> Vec<SaidOf<'w>> {
        let kind = self.property.kind;
        if !names_things(kind) {
            return Vec::new();
        }
        let mut all = Vec::new();
        match &self.edit.change {
            ValueChange::Set(said) => {
                let words = said.listed().unwrap_or_default();
                all.push(self.words((words, For::Having, self.field), there));
            }
            ValueChange::Adjust { add, remove } => {
                all.push(self.words((add, For::Having, self.field), there));
                all.push(self.words((remove, For::Losing, self.field), there));
            }
        }
        let expected = self.edit.expected.as_ref().and_then(SaidValue::listed);
        let expected = expected.map(|words| (words, For::Losing, self.expected_field()));
        all.extend(expected.map(|said| self.words(said, there)));
        all
    }

    /// The cell that somebody says.
    fn read(
        &self,
        finder: &Finder,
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
        let words = said.listed().ok_or_else(|| self.refused(wrong))?;
        let things = finder.things(&self.words((words, why, field), there))?;
        if is_one {
            return the_only(&things).map_err(|refusal| self.refused(refusal));
        }
        Ok(Cell::of_things(things))
    }

    /// What the cell holds after the change.
    fn after(&self, finder: &Finder, before: &Cell) -> Result<Cell, DbError> {
        let there = before.things();
        let after = match &self.edit.change {
            ValueChange::Set(said) => self.read(finder, (said, For::Having, self.field), &there)?,
            ValueChange::Adjust { add, remove } => {
                if !names_things(self.property.kind) || self.property.kind == PropertyKind::Select {
                    return Err(self.refused(Refusal::HOLDS_ONE));
                }
                let add = finder.things(&self.words((add, For::Having, self.field), &there))?;
                let lost = finder.things(&self.words((remove, For::Losing, self.field), &there))?;
                let left = there.difference(&lost).copied();
                Cell::of_things(left.chain(add).collect())
            }
        };
        if after.things().len() > SaidValue::MAX_IN_A_CELL {
            return Err(self.refused(Refusal::TOO_MANY_IN_A_CELL));
        }
        if let Some(expected) = &self.edit.expected {
            let expected = (expected, For::Losing, self.expected_field());
            let expected = self.read(finder, expected, &there)?;
            if expected != *before && after != *before {
                return Err(self.refused(Refusal::VALUE_CHANGED));
            }
        }
        Ok(after)
    }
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

/// Every edit with the property that it means, in the order of the request. A name means what its own page may have, whatever
/// the other pages of the request have.
async fn meant<'a>(
    tx: &mut WorkspaceTx,
    known: &'a KnownProperties,
    (changes, said_in): (&[PageChange<'a>], SaidIn),
) -> Result<Vec<Meant<'a>>, DbError> {
    let names = changes.iter().flat_map(|change| change.edits);
    let folded = fold_names(tx.conn(), names.map(|edit| &edit.property)).await?;
    let mut seen = BTreeSet::new();
    let mut all = Vec::new();
    for change in changes {
        change.page.belongs_to(tx)?;
        for edit in change.edits {
            let field = said_in.field(edit);
            let name = edit.property.as_str();
            let folded = folded.get(name).map_or("", String::as_str);
            let property =
                known.meant_on(change.page.page_id(), (&edit.property, folded, field))?;
            let one = Meant {
                page: change.page,
                property,
                edit,
                field,
            };
            if !seen.insert(one.cell()) {
                return Err(one.refused(Refusal::SAID_TWICE));
            }
            all.push(one);
        }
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
    let cells: Vec<Cell> = edits
        .iter()
        .map(|edit| edit.cell())
        .map(|(page, property)| before.get(page, property).map_or(Cell::Empty, Cell::of))
        .collect();
    let there: Vec<BTreeSet<Uuid>> = cells.iter().map(Cell::things).collect();
    let names = edits.iter().zip(&there);
    let names: Vec<_> = names.flat_map(|(edit, there)| edit.names(there)).collect();
    let finder = Finder::of(tx, &names).await?;
    let mut swaps = Vec::new();
    for (edit, was) in edits.iter().zip(cells) {
        let (page, property) = edit.cell();
        let after = edit.after(&finder, &was)?;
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
    store(tx, &known, &swaps).await?;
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
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit`, and for `change_values`.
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
