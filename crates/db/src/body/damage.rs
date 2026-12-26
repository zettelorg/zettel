//! Bodies that cannot be read any more.

use anyhow::anyhow;
use sqlx::FromRow;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{LastGoodBody, PageVersion};
use zettel_collab::Generation;

use super::column::{generation_column, in_time, point};
use super::json::read_blocks;
use super::{BodyRef, Writer};
use crate::{Db, DbError};

/// What is wrong with a stored body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Damage {
    /// The snapshot is not the one that was stored.
    Checksum,
    /// An entry of the log is missing.
    Gap,
    /// The engine cannot read the snapshot, or can make none.
    Snapshot,
    /// The engine cannot read an entry of the log. An entry has no checksum, unlike a snapshot: one that was changed
    /// and can still be read opens without a word. Postgres checks its own pages, by default since version 18, so
    /// that takes somebody who writes in the table, or a cluster that was made with `--no-data-checksums`.
    Log,
    /// It was written by a newer version of the server.
    Schema,
}

impl Damage {
    pub const ALL: [Self; 5] = [
        Self::Checksum,
        Self::Gap,
        Self::Snapshot,
        Self::Log,
        Self::Schema,
    ];

    /// Its word in `page_doc.damage`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Checksum => "checksum",
            Self::Gap => "gap",
            Self::Snapshot => "snapshot",
            Self::Log => "log",
            Self::Schema => "schema",
        }
    }

    pub(super) fn from_column(word: &str) -> Result<Self, DbError> {
        let known = Self::ALL.into_iter().find(|damage| damage.as_str() == word);
        known.ok_or_else(|| DbError::Internal(anyhow!("{word:?} is no kind of damage")))
    }
}

/// A page whose body cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DamagedBody {
    /// Which of its documents it is, to start over from exactly this one.
    pub generation: Generation,
    pub damage: Damage,
}

impl Db {
    /// Stores that a body cannot be read. Nothing of it is changed or deleted, and what was found first
    /// stays. `false`: the page has another document by now.
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or `writer` is not the newest.
    pub async fn mark_damaged(
        &self,
        writer: &Writer,
        body: &BodyRef,
        damaged: DamagedBody,
    ) -> Result<bool, DbError> {
        in_time(async {
            let mut tx = self.body_pool.begin().await?;
            writer.hold(&mut tx).await?;
            let marked = sqlx::query(
                "UPDATE page_doc SET damage = COALESCE(damage, $4)
                  WHERE workspace_id = $1 AND page_id = $2 AND generation = $3",
            )
            .bind(body.workspace.0)
            .bind(body.page.0)
            .bind(generation_column(damaged.generation)?)
            .bind(damaged.damage.as_str())
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            Ok(marked.rows_affected() == 1)
        })
        .await
    }

    /// The newest content of a page that can still be read: the projection or the newest revision, whichever
    /// is of the later generation and entry. Of a page whose body is damaged also what its log gives, if that
    /// is there from the beginning and goes further. `None` if there is none of these.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn last_good(&self, body: &BodyRef) -> Result<Option<LastGoodBody>, DbError> {
        in_time(async {
            // The projection first if both are of the same entry. The newest that this version can read wins.
            let found: Vec<GoodRow> = sqlx::query_as(
                "SELECT generation, seq, writer, blocks::text AS blocks, at FROM (
                    (SELECT generation, seq, writer, blocks, projected_at AS at, 1 AS rank
                       FROM page_projection WHERE workspace_id = $1 AND page_id = $2)
                    UNION ALL
                    (SELECT generation, seq, writer, blocks, created_at, 2 FROM page_revision
                      WHERE workspace_id = $1 AND page_id = $2
                      ORDER BY generation DESC, seq DESC LIMIT 1)) AS kept
                  ORDER BY generation DESC, seq DESC, rank",
            )
            .bind(body.workspace.0)
            .bind(body.page.0)
            .fetch_all(&self.pool)
            .await?;
            let mut unreadable = None;
            for row in found {
                match row.decode(body).await {
                    Ok(good) => {
                        let newer = self.salvage(body, Some(&good)).await?;
                        return Ok(newer.or(Some(good)));
                    }
                    Err(error) => unreadable = unreadable.or(Some(error)),
                }
            }
            match unreadable {
                Some(error) => Err(error),
                None => self.salvage(body, None).await,
            }
        })
        .await
    }
}

#[derive(FromRow)]
struct GoodRow {
    generation: i32,
    seq: i64,
    writer: Uuid,
    blocks: String,
    at: OffsetDateTime,
}

impl GoodRow {
    async fn decode(self, body: &BodyRef) -> Result<LastGoodBody, DbError> {
        let point = point(self.generation, self.seq, self.writer)?;
        Ok(LastGoodBody {
            version: PageVersion::of(body.page, point),
            at: self.at.into(),
            blocks: read_blocks(self.blocks).await?,
        })
    }
}
