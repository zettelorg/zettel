//! The parser gets the same from the database as from memory.

use std::io::Cursor;
use std::time::Duration;

use anyhow::{Context as _, Result};
use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};
use tokio::task::spawn_blocking;
use tokio::time::{sleep, timeout};
use zettel_db::Db;
use zettel_db::body::start;
use zettel_db::imports::{ImportJob, ImportStage};
use zettel_import::{ConvertedNote, Export};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Imports, World};
use zettel_test_support::trilium::{TriliumNote, everything, export};

use super::*;
use crate::imports::archive::limits;

/// Longer than any machine takes to give a connection back.
const LONG: Duration = Duration::from_secs(10);

/// These bytes as the archive of an import.
async fn stored(test_db: &TestDb, bytes: &[u8]) -> Result<(Db, ImportJob)> {
    let world = World::create(test_db).await?;
    let imports = Imports::new(test_db, &world.a);
    imports.ready(&world.a.member, "notes.zip").await?;
    let started = start(&test_db.url()).await?;
    started.db.close().await;
    test_db.run("DELETE FROM blob_chunks", &[]).await?;
    for (number, chunk) in bytes.chunks(CHUNK_BYTES).enumerate() {
        let put = "INSERT INTO blob_chunks (workspace_id, blob_id, seq, data)
                   SELECT workspace_id, id, $1::int, decode($2, 'hex') FROM blobs WHERE state = 'archive'";
        let hex: String = chunk.iter().map(|byte| format!("{byte:02x}")).collect();
        test_db.run(put, &[&number.to_string(), &hex]).await?;
    }
    let ready = "UPDATE imports SET status = 'analysing', report = NULL";
    test_db.run(ready, &[]).await?;
    let size =
        "UPDATE blobs SET size_bytes = $1::bigint, charged_bytes = storage_charge($1::bigint)";
    test_db.run(size, &[&bytes.len().to_string()]).await?;
    // Through the pool of the test, which can be asked about its connections.
    let db = Db::from_pool(test_db.pool().clone());
    let job = db.claim_import(&started.writer).await?;
    Ok((db, job.context("no import")?))
}

fn reader_until(job: &ImportJob, stop: CancellationToken) -> (ArchiveReader, Trouble) {
    let ImportStage::Listing { archive, .. } = &job.stage else {
        panic!("{job:?}");
    };
    ArchiveReader::new(archive.blob.clone(), archive.bytes, stop)
}

fn reader(job: &ImportJob) -> (ArchiveReader, Trouble) {
    reader_until(job, CancellationToken::new())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reading_here_and_there_gives_what_was_stored() -> Result<()> {
    let test_db = TestDb::new().await?;
    // More chunks than are kept, and the last one is not full.
    let bytes: Vec<u8> = (0..700_000_u32).flat_map(u32::to_le_bytes).collect();
    let (_, job) = stored(&test_db, &bytes).await?;
    let (mut reader, trouble) = reader(&job);
    spawn_blocking(move || {
        let size = bytes.len() as u64;
        let mut runner = TestRunner::new(Config::with_cases(200));
        let place = (0..size + 10, 0..600_000_usize);
        let checked = std::cell::RefCell::new((&mut reader, Cursor::new(&bytes)));
        let compared = runner.run(&place, |(at, length)| {
            let (reader, memory) = &mut *checked.borrow_mut();
            let (mut ours, mut theirs) = (Vec::new(), Vec::new());
            reader.seek(SeekFrom::Start(at)).unwrap();
            memory.set_position(at);
            reader
                .by_ref()
                .take(length as u64)
                .read_to_end(&mut ours)
                .unwrap();
            memory.take(length as u64).read_to_end(&mut theirs).unwrap();
            prop_assert!(ours == theirs, "{length} from {at}");
            Ok(())
        });
        compared.unwrap();
        assert!(reader.chunks.len() <= KEPT);
        assert_eq!(reader.seek(SeekFrom::End(-1)).unwrap(), size - 1);
        assert_eq!(reader.seek(SeekFrom::Current(-1)).unwrap(), size - 2);
        assert!(reader.seek(SeekFrom::End(-1 - size.cast_signed())).is_err());
    })
    .await?;
    assert!(trouble.take().is_none());
    test_db.close().await
}

/// Everything that is in the notes of an export.
fn contents(source: impl Read + Seek, between: impl Fn()) -> Result<Vec<Option<ConvertedNote>>> {
    let mut export = Export::open(source, &limits(256 << 20, 64 << 20))?;
    let ids = export.tree().notes().iter().map(|note| note.id.clone());
    let ids: Vec<_> = ids.collect();
    let contents = ids.iter().map(|id| {
        between();
        match export.skip_reason(id) {
            Some(_reason) => Ok(None),
            None => Ok(Some(export.convert(id)?)),
        }
    });
    contents.collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_is_read_is_the_same_and_holds_no_connection() -> Result<()> {
    let test_db = TestDb::new().await?;
    let bytes = everything()?;
    let (_, job) = stored(&test_db, &bytes).await?;
    let (reader, _) = reader(&job);
    let pool = test_db.pool().clone();
    let ours = spawn_blocking(move || {
        // One that was let go gets back into the pool by a task of its own, a moment later.
        let all_are_back = async || {
            while usize::try_from(pool.size()).unwrap() != pool.num_idle() {
                sleep(Duration::from_millis(1)).await;
            }
        };
        contents(reader, || {
            let back = Handle::current().block_on(timeout(LONG, all_are_back()));
            back.expect("a connection is held while a note is parsed");
        })
    });
    let ours = ours.await??;
    assert_eq!(ours, contents(Cursor::new(bytes), || {})?);
    test_db.close().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_the_database_has_lost_is_no_damage_of_the_archive() -> Result<()> {
    let test_db = TestDb::new().await?;
    let long = format!("<p>{}</p>", "x".repeat(CHUNK_BYTES));
    let note = TriliumNote::text("a00000000000", "A", &long);
    let bytes = export(&[note])?;
    let (_, job) = stored(&test_db, &bytes).await?;
    let (reader, trouble) = reader(&job);
    test_db
        .run("DELETE FROM blob_chunks WHERE seq = 0", &[])
        .await?;
    let read = spawn_blocking(move || contents(reader, || {})).await?;
    let taken = trouble.take();
    assert!(
        matches!(taken, Some(Broken::Database(_))),
        "{read:?} {taken:?}"
    );
    test_db.close().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_server_that_stops_reads_no_further() -> Result<()> {
    let test_db = TestDb::new().await?;
    let (_, job) = stored(&test_db, &everything()?).await?;
    let stop = CancellationToken::new();
    let (reader, trouble) = reader_until(&job, stop.clone());
    stop.cancel();
    let read = spawn_blocking(move || contents(reader, || {})).await?;
    assert!(read.is_err());
    assert!(matches!(trouble.take(), Some(Broken::Stopping)));
    test_db.close().await
}
