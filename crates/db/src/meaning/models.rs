//! Which model reads the pages: the one that comes with the server, or one that an admin of the server has chosen over a
//! connection of the assistant. And what becomes of the numbers of the one before.

use sqlx::{FromRow, PgConnection};
use uuid::Uuid;
use zettel_api::{AiConnectionId, AiModelName, PageId, WorkspaceId};
use zettel_meaning::{MadeBy, Size};

use super::standing::Goes;
use crate::assistant::{StoredConnection, connection_of};
use crate::codec::decode;
use crate::principal::still_admin;
use crate::write::{WriteTx, retry};
use crate::{Actor, Db, DbError, InstanceAdmin, InstanceAudit, Refusal, WorkspaceSignal};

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

/// Who reads the pages, and whose numbers can go on answering where that one has not read everything yet: see
/// [`Standing`](super::Standing).
#[derive(Debug, Clone)]
pub struct PageReaders {
    pub now: PageReader,
    /// The newest first.
    pub earlier: Vec<PageReader>,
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

/// The series of the model that comes with the server.
const BUILT_IN: Uuid = Uuid::nil();

#[derive(FromRow)]
struct Row {
    connection_id: Option<Uuid>,
    model: Option<String>,
    series: Uuid,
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
            series: self.series,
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
        "SELECT connection_id, model, series, numbers, sends_numbers, before_question, before_page, longest, least,
                sample, english_alone FROM meaning_models ORDER BY chosen DESC",
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut found = Vec::new();
    for row in rows {
        found.extend(reader(conn, row).await?);
    }
    let mut found = found.into_iter();
    let now = found.next().unwrap_or(PageReader::BuiltIn);
    let earlier = match now {
        // Nothing goes to the address of anybody any more.
        PageReader::BuiltIn => Vec::new(),
        PageReader::Theirs(_) => found.collect(),
    };
    Ok(PageReaders { now, earlier })
}

/// Whether `was` may go on answering when `next` reads. Each question is sent to it then, so it has to be where an admin wants
/// the text to go: here, or where it goes from now on.
fn goes_on(was: &PageReader, next: &StoredConnection) -> bool {
    match was {
        PageReader::BuiltIn => true,
        PageReader::Theirs(was) => was.connection.origin == next.origin,
    }
}

async fn forget(conn: &mut PgConnection, series: &[Uuid]) -> Result<(), DbError> {
    sqlx::query("DELETE FROM meaning_models WHERE series = ANY($1)")
        .bind(series)
        .execute(conn)
        .await?;
    Ok(())
}

fn series_of(reader: &PageReader) -> Uuid {
    match reader {
        PageReader::BuiltIn => BUILT_IN,
        PageReader::Theirs(model) => model.tried.series,
    }
}

async fn store(
    conn: &mut PgConnection,
    connection: AiConnectionId,
    tried: &TriedModel,
) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO meaning_models (connection_id, model, series, numbers, sends_numbers, before_question, before_page, longest,
                                     least, sample, english_alone)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
    )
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

/// For whoever changes a connection so that what is sent there goes to somebody else, or takes it away: nobody has said that the
/// text of pages may. If the model that reads is there, the one that comes with the server reads again, and not another one
/// that an admin has given up: then it is `true`, and belongs in the log.
pub(crate) async fn forget_models_of(
    tx: &mut WriteTx,
    connection: AiConnectionId,
) -> Result<bool, DbError> {
    let was_reading: bool = sqlx::query_scalar(
        "SELECT coalesce((SELECT connection_id = $1 FROM meaning_models ORDER BY chosen DESC LIMIT 1), FALSE)",
    )
    .bind(connection.0)
    .fetch_one(tx.conn())
    .await?;
    let gone = sqlx::query(
        "DELETE FROM meaning_models WHERE connection_id = $1
             OR $1 = (SELECT connection_id FROM meaning_models ORDER BY chosen DESC LIMIT 1)",
    )
    .bind(connection.0)
    .execute(tx.conn())
    .await?;
    if gone.rows_affected() > 0 {
        tell_everybody(tx).await?;
    }
    Ok(was_reading)
}

/// Where the text of the pages goes is another place now, and every workspace is told: somebody may be reading it at this moment.
async fn tell_everybody(tx: &mut WriteTx) -> Result<(), DbError> {
    let all: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM workspaces WHERE deleted_at IS NULL")
        .fetch_all(tx.conn())
        .await?;
    for workspace in all {
        tx.signal_in(WorkspaceId(workspace), WorkspaceSignal::WorkspaceChanged);
    }
    Ok(())
}

/// What is about to be sent to the model of somebody else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToSend {
    /// What somebody looks for, or a made-up text.
    NoPage,
    /// A part of this page.
    OfPage(WorkspaceId, PageId),
}

/// Whether it may go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MayGo {
    Yes,
    /// The page is in the trash or gone, or its space is closed to the assistant by now.
    NotThisPage,
    /// Nobody wants anything to go to this model any more.
    NotThere,
}

fn stored(models: &[MadeBy]) -> Vec<Vec<u8>> {
    models.iter().map(|it| it.to_stored().to_vec()).collect()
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
        let PageReaders { now, earlier } = readers(tx.conn()).await?;
        let was: Vec<PageReader> = std::iter::once(now).chain(earlier).collect();
        match chosen {
            None => {
                let all: Vec<Uuid> = was.iter().map(series_of).collect();
                forget(tx.conn(), &all).await?;
            }
            Some((connection, tried)) => {
                let ended = was.iter().filter(|it| !goes_on(it, connection));
                // It goes, and comes again as the last one.
                let ended = ended.map(series_of).chain([tried.series]);
                forget(tx.conn(), &ended.collect::<Vec<_>>()).await?;
                // Before the first one of somebody else it was the one that comes with the server.
                sqlx::query(
                    "INSERT INTO meaning_models (series)
                     SELECT $1 WHERE NOT EXISTS (SELECT 1 FROM meaning_models) AND $2",
                )
                .bind(BUILT_IN)
                .bind(matches!(was.as_slice(), [PageReader::BuiltIn]))
                .execute(tx.conn())
                .await?;
                store(tx.conn(), connection.id, tried).await?;
            }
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
        tell_everybody(&mut tx).await?;
        tx.commit().await?;
        Ok(now)
    }

    /// Whether this may be sent to the model of this series now. Ask before each request: an admin of the server can have turned to
    /// another one, and somebody can have closed the space of the page.
    ///
    /// # Errors
    ///
    /// Fails if the query fails. Then nothing goes.
    pub async fn may_go(&self, series: Uuid, what: ToSend) -> Result<MayGo, DbError> {
        let (workspace, page) = match what {
            ToSend::NoPage => (None, None),
            ToSend::OfPage(workspace, page) => (Some(workspace.0), Some(page.0)),
        };
        let (is_wanted, is_open): (bool, bool) = sqlx::query_as(concat!(
            "SELECT EXISTS (SELECT 1 FROM meaning_models WHERE series = $1 AND connection_id IS NOT NULL),
                    $3::uuid IS NULL OR EXISTS (
                      SELECT 1 FROM pages p
                        JOIN workspaces w ON w.id = p.workspace_id AND w.deleted_at IS NULL
                        JOIN spaces s ON s.workspace_id = p.workspace_id AND s.id = p.space_id
                       WHERE p.workspace_id = $2 AND p.id = $3 AND p.trashed_at IS NULL AND ",
            crate::assistant::is_open!("s"),
            ")"
        ))
        .bind(series)
        .bind(workspace)
        .bind(page)
        .fetch_one(&self.pool)
        .await?;
        Ok(match (is_wanted, is_open) {
            (false, _) => MayGo::NotThere,
            (true, false) => MayGo::NotThisPage,
            (true, true) => MayGo::Yes,
        })
    }

    /// Which of these models have read a workspace to its end: for [`Standing::new`](super::Standing::new).
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn workspaces_done(
        &self,
        models: &[MadeBy],
    ) -> Result<Vec<(WorkspaceId, MadeBy)>, DbError> {
        let found: Vec<(Uuid, Vec<u8>)> = sqlx::query_as(
            "SELECT d.workspace_id, d.made_by FROM meaning_done d
               JOIN workspaces w ON w.id = d.workspace_id AND w.deleted_at IS NULL WHERE d.made_by = ANY($1)",
        )
        .bind(stored(models))
        .fetch_all(&self.pool)
        .await?;
        let model = |mark: &[u8]| models.iter().find(|it| it.to_stored() == *mark).copied();
        let found = found.into_iter();
        Ok(found
            .filter_map(|(workspace, mark)| Some((WorkspaceId(workspace), model(&mark)?)))
            .collect())
    }

    /// This model has read a workspace to its end.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn note_workspace_done(
        &self,
        workspace: WorkspaceId,
        made_by: MadeBy,
    ) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO meaning_done (workspace_id, made_by)
             SELECT id, $2 FROM workspaces WHERE id = $1 AND deleted_at IS NULL ON CONFLICT DO NOTHING",
        )
        .bind(workspace.0)
        .bind(&made_by.to_stored()[..])
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Takes away some of what may go in a workspace. Says whether there can be more.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn forget_other_page_readers(
        &self,
        workspace: WorkspaceId,
        goes: &Goes,
    ) -> Result<bool, DbError> {
        const AT_ONCE: i64 = 200;
        // Whether whoever is among these goes, or everybody else.
        let (named, go) = match goes {
            Goes::AllBut(kept) => (stored(kept), false),
            Goes::Only(gone) => (stored(gone), true),
        };
        // First of all: whoever chooses such a model again must not take what is left for everything.
        sqlx::query(
            "DELETE FROM meaning_done WHERE workspace_id = $1 AND (made_by = ANY($2)) = $3",
        )
        .bind(workspace.0)
        .bind(&named)
        .bind(go)
        .execute(&self.pool)
        .await?;
        let gone = sqlx::query(
            "DELETE FROM page_meaning WHERE ctid = ANY(ARRAY(
               SELECT ctid FROM page_meaning WHERE workspace_id = $1 AND (made_by = ANY($2)) = $3 LIMIT $4))",
        )
        .bind(workspace.0)
        .bind(&named)
        .bind(go)
        .bind(AT_ONCE)
        .execute(&self.pool)
        .await?;
        Ok(gone.rows_affected() > 0)
    }

    /// Nobody needs these any more. The one that was chosen last stays, also if somebody has chosen it a moment ago.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn end_page_readers(&self, readers: &[&PageReader]) -> Result<(), DbError> {
        let series: Vec<Uuid> = readers.iter().map(|it| series_of(it)).collect();
        sqlx::query(
            "DELETE FROM meaning_models WHERE series = ANY($1)
                AND chosen < (SELECT max(chosen) FROM meaning_models)",
        )
        .bind(series)
        .execute(&self.pool)
        .await?;
        Ok(())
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
