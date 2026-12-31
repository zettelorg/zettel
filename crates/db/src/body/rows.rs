//! Writing the entries of a log, and whose the client ids in them are.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_collab::{BodyId, Brings, ClientRow, Row};

use super::Writer;
use super::column::{generation_column, seq_column};
use crate::DbError;
use crate::codec::decode;

/// Entries of several pages, taken apart into columns.
#[derive(Default)]
pub(super) struct RowColumns<'a> {
    workspaces: Vec<Uuid>,
    pages: Vec<Uuid>,
    generations: Vec<i32>,
    seqs: Vec<i64>,
    data: Vec<&'a [u8]>,
    authors: Vec<Option<Uuid>>,
    vias: Vec<Option<&'static str>>,
    tokens: Vec<Option<Uuid>>,
    are_new: Vec<bool>,
}

impl<'a> RowColumns<'a> {
    pub(super) fn add(&mut self, body: &BodyId, row: &'a Row) -> Result<(), DbError> {
        self.workspaces.push(body.workspace.0);
        self.pages.push(body.page.0);
        self.generations.push(generation_column(body.generation)?);
        self.seqs.push(seq_column(row.seq));
        self.data.push(row.update.as_bytes());
        self.authors.push(row.author.map(|author| author.0));
        self.vias.push(row.through.map(|it| it.via.as_str()));
        self.tokens.push(row.through.map(|it| it.token.0));
        self.are_new.push(match row.brings {
            Brings::New => true,
            Brings::Back => false,
        });
        Ok(())
    }

    /// The pages are locked and the numbers are free, so a row that is there is a bug, and an error.
    pub(super) async fn store(
        self,
        conn: &mut PgConnection,
        writer: &Writer,
    ) -> Result<(), DbError> {
        if self.seqs.is_empty() {
            return Ok(());
        }
        sqlx::query(
            // A token can be gone by now, and its name with it.
            "INSERT INTO page_doc_update (workspace_id, page_id, generation, seq, data, author_id, writer, via,
                                          token_name, is_new)
             SELECT u.workspace_id, u.page_id, u.generation, u.seq, u.data, u.author_id, $7, u.via,
                    (SELECT t.name FROM api_tokens t WHERE t.workspace_id = u.workspace_id AND t.id = u.token_id),
                    u.is_new
               FROM unnest($1::uuid[], $2::uuid[], $3::int[], $4::bigint[], $5::bytea[], $6::uuid[], $8::text[],
                           $9::uuid[], $10::bool[])
                      AS u (workspace_id, page_id, generation, seq, data, author_id, via, token_id, is_new)",
        )
        .bind(self.workspaces)
        .bind(self.pages)
        .bind(self.generations)
        .bind(self.seqs)
        .bind(self.data)
        .bind(self.authors)
        .bind(writer.epoch().0)
        .bind(self.vias)
        .bind(self.tokens)
        .bind(self.are_new)
        .execute(conn)
        .await?;
        Ok(())
    }
}

/// Client ids that write for the first time.
#[derive(Default)]
pub(super) struct ClientColumns {
    workspaces: Vec<Uuid>,
    pages: Vec<Uuid>,
    generations: Vec<i32>,
    clients: Vec<i64>,
    accounts: Vec<Uuid>,
}

impl ClientColumns {
    pub(super) fn add(&mut self, body: &BodyId, row: ClientRow) -> Result<(), DbError> {
        self.workspaces.push(body.workspace.0);
        self.pages.push(body.page.0);
        self.generations.push(generation_column(body.generation)?);
        self.clients.push(decode(row.client.get())?);
        self.accounts.push(row.account.0);
        Ok(())
    }

    pub(super) async fn store(self, conn: &mut PgConnection) -> Result<(), DbError> {
        if self.clients.is_empty() {
            return Ok(());
        }
        let new = sqlx::query(
            "INSERT INTO page_doc_client (workspace_id, page_id, generation, client_id, user_id)
             SELECT * FROM unnest($1::uuid[], $2::uuid[], $3::int[], $4::bigint[], $5::uuid[])
             ON CONFLICT (workspace_id, page_id, generation, client_id) DO NOTHING",
        )
        .bind(&self.workspaces)
        .bind(&self.pages)
        .bind(&self.generations)
        .bind(&self.clients)
        .bind(&self.accounts)
        .execute(&mut *conn)
        .await?;
        if new.rows_affected() < decode(self.clients.len())? {
            self.look_for_others(conn).await?;
        }
        Ok(())
    }

    /// The room refuses whoever joins with an id that somebody else has, so this finds nothing. If it does,
    /// what was typed is stored all the same: it is not the fault of whoever typed it.
    async fn look_for_others(self, conn: &mut PgConnection) -> Result<(), DbError> {
        let taken: Vec<(Uuid, i64)> = sqlx::query_as(
            "SELECT c.page_id, c.client_id
               FROM unnest($1::uuid[], $2::uuid[], $3::int[], $4::bigint[], $5::uuid[])
                    AS n (workspace_id, page_id, generation, client_id, user_id)
               JOIN page_doc_client c USING (workspace_id, page_id, generation, client_id)
              WHERE c.user_id <> n.user_id",
        )
        .bind(self.workspaces)
        .bind(self.pages)
        .bind(self.generations)
        .bind(self.clients)
        .bind(self.accounts)
        .fetch_all(conn)
        .await?;
        for (page, client) in taken {
            tracing::error!(%page, client, "somebody wrote under the client id of another account");
        }
        Ok(())
    }
}
