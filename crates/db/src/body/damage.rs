//! Bodies that cannot be read any more.

use anyhow::anyhow;
use sqlx::types::time::OffsetDateTime;
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;
use zettel_api::{LastGoodBody, PageVersion};
use zettel_collab::Generation;
use zettel_doc::schema::DOC_SCHEMA_VERSION;

use super::column::{generation_column, point};
use super::json::read_blocks;
use super::looking::begin_with_nothing_typed;
use super::{BodyRef, Writer};
use crate::codec::decode;
use crate::steps::in_time;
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
            let mut tx = begin_with_nothing_typed(&self.body_pool).await?;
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
            let is_marked =
                marked.rows_affected() == 1 || make_row(&mut tx, writer, body, damaged).await?;
            tx.commit().await?;
            Ok(is_marked)
        })
        .await
    }

    /// The newest content that can still be read of a page whose body cannot: the projection, the newest revision,
    /// or what its snapshot and its log give, whichever is of the latest generation and entry. `None` if there is
    /// none of these, or this version can read none of them.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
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
            let mut known = None;
            for row in found {
                match row.decode(body).await {
                    Ok(good) => {
                        known = Some(good);
                        break;
                    }
                    Err(error) => {
                        tracing::warn!(?error, page = ?body.page, "what was made of a page cannot be read");
                    }
                }
            }
            self.salvage(body, known).await
        })
        .await
    }
}

/// The row itself may be gone. Whoever wants to recover the page needs one that says so.
async fn make_row(
    conn: &mut PgConnection,
    writer: &Writer,
    body: &BodyRef,
    damaged: DamagedBody,
) -> Result<bool, DbError> {
    let made = sqlx::query(
        "INSERT INTO page_doc
             (workspace_id, page_id, generation, damage, snapshot_writer, schema_version)
         SELECT workspace_id, id, $3, $4, $5, $6 FROM pages
          WHERE workspace_id = $1 AND id = $2 FOR KEY SHARE
         ON CONFLICT (workspace_id, page_id) DO NOTHING",
    )
    .bind(body.workspace.0)
    .bind(body.page.0)
    .bind(generation_column(damaged.generation)?)
    .bind(damaged.damage.as_str())
    .bind(writer.epoch().0)
    .bind(decode::<_, i32>(DOC_SCHEMA_VERSION)?)
    .execute(conn)
    .await?;
    Ok(made.rows_affected() == 1)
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
