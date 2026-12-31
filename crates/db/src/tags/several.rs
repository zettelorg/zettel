//! Putting tags on several pages and taking them off, by name: on all of the pages, or on none.

use std::collections::{BTreeMap, BTreeSet};

use uuid::Uuid;
use zettel_api::{
    AccessLevel, ApiErrorCode, MOST_TAGS_ON_A_PAGE, PageId, PagesTagging, TagId, TagName,
    TaggedPages, TagsOfPage,
};

use super::by_name::{NamedTag, NamesOfTags, TagsBefore};
use super::read::with_tag;
use super::write::{TOO_MANY_ON_A_PAGE, put_tags};
use crate::codec::{decode, uuids};
use crate::one_of_several::all_or_none;
use crate::search::touch_search;
use crate::tree::announce_changed;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Named, Refusal, Scope};

impl Refusal {
    /// For a tag that two names mean, of which one is to be put on and one to be taken off.
    pub(crate) const ON_AND_OFF: Self = Self::new(
        ApiErrorCode::BadRequest,
        "it cannot be put on a page and taken off it at once: leave it out of `add` or of `remove`",
    );
}

/// The tags of some pages, each page in the order of the names. A page without tags has an empty list.
pub(super) type TagsByPage = BTreeMap<PageId, Vec<NamedTag>>;

/// What a change has made of the tags of `page`, for the answer to it.
pub(super) fn changed(page: PageId, before: &TagsByPage, now: &TagsByPage) -> TagsOfPage {
    let of = |all: &TagsByPage| all.get(&page).map_or_else(Vec::new, |tags| names(tags));
    let (tags, was) = (of(now), of(before));
    TagsOfPage {
        id: page,
        was: (was != tags).then_some(was),
        tags,
    }
}

/// The caller can read all of these pages, so they know of these tags.
pub(super) async fn tags_of(tx: &mut WorkspaceTx, pages: &[PageId]) -> Result<TagsByPage, DbError> {
    let rows: Vec<(Uuid, Uuid, String)> = sqlx::query_as(concat!(
        "SELECT v.page_id, o.id, o.name FROM property_values v",
        with_tag!(),
        "WHERE v.workspace_id = $1 AND v.page_id = ANY($2) ORDER BY lower(o.name), o.id"
    ))
    .bind(tx.scope().workspace_id().0)
    .bind(uuids(pages))
    .fetch_all(tx.conn())
    .await?;
    let mut tags: TagsByPage = pages.iter().map(|page| (*page, Vec::new())).collect();
    for (page, id, name) in rows {
        let tag = NamedTag {
            id: TagId(id),
            name: decode(name)?,
        };
        tags.entry(PageId(page)).or_default().push(tag);
    }
    Ok(tags)
}

fn names(tags: &[NamedTag]) -> Vec<TagName> {
    tags.iter().map(|tag| tag.name.clone()).collect()
}

/// Puts the tags with these names on a page that was made in this transaction and has none. Returns the names of its
/// tags, as they are written. `seen` is what [`Db::tags_to_name`] gave before the transaction.
///
/// # Errors
///
/// As for [`NamesOfTags::find_or_make`]. `names` are no more than a page may have.
pub(crate) async fn put_on_a_new_page(
    tx: &mut WorkspaceTx,
    seen: TagsBefore,
    page: PageId,
    wanted: &[TagName],
) -> Result<Vec<TagName>, DbError> {
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    let mut known = NamesOfTags::new(tx, seen).await?;
    let tags = known.find_or_make(tx, wanted, "tags").await?;
    let on: Vec<_> = tags.iter().map(|tag| (page, tag.id)).collect();
    put_tags(tx, &on).await?;
    let now = tags_of(tx, &[page]).await?;
    Ok(now.values().flat_map(|tags| names(tags)).collect())
}

/// What a change does to the tags of some pages.
#[derive(Debug, Default)]
struct Difference {
    put: Vec<(PageId, TagId)>,
    take: Vec<(PageId, TagId)>,
}

impl Difference {
    /// Refuses pages that would have too many tags.
    fn new(before: &TagsByPage, add: &[NamedTag], remove: &[NamedTag]) -> Result<Self, DbError> {
        let mut all = Self::default();
        let each = before.iter().map(|(page, has)| (*page, (*page, has)));
        all_or_none(each, Named::Unfit, |(page, has)| {
            let ids: BTreeSet<Uuid> = has.iter().map(|tag| tag.id.0).collect();
            let is_on = |tag: &&NamedTag| ids.contains(&tag.id.0);
            let taken = remove.iter().filter(is_on).map(|tag| (page, tag.id));
            let put = add.iter().filter(|tag| !is_on(tag));
            let put = put.map(|tag| (page, tag.id));
            let (taken, put): (Vec<_>, Vec<_>) = (taken.collect(), put.collect());
            let count = has.len() - taken.len() + put.len();
            // Whoever only takes some off may always do that.
            if count > MOST_TAGS_ON_A_PAGE && !put.is_empty() {
                return Err(TOO_MANY_ON_A_PAGE.into());
            }
            all.take.extend(taken);
            all.put.extend(put);
            Ok(())
        })?;
        Ok(all)
    }

    fn pages(&self) -> BTreeSet<PageId> {
        let all = self.put.iter().chain(&self.take);
        all.map(|(page, _)| *page).collect()
    }
}

async fn take_tags(tx: &mut WorkspaceTx, tags: &[(PageId, TagId)]) -> Result<(), DbError> {
    if tags.is_empty() {
        return Ok(());
    }
    let (pages, tags): (Vec<Uuid>, Vec<Uuid>) =
        tags.iter().map(|(page, tag)| (page.0, tag.0)).unzip();
    sqlx::query(
        "DELETE FROM property_values v USING unnest($2::uuid[], $3::uuid[]) AS gone (page_id, tag_id)
          WHERE v.workspace_id = $1 AND v.page_id = gone.page_id AND v.option_id = gone.tag_id",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(pages)
    .bind(tags)
    .execute(tx.conn())
    .await?;
    Ok(())
}

impl Db {
    /// Puts tags on several pages and takes others off them, by name: on all of the pages, or on none.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit`, about all of the pages for which it is so.
    /// `Refusal::NO_TAG_TO_USE` about a name in `add`, `Refusal::ON_AND_OFF`, and `conflict` if a page would have more
    /// than 100 tags or the workspace more than 5,000. Otherwise fails if a query fails.
    pub async fn tag_pages(
        &self,
        scope: &Scope,
        change: &PagesTagging,
    ) -> Result<TaggedPages, DbError> {
        retry(|| self.tag_pages_once(scope, change)).await
    }

    async fn tag_pages_once(
        &self,
        scope: &Scope,
        change: &PagesTagging,
    ) -> Result<TaggedPages, DbError> {
        // Like the tag of `tag_page`: what is wrong with the pages is said first.
        let seen = self.tags_to_name(scope).await;
        let mut tx = self.write_in(scope).await?;
        let pages = change.pages().as_slice();
        let live = tx.live_pages(pages, AccessLevel::Edit).await?;
        let mut known = NamesOfTags::new(&mut tx, seen?).await?;
        let add = known.find_or_make(&mut tx, change.add(), "add").await?;
        // After that, so that a name in both is noticed also if there was no such tag.
        let remove = known.to_take(change.remove());
        let is_added = |tag: &&NamedTag| add.iter().any(|other| other.id == tag.id);
        if let Some(tag) = remove.iter().find(is_added) {
            let (name, field) = (tag.name.clone(), "remove");
            return Err(Refusal::ON_AND_OFF.about(Named::Tag { name, field }));
        }
        let before = tags_of(&mut tx, pages).await?;
        let difference = Difference::new(&before, &add, &remove)?;
        take_tags(&mut tx, &difference.take).await?;
        put_tags(&mut tx, &difference.put).await?;
        let others = difference.pages();
        if !others.is_empty() {
            let ids: Vec<PageId> = others.iter().copied().collect();
            touch_search(&mut tx, &ids).await?;
            let others = live.iter().filter(|page| others.contains(&page.page_id()));
            let lists = others.map(|page| (page.page_id(), page.list().effective()));
            announce_changed(&mut tx, lists);
        }
        let now = tags_of(&mut tx, pages).await?;
        tx.tell_pages(change.pages());
        tx.commit().await?;
        let pages = pages.iter().map(|page| changed(*page, &before, &now));
        Ok(TaggedPages {
            pages: pages.collect(),
        })
    }
}
