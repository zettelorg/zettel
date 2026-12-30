//! What the tests of files have in common.

use std::convert::Infallible;
use std::time::Duration;

use anyhow::Result;
use bytes::Bytes;
use futures_util::{Stream, StreamExt as _, TryStreamExt as _, stream};
use sha2::{Digest as _, Sha256};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use zettel_api::{AccessLevel, FileName, PageId, StoredFile};
use zettel_db::files::{
    Announced, BlobRef, ByteRange, CHUNK_BYTES, PutError, Sha256Hash, Stored, Upload,
};
use zettel_db::{Db, DbError, Scope};
use zettel_doc::media::sniff;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{BodyWorld, PageWorld, World};

use crate::support::{scope, world};

/// A workspace with pages, a file on one of them, and who reads what.
pub(super) struct Stage {
    pub(super) test_db: TestDb,
    pub(super) world: World,
    pub(super) db: Db,
    pub(super) pages: PageWorld,
    pub(super) bodies: BodyWorld,
    pub(super) owner: Scope,
    pub(super) admin: Scope,
    pub(super) member: Scope,
    pub(super) guest: Scope,
}

impl Stage {
    pub(super) async fn new() -> Result<Self> {
        let (test_db, world, db) = world().await?;
        let a = &world.a;
        let pages = PageWorld::create(&test_db, a).await?;
        Ok(Self {
            bodies: BodyWorld::create(&test_db, a, &pages).await?,
            pages,
            owner: scope(&db, &a.owner, a.id).await?,
            admin: scope(&db, &a.admin, a.id).await?,
            member: scope(&db, &a.member, a.id).await?,
            guest: scope(&db, &a.guest, a.id).await?,
            test_db,
            world,
            db,
        })
    }

    pub(super) async fn begin(
        &self,
        who: &Scope,
        page: PageId,
        size: u64,
    ) -> Result<Upload, DbError> {
        self.begin_any(who, page, Announced::Bytes(size)).await
    }

    pub(super) async fn begin_any(
        &self,
        who: &Scope,
        page: PageId,
        announced: Announced,
    ) -> Result<Upload, DbError> {
        let page = self.db.page_access(who, page, AccessLevel::Edit).await?;
        self.db.begin_upload(&page, name("file")?, announced).await
    }

    /// All of an upload, in one go.
    pub(super) async fn send(
        &self,
        who: &Scope,
        page: PageId,
        content: &[u8],
    ) -> Result<StoredFile, DbError> {
        let upload = self.begin(who, page, content.len() as u64).await?;
        put(upload.blob(), content).await?;
        self.db.finish_upload(upload, stored(content)).await
    }

    /// How many blobs there are in a state.
    pub(super) async fn blobs(&self, state: &str) -> Result<i64> {
        let count = sqlx::query_scalar("SELECT count(*) FROM blobs WHERE state = $1");
        Ok(count.bind(state).fetch_one(self.test_db.pool()).await?)
    }

    /// Lets the workspace have this much more than it has now.
    pub(super) async fn leave_room(&self, bytes: i64) -> Result<()> {
        sqlx::query(
            "UPDATE instance_settings SET workspace_quota_bytes =
                    $1 + (SELECT charged_bytes FROM workspace_storage WHERE workspace_id = $2)",
        )
        .bind(bytes)
        .bind(self.world.a.id.0)
        .execute(self.test_db.pool())
        .await?;
        Ok(())
    }

    /// The sum that is kept, and the one that comes out when all is counted anew.
    pub(super) async fn room_taken(&self) -> Result<(i64, i64)> {
        let sums = sqlx::query_as(
            "SELECT s.charged_bytes,
                    (SELECT coalesce(sum(b.charged_bytes), 0) FROM blobs b
                      WHERE b.workspace_id = s.workspace_id)::bigint
               FROM workspace_storage s WHERE s.workspace_id = $1",
        );
        let sums = sums.bind(self.world.a.id.0);
        Ok(sums.fetch_one(self.test_db.pool()).await?)
    }

    /// How many chunks there are, but for that of the fixtures.
    pub(super) async fn chunks(&self) -> Result<i64> {
        let count = sqlx::query_scalar("SELECT count(*) - 1 FROM blob_chunks");
        Ok(count.fetch_one(self.test_db.pool()).await?)
    }

    pub(super) async fn close(self) -> Result<()> {
        self.db.close().await;
        self.test_db.close().await
    }
}

pub(super) const MIB: i64 = 1024 * 1024;

pub(super) fn name(name: &str) -> Result<FileName, DbError> {
    let name = FileName::try_from(name.to_owned());
    name.map_err(|error| DbError::Internal(error.into()))
}

/// `size` bytes that are different everywhere.
pub(super) fn content(size: usize) -> Vec<u8> {
    let numbers = (0_u32..).flat_map(u32::to_le_bytes);
    numbers.take(size).collect()
}

pub(super) fn stored(content: &[u8]) -> Stored {
    Stored {
        size: content.len() as u64,
        sha256: Sha256Hash(Sha256::digest(content).into()),
        media: sniff(content),
    }
}

pub(super) fn pieces(content: &[u8]) -> impl Stream<Item = Result<Bytes, Infallible>> + Send {
    let pieces: Vec<Bytes> = content
        .chunks(CHUNK_BYTES)
        .map(Bytes::copy_from_slice)
        .collect();
    stream::iter(pieces).map(Ok)
}

pub(super) async fn put(blob: &BlobRef, content: &[u8]) -> Result<(), DbError> {
    match blob.store().put(blob, pieces(content)).await {
        Ok(()) => Ok(()),
        Err(PutError::Store(error)) => Err(error),
        Err(PutError::Source(never)) => match never {},
    }
}

pub(super) async fn read(
    blob: &BlobRef,
    range: std::ops::Range<usize>,
) -> Result<Vec<u8>, DbError> {
    let (start, end) = (range.start as u64, range.end as u64);
    let pieces: Vec<Bytes> = blob
        .store()
        .read(blob, ByteRange { start, end })
        .try_collect()
        .await?;
    Ok(pieces.concat())
}

/// A server with one connection to the database.
pub(super) async fn with_one_connection(stage: &Stage) -> Result<Db> {
    Ok(with_connections(stage, 1).await?.0)
}

pub(super) async fn with_connections(stage: &Stage, number: u32) -> Result<(Db, PgPool)> {
    let pool = PgPoolOptions::new()
        .max_connections(number)
        .acquire_timeout(Duration::from_secs(3))
        .connect(&stage.test_db.url())
        .await?;
    Ok((Db::from_pool(pool.clone()), pool))
}
