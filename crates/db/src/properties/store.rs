//! Storing what becomes of cells, with everything that goes with it: what somebody took away is theirs to put back, their
//! pages were edited, and the line about a program says what there was.

use std::collections::BTreeSet;

use sqlx::PgConnection;
use sqlx::types::Uuid;
use sqlx::types::time::Date;
use zettel_api::{PageId, PropertyId, PropertyKind, WorkspaceId};

use super::cell::Cell;
use super::known::{KnownProperties, stored_kind};
use crate::editor::{EditedBy, token_name};
use crate::tenancy::{NotedValue, note_values};
use crate::write::WorkspaceTx;
use crate::{DbError, Scope};

/// What one property of one page was, and what it becomes.
pub(super) struct Swap {
    pub(super) page: PageId,
    pub(super) property: PropertyId,
    pub(super) kind: PropertyKind,
    pub(super) before: Cell,
    pub(super) after: Cell,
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

    async fn insert(self, conn: &mut PgConnection, workspace: WorkspaceId) -> Result<(), DbError> {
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
                      AS new (page_id, property_id, type, option_id, words, number, first_day, last_day, person_id, target_id)
             -- A page that is put back can be there already, by somebody else, and closed to whoever puts it back.
             ON CONFLICT (workspace_id, page_id, property_id, slot) DO NOTHING",
        )
        .bind(workspace.0)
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
        .execute(conn)
        .await?;
        Ok(())
    }
}

/// What a page has of a property that it had nothing of.
#[derive(Debug)]
pub(crate) struct FirstValue {
    pub(crate) page: PageId,
    pub(crate) property: PropertyId,
    pub(crate) kind: PropertyKind,
    pub(crate) cell: Cell,
}

/// Stores what pages have that are new, or as good as new. It is no edit of theirs, and nobody has taken anything away. Where
/// somebody was faster, theirs stays.
pub(crate) async fn insert_first(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    values: Vec<FirstValue>,
) -> Result<(), DbError> {
    let mut new = NewValues::default();
    for value in values {
        let FirstValue {
            page,
            property,
            kind,
            cell,
        } = value;
        new.add(&Swap {
            page,
            property,
            kind,
            before: Cell::Empty,
            after: cell,
        });
    }
    new.insert(conn, workspace).await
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

/// `taken_values.token_id` for this caller: their program, or the nil UUID at a browser, from where they may put back what any of
/// their programs took away.
pub(super) fn taker(scope: &Scope) -> Uuid {
    scope.via().1.map_or(Uuid::nil(), |token| token.0)
}

/// Writes down what whoever changes these values takes out that they might not be able to name again, so that they can put it
/// back: people, pages and tags, and that a page had a property which it is known to have by its value alone.
async fn note_taken(
    tx: &mut WorkspaceTx,
    known: &KnownProperties,
    swaps: &[Swap],
) -> Result<(), DbError> {
    let (mut pages, mut properties, mut slots) = (Vec::new(), Vec::new(), Vec::new());
    for swap in swaps {
        let gone = match swap.kind {
            PropertyKind::Person | PropertyKind::Relation | PropertyKind::Tags => {
                &swap.before.things() - &swap.after.things()
            }
            PropertyKind::Select
            | PropertyKind::MultiSelect
            | PropertyKind::Text
            | PropertyKind::Number
            | PropertyKind::Checkbox
            | PropertyKind::Date
            | PropertyKind::Url => BTreeSet::new(),
        };
        let is_its_last =
            swap.after == Cell::Empty && known.is_only_by_value(swap.page, swap.property);
        let gone = gone.into_iter().chain(is_its_last.then_some(Uuid::nil()));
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
        "INSERT INTO taken_values (workspace_id, page_id, property_id, user_id, token_id, slot)
         SELECT $1, page_id, property_id, $2, $6, slot FROM unnest($3::uuid[], $4::uuid[], $5::uuid[]) AS gone (page_id, property_id, slot)
         ON CONFLICT (workspace_id, page_id, property_id, user_id, token_id, slot) DO UPDATE SET taken_at = now()",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(tx.scope().user_id().0)
    .bind(pages)
    .bind(properties)
    .bind(slots)
    .bind(taker(tx.scope()))
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// A changed value is an edit of its page, by whoever has changed it. A tag is none, by whichever way it is put there.
async fn date_pages(tx: &mut WorkspaceTx, swaps: &[Swap]) -> Result<(), DbError> {
    let edited = swaps.iter().filter(|swap| swap.kind != PropertyKind::Tags);
    let edited: BTreeSet<Uuid> = edited.map(|swap| swap.page.0).collect();
    if edited.is_empty() {
        return Ok(());
    }
    let (author, via, token) = EditedBy::Caller.values(tx.scope());
    sqlx::query(concat!(
        "UPDATE pages SET updated_at = now(), edited_by = $3, edited_via = $4, edited_token = ",
        token_name!("$5"),
        " WHERE workspace_id = $1 AND id = ANY($2)"
    ))
    .bind(tx.scope().workspace_id().0)
    .bind(edited.into_iter().collect::<Vec<_>>())
    .bind(author)
    .bind(via)
    .bind(token)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Stores what these cells hold from now on.
///
/// # Errors
///
/// Fails if a query fails.
pub(super) async fn store(
    tx: &mut WorkspaceTx,
    known: &KnownProperties,
    swaps: &[Swap],
) -> Result<(), DbError> {
    let mut new = NewValues::default();
    swaps.iter().for_each(|swap| new.add(swap));
    take_away(tx, swaps).await?;
    let workspace = tx.scope().workspace_id();
    new.insert(tx.conn(), workspace).await?;
    note_taken(tx, known, swaps).await?;
    date_pages(tx, swaps).await?;
    let line = swaps.iter().map(|swap| NotedValue {
        page: swap.page,
        property: swap.property,
        was: swap.before.said(),
        became: swap.after.said(),
    });
    note_values(tx, &line.collect::<Vec<_>>()).await
}
