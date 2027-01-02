//! Storing what an analysis finds, step by step.
//!
//! An export may have 100,000 notes. First they are listed, as the metadata of the export describes them, and then
//! their contents are read, some at a time. What was found is stored after each step, by statements of their own and
//! without the lock of the workspace, and nobody sees any of it before the report is there. So a server that is
//! stopped goes on where it was, and others get their turn in between.

use std::collections::BTreeMap;

use anyhow::anyhow;
use sqlx::FromRow;
use zettel_api::{
    ImportItemFilter, ImportReport, ImportSkip, ImportWarning, ItemOrdinal, PageId, WarningCount,
    WarningText, WarningTotal,
};

use super::{ImportJob, Need, Progress};
use crate::codec::decode;
use crate::steps::statement;
use crate::{Db, DbError};

/// A note as the list of the export describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewItem {
    pub ordinal: ItemOrdinal,
    /// The note's id in the program that it comes from. Another import finds the page by it.
    pub source_id: String,
    /// Another number for another text, for a note without an id: see `existing_cte!` in `existing.rs`.
    pub source_sum: Option<i64>,
    pub title: String,
    pub note_type: String,
    /// `None`: at the top. For a note that becomes a page it is the nearest one above that does as well.
    pub parent: Option<ItemOrdinal>,
    pub state: NewItemState,
    pub warnings: Vec<WarningCount>,
    /// The note as the export describes it, as JSON.
    pub raw: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewItemState {
    /// It becomes this page. The id is chosen now, so that links can lead to pages that are still to come.
    Pending {
        page: PageId,
        /// Its attachments that are there and that somebody would miss, each with its size.
        attachments: Vec<(String, u64)>,
    },
    Skipped(ImportSkip),
    /// A further place of another note.
    CloneOf(ItemOrdinal),
}

/// A note whose content is still to be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadNote {
    pub ordinal: ItemOrdinal,
    /// What was found out about it before.
    pub warnings: Vec<WarningCount>,
}

/// What the warnings about a note are about, a few texts for each.
pub type NoteDetails = Vec<(ImportWarning, Vec<WarningText>)>;

/// How many bytes of these are kept of one import. That is a few words about each note of a large one.
const MOST_DETAILS: i64 = 4 << 20;

/// What was found in the content of a note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadNote {
    pub ordinal: ItemOrdinal,
    /// It cannot become a page, so that will be empty or have the original as a file.
    pub is_hopeless: bool,
    /// The sizes of the files that its page needs, in bytes.
    pub files: Vec<u64>,
    /// The attachments that its page shows.
    pub shows: Vec<String>,
    /// Those of its own that it does not show, and that are the same bytes as something that it does.
    pub copies: Vec<String>,
    /// All that there is to say about the note.
    pub warnings: Vec<WarningCount>,
    pub details: NoteDetails,
    /// The properties of the workspace that its page names.
    pub needs: Vec<Need>,
}

/// The columns of several items, one list for each.
#[derive(Debug, Default)]
struct Columns {
    ordinals: Vec<i32>,
    source_ids: Vec<String>,
    source_sums: Vec<Option<i64>>,
    titles: Vec<String>,
    note_types: Vec<String>,
    parents: Vec<Option<i32>>,
    states: Vec<&'static str>,
    pages: Vec<Option<uuid::Uuid>>,
    skip_reasons: Vec<Option<&'static str>>,
    clones: Vec<Option<i32>>,
    warnings: Vec<String>,
    raws: Vec<Option<String>>,
    attachments: Vec<String>,
}

pub(super) fn json(value: &impl serde::Serialize) -> Result<String, DbError> {
    serde_json::to_string(value).map_err(|error| DbError::Internal(error.into()))
}

fn number(ordinal: ItemOrdinal) -> Result<i32, DbError> {
    decode(ordinal.0)
}

impl Columns {
    fn add(&mut self, item: &NewItem) -> Result<(), DbError> {
        self.ordinals.push(number(item.ordinal)?);
        self.source_ids.push(item.source_id.clone());
        self.source_sums.push(item.source_sum);
        self.titles.push(item.title.clone());
        self.note_types.push(item.note_type.clone());
        self.parents.push(item.parent.map(number).transpose()?);
        self.warnings.push(json(&item.warnings)?);
        self.raws.push(item.raw.clone());
        let nothing: &[(String, u64)] = &[];
        let (state, page, attachments, reason, of) = match &item.state {
            NewItemState::Pending { page, attachments } => {
                let state = ImportItemFilter::Pending;
                (state, Some(page.0), attachments.as_slice(), None, None)
            }
            NewItemState::Skipped(reason) => {
                let state = ImportItemFilter::Skipped;
                (state, None, nothing, Some(reason.as_str()), None)
            }
            NewItemState::CloneOf(of) => {
                let state = ImportItemFilter::Clone;
                (state, None, nothing, None, Some(number(*of)?))
            }
        };
        self.states.push(state.as_str());
        self.pages.push(page);
        self.skip_reasons.push(reason);
        self.clones.push(of);
        self.attachments.push(json(&attachments)?);
        Ok(())
    }
}

/// The report, as far as only the items say it.
#[derive(Debug, FromRow)]
struct Counted {
    files: i64,
    unlinked: i64,
    copies: i64,
}

impl Db {
    /// Stores some of the notes that the export lists, a few hundred at a time and in their order.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn store_import_items(
        &self,
        job: &ImportJob,
        items: &[NewItem],
    ) -> Result<Progress, DbError> {
        if items.is_empty() {
            return Ok(Progress::Stored);
        }
        let mut columns = Columns::default();
        for item in items {
            columns.add(item)?;
        }
        // It holds on to the import: whoever cancels that waits, and finds these.
        let stored = sqlx::query(
            "WITH import AS (SELECT 1 FROM imports i JOIN workspaces w ON w.id = i.workspace_id
                              WHERE i.workspace_id = $1 AND i.id = $2 AND i.status = 'analysing'
                                AND i.taken_by = $15 AND w.deleted_at IS NULL FOR SHARE OF i)
             INSERT INTO import_items (workspace_id, import_id, ordinal, source_id, title, note_type,
                                       parent_ordinal, state, page_id, skip_reason, clone_of, warnings, raw,
                                       attachments, source_sum)
             SELECT $1, $2, n.ordinal, n.source_id, n.title, n.note_type, n.parent, n.state, n.page_id,
                    n.skip_reason, n.clone_of, n.warnings::jsonb, n.raw::jsonb, n.attachments::jsonb,
                    n.source_sum
               FROM import, unnest($3::integer[], $4::text[], $5::text[], $6::text[], $7::integer[],
                                   $8::text[], $9::uuid[], $10::text[], $11::integer[], $12::text[],
                                   $13::text[], $14::text[], $16::bigint[])
                      AS n (ordinal, source_id, title, note_type, parent, state, page_id, skip_reason,
                            clone_of, warnings, raw, attachments, source_sum)",
        )
        .bind(job.workspace.0)
        .bind(job.import.0)
        .bind(columns.ordinals)
        .bind(columns.source_ids)
        .bind(columns.titles)
        .bind(columns.note_types)
        .bind(columns.parents)
        .bind(columns.states)
        .bind(columns.pages)
        .bind(columns.skip_reasons)
        .bind(columns.clones)
        .bind(columns.warnings)
        .bind(columns.raws)
        .bind(columns.attachments)
        .bind(job.taken_by)
        .bind(columns.source_sums)
        .execute(&self.pool)
        .await?;
        Ok(match stored.rows_affected() {
            0 => Progress::Over,
            _all => Progress::Stored,
        })
    }

    /// Writes down that all notes are listed, with what the list says of the export. From now on what is kept of it
    /// counts for the workspace.
    ///
    /// A server of version 0.3.0 or before may have begun the list, and left out scripts, which are pages now. The report
    /// would count what the list does not have, and the notes below a script would lose their place. So the list is begun
    /// anew then: nobody has seen any of it.
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or the list does not have every note that the report counts: none may be missing without
    /// a word.
    pub async fn finish_listing(
        &self,
        job: &ImportJob,
        report: &ImportReport,
    ) -> Result<Progress, DbError> {
        let older = sqlx::query(
            "DELETE FROM import_items n USING imports i
              WHERE i.workspace_id = $1 AND i.id = $2 AND i.status = 'analysing' AND i.taken_by = $3
                AND i.report IS NULL AND n.workspace_id = $1 AND n.import_id = $2
                AND EXISTS (SELECT 1 FROM import_items o
                             WHERE o.workspace_id = $1 AND o.import_id = $2 AND o.skip_reason = $4)",
        );
        let older = older.bind(job.workspace.0).bind(job.import.0);
        let older = older.bind(job.taken_by).bind(ImportSkip::Script.as_str());
        if older.execute(&self.pool).await?.rows_affected() > 0 {
            return Ok(Progress::Stored);
        }
        let expected = report.notes_in_export;
        let listed = sqlx::query_as::<_, (i64, bool, bool)>(
            "WITH ours AS (
               SELECT i.id FROM imports i JOIN workspaces w ON w.id = i.workspace_id
                WHERE i.workspace_id = $1 AND i.id = $2 AND i.status = 'analysing' AND i.taken_by = $4
                  AND w.deleted_at IS NULL
             ), items AS (
               SELECT count(*) FILTER (WHERE state <> 'clone') AS notes,
                      coalesce(sum(octet_length(raw::text)), 0)::bigint AS record
                 FROM import_items WHERE workspace_id = $1 AND import_id = $2
             ), listed AS (
               UPDATE imports i
                  SET report = $3::jsonb, tries = 0,
                      record_bytes = CASE items.record WHEN 0 THEN 0 ELSE storage_charge(items.record) END
                 FROM ours, items
                WHERE i.workspace_id = $1 AND i.id = ours.id AND i.status = 'analysing' AND items.notes = $5
               RETURNING 1
             ) SELECT items.notes, EXISTS (SELECT 1 FROM ours), EXISTS (SELECT 1 FROM listed) FROM items",
        );
        let listed = listed.bind(job.workspace.0).bind(job.import.0);
        let listed = listed.bind(json(report)?).bind(job.taken_by);
        let listed = listed.bind(i64::from(expected)).fetch_one(&self.pool);
        let (notes, is_ours, is_listed) = listed.await?;
        if is_listed {
            return Ok(Progress::Stored);
        }
        if is_ours && notes != i64::from(expected) {
            let error = anyhow!("{notes} notes are listed, and the export has {expected}");
            return Err(DbError::Internal(error));
        }
        Ok(Progress::Over)
    }

    /// The next notes whose content nobody has read, in their order.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn unread_notes(
        &self,
        job: &ImportJob,
        most: u16,
    ) -> Result<Vec<UnreadNote>, DbError> {
        let rows: Vec<(i32, String)> = sqlx::query_as(
            "SELECT ordinal, warnings::text FROM import_items
              WHERE workspace_id = $1 AND import_id = $2 AND state = 'pending' AND NOT is_read
              ORDER BY ordinal LIMIT $3",
        )
        .bind(job.workspace.0)
        .bind(job.import.0)
        .bind(i64::from(most))
        .fetch_all(&self.pool)
        .await?;
        let notes = rows.into_iter().map(|(ordinal, warnings)| {
            let warnings = serde_json::from_str(&warnings);
            Ok(UnreadNote {
                ordinal: ItemOrdinal(decode(ordinal)?),
                warnings: warnings.map_err(|error| DbError::Internal(error.into()))?,
            })
        });
        notes.collect()
    }

    /// Stores what was found in some notes.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn store_read_notes(
        &self,
        job: &ImportJob,
        notes: &[ReadNote],
    ) -> Result<Progress, DbError> {
        let ordinals = notes.iter().map(|note| number(note.ordinal));
        let ordinals: Vec<i32> = ordinals.collect::<Result<_, _>>()?;
        let hopeless: Vec<bool> = notes.iter().map(|note| note.is_hopeless).collect();
        let files = notes.iter().map(|note| json(&note.files));
        let files: Vec<String> = files.collect::<Result<_, _>>()?;
        let shows = notes.iter().map(|note| json(&note.shows));
        let shows: Vec<String> = shows.collect::<Result<_, _>>()?;
        let copies = notes.iter().map(|note| json(&note.copies));
        let copies: Vec<String> = copies.collect::<Result<_, _>>()?;
        let warnings = notes.iter().map(|note| json(&note.warnings));
        let warnings: Vec<String> = warnings.collect::<Result<_, _>>()?;
        let needs = notes.iter().map(|note| json(&note.needs));
        let needs: Vec<String> = needs.collect::<Result<_, _>>()?;
        let details = notes.iter().map(|note| json(&note.details));
        let details: Vec<String> = details.collect::<Result<_, _>>()?;
        let weight = details.iter().filter(|it| *it != "[]").map(String::len);
        let weight: i64 = decode(weight.sum::<usize>())?;
        // Whoever cancels it waits, as above.
        let stored = sqlx::query_scalar::<_, i64>(
            "WITH import AS (
               UPDATE imports i SET tries = 0, details_bytes = i.details_bytes + $12 FROM workspaces w
                WHERE i.workspace_id = $1 AND i.id = $2 AND i.status = 'analysing' AND i.taken_by = $8
                  AND w.id = i.workspace_id AND w.deleted_at IS NULL RETURNING i.details_bytes - $12 AS before
             ), r AS (
               SELECT *, sum(CASE details WHEN '[]' THEN 0 ELSE octet_length(details) END) OVER (ORDER BY ordinal) AS so_far
                 FROM unnest($3::integer[], $4::boolean[], $5::text[], $6::text[], $7::text[], $9::text[],
                             $10::text[], $11::text[])
                        AS r (ordinal, is_hopeless, files, shows, warnings, copies, needs, details)
             ), stored AS (
               UPDATE import_items n
                  SET is_read = TRUE, is_hopeless = r.is_hopeless, warnings = r.warnings::jsonb, needs = r.needs::jsonb,
                      files_charge = (SELECT coalesce(sum(storage_charge(size::bigint)), 0)
                                        FROM jsonb_array_elements_text(r.files::jsonb) AS size),
                      file_count = jsonb_array_length(r.files::jsonb),
                      shows = ARRAY(SELECT jsonb_array_elements_text(r.shows::jsonb)),
                      copies = ARRAY(SELECT jsonb_array_elements_text(r.copies::jsonb)),
                      details = CASE WHEN import.before + r.so_far <= $13 THEN r.details::jsonb ELSE '[]' END
                 FROM import, r
                WHERE n.workspace_id = $1 AND n.import_id = $2 AND n.ordinal = r.ordinal
             ) SELECT count(*) FROM import",
        );
        let stored = stored.bind(job.workspace.0).bind(job.import.0);
        let stored = stored.bind(ordinals).bind(hopeless).bind(files).bind(shows);
        let stored = stored.bind(warnings).bind(job.taken_by).bind(copies);
        let stored = stored.bind(needs).bind(details).bind(weight);
        let stored = stored.bind(MOST_DETAILS);
        Ok(match stored.fetch_one(&self.pool).await? {
            0 => Progress::Over,
            _one => Progress::Stored,
        })
    }

    /// Completes the report, once every note is read, and so makes the import ready to be started. Before that it
    /// finds out which attachments no page would show, and which of these are only copies. Each statement is a step of its
    /// own: there can be 100,000 notes.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn finish_analysis(&self, job: &ImportJob) -> Result<Progress, DbError> {
        // An attachment that several notes name is one. The window sorts them, which takes no longer because Postgres
        // does not know yet how many there are.
        let judged = sqlx::query(
            "WITH named AS (
               SELECT n.ordinal, own ->> 0 AS id, (own ->> 1)::bigint AS size, own ->> 0 = ANY(n.copies) AS is_copy,
                      FALSE AS is_shown
                 FROM import_items n CROSS JOIN LATERAL jsonb_array_elements(n.attachments) AS own
                WHERE n.workspace_id = $1 AND n.import_id = $2 AND n.state = 'pending'
               UNION ALL
               SELECT NULL, unnest(n.shows), NULL, FALSE, TRUE FROM import_items n
                WHERE n.workspace_id = $1 AND n.import_id = $2 AND n.shows <> '{}'
             ), judged AS (
               SELECT ordinal, id, size, is_copy, bool_or(is_shown) OVER (PARTITION BY id) AS is_shown FROM named
             ), unlinked AS MATERIALIZED (
               SELECT ordinal, bool_or(is_copy) AS has_copies,
                      array_agg(id) FILTER (WHERE NOT is_shown AND NOT is_copy) AS ids,
                      sum(storage_charge(size)) FILTER (WHERE NOT is_shown AND NOT is_copy) AS charge,
                      array_agg(id) FILTER (WHERE NOT is_shown AND is_copy) AS copies
                 FROM judged WHERE ordinal IS NOT NULL GROUP BY ordinal
             ) UPDATE import_items n
                  SET unlinked = coalesce(u.ids, '{}'), unlinked_charge = coalesce(u.charge, 0),
                      copies = coalesce(u.copies, '{}')
                 FROM unlinked u
                WHERE n.workspace_id = $1 AND n.import_id = $2 AND n.ordinal = u.ordinal
                  AND (u.ids IS NOT NULL OR u.has_copies)",
        )
        .bind(job.workspace.0)
        .bind(job.import.0);
        statement(judged.execute(&self.pool)).await?;
        let counted = sqlx::query_as(
            "SELECT coalesce(sum(file_count), 0)::bigint AS files,
                    coalesce(sum(cardinality(unlinked)), 0)::bigint AS unlinked,
                    coalesce(sum(cardinality(copies)), 0)::bigint AS copies
               FROM import_items WHERE workspace_id = $1 AND import_id = $2",
        )
        .bind(job.workspace.0)
        .bind(job.import.0);
        let counted: Counted = statement(counted.fetch_one(&self.pool)).await?;
        let states = [
            ImportItemFilter::Pending,
            ImportItemFilter::Skipped,
            ImportItemFilter::Clone,
        ];
        let warnings = self.warning_totals(job, &states).await?;
        let Some(mut report) = self.listed_report(job).await? else {
            return Ok(Progress::Over);
        };
        let unresolved = warnings.get(&ImportWarning::LinkUnresolved);
        report.unresolved_links = unresolved.map_or(0, |total| total.count);
        report.files = decode(counted.files)?;
        report.unlinked_attachments = decode(counted.unlinked)?;
        report.copied_attachments = decode(counted.copies)?;
        let mut totals = warnings;
        for about_the_export in report.warnings {
            let warning = about_the_export.warning;
            let total = totals.entry(warning).or_insert(WarningTotal {
                warning,
                count: 0,
                notes: 0,
            });
            total.count = total.count.saturating_add(about_the_export.count);
        }
        report.warnings = totals.into_values().collect();
        let ready = sqlx::query(
            "UPDATE imports SET status = 'ready', report = $3::jsonb, ready_at = now(),
                    record_bytes = record_bytes
                      + CASE details_bytes WHEN 0 THEN 0 ELSE storage_charge(least(details_bytes, $5)) END
              WHERE workspace_id = $1 AND id = $2 AND status = 'analysing' AND taken_by = $4
                AND EXISTS (SELECT 1 FROM workspaces WHERE id = $1 AND deleted_at IS NULL)",
        );
        let ready = ready.bind(job.workspace.0).bind(job.import.0);
        let ready = ready.bind(json(&report)?).bind(job.taken_by);
        let ready = ready.bind(MOST_DETAILS);
        Ok(Progress::of(statement(ready.execute(&self.pool)).await?))
    }

    /// What [`Db::finish_listing`] has stored, while the analysis goes on.
    async fn listed_report(&self, job: &ImportJob) -> Result<Option<ImportReport>, DbError> {
        let report = sqlx::query_scalar(
            "SELECT report::text FROM imports
              WHERE workspace_id = $1 AND id = $2 AND status = 'analysing' AND report IS NOT NULL",
        )
        .bind(job.workspace.0)
        .bind(job.import.0);
        let report: Option<String> = statement(report.fetch_optional(&self.pool)).await?;
        let report = report.map(|report| serde_json::from_str(&report));
        report
            .transpose()
            .map_err(|error| DbError::Internal(error.into()))
    }

    /// How often there is each warning about the notes in these states, and about how many of them.
    pub(super) async fn warning_totals(
        &self,
        job: &ImportJob,
        states: &[ImportItemFilter],
    ) -> Result<BTreeMap<ImportWarning, WarningTotal>, DbError> {
        let states = states.iter().map(|state| state.as_str());
        let rows = sqlx::query_as(
            "SELECT it ->> 'warning', sum((it ->> 'count')::bigint)::bigint, count(*)
               FROM import_items n CROSS JOIN LATERAL jsonb_array_elements(n.warnings) AS it
              WHERE n.workspace_id = $1 AND n.import_id = $2 AND n.state = ANY($3) GROUP BY 1",
        )
        .bind(job.workspace.0)
        .bind(job.import.0)
        .bind(states.collect::<Vec<_>>());
        let rows: Vec<(String, i64, i64)> = statement(rows.fetch_all(&self.pool)).await?;
        let totals = rows.into_iter().map(|(warning, count, notes)| {
            let warning: ImportWarning = decode(warning.as_str())?;
            let total = WarningTotal {
                warning,
                count: u32::try_from(count).unwrap_or(u32::MAX),
                notes: decode(notes)?,
            };
            Ok((warning, total))
        });
        totals.collect()
    }
}
