//! Saves whose connection breaks, goes silent or is refused, at every step. What was typed is stored once
//! in the end, and nobody was told "Saved" before.

use std::pin::pin;

use anyhow::{Context as _, Result, bail};
use tokio::time::{Instant, timeout};
use zettel_api::PageId;
use zettel_collab::OpenBody;
use zettel_test_support::fixtures::{PageWorld, World};
use zettel_test_support::open_page::{OpenPage, lines};
use zettel_test_support::{Proxy, Seen, TestDb, until, until_seen};

use super::*;
use crate::body::{BodyRef, Opened, Started, start};
use crate::write::tests::{Trigger, on_commit};

/// A server behind a network that a test can break, and two pages on which something was typed.
struct Typed {
    test_db: TestDb,
    proxy: Proxy,
    started: Started,
    bodies: [BodyRef; 2],
    open: Box<[OpenPage; 2]>,
    batches: [Arc<Batch>; 2],
}

async fn typed() -> Result<Typed> {
    let test_db = TestDb::new().await?;
    let world = World::create(&test_db).await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let proxy = Proxy::start(&test_db).await?;
    let started = start(&proxy.url()).await?;
    let body = |page: PageId| BodyRef {
        workspace: world.a.id,
        page,
    };
    let bodies = [body(pages.root), body(pages.child)];
    let mut open = Vec::new();
    for body in &bodies {
        let opened = started.db.open_body(&started.writer, body).await?;
        let Opened::Body(opened) = opened else {
            bail!("not whole: {opened:?}");
        };
        let mut page = OpenPage::new(opened)?;
        let mut tab = page.join(world.a.member.id, 11)?;
        page.type_line(&mut tab, "What was typed")?;
        open.push((page.batch().context("nothing to save")?, page));
    }
    let [(one, a), (two, b)] = <[_; 2]>::try_from(open).ok().context("two pages")?;
    Ok(Typed {
        test_db,
        proxy,
        started,
        bodies,
        open: Box::new([a, b]),
        batches: [one, two],
    })
}

impl Typed {
    async fn save(&self, batches: &[Arc<Batch>]) -> Result<Vec<SaveResult>, SaveError> {
        let Started { db, writer, .. } = &self.started;
        let outcomes = db.save_bodies(writer, batches).await?;
        Ok(outcomes.iter().map(BatchOutcome::result).collect())
    }

    /// As the saver does, for as long as Postgres has not given up the first attempt.
    async fn save_until_it_is(&self, batch: &Arc<Batch>) -> Result<()> {
        until_seen("it is saved", async || {
            match self.save(std::slice::from_ref(batch)).await {
                Ok(saved) if saved == [SaveResult::Saved] => Ok(Seen::Yes(())),
                Ok(saved) => {
                    assert_eq!(saved, [SaveResult::Locked]);
                    Ok(Seen::NotYet(format!("{saved:?}")))
                }
                Err(error) => {
                    assert!(!matches!(error, SaveError::Fenced), "{error:?}");
                    Ok(Seen::NotYet(format!("{error:?}")))
                }
            }
        })
        .await
    }

    /// Makes `COMMIT` do something when a row was added to a log.
    async fn at_commit(&self, what: Trigger) -> Result<()> {
        on_commit(&self.test_db, what).await?;
        self.sql(
            "CREATE CONSTRAINT TRIGGER at_commit AFTER INSERT ON page_doc_update
             DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION on_commit()",
        )
        .await
    }

    /// The `COMMIT` of a save of this page does not end before [`Typed::unstick`].
    async fn stick(&self, body: BodyRef) -> Result<()> {
        self.test_db.shut_door().await?;
        self.sql("CREATE TABLE stuck (page_id UUID)").await?;
        self.sql(
            "CREATE FUNCTION wait() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN
                  IF EXISTS (SELECT 1 FROM stuck WHERE page_id = NEW.page_id) THEN
                      PERFORM wait_at_door();
                  END IF;
                  RETURN NULL;
                END $$",
        )
        .await?;
        self.sql(
            "CREATE CONSTRAINT TRIGGER at_commit AFTER INSERT ON page_doc_update
             DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION wait()",
        )
        .await?;
        sqlx::query("INSERT INTO stuck VALUES ($1)")
            .bind(body.page.0)
            .execute(self.test_db.pool())
            .await?;
        Ok(())
    }

    async fn unstick(&self) -> Result<()> {
        self.test_db.open_door().await
    }

    async fn open(&self, body: BodyRef) -> Result<Opened<OpenBody>, DbError> {
        let Started { db, writer, .. } = &self.started;
        db.open_body(writer, &body).await
    }

    async fn sql(&self, sql: &'static str) -> Result<()> {
        self.test_db.run(sql, &[]).await?;
        Ok(())
    }

    async fn rows(&self) -> Result<i64> {
        let rows = sqlx::query_scalar("SELECT count(*) FROM page_doc_update");
        Ok(rows.fetch_one(self.test_db.pool()).await?)
    }

    /// Waits until a `COMMIT` runs, and does something with its session.
    async fn during_commit(&self, sql: &'static str) -> Result<()> {
        until("a COMMIT is under way", async || {
            Ok(self.test_db.run(sql, &[]).await? > 0)
        })
        .await
    }

    /// The pages are whole, and each has what was typed once.
    async fn end(self) -> Result<()> {
        assert_eq!(self.rows().await?, 2);
        for body in &self.bodies {
            let Opened::Body(read) = self.started.db.read_body(body).await? else {
                bail!("not whole");
            };
            assert_eq!(lines(&read.content)?, ["What was typed"]);
        }
        self.started.db.close().await;
        self.test_db.close().await
    }
}

#[tokio::test]
async fn a_backend_that_dies_in_a_commit_has_stored_nothing_and_nobody_knows() -> Result<()> {
    let typed = typed().await?;
    typed.at_commit(Trigger::Held).await?;
    let (saved, killed) = tokio::join!(
        typed.save(&typed.batches),
        typed.during_commit(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity
              WHERE datname = current_database() AND query = 'COMMIT' AND state = 'active'"
        ),
    );
    killed?;
    assert!(matches!(saved, Err(SaveError::Unclear(_))), "{saved:?}");
    typed.unstick().await?;
    typed
        .sql("DROP TRIGGER at_commit ON page_doc_update")
        .await?;
    assert_eq!(typed.rows().await?, 0);
    for batch in &typed.batches {
        typed.save_until_it_is(batch).await?;
    }
    typed.end().await
}

/// The network breaks in the middle of a `COMMIT`, which Postgres does not notice.
#[tokio::test]
async fn an_answer_that_was_lost_is_found_by_sending_the_same_again() -> Result<()> {
    let mut typed = typed().await?;
    typed.at_commit(Trigger::Held).await?;
    let (saved, seen) = tokio::join!(typed.save(&typed.batches), async {
        typed.test_db.until_at_door(1).await?;
        typed.proxy.cut();
        anyhow::Ok(())
    });
    seen?;
    assert!(matches!(saved, Err(SaveError::Unclear(_))), "{saved:?}");
    // It is still being stored, so whether it will be is not known. That holds up nobody else.
    let [one, two] = typed.batches.clone();
    assert_eq!(
        typed.save(std::slice::from_ref(&one)).await?,
        [SaveResult::Locked]
    );
    typed.test_db.open_door().await?;
    for batch in [&one, &two] {
        typed.save_until_it_is(batch).await?;
    }
    typed.open[0].ended(one.ended(SaveResult::Saved));
    assert!(typed.open[0].is_saved());
    typed.end().await
}

#[tokio::test]
async fn a_commit_that_never_answers_is_given_up() -> Result<()> {
    let typed = typed().await?;
    typed.at_commit(Trigger::Held).await?;
    let began = Instant::now();
    let (saved, seen) = tokio::join!(typed.save(&typed.batches), async {
        typed.test_db.until_at_door(1).await?;
        typed.proxy.silence();
        anyhow::Ok(())
    });
    seen?;
    assert!(matches!(saved, Err(SaveError::Unclear(_))), "{saved:?}");
    assert!(began.elapsed() >= COMMIT_LIMIT);
    typed.test_db.open_door().await?;
    for batch in &typed.batches {
        typed.save_until_it_is(batch).await?;
    }
    typed.end().await
}

/// Nothing was sent to be committed, so it is known that nothing is stored.
#[tokio::test]
async fn a_connection_that_is_silent_before_the_commit_has_stored_nothing() -> Result<()> {
    let typed = typed().await?;
    typed.test_db.shut_door().await?;
    typed
        .sql(
            "CREATE FUNCTION wait() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN PERFORM wait_at_door(); RETURN NEW; END $$",
        )
        .await?;
    typed
        .sql(
            "CREATE TRIGGER slow BEFORE INSERT ON page_doc_update
             FOR EACH ROW EXECUTE FUNCTION wait()",
        )
        .await?;
    let (saved, seen) = tokio::join!(typed.save(&typed.batches), async {
        typed.test_db.until_at_door(1).await?;
        typed.proxy.silence();
        anyhow::Ok(())
    });
    seen?;
    assert!(matches!(saved, Err(SaveError::Failed(_))), "{saved:?}");
    typed.test_db.open_door().await?;
    // Waits for the transaction that was held, which ends with its connection.
    typed.sql("DROP TRIGGER slow ON page_doc_update").await?;
    assert_eq!(typed.rows().await?, 0);
    for batch in &typed.batches {
        typed.save_until_it_is(batch).await?;
    }
    typed.end().await
}

/// Postgres says so, in an `INSERT` or only at the `COMMIT`. Nothing is stored, and that is certain.
#[tokio::test]
async fn a_full_disk_stores_nothing_and_says_so() -> Result<()> {
    let typed = typed().await?;
    typed
        .sql(
            "CREATE FUNCTION full_disk() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN RAISE EXCEPTION 'No space left on device' USING ERRCODE = 'disk_full'; END $$",
        )
        .await?;
    for (make, name) in [
        (
            "CREATE TRIGGER full_disk BEFORE INSERT ON page_doc_update
             FOR EACH ROW EXECUTE FUNCTION full_disk()",
            "DROP TRIGGER full_disk ON page_doc_update",
        ),
        (
            "CREATE CONSTRAINT TRIGGER full_disk AFTER INSERT ON page_doc_update
             DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION full_disk()",
            "DROP TRIGGER full_disk ON page_doc_update",
        ),
    ] {
        typed.sql(make).await?;
        let saved = typed.save(&typed.batches).await;
        assert!(matches!(saved, Err(SaveError::Failed(_))), "{saved:?}");
        assert_eq!(typed.rows().await?, 0);
        typed.sql(name).await?;
    }
    assert_eq!(typed.save(&typed.batches).await?, [SaveResult::Saved; 2]);
    typed.end().await
}

/// Postgres cannot tell whether the record of the commit got there, and starts again. It may be there.
#[tokio::test]
async fn an_error_of_the_disk_in_a_commit_leaves_it_open() -> Result<()> {
    let typed = typed().await?;
    typed.at_commit(Trigger::DiskError).await?;
    let saved = typed.save(&typed.batches).await;
    assert!(matches!(saved, Err(SaveError::Unclear(_))), "{saved:?}");
    typed
        .sql("DROP TRIGGER at_commit ON page_doc_update")
        .await?;
    for batch in &typed.batches {
        typed.save_until_it_is(batch).await?;
    }
    typed.end().await
}

/// Neither other pages nor the next try of this one wait for a commit that is stuck.
#[tokio::test]
async fn a_commit_that_is_stuck_holds_up_nobody() -> Result<()> {
    let typed = typed().await?;
    typed.stick(typed.bodies[0]).await?;
    let [one, two] = &typed.batches;
    let both = async {
        typed.test_db.until_at_door(1).await?;
        let saved = typed.save(&typed.batches).await?;
        typed.unstick().await?;
        anyhow::Ok(saved)
    };
    let (stuck, both) = tokio::join!(typed.save(std::slice::from_ref(one)), both);
    // The first save has ended because of what came after the second, unless its time was over.
    assert_eq!(both?, [SaveResult::Locked, SaveResult::Saved]);
    match stuck {
        Ok(saved) => assert_eq!(saved, [SaveResult::Saved]),
        Err(error) => assert!(matches!(error, SaveError::Unclear(_)), "{error:?}"),
    }
    typed.save_until_it_is(one).await?;
    typed.save_until_it_is(two).await?;
    typed.end().await
}

/// Whoever opens the page again while its last save is still under way would build on what is no longer so.
/// The other page opens meanwhile.
#[tokio::test]
async fn a_page_is_not_read_past_a_save_that_is_running() -> Result<()> {
    let typed = typed().await?;
    let [stuck, other] = typed.bodies;
    typed.stick(stuck).await?;
    let first = std::slice::from_ref(&typed.batches[0]);
    let again = async {
        typed.test_db.until_at_door(1).await?;
        assert!(matches!(typed.open(other).await?, Opened::Body(_)));
        let mut opening = pin!(typed.open(stuck));
        let early = timeout(Duration::from_millis(300), &mut opening).await;
        assert!(early.is_err(), "it did not wait: {early:?}");
        typed.unstick().await?;
        anyhow::Ok(opening.await?)
    };
    let (saved, opened) = tokio::join!(typed.save(first), again);
    let Opened::Body(opened) = opened? else {
        bail!("not whole");
    };
    assert_eq!(lines(&opened.content)?, ["What was typed"]);
    assert_eq!(saved?, [SaveResult::Saved]);
    typed.save_until_it_is(&typed.batches[1]).await?;
    typed.end().await
}

/// If it takes too long, the answer is to ask again, and never what was there before. Whoever waits has no
/// connection meanwhile.
#[tokio::test]
async fn waiting_for_a_save_ends_and_says_to_ask_again() -> Result<()> {
    let typed = typed().await?;
    let [stuck, _] = typed.bodies;
    typed.stick(stuck).await?;
    let first = std::slice::from_ref(&typed.batches[0]);
    let again = async {
        typed.test_db.until_at_door(1).await?;
        let opening = async {
            let all = (0..40).map(|_| typed.open(stuck));
            (futures_util::future::join_all(all).await, Instant::now())
        };
        let used = async { typed.started.db.ping().await.map(|()| Instant::now()) };
        let ((opened, ended), used) = tokio::join!(opening, used);
        assert!(used? < ended, "whoever waits has kept the connections");
        typed.unstick().await?;
        anyhow::Ok(opened)
    };
    let (_, opened) = tokio::join!(typed.save(first), again);
    for opened in opened? {
        let Err(DbError::Unavailable(why)) = opened else {
            panic!("{opened:?}");
        };
        assert!(why.to_string().contains("still being saved"), "{why:?}");
    }
    for batch in &typed.batches {
        typed.save_until_it_is(batch).await?;
    }
    typed.end().await
}

/// Whoever types is told "Saved" by the answer. If Postgres gave up waiting for its copies after some time, it would
/// answer with the text on one machine alone.
#[tokio::test]
async fn a_save_has_postgres_wait_for_its_commit_as_long_as_it_takes() -> Result<()> {
    let typed = typed().await?;
    for sql in [
        "CREATE TABLE seen (statement_timeout TEXT)",
        "CREATE FUNCTION see() RETURNS trigger LANGUAGE plpgsql AS
         $$ BEGIN INSERT INTO seen VALUES (current_setting('statement_timeout')); RETURN NULL; END $$",
        "CREATE CONSTRAINT TRIGGER at_commit AFTER INSERT ON page_doc_update
         DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION see()",
    ] {
        typed.sql(sql).await?;
    }
    let [batch, _] = &typed.batches;
    let saved = typed.save(std::slice::from_ref(batch)).await?;
    assert_eq!(saved, [SaveResult::Saved]);
    let seen = "SELECT DISTINCT statement_timeout FROM seen";
    let seen = typed.test_db.texts(seen, &[]).await?;
    assert_eq!(seen, [Some("0".to_owned())]);
    typed.end().await
}

/// A network that was silent for a while leaves every connection of the pool dead, and nobody was told.
#[tokio::test]
async fn a_save_finds_out_soon_that_a_connection_is_dead_and_takes_another() -> Result<()> {
    let typed = typed().await?;
    let pool = &typed.started.db.body_pool;
    let all = futures_util::future::try_join_all((0..4).map(|_| pool.acquire()));
    drop(all.await?);
    until("the pool has all four back", async || {
        Ok(pool.num_idle() >= 4)
    })
    .await?;
    typed.proxy.silence();
    assert_eq!(typed.save(&typed.batches).await?, [SaveResult::Saved; 2]);
    typed.end().await
}

#[test]
fn a_room_waits_longer_for_a_save_than_a_save_takes() {
    let limits = Duration::from_secs(10 + 10);
    assert!(limits < zettel_collab::Policy::default().save_lost);
}
