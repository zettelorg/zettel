//! Reading a body whole.

use std::time::Duration;

use anyhow::anyhow;
use bytes::Bytes;
use sqlx::{FromRow, PgConnection, Postgres, Transaction};
use tokio::time::Instant;
use uuid::Uuid;
use zettel_api::{PageId, UserId};
use zettel_collab::{
    BodyId, Generation, LogEntry, LogSeq, Note, OpenBody, SettledSoFar, StoredBody, StoredUpdate,
    WriterEpoch,
};
use zettel_doc::engine::ClientId;
use zettel_doc::schema::DOC_SCHEMA_VERSION;

use super::column::{entry, generation, generation_column, seq};
use super::looking::begin_with_nothing_typed;
use super::projection::PROJECTOR_VERSION;
use super::{BodyRef, Damage, DamagedBody, Writer, notes};
use crate::codec::decode;
use crate::error::{is_corrupted, is_locked};
use crate::steps::{in_time, statement};
use crate::{Db, DbError};

/// What there was when a body was read.
#[derive(Debug, Clone)]
pub enum Opened<T> {
    Body(T),
    /// It cannot be read. That is stored, and it stays so until somebody recovers the page.
    Damaged(DamagedBody),
    /// The page was deleted for good.
    Gone,
}

/// A body as it is stored at one moment, for work in the background and for plain reads.
#[derive(Debug, Clone)]
pub struct ReadBody {
    pub body: BodyId,
    pub content: StoredBody,
    /// The last entry, in the log or in the snapshot.
    pub last: LogEntry,
}

/// How long whoever opens a page waits for a save of it that is running. One that has lost its server is
/// given up by Postgres after 10 s, and until then the answer is to ask again.
const SAVES_END: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 5 });
const LOOK_AGAIN: Duration = Duration::from_millis(20);

/// The generation of a page's first document.
pub(super) const FIRST: Generation = Generation::new(1);

/// How the empty log of a page is called that was never edited: like the page. So a page that somebody has
/// read before it was first opened is still the same one afterwards.
pub(super) fn unwritten(page: PageId) -> LogEntry {
    LogEntry {
        seq: LogSeq::START,
        writer: WriterEpoch(page.0),
    }
}

/// What the tables have of a page.
pub(super) enum Found {
    /// It was never opened, or is gone.
    Nothing,
    Whole(Whole),
    /// That is stored already.
    Known(DamagedBody),
    /// Nobody has seen it before.
    New(DamagedBody),
}

/// A body without a fault that shows in the tables.
pub(super) struct Whole {
    pub(super) read: ReadBody,
    pub(super) settled: SettledSoFar,
    pub(super) notes: Vec<Note>,
    schema: u32,
}

#[derive(FromRow)]
struct DocRow {
    generation: i32,
    snapshot: Vec<u8>,
    is_whole: bool,
    snapshot_seq: i64,
    snapshot_writer: Uuid,
    schema_version: i32,
    damage: Option<String>,
    /// Of this generation.
    projected: Option<i64>,
    projector_version: Option<i16>,
    revised: Option<i64>,
    revision_age: Option<f64>,
}

/// The snapshot is left out if it is of no use. Postgres compares its hash, so that this takes no time from
/// anybody else here.
const DOC: &str = "
    SELECT d.generation, CASE WHEN d.damage IS NULL THEN d.snapshot ELSE '' END AS snapshot,
           d.damage IS NOT NULL OR d.snapshot_sha256 = sha256(d.snapshot) AS is_whole,
           d.snapshot_seq, d.snapshot_writer, d.schema_version, d.damage,
           p.seq AS projected, p.projector_version, r.seq AS revised, r.age AS revision_age
      FROM page_doc d
      LEFT JOIN page_projection p ON p.workspace_id = d.workspace_id AND p.page_id = d.page_id
                                 AND p.generation = d.generation
      LEFT JOIN LATERAL (
           SELECT v.seq, EXTRACT(EPOCH FROM now() - v.created_at)::float8 AS age FROM page_revision v
            WHERE v.workspace_id = d.workspace_id AND v.page_id = d.page_id
              AND v.generation = d.generation
            ORDER BY v.seq DESC LIMIT 1) r ON TRUE
     WHERE d.workspace_id = $1 AND d.page_id = $2";

const LOG: &str = "
    SELECT seq, data, writer FROM page_doc_update
     WHERE workspace_id = $1 AND page_id = $2 AND generation = $3 AND seq > $4
     ORDER BY seq";

impl DocRow {
    /// What is wrong with it, by itself.
    fn fault(&self) -> Result<Option<Damage>, DbError> {
        let newest: i32 = decode(DOC_SCHEMA_VERSION)?;
        Ok(if self.schema_version > newest {
            Some(Damage::Schema)
        } else if self.is_whole {
            None
        } else {
            Some(Damage::Checksum)
        })
    }

    fn settled(&self) -> Result<SettledSoFar, DbError> {
        let is_ours = self.projector_version == Some(PROJECTOR_VERSION);
        let projected = self.projected.filter(|_| is_ours);
        let revised = self.revised.zip(self.revision_age).map(|(at, age)| {
            // The clock may have been set back since.
            let age = Duration::try_from_secs_f64(age).unwrap_or_default();
            Ok::<_, DbError>((seq(at)?, age))
        });
        Ok(SettledSoFar {
            projected: projected.map(seq).transpose()?.unwrap_or(LogSeq::START),
            revised: revised.transpose()?,
        })
    }

    /// How far something was made from the body, which is therefore at least as far. Entries that are missing
    /// at the end show in nothing else.
    fn known_through(&self) -> i64 {
        self.projected.max(self.revised).unwrap_or(0)
    }
}

/// The entries after a snapshot, and the last one of all. `None` if one is missing.
fn whole_log(
    doc: &DocRow,
    rows: Vec<(i64, Vec<u8>, Uuid)>,
) -> Result<Option<(Vec<StoredUpdate>, LogEntry)>, DbError> {
    let (mut last, mut writer) = (doc.snapshot_seq, doc.snapshot_writer);
    let mut log = Vec::with_capacity(rows.len());
    for (seq, data, by) in rows {
        if seq != last + 1 {
            return Ok(None);
        }
        log.push(StoredUpdate::from_log(Bytes::from(data)));
        (last, writer) = (seq, by);
    }
    if last < doc.known_through() {
        return Ok(None);
    }
    Ok(Some((log, entry(last, writer)?)))
}

impl BodyRef {
    async fn read(&self, conn: &mut PgConnection) -> Result<Found, DbError> {
        let doc: Option<DocRow> = sqlx::query_as(DOC)
            .bind(self.workspace.0)
            .bind(self.page.0)
            .fetch_optional(&mut *conn)
            .await?;
        let Some(mut doc) = doc else {
            return self.without_document(conn).await;
        };
        let generation = generation(doc.generation)?;
        let damaged = |damage| DamagedBody { generation, damage };
        if let Some(damage) = &doc.damage {
            return Ok(Found::Known(damaged(Damage::from_column(damage)?)));
        }
        if let Some(damage) = doc.fault()? {
            return Ok(Found::New(damaged(damage)));
        }
        let rows = sqlx::query_as(LOG)
            .bind(self.workspace.0)
            .bind(self.page.0)
            .bind(doc.generation)
            .bind(doc.snapshot_seq)
            .fetch_all(&mut *conn)
            .await;
        let rows = match rows {
            Err(error) if is_corrupted(&error) => return Ok(Found::New(damaged(Damage::Log))),
            rows => rows?,
        };
        let Some((log, last)) = whole_log(&doc, rows)? else {
            return Ok(Found::New(damaged(Damage::Gap)));
        };
        let body = self.at(generation);
        Ok(Found::Whole(Whole {
            settled: doc.settled()?,
            notes: notes::load(conn, &body).await?,
            schema: decode(doc.schema_version)?,
            read: ReadBody {
                body,
                content: StoredBody {
                    snapshot: Some(Bytes::from(std::mem::take(&mut doc.snapshot))),
                    log,
                },
                last,
            },
        }))
    }

    /// Nobody has opened the page before. If something was made of it all the same, its document is lost, and it
    /// must not begin anew as if nothing had ever been there.
    async fn without_document(&self, conn: &mut PgConnection) -> Result<Found, DbError> {
        let made: Option<i32> = sqlx::query_scalar(
            "SELECT max(generation) FROM (
               SELECT generation FROM page_projection WHERE workspace_id = $1 AND page_id = $2
               UNION ALL
               SELECT generation FROM page_revision WHERE workspace_id = $1 AND page_id = $2) AS made",
        )
        .bind(self.workspace.0)
        .bind(self.page.0)
        .fetch_one(conn)
        .await?;
        Ok(match made {
            None => Found::Nothing,
            Some(made) => Found::New(DamagedBody {
                generation: generation(made)?,
                damage: Damage::Gap,
            }),
        })
    }

    async fn page_exists(&self, db: &Db) -> Result<bool, DbError> {
        let found = sqlx::query("SELECT 1 FROM pages WHERE workspace_id = $1 AND id = $2")
            .bind(self.workspace.0)
            .bind(self.page.0)
            .fetch_optional(&db.pool)
            .await?;
        Ok(found.is_some())
    }
}

impl Db {
    /// Reads a page for its room, with the notes of unseen text. Makes the row if the page was never
    /// opened.
    ///
    /// **It waits for a save of this page that is still running**, whoever has started that and whether or
    /// not anybody still waits for its answer. A room that was opened with what was there before would find
    /// out only from its first conflict, and what was typed until then belongs to a document that nobody
    /// has. Whoever opens a page has to see to it that no save of it can begin meanwhile.
    ///
    /// The page's row is locked while all of it is read, so it is what was there at one moment. A snapshot
    /// with another hash, a hole in the log and an unknown schema version are found here and stored as
    /// [`Damage`]. So are entries that are missing at the end, if something was made from them already, and a row
    /// that is missing altogether.
    /// Whether the engine can read the bytes, the caller finds out: see [`Db::mark_damaged`].
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or `writer` is not the newest. [`DbError::Unavailable`] also means that a save
    /// has not ended in time: ask again.
    pub async fn open_body(
        &self,
        writer: &Writer,
        body: &BodyRef,
    ) -> Result<Opened<OpenBody>, DbError> {
        in_time(self.open_body_now(writer, body)).await
    }

    async fn open_body_now(
        &self,
        writer: &Writer,
        body: &BodyRef,
    ) -> Result<Opened<OpenBody>, DbError> {
        // The row is made at most once, and damage of an older document is found at most once.
        for _ in 0..3 {
            match self.find_settled(writer, body).await? {
                Found::Nothing if self.make_row(writer, body).await? => {}
                Found::Nothing => return Ok(Opened::Gone),
                Found::Known(damaged) => return Ok(Opened::Damaged(damaged)),
                Found::New(damaged) => {
                    let page = body.page;
                    tracing::error!(?page, ?damaged, "the body of a page cannot be read");
                    if self.mark_damaged(writer, body, damaged).await? {
                        return Ok(Opened::Damaged(damaged));
                    }
                }
                Found::Whole(whole) => {
                    if whole.schema < DOC_SCHEMA_VERSION {
                        self.raise_schema(writer, body, DOC_SCHEMA_VERSION).await?;
                    }
                    return Ok(Opened::Body(OpenBody {
                        body: whole.read.body,
                        content: whole.read.content,
                        last: whole.read.last,
                        writer: writer.epoch(),
                        settled: whole.settled,
                        notes: whole.notes,
                    }));
                }
            }
        }
        let error = anyhow!("the page got a new document while it was read");
        Err(DbError::Unavailable(error))
    }

    /// Reads what is stored without writing anything: a page that was never opened is empty, and damage
    /// that nobody has seen before is only reported.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn read_body(&self, body: &BodyRef) -> Result<Opened<ReadBody>, DbError> {
        in_time(async {
            Ok(match self.find_body(body).await? {
                Found::Whole(whole) => Opened::Body(whole.read),
                Found::Known(damaged) | Found::New(damaged) => Opened::Damaged(damaged),
                Found::Nothing if body.page_exists(self).await? => Opened::Body(ReadBody {
                    body: body.at(FIRST),
                    content: StoredBody::default(),
                    last: unwritten(body.page),
                }),
                Found::Nothing => Opened::Gone,
            })
        })
        .await
    }

    /// All of it as it was at one moment. It may be read while others write.
    pub(super) async fn find_body(&self, body: &BodyRef) -> Result<Found, DbError> {
        let begin = "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY";
        let tx = self.pool.begin_with(begin).await?;
        self.find_in(tx, body).await
    }

    /// All of it, once nobody is writing it.
    async fn find_settled(&self, writer: &Writer, body: &BodyRef) -> Result<Found, DbError> {
        let tx = self.lock_settled(writer, body).await?;
        self.find_in(tx, body).await
    }

    /// Locks the row of a page against everybody who writes in it, those that nobody waits for any more
    /// included. Whoever waits here has no connection meanwhile.
    async fn lock_settled(
        &self,
        writer: &Writer,
        body: &BodyRef,
    ) -> Result<Transaction<'static, Postgres>, DbError> {
        let began = Instant::now();
        loop {
            // Not `REPEATABLE READ`: that would show what was there before this got the lock.
            let mut tx = begin_with_nothing_typed(&self.pool).await?;
            writer.hold(&mut tx).await?;
            let locked = sqlx::query(
                "SELECT 1 FROM page_doc WHERE workspace_id = $1 AND page_id = $2 FOR SHARE NOWAIT",
            )
            .bind(body.workspace.0)
            .bind(body.page.0)
            .execute(&mut *tx)
            .await;
            match locked {
                Ok(_) => return Ok(tx),
                Err(error) if !is_locked(&error) => return Err(error.into()),
                Err(error) if began.elapsed() >= SAVES_END => {
                    let error = anyhow::Error::from(error);
                    let what = "a page is still being saved, so it cannot be opened yet";
                    return Err(DbError::Unavailable(error.context(what)));
                }
                Err(_) => {}
            }
            drop(tx);
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }

    async fn find_in(
        &self,
        mut tx: Transaction<'static, Postgres>,
        body: &BodyRef,
    ) -> Result<Found, DbError> {
        match body.read(&mut tx).await {
            // Of the row itself, for the log is looked after there.
            Err(error) if error.is_corruption() => {
                drop(tx);
                self.find_corrupted(body).await
            }
            found => {
                // The lock ends here. If this were only dropped, it would end a moment later, and the first save
                // would find the page locked and come back after a pause.
                tx.commit().await?;
                found
            }
        }
    }

    /// Postgres itself cannot read the snapshot any more.
    async fn find_corrupted(&self, body: &BodyRef) -> Result<Found, DbError> {
        let found: Option<i32> = sqlx::query_scalar(
            "SELECT generation FROM page_doc WHERE workspace_id = $1 AND page_id = $2",
        )
        .bind(body.workspace.0)
        .bind(body.page.0)
        .fetch_optional(&self.pool)
        .await?;
        let Some(found) = found else {
            return Ok(Found::Nothing);
        };
        Ok(Found::New(DamagedBody {
            generation: generation(found)?,
            damage: Damage::Checksum,
        }))
    }

    /// Gives a page its first document, which is empty. Two that do this at once make one. `false`: there is
    /// no such page. If the row is lost with the machine of the database before anything was typed, the first save makes
    /// it again: see `Save::lock`.
    async fn make_row(&self, writer: &Writer, body: &BodyRef) -> Result<bool, DbError> {
        let mut tx = begin_with_nothing_typed(&self.body_pool).await?;
        writer.hold(&mut tx).await?;
        // With the lock on the page, one that is being deleted is waited for, and then not found.
        sqlx::query(
            "INSERT INTO page_doc (workspace_id, page_id, snapshot_writer, schema_version)
             SELECT workspace_id, id, $3, $4 FROM pages WHERE workspace_id = $1 AND id = $2
                FOR KEY SHARE
             ON CONFLICT (workspace_id, page_id) DO NOTHING",
        )
        .bind(body.workspace.0)
        .bind(body.page.0)
        .bind(unwritten(body.page).writer.0)
        .bind(decode::<_, i32>(DOC_SCHEMA_VERSION)?)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        body.page_exists(self).await
    }

    /// From now on people may type what only this version of the schema has, and an older server must not take
    /// it for something that it knows.
    async fn raise_schema(&self, writer: &Writer, body: &BodyRef, to: u32) -> Result<(), DbError> {
        let mut tx = begin_with_nothing_typed(&self.body_pool).await?;
        writer.hold(&mut tx).await?;
        sqlx::query(
            "UPDATE page_doc SET schema_version = $3
              WHERE workspace_id = $1 AND page_id = $2 AND schema_version < $3",
        )
        .bind(body.workspace.0)
        .bind(body.page.0)
        .bind(decode::<_, i32>(to)?)
        .execute(&mut *tx)
        .await?;
        Ok(tx.commit().await?)
    }

    /// Whose a client id is. `None` if nothing was ever stored under it.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn client_owner(
        &self,
        body: &BodyRef,
        generation: Generation,
        client: ClientId,
    ) -> Result<Option<UserId>, DbError> {
        let owner = sqlx::query_scalar(
            "SELECT user_id FROM page_doc_client
              WHERE workspace_id = $1 AND page_id = $2 AND generation = $3 AND client_id = $4",
        )
        .bind(body.workspace.0)
        .bind(body.page.0)
        .bind(generation_column(generation)?)
        .bind(decode::<_, i64>(client.get())?);
        let owner: Option<_> = statement(owner.fetch_optional(&self.pool)).await?;
        Ok(owner.map(UserId))
    }
}

#[cfg(test)]
mod tests {
    use anyhow::Result;
    use zettel_test_support::TestDb;
    use zettel_test_support::fixtures::{BodyWorld, PageWorld, World};

    use super::*;
    use crate::body::{Fenced, start};

    async fn world() -> Result<(TestDb, World, PageWorld)> {
        let test_db = TestDb::new().await?;
        let world = World::create(&test_db).await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        BodyWorld::create(&test_db, &world.a, &pages).await?;
        Ok((test_db, world, pages))
    }

    fn is_fenced<T>(result: &Result<T, DbError>) -> bool {
        matches!(result, Err(error) if error.is_caused_by::<Fenced>())
    }

    /// Opening writes as well: the first row of a page, and the schema that it is edited under.
    #[tokio::test]
    async fn a_server_that_was_replaced_writes_nothing_when_it_opens_a_page() -> Result<()> {
        let (test_db, world, pages) = world().await?;
        let started = start(&test_db.url()).await?;
        let (db, writer) = (&started.db, &started.writer);
        test_db
            .run("UPDATE server_writer SET epoch = uuidv7()", &[])
            .await?;
        let body = |page| BodyRef {
            workspace: world.a.id,
            page,
        };
        let (new, old) = (body(pages.restricted), body(pages.child));
        assert!(is_fenced(&db.make_row(writer, &new).await));
        assert!(is_fenced(&db.raise_schema(writer, &old, 9).await));
        assert!(is_fenced(&db.open_body(writer, &old).await));
        let written = "SELECT 1 FROM page_doc WHERE page_id = $1::uuid OR schema_version = 9";
        let page = pages.restricted.0.to_string();
        assert_eq!(test_db.run(written, &[&page]).await?, 0);
        db.close().await;
        test_db.close().await
    }

    /// Neither do those who open pages keep others' text from being saved, nor do saves keep them waiting.
    #[tokio::test]
    async fn pages_are_read_on_other_connections_than_they_are_saved_on() -> Result<()> {
        let (test_db, world, pages) = world().await?;
        let started = start(&test_db.url()).await?;
        let (db, writer) = (&started.db, &started.writer);
        let body = BodyRef {
            workspace: world.a.id,
            page: pages.child,
        };
        let size = db.body_pool.options().get_max_connections();
        let all = (0..size).map(|_| db.body_pool.acquire());
        let all = futures_util::future::try_join_all(all).await?;
        assert!(matches!(db.read_body(&body).await?, Opened::Body(_)));
        assert!(matches!(
            db.open_body(writer, &body).await?,
            Opened::Body(_)
        ));
        drop(all);
        let size = db.pool.options().get_max_connections();
        let all = (0..size).map(|_| db.pool.acquire());
        let all = futures_util::future::try_join_all(all).await?;
        assert!(db.save_bodies(writer, &[]).await?.is_empty());
        drop(all);
        db.close().await;
        test_db.close().await
    }

    /// An older server that comes after this one must not take what was typed under a new schema for damage
    /// of its own making, nor delete what it does not know.
    #[tokio::test]
    async fn a_page_that_is_edited_under_a_new_schema_says_so() -> Result<()> {
        let (test_db, world, pages) = world().await?;
        let started = start(&test_db.url()).await?;
        let (db, writer) = (&started.db, &started.writer);
        let body = BodyRef {
            workspace: world.a.id,
            page: pages.child,
        };
        db.raise_schema(writer, &body, DOC_SCHEMA_VERSION + 1)
            .await?;
        db.raise_schema(writer, &body, DOC_SCHEMA_VERSION).await?;
        let opened = db.open_body(writer, &body).await?;
        assert!(
            matches!(&opened, Opened::Damaged(found) if found.damage == Damage::Schema),
            "{opened:?}"
        );
        db.close().await;
        test_db.close().await
    }
}
