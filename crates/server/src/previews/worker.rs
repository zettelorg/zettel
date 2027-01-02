//! Fetching what people have asked for, a few at a time.
//!
//! What waits is in the database, so it can be left at any moment: the next server goes on with it. Nothing here holds
//! a connection to the database while another site takes its time, and nobody who writes waits for any of it.
//!
//! **Whoever asked learns only whether it worked.** Why not would tell how the network of this server answers: that a
//! name exists there, or that a machine does. So would the time that it takes. The fetcher has every address that
//! comes to nothing take the same time (`zettel_fetch::STEP_TIME`), wherever it stands: the link, where a site
//! sends on to, the picture. On top of that nothing that failed is told before [`TOLD_AFTER`], which also covers
//! what is not fetched at all.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use futures_util::stream;
use tokio::sync::Semaphore;
use tokio::task::{JoinSet, spawn_blocking};
use tokio::time::{Instant, sleep, sleep_until, timeout};
use tokio_util::sync::CancellationToken;
use url::Url;
use zettel_api::{PreviewDescription, PreviewHost, PreviewTitle};
use zettel_db::files::{CHUNK_BYTES, Incoming, PutError, Stored};
use zettel_db::previews::{BusyWith, FoundPreview, LedTo, PreviewCost, PreviewJob, PreviewOutcome};
use zettel_db::{Db, DbError, in_time};
use zettel_doc::media::MediaType;
use zettel_fetch::{Described, Failure, Fetcher, Meter, Page, STEP_TIME};

use crate::AppState;
use crate::files::Findings;

/// How many run at once. Each may hold a page or a picture in memory, some megabytes.
const IN_ALL: usize = 6;
const FOR_A_WORKSPACE: usize = 3;
const FOR_A_PERSON: usize = 2;

/// How long a failure is kept back, from the start on. Longer than the fetcher takes for an address that comes to
/// nothing, whatever that time is.
const TOLD_AFTER: Duration = STEP_TIME.saturating_add(Duration::from_secs(2));

/// How often to look whether there is something to do. Mostly somebody says so.
const LOOK_AGAIN: Duration = Duration::from_secs(10);

/// How long to wait for a database that is gone.
const TRY_AGAIN: Duration = Duration::from_secs(1);

/// What there is to show, before it is stored.
#[derive(Debug)]
struct Found {
    host: PreviewHost,
    title: Option<PreviewTitle>,
    description: Option<PreviewDescription>,
    picture: Option<(Incoming, Stored)>,
}

/// What came of one job.
#[derive(Debug)]
struct Fetched {
    found: Result<Found, Failure>,
    /// Why there is no picture although the page names one.
    no_picture: Option<Failure>,
}

impl From<Failure> for Fetched {
    fn from(failure: Failure) -> Self {
        Self {
            found: Err(failure),
            no_picture: None,
        }
    }
}

impl Fetched {
    fn failure(&self) -> Option<Failure> {
        self.found.as_ref().err().copied().or(self.no_picture)
    }
}

/// What every job needs.
#[derive(Debug)]
struct Worker {
    db: Db,
    fetcher: Option<Fetcher>,
    /// One page is read at a time.
    reading: Semaphore,
}

/// Fetches previews until `stop` is cancelled. One server runs this once. Where they are turned off, it only ends what
/// was asked for before.
pub async fn run_previews(state: AppState, stop: CancellationToken) {
    let worker = Worker {
        db: state.db().clone(),
        fetcher: state.fetcher().cloned(),
        reading: Semaphore::new(1),
    };
    // `None`: it was stopped, the only way out. What runs is dropped with it.
    let _: Option<()> = stop.run_until_cancelled(Arc::new(worker).run()).await;
}

/// For whom so many run that there is no room for one more.
fn busy_with(running: &[PreviewJob]) -> BusyWith {
    let of =
        |is_same: &dyn Fn(&PreviewJob) -> bool| running.iter().filter(|it| is_same(it)).count();
    let full_people = running.iter().map(PreviewJob::asked_by);
    let full_people = full_people.filter(|it| of(&|job| job.asked_by() == *it) >= FOR_A_PERSON);
    let full = running.iter().map(PreviewJob::workspace_id);
    let full = full.filter(|it| of(&|job| job.workspace_id() == *it) >= FOR_A_WORKSPACE);
    BusyWith {
        previews: running.iter().map(PreviewJob::id).collect(),
        people: full_people.collect(),
        workspaces: full.collect(),
    }
}

impl Worker {
    async fn run(self: Arc<Self>) {
        let mut running: Vec<PreviewJob> = Vec::new();
        let mut tasks = JoinSet::new();
        loop {
            while running.len() < IN_ALL {
                let busy = busy_with(&running);
                match in_time(self.db.claim_preview(&busy)).await {
                    Ok(Some(job)) => {
                        running.push(job.clone());
                        let worker = Arc::clone(&self);
                        tasks.spawn(async move { worker.work_on(job).await });
                    }
                    Ok(None) => break,
                    Err(error) => {
                        tracing::warn!(?error, "cannot look for previews to fetch");
                        sleep(TRY_AGAIN).await;
                        break;
                    }
                }
            }
            tokio::select! {
                Some(done) = tasks.join_next_with_id() => match done {
                    Ok((_, id)) => running.retain(|job| job.id() != id),
                    Err(panic) => {
                        // Nobody knows which one it was. The others end, and those that are left are claimed again.
                        tracing::error!(?panic, "fetching a preview failed");
                        tasks.shutdown().await;
                        running.clear();
                    }
                },
                // Only to look sooner: whether it was told or not says nothing.
                _ = timeout(LOOK_AGAIN, self.db.previews_due()) => {}
            }
        }
    }

    /// Returns which one it was.
    async fn work_on(&self, job: PreviewJob) -> zettel_api::LinkPreviewId {
        if let Err(error) = self.try_work_on(&job).await {
            // It waits still, and is claimed again.
            tracing::warn!(?error, "cannot store a preview");
            self.give_back(&job, &error).await;
            sleep(TRY_AGAIN).await;
        }
        job.id()
    }

    /// A start that ended because the database was gone says nothing about the link, and is not one of the few
    /// that a link has. Until the database has heard so, nobody claims this one again: it is still among those
    /// that run.
    async fn give_back(&self, job: &PreviewJob, error: &DbError) {
        match error {
            DbError::Unavailable(_) | DbError::OutcomeUnknown(_) => {}
            // Something about this one. It may be what stops the server each time.
            DbError::Constraint { .. }
            | DbError::Refused(_)
            | DbError::RefusedNamed { .. }
            | DbError::Internal(_) => return,
        }
        while in_time(self.db.give_back_preview(job)).await.is_err() {
            sleep(TRY_AGAIN).await;
        }
    }

    async fn try_work_on(&self, job: &PreviewJob) -> Result<(), DbError> {
        let (began, meter) = (Instant::now(), Meter::default());
        let fetched = match &self.fetcher {
            Some(fetcher) if in_time(self.db.may_fetch_preview(job)).await? => {
                self.fetch(fetcher, job, &meter).await?
            }
            Some(_) | None => Failure::NotAllowed.into(),
        };
        let failure = fetched.failure();
        if failure.is_some() {
            sleep_until(began + TOLD_AFTER).await;
        }
        let led = if failure == Some(Failure::NotAllowed) {
            LedTo::NotAllowed
        } else {
            LedTo::Allowed
        };
        let cost = PreviewCost {
            bytes: meter.bytes(),
            led,
        };
        let outcome = match &fetched.found {
            Ok(found) => PreviewOutcome::Found(FoundPreview {
                host: &found.host,
                title: found.title.as_ref(),
                description: found.description.as_ref(),
                picture: found.picture.as_ref().map(|(to, stored)| (to, stored)),
            }),
            Err(_) => PreviewOutcome::Failed,
        };
        let finishing = in_time(self.db.finish_preview(job, outcome, cost));
        finishing.await?;
        // Whoever reads the log is not to read what people link to.
        tracing::info!(
            workspace = %job.workspace_id().0,
            user = %job.asked_by().0,
            bytes = cost.bytes,
            is_found = fetched.found.is_ok(),
            failure = failure.map(tracing::field::display),
            "fetched the preview of a link"
        );
        if failure == Some(Failure::OwnAddressUnknown) {
            // Nothing about the link or who asked: an admin has to look at the machine.
            tracing::warn!(
                "this machine could not say which address it would connect from, so nothing was fetched"
            );
        }
        Ok(())
    }

    async fn fetch(
        &self,
        fetcher: &Fetcher,
        job: &PreviewJob,
        meter: &Meter,
    ) -> Result<Fetched, DbError> {
        // The one place that makes an address to go to of a link. What is no address to a browser is none here.
        let Ok(address) = Url::parse(job.href.as_str()) else {
            return Ok(Failure::Unsuitable.into());
        };
        let page = match fetcher.page(address, meter).await {
            Ok(page) => page,
            Err(failure) => return Ok(failure.into()),
        };
        let Some((mut found, picture)) = self.read(page).await else {
            return Ok(Failure::NotThere.into());
        };
        let mut no_picture = None;
        if let Some(address) = picture {
            match self.picture(fetcher, job, address, meter).await? {
                Ok(picture) => found.picture = picture,
                Err(failure) => no_picture = Some(failure),
            }
        }
        Ok(Fetched {
            found: Ok(found),
            no_picture,
        })
    }

    /// What a page says about itself, cleaned and cut, and the address of its picture. `None` if there is nothing to
    /// show.
    async fn read(&self, page: Page) -> Option<(Found, Option<Url>)> {
        let _turn = self.reading.acquire().await.ok()?;
        let read = spawn_blocking(move || page.describe().and_then(cleaned)).await;
        read.unwrap_or_else(|panic| {
            tracing::error!(?panic, "reading a page for its preview failed");
            None
        })
    }

    /// Fetches the picture and stores its bytes. `Ok(None)` if the workspace has no room for it.
    async fn picture(
        &self,
        fetcher: &Fetcher,
        job: &PreviewJob,
        address: Url,
        meter: &Meter,
    ) -> Result<Result<Option<(Incoming, Stored)>, Failure>, DbError> {
        let bytes = match fetcher.picture(address, meter).await {
            Ok(bytes) => bytes,
            Err(failure) => return Ok(Err(failure)),
        };
        let pieces: Vec<Bytes> = pieces(bytes);
        let stored = {
            let pieces = pieces.clone();
            spawn_blocking(move || {
                let mut findings = Findings::default();
                pieces.iter().for_each(|piece| findings.add(piece));
                findings.stored()
            })
        };
        let stored = stored
            .await
            .map_err(|panic| DbError::Internal(panic.into()))?;
        if !is_picture(stored.media) {
            return Ok(Err(Failure::NotThere));
        }
        let room = in_time(self.db.take_picture_room(job, stored.size));
        let Some(incoming) = room.await? else {
            return Ok(Ok(None));
        };
        let blob = incoming.blob();
        let pieces = stream::iter(pieces.into_iter().map(Ok::<_, Infallible>));
        match blob.store().put(blob, pieces).await {
            Ok(()) => Ok(Ok(Some((incoming, stored)))),
            Err(PutError::Source(never)) => match never {},
            Err(PutError::Store(error)) => Err(error),
        }
    }
}

/// The bytes in the pieces that they are stored in.
fn pieces(mut bytes: Bytes) -> Vec<Bytes> {
    let mut pieces = Vec::new();
    while !bytes.is_empty() {
        pieces.push(bytes.split_to(CHUNK_BYTES.min(bytes.len())));
    }
    pieces
}

/// What a browser shows as a picture and nothing else. An SVG is a document, whose scripts and links are only kept in
/// by how it is served.
fn is_picture(media: MediaType) -> bool {
    match media {
        MediaType::Png | MediaType::Jpeg | MediaType::Gif | MediaType::WebP | MediaType::Avif => {
            true
        }
        MediaType::Bmp
        | MediaType::Svg
        | MediaType::Mp4
        | MediaType::QuickTime
        | MediaType::M4a
        | MediaType::WebM
        | MediaType::Mp3
        | MediaType::Ogg
        | MediaType::Wav
        | MediaType::Flac
        | MediaType::Pdf
        | MediaType::Zip
        | MediaType::Unknown => false,
    }
}

/// What a site says becomes the types that only cleaned and cut text has, and whose server it was is the host of
/// the address that answered. Nothing else of it is kept. A host that is none, which no name that can be looked up
/// is, has nothing to show.
fn cleaned(said: Described) -> Option<(Found, Option<Url>)> {
    let title = said.title.as_deref().and_then(PreviewTitle::of);
    let description = said.description.as_deref().and_then(PreviewDescription::of);
    if title.is_none() && description.is_none() {
        return None;
    }
    let found = Found {
        host: PreviewHost::of(&said.host)?,
        title,
        description,
        picture: None,
    };
    Some((found, said.picture))
}
