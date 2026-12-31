//! What a server does with a page, and how that can end.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, ensure};
use zettel_api::VersionCause;
use zettel_collab::{Batch, LogSeq, SaveResult, StartOverReason};
use zettel_db::body::{
    BodyRef, NewBody, NewRevision, NewSnapshot, PageContent, Projection, ReadBody, Restart,
    SaveError, Within,
};
use zettel_doc::blocks::seed;
use zettel_doc::engine::{ClientId, DocEngine as _};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::paragraph;
use zettel_test_support::open_page::{lines, load};

use super::Server;
use crate::body::support::{end, whole};

/// How a save ended for one page. `None`: another server writes now.
pub(super) type Ended = (Arc<Batch>, Option<SaveResult>);

/// Saves these together. The caller waits no longer than `patience`, and knows nothing then.
pub(super) async fn save(
    server: &Server,
    batches: Vec<Arc<Batch>>,
    patience: Option<Duration>,
) -> Vec<Ended> {
    let started = &server.started;
    let saving = started.db.save_bodies(&started.writer, &batches);
    let limit = patience.unwrap_or(Duration::from_secs(60));
    let all = |result| vec![result; batches.len()];
    let results = match tokio::time::timeout(limit, saving).await {
        Err(_gave_up) => all(Some(SaveResult::Unclear)),
        Ok(Ok(outcomes)) => outcomes
            .iter()
            .map(|outcome| Some(outcome.result()))
            .collect(),
        Ok(Err(SaveError::Fenced)) => all(None),
        Ok(Err(SaveError::Failed(_))) => all(Some(SaveResult::Failed)),
        Ok(Err(SaveError::Unclear(_))) => all(Some(SaveResult::Unclear)),
    };
    batches.into_iter().zip(results).collect()
}

/// Whether the rows of this batch are gone because a snapshot has them, or some are. Then nobody can see any more
/// that they were stored. That takes a week in which nobody hears of the save, and here it is only said to have
/// passed. If the page has got a new document since, nobody can tell, and only the words say whether all is well.
pub(super) async fn was_cleaned(test_db: &TestDb, batch: &Batch) -> Result<bool> {
    let sql = "SELECT 'yes' FROM page_doc d
                WHERE d.page_id = $1::uuid AND (d.generation > $2::int OR d.snapshot_seq >= $3::bigint
                  AND (SELECT count(*) FROM page_doc_update u
                        WHERE u.page_id = d.page_id AND u.generation = d.generation
                          AND u.seq >= $3::bigint AND u.seq < $3::bigint + $4::bigint) < $4::bigint)";
    let body = batch.body();
    let values = [
        body.page.0.to_string(),
        body.generation.get().to_string(),
        batch.first().get().to_string(),
        batch.rows().count().to_string(),
    ];
    let values: Vec<_> = values.iter().map(String::as_str).collect();
    Ok(!test_db.texts(sql, &values).await?.is_empty())
}

/// Work in the background.
#[derive(Debug, Clone, Copy)]
pub(super) enum Work {
    Snapshot,
    StartOver,
    Project,
    /// Some entries are a week old from now on.
    Age,
    Clean,
}

impl Work {
    pub(super) const PAGES: [Self; 3] = [Self::Snapshot, Self::StartOver, Self::Project];

    /// What comes of it. `pause` passes between reading the page and writing what was made of it.
    pub(super) async fn run(
        self,
        server: &Server,
        test_db: &TestDb,
        (body, pause): (BodyRef, Duration),
    ) -> Result<&'static str> {
        match self {
            Self::Snapshot => snapshot(server, body, pause).await,
            Self::StartOver => start_over(server, body, pause).await,
            Self::Project => project(server, body, pause).await,
            Self::Age => {
                let age = "UPDATE page_doc_update SET created_at = created_at - interval '8 days'
                            WHERE random() < 0.7 AND created_at > now() - interval '7 days'";
                test_db.run(age, &[]).await?;
                Ok("aged")
            }
            Self::Clean => {
                let started = &server.started;
                let cleaned = started.db.clean_log(&started.writer).await?;
                Ok(if cleaned > 0 {
                    "cleaned"
                } else {
                    "nothing to clean"
                })
            }
        }
    }
}

async fn read(server: &Server, body: BodyRef, pause: Duration) -> Result<ReadBody> {
    let read = whole(server.started.db.read_body(&body).await?)?;
    tokio::time::sleep(pause).await;
    Ok(read)
}

fn content(read: &ReadBody) -> Result<PageContent> {
    let lines = lines(&read.content)?;
    let blocks = lines.iter().map(|line| paragraph(line)).collect();
    Ok(PageContent::new(blocks))
}

async fn snapshot(server: &Server, body: BodyRef, pause: Duration) -> Result<&'static str> {
    let read = read(server, body, pause).await?;
    let rows = u32::try_from(read.content.log.len())?;
    let new = NewSnapshot {
        generation: read.body.generation,
        replaces: LogSeq::new(read.last.seq.get() - rows),
        through: read.last,
        snapshot: load(&read.content, ClientId::random())?.encode_snapshot()?,
    };
    let started = &server.started;
    let is_stored = started
        .db
        .store_snapshot(&started.writer, &body, &new)
        .await?;
    Ok(if is_stored { "snapshot" } else { "no snapshot" })
}

async fn start_over(server: &Server, body: BodyRef, pause: Duration) -> Result<&'static str> {
    let read = read(server, body, pause).await?;
    let content = content(&read)?;
    let new = NewBody {
        snapshot: seed(content.blocks())?,
        content,
    };
    let restart = Restart {
        reason: StartOverReason::ManyClients,
        from: end(&read),
    };
    let started = &server.started;
    let over = started.db.start_over(&started.writer, &body, restart, &new);
    Ok(match over.await? {
        Some(_) => "started over",
        None => "not started over",
    })
}

async fn project(server: &Server, body: BodyRef, pause: Duration) -> Result<&'static str> {
    let read = read(server, body, pause).await?;
    let (db, writer) = (&server.started.db, &server.started.writer);
    let (at, content) = (end(&read), content(&read)?);
    let revision = NewRevision {
        at,
        cause: VersionCause::Auto,
        content: content.clone(),
    };
    db.capture_revision(writer, &body, &revision).await?;
    let projection = Projection { at, content };
    db.store_projection(writer, &body, &projection).await?;
    let Some(plain) = db
        .projected_body(&body, usize::MAX)
        .await?
        .and_then(Within::whole)
    else {
        return Ok("projected");
    };
    // Whatever is said to be the newest version has the text of that.
    let now = whole(db.read_body(&body).await?)?;
    if plain.at == end(&now).into() {
        let text = PageContent::new(plain.blocks().await?);
        let text: Vec<_> = text.text().to_stored().lines().collect();
        ensure!(text == lines(&now.content)?, "{WRONG} {text:?}");
    }
    Ok("projected")
}

const WRONG: &str = "a projection has another text than its version:";

/// Whether this is no failure of the moment.
pub(super) fn is_a_fault(error: &anyhow::Error) -> bool {
    error.to_string().starts_with(WRONG)
}
