//! Making pages out of the notes of an import.

use std::collections::{BTreeSet, HashMap, HashSet};

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{
    FileId, FileName, Icon, ImportItemFilter, ImportOutcome, ImportWarning, ItemOrdinal, OtherName,
    PageId, PageTitle, TagId, WarningCount,
};

use super::properties::{Told, Waiting, put_properties, weight};
use super::{ImportJob, ImportStage, ImportedProperties, PageTimes, Progress};
use crate::body::{FirstBody, Writer, seed_bodies};
use crate::codec::{decode, uuids};
use crate::comments::{ImportedThread, put_imported_threads};
use crate::files::{Incoming, NewFile, Purpose, Stored, put_on_pages};
use crate::inbox::Begins;
use crate::steps::{in_time, statement};
use crate::tags::put_tags;
use crate::tree::{FoundPages, ImportedPlace, Landed, insert_imported};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError};

/// The tables that an import fills, each counted by a statement.
const COUNTS: [&str; 14] = [
    "ANALYZE pages",
    "ANALYZE access_lists",
    "ANALYZE databases",
    "ANALYZE properties",
    "ANALYZE property_options",
    "ANALYZE database_columns",
    "ANALYZE database_views",
    "ANALYZE property_values",
    "ANALYZE page_link",
    "ANALYZE page_projection",
    "ANALYZE files",
    "ANALYZE blobs",
    "ANALYZE comment_threads",
    "ANALYZE comments",
];

/// A note with everything that its page gets.
#[derive(Debug)]
pub struct ImportedPage {
    pub ordinal: ItemOrdinal,
    /// The pages that it goes below, the nearest first and the root page of the import last. If somebody has
    /// taken one of them away, it goes in the next.
    pub above: Vec<PageId>,
    pub text: PageText,
    /// Pages of their own right below it, if it is too much for one, or below the root page if it is a database.
    pub goes_on: Vec<PageText>,
    pub tags: Vec<TagId>,
    /// Of its own page.
    pub properties: ImportedProperties,
    pub outcome: PageOutcome,
    pub warnings: Vec<WarningCount>,
}

/// One page, and what is on it.
#[derive(Debug)]
pub struct PageText {
    pub page: PageId,
    pub title: PageTitle,
    pub icon: Option<Icon>,
    pub other_names: Vec<OtherName>,
    /// `None` if the program does not say: it is made now then.
    pub times: Option<PageTimes>,
    pub body: FirstBody,
    /// The pages that the body names.
    pub links: Vec<PageId>,
    pub files: Vec<ImportedFile>,
    /// What was said about it, oldest first. Those about words have their marks in the body.
    pub threads: Vec<ImportedThread>,
}

impl ImportedPage {
    fn texts(&self) -> impl Iterator<Item = &PageText> {
        std::iter::once(&self.text).chain(&self.goes_on)
    }

    /// Where its pages go: first its own, and then those that go on from it.
    fn places(&self) -> impl Iterator<Item = ImportedPlace<'_>> {
        let own = std::iter::once((&self.text, self.above.as_slice()));
        // What is right below a database is a row. So what goes on from its text is at the end of all that is imported.
        let below = match self.properties.database {
            Some(_) => self.above.get(self.above.len().saturating_sub(1)..),
            None => Some(std::slice::from_ref(&self.text.page)),
        };
        let below = below.unwrap_or_default();
        let all = own.chain(self.goes_on.iter().map(move |text| (text, below)));
        all.map(|(text, above)| ImportedPlace {
            id: text.page,
            title: &text.title,
            icon: text.icon.as_ref(),
            other_names: &text.other_names,
            times: text.times,
            above,
        })
    }
}

/// A file whose bytes are stored already.
#[derive(Debug)]
pub struct ImportedFile {
    /// As the body of the page names it.
    pub id: FileId,
    pub name: FileName,
    pub incoming: Incoming,
    pub stored: Stored,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageOutcome {
    Imported,
    /// Its content could not become a page.
    Failed,
}

impl PageOutcome {
    fn state(self) -> ImportItemFilter {
        match self {
            Self::Imported => ImportItemFilter::Imported,
            Self::Failed => ImportItemFilter::Failed,
        }
    }
}

/// Those of `pages` that are still to be made, after another try whose answer was lost.
async fn still_pending<'a>(
    tx: &mut WorkspaceTx,
    job: &ImportJob,
    pages: &'a [ImportedPage],
) -> Result<Vec<&'a ImportedPage>, DbError> {
    let ordinals: Vec<i32> = pages
        .iter()
        .map(|page| decode(page.ordinal.0))
        .collect::<Result<_, _>>()?;
    let pending: Vec<i32> = sqlx::query_scalar(
        "SELECT ordinal FROM import_items
          WHERE workspace_id = $1 AND import_id = $2 AND ordinal = ANY($3) AND state = 'pending'",
    )
    .bind(job.workspace.0)
    .bind(job.import.0)
    .bind(&ordinals)
    .fetch_all(tx.conn())
    .await?;
    let pending: HashSet<i32> = pending.into_iter().collect();
    let pages = pages.iter().zip(ordinals);
    let pages = pages.filter(|(_, ordinal)| pending.contains(ordinal));
    Ok(pages.map(|(page, _)| page).collect())
}

/// Which of the pages above these were there before the import.
async fn found_pages(
    tx: &mut WorkspaceTx,
    job: &ImportJob,
    places: &[ImportedPlace<'_>],
) -> Result<FoundPages, DbError> {
    let above: BTreeSet<PageId> = places.iter().flat_map(|it| it.above).copied().collect();
    let above: Vec<PageId> = above.into_iter().collect();
    let all: Vec<Uuid> = sqlx::query_scalar(
        "SELECT page_id FROM import_items
          WHERE workspace_id = $1 AND import_id = $2 AND state = 'existing' AND page_id = ANY($3)",
    )
    .bind(job.workspace.0)
    .bind(job.import.0)
    .bind(uuids(&above))
    .fetch_all(tx.conn())
    .await?;
    let agreed = match &job.stage {
        ImportStage::Running { choices, .. } => choices.public.iter().copied().collect(),
        ImportStage::Listing { .. }
        | ImportStage::Reading { .. }
        | ImportStage::Linking { .. }
        | ImportStage::Clearing => HashSet::new(),
    };
    Ok(FoundPages {
        all: all.into_iter().map(PageId).collect(),
        agreed,
    })
}

/// What came of what the notes had of properties.
#[derive(Default)]
struct OfProperties {
    told: Told,
    waiting: HashMap<ItemOrdinal, Vec<Waiting>>,
}

/// Writes down that these are made, and what they name that is still to come.
async fn mark_made(
    tx: &mut WorkspaceTx,
    job: &ImportJob,
    pages: &[&ImportedPage],
    (landed, of_properties): (&HashMap<PageId, Landed>, &OfProperties),
) -> Result<(), DbError> {
    let json =
        |value: serde_json::Result<String>| value.map_err(|error| DbError::Internal(error.into()));
    let (mut ordinals, mut states) = (Vec::<i32>::new(), Vec::new());
    let (mut warnings, mut named, mut further) = (Vec::new(), Vec::new(), Vec::new());
    let (mut waiting, mut weights) = (Vec::new(), Vec::new());
    for page in pages {
        let waits = of_properties.waiting.get(&page.ordinal);
        let waits = waits.map_or(&[][..], Vec::as_slice);
        waiting.push(json(serde_json::to_string(waits))?);
        weights.push(weight(waits));
        ordinals.push(decode(page.ordinal.0)?);
        states.push(page.outcome.state().as_str());
        let mut told = page.warnings.clone();
        of_properties.told.add_to(page.ordinal, &mut told);
        let moved = ImportWarning::ParentNotImported;
        if landed.get(&page.text.page) == Some(&Landed::FurtherUp)
            && told.iter().all(|it| it.warning != moved)
        {
            told.push(WarningCount {
                warning: moved,
                count: 1,
            });
        }
        warnings.push(json(serde_json::to_string(&told))?);
        let links: BTreeSet<_> = page.texts().flat_map(|text| &text.links).collect();
        named.push(json(serde_json::to_string(&links))?);
        let goes_on: Vec<_> = page.goes_on.iter().map(|text| text.page).collect();
        further.push(json(serde_json::to_string(&goes_on))?);
    }
    sqlx::query(
        "WITH made AS (SELECT * FROM unnest($3::integer[], $4::text[], $5::text[], $6::text[],
                                                  $7::text[], $8::text[], $9::integer[])
                                       AS made (ordinal, state, warnings, named, further, waiting, weight))
         UPDATE import_items n SET state = made.state, warnings = made.warnings::jsonb, values_ahead = made.waiting::jsonb,
                ahead_weight = made.weight,
                further_pages = ARRAY(SELECT it::uuid FROM jsonb_array_elements_text(made.further::jsonb) AS it),
                links_ahead = ARRAY(
                  SELECT it::uuid FROM jsonb_array_elements_text(made.named::jsonb) AS it
                   WHERE NOT EXISTS (SELECT 1 FROM pages p WHERE p.workspace_id = $1 AND p.id = it::uuid))
           FROM made WHERE n.workspace_id = $1 AND n.import_id = $2 AND n.ordinal = made.ordinal",
    )
    .bind(job.workspace.0)
    .bind(job.import.0)
    .bind(ordinals)
    .bind(states)
    .bind(warnings)
    .bind(named)
    .bind(further)
    .bind(waiting)
    .bind(weights)
    .execute(tx.conn())
    .await?;
    sqlx::query("UPDATE imports SET tries = 0 WHERE workspace_id = $1 AND id = $2")
        .bind(job.workspace.0)
        .bind(job.import.0)
        .execute(tx.conn())
        .await?;
    Ok(())
}

#[derive(FromRow)]
struct Counts {
    imported: i64,
    existing: i64,
    skipped: i64,
    failed: i64,
}

impl Db {
    /// Takes room for files of these sizes, which the next pages of the import need. `None` if it is over.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_ROOM`](crate::Refusal::NO_ROOM),
    /// [`Refusal::FILE_TOO_LARGE`](crate::Refusal::FILE_TOO_LARGE), and what refuses the importer: see
    /// [`Db::commit_import_pages`]. Otherwise fails if a query fails.
    pub async fn take_import_room(
        &self,
        job: &ImportJob,
        sizes: &[u64],
    ) -> Result<Option<Vec<Incoming>>, DbError> {
        if sizes.is_empty() {
            return Ok(Some(Vec::new()));
        }
        retry(|| async {
            let Some(mut tx) = self.write_as_importer(job).await? else {
                return Ok(None);
            };
            let purpose = Purpose::Imported(job.import);
            let room = self.take_room(&mut tx, purpose, sizes).await?;
            tx.commit().await?;
            Ok(Some(room))
        })
        .await
    }

    /// Makes these pages with what is on them, and writes down that they are made, in one transaction. A
    /// note that is no longer pending is left out, so doing it again does nothing.
    ///
    /// Each look at a file is a step of its own, and then the transaction: there can be 100 files.
    ///
    /// # Errors
    ///
    /// What refuses a new page in the root page of the import: that may be gone, or its importer may have lost
    /// their access. Fails as an account that is gone does if theirs is, or if they have left. Otherwise fails
    /// if less of a file is stored than was announced, a query fails, or `writer` is not the newest.
    pub async fn commit_import_pages(
        &self,
        writer: &Writer,
        job: &ImportJob,
        pages: &[ImportedPage],
    ) -> Result<Progress, DbError> {
        for file in pages
            .iter()
            .flat_map(ImportedPage::texts)
            .flat_map(|text| &text.files)
        {
            // Before the lock: nobody else can change it.
            file.incoming.check(&file.stored).await?;
        }
        in_time(retry(|| self.commit_import_pages_once(writer, job, pages))).await
    }

    async fn commit_import_pages_once(
        &self,
        writer: &Writer,
        job: &ImportJob,
        pages: &[ImportedPage],
    ) -> Result<Progress, DbError> {
        let Some(mut tx) = self.write_as_importer(job).await? else {
            return Ok(Progress::Over);
        };
        let pages = still_pending(&mut tx, job, pages).await?;
        let places: Vec<_> = pages.iter().flat_map(|page| page.places()).collect();
        let there = found_pages(&mut tx, job, &places).await?;
        let landed = insert_imported(&mut tx, &places, &there).await?;
        let landed: HashMap<PageId, Landed> =
            places.iter().map(|place| place.id).zip(landed).collect();
        let texts: Vec<&PageText> = pages.iter().flat_map(|page| page.texts()).collect();
        let files = texts.iter().flat_map(|text| {
            text.files.iter().map(|file| NewFile {
                page: text.page,
                id: file.id,
                name: &file.name,
                incoming: &file.incoming,
                stored: &file.stored,
            })
        });
        let files: Vec<_> = files.collect();
        if !files.is_empty() {
            put_on_pages(&mut tx, &files).await?;
        }
        let bodies: Vec<_> = texts.iter().map(|text| (text.page, &text.body)).collect();
        seed_bodies(&mut tx, writer, Begins::Brought, &bodies).await?;
        let threads = texts
            .iter()
            .map(|text| (text.page, text.threads.as_slice()));
        put_imported_threads(&mut tx, &threads.collect::<Vec<_>>(), self.clock).await?;
        let tags = pages
            .iter()
            .flat_map(|page| page.tags.iter().map(|tag| (page.text.page, *tag)));
        put_tags(&mut tx, &tags.collect::<Vec<_>>()).await?;
        let mut of_properties = OfProperties::default();
        let has = pages
            .iter()
            .map(|page| (page.ordinal, page.text.page, &page.properties));
        let has: Vec<_> = has.collect();
        of_properties.waiting = put_properties(&mut tx, job, &has, &mut of_properties.told).await?;
        mark_made(&mut tx, job, &pages, (&landed, &of_properties)).await?;
        tx.commit().await?;
        Ok(Progress::Stored)
    }

    /// Has Postgres count the pages, and what an import puts beside them. It does so by itself after a minute or so. Until
    /// then it takes a workspace with thousands of new pages for an empty one, and whoever opens the tree waits for seconds.
    ///
    /// Each table is counted by itself, with all the time that a statement has. Nothing rests on it, so a table that cannot be
    /// counted now is only written to the log, and the import goes on.
    pub async fn count_new_pages(&self) {
        for count in COUNTS {
            if let Err(error) = statement(sqlx::query(count).execute(&self.pool)).await {
                tracing::warn!(count, ?error, "a table was not counted for an import");
            }
        }
    }

    pub(super) async fn import_outcome(&self, job: &ImportJob) -> Result<ImportOutcome, DbError> {
        let counts = sqlx::query_as::<_, Counts>(
            "SELECT count(*) FILTER (WHERE state = 'imported') AS imported,
                    count(*) FILTER (WHERE state = 'existing') AS existing,
                    count(*) FILTER (WHERE state = 'skipped') AS skipped,
                    count(*) FILTER (WHERE state = 'failed') AS failed
               FROM import_items WHERE workspace_id = $1 AND import_id = $2",
        );
        let counts = counts.bind(job.workspace.0).bind(job.import.0);
        let counts = statement(counts.fetch_one(&self.pool)).await?;
        // Of a page that was there before there is only what is wrong with it now.
        let made = [
            ImportItemFilter::Imported,
            ImportItemFilter::Failed,
            ImportItemFilter::Existing,
            // A note has no page there, and what is said about that place is as true as before.
            ImportItemFilter::Clone,
        ];
        let warnings = self.warning_totals(job, &made).await?;
        Ok(ImportOutcome {
            imported: decode(counts.imported)?,
            existing: decode(counts.existing)?,
            skipped: decode(counts.skipped)?,
            failed: decode(counts.failed)?,
            warnings: warnings.into_values().collect(),
        })
    }
}
