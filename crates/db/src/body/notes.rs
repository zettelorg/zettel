//! The notes of text that was deleted unseen and is not on the page again yet.

use std::ops::Range;

use anyhow::{Context as _, ensure};
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;
use zettel_collab::{BodyId, Note, NoteChange, NoteKey};
use zettel_doc::engine::{ClientId, UnseenText};

use super::BodyRef;
use super::column::generation_column;
use crate::DbError;
use crate::codec::decode;

#[derive(FromRow)]
struct NoteRow {
    client_id: i64,
    clock: i64,
    starts: Vec<i64>,
    ends: Vec<i64>,
    text: Vec<u8>,
    element: Option<Vec<u8>>,
    block_id: Option<Vec<u8>>,
    after_block_id: Option<Vec<u8>>,
}

/// Words that came from a document, so they are UTF-8. If they are not any more, what is left of them is
/// better than a page that cannot be opened.
fn words(column: &[u8]) -> String {
    String::from_utf8_lossy(column).into_owned()
}

impl NoteRow {
    fn decode(self) -> anyhow::Result<Note> {
        ensure!(self.starts.len() == self.ends.len(), "half a range");
        let clock = |column: i64| u64::try_from(column).context("a clock below zero");
        let ranges = self.starts.into_iter().zip(self.ends);
        let clocks: anyhow::Result<Vec<Range<u64>>> = ranges
            .map(|(start, end)| Ok(clock(start)?..clock(end)?))
            .collect();
        let client = ClientId::new(clock(self.client_id)?).context("not a client id")?;
        Ok(Note {
            key: NoteKey {
                client,
                clock: clock(self.clock)?,
            },
            text: UnseenText {
                client,
                clocks: clocks?,
                text: words(&self.text),
                element: self.element.as_deref().map(words),
                block: self.block_id.as_deref().map(words),
                after: self.after_block_id.as_deref().map(words),
            },
        })
    }
}

/// In the order in which they were found.
pub(super) async fn load(conn: &mut PgConnection, body: &BodyId) -> Result<Vec<Note>, DbError> {
    let rows: Vec<NoteRow> = sqlx::query_as(
        "SELECT client_id, clock, starts, ends, text, element, block_id, after_block_id
           FROM page_doc_unseen
          WHERE workspace_id = $1 AND page_id = $2 AND generation = $3
          ORDER BY found_at, client_id, clock",
    )
    .bind(body.workspace.0)
    .bind(body.page.0)
    .bind(generation_column(body.generation)?)
    .fetch_all(conn)
    .await?;
    let notes = rows.into_iter().map(NoteRow::decode);
    notes
        .collect::<anyhow::Result<_>>()
        .map_err(DbError::Internal)
}

/// What several batches do to notes, taken apart into columns.
#[derive(Default)]
pub(super) struct NoteColumns<'a> {
    kept: Kept<'a>,
    gone: Keys,
}

#[derive(Default)]
struct Keys {
    workspaces: Vec<Uuid>,
    pages: Vec<Uuid>,
    generations: Vec<i32>,
    clients: Vec<i64>,
    clocks: Vec<i64>,
}

#[derive(Default)]
struct Kept<'a> {
    keys: Keys,
    texts: Vec<&'a [u8]>,
    elements: Vec<Option<&'a [u8]>>,
    blocks: Vec<Option<&'a [u8]>>,
    after: Vec<Option<&'a [u8]>>,
    /// The ranges of all notes in one row, and which note each belongs to, counted from 1.
    of_note: Vec<i64>,
    starts: Vec<i64>,
    ends: Vec<i64>,
}

impl Keys {
    fn push(&mut self, body: &BodyId, key: NoteKey) -> Result<(), DbError> {
        self.workspaces.push(body.workspace.0);
        self.pages.push(body.page.0);
        self.generations.push(generation_column(body.generation)?);
        self.clients.push(decode(key.client.get())?);
        self.clocks.push(decode(key.clock)?);
        Ok(())
    }
}

impl<'a> NoteColumns<'a> {
    pub(super) fn add(&mut self, body: &BodyId, change: &'a NoteChange) -> Result<(), DbError> {
        match change {
            // Nothing is left of it that could be put back. The table takes no such note, and the page
            // would never be saved again.
            NoteChange::Keep(note) if note.text.clocks.is_empty() => self.gone.push(body, note.key),
            NoteChange::Keep(note) => self.kept.push(body, note),
            NoteChange::Forget(key) => self.gone.push(body, *key),
        }
    }

    pub(super) async fn store(self, conn: &mut PgConnection) -> Result<(), DbError> {
        if !self.gone.clients.is_empty() {
            self.gone.delete(conn).await?;
        }
        if !self.kept.texts.is_empty() {
            self.kept.store(conn).await?;
        }
        Ok(())
    }
}

impl<'a> Kept<'a> {
    fn push(&mut self, body: &BodyId, note: &'a Note) -> Result<(), DbError> {
        let UnseenText {
            client: _,
            clocks,
            text,
            element,
            block,
            after,
        } = &note.text;
        self.keys.push(body, note.key)?;
        self.texts.push(text.as_bytes());
        self.elements.push(element.as_deref().map(str::as_bytes));
        self.blocks.push(block.as_deref().map(str::as_bytes));
        self.after.push(after.as_deref().map(str::as_bytes));
        for range in clocks {
            self.of_note.push(decode(self.texts.len())?);
            self.starts.push(decode(range.start)?);
            self.ends.push(decode(range.end)?);
        }
        Ok(())
    }

    /// A note that is there already gets the text that is left. It stays as old as it was.
    async fn store(self, conn: &mut PgConnection) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO page_doc_unseen (workspace_id, page_id, generation, client_id, clock, starts,
                                          ends, text, element, block_id, after_block_id)
             SELECT n.workspace_id, n.page_id, n.generation, n.client_id, n.clock, r.starts, r.ends,
                    n.text, n.element, n.block_id, n.after_block_id
               FROM unnest($1::uuid[], $2::uuid[], $3::int[], $4::bigint[], $5::bigint[], $6::bytea[],
                           $7::bytea[], $8::bytea[], $9::bytea[]) WITH ORDINALITY
                    AS n (workspace_id, page_id, generation, client_id, clock, text, element, block_id,
                          after_block_id, number)
               JOIN (SELECT note, array_agg(first ORDER BY place) AS starts,
                            array_agg(past ORDER BY place) AS ends
                       FROM unnest($10::bigint[], $11::bigint[], $12::bigint[]) WITH ORDINALITY
                            AS r (note, first, past, place)
                      GROUP BY note) r ON r.note = n.number
             ON CONFLICT (workspace_id, page_id, generation, client_id, clock) DO UPDATE
                SET starts = EXCLUDED.starts, ends = EXCLUDED.ends, text = EXCLUDED.text,
                    element = EXCLUDED.element, block_id = EXCLUDED.block_id,
                    after_block_id = EXCLUDED.after_block_id",
        )
        .bind(self.keys.workspaces)
        .bind(self.keys.pages)
        .bind(self.keys.generations)
        .bind(self.keys.clients)
        .bind(self.keys.clocks)
        .bind(self.texts)
        .bind(self.elements)
        .bind(self.blocks)
        .bind(self.after)
        .bind(self.of_note)
        .bind(self.starts)
        .bind(self.ends)
        .execute(conn)
        .await?;
        Ok(())
    }
}

impl Keys {
    async fn delete(self, conn: &mut PgConnection) -> Result<(), DbError> {
        sqlx::query(
            "DELETE FROM page_doc_unseen
              WHERE (workspace_id, page_id, generation, client_id, clock) IN (
                    SELECT * FROM unnest($1::uuid[], $2::uuid[], $3::int[], $4::bigint[], $5::bigint[]))",
        )
        .bind(self.workspaces)
        .bind(self.pages)
        .bind(self.generations)
        .bind(self.clients)
        .bind(self.clocks)
        .execute(conn)
        .await?;
        Ok(())
    }
}

/// Takes the open notes of a document that cannot be read along to the one in its place: nobody has decided
/// to delete that text, and its authors were told that it is saved.
pub(super) async fn carry_over(
    conn: &mut PgConnection,
    (body, old, new): (&BodyRef, i32, i32),
) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE page_doc_unseen SET generation = $4
          WHERE workspace_id = $1 AND page_id = $2 AND generation = $3",
    )
    .bind(body.workspace.0)
    .bind(body.page.0)
    .bind(old)
    .bind(new)
    .execute(conn)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use zettel_api::{PageId, WorkspaceId};

    use super::*;
    use crate::body::open::FIRST;

    /// The table refuses such a note, and the save with it: again and again, and the page is never saved.
    #[test]
    fn a_note_of_which_nothing_is_left_is_deleted() {
        let client = ClientId::new(7).unwrap();
        let key = NoteKey { client, clock: 5 };
        let note = |clocks| Note {
            key,
            text: UnseenText {
                client,
                clocks,
                text: String::new(),
                element: None,
                block: None,
                after: None,
            },
        };
        let body = BodyId {
            workspace: WorkspaceId::generate(),
            page: PageId::generate(),
            generation: FIRST,
        };
        let (empty, whole) = (note(Vec::new()), note(vec![5..6, 2..4]));
        let (empty, whole) = (NoteChange::Keep(empty), NoteChange::Keep(whole));
        let mut columns = NoteColumns::default();
        columns.add(&body, &empty).unwrap();
        assert_eq!(
            (columns.gone.clocks.len(), columns.kept.texts.len()),
            (1, 0)
        );
        columns.add(&body, &whole).unwrap();
        assert_eq!(
            (columns.gone.clocks.len(), columns.kept.texts.len()),
            (1, 1)
        );
        assert_eq!(
            columns.kept.starts,
            [5, 2],
            "in the order in which they read"
        );
    }
}
