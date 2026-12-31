//! Room for bytes that are on their way, and what becomes of them when they do not all arrive.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sqlx::FromRow;
use time::OffsetDateTime;
use tokio::runtime::Handle;
use uuid::Uuid;
use zettel_api::{ApiErrorCode, ImportId, WorkspaceId};

use super::store::{BlobRef, BlobStore, CHUNK_BYTES, Stored};
use crate::steps::statement;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope};

/// How many bytes have to come in a second. Whoever takes them in gives up on a client that is slower.
pub const LEAST_SPEED: u32 = 16 * 1024;

/// When the clean-up takes bytes that never became a file: so long after they would all have come at
/// [`LEAST_SPEED`].
pub const DEAD_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// How long to wait for a database that is gone.
const TRY_AGAIN: Duration = Duration::from_secs(1);

/// How many of them the clean-up looks up at once.
const LISTED: i64 = 100;

impl Refusal {
    pub const FILE_TOO_LARGE: Self = Self::new(
        ApiErrorCode::PayloadTooLarge,
        "this file is larger than this server takes",
    );

    pub const NO_ROOM: Self = Self::new(
        ApiErrorCode::QuotaExceeded,
        "this workspace has no room for the file",
    );

    /// For an upload whose workspace is gone, or that took so long that the clean-up has taken it.
    pub const UPLOAD_ENDED: Self = Self::new(
        ApiErrorCode::Conflict,
        "this upload was ended, send the file again",
    );
}

/// Room in a workspace that is taken for bytes on their way. All that was announced counts, whether or not
/// it has come.
///
/// When this is dropped before the bytes have become a file, for whatever reason, the room is free again as soon
/// as the database can be reached. If the server is killed before that, [`Db::drop_dead_uploads`] does it
/// after [`DEAD_AFTER`].
#[derive(Debug)]
pub struct Incoming {
    db: Db,
    blob: BlobRef,
    taken: Taken,
}

/// How much whoever sends bytes says that there will be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Announced {
    /// So many, no more and no less.
    Bytes(u64),
    /// Nothing. Room is taken as they come.
    Unknown,
}

impl From<u64> for Announced {
    fn from(bytes: u64) -> Self {
        Self::Bytes(bytes)
    }
}

/// What there is room for.
#[derive(Debug)]
enum Taken {
    /// For all that was announced.
    Whole(u64),
    /// For so much so far.
    Growing(AtomicU64),
}

/// The room that is taken first where nobody says how much will come: the least that any file counts
/// (`storage_charge`), so that a small one fits wherever it would if its size were known.
const FIRST_ROOM: u64 = 64 * 1024;

/// The largest size that counts no more than `left`: `storage_charge` the other way round, which counts in steps of 64 KiB
/// up to a MiB and in whole MiB after that. `tests/db/files/unsaid.rs` holds it to that.
fn fits_in(left: u64) -> u64 {
    const MIB: u64 = 1024 * 1024;
    let step = if left < MIB { FIRST_ROOM } else { MIB };
    left - left % step
}

impl Announced {
    /// How much room to take before the first byte.
    pub(super) fn first_room(self) -> u64 {
        match self {
            Self::Bytes(bytes) => bytes,
            Self::Unknown => FIRST_ROOM,
        }
    }
}

impl Incoming {
    #[must_use]
    pub fn blob(&self) -> &BlobRef {
        &self.blob
    }

    /// Fails unless exactly what was announced is stored.
    pub(crate) async fn check(&self, stored: &Stored) -> Result<(), DbError> {
        let there = sqlx::query_as(
            "SELECT count(*), coalesce(sum(octet_length(data)), 0) FROM blob_chunks
              WHERE workspace_id = $1 AND blob_id = $2",
        )
        .bind(self.blob.workspace.0)
        .bind(self.blob.id);
        let (chunks, size): (i64, i64) = statement(there.fetch_one(&self.db.pool)).await?;
        let expected = match &self.taken {
            Taken::Whole(announced) => *announced,
            Taken::Growing(_) => stored.size,
        };
        let is_whole = stored.size == expected
            && size.unsigned_abs() == expected
            && chunks.unsigned_abs() == expected.div_ceil(CHUNK_BYTES as u64);
        if is_whole {
            Ok(())
        } else {
            let error = anyhow::anyhow!("{size} bytes are stored of {expected}");
            Err(DbError::Internal(error))
        }
    }

    /// The same room, for bytes that were announced like this.
    pub(super) fn for_what_is(self, announced: Announced) -> Self {
        match announced {
            Announced::Bytes(_) => self,
            Announced::Unknown => self.growing(),
        }
    }

    /// The same room, for bytes of which nobody has said how many there will be.
    fn growing(self) -> Self {
        let so_far = match &self.taken {
            Taken::Whole(bytes) => *bytes,
            Taken::Growing(bytes) => bytes.load(Ordering::Relaxed),
        };
        self.with(Taken::Growing(AtomicU64::new(so_far)))
    }

    /// `Drop` gives the room back, so a field is not moved out of one.
    fn with(mut self, taken: Taken) -> Self {
        self.taken = taken;
        self
    }

    /// Sees to it that there is room for `bytes` in all. There is always enough for what was announced: whoever takes
    /// the bytes in ends an upload of more. `beforehand` is whoever sends them, for a transaction that is not their change.
    pub(super) async fn make_room(&self, beforehand: &Scope, bytes: u64) -> Result<(), DbError> {
        let Taken::Growing(taken) = &self.taken else {
            return Ok(());
        };
        let have = taken.load(Ordering::Relaxed);
        if bytes <= have {
            return Ok(());
        }
        // Everybody who writes in the workspace waits for this, so a large file asks a few times and not with each piece.
        let twice = bytes.max(have.saturating_mul(2));
        let grown = retry(|| self.grow_once(beforehand, (bytes, twice))).await?;
        taken.store(grown, Ordering::Relaxed);
        Ok(())
    }

    /// Takes room for `wanted` bytes in all, or for as many as one file may have or as there is room for, if that is enough
    /// for `bytes`. Returns for how many. So a file that is almost as large as the room that is left does not ask for each
    /// of its last pieces.
    async fn grow_once(
        &self,
        beforehand: &Scope,
        (bytes, wanted): (u64, u64),
    ) -> Result<u64, DbError> {
        let mut tx = self.db.write_in(beforehand).await?;
        // What this one has taken counts among what the workspace has, and is there for it.
        let (most, left): (i64, i64) = sqlx::query_as(
            "SELECT s.max_file_bytes,
                    s.workspace_quota_bytes
                      - coalesce((SELECT charged_bytes FROM workspace_storage WHERE workspace_id = $1), 0)
                      + coalesce((SELECT charged_bytes FROM blobs WHERE workspace_id = $1 AND id = $2), 0)
               FROM instance_settings s",
        )
        .bind(self.blob.workspace.0)
        .bind(self.blob.id)
        .fetch_one(tx.conn())
        .await?;
        let most = most.unsigned_abs();
        if bytes > most {
            return Err(Refusal::FILE_TOO_LARGE.into());
        }
        let left = u64::try_from(left).unwrap_or(0);
        let size = wanted.min(most).min(fits_in(left));
        if bytes > size {
            return Err(Refusal::NO_ROOM.into());
        }
        self.resize(&mut tx, size).await?;
        tx.commit().await?;
        Ok(size)
    }

    /// Has the bytes count as what they are, once all of them are there. For those that were announced they do.
    pub(super) async fn settle_size(
        &self,
        tx: &mut WorkspaceTx,
        stored: &Stored,
    ) -> Result<(), DbError> {
        match &self.taken {
            Taken::Whole(_) => Ok(()),
            Taken::Growing(_) => self.resize(tx, stored.size).await,
        }
    }

    async fn resize(&self, tx: &mut WorkspaceTx, size: u64) -> Result<(), DbError> {
        // For why the state is said like this see `give_up`.
        let resized = sqlx::query(
            "UPDATE blobs SET size_bytes = $3, charged_bytes = storage_charge($3)
              WHERE workspace_id = $1 AND id = $2 AND state NOT IN ('ready', 'archive', 'picture')",
        )
        .bind(self.blob.workspace.0)
        .bind(self.blob.id)
        .bind(i64::try_from(size).unwrap_or(i64::MAX))
        .execute(tx.conn())
        .await?;
        if resized.rows_affected() == 1 {
            Ok(())
        } else {
            Err(Refusal::UPLOAD_ENDED.into())
        }
    }
}

/// How many of them one statement is about.
const SETTLED_AT_ONCE: usize = 500;

/// Makes each of these the bytes of a file, unless the workspace has the same bytes ready. Then those stay the
/// ones, count for this upload as well, and these are dropped. The same goes for equal ones among them. All
/// statements are always sent, so that nobody can tell by the time it takes.
pub(super) async fn settle(
    tx: &mut WorkspaceTx,
    arrived: &[(&Incoming, &Stored)],
) -> Result<(), DbError> {
    for some in arrived.chunks(SETTLED_AT_ONCE) {
        settle_some(tx, some).await?;
    }
    Ok(())
}

/// Every row is looked up by its key, in lists. Joined to a list, Postgres compares each row with each: it does not
/// know yet how many there are.
async fn settle_some(
    tx: &mut WorkspaceTx,
    arrived: &[(&Incoming, &Stored)],
) -> Result<(), DbError> {
    let workspace = tx.scope().workspace_id().0;
    let sums = arrived.iter().map(|(_, stored)| &stored.sha256.0[..]);
    let sums: Vec<&[u8]> = sums.collect();
    let ready: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT sha256 FROM blobs WHERE workspace_id = $1 AND state = 'ready' AND sha256 = ANY($2)",
    )
    .bind(workspace)
    .bind(&sums)
    .fetch_all(tx.conn())
    .await?;
    let mut known: HashSet<&[u8]> = ready.iter().map(Vec::as_slice).collect();
    let (new, equal): (Vec<_>, Vec<_>) = arrived
        .iter()
        .partition(|(_, stored)| known.insert(&stored.sha256.0));
    let new: Vec<&(&Incoming, &Stored)> = new;
    let made = sqlx::query(
        "UPDATE blobs SET state = 'ready', sha256 = ($3::bytea[])[array_position($2, id)],
                media_type = ($4::text[])[array_position($2, id)]
          WHERE workspace_id = $1 AND id = ANY($2::uuid[]) AND state = 'uploading'",
    )
    .bind(workspace)
    .bind(new.iter().map(|(it, _)| it.blob.id).collect::<Vec<_>>())
    .bind(
        new.iter()
            .map(|(_, it)| &it.sha256.0[..])
            .collect::<Vec<_>>(),
    )
    .bind(
        new.iter()
            .map(|(_, it)| it.media.mime())
            .collect::<Vec<_>>(),
    )
    .execute(tx.conn())
    .await?;
    let equal: Vec<&(&Incoming, &Stored)> = equal;
    let dropped: Vec<(Uuid, i64)> = sqlx::query_as(
        "DELETE FROM blobs WHERE workspace_id = $1 AND id = ANY($2::uuid[]) AND state = 'uploading'
         RETURNING id, charged_bytes",
    )
    .bind(workspace)
    .bind(equal.iter().map(|(it, _)| it.blob.id).collect::<Vec<_>>())
    .fetch_all(tx.conn())
    .await?;
    let charged: HashMap<Uuid, i64> = dropped.into_iter().collect();
    let mut more: HashMap<&[u8], i64> = HashMap::new();
    for (incoming, stored) in equal.iter().copied() {
        let charged = charged.get(&incoming.blob.id).copied();
        *more.entry(&stored.sha256.0).or_default() += charged.unwrap_or_default();
    }
    let (joined, more): (Vec<&[u8]>, Vec<i64>) = more.into_iter().unzip();
    let counted = sqlx::query(
        "UPDATE blobs SET charged_bytes = charged_bytes + ($3::bigint[])[array_position($2, sha256)]
          WHERE workspace_id = $1 AND state = 'ready' AND sha256 = ANY($2::bytea[])",
    )
    .bind(workspace)
    .bind(&joined)
    .bind(&more)
    .execute(tx.conn())
    .await?;
    let is_whole = made.rows_affected() == new.len() as u64
        && charged.len() == equal.len()
        && counted.rows_affected() == joined.len() as u64;
    if is_whole {
        Ok(())
    } else {
        Err(Refusal::UPLOAD_ENDED.into())
    }
}

impl Drop for Incoming {
    fn drop(&mut self) {
        // Outside of the runtime there is nobody to do it now.
        if Handle::try_current().is_err() {
            return;
        }
        let (db, blob) = (self.db.clone(), self.blob.clone());
        self.db.commits.spawn(async move {
            if let Err(error) = give_up_for_sure(&db, &blob).await {
                tracing::warn!(?error, "an upload that broke off is left to the clean-up");
            }
        });
    }
}

/// Tries until the database is back: the room of an upload must not stay taken because the database was
/// gone at the moment when the upload broke off, which is likely why it did.
async fn give_up_for_sure(db: &Db, blob: &BlobRef) -> Result<(), DbError> {
    loop {
        match give_up(db, blob).await {
            // Until the server stops.
            Err(DbError::Unavailable(_)) if !db.commits.is_closed() => {
                tokio::time::sleep(TRY_AGAIN).await;
            }
            done => return done,
        }
    }
}

/// Drops a blob, unless it has become a file. Its room is free at once, and its bytes go later. Whoever makes
/// a file of it at the same time is either seen by this statement or sees that it is gone.
async fn give_up(db: &Db, blob: &BlobRef) -> Result<(), DbError> {
    // Said like this, it looks up one row by its key. For `state = 'uploading'` Postgres may go through all of them
    // instead, each time, as long as it does not know that there are many.
    let gone = sqlx::query("DELETE FROM blobs WHERE workspace_id = $1 AND id = $2 AND state NOT IN ('ready', 'archive', 'picture')")
        .bind(blob.workspace.0)
        .bind(blob.id);
    statement(gone.execute(&db.pool)).await?;
    // Also if there was none: it may have been dropped because the workspace had the same bytes.
    db.dropped.notify_one();
    Ok(())
}

/// What room is taken for.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Purpose {
    /// A file that somebody puts on a page.
    File,
    /// The archive of an import, which has a limit of its own.
    Archive(ImportId),
    /// The files of pages that an import makes.
    Imported(ImportId),
}

impl Purpose {
    fn import(self) -> Option<Uuid> {
        match self {
            Self::File => None,
            Self::Archive(import) | Self::Imported(import) => Some(import.0),
        }
    }
}

/// How much there may be, compared with what there is. None of it takes longer when there are more files.
#[derive(FromRow)]
struct Room {
    is_too_large: bool,
    is_full: bool,
    store_id: i16,
    kind: String,
}

/// Whether there is room for blobs of these sizes. Without any, whether there is for those that were counted
/// before.
async fn room(tx: &mut WorkspaceTx, purpose: Purpose, more: &[i64]) -> Result<Room, DbError> {
    let room = sqlx::query_as(
        "WITH most AS (SELECT s.workspace_quota_bytes,
                              CASE WHEN $3 THEN s.max_import_bytes ELSE s.max_file_bytes END AS bytes
                         FROM instance_settings s)
         SELECT EXISTS (SELECT 1 FROM unnest($2::bigint[]) AS more (size) WHERE more.size > most.bytes)
                  AS is_too_large,
                coalesce((SELECT charged_bytes FROM workspace_storage WHERE workspace_id = $1), 0)
                  + coalesce((SELECT sum(storage_charge(least(more.size, most.bytes)))
                                FROM unnest($2::bigint[]) AS more (size)), 0)
                  > most.workspace_quota_bytes AS is_full,
                d.id AS store_id, d.kind
           FROM most JOIN blob_stores d ON d.is_default",
    );
    let room = room
        .bind(tx.scope().workspace_id().0)
        .bind(more)
        .bind(matches!(purpose, Purpose::Archive(_)));
    Ok(room.fetch_one(tx.conn()).await?)
}

/// Fails if the workspace has more than it may have. An upload counts from its start, so this is only so if
/// the limit was lowered since.
pub(super) async fn check_room(tx: &mut WorkspaceTx) -> Result<(), DbError> {
    if room(tx, Purpose::File, &[]).await?.is_full {
        return Err(Refusal::NO_ROOM.into());
    }
    Ok(())
}

impl Db {
    /// Takes room for as many blobs, of `announced` bytes each, from the moment when `tx` is committed.
    pub(crate) async fn take_room(
        &self,
        tx: &mut WorkspaceTx,
        purpose: Purpose,
        announced: &[u64],
    ) -> Result<Vec<Incoming>, DbError> {
        // A number that is too large for Postgres is too large for every limit.
        let sizes = announced.iter();
        let sizes = sizes.map(|size| i64::try_from(*size).unwrap_or(i64::MAX));
        let sizes: Vec<i64> = sizes.collect();
        let room = room(tx, purpose, &sizes).await?;
        if room.is_too_large {
            return Err(Refusal::FILE_TOO_LARGE.into());
        }
        if room.is_full {
            return Err(Refusal::NO_ROOM.into());
        }
        let store = BlobStore::of_kind(&room.kind, self)?;
        let workspace = tx.scope().workspace_id();
        let incoming = announced.iter().map(|&announced| Incoming {
            db: self.clone(),
            blob: BlobRef {
                workspace,
                id: Uuid::now_v7(),
                store: store.clone(),
            },
            taken: Taken::Whole(announced),
        });
        let incoming: Vec<Incoming> = incoming.collect();
        sqlx::query(
            "INSERT INTO blobs (workspace_id, id, store_id, state, size_bytes, charged_bytes, import_id)
             SELECT $1, new.id, $3, 'uploading', new.size, storage_charge(new.size), $5
               FROM unnest($2::uuid[], $4::bigint[]) AS new (id, size)",
        )
        .bind(workspace.0)
        .bind(incoming.iter().map(|it| it.blob.id).collect::<Vec<_>>())
        .bind(room.store_id)
        .bind(&sizes)
        .bind(purpose.import())
        .execute(tx.conn())
        .await?;
        Ok(incoming)
    }

    /// Deletes what uploads left behind that broke off more than [`DEAD_AFTER`] ago, and returns how many it
    /// were. One that cannot be deleted does not keep the others.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be listed.
    pub async fn drop_dead_uploads(&self) -> Result<u64, DbError> {
        let mut dropped = 0;
        let mut last = (OffsetDateTime::UNIX_EPOCH, Uuid::nil());
        loop {
            let dead = self.dead_uploads(last).await?;
            for upload in &dead {
                last = (upload.created_at, upload.id);
                let blob = BlobRef {
                    workspace: WorkspaceId(upload.workspace_id),
                    id: upload.id,
                    store: BlobStore::of_kind(&upload.kind, self)?,
                };
                match give_up(self, &blob).await {
                    Ok(()) => dropped += 1,
                    Err(error) => tracing::warn!(?error, "cannot clean up an upload"),
                }
            }
            if dead.len() as u64 != LISTED.unsigned_abs() {
                return Ok(dropped);
            }
        }
    }

    /// The oldest ones after `last`.
    async fn dead_uploads(&self, last: (OffsetDateTime, Uuid)) -> Result<Vec<Dead>, DbError> {
        let dead = sqlx::query_as(
            "SELECT b.workspace_id, b.id, b.created_at, s.kind
               FROM blobs b JOIN blob_stores s ON s.id = b.store_id
              WHERE b.state = 'uploading' AND b.created_at < now() - make_interval(secs => $1 + b.size_bytes / $5)
                AND (b.created_at, b.id) > ($2, $3)
              ORDER BY b.created_at, b.id LIMIT $4",
        );
        let dead = dead
            .bind(DEAD_AFTER.as_secs_f64())
            .bind(last.0)
            .bind(last.1)
            .bind(LISTED)
            .bind(f64::from(LEAST_SPEED));
        statement(dead.fetch_all(&self.pool)).await
    }
}

#[derive(FromRow)]
struct Dead {
    workspace_id: Uuid,
    id: Uuid,
    created_at: OffsetDateTime,
    kind: String,
}
