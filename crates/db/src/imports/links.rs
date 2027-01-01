//! Links to pages that were made after those that name them. `page_link` needs both. What names such a page in a property, or a
//! property that is still to come, is stored with them: see `properties/waiting.rs`.
//!
//! They are the last steps of a run. When an import ends in another way, they are stored as far as the pages are
//! there. The others wait for a later import of the same notes, which makes those pages with the ids that they were
//! to have: see `existing.rs`.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{AccessLevel, ImportWarning, ItemOrdinal};

use super::properties::put_waiting;
use super::{ImportJob, ImportStage, Progress};
use crate::access::{as_person, readable_cte};
use crate::codec::decode;
use crate::once::Unnamed;
use crate::steps::{in_time, statement};
use crate::write::retry;
use crate::{Db, DbError, Refusal};

/// How many notes get their last links in one transaction, and how many links. A note that has more goes alone.
const NOTES_AT_ONCE: i64 = 200;
const LINKS_AT_ONCE: i64 = 10_000;

/// Writes down how many links of the pages that were there before, and that this import has left as they are, lead to
/// none that `$2` can open. An import that did not come to its end has made them, and another one that did not find its
/// pages has not finished it. Each `OFFSET 0` is there for the same reason as below.
const COUNT_DEAD: &str = concat!(
    readable_cte!(),
    ", there AS MATERIALIZED (
       SELECT n.ordinal, o.import_id, o.page_id, o.links_ahead
         FROM import_items n CROSS JOIN LATERAL (
           SELECT * FROM import_items o WHERE o.page_id = n.page_id AND o.state = 'imported' OFFSET 0) o
        WHERE n.workspace_id = $1 AND n.import_id = $5 AND n.state = 'existing' AND o.workspace_id = $1
     ), dead AS (
       SELECT there.ordinal, count(*) AS links FROM there
        CROSS JOIN LATERAL (
          SELECT unnest(there.links_ahead) AS id
          UNION
          SELECT l.target_page_id FROM page_link l
           CROSS JOIN LATERAL (
             SELECT 1 FROM import_items t WHERE t.page_id = l.target_page_id AND t.state = 'imported' LIMIT 1) t
           WHERE l.workspace_id = $1 AND l.source_page_id = there.page_id) named
         LEFT JOIN LATERAL (
          SELECT p.access_list_id FROM pages p WHERE p.workspace_id = $1 AND p.id = named.id OFFSET 0) target ON TRUE
        CROSS JOIN LATERAL (
          SELECT lower(s.blocks::text) AS text FROM page_projection s
           WHERE s.workspace_id = $1 AND s.page_id = there.page_id OFFSET 0) said
        WHERE (target.access_list_id IN (SELECT id FROM readable)) IS NOT TRUE
          AND said.text LIKE '%' || named.id::text || '%'
        GROUP BY there.ordinal
     ) UPDATE import_items n
          SET warnings = jsonb_build_array(jsonb_build_object('warning', $6::text, 'count', dead.links))
         FROM dead WHERE n.workspace_id = $1 AND n.import_id = $5 AND n.ordinal = dead.ordinal
       RETURNING n.ordinal"
);

/// Adds what these pages still wait for in their properties, from the import that has made them: pages of a relation that `$2`
/// cannot open, and values of a property that has never come. That import still stores what is there by now, after this one
/// has ended. It counts anew each time.
const COUNT_WAITING: &str = concat!(
    readable_cte!(),
    ", there AS MATERIALIZED (
       SELECT n.ordinal, o.values_ahead
         FROM import_items n CROSS JOIN LATERAL (
           SELECT * FROM import_items o WHERE o.page_id = n.page_id AND o.values_ahead <> '[]' OFFSET 0) o
        WHERE n.workspace_id = $1 AND n.import_id = $5 AND n.state = 'existing' AND o.workspace_id = $1
          AND o.state IN ('imported', 'failed')
     ), waits AS MATERIALIZED (
       SELECT there.ordinal, it -> 'value' ->> 'property' AS property, it -> 'value' -> 'cell' -> 'pages' AS pages,
              it -> 'relation' ->> 'database' AS database
         FROM there CROSS JOIN LATERAL jsonb_array_elements(there.values_ahead) AS it
     ), named AS (
       SELECT ordinal, database AS id FROM waits WHERE database IS NOT NULL
       UNION ALL
       SELECT ordinal, page FROM waits
        CROSS JOIN LATERAL jsonb_array_elements_text(CASE jsonb_typeof(pages) WHEN 'array' THEN pages ELSE '[]' END) AS page
     ), lost AS (
       SELECT ordinal, $6::text AS warning FROM named
        CROSS JOIN LATERAL (SELECT (
          SELECT p.access_list_id FROM pages p WHERE p.workspace_id = $1 AND p.id = named.id::uuid) AS list) target
        WHERE (target.list IN (SELECT id FROM readable)) IS NOT TRUE
       UNION ALL
       SELECT ordinal, $7 FROM waits WHERE property IS NOT NULL
          AND NOT EXISTS (SELECT 1 FROM properties t
                           WHERE t.workspace_id = $1 AND t.id = waits.property::uuid AND t.deleted_at IS NULL)
     ), counted AS (
       SELECT ordinal, warning, count(*) AS times FROM lost GROUP BY ordinal, warning
     ), told AS (
       SELECT ordinal, jsonb_agg(jsonb_build_object('warning', warning, 'count', times) ORDER BY warning DESC) AS warnings
         FROM counted GROUP BY ordinal
     ) UPDATE import_items n
          SET warnings = told.warnings || jsonb_path_query_array(n.warnings,
                '$[*] ? (@.warning != $a && @.warning != $b)', jsonb_build_object('a', $6::text, 'b', $7::text))
         FROM told WHERE n.workspace_id = $1 AND n.import_id = $5 AND n.ordinal = told.ordinal
       RETURNING n.ordinal"
);

/// The pages of some notes that name others.
#[derive(Debug, Default)]
struct Sources {
    /// Of the notes, one for each page.
    ordinals: Vec<i32>,
    pages: Vec<Uuid>,
    /// Whether it is the only page of its note.
    is_only: Vec<bool>,
}

impl Sources {
    /// Those of the notes after `last` that wait for links.
    async fn after(conn: &mut PgConnection, job: &ImportJob, last: i32) -> Result<Self, DbError> {
        let rows: Vec<(i32, Vec<Uuid>)> = sqlx::query_as(
            "WITH next AS (
               SELECT ordinal, page_id || further_pages AS pages,
                      cardinality(links_ahead) + ahead_weight AS links
                 FROM import_items
                WHERE workspace_id = $1 AND import_id = $2 AND (links_ahead <> '{}' OR values_ahead <> '[]') AND ordinal > $3
                ORDER BY ordinal LIMIT $4
             ), counted AS (
               SELECT ordinal, pages, sum(links) OVER (ORDER BY ordinal) AS links,
                      row_number() OVER (ORDER BY ordinal) AS nth FROM next
             ) SELECT ordinal, pages FROM counted WHERE nth = 1 OR links <= $5 ORDER BY ordinal",
        )
        .bind(job.workspace.0)
        .bind(job.import.0)
        .bind(last)
        .bind(NOTES_AT_ONCE)
        .bind(LINKS_AT_ONCE)
        .fetch_all(conn)
        .await?;
        let mut sources = Self::default();
        for (ordinal, pages) in rows {
            for page in &pages {
                sources.ordinals.push(ordinal);
                sources.pages.push(*page);
                sources.is_only.push(pages.len() == 1);
            }
        }
        Ok(sources)
    }

    /// Stores the links that these pages still have, as far as the others are there.
    ///
    /// The only page of a note that nobody has touched since names all of them. Of any other only those that its
    /// content names now. Each `OFFSET 0` has Postgres look one row up by its key: it does not know yet how many
    /// there are of any of these.
    async fn link(&self, conn: &mut PgConnection, job: &ImportJob) -> Result<(), DbError> {
        // What is made from a page after somebody has edited it locks its row as well. So either that has
        // stored the links by now, or it comes later and finds these.
        sqlx::query(
            "SELECT 1 FROM pages WHERE workspace_id = $1 AND id = ANY($2)
              ORDER BY id FOR NO KEY UPDATE",
        )
        .bind(job.workspace.0)
        .bind(&self.pages)
        .execute(&mut *conn)
        .await?;
        sqlx::query(
            "INSERT INTO page_link (workspace_id, source_page_id, target_page_id)
             SELECT $1, own.id, target.id
               FROM unnest($3::integer[], $4::uuid[], $5::boolean[]) AS own (ordinal, id, is_only)
              CROSS JOIN LATERAL (
                SELECT n.links_ahead AS ids FROM import_items n
                 WHERE n.workspace_id = $1 AND n.import_id = $2 AND n.ordinal = own.ordinal OFFSET 0) ahead
              CROSS JOIN LATERAL (
                SELECT s.created_at FROM pages s WHERE s.workspace_id = $1 AND s.id = own.id OFFSET 0) source
              CROSS JOIN LATERAL (
                SELECT p.blocks, own.is_only AND p.projected_at = source.created_at AS names_all
                  FROM page_projection p WHERE p.workspace_id = $1 AND p.page_id = own.id OFFSET 0) content
              CROSS JOIN LATERAL (
                SELECT one.id FROM unnest(ahead.ids) AS one (id) WHERE content.names_all
                UNION
                SELECT one.id FROM unnest(ahead.ids) AS one (id)
                  JOIN (SELECT it #>> '{}' AS id FROM jsonb_path_query(content.blocks, '$.**.page_id') AS it
                         WHERE NOT content.names_all
                        UNION
                        SELECT lower(split_part(it #>> '{}', 'zettel:page/', 2))
                          FROM jsonb_path_query(content.blocks, '$.**.href') AS it
                         WHERE NOT content.names_all) said ON said.id = one.id::text) named
              CROSS JOIN LATERAL (
                SELECT g.id FROM pages g WHERE g.workspace_id = $1 AND g.id = named.id OFFSET 0) target
             ON CONFLICT DO NOTHING",
        )
        .bind(job.workspace.0)
        .bind(job.import.0)
        .bind(&self.ordinals)
        .bind(&self.pages)
        .bind(&self.is_only)
        .execute(&mut *conn)
        .await?;
        sqlx::query(
            "UPDATE import_items n
                SET links_ahead = CASE WHEN $4 THEN ARRAY(
                      SELECT one.id FROM unnest(n.links_ahead) AS one (id)
                       WHERE NOT EXISTS (SELECT 1 FROM pages p WHERE p.workspace_id = $1 AND p.id = one.id)) ELSE '{}' END
              WHERE n.workspace_id = $1 AND n.import_id = $2 AND n.ordinal = ANY($3)",
        )
        .bind(job.workspace.0)
        .bind(job.import.0)
        .bind(&self.ordinals)
        .bind(matches!(job.stage, ImportStage::Linking { .. }))
        .execute(conn)
        .await?;
        Ok(())
    }
}

impl Db {
    /// Stores the links of some pages of notes after `last`, under the lock of the workspace, so that no page goes
    /// meanwhile. Returns the last of these notes; `None` if there are no more. Do it when no page is made any more.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn link_import_pages(
        &self,
        job: &ImportJob,
        last: Option<ItemOrdinal>,
    ) -> Result<Option<ItemOrdinal>, DbError> {
        let last = last.map_or(Ok(-1), |last| decode(last.0))?;
        retry(|| self.link_some(job, last)).await
    }

    async fn link_some(&self, job: &ImportJob, last: i32) -> Result<Option<ItemOrdinal>, DbError> {
        let mut tx = match self.write_as_invitee(job.workspace, Unnamed::Machine).await {
            Err(DbError::Refused(Refusal::NO_WORKSPACE)) => return Ok(None),
            tx => tx?,
        };
        let sources = Sources::after(tx.conn(), job, last).await?;
        let Some(last) = sources.ordinals.last().copied() else {
            return Ok(None);
        };
        sources.link(tx.conn(), job).await?;
        for signal in put_waiting(tx.conn(), job, &sources.ordinals).await? {
            tx.signal(signal);
        }
        tx.commit().await?;
        Ok(Some(ItemOrdinal(decode(last)?)))
    }

    /// Ends a run whose pages are all there, and their links as well. Each statement is a step of its own.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn finish_import(&self, job: &ImportJob) -> Result<Progress, DbError> {
        if let Some(creator) = job.creator {
            let dead = as_person::<(i32,)>(COUNT_DEAD, job.workspace, creator, AccessLevel::Full);
            let dead = dead
                .bind(job.import.0)
                .bind(ImportWarning::LinkUnresolved.as_str());
            statement(dead.fetch_all(&self.pool)).await?;
            let waits =
                as_person::<(i32,)>(COUNT_WAITING, job.workspace, creator, AccessLevel::Full);
            let waits = waits
                .bind(job.import.0)
                .bind(ImportWarning::RelationsLeftOut.as_str())
                .bind(ImportWarning::PropertiesLeftOut.as_str());
            statement(waits.fetch_all(&self.pool)).await?;
        }
        let outcome = self.import_outcome(job).await?;
        in_time(self.end_as_done(job, &outcome)).await
    }

    /// Writes down that nothing is to be done any more for an import that is over, at the stage that it is at.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn leave_it_at_that(&self, job: &ImportJob) -> Result<Progress, DbError> {
        let left = sqlx::query(
            "UPDATE imports SET links_due = CASE links_due WHEN $3 THEN 0 ELSE links_due END,
                    raw_goes = raw_goes AND $3 IS NOT NULL, tries = 0
              WHERE workspace_id = $1 AND id = $2 AND taken_by = $4",
        );
        let reasons = match job.stage {
            ImportStage::Linking { reasons } => Some(reasons),
            ImportStage::Listing { .. }
            | ImportStage::Reading { .. }
            | ImportStage::Running { .. }
            | ImportStage::Clearing => None,
        };
        let left = left.bind(job.workspace.0).bind(job.import.0).bind(reasons);
        Ok(Progress::of(
            left.bind(job.taken_by).execute(&self.pool).await?,
        ))
    }
}
