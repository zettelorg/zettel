//! What the log says of a page whose snapshot cannot be read.

use anyhow::anyhow;
use sqlx::FromRow;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{Block, LastGoodBody, PageId, PageVersion};
use zettel_doc::blocks::read;
use zettel_doc::engine::{ClientId, DocEngine as _, LoadError, OctoEngine, Stored};
use zettel_doc::schema::engine_config;

use super::BodyRef;
use super::column::{generation_column, point};
use super::json::beside_others;
use super::open::FIRST;
use crate::codec::decode;
use crate::error::is_corrupted;
use crate::{Db, DbError};

#[derive(FromRow)]
struct EntryRow {
    generation: i32,
    seq: i64,
    data: Vec<u8>,
    writer: Uuid,
    created_at: OffsetDateTime,
}

/// The entries of a damaged document from the first one on, as far as none is missing.
struct Log(Vec<EntryRow>);

/// Content that was made from the document when it could be read: after so many entries, these blocks.
struct Known {
    entries: usize,
    blocks: Vec<Block>,
}

impl Db {
    /// The content of a damaged page from its log alone, if that begins with the first entry and has more
    /// than `known`, the best there is without it.
    ///
    /// Not every document began empty: an imported page and one that has started over have a snapshot before
    /// their first entry, and their log alone would leave out what was in it. So it is believed only if it
    /// gives the very blocks that were made from the document at an earlier entry. The first document of a page
    /// of which nothing was ever made began empty.
    pub(super) async fn salvage(
        &self,
        body: &BodyRef,
        known: Option<&LastGoodBody>,
    ) -> Result<Option<LastGoodBody>, DbError> {
        let rows = sqlx::query_as(
            "SELECT u.generation, u.seq, u.data, u.writer, u.created_at
               FROM page_doc d
               JOIN page_doc_update u ON u.workspace_id = d.workspace_id AND u.page_id = d.page_id
                                     AND u.generation = d.generation
              WHERE d.workspace_id = $1 AND d.page_id = $2 AND d.damage IS NOT NULL
              ORDER BY u.seq",
        )
        .bind(body.workspace.0)
        .bind(body.page.0)
        .fetch_all(&self.pool)
        .await;
        let mut rows: Vec<EntryRow> = match rows {
            Err(error) if is_corrupted(&error) => return Ok(None),
            rows => rows?,
        };
        let whole = (1..).zip(&rows).take_while(|(seq, row)| row.seq == *seq);
        rows.truncate(whole.count());
        let Some(generation) = rows.first().map(|row| row.generation) else {
            return Ok(None);
        };
        let Some(known) = Known::of(body.page, generation, known)? else {
            return Ok(None);
        };
        if rows.len() <= known.entries {
            return Ok(None);
        }
        let size = rows.iter().map(|row| row.data.len()).sum();
        let page = body.page;
        beside_others(size, move || Log(rows).content(page, &known)).await
    }
}

impl Known {
    /// `None` if nothing is known of this document that its log could be compared with.
    fn of(
        page: PageId,
        generation: i32,
        best: Option<&LastGoodBody>,
    ) -> Result<Option<Self>, DbError> {
        let Some(best) = best else {
            let is_first = generation == generation_column(FIRST)?;
            return Ok(is_first.then_some(Self {
                entries: 0,
                blocks: Vec::new(),
            }));
        };
        let (of, seq, _) = best.version.on(page).parts();
        if decode::<_, i32>(of)? != generation {
            return Ok(None);
        }
        Ok(Some(Self {
            entries: decode(seq)?,
            blocks: best.blocks.clone(),
        }))
    }
}

impl Log {
    fn content(&self, page: PageId, known: &Known) -> Result<Option<LastGoodBody>, DbError> {
        let then = self.blocks(known.entries);
        if then.is_ok_and(|blocks| blocks != known.blocks) {
            return Ok(None);
        }
        let mut entries = self.0.len();
        while entries > known.entries {
            match self.blocks(entries) {
                Ok(blocks) => return self.after(page, entries, blocks).map(Some),
                Err(LoadError::LogEntry { index, .. }) if index < entries => entries = index,
                Err(_) => return Ok(None),
            }
        }
        Ok(None)
    }

    /// What is on the page after so many entries.
    fn blocks(&self, entries: usize) -> Result<Vec<Block>, LoadError> {
        let log = self.0.iter().take(entries);
        let stored = Stored {
            snapshot: None,
            log: log.map(|row| row.data.as_slice()).collect(),
        };
        let document = OctoEngine::load(ClientId::random(), &stored, engine_config())?;
        Ok(read(&document.tree()?))
    }

    fn after(
        &self,
        page: PageId,
        entries: usize,
        blocks: Vec<Block>,
    ) -> Result<LastGoodBody, DbError> {
        let last = entries.checked_sub(1).and_then(|at| self.0.get(at));
        let last = last.ok_or_else(|| DbError::Internal(anyhow!("no such entry")))?;
        let point = point(last.generation, last.seq, last.writer)?;
        Ok(LastGoodBody {
            version: PageVersion::of(page, point),
            at: last.created_at.into(),
            blocks,
        })
    }
}
