//! The steps of an import one by one, each of them counted, and what an import has of the memory of the server.

use std::convert::Infallible;

use anyhow::{Context as _, Result};
use futures_util::stream;
use zettel_api::{FileName, Import, ImportStatus, ImportWarning, StartImport, UnlinkedChoice};
use zettel_db::body::{ServerLock, Started};
use zettel_db::files::CHUNK_BYTES;
use zettel_db::{ClientInfo, Scope, SecretHash, SessionSecret};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PageWorld, World};
use zettel_test_support::trilium::{TriliumNote, export};

use super::*;
use crate::Memory;
use crate::collab::{Collab, WriterDb};
use crate::files::Findings;

#[path = "turns_tests.rs"]
mod turns;

const MIB: usize = 1 << 20;

/// A server with an import, and nobody who does anything for it but the test.
struct Rig {
    test_db: TestDb,
    world: World,
    pages: PageWorld,
    collab: Collab,
    worker: Worker,
    between: Between,
    _lock: ServerLock,
}

/// What the test lets the worker have.
#[derive(Clone, Copy)]
struct Setting {
    memory: Memory,
    most_refused: u32,
    longest_step: Duration,
}

impl Default for Setting {
    fn default() -> Self {
        Self {
            memory: Memory::from_mib(1024),
            most_refused: u32::MAX,
            longest_step: LONGEST_STEP,
        }
    }
}

impl Rig {
    async fn new(setting: Setting) -> Result<Self> {
        let test_db = TestDb::new().await?;
        let world = World::create(&test_db).await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        let Started { db, lock, writer } = zettel_db::body::start(&test_db.url()).await?;
        let store = WriterDb::new(db.clone(), writer.clone());
        let collab = Collab::new(store, Cpu::default(), setting.memory);
        let worker = Worker {
            db,
            writer,
            purse: Purse::with_patience(collab.clone(), setting.most_refused),
            longest_step: setting.longest_step,
            cpu: Cpu::default(),
            stop: CancellationToken::new(),
        };
        Ok(Self {
            test_db,
            world,
            pages,
            collab,
            worker,
            between: Between::default(),
            _lock: lock,
        })
    }

    async fn scope(&self, who: &Actor) -> Result<Scope> {
        let secret = SessionSecret::parse(&who.session_token).context("no secret")?;
        let secret = SecretHash::of(&secret);
        let caller = self
            .worker
            .db
            .principal_by_session(&secret, ClientInfo::default());
        let caller = caller.await?.context("not signed in")?.into();
        Ok(self.worker.db.enter(&caller, self.world.a.id).await?)
    }

    async fn upload(&self, zip: &[u8]) -> Result<ImportId> {
        let scope = self.scope(&self.world.a.member).await?;
        self.upload_as(&scope, zip).await
    }

    async fn upload_as(&self, scope: &Scope, zip: &[u8]) -> Result<ImportId> {
        let db = &self.worker.db;
        let name = FileName::try_from("notes.zip".to_owned())?;
        let upload = db.begin_import(scope, &name, zip.len() as u64).await?;
        let mut findings = Findings::default();
        let pieces: Vec<_> = zip
            .chunks(CHUNK_BYTES)
            .map(bytes::Bytes::copy_from_slice)
            .collect();
        for piece in &pieces {
            findings.add(piece);
        }
        let blob = upload.blob();
        let pieces = pieces.into_iter().map(Ok::<_, Infallible>);
        blob.store().put(blob, stream::iter(pieces)).await?;
        let import = db.finish_import_upload(scope, upload, findings.stored());
        Ok(import.await?.id)
    }

    async fn import(&self, id: ImportId) -> Result<Import> {
        let scope = self.scope(&self.world.a.member).await?;
        Ok(self.worker.db.import(&scope, id).await?)
    }

    async fn turn(&mut self) -> Next {
        self.worker.turn(&mut self.between).await
    }

    /// Gives it turns until the report is there, and starts it.
    async fn started(&mut self, zip: &[u8]) -> Result<ImportId> {
        let id = self.upload(zip).await?;
        while matches!(self.import(id).await?.status, ImportStatus::Analysing) {
            assert_eq!(self.turn().await, Next::Look);
        }
        self.start(id).await?;
        Ok(id)
    }

    async fn start(&self, id: ImportId) -> Result<()> {
        let scope = self.scope(&self.world.a.member).await?;
        let start = StartImport {
            parent: self.pages.team.top(),
            tags: Vec::new(),
            unlinked_attachments: UnlinkedChoice::Leave,
        };
        self.worker.db.start_import(&scope, id, &start).await?;
        Ok(())
    }

    /// Gives it turns until it is over, and says what became of its notes.
    async fn outcome(&mut self, id: ImportId) -> Result<zettel_api::ImportOutcome> {
        let mut status = self.import(id).await?.status;
        for _ in 0..100 {
            if !matches!(status, ImportStatus::Running { .. }) {
                break;
            }
            let _next = self.turn().await;
            status = self.import(id).await?.status;
        }
        let ImportStatus::Done { outcome, .. } = status else {
            anyhow::bail!("{status:?}");
        };
        Ok(outcome)
    }

    /// Gives it turns until all links between the pages that are there are stored.
    async fn settle_links(&mut self) -> Result<()> {
        let due = "SELECT id::text FROM imports WHERE links_due > 0";
        while !self.test_db.texts(due, &[]).await?.is_empty() {
            assert_eq!(self.turn().await, Next::Look);
        }
        Ok(())
    }

    async fn done(&self, id: ImportId) -> Result<u32> {
        let status = self.import(id).await?.status;
        let ImportStatus::Running { done, .. } = status else {
            anyhow::bail!("{status:?}");
        };
        Ok(done)
    }

    /// So much of what an import takes its memory from, for somebody else, if nobody has it.
    async fn others(&self, bytes: usize) -> Option<crate::collab::ForContent> {
        let whose = (self.world.a.id, zettel_api::UserId(uuid::Uuid::nil()));
        let now = Duration::ZERO;
        self.collab.claim_for_content(whose, bytes, now).await
    }

    fn all(&self) -> usize {
        self.collab.room_for_content().map_or(0, |room| room.all)
    }

    async fn end(self) -> Result<()> {
        self.collab.stop().await;
        self.worker.db.close().await;
        self.test_db.close().await
    }
}

fn notes(count: usize) -> Vec<TriliumNote> {
    let notes = (0..count).map(|number| {
        let id = format!("note{number:08}");
        TriliumNote::text(&id, &format!("Note {number}"), "<p>Hello.</p>")
    });
    notes.collect()
}

/// 25 notes at a time, and nothing is held between two steps that others may need.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn each_turn_is_one_step_and_gives_its_memory_back() -> Result<()> {
    let mut rig = Rig::new(Setting::default()).await?;
    let all = rig.all();
    let id = rig.upload(&export(&notes(60))?).await?;
    let mut turns = 0;
    while matches!(rig.import(id).await?.status, ImportStatus::Analysing) {
        rig.turn().await;
        turns += 1;
        assert!(rig.others(all).await.is_some(), "after turn {turns}");
    }
    // The list, the notes, and then the report.
    assert_eq!(turns, 3);
    rig.start(id).await?;
    let mut done = Vec::new();
    while let ImportStatus::Running { done: count, .. } = rig.import(id).await?.status {
        done.push(count);
        rig.turn().await;
        assert!(rig.others(all).await.is_some(), "after {done:?}");
    }
    assert_eq!(done, [0, 25, 50, 60]);
    rig.end().await
}

/// Somebody opens a large page while an import is between two of its steps.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_import_lets_go_of_everything_when_others_need_the_memory() -> Result<()> {
    let mut rig = Rig::new(Setting::default()).await?;
    let id = rig.started(&export(&notes(60))?).await?;
    rig.turn().await;
    assert!(rig.between.kept.is_some());
    let theirs = rig.others(rig.all()).await.context("it is not free")?;
    for _ in 0..3 {
        assert_eq!(rig.turn().await, Next::Look);
        assert!(
            rig.between.kept.is_none() && rig.between.turn.is_none(),
            "others wait for it"
        );
        assert_eq!(rig.done(id).await?, 25);
    }
    drop(theirs);
    rig.turn().await;
    assert_eq!(rig.done(id).await?, 50);
    rig.end().await
}

/// It is asked for all that there is only to open the export: nobody else has a page open for as long as an import takes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_import_that_took_all_the_memory_to_open_goes_on_beside_others() -> Result<()> {
    let mut rig = Rig::new(Setting::default()).await?;
    let id = rig.started(&export(&notes(80))?).await?;
    let all = rig.all();
    let memo = rig.between.memos.entry(id).or_default();
    memo.open_with_all();
    // And one of the first notes takes so much, too.
    memo.ask_for(all);
    rig.between.kept = None;
    rig.turn().await;
    assert_eq!(rig.done(id).await?, 25);
    let _theirs = rig.others(rig.all() / 2).await.context("it is not free")?;
    for done in [50, 75] {
        rig.turn().await;
        assert!(rig.between.kept.is_some(), "it was closed");
        assert_eq!(rig.done(id).await?, done);
    }
    rig.end().await
}

/// Others have some of the memory all the time. After it was refused so often, an import waits in the queue, holding
/// nothing: what it asks for here is all that there is, so it would wait for itself otherwise.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn after_many_refusals_an_import_waits_in_the_queue_for_one_step() -> Result<()> {
    let setting = Setting {
        memory: Memory::from_mib(256),
        most_refused: 8,
        ..Setting::default()
    };
    let mut rig = Rig::new(setting).await?;
    let id = rig.started(&export(&notes(80))?).await?;
    rig.turn().await;
    let memo = rig.between.memos.get_mut(&id).context("no memo")?;
    memo.ask_for(rig.collab.room_for_content().context("no room")?.all);
    // As if another import had had a turn.
    rig.between.kept = None;
    let theirs = rig.others(10 * MIB).await.context("it is not free")?;
    // Four times in each turn.
    for _ in 0..2 {
        assert_eq!(rig.turn().await, Next::Look);
    }
    assert_eq!(rig.done(id).await?, 25);
    {
        let (worker, between) = (&rig.worker, &mut rig.between);
        let turn = worker.turn(between);
        tokio::pin!(turn);
        // It does not come back any more, as it did after being refused.
        let waiting = tokio::time::timeout(Duration::from_secs(3), &mut turn).await;
        assert!(waiting.is_err(), "it does not wait: {waiting:?}");
        drop(theirs);
        assert_eq!(turn.await, Next::Look);
    }
    assert_eq!(rig.done(id).await?, 50);
    // One step only. The next time it is refused again, and is back at once.
    rig.between.kept = None;
    let memo = rig.between.memos.get_mut(&id).context("no memo")?;
    memo.ask_for(rig.collab.room_for_content().context("no room")?.all);
    let theirs = rig.others(10 * MIB).await.context("it is not free")?;
    for _ in 0..2 {
        // The first time it lets go of what is open, and then it has to ask anew.
        let turn = tokio::time::timeout(Duration::from_secs(20), rig.turn()).await;
        assert_eq!(turn.context("it waits in the queue again")?, Next::Look);
    }
    assert_eq!(rig.done(id).await?, 50);
    drop(theirs);
    assert_eq!(rig.outcome(id).await?.imported, 80);
    rig.end().await
}

/// It has a page of its own on a server with more memory, and is a file on one with less.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_note_gets_more_memory_until_there_is_no_more() -> Result<()> {
    let long = TriliumNote::text("long00000000", "Long", &"<p>x</p>".repeat(45_000));
    let zip = export(&[long, TriliumNote::text("short0000000", "Short", "<p>x</p>")])?;
    for (mib, failed) in [(256, 1), (2048, 0)] {
        let setting = Setting {
            memory: Memory::from_mib(mib),
            ..Setting::default()
        };
        let mut rig = Rig::new(setting).await?;
        let id = rig.started(&zip).await?;
        let outcome = rig.outcome(id).await?;
        assert_eq!(
            (outcome.imported, outcome.failed),
            (2 - failed, failed),
            "{mib}"
        );
        let too_large = outcome.warnings.iter();
        let too_large = too_large.filter(|it| it.warning == ImportWarning::PageTooLarge);
        assert_eq!(too_large.map(|it| it.count).sum::<u32>(), failed);
        rig.end().await?;
    }
    Ok(())
}

/// What an export takes when it is open is asked for as well, so it may not be more than there is.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_open_export_takes_no_more_than_the_server_has() -> Result<()> {
    for mib in [256, 1024, 8192] {
        let setting = Setting {
            memory: Memory::from_mib(mib),
            ..Setting::default()
        };
        let rig = Rig::new(setting).await?;
        let most = rig.worker.purse.most_held();
        assert!(most < rig.all() && most > rig.all() / 8, "{mib}: {most}");
        rig.end().await?;
    }
    Ok(())
}

/// The worst note takes some minutes. What takes half an hour will never end.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_analysis_that_gets_nowhere_is_given_up() -> Result<()> {
    let setting = Setting {
        longest_step: Duration::ZERO,
        ..Setting::default()
    };
    let mut rig = Rig::new(setting).await?;
    let id = rig.upload(&export(&notes(1))?).await?;
    // Somebody else has the processor, so that nothing can be done in no time.
    let (go_on, wait) = std::sync::mpsc::sync_channel::<()>(1);
    let (begin, begun) = tokio::sync::oneshot::channel::<()>();
    let cpu = rig.worker.cpu.clone();
    let mut busy = tokio::task::JoinSet::new();
    busy.spawn(async move {
        let wait = move || begin.send(()).is_ok() && wait.recv().is_ok();
        cpu.run(Lane::Bulk, wait).await
    });
    begun.await?;
    rig.turn().await;
    go_on.send(())?;
    assert!(busy.join_next().await.context("nothing ran")???);
    let status = rig.import(id).await?.status;
    let is_too_large = matches!(
        status,
        ImportStatus::Failed {
            problem: ImportProblem::TooLarge,
            ..
        }
    );
    assert!(is_too_large, "{status:?}");
    rig.end().await
}

/// While its pages are made nobody would use the result any more, so they stop. That is no reason to store the note as
/// one that no page can hold.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_note_that_a_server_gave_up_when_it_stopped_is_not_one_that_is_too_long() -> Result<()> {
    let mut all = notes(25);
    all.push(TriliumNote::text(
        "long00000000",
        "Long",
        &"<p>x</p>".repeat(7_000),
    ));
    let mut rig = Rig::new(Setting::default()).await?;
    let id = rig.started(&export(&all)?).await?;
    rig.turn().await;
    let kept = rig.between.kept.as_ref().context("nothing is open")?;
    kept.end.cancel();
    rig.turn().await;
    assert_eq!(rig.done(id).await?, 25);
    let outcome = rig.outcome(id).await?;
    assert_eq!((outcome.imported, outcome.failed), (26, 0));
    rig.end().await
}

/// The text of a note is read from the archive, and the connection breaks. Neither the note nor the server is at fault.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_text_that_cannot_be_read_now_is_read_again() -> Result<()> {
    // Nothing that can be packed well, so that each step has to read more of the archive.
    let words = |number: u64| -> String {
        let mut state = number + 1;
        let words = (0..4_000).map(|_| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            format!("{state:016x} ")
        });
        words.collect()
    };
    let notes = (0..75).map(|number| {
        let html = format!("<p>{}</p>", words(number));
        TriliumNote::text(&format!("note{number:08}"), "Note", &html)
    });
    let zip = export(&notes.collect::<Vec<_>>())?;
    let mut rig = Rig::new(Setting::default()).await?;
    let id = rig.started(&zip).await?;
    rig.turn().await;
    assert!(rig.between.kept.is_some());
    // Nobody gets at the bytes until whoever reads there is cut off.
    let cut = "DO $$ DECLARE reader INT; BEGIN
           LOCK TABLE blob_chunks IN ACCESS EXCLUSIVE MODE;
           PERFORM pg_notify('locked', '');
           FOR moment IN 1..2000 LOOP
             PERFORM pg_sleep(0.005), pg_stat_clear_snapshot();
             SELECT pid INTO reader FROM pg_stat_activity
              WHERE datname = current_database() AND wait_event_type = 'Lock'
                AND query LIKE '%SELECT%FROM blob_chunks%';
             EXIT WHEN reader IS NOT NULL;
           END LOOP;
           IF reader IS NULL THEN RAISE 'nobody reads'; END IF;
           PERFORM pg_terminate_backend(reader);
         END $$";
    let is_locked = "SELECT count(*)::text FROM pg_locks l JOIN pg_class c ON c.oid = l.relation
                      WHERE c.relname = 'blob_chunks' AND l.mode = 'AccessExclusiveLock' AND l.granted";
    let cutting = async {
        rig.test_db.run(cut, &[]).await?;
        anyhow::Ok(())
    };
    let turning = async {
        while rig.test_db.texts(is_locked, &[]).await?.first() != Some(&Some("1".to_owned())) {
            tokio::task::yield_now().await;
        }
        anyhow::Ok(rig.worker.turn(&mut rig.between).await)
    };
    let ((), next) = tokio::try_join!(cutting, turning)?;
    assert_eq!(next, Next::Wait);
    assert_eq!(rig.done(id).await?, 25);
    let outcome = rig.outcome(id).await?;
    assert_eq!((outcome.imported, outcome.failed), (75, 0));
    assert!(outcome.warnings.is_empty(), "{outcome:?}");
    rig.end().await
}

/// A collection can come in several exports. The second one says where a note of the first one is by its id alone.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_link_to_a_note_of_an_earlier_import_leads_to_its_page() -> Result<()> {
    let mut rig = Rig::new(Setting::default()).await?;
    let first = TriliumNote::text("first0000000", "First", "<p>x</p>");
    let id = rig.started(&export(&[first])?).await?;
    rig.outcome(id).await?;
    let link = "<p><a href=\"#root/x/first0000000\">see</a></p>";
    let second = TriliumNote::text("second000000", "Second", link);
    let id = rig.started(&export(&[second])?).await?;
    let outcome = rig.outcome(id).await?;
    assert!(outcome.warnings.is_empty(), "{outcome:?}");
    let links = "SELECT s.title || ' to ' || t.title FROM page_link l
                   JOIN pages s ON s.id = l.source_page_id JOIN pages t ON t.id = l.target_page_id";
    let links = rig.test_db.texts(links, &[]).await?;
    assert_eq!(links, [Some("Second to First".to_owned())]);
    rig.end().await
}

/// Postgres takes a workspace for empty until it counts again by itself, and then the tree takes seconds to open.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn after_a_thousand_pages_postgres_knows_that_there_are_many() -> Result<()> {
    let mut rig = Rig::new(Setting::default()).await?;
    let known = "SELECT (reltuples > 25)::text FROM pg_class WHERE oid = 'pages'::regclass";
    rig.test_db
        .run("ALTER TABLE pages SET (autovacuum_enabled = off)", &[])
        .await?;
    let id = rig.started(&export(&notes(75))?).await?;
    rig.turn().await;
    let memo = rig.between.memos.get_mut(&id).context("no memo")?;
    memo.count_from(960);
    for expected in ["false", "true"] {
        rig.turn().await;
        let known = rig.test_db.texts(known, &[]).await?;
        assert_eq!(known, [Some(expected.to_owned())]);
    }
    rig.end().await
}

/// Every end at every batch, and then the same export again: no text names a page that never comes, and none is there
/// twice.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wherever_it_is_stopped_no_link_leads_to_nothing_in_the_end() -> Result<()> {
    let count = 60;
    let linked = |number: usize| {
        let to = |other: usize| format!("<a href=\"#root/note{other:08}\">{other}</a>");
        let html = format!("<p>{} {}</p>", to((number + 1) % count), to(count - 1));
        TriliumNote::text(&format!("note{number:08}"), "Note", &html)
    };
    let zip = export(&(0..count).map(linked).collect::<Vec<_>>())?;
    let dead = "SELECT DISTINCT it #>> '{}' FROM page_projection p, jsonb_path_query(p.blocks, '$.**.href') AS it
                 WHERE NOT EXISTS (SELECT 1 FROM pages g WHERE g.id::text = split_part(it #>> '{}', 'page/', 2))";
    let without_row = "SELECT DISTINCT p.page_id::text || (it #>> '{}')
                         FROM page_projection p, jsonb_path_query(p.blocks, '$.**.href') AS it
                         JOIN pages g ON g.id::text = split_part(it #>> '{}', 'page/', 2)
                        WHERE NOT EXISTS (SELECT 1 FROM page_link l
                                           WHERE l.source_page_id = p.page_id AND l.target_page_id = g.id)";
    // Stopped after so many turns, and the next one as well.
    for (first, second) in [(0, 1), (1, 0), (1, 1), (2, 2), (3, 1)] {
        let mut rig = Rig::new(Setting::default()).await?;
        for turns in [first, second] {
            let id = rig.started(&zip).await?;
            for _ in 0..turns {
                rig.turn().await;
            }
            let scope = rig.scope(&rig.world.a.member).await?;
            rig.worker.db.cancel_import(&scope, id).await?;
            rig.settle_links().await?;
            let missing = rig.test_db.texts(without_row, &[]).await?;
            assert!(missing.is_empty(), "{first} and {second}: {missing:?}");
        }
        let id = rig.started(&zip).await?;
        let outcome = rig.outcome(id).await?;
        assert_eq!(outcome.imported + outcome.existing, 60);
        rig.settle_links().await?;
        for sql in [dead, without_row] {
            let found = rig.test_db.texts(sql, &[]).await?;
            assert!(found.is_empty(), "{first} and {second}: {found:?}");
        }
        let pages = "SELECT count(*)::text FROM pages WHERE title = 'Note'";
        assert_eq!(
            rig.test_db.texts(pages, &[]).await?,
            [Some("60".to_owned())]
        );
        rig.end().await?;
    }
    Ok(())
}
