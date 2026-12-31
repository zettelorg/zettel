//! Which people the text of a page mentions, and who of them is still to be told of it.
//!
//! **Each mention is known by its id, and dealt with once.** The first time that the text of a page is read with a
//! mention in it, the mention gets its row in `page_mentions`, which stays as long as the page. The primary key holds
//! that there is no second one, so whatever becomes of the text afterwards, nothing makes the mention new again: not
//! another save, the same text read again, or a mention that is moved, taken away and put back.
//!
//! | `state`   | What it says                                                                              |
//! | --------- | ----------------------------------------------------------------------------------------- |
//! | `waiting` | somebody wrote it, and its person is told once it has stood for [`MENTION_WAITS`], or later when they can open the page (`telling.rs`) |
//! | `told`    | its person was told. The notification shows as long as the mention stands (`inbox_cte!`)  |
//! | `quiet`   | nobody is told, now or later                                                              |
//!
//! **Somebody is told only of what somebody else writes.** Who wrote a mention is what the log of the page says: the
//! first entry, of those since the text was read last, that writes something with its id ([`names_in`]). Without such
//! an entry the mention is quiet, and so everything that comes with a snapshot tells nobody by itself: a copy of a
//! page, an import, and a page that begins again. An entry that brings a version back says so of itself
//! ([`Brings::Back`]), and so does every entry from before mentions were told of.
//!
//! [`Brings::Back`]: zettel_collab::Brings::Back

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use futures_util::TryStreamExt as _;
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;
use zettel_api::{Block, BlockId, PageId, UserId};
use zettel_collab::Position;
use zettel_doc::blocks::{Mentioned, mentioned};
use zettel_doc::engine::names_in;

use crate::DbError;
use crate::body::{BodyRef, beside_others, generation_column, seq_column};
use crate::editor::EditedBy;
use crate::write::WorkspaceTx;

/// How long a mention stands in the text before its person is told of it: somebody who has picked the wrong name
/// takes it away again.
pub const MENTION_WAITS: Duration = Duration::from_mins(1);

/// How long after it was written somebody is still told of a mention who could not open the page at first: people write a
/// page, mention others in it, and share it then.
pub const MAY_BE_LET_IN: Duration = Duration::from_hours(7 * 24);

/// The mentions that the content of a page has.
#[derive(Debug, Default)]
pub(crate) struct Mentions(Vec<Mentioned>);

impl Mentions {
    pub(crate) fn of(blocks: &[Block]) -> Self {
        Self(mentioned(blocks))
    }

    fn columns(&self) -> (Vec<&str>, Vec<Uuid>) {
        let mentions = self.0.iter();
        mentions.map(|it| (it.id.as_str(), it.user.0)).unzip()
    }
}

/// The entries of the log between the content that was read last and the one that is read now.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Since {
    /// The generation and the entry of the content that was there. Zeros for a page that had none.
    pub(crate) from: (i32, i64),
    pub(crate) to: Position,
}

/// An entry of the log.
#[derive(FromRow)]
struct EntryRow {
    data: Vec<u8>,
    #[sqlx(flatten)]
    by: WrittenBy,
    is_new: bool,
}

/// Who wrote something, as an entry says it.
#[derive(Debug, Clone, FromRow)]
struct WrittenBy {
    author_id: Option<Uuid>,
    via: Option<String>,
    token_name: Option<String>,
}

/// Brings what is known of the mentions of a page to the content that was just stored, in the transaction that stores it,
/// which has the lock of the page. Returns the people whose inbox shows something else now: a mention that they
/// were told of has gone from the text, or is back.
pub(crate) async fn store_mentions(
    conn: &mut PgConnection,
    body: &BodyRef,
    since: Since,
    mentions: &Mentions,
) -> Result<Vec<UserId>, DbError> {
    let changed = store_which_stand(conn, body, mentions).await?;
    let new = unknown(conn, body, mentions).await?;
    if !new.is_empty() {
        let ids = new.iter().map(|it| it.id.clone()).collect();
        let writers = writers_of(conn, body, since, ids).await?;
        store_new(conn, body, &new, writers).await?;
    }
    Ok(changed)
}

/// Says of each mention that is known whether the text has it, for the person that it was for. One that waits begins to
/// wait anew when it is back.
async fn store_which_stand(
    conn: &mut PgConnection,
    body: &BodyRef,
    mentions: &Mentions,
) -> Result<Vec<UserId>, DbError> {
    let (ids, people) = mentions.columns();
    let changed: Vec<(Uuid, String)> = sqlx::query_as(
        "UPDATE page_mentions m
            SET stands = seen.stands,
                due_at = CASE WHEN m.state = 'waiting' AND seen.stands THEN now() + make_interval(secs => $5) END
           FROM (SELECT known.mention_id, has.id IS NOT NULL AS stands
                   FROM page_mentions known
                   LEFT JOIN unnest($3::text[], $4::uuid[]) AS has (id, person)
                          ON has.id = known.mention_id AND has.person = known.user_id
                  WHERE known.workspace_id = $1 AND known.page_id = $2) seen
          WHERE m.workspace_id = $1 AND m.page_id = $2 AND m.mention_id = seen.mention_id
            AND m.stands <> seen.stands
         RETURNING m.user_id, m.state",
    )
    .bind(body.workspace_id().0)
    .bind(body.page_id().0)
    .bind(ids)
    .bind(people)
    .bind(MENTION_WAITS.as_secs_f64())
    .fetch_all(conn)
    .await?;
    let told = changed.into_iter().filter(|(_, state)| state == "told");
    let told: BTreeSet<UserId> = told.map(|(person, _)| UserId(person)).collect();
    Ok(told.into_iter().collect())
}

/// Those that have no row yet.
async fn unknown<'a>(
    conn: &mut PgConnection,
    body: &BodyRef,
    Mentions(mentions): &'a Mentions,
) -> Result<Vec<&'a Mentioned>, DbError> {
    if mentions.is_empty() {
        return Ok(Vec::new());
    }
    let known: Vec<String> = sqlx::query_scalar(
        "SELECT mention_id FROM page_mentions WHERE workspace_id = $1 AND page_id = $2",
    )
    .bind(body.workspace_id().0)
    .bind(body.page_id().0)
    .fetch_all(conn)
    .await?;
    let known: BTreeSet<&str> = known.iter().map(String::as_str).collect();
    let new = mentions.iter().filter(|it| !known.contains(it.id.as_str()));
    Ok(new.collect())
}

/// Who wrote each of these mentions first, of the entries of `since`. Without one that nobody is told of, whoever wrote
/// it: see [`EntryRow::is_new`].
async fn writers_of(
    conn: &mut PgConnection,
    body: &BodyRef,
    since: Since,
    ids: BTreeSet<BlockId>,
) -> Result<BTreeMap<BlockId, WrittenBy>, DbError> {
    let mut entries = sqlx::query_as::<_, EntryRow>(
        "SELECT data, author_id, via, token_name, is_new FROM page_doc_update
          WHERE workspace_id = $1 AND page_id = $2
            AND (generation, seq) > ($3, $4) AND (generation, seq) <= ($5, $6)
          ORDER BY generation, seq",
    )
    .bind(body.workspace_id().0)
    .bind(body.page_id().0)
    .bind(since.from.0)
    .bind(since.from.1)
    .bind(generation_column(since.to.generation)?)
    .bind(seq_column(since.to.seq))
    .fetch(conn);
    let mut writers = BTreeMap::new();
    let mut wanted = Arc::new(ids);
    while !wanted.is_empty()
        && let Some(EntryRow { data, by, is_new }) = entries.try_next().await?
    {
        let asked = Arc::clone(&wanted);
        let named = beside_others(data.len(), move || Ok(names_in(&data, asked.as_ref()))).await?;
        if named.is_empty() {
            continue;
        }
        wanted = Arc::new(wanted.difference(&named).cloned().collect());
        if is_new {
            writers.extend(named.into_iter().map(|id| (id, by.clone())));
        }
    }
    Ok(writers)
}

async fn store_new(
    conn: &mut PgConnection,
    body: &BodyRef,
    new: &[&Mentioned],
    mut writers: BTreeMap<BlockId, WrittenBy>,
) -> Result<(), DbError> {
    let mut rows = NewRows::default();
    for mention in new {
        rows.add(body.page_id(), mention, writers.remove(&mention.id));
    }
    rows.store(conn, body.workspace_id().0).await
}

/// New mentions, taken apart into columns.
#[derive(Default)]
struct NewRows<'a> {
    pages: Vec<Uuid>,
    ids: Vec<&'a str>,
    people: Vec<Uuid>,
    authors: Vec<Option<Uuid>>,
    vias: Vec<Option<String>>,
    tokens: Vec<Option<String>>,
}

impl<'a> NewRows<'a> {
    /// `by`: who wrote it, if anybody is to be told of that. Nobody is told of what they have written themselves.
    fn add(&mut self, page: PageId, mention: &'a Mentioned, by: Option<WrittenBy>) {
        let by = by.filter(|by| by.author_id.is_some_and(|author| author != mention.user.0));
        let (author, via, token) = match by {
            Some(WrittenBy {
                author_id,
                via,
                token_name,
            }) => (author_id, via, token_name),
            None => (None, None, None),
        };
        self.pages.push(page.0);
        self.ids.push(mention.id.as_str());
        self.people.push(mention.user.0);
        self.authors.push(author);
        self.vias.push(via);
        self.tokens.push(token);
    }

    async fn store(self, conn: &mut PgConnection, workspace: Uuid) -> Result<(), DbError> {
        if self.ids.is_empty() {
            return Ok(());
        }
        sqlx::query(
            "INSERT INTO page_mentions (workspace_id, page_id, mention_id, user_id, state, due_at, waits_until,
                                        author_id, via, token_name)
             SELECT $1, new.page_id, new.id, new.person, CASE WHEN new.author IS NULL THEN 'quiet' ELSE 'waiting' END,
                    CASE WHEN new.author IS NOT NULL THEN now() + make_interval(secs => $8) END,
                    CASE WHEN new.author IS NOT NULL THEN now() + make_interval(secs => $9) END,
                    new.author, new.via, new.token
               FROM unnest($2::uuid[], $3::text[], $4::uuid[], $5::uuid[], $6::text[], $7::text[])
                      AS new (page_id, id, person, author, via, token)
             ON CONFLICT DO NOTHING",
        )
        .bind(workspace)
        .bind(self.pages)
        .bind(self.ids)
        .bind(self.people)
        .bind(self.authors)
        .bind(self.vias)
        .bind(self.tokens)
        .bind(MENTION_WAITS.as_secs_f64())
        .bind(MAY_BE_LET_IN.as_secs_f64())
        .execute(conn)
        .await?;
        Ok(())
    }
}

/// Where the first text of a page comes from, which has no entry in a log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Begins {
    /// The caller has written it. Whoever is mentioned in it is told, as of what is written later.
    Written,
    /// It was written somewhere else: a copy of another page, or an import. Nobody is told.
    Brought,
}

/// Stores the mentions of pages that begin with content, in the transaction that makes them.
pub(crate) async fn store_first_mentions(
    tx: &mut WorkspaceTx,
    text: Begins,
    pages: impl Iterator<Item = (PageId, &Mentions)>,
) -> Result<(), DbError> {
    let pages: Vec<_> = pages.filter(|(_, it)| !it.0.is_empty()).collect();
    if pages.is_empty() {
        return Ok(());
    }
    let by = match text {
        Begins::Written => Some(caller(tx).await?),
        Begins::Brought => None,
    };
    let mut rows = NewRows::default();
    for (page, Mentions(mentions)) in pages {
        for mention in mentions {
            rows.add(page, mention, by.clone());
        }
    }
    let workspace = tx.scope().workspace_id().0;
    rows.store(tx.conn(), workspace).await
}

/// The caller, as an entry of the log would name them.
async fn caller(tx: &mut WorkspaceTx) -> Result<WrittenBy, DbError> {
    let (author, via, token) = EditedBy::Caller.values(tx.scope());
    let token_name = sqlx::query_scalar(concat!("SELECT ", crate::editor::token_name!("$2")))
        .bind(tx.scope().workspace_id().0)
        .bind(token)
        .fetch_one(tx.conn())
        .await?;
    Ok(WrittenBy {
        author_id: Some(author),
        via: via.map(str::to_owned),
        token_name,
    })
}
