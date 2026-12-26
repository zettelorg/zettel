//! What can still be read of a document of which some part is broken: the snapshot with the entries after it, or the
//! log alone.

use std::collections::VecDeque;

use futures_util::TryStreamExt as _;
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
struct DocRow {
    generation: i32,
    /// `None` if it has another hash than when it was stored, or Postgres cannot read it.
    snapshot: Option<Vec<u8>>,
    snapshot_seq: i64,
    snapshot_writer: Uuid,
    /// Of the page. When the snapshot was made is not known.
    updated_at: OffsetDateTime,
}

#[derive(FromRow)]
struct EntryRow {
    seq: i64,
    data: Vec<u8>,
    writer: Uuid,
    created_at: OffsetDateTime,
}

/// What is there of a document, and what was made of it when it could be read.
struct Remains {
    doc: DocRow,
    /// In their order, up to the first that Postgres cannot read.
    entries: Vec<EntryRow>,
    known: Option<LastGoodBody>,
}

/// With the snapshot, if Postgres can read it.
const WHOLE: &str = "SELECT d.generation, d.snapshot_seq, d.snapshot_writer, p.updated_at,
           CASE WHEN d.snapshot_sha256 = sha256(d.snapshot) THEN d.snapshot END AS snapshot
      FROM page_doc d JOIN pages p ON p.workspace_id = d.workspace_id AND p.id = d.page_id
     WHERE d.workspace_id = $1 AND d.page_id = $2";
const WITHOUT: &str = "SELECT d.generation, d.snapshot_seq, d.snapshot_writer, p.updated_at,
           NULL::bytea AS snapshot
      FROM page_doc d JOIN pages p ON p.workspace_id = d.workspace_id AND p.id = d.page_id
     WHERE d.workspace_id = $1 AND d.page_id = $2";

impl Db {
    /// The content of a damaged page from what is stored of its document, if that goes further than `known`, the
    /// best there is without it. The caller knows that the page is damaged. Whether that was written down makes no
    /// difference.
    ///
    /// A snapshot that is whole is read with the entries after it, up to the first that is missing or broken. That
    /// is all there is of most pages: old entries go after a week, and a copy or an imported page never had them.
    ///
    /// Without a snapshot there is the log alone. Not every document began empty, and then its log would leave out
    /// what was there before. So it is believed only if it gives the very blocks that were made from the document
    /// at an earlier entry. The first document of a page of which nothing can be read began empty.
    pub(super) async fn salvage(
        &self,
        body: &BodyRef,
        known: Option<LastGoodBody>,
    ) -> Result<Option<LastGoodBody>, DbError> {
        let Some(doc) = self.doc_of(body).await? else {
            return Ok(known);
        };
        let entries = self.entries_of(body, doc.generation).await?;
        let size = entries.iter().map(|row| row.data.len()).sum::<usize>()
            + doc.snapshot.as_ref().map_or(0, Vec::len);
        let remains = Remains {
            doc,
            entries,
            known,
        };
        let page = body.page;
        beside_others(size, move || remains.newest(page)).await
    }

    async fn doc_of(&self, body: &BodyRef) -> Result<Option<DocRow>, DbError> {
        let read = async |sql: &'static str| {
            let row = sqlx::query_as(sql).bind(body.workspace.0).bind(body.page.0);
            row.fetch_optional(&self.pool).await
        };
        match read(WHOLE).await {
            Err(error) if is_corrupted(&error) => Ok(read(WITHOUT).await?),
            row => Ok(row?),
        }
    }

    async fn entries_of(&self, body: &BodyRef, generation: i32) -> Result<Vec<EntryRow>, DbError> {
        let mut rows = sqlx::query_as(
            "SELECT seq, data, writer, created_at FROM page_doc_update
              WHERE workspace_id = $1 AND page_id = $2 AND generation = $3 ORDER BY seq",
        )
        .bind(body.workspace.0)
        .bind(body.page.0)
        .bind(generation)
        .fetch(&self.pool);
        let mut entries = Vec::new();
        loop {
            match rows.try_next().await {
                Ok(Some(row)) => entries.push(row),
                Ok(None) => return Ok(entries),
                // Those before it are here.
                Err(error) if is_corrupted(&error) => return Ok(entries),
                Err(error) => return Err(error.into()),
            }
        }
    }
}

/// A place in the history of a page.
#[derive(Debug, Clone, Copy)]
struct At {
    generation: i32,
    seq: i64,
    writer: Uuid,
    when: OffsetDateTime,
}

struct Found {
    at: At,
    blocks: Vec<Block>,
}

impl Remains {
    fn newest(self, page: PageId) -> Result<Option<LastGoodBody>, DbError> {
        let known = match &self.known {
            Some(good) => {
                let (generation, seq, _) = good.version.on(page).parts();
                Some((decode::<_, i32>(generation)?, i64::from(seq)))
            }
            None => None,
        };
        let earlier = match known {
            Some((generation, seq)) => (generation == self.doc.generation).then_some(seq),
            None => (self.doc.generation == generation_column(FIRST)?).then_some(0),
        };
        let found = self
            .with_snapshot()
            .or_else(|| self.log_alone(earlier?))
            .filter(|found| match known {
                Some(known) => known < (found.at.generation, found.at.seq),
                // An empty page is nothing that anybody could want back.
                None => !found.blocks.is_empty(),
            });
        let Some(Found { at, blocks }) = found else {
            return Ok(self.known);
        };
        let point = point(at.generation, at.seq, at.writer)?;
        Ok(Some(LastGoodBody {
            version: PageVersion::of(page, point),
            at: at.when.into(),
            blocks,
        }))
    }

    fn with_snapshot(&self) -> Option<Found> {
        let snapshot = self.doc.snapshot.as_deref()?;
        let begins = self.doc.snapshot_seq;
        let (blocks, last) = read_up_to_a_fault(Some(snapshot), self.after(begins))?;
        Some(Found {
            at: self.at(last),
            blocks,
        })
    }

    /// `earlier` is how far the document was when something was made of it, if it is known what that was.
    fn log_alone(&self, earlier: i64) -> Option<Found> {
        let entries = self.after(0);
        let until = usize::try_from(earlier).ok()?;
        let then = entries.iter().take(until).copied().collect();
        let then = read_blocks(None, &then);
        let known = self.known.as_ref().map_or(&[][..], |good| &good.blocks);
        if then.is_ok_and(|blocks| blocks != known) {
            return None;
        }
        let (blocks, last) = read_up_to_a_fault(None, entries)?;
        Some(Found {
            at: self.at(Some(last?)),
            blocks,
        })
    }

    /// The entries after this one, as far as none is missing.
    fn after(&self, seq: i64) -> VecDeque<&EntryRow> {
        let entries = self.entries.iter().skip_while(|row| row.seq <= seq);
        let whole = (seq + 1..).zip(entries);
        let whole = whole.take_while(|(expected, row)| row.seq == *expected);
        whole.map(|(_, row)| row).collect()
    }

    /// `None` is the end of the snapshot, whose entry may be there still and say when that was.
    fn at(&self, last: Option<&EntryRow>) -> At {
        let doc = &self.doc;
        let of_snapshot = || self.entries.iter().find(|row| row.seq == doc.snapshot_seq);
        let (seq, writer) = last.map_or((doc.snapshot_seq, doc.snapshot_writer), |row| {
            (row.seq, row.writer)
        });
        let when = last.or_else(of_snapshot);
        At {
            generation: doc.generation,
            seq,
            writer,
            when: when.map_or(doc.updated_at, |row| row.created_at),
        }
    }
}

/// What is on the page after these entries, and the last of them. The first that cannot be read is left out, with all
/// that come after it.
fn read_up_to_a_fault<'a>(
    snapshot: Option<&[u8]>,
    mut entries: VecDeque<&'a EntryRow>,
) -> Option<(Vec<Block>, Option<&'a EntryRow>)> {
    loop {
        match read_blocks(snapshot, &entries) {
            Ok(blocks) => return Some((blocks, entries.back().copied())),
            Err(LoadError::LogEntry { index, .. }) if index < entries.len() => {
                entries.truncate(index);
            }
            Err(_) => return None,
        }
    }
}

fn read_blocks(
    snapshot: Option<&[u8]>,
    entries: &VecDeque<&EntryRow>,
) -> Result<Vec<Block>, LoadError> {
    let stored = Stored {
        snapshot,
        log: entries.iter().map(|row| row.data.as_slice()).collect(),
    };
    let document = OctoEngine::load(ClientId::random(), &stored, engine_config())?;
    Ok(read(&document.tree()?))
}
