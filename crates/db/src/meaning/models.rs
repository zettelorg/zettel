//! Which model reads the pages: the one that comes with the server, or one that an admin of the server has chosen over a
//! connection of the assistant. And what becomes of the numbers of the one before.

use sqlx::{FromRow, PgConnection};
use uuid::Uuid;
use zettel_api::{AiConnectionId, AiModelName, WorkspaceId};
use zettel_meaning::{MadeBy, Size};

use crate::assistant::{StoredConnection, connection_of};
use crate::codec::decode;
use crate::principal::still_admin;
use crate::write::{WriteTx, retry};
use crate::{Actor, Db, DbError, InstanceAdmin, InstanceAudit, Refusal};

/// How a model is asked, and what was found out about it.
#[derive(Debug, Clone, PartialEq)]
pub struct TriedModel {
    pub model: AiModelName,
    /// Stands for the model as it was when it was tried.
    pub series: Uuid,
    pub size: Size,
    /// Whether it has to be asked for so many numbers, because it would give others by itself.
    pub sends_size: bool,
    pub before_question: String,
    pub before_page: String,
    /// The longest text that it reads to its end, in characters. `None` if that is every piece.
    pub longest: Option<u32>,
    /// The least cosine of a page that is near.
    pub least: f32,
    /// What it made of a fixed text.
    pub sample: Vec<u8>,
    pub english_alone: bool,
}

impl TriedModel {
    #[must_use]
    pub fn made_by(&self) -> MadeBy {
        MadeBy::model(self.size, &[&self.series.to_string()])
    }
}

/// A model that somebody else runs, and the way there. Whoever has one may send the text of pages to it: an admin of the server
/// has said so, for the address that the connection has.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ModelOfPages {
    pub connection: StoredConnection,
    pub tried: TriedModel,
}

#[derive(Debug, Clone)]
pub enum PageReader {
    /// The one that comes with the server.
    BuiltIn,
    Theirs(Box<ModelOfPages>),
}

/// Who reads the pages, and whose numbers go on answering where that one has not read everything yet.
#[derive(Debug, Clone)]
pub struct PageReaders {
    pub now: PageReader,
    pub before: Option<PageReader>,
}

/// Which pages are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadSpaces {
    /// By the model that comes with the server.
    All,
    /// By any other: a space that is closed to the assistant is closed to it as well.
    OpenToAi,
}

impl ReadSpaces {
    pub(super) fn are_all(self) -> bool {
        match self {
            Self::All => true,
            Self::OpenToAi => false,
        }
    }
}

const NOW: &str = "now";
const BEFORE: &str = "before";

#[derive(FromRow)]
struct Row {
    role: String,
    connection_id: Option<Uuid>,
    model: Option<String>,
    series: Option<Uuid>,
    numbers: Option<i32>,
    sends_numbers: Option<bool>,
    before_question: Option<String>,
    before_page: Option<String>,
    longest: Option<i32>,
    least: Option<f32>,
    sample: Option<Vec<u8>>,
    english_alone: Option<bool>,
}

impl Row {
    fn tried(self) -> Result<TriedModel, DbError> {
        let missing = || DbError::Internal(anyhow::anyhow!("a model lacks a part"));
        let size = decode::<_, usize>(self.numbers.ok_or_else(missing)?)?;
        Ok(TriedModel {
            model: decode(self.model.ok_or_else(missing)?)?,
            series: self.series.ok_or_else(missing)?,
            size: Size::new(size).ok_or_else(missing)?,
            sends_size: self.sends_numbers.ok_or_else(missing)?,
            before_question: self.before_question.ok_or_else(missing)?,
            before_page: self.before_page.ok_or_else(missing)?,
            longest: self.longest.map(decode).transpose()?,
            least: self.least.ok_or_else(missing)?,
            sample: self.sample.ok_or_else(missing)?,
            english_alone: self.english_alone.ok_or_else(missing)?,
        })
    }
}

async fn reader(conn: &mut PgConnection, row: Row) -> Result<Option<PageReader>, DbError> {
    let Some(id) = row.connection_id else {
        return Ok(Some(PageReader::BuiltIn));
    };
    let connection = connection_of(conn, AiConnectionId(id)).await?;
    let Some(connection) = connection else {
        return Ok(None);
    };
    let tried = row.tried()?;
    Ok(Some(PageReader::Theirs(Box::new(ModelOfPages {
        connection,
        tried,
    }))))
}

async fn readers(conn: &mut PgConnection) -> Result<PageReaders, DbError> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT role, connection_id, model, series, numbers, sends_numbers, before_question, before_page, longest, least,
                sample, english_alone FROM meaning_models",
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut found = PageReaders {
        now: PageReader::BuiltIn,
        before: None,
    };
    for row in rows {
        let is_now = row.role == NOW;
        let reader = reader(conn, row).await?;
        match (is_now, reader) {
            (true, Some(reader)) => found.now = reader,
            (false, reader) => found.before = reader,
            (true, None) => {}
        }
    }
    // Nothing goes to the address of anybody any more.
    if let PageReader::BuiltIn = &found.now {
        found.before = None;
    }
    Ok(found)
}

/// Whether the numbers of `was` may go on answering when `next` takes over. Each question is sent to it then, so it has to be
/// where an admin wants the text to go: here, or where it goes from now on.
fn goes_on(was: &PageReader, next: Option<&StoredConnection>) -> bool {
    match (was, next) {
        (PageReader::BuiltIn, Some(_)) => true,
        (PageReader::BuiltIn | PageReader::Theirs(_), None) => false,
        (PageReader::Theirs(was), Some(next)) => was.connection.origin == next.origin,
    }
}

async fn store_before(conn: &mut PgConnection, before: &PageReader) -> Result<(), DbError> {
    match before {
        PageReader::BuiltIn => {
            sqlx::query("INSERT INTO meaning_models (role) VALUES ($1)")
                .bind(BEFORE)
                .execute(conn)
                .await?;
            Ok(())
        }
        PageReader::Theirs(model) => store(conn, BEFORE, model.connection.id, &model.tried).await,
    }
}

async fn store(
    conn: &mut PgConnection,
    role: &str,
    connection: AiConnectionId,
    tried: &TriedModel,
) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO meaning_models (role, connection_id, model, series, numbers, sends_numbers, before_question, before_page,
                                     longest, least, sample, english_alone)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
    )
    .bind(role)
    .bind(connection.0)
    .bind(tried.model.as_str())
    .bind(tried.series)
    .bind(decode::<_, i32>(tried.size.numbers())?)
    .bind(tried.sends_size)
    .bind(&tried.before_question)
    .bind(&tried.before_page)
    .bind(tried.longest.map(decode::<_, i32>).transpose()?)
    .bind(tried.least)
    .bind(&tried.sample)
    .bind(tried.english_alone)
    .execute(conn)
    .await?;
    Ok(())
}

async fn begin(tx: &mut WriteTx, admin: &InstanceAdmin) -> Result<(), DbError> {
    sqlx::query("SELECT 1 FROM instance_settings FOR UPDATE")
        .execute(tx.conn())
        .await?;
    still_admin(tx.conn(), admin).await
}

/// For whoever changes a connection so that what is sent there goes to somebody else: nobody has said that the text of pages may.
pub(crate) async fn forget_models_of(
    conn: &mut PgConnection,
    connection: AiConnectionId,
) -> Result<(), DbError> {
    sqlx::query("DELETE FROM meaning_models WHERE connection_id = $1")
        .bind(connection.0)
        .execute(conn)
        .await?;
    Ok(())
}

impl Db {
    /// Who reads the pages.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn page_readers(&self) -> Result<PageReaders, DbError> {
        let mut conn = self.pool.acquire().await?;
        readers(&mut conn).await
    }

    /// Has the pages read by another model from now on. `None` is the one that comes with the server. `tried_on` is the
    /// connection as it was when the model was tried.
    ///
    /// # Errors
    ///
    /// `forbidden` if `admin` is none any more, [`Refusal::NO_AI_CONNECTION`] if the connection is another one by now. Otherwise
    /// fails if a query fails.
    pub async fn choose_page_reader(
        &self,
        admin: &InstanceAdmin,
        chosen: Option<(&StoredConnection, &TriedModel)>,
    ) -> Result<PageReaders, DbError> {
        retry(|| self.choose_page_reader_once(admin, chosen)).await
    }

    async fn choose_page_reader_once(
        &self,
        admin: &InstanceAdmin,
        chosen: Option<(&StoredConnection, &TriedModel)>,
    ) -> Result<PageReaders, DbError> {
        let mut tx = self.write(admin).await?;
        begin(&mut tx, admin).await?;
        if let Some((tried_on, _)) = chosen {
            let now = connection_of(tx.conn(), tried_on.id).await?;
            if !now.is_some_and(|now| now.is_the_way_of(tried_on)) {
                return Err(Refusal::NO_AI_CONNECTION.into());
            }
        }
        let was = readers(tx.conn()).await?;
        let next = chosen.map(|(connection, _)| connection);
        let is_same = match (&was.now, chosen) {
            (PageReader::Theirs(was), Some((_, next))) => was.tried.made_by() == next.made_by(),
            (PageReader::BuiltIn, None) => true,
            (PageReader::BuiltIn, Some(_)) | (PageReader::Theirs(_), None) => false,
        };
        // While one model is exchanged for another one and a third is chosen, it is still the first that has read everything.
        let before = match (was.before, is_same) {
            (before, true) => before,
            (Some(before), false) => Some(before),
            (None, false) => Some(was.now),
        };
        let before = before.filter(|before| goes_on(before, next));
        sqlx::query("DELETE FROM meaning_models")
            .execute(tx.conn())
            .await?;
        if let Some((connection, tried)) = chosen {
            store(tx.conn(), NOW, connection.id, tried).await?;
        }
        if let Some(before) = &before {
            store_before(tx.conn(), before).await?;
        }
        let entry = match chosen {
            Some((connection, tried)) => InstanceAudit::MeaningModelChosen {
                connection: connection.id,
                model: &tried.model,
                origin: &connection.origin,
            },
            None => InstanceAudit::MeaningModelBuiltIn {
                by: admin.user_id(),
            },
        };
        entry
            .record(tx.conn(), Actor::Account(admin.user_id()))
            .await?;
        let now = readers(tx.conn()).await?;
        tx.commit().await?;
        Ok(now)
    }

    /// The workspaces of which this model has made something.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn workspaces_read_by(&self, made_by: MadeBy) -> Result<Vec<WorkspaceId>, DbError> {
        // One look for each workspace, and not at every page.
        let found: Vec<Uuid> = sqlx::query_scalar(
            "SELECT w.id FROM workspaces w WHERE w.deleted_at IS NULL AND EXISTS (
               SELECT 1 FROM page_meaning m WHERE m.workspace_id = w.id AND m.made_by = $1)",
        )
        .bind(&made_by.to_stored()[..])
        .fetch_all(&self.pool)
        .await?;
        Ok(found.into_iter().map(WorkspaceId).collect())
    }

    /// Nothing that `before` has made in this workspace is of use any more: the one after it has read all of it.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn forget_page_reader(
        &self,
        workspace: WorkspaceId,
        before: MadeBy,
    ) -> Result<(), DbError> {
        sqlx::query("DELETE FROM page_meaning WHERE workspace_id = $1 AND made_by = $2")
            .bind(workspace.0)
            .bind(&before.to_stored()[..])
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// No workspace needs the model before any more.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn end_page_reader_before(&self) -> Result<(), DbError> {
        sqlx::query("DELETE FROM meaning_models WHERE role = $1")
            .bind(BEFORE)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Takes away some of what was made by none of these. Says whether there can be more.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn forget_other_page_readers(&self, kept: &[MadeBy]) -> Result<bool, DbError> {
        const AT_ONCE: i64 = 500;
        let kept: Vec<Vec<u8>> = kept.iter().map(|it| it.to_stored().to_vec()).collect();
        let gone = sqlx::query(
            "DELETE FROM page_meaning m USING (
               SELECT workspace_id, page_id, made_by FROM page_meaning WHERE made_by <> ALL($1) LIMIT $2) AS other
              WHERE m.workspace_id = other.workspace_id AND m.page_id = other.page_id AND m.made_by = other.made_by",
        )
        .bind(kept)
        .bind(AT_ONCE)
        .execute(&self.pool)
        .await?;
        Ok(gone.rows_affected() > 0)
    }

    /// The spaces of a workspace that no model of somebody else reads.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn spaces_closed_to_ai(
        &self,
        workspace: WorkspaceId,
    ) -> Result<Vec<zettel_api::SpaceId>, DbError> {
        let closed = concat!(
            "SELECT s.id FROM spaces s WHERE s.workspace_id = $1 AND NOT ",
            crate::assistant::is_open!("s")
        );
        let closed: Vec<Uuid> = sqlx::query_scalar(closed)
            .bind(workspace.0)
            .fetch_all(&self.pool)
            .await?;
        Ok(closed.into_iter().map(zettel_api::SpaceId).collect())
    }
}
