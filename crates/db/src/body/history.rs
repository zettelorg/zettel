//! The versions of a page, as somebody who may edit it sees them.
//!
//! An old version can have words that were deleted before its reader was given the page, so all of this takes the right
//! to edit: a [`PageHistory`] is the proof. Reading a version tells nothing about other pages: it names them by their id,
//! as the page itself does.
//!
//! A name is not a part of what was on the page. So whoever gives one needs no [`Writer`](super::Writer), and does it in a
//! transaction of the workspace like any other change.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::types::time::OffsetDateTime;
use sqlx::{FromRow, PgConnection, PgExecutor};
use uuid::Uuid;
use zettel_api::{
    AccessLevel, ApiErrorCode, Block, BodyPoint, Editor, KeptVersion, PageId, PageVersion, PartOf,
    Person, UserId, VersionCause, VersionChange, VersionId, VersionList, VersionName,
};

use super::column::point;
use super::json::read_blocks;
use super::within::Within;
use crate::codec::decode;
use crate::editor::{How, editor};
use crate::tree::{LivePage, part};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, PageAccess, PagePlace, Refusal, Scope};

impl Refusal {
    /// For a version that does not exist, one that was deleted because of its age, and one of another page.
    pub const NO_VERSION: Self = Self::new(ApiErrorCode::NotFound, "no such version of this page");
}

/// Proof that somebody may see the versions of a page. Only [`Db::page_history`] makes one.
#[derive(Debug, Clone)]
pub struct PageHistory(PageAccess);

impl PageHistory {
    #[must_use]
    pub fn page(&self) -> &PageAccess {
        &self.0
    }

    fn ids(&self) -> (Uuid, Uuid) {
        (self.0.scope().workspace_id().0, self.0.page_id().0)
    }
}

/// A version, and which one is before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredVersion {
    pub version: KeptVersion,
    /// `None` for the first one.
    pub before: Option<VersionId>,
}

/// What was on the page, as it is stored. Reading it takes far more memory than this.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionText(String);

impl VersionText {
    #[must_use]
    pub fn json(&self) -> &str {
        &self.0
    }

    /// # Errors
    ///
    /// Fails if this version of the server cannot read it.
    pub async fn blocks(self) -> Result<Vec<Block>, DbError> {
        read_blocks(self.0).await
    }
}

/// Something about each of the contributors, in their order. `None` for a version from before it was written down.
type ForEach = Option<Vec<Option<String>>>;

#[derive(FromRow)]
struct VersionRow {
    id: Uuid,
    generation: i32,
    seq: i64,
    writer: Uuid,
    created_at: OffsetDateTime,
    name: Option<String>,
    cause: String,
    title: String,
    letters: Option<i32>,
    contributors: Vec<Uuid>,
    vias: ForEach,
    tokens: ForEach,
}

impl VersionRow {
    fn point(&self) -> Result<BodyPoint, DbError> {
        point(self.generation, self.seq, self.writer)
    }

    /// `before` is the version before it, if there is one.
    fn read(
        self,
        before: Option<&Self>,
        people: &BTreeMap<Uuid, Person>,
    ) -> Result<KeptVersion, DbError> {
        // The page was empty before the first one.
        let letters_before = before.map_or(Some(0), |before| before.letters);
        let letters = self.letters.zip(letters_before);
        let contributors = editors(self.contributors, (self.vias, self.tokens), people)?;
        let change = before
            .map(|before| decode(before.cause.as_str()))
            .transpose()?;
        Ok(KeptVersion {
            id: VersionId(self.id),
            at: self.created_at.into(),
            name: self.name.map(decode).transpose()?,
            cause: decode(self.cause.as_str())?,
            title: decode(self.title)?,
            // Why a version is kept says what was done to it.
            change: match change {
                None | Some(VersionCause::Auto) => VersionChange::Edited,
                Some(VersionCause::BeforeRestore) => VersionChange::Restored,
                Some(VersionCause::BeforeReplace) => VersionChange::Replaced,
                Some(VersionCause::BeforeRestart) => VersionChange::Restarted,
            },
            contributors,
            letters_more: letters.map(|(now, before)| now.saturating_sub(before)),
        })
    }
}

/// All of them by name. Whoever reads a version may edit the page, and so is told everything.
fn editors(
    contributors: Vec<Uuid>,
    (vias, tokens): (ForEach, ForEach),
    people: &BTreeMap<Uuid, Person>,
) -> Result<Vec<Editor>, DbError> {
    let or_unknown = |column: ForEach| {
        let known = column.unwrap_or_default().into_iter();
        known.chain(std::iter::repeat(None))
    };
    let hows = or_unknown(vias).zip(or_unknown(tokens));
    let editors = contributors.iter().zip(hows).map(|(id, (via, token))| {
        let how = How::read(via, token)?;
        Ok(editor(people.get(id).cloned(), how, AccessLevel::Edit))
    });
    let mut editors: Vec<Editor> = editors
        .filter_map(Result::transpose)
        .collect::<Result<_, DbError>>()?;
    // Whoever has typed comes before what they let a program do: it is stored like that.
    editors.sort_by(|one, other| {
        let name = |it: &Editor| it.person.display_name.as_str().to_owned();
        name(one).cmp(&name(other))
    });
    Ok(editors)
}

impl Db {
    /// Lets somebody at the versions of a page.
    ///
    /// # Errors
    ///
    /// As for [`Db::page_access`], where the caller needs `edit`. A page in the trash is [`Refusal::NO_PAGE`] here.
    pub async fn page_history(&self, scope: &Scope, page: PageId) -> Result<PageHistory, DbError> {
        let page = self.page_access(scope, page, AccessLevel::Edit).await?;
        match page.place() {
            PagePlace::Live => Ok(PageHistory(page)),
            PagePlace::InTrash => Err(Refusal::NO_PAGE.into()),
        }
    }

    /// A part of the versions of a page, newest first.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn versions(
        &self,
        page: &PageHistory,
        wanted: PartOf<VersionList>,
    ) -> Result<VersionList, DbError> {
        let before = wanted
            .after
            .map(|version| version.on(page.0.page_id()).parts());
        let (generation, seq) = match before {
            // No version is of an entry that does not fit in its column.
            Some((generation, seq, _)) => (i32::try_from(generation), i64::from(seq)),
            None => (Ok(i32::MAX), i64::MAX),
        };
        let (workspace, id) = page.ids();
        let rows: Vec<VersionRow> = sqlx::query_as(
            "SELECT id, generation, seq, writer, created_at, name, cause, title, letters, contributors,
                    contributor_vias AS vias, contributor_tokens AS tokens
               FROM page_revision
              WHERE workspace_id = $1 AND page_id = $2 AND (generation, seq) < ($3, $4)
              ORDER BY generation DESC, seq DESC LIMIT $5",
        )
        .bind(workspace)
        .bind(id)
        .bind(generation.unwrap_or(i32::MAX))
        .bind(seq)
        .bind(part::limit(wanted.limit))
        .fetch_all(&self.pool)
        .await?;
        let people = contributors(&self.pool, &rows).await?;
        // The one more that comes tells how much the last one has changed.
        let mut versions = Vec::with_capacity(rows.len());
        let mut rows = rows.into_iter().peekable();
        while let Some(row) = rows.next() {
            let version = PageVersion::of(page.0.page_id(), row.point()?);
            versions.push((version, row.read(rows.peek(), &people)?));
        }
        let (versions, next) = part::cut(versions, wanted.limit, |(version, _)| *version);
        let items = versions.into_iter().map(|(_, kept)| kept).collect();
        Ok(VersionList { items, next })
    }

    /// One version of a page, without what was on it.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_VERSION`]. Otherwise fails if a query fails.
    pub async fn version(
        &self,
        page: &PageHistory,
        version: VersionId,
    ) -> Result<StoredVersion, DbError> {
        let mut conn = self.pool.acquire().await?;
        stored_version(&mut conn, page.ids(), version).await
    }

    /// What was on the page. `most` is how many bytes of JSON the caller has memory for: a longer text stays in the
    /// database.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_VERSION`]. Otherwise fails if the query fails.
    pub async fn version_text(
        &self,
        page: &PageHistory,
        version: VersionId,
        most: usize,
    ) -> Result<Within<VersionText>, DbError> {
        let (workspace, id) = page.ids();
        // `OFFSET 0`: it is written out once.
        let blocks: Option<(i64, Option<String>)> = sqlx::query_as(
            "SELECT octet_length(written.json)::bigint,
                    CASE WHEN octet_length(written.json) <= $4::bigint THEN written.json END
               FROM (SELECT blocks::text AS json FROM page_revision
                      WHERE workspace_id = $1 AND page_id = $2 AND id = $3 OFFSET 0) written",
        )
        .bind(workspace)
        .bind(id)
        .bind(version.0)
        .bind(i64::try_from(most).unwrap_or(i64::MAX))
        .fetch_optional(&self.pool)
        .await?;
        let (bytes, text) = blocks.ok_or(Refusal::NO_VERSION)?;
        Ok(match text {
            Some(text) => Within::Whole(VersionText(text)),
            None => Within::Longer(decode(bytes)?),
        })
    }

    /// Gives a version another name, or takes the name away. Then it can be deleted because of its age, as soon as the
    /// server looks at it the next time. The answer is the version as it is then.
    ///
    /// # Errors
    ///
    /// As for [`Db::page_history`], [`Refusal::NO_VERSION`], and as for `Db::write_in`. Otherwise fails if a query
    /// fails.
    pub async fn rename_version(
        &self,
        scope: &Scope,
        page: PageId,
        version: VersionId,
        name: Option<&VersionName>,
    ) -> Result<KeptVersion, DbError> {
        retry(|| self.rename_version_once(scope, page, version, name)).await
    }

    async fn rename_version_once(
        &self,
        scope: &Scope,
        page: PageId,
        version: VersionId,
        name: Option<&VersionName>,
    ) -> Result<KeptVersion, DbError> {
        let mut tx = self.write_in(scope).await?;
        let page = page_with_history(&mut tx, page).await?;
        let named = sqlx::query(
            "UPDATE page_revision
                SET name = $4, thinned = CASE WHEN $4 IS NULL THEN 0 ELSE thinned END
              WHERE workspace_id = $1 AND page_id = $2 AND id = $3",
        )
        .bind(scope.workspace_id().0)
        .bind(page.page_id().0)
        .bind(version.0)
        .bind(name.map(VersionName::as_str))
        .execute(tx.conn())
        .await?;
        if named.rows_affected() == 0 {
            return Err(Refusal::NO_VERSION.into());
        }
        let ids = (scope.workspace_id().0, page.page_id().0);
        let renamed = stored_version(tx.conn(), ids, version).await?;
        tx.commit().await?;
        Ok(renamed.version)
    }
}

/// A version of a page, which is named after its workspace, and which one is before it.
async fn stored_version(
    conn: &mut PgConnection,
    (workspace, page): (Uuid, Uuid),
    version: VersionId,
) -> Result<StoredVersion, DbError> {
    // It, and the one before it.
    let rows: Vec<VersionRow> = sqlx::query_as(
        "SELECT v.id, v.generation, v.seq, v.writer, v.created_at, v.name, v.cause, v.title, v.letters,
                v.contributors, v.contributor_vias AS vias, v.contributor_tokens AS tokens
           FROM page_revision it
           JOIN page_revision v ON v.workspace_id = $1 AND v.page_id = $2
                               AND (v.generation, v.seq) <= (it.generation, it.seq)
          WHERE it.workspace_id = $1 AND it.page_id = $2 AND it.id = $3
          ORDER BY v.generation DESC, v.seq DESC LIMIT 2",
    )
    .bind(workspace)
    .bind(page)
    .bind(version.0)
    .fetch_all(&mut *conn)
    .await?;
    let people = contributors(conn, &rows).await?;
    let mut rows = rows.into_iter();
    let row = rows.next().ok_or(Refusal::NO_VERSION)?;
    let before = rows.next();
    Ok(StoredVersion {
        version: row.read(before.as_ref(), &people)?,
        before: before.map(|before| VersionId(before.id)),
    })
}

/// Whoever has written these, also if they have left the workspace.
async fn contributors(
    conn: impl PgExecutor<'_>,
    rows: &[VersionRow],
) -> Result<BTreeMap<Uuid, Person>, DbError> {
    let ids: BTreeSet<Uuid> = rows
        .iter()
        .flat_map(|row| &row.contributors)
        .copied()
        .collect();
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let names: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, display_name FROM users WHERE id = ANY($1)")
            .bind(ids.into_iter().collect::<Vec<_>>())
            .fetch_all(conn)
            .await?;
    let person = |(id, name)| {
        let person = Person {
            user_id: UserId(id),
            display_name: decode(name)?,
        };
        Ok((id, person))
    };
    names.into_iter().map(person).collect()
}

/// The same as [`Db::page_history`], for a change.
async fn page_with_history(tx: &mut WorkspaceTx, page: PageId) -> Result<LivePage, DbError> {
    match tx.live_page(page, AccessLevel::Edit).await {
        Err(DbError::Refused(Refusal::PAGE_TRASHED)) => Err(Refusal::NO_PAGE.into()),
        found => found,
    }
}
