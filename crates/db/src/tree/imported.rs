//! Pages that an import makes, many at a time and with ids that were chosen before.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

use uuid::Uuid;
use zettel_api::{
    AccessLevel, AccessListId, Icon, OtherName, PageId, PageOrder, PageTitle, ParentRef, Position,
    SpaceId,
};

use super::announce::announce_new;
use super::create::{Draft, insert};
use super::order::position_in;
use super::position::between;
use crate::access::list_in;
use crate::codec::decode;
use crate::editor::{EditedBy, edit_columns, edit_values};
use crate::imports::PageTimes;
use crate::public::Publicity;
use crate::write::WorkspaceTx;
use crate::{DbError, Refusal};

/// A page, and where it goes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ImportedPlace<'a> {
    pub(crate) id: PageId,
    pub(crate) title: &'a PageTitle,
    pub(crate) icon: Option<&'a Icon>,
    pub(crate) other_names: &'a [OtherName],
    /// `None`: now.
    pub(crate) times: Option<PageTimes>,
    /// The pages that it was below, the nearest first. It goes at the end of the first that is still there and
    /// that the importer can edit.
    pub(crate) above: &'a [PageId],
}

/// The pages among those above that an import has found and not made.
#[derive(Debug, Default)]
pub(crate) struct FoundPages {
    pub(crate) all: HashSet<PageId>,
    /// Those that a public link may show with what is put there: a person has agreed.
    pub(crate) agreed: HashSet<PageId>,
}

impl FoundPages {
    /// Whether nobody has agreed that anybody can read what is put in the first of these, which a public link shows. What the
    /// import has made itself is as public as the page that it has put it in.
    fn is_closed(&self, above: &[PageId]) -> bool {
        let found = above.iter().find(|page| self.all.contains(page));
        found.is_some_and(|page| !self.agreed.contains(page))
    }
}

/// Whether a page is where it belongs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Landed {
    InPlace,
    /// Somebody has taken the page away that it was to go in, or has made it public since.
    FurtherUp,
}

/// A page that others go in.
#[derive(Debug, Clone)]
struct Spot {
    space: SpaceId,
    list: AccessListId,
    /// The position of the last page in it.
    last: Option<Position>,
    publicity: Publicity,
}

/// Where pages can go, as far as it is known in this transaction.
#[derive(Debug, Default)]
struct Spots(HashMap<PageId, Result<Spot, Refusal>>);

impl Spots {
    /// The caller's place in `page`.
    async fn find(
        &mut self,
        tx: &mut WorkspaceTx,
        page: PageId,
    ) -> Result<Result<&mut Spot, Refusal>, DbError> {
        let found = match self.0.entry(page) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(unknown) => unknown.insert(look_up(tx, page).await?),
        };
        Ok(found.as_mut().map_err(|refusal| *refusal))
    }
}

async fn look_up(tx: &mut WorkspaceTx, page: PageId) -> Result<Result<Spot, Refusal>, DbError> {
    let parent = ParentRef::Page { page_id: page };
    let container = match tx.container(parent, AccessLevel::Edit).await {
        Ok(container) => container,
        Err(DbError::Refused(refusal)) => return Ok(Err(refusal)),
        Err(other) => return Err(other),
    };
    let last: Option<String> = sqlx::query_scalar(
        "SELECT max(position) FROM pages WHERE workspace_id = $1 AND parent_id = $2",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(page.0)
    .fetch_one(tx.conn())
    .await?;
    Ok(Ok(Spot {
        space: container.space_id(),
        list: list_in(tx, &container).await?,
        last: last.map(decode).transpose()?,
        publicity: tx.publicity(page).await?,
    }))
}

/// Makes the page that everything goes under, at the end of `parent`.
///
/// # Errors
///
/// As for `WorkspaceTx::container`, where the caller needs `edit`.
pub(crate) async fn insert_import_root(
    tx: &mut WorkspaceTx,
    parent: ParentRef,
    title: &PageTitle,
) -> Result<PageId, DbError> {
    let place = tx.container(parent, AccessLevel::Edit).await?;
    let id = PageId::generate();
    let draft = Draft {
        id,
        position: &position_in(tx, &place, PageOrder::Last).await?,
        title,
        icon: None,
    };
    let list = insert(tx, &place, draft, EditedBy::Import).await?;
    announce_new(tx, [(id, list)]);
    Ok(id)
}

/// Makes these pages, in their order, and announces them. A page may go in one that comes before it here. None goes in a page
/// that was there and that anybody can read, unless a person has agreed: where a page lands is only certain now.
///
/// # Errors
///
/// What refuses the last page of `above`, if there is no other for one of them. Nothing may be committed then.
pub(crate) async fn insert_imported(
    tx: &mut WorkspaceTx,
    pages: &[ImportedPlace<'_>],
    there: &FoundPages,
) -> Result<Vec<Landed>, DbError> {
    let mut spots = Spots::default();
    let mut landed = Vec::with_capacity(pages.len());
    let (mut spaces, mut parents, mut positions) = (Vec::new(), Vec::new(), Vec::new());
    let mut lists = Vec::with_capacity(pages.len());
    for page in pages {
        let mut found = Err(Refusal::NO_PAGE);
        for (distance, above) in page.above.iter().enumerate() {
            match spots.find(tx, *above).await? {
                Ok(spot)
                    if spot.publicity == Publicity::Public
                        && there.is_closed(page.above.get(distance..).unwrap_or_default()) =>
                {
                    found = Err(Refusal::WOULD_BE_PUBLIC);
                }
                Ok(spot) => {
                    let position = between(spot.last.as_ref(), None)?;
                    spot.last = Some(position.clone());
                    found = Ok((distance, *above, position, spot.clone()));
                    break;
                }
                Err(refusal) => found = Err(refusal),
            }
        }
        let (distance, above, position, spot) = found?;
        landed.push(match distance {
            0 => Landed::InPlace,
            _further => Landed::FurtherUp,
        });
        spaces.push(spot.space.0);
        parents.push(above.0);
        positions.push(String::from(position));
        lists.push(spot.list);
        let empty = Spot { last: None, ..spot };
        spots.0.insert(page.id, Ok(empty));
    }
    let ids: Vec<Uuid> = pages.iter().map(|page| page.id.0).collect();
    let titles: Vec<&str> = pages.iter().map(|page| page.title.as_str()).collect();
    let icons: Vec<Option<&str>> = pages
        .iter()
        .map(|page| page.icon.map(Icon::as_str))
        .collect();
    // Each page has a list of its own, which one array for all of them cannot hold.
    let names = pages
        .iter()
        .map(|page| serde_json::to_string(page.other_names));
    let names: Vec<String> = names
        .collect::<Result<_, _>>()
        .map_err(|error| DbError::Internal(error.into()))?;
    let times = pages.iter().map(|page| page.times);
    let created: Vec<_> = times.clone().map(|at| at.map(PageTimes::created)).collect();
    let updated: Vec<_> = times.map(|at| at.map(PageTimes::edited)).collect();
    let (author, via, token) = EditedBy::Import.values(tx.scope());
    sqlx::query(concat!(
        "INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id, title,
                            icon, other_names, created_at, updated_at, created_by, ",
        edit_columns!(),
        ") SELECT $1, new.id, new.space_id, new.parent_id, new.position, new.access_list_id, new.title,
                  new.icon, ARRAY(SELECT jsonb_array_elements_text(new.names::jsonb)),
                  coalesce(new.created_at, now()), coalesce(new.updated_at, now()), $2, ",
        edit_values!("$2", "$9", "$10"),
        " FROM unnest($3::uuid[], $4::uuid[], $5::uuid[], $6::text[], $7::uuid[], $8::text[], $11::text[],
                      $12::text[], $13::timestamptz[], $14::timestamptz[])
                  AS new (id, space_id, parent_id, position, access_list_id, title, icon, names,
                          created_at, updated_at)"
    ))
    .bind(tx.scope().workspace_id().0)
    .bind(author)
    .bind(&ids)
    .bind(spaces)
    .bind(parents)
    .bind(positions)
    .bind(lists.iter().map(|list| list.0).collect::<Vec<_>>())
    .bind(titles)
    .bind(via)
    .bind(token)
    .bind(icons)
    .bind(names)
    .bind(created)
    .bind(updated)
    .execute(tx.conn())
    .await?;
    let made = pages.iter().map(|page| page.id);
    announce_new(tx, made.zip(lists));
    Ok(landed)
}
