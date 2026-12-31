//! Making and changing tags, and putting them on pages.
//!
//! Search has the ids of the tags of each page, so whoever puts a tag on a page or takes it off calls
//! [`touch_search`] for the page in the same transaction. The pages are found by what their tags are called as well: so
//! another name of a tag, and its end, has all of them read again (`search_anew`). Until that is done Postgres has the
//! last word on which pages have a tag, and no other one ever gets its id. A new colour changes nothing there.

use sha2::{Digest as _, Sha256};
use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, AccessListId, ApiErrorCode, BlockColor, MOST_TAGS_ON_A_PAGE, Made, NewTag, PageId,
    Position, Tag, TagEdit, TagId, TagName, TagsOfPage, WorkspaceRole,
};

use super::by_name::NamedTag;
use super::read::{TagRow, knows, lists_with_tag};
use super::several::{TagsByPage, changed, tags_of};
use crate::codec::decode;
use crate::search::touch_search;
use crate::tree::{LivePage, announce_changed, position};
use crate::write::{WorkspaceTx, retry};
use crate::{Constraint, Db, DbError, Refusal, Scope, WorkspaceAudit, WorkspaceSignal};

/// How many tags a workspace may have, because they are all sent in one answer.
const MOST_TAGS: i64 = 5_000;

const TOO_MANY: Refusal = Refusal::new(ApiErrorCode::Conflict, "a workspace has at most 5000 tags");

/// For a page that would have more than [`MOST_TAGS_ON_A_PAGE`].
pub(super) const TOO_MANY_ON_A_PAGE: Refusal =
    Refusal::new(ApiErrorCode::Conflict, "a page has at most 100 tags");

/// The property that holds the tags. A workspace gets it with its first tag. Nobody else makes it meanwhile,
/// because the transaction has the lock of the workspace.
pub(crate) async fn make_property(tx: &mut WorkspaceTx) -> Result<Uuid, DbError> {
    let workspace = tx.scope().workspace_id().0;
    let found =
        sqlx::query_scalar("SELECT id FROM properties WHERE workspace_id = $1 AND role = 'tags'");
    let found = found.bind(workspace).fetch_optional(tx.conn()).await?;
    if let Some(property) = found {
        return Ok(property);
    }
    let property = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO properties (workspace_id, id, name, type, role)
         VALUES ($1, $2, 'Tags', 'multi_select', 'tags')",
    )
    .bind(workspace)
    .bind(property)
    .execute(tx.conn())
    .await?;
    Ok(property)
}

/// As many positions after all the options that a property has.
async fn at_the_end(
    tx: &mut WorkspaceTx,
    property: Uuid,
    count: usize,
) -> Result<Vec<Position>, DbError> {
    let last: Option<String> = sqlx::query_scalar(
        "SELECT max(position) FROM property_options WHERE workspace_id = $1 AND property_id = $2",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(property)
    .fetch_one(tx.conn())
    .await?;
    let mut last: Option<Position> = last.map(decode).transpose()?;
    let mut positions = Vec::with_capacity(count);
    for _ in 0..count {
        let next = position::between(last.as_ref(), None)?;
        positions.push(next.clone());
        last = Some(next);
    }
    Ok(positions)
}

/// Refuses what was just written if the workspace has too many tags with it. Nobody makes one meanwhile, because
/// the transaction has the lock of the workspace.
async fn has_room(tx: &mut WorkspaceTx, property: Uuid) -> Result<(), DbError> {
    let tags: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM property_options WHERE workspace_id = $1 AND property_id = $2",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(property)
    .fetch_one(tx.conn())
    .await?;
    if tags > MOST_TAGS {
        return Err(TOO_MANY.into());
    }
    Ok(())
}

/// The colour of a tag or another option that nobody has chosen one for. The same name always gets the same.
pub(crate) fn color_of(name: &str) -> BlockColor {
    let digest = Sha256::digest(name.to_lowercase());
    let (first, all) = (usize::from(digest[0]), BlockColor::ALL);
    all[first % all.len()]
}

/// The tags with these names, whatever their case, in the order of the names. Makes those that are not there
/// yet, and announces that.
///
/// # Errors
///
/// `forbidden` for a guest, and `conflict` if the workspace would have more than 5,000 tags. Nothing may be
/// committed then. Otherwise fails if a query fails.
pub async fn ensure_tags(tx: &mut WorkspaceTx, names: &[TagName]) -> Result<Vec<TagId>, DbError> {
    let names: Vec<_> = names.iter().map(|name| (name, None)).collect();
    ensure_colored_tags(tx, &names).await
}

/// The same for tags that had a colour where they come from. One that is there keeps its own.
///
/// # Errors
///
/// As for [`ensure_tags`].
pub(crate) async fn ensure_colored_tags(
    tx: &mut WorkspaceTx,
    names: &[(&TagName, Option<BlockColor>)],
) -> Result<Vec<TagId>, DbError> {
    tx.require(WorkspaceRole::Member)?;
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let property = make_property(tx).await?;
    let positions = at_the_end(tx, property, names.len()).await?;
    let workspace = tx.scope().workspace_id().0;
    let texts: Vec<&str> = names.iter().map(|(name, _)| name.as_str()).collect();
    // Two of the names may be the same tag. The first one makes it.
    let made = sqlx::query(
        "INSERT INTO property_options (workspace_id, property_id, id, name, color, position)
         SELECT $1, $2, new.id, new.name, new.color, new.position
           FROM unnest($3::uuid[], $4::text[], $5::text[], $6::text[])
                  WITH ORDINALITY AS new (id, name, color, position, nth)
          ORDER BY new.nth
         ON CONFLICT (property_id, lower(name), workspace_id) DO NOTHING",
    )
    .bind(workspace)
    .bind(property)
    .bind(
        names
            .iter()
            .map(|_| TagId::generate().0)
            .collect::<Vec<_>>(),
    )
    .bind(&texts)
    .bind(
        names
            .iter()
            .map(|(name, color)| color.unwrap_or_else(|| color_of(name.as_str())).as_str())
            .collect::<Vec<_>>(),
    )
    .bind(positions.into_iter().map(String::from).collect::<Vec<_>>())
    .execute(tx.conn())
    .await?;
    if made.rows_affected() > 0 {
        has_room(tx, property).await?;
        tx.signal(WorkspaceSignal::TagsChanged(Vec::new()));
    }
    let tags: Vec<Uuid> = sqlx::query_scalar(
        "SELECT o.id FROM unnest($3::text[]) WITH ORDINALITY AS wanted (name, nth)
           JOIN property_options o
             ON o.workspace_id = $1 AND o.property_id = $2 AND lower(o.name) = lower(wanted.name)
          ORDER BY wanted.nth",
    )
    .bind(workspace)
    .bind(property)
    .bind(&texts)
    .fetch_all(tx.conn())
    .await?;
    Ok(tags.into_iter().map(TagId).collect())
}

/// Puts tags on pages that do not have them. A tag that somebody has deleted meanwhile is left out. How many a page may
/// have is for the caller to see to, and to tell search of a page that was there before: it reads a new one in any case.
pub(crate) async fn put_tags(
    tx: &mut WorkspaceTx,
    tags: &[(PageId, TagId)],
) -> Result<(), DbError> {
    if tags.is_empty() {
        return Ok(());
    }
    let (pages, tags): (Vec<Uuid>, Vec<Uuid>) =
        tags.iter().map(|(page, tag)| (page.0, tag.0)).unzip();
    sqlx::query(
        "INSERT INTO property_values (workspace_id, page_id, property_id, slot, option_id)
         SELECT $1, new.page_id, o.property_id, o.id, o.id
           FROM unnest($2::uuid[], $3::uuid[]) AS new (page_id, tag_id)
           JOIN property_options o ON o.workspace_id = $1 AND o.id = new.tag_id",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(pages)
    .bind(tags)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// A tag as it is now, or `None` if it is not there.
async fn stored(tx: &mut WorkspaceTx, tag: TagId) -> Result<Option<Tag>, DbError> {
    let row: Option<TagRow> = sqlx::query_as(
        "SELECT o.id, o.name, o.color FROM property_options o
           JOIN properties t ON t.workspace_id = $1 AND t.id = o.property_id AND t.role = 'tags'
          WHERE o.workspace_id = $1 AND o.id = $2",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(tag.0)
    .fetch_optional(tx.conn())
    .await?;
    row.map(Tag::try_from).transpose()
}

impl Db {
    /// Makes a tag, for members who are no guests.
    ///
    /// # Errors
    ///
    /// [`Constraint::TagNameTaken`], `conflict` if the workspace has 5,000 tags, and as for `Db::write_in`.
    /// Otherwise fails if a query fails.
    pub async fn create_tag(&self, scope: &Scope, new: &NewTag) -> Result<Tag, DbError> {
        retry(|| self.create_tag_once(scope, new)).await
    }

    async fn create_tag_once(&self, scope: &Scope, new: &NewTag) -> Result<Tag, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Member)?;
        let property = make_property(&mut tx).await?;
        let position = at_the_end(&mut tx, property, 1).await?.pop();
        let tag = Tag {
            id: TagId::generate(),
            name: new.name.clone(),
            color: new.color.unwrap_or_else(|| color_of(new.name.as_str())),
        };
        sqlx::query(
            "INSERT INTO property_options (workspace_id, property_id, id, name, color, position)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(scope.workspace_id().0)
        .bind(property)
        .bind(tag.id.0)
        .bind(tag.name.as_str())
        .bind(tag.color.as_str())
        .bind(position.map(String::from))
        .execute(tx.conn())
        .await?;
        has_room(&mut tx, property).await?;
        tx.tell_made(Made::Tag { tag_id: tag.id });
        tx.signal(WorkspaceSignal::TagsChanged(Vec::new()));
        tx.commit().await?;
        Ok(tag)
    }

    /// Gives a tag another name, another colour, or both, for members who are no guests.
    ///
    /// # Errors
    ///
    /// [`Constraint::TagUnknown`], and as for [`Db::create_tag`].
    pub async fn edit_tag(
        &self,
        scope: &Scope,
        tag: TagId,
        edit: &TagEdit,
    ) -> Result<Tag, DbError> {
        retry(|| self.edit_tag_once(scope, tag, edit)).await
    }

    async fn edit_tag_once(
        &self,
        scope: &Scope,
        tag: TagId,
        edit: &TagEdit,
    ) -> Result<Tag, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Member)?;
        let before = stored(&mut tx, tag).await?;
        let before = before.ok_or(Constraint::TagUnknown.refusal())?;
        let after = Tag {
            id: before.id,
            name: edit.name().unwrap_or(&before.name).clone(),
            color: edit.color().unwrap_or(before.color),
        };
        if after == before {
            return Ok(before);
        }
        sqlx::query(
            "UPDATE property_options SET name = $3, color = $4 WHERE workspace_id = $1 AND id = $2",
        )
        .bind(scope.workspace_id().0)
        .bind(tag.0)
        .bind(after.name.as_str())
        .bind(after.color.as_str())
        .execute(tx.conn())
        .await?;
        announce(&mut tx, tag).await?;
        if after.name != before.name {
            search_anew(&mut tx, tag).await?;
        }
        tx.commit().await?;
        Ok(after)
    }

    /// Deletes a tag and takes it off every page, for admins. Whoever deletes one twice is not told.
    ///
    /// # Errors
    ///
    /// As for `Db::write_in`. Otherwise fails if a query fails.
    pub async fn delete_tag(&self, scope: &Scope, tag: TagId) -> Result<(), DbError> {
        retry(|| self.delete_tag_once(scope, tag)).await
    }

    async fn delete_tag_once(&self, scope: &Scope, tag: TagId) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Admin)?;
        let Some(gone) = stored(&mut tx, tag).await? else {
            return Ok(());
        };
        announce(&mut tx, tag).await?;
        search_anew(&mut tx, tag).await?;
        // The tag goes off the pages with it.
        sqlx::query("DELETE FROM property_options WHERE workspace_id = $1 AND id = $2")
            .bind(scope.workspace_id().0)
            .bind(tag.0)
            .execute(tx.conn())
            .await?;
        let name = &gone.name;
        tx.audit(&WorkspaceAudit::TagDeleted { tag, name }).await?;
        tx.commit().await
    }

    /// Puts a tag on a page, unless it is there. The answer has the tags of the page after that.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit`, and [`Constraint::TagUnknown`], also
    /// for one that [`Db::tags`] does not give the caller, and `conflict` if the page has 100 tags. Otherwise
    /// fails if a query fails.
    pub async fn tag_page(
        &self,
        scope: &Scope,
        page: PageId,
        tag: TagId,
    ) -> Result<TagsOfPage, DbError> {
        retry(|| self.tag_page_once(scope, page, tag)).await
    }

    async fn tag_page_once(
        &self,
        scope: &Scope,
        page: PageId,
        tag: TagId,
    ) -> Result<TagsOfPage, DbError> {
        // Before the lock, because it takes a while for a guest and a tag on a hundred thousand pages.
        let known = knows(&self.pool, scope, tag).await;
        let (mut tx, live) = self.write_on_page(scope, page).await?;
        known?;
        let Tagging {
            property,
            before,
            now,
        } = Tagging::new(&mut tx, page, tag).await?;
        if now == before {
            return Ok(changed(page, &before, &before));
        }
        if now.values().any(|tags| tags.len() > MOST_TAGS_ON_A_PAGE) {
            return Err(TOO_MANY_ON_A_PAGE.into());
        }
        sqlx::query(
            "INSERT INTO property_values (workspace_id, page_id, property_id, slot, option_id)
             VALUES ($1, $2, $3, $4, $4)",
        )
        .bind(scope.workspace_id().0)
        .bind(page.0)
        .bind(property)
        .bind(tag.0)
        .execute(tx.conn())
        .await?;
        commit_tags_of(tx, &live, (&before, &now)).await
    }

    /// Takes a tag off a page, if it is there. It is not said whether there is such a tag at all. The answer has the tags of
    /// the page after that.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit`. Otherwise fails if a query fails.
    pub async fn untag_page(
        &self,
        scope: &Scope,
        page: PageId,
        tag: TagId,
    ) -> Result<TagsOfPage, DbError> {
        retry(|| self.untag_page_once(scope, page, tag)).await
    }

    async fn untag_page_once(
        &self,
        scope: &Scope,
        page: PageId,
        tag: TagId,
    ) -> Result<TagsOfPage, DbError> {
        let (mut tx, live) = self.write_on_page(scope, page).await?;
        let before = tags_of(&mut tx, &[page]).await?;
        let now = without(&before, tag);
        if now == before {
            return Ok(changed(page, &before, &before));
        }
        sqlx::query(
            "DELETE FROM property_values WHERE workspace_id = $1 AND page_id = $2 AND option_id = $3",
        )
        .bind(scope.workspace_id().0)
        .bind(page.0)
        .bind(tag.0)
        .execute(tx.conn())
        .await?;
        commit_tags_of(tx, &live, (&before, &now)).await
    }

    async fn write_on_page(
        &self,
        scope: &Scope,
        page: PageId,
    ) -> Result<(WorkspaceTx, LivePage), DbError> {
        let mut tx = self.write_in(scope).await?;
        let live = tx.live_page(page, AccessLevel::Edit).await?;
        Ok((tx, live))
    }
}

/// Tells everybody who knows of a tag that something is new about it, while it is still on its pages.
async fn announce(tx: &mut WorkspaceTx, tag: TagId) -> Result<(), DbError> {
    let workspace = tx.scope().workspace_id();
    let lists = lists_with_tag(tx.conn(), workspace, tag).await?;
    let lists = lists.into_iter().map(AccessListId).collect();
    tx.signal(WorkspaceSignal::TagsChanged(lists));
    Ok(())
}

/// Has search read the pages again that a tag is on: they are found by what it is called.
async fn search_anew(tx: &mut WorkspaceTx, tag: TagId) -> Result<(), DbError> {
    let workspace = tx.scope().workspace_id();
    let pages: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE pages SET search_version = gen_random_uuid()
          WHERE workspace_id = $1 AND id IN (SELECT page_id FROM property_values
                                              WHERE workspace_id = $1 AND option_id = $2)
         RETURNING id",
    )
    .bind(workspace.0)
    .bind(tag.0)
    .fetch_all(tx.conn())
    .await?;
    if !pages.is_empty() {
        let pages = pages.into_iter().map(PageId).collect();
        tx.signal(WorkspaceSignal::SearchedAnew(pages));
    }
    Ok(())
}

#[derive(FromRow)]
struct TaggingRow {
    property_id: Uuid,
    id: Uuid,
    name: String,
    is_on: bool,
}

/// What putting a tag on a page makes of the tags of the page. All of it is one question, which reads the tags of the page
/// once: everybody else who writes in the workspace waits meanwhile.
struct Tagging {
    /// The property that holds the tags.
    property: Uuid,
    before: TagsByPage,
    /// The same as `before` if the tag is on the page.
    now: TagsByPage,
}

impl Tagging {
    /// [`Constraint::TagUnknown`] if there is no such tag.
    async fn new(tx: &mut WorkspaceTx, page: PageId, tag: TagId) -> Result<Self, DbError> {
        let rows: Vec<TaggingRow> = sqlx::query_as(
            "SELECT o.property_id, o.id, o.name, bool_or(has.is_on) AS is_on
               FROM (SELECT v.property_id, v.option_id, TRUE FROM property_values v
                      WHERE v.workspace_id = $1 AND v.page_id = $2
                     UNION ALL
                     SELECT property_id, id, FALSE FROM property_options WHERE workspace_id = $1 AND id = $3
                    ) has (property_id, option_id, is_on)
               JOIN property_options o
                 ON o.workspace_id = $1 AND o.property_id = has.property_id AND o.id = has.option_id
               JOIN properties t ON t.workspace_id = $1 AND t.id = o.property_id AND t.role = 'tags'
              GROUP BY o.property_id, o.id, o.name ORDER BY lower(o.name), o.id",
        )
        .bind(tx.scope().workspace_id().0)
        .bind(page.0)
        .bind(tag.0)
        .fetch_all(tx.conn())
        .await?;
        let wanted = rows.iter().find(|row| row.id == tag.0);
        let property = wanted.ok_or(Constraint::TagUnknown.refusal())?.property_id;
        let (mut before, mut now) = (Vec::new(), Vec::new());
        for row in rows {
            let tag = NamedTag {
                id: TagId(row.id),
                name: decode(row.name)?,
            };
            if row.is_on {
                before.push(tag.clone());
            }
            now.push(tag);
        }
        Ok(Self {
            property,
            before: TagsByPage::from([(page, before)]),
            now: TagsByPage::from([(page, now)]),
        })
    }
}

/// The same without this tag.
fn without(tags: &TagsByPage, tag: TagId) -> TagsByPage {
    let mut left = tags.clone();
    left.values_mut()
        .for_each(|tags| tags.retain(|on| on.id != tag));
    left
}

/// The last step after the tags of a page have changed: what they were, and what they are.
async fn commit_tags_of(
    mut tx: WorkspaceTx,
    page: &LivePage,
    (before, now): (&TagsByPage, &TagsByPage),
) -> Result<TagsOfPage, DbError> {
    let id = page.page_id();
    touch_search(&mut tx, &[id]).await?;
    announce_changed(&mut tx, [(id, page.list().effective())]);
    tx.commit().await?;
    Ok(changed(id, before, now))
}

#[cfg(test)]
#[path = "write_tests.rs"]
mod tests;
