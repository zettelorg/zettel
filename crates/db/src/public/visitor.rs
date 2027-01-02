//! What somebody reads who has a public link and no account.

use std::collections::BTreeSet;

use sha2::{Digest as _, Sha256};
use sqlx::postgres::{PgArguments, PgRow};
use sqlx::query::QueryAs;
use sqlx::{FromRow, PgExecutor, Postgres};
use uuid::Uuid;
use zettel_api::{
    AccessLevel, Block, DisplayName, FileId, PageId, PageKind, PartOf, PublicLinkId,
    PublicLinkSecret, PublicLinksSwitch, PublicPageList, PublicPageRef, PublicReach, StoredFile,
    UserId, WorkspaceId,
};

use super::previews::shows_preview;
use super::shown::{shown_cte, visited_cte};
use crate::access::as_person;
use crate::body::{Within, read_blocks};
use crate::codec::decode;
use crate::files::{FileOnPage, FileRow, ServedRow};
use crate::tree::part;
use crate::{Db, DbError, Refusal, SecretHash};

/// Whether the page `$page` of a statement for a visitor is a database, as [`RefRow`] has it.
macro_rules! is_database {
    ($page:literal) => {
        concat!(
            "EXISTS (SELECT 1 FROM databases d WHERE d.workspace_id = $1 AND d.page_id = ",
            $page,
            ".id) AS is_database"
        )
    };
}

/// The pages directly below `$7` after the position `$8`, `$9` at most.
macro_rules! below {
    () => {
        concat!(
            shown_cte!("ARRAY[$7::uuid]"),
            "SELECT c.id, c.title, c.icon, ",
            is_database!("c"),
            " FROM shown JOIN link ON link.has_below CROSS JOIN lists
       CROSS JOIN LATERAL (
         SELECT id, title, icon, position FROM pages
          WHERE workspace_id = $1 AND parent_id = shown.id AND access_list_id = lists.id
            AND trashed_at IS NULL OFFSET 0
       ) c
      WHERE $8::text IS NULL OR c.position > $8 COLLATE \"C\"
      ORDER BY c.position LIMIT $9"
        )
    };
}

/// Somebody who has a public link that is good. That is all that is known of them, and it opens nothing but the
/// functions here.
///
/// Only [`Db::visitor`] makes one. The first of these two compiles, so nothing but the private fields can be
/// what is wrong with the second.
///
/// ```
/// # use zettel_api::PublicLinkId;
/// # use zettel_db::public::Visitor;
/// fn which(visitor: &Visitor) -> PublicLinkId {
///     visitor.link_id()
/// }
/// ```
///
/// ```compile_fail,E0451
/// # use zettel_api::PageId;
/// # use zettel_db::public::Visitor;
/// fn forge(visitor: Visitor, page: PageId) -> Visitor {
///     Visitor { page, ..visitor }
/// }
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Visitor {
    link: Link,
    page: PageId,
    shows: PublicReach,
}

/// Which link a secret belongs to. Whether that is good now, each statement asks again.
#[derive(Debug, Clone, Copy)]
struct Link {
    workspace: WorkspaceId,
    id: PublicLinkId,
    /// Whose right the link rests on.
    keeper: UserId,
    secret: SecretHash<PublicLinkSecret>,
}

impl Visitor {
    #[must_use]
    pub fn link_id(&self) -> PublicLinkId {
        self.link.id
    }

    #[must_use]
    pub fn workspace_id(&self) -> WorkspaceId {
        self.link.workspace
    }

    /// The page that the link was made for.
    #[must_use]
    pub fn page_id(&self) -> PageId {
        self.page
    }

    #[must_use]
    pub fn shows(&self) -> PublicReach {
        self.shows
    }

    /// What stands for a person in what this link says: the same each time, and nobody can tell from it who it is.
    pub(crate) fn in_place_of(&self, person: Uuid) -> Uuid {
        let mut digest = Sha256::new();
        digest.update(b"a person, for who has the link ");
        digest.update(self.link.id.0);
        digest.update(person);
        Uuid::from_slice(&digest.finalize()[..16]).unwrap_or_default()
    }
}

/// A page that a visitor has opened, without its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Visited {
    pub page: PublicPageRef,
    /// From the page of the link down to the one above this one.
    pub path: Vec<PublicPageRef>,
}

/// A statement that begins with `visited_cte!`.
#[track_caller]
pub(crate) fn as_visitor<T>(
    sql: &'static str,
    visitor: &Visitor,
) -> QueryAs<'static, Postgres, T, PgArguments>
where
    T: for<'r> FromRow<'r, PgRow>,
{
    with_link(sql, &visitor.link)
}

#[track_caller]
fn with_link<T>(sql: &'static str, link: &Link) -> QueryAs<'static, Postgres, T, PgArguments>
where
    T: for<'r> FromRow<'r, PgRow>,
{
    as_person(sql, link.workspace, link.keeper, AccessLevel::Full)
        .bind(link.id.0)
        .bind(link.secret.as_bytes().to_vec())
}

#[derive(FromRow)]
struct RefRow {
    id: Uuid,
    title: String,
    icon: Option<String>,
    is_database: bool,
}

impl TryFrom<RefRow> for PublicPageRef {
    type Error = DbError;

    fn try_from(row: RefRow) -> Result<Self, DbError> {
        Ok(Self {
            page_id: PageId(row.id),
            title: decode(row.title)?,
            icon: row.icon.map(decode).transpose()?,
            kind: if row.is_database {
                PageKind::Database
            } else {
                PageKind::Page
            },
        })
    }
}

fn refs(rows: Vec<RefRow>) -> Result<Vec<PublicPageRef>, DbError> {
    rows.into_iter().map(PublicPageRef::try_from).collect()
}

/// Those of `pages` that the link shows, in no order.
pub(crate) async fn pages_shown(
    conn: impl PgExecutor<'_>,
    visitor: &Visitor,
    pages: &BTreeSet<PageId>,
) -> Result<Vec<PublicPageRef>, DbError> {
    if pages.is_empty() {
        return Ok(Vec::new());
    }
    let sql = concat!(
        shown_cte!("$7::uuid[]"),
        "SELECT p.id, p.title, p.icon, ",
        is_database!("p"),
        " FROM shown JOIN pages p ON p.workspace_id = $1 AND p.id = shown.id"
    );
    let pages: Vec<Uuid> = pages.iter().map(|page| page.0).collect();
    let rows = as_visitor::<RefRow>(sql, visitor).bind(pages);
    refs(rows.fetch_all(conn).await?)
}

/// The names of those of `people` who are in the workspace, in no order.
pub(crate) async fn names_of_people(
    conn: impl PgExecutor<'_>,
    visitor: &Visitor,
    people: &BTreeSet<UserId>,
) -> Result<Vec<(UserId, DisplayName)>, DbError> {
    if people.is_empty() {
        return Ok(Vec::new());
    }
    let sql = concat!(
        visited_cte!(),
        " SELECT u.id, u.display_name FROM link CROSS JOIN memberships m JOIN users u ON u.id = m.user_id
           WHERE m.workspace_id = $1 AND m.user_id = ANY($7)"
    );
    let people: Vec<Uuid> = people.iter().map(|person| person.0).collect();
    let rows: Vec<(Uuid, String)> = as_visitor(sql, visitor)
        .bind(people)
        .fetch_all(conn)
        .await?;
    let rows = rows.into_iter();
    rows.map(|(id, name)| Ok((UserId(id), decode(name)?)))
        .collect()
}

#[derive(FromRow)]
struct LinkRow {
    workspace_id: Uuid,
    id: Uuid,
    kept_by: Uuid,
    secret_sha256: Vec<u8>,
}

impl Db {
    /// Whoever holds this secret, if it is the one of a public link that is good now.
    ///
    /// # Errors
    ///
    /// [`Refusal::LINK_INVALID`] for everything else: a secret that never was one, a link that has ended in
    /// whatever way, and one whose keeper could not make it any more. Otherwise fails if a query fails.
    pub async fn visitor(&self, secret: &SecretHash<PublicLinkSecret>) -> Result<Visitor, DbError> {
        if self.public_links == PublicLinksSwitch::Off {
            return Err(Refusal::LINK_INVALID.into());
        }
        let row: Option<LinkRow> = sqlx::query_as(
            "SELECT workspace_id, id, kept_by, secret_sha256 FROM public_links WHERE secret_sha256 = $1",
        )
        .bind(secret.as_bytes())
        .fetch_optional(&self.pool)
        .await?;
        let row = row.filter(|row| secret.matches(&row.secret_sha256));
        let row = row.ok_or(Refusal::LINK_INVALID)?;
        let link = Link {
            workspace: WorkspaceId(row.workspace_id),
            id: PublicLinkId(row.id),
            keeper: UserId(row.kept_by),
            secret: *secret,
        };
        let sql = concat!(
            visited_cte!(),
            " SELECT l.page_id, l.shows FROM link JOIN public_links l ON l.workspace_id = $1 AND l.id = $5"
        );
        let shown: Option<(Uuid, String)> =
            with_link(sql, &link).fetch_optional(&self.pool).await?;
        let Some((page, shows)) = shown else {
            // It has ended, and nobody has noticed yet.
            self.end_dead_links_of(link.workspace).await;
            return Err(Refusal::LINK_INVALID.into());
        };
        Ok(Visitor {
            link,
            page: PageId(page),
            shows: decode(shows.as_str())?,
        })
    }

    /// A page that the link shows, and the way to it.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`] for any other page, whether there is one with this id or not. Otherwise fails if
    /// the query fails.
    pub async fn visited_page(&self, visitor: &Visitor, page: PageId) -> Result<Visited, DbError> {
        let sql = concat!(
            shown_cte!("ARRAY[$7::uuid]"),
            "SELECT p.id, p.title, p.icon, ",
            is_database!("p"),
            " FROM up
               JOIN pages p ON p.workspace_id = $1 AND p.id = up.id
              WHERE EXISTS (SELECT 1 FROM shown) ORDER BY up.distance DESC"
        );
        let rows = as_visitor::<RefRow>(sql, visitor).bind(page.0);
        let mut path = refs(rows.fetch_all(&self.pool).await?)?;
        let page = path.pop().ok_or(Refusal::NO_PAGE)?;
        Ok(Visited { page, path })
    }

    /// The text of a page that the link shows, as it is stored since it was last settled. `None`: nobody has
    /// written there, or it has not settled yet. One with more than `most` bytes is not read: only how many it has.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn visited_blocks(
        &self,
        visitor: &Visitor,
        page: PageId,
        most: usize,
    ) -> Result<Option<Within<SettledBlocks>>, DbError> {
        let sql = concat!(
            shown_cte!("ARRAY[$7::uuid]"),
            "SELECT octet_length(written.json)::bigint,
                    CASE WHEN octet_length(written.json) <= $8::bigint THEN written.json END
               FROM shown JOIN page_projection b ON b.workspace_id = $1 AND b.page_id = shown.id
              -- `OFFSET 0`: it is written out once, and not at each place that names it.
              CROSS JOIN LATERAL (SELECT b.blocks::text AS json OFFSET 0) written"
        );
        let found: Option<(i64, Option<String>)> = as_visitor(sql, visitor)
            .bind(page.0)
            .bind(i64::try_from(most).unwrap_or(i64::MAX))
            .fetch_optional(&self.pool)
            .await?;
        Ok(match found {
            None => None,
            Some((_, Some(json))) => Some(Within::Whole(SettledBlocks { json })),
            Some((bytes, None)) => Some(Within::Longer(decode(bytes)?)),
        })
    }

    /// Those of `pages` that the link shows, in no order.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn visited_links(
        &self,
        visitor: &Visitor,
        pages: &BTreeSet<PageId>,
    ) -> Result<Vec<PublicPageRef>, DbError> {
        pages_shown(&self.pool, visitor, pages).await
    }

    /// The names of those of `people` who are in the workspace, for the text of a page that the visitor reads.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn visited_people(
        &self,
        visitor: &Visitor,
        people: &BTreeSet<UserId>,
    ) -> Result<Vec<(UserId, DisplayName)>, DbError> {
        names_of_people(&self.pool, visitor, people).await
    }

    /// The pages directly below one that the link shows, in their order: a part of them.
    /// None at all if the link is for one page alone.
    ///
    /// How many there are that it does not show makes no difference, not even to the time that this takes: only
    /// those with the lists that it shows are read from the index.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`] if the link does not show the page, or `after` is not one of those in the list any
    /// more. Otherwise fails if a query fails.
    pub async fn visited_below(
        &self,
        visitor: &Visitor,
        page: PageId,
        wanted: PartOf<PublicPageList>,
    ) -> Result<PublicPageList, DbError> {
        self.visited_page(visitor, page).await?;
        let after = match wanted.after {
            None => None,
            Some(after) => Some(self.position_below(visitor, page, after).await?),
        };
        let rows = as_visitor::<RefRow>(below!(), visitor)
            .bind(page.0)
            .bind(after)
            .bind(part::limit(wanted.limit));
        let pages = refs(rows.fetch_all(&self.pool).await?)?;
        let (items, next) = part::cut(pages, wanted.limit, |page| page.page_id);
        Ok(PublicPageList { items, next })
    }

    /// Where a page of the list is, to go on after it. One that the link does not show is not there.
    async fn position_below(
        &self,
        visitor: &Visitor,
        parent: PageId,
        page: PageId,
    ) -> Result<String, DbError> {
        let sql = concat!(
            shown_cte!("ARRAY[$7::uuid]"),
            "SELECT p.position FROM shown
               JOIN pages p ON p.workspace_id = $1 AND p.id = shown.id AND p.parent_id = $8"
        );
        let found: Option<(String,)> = as_visitor(sql, visitor)
            .bind(page.0)
            .bind(parent.0)
            .fetch_optional(&self.pool)
            .await?;
        let (position,) = found.ok_or(Refusal::NO_PAGE)?;
        Ok(position)
    }

    /// Those of `files` that are on a page that the link shows. The caller has read their ids in its text.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn visited_files(
        &self,
        visitor: &Visitor,
        page: PageId,
        files: &BTreeSet<FileId>,
    ) -> Result<Vec<StoredFile>, DbError> {
        if files.is_empty() {
            return Ok(Vec::new());
        }
        let sql = concat!(
            shown_cte!("ARRAY[$7::uuid]"),
            "SELECT f.id, f.name, b.media_type, b.size_bytes FROM shown
               JOIN files f ON f.workspace_id = $1 AND f.page_id = shown.id AND f.id = ANY($8)
               JOIN blobs b ON b.workspace_id = $1 AND b.id = f.blob_id AND b.state = 'ready'
              ORDER BY f.id"
        );
        let files: Vec<Uuid> = files.iter().map(|file| file.0).collect();
        let rows = as_visitor::<FileRow>(sql, visitor).bind(page.0).bind(files);
        let rows = rows.fetch_all(&self.pool).await?;
        rows.into_iter().map(FileRow::read).collect()
    }

    /// A file that the settled text of a page has in it, if the link shows the page: as a picture or a file of
    /// its own, or behind a link in a line. One that was taken out of the text is still a file of the page, and is
    /// not given out. The picture of a preview is one too, while the text shows its link as a preview and this
    /// server shows stored previews.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_FILE`] for every other file, and for a page that the link does not show. Otherwise fails if
    /// the query fails.
    pub async fn visited_file(
        &self,
        visitor: &Visitor,
        page: PageId,
        file: FileId,
    ) -> Result<FileOnPage, DbError> {
        let sql = concat!(
            shown_cte!("ARRAY[$7::uuid]"),
            "SELECT f.id, f.name, f.blob_id, b.media_type, b.size_bytes, s.kind FROM shown
               JOIN page_projection t ON t.workspace_id = $1 AND t.page_id = shown.id
              CROSS JOIN LATERAL (
                SELECT id, name, blob_id, 'ready' AS state FROM files
                 WHERE workspace_id = $1 AND page_id = shown.id AND id = $8
                   AND (t.blocks @> jsonb_build_array(jsonb_build_object('content', jsonb_build_object('file_id', $8)))
                        OR EXISTS (SELECT 1 FROM jsonb_path_query(t.blocks, '$.**.href') AS href
                                    WHERE lower(href #>> '{}') = 'zettel:file/' || $8::text))
                UNION ALL
                (SELECT v.picture_id, 'preview', v.picture_id, 'picture' FROM link_previews v
                  WHERE $9 AND v.workspace_id = $1 AND v.page_id = shown.id AND v.picture_id = $8 AND ",
            shows_preview!("t", "v"),
            " LIMIT 1)
              ) f
               JOIN blobs b ON b.workspace_id = $1 AND b.id = f.blob_id AND b.state = f.state
               JOIN blob_stores s ON s.id = b.store_id"
        );
        let row = as_visitor::<ServedRow>(sql, visitor)
            .bind(page.0)
            .bind(file.0)
            .bind(self.stored_previews.are_given())
            .fetch_optional(&self.pool)
            .await?;
        row.ok_or(Refusal::NO_FILE)?
            .read(visitor.workspace_id(), self)
    }
}

/// The text of a page as it is stored. Reading it takes far more memory than this.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettledBlocks {
    json: String,
}

impl SettledBlocks {
    #[must_use]
    pub fn json(&self) -> &str {
        &self.json
    }

    /// # Errors
    ///
    /// Fails if this version cannot read them.
    pub async fn blocks(self) -> Result<Vec<Block>, DbError> {
        read_blocks(self.json).await
    }
}

#[cfg(test)]
#[path = "visitor_tests.rs"]
mod tests;
