//! Threads and comments as they are stored, and as one reader gets them.

use anyhow::anyhow;
use sqlx::FromRow;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, Comment, CommentAuthor, CommentBody, CommentId, CommentNames, CommentSaid, Limit,
    LinkedPage, NamedInComments, PageId, Person, Thread, ThreadAnchor, ThreadId, ThreadState,
    ThreadStatus, ThreadWithComments, Timestamp, UserId,
};
use zettel_doc::blocks::plain;
use zettel_doc::markdown::{Names, render_remark};

use crate::DbError;
use crate::codec::decode;
use crate::editor::How;

/// One comment as a statement gives it with `said_columns!`.
#[derive(FromRow)]
pub(crate) struct SaidRow {
    id: Uuid,
    author_id: Uuid,
    via: Option<String>,
    token_name: Option<String>,
    body: String,
    created_at: OffsetDateTime,
    edited_at: Option<OffsetDateTime>,
}

/// One comment as it is stored, before anybody in it is named.
#[derive(Debug)]
pub(crate) struct Stored {
    id: CommentId,
    author: UserId,
    how: How,
    /// Nothing if it cannot be read: see [`read_said`].
    said: Option<CommentBody>,
    created_at: Timestamp,
    edited_at: Option<Timestamp>,
}

/// One comment with its thread, and with what its reader may do on the page.
#[derive(FromRow)]
pub(super) struct Row {
    thread_id: Uuid,
    page_id: Uuid,
    anchor: String,
    quote: Option<String>,
    state: String,
    resolved_by: Option<Uuid>,
    resolved_at: Option<OffsetDateTime>,
    reader: i16,
    #[sqlx(flatten)]
    said: SaidRow,
    /// Which comment of the thread it is, from 1.
    nth: i64,
    /// How many comments the thread has.
    total: i64,
    /// Its place among the comments that were asked for, from 1. 0 for one that is here only because the
    /// thread begins or ends with it.
    listed: i64,
}

/// A thread before anybody in it is named, with the comments that were asked for, and with its first and its
/// last where the statement gives those. The oldest is first.
#[derive(Debug)]
pub(super) struct Kept {
    pub(super) id: ThreadId,
    page: PageId,
    anchor: ThreadAnchor,
    /// Who resolved it and when, if it is resolved.
    resolved: Option<(Option<UserId>, Timestamp)>,
    reader: AccessLevel,
    total: u32,
    comments: Vec<Said>,
}

#[derive(Debug)]
struct Said {
    stored: Stored,
    /// Whether the thread begins or ends with it.
    is_end: bool,
    listed: u32,
}

/// Reads what is stored as the body of a comment, if it is one.
pub(super) fn read_body(json: &str) -> Option<CommentBody> {
    serde_json::from_str(json).ok()
}

/// What is stored of a comment as plain text, for search. Nothing of one that is damaged.
pub(crate) fn plain_text(json: &str) -> Option<String> {
    Some(plain(read_body(json)?.as_slice()))
}

/// What a stored comment says. One that is damaged fails nobody's request: the comment says of itself that it
/// cannot be read, to everybody who reads the others, and `zettel verify` names it.
fn read_said(comment: CommentId, json: &str) -> Option<CommentBody> {
    let body = read_body(json);
    if body.is_none() {
        tracing::warn!(comment = %comment.0, "what is stored of a comment cannot be read");
    }
    body
}

/// What a comment says, for a reader who knows these names.
pub(super) fn told(body: Option<&CommentBody>, names: &Names) -> CommentSaid {
    match body {
        Some(text) => CommentSaid::Text {
            markdown: render_remark(text.as_slice(), names),
            text: text.clone(),
        },
        None => CommentSaid::Unreadable,
    }
}

impl Row {
    fn read(self) -> Result<(Kept, Said), DbError> {
        let state: ThreadState = decode(self.state.as_str())?;
        let resolved = match (state, self.resolved_at) {
            (ThreadState::Open, None) => None,
            (ThreadState::Resolved, Some(at)) => Some((self.resolved_by.map(UserId), at.into())),
            (ThreadState::Open, Some(_)) | (ThreadState::Resolved, None) => {
                return Err(DbError::Internal(anyhow!(
                    "a thread does not say when it was resolved, or is not resolved and says so"
                )));
            }
        };
        let quote = self.quote.map(decode).transpose()?;
        let thread = Kept {
            id: ThreadId(self.thread_id),
            page: PageId(self.page_id),
            anchor: decode_anchor(&self.anchor, quote)?,
            resolved,
            reader: decode(self.reader)?,
            total: decode(self.total)?,
            comments: Vec::new(),
        };
        let said = Said {
            stored: self.said.read()?,
            is_end: self.nth == 1 || self.nth == self.total,
            listed: decode(self.listed)?,
        };
        Ok((thread, said))
    }
}

impl SaidRow {
    /// The comment of this row. Words that cannot be read fail nothing: see [`read_said`].
    ///
    /// # Errors
    ///
    /// [`DbError::Internal`] for a program that the row names and this version does not know.
    pub(crate) fn read(self) -> Result<Stored, DbError> {
        let id = CommentId(self.id);
        Ok(Stored {
            id,
            author: UserId(self.author_id),
            how: How::read(self.via, self.token_name)?,
            said: read_said(id, &self.body),
            created_at: self.created_at.into(),
            edited_at: self.edited_at.map(Timestamp::from),
        })
    }
}

fn decode_anchor(
    kind: &str,
    quote: Option<zettel_api::CommentQuote>,
) -> Result<ThreadAnchor, DbError> {
    ThreadAnchor::from_row(kind, quote).map_err(|error| DbError::Internal(error.into()))
}

/// The threads of rows that come by thread, and by comment within each.
pub(super) fn gather(rows: Vec<Row>) -> Result<Vec<Kept>, DbError> {
    let mut threads: Vec<Kept> = Vec::new();
    for row in rows {
        let (mut thread, said) = row.read()?;
        match threads.last_mut() {
            Some(last) if last.id == thread.id => last.comments.push(said),
            Some(_) | None => {
                thread.comments.push(said);
                threads.push(thread);
            }
        }
    }
    Ok(threads)
}

/// Everybody and every page that these threads name: who wrote, who resolved, and what the comments say.
pub(super) fn named(threads: &[Kept]) -> CommentNames {
    let mut all = CommentNames::default();
    for thread in threads {
        all.people.extend(thread.resolved.and_then(|(by, _)| by));
        for said in &thread.comments {
            said.stored.name_into(&mut all);
        }
    }
    all
}

fn person(names: &Names, id: UserId) -> Option<Person> {
    let name = names.people.get(&id)?;
    Some(Person {
        user_id: id,
        display_name: name.clone(),
    })
}

/// Who wrote something and through what, for a reader who may do `reader` on its page. Whoever `names` does not have has
/// left.
pub(crate) fn author(names: &Names, id: UserId, how: How, reader: AccessLevel) -> CommentAuthor {
    match person(names, id) {
        Some(person) => CommentAuthor::Person {
            person,
            through: how.told_to(reader),
        },
        None => CommentAuthor::Gone,
    }
}

impl Stored {
    /// Adds whoever wrote it, whoever it mentions and the pages that it links to.
    pub(crate) fn name_into(&self, all: &mut CommentNames) {
        all.people.insert(self.author);
        // What cannot be read names nobody.
        if let Some(text) = &self.said {
            let CommentNames { people, pages } = text.named();
            all.people.extend(people);
            all.pages.extend(pages);
        }
    }

    /// The comment for a reader who may do `reader` on its page. Whoever `names` does not have is not named.
    /// This is the one place that makes a comment of what is stored.
    pub(crate) fn comment(&self, names: &Names, reader: AccessLevel) -> Comment {
        Comment {
            id: self.id,
            by: author(names, self.author, self.how.clone(), reader),
            said: told(self.said.as_ref(), names),
            created_at: self.created_at,
            edited_at: self.edited_at,
        }
    }
}

impl Kept {
    /// The thread for its reader. Whoever `names` does not have is not named.
    ///
    /// # Errors
    ///
    /// [`DbError::Internal`] for a thread without a comment, which no function here leaves behind.
    pub(super) fn thread(&self, names: &Names) -> Result<Thread, DbError> {
        let (Some(first), Some(last)) = (self.comments.first(), self.comments.last()) else {
            return Err(DbError::Internal(anyhow!("a thread has no comment")));
        };
        let replies = self.total.saturating_sub(1);
        Ok(Thread {
            id: self.id,
            page_id: self.page,
            anchor: self.anchor.clone(),
            status: match self.resolved {
                None => ThreadStatus::Open,
                Some((by, at)) => ThreadStatus::Resolved {
                    by: by.and_then(|by| person(names, by)),
                    at,
                },
            },
            first: first.stored.comment(names, self.reader),
            replies,
            last: (replies > 0).then(|| last.stored.comment(names, self.reader)),
        })
    }

    /// Keeps as many of the comments that were asked for as a part has, and the two that the thread begins and ends with.
    /// If more were asked for, it says with which comment the part ends that is left.
    pub(super) fn cut(&mut self, limit: Limit<ThreadWithComments>) -> Option<CommentId> {
        let most = u32::from(limit.get());
        let (mut end, mut is_longer) = (None, false);
        for said in &mut self.comments {
            if said.listed > most {
                is_longer = true;
                said.listed = 0;
            } else if said.listed > 0 {
                end = Some(said.stored.id);
            }
        }
        self.comments.retain(|said| said.is_end || said.listed > 0);
        end.filter(|_| is_longer)
    }

    /// The comments that were asked for, oldest first.
    pub(super) fn comments(&self, names: &Names) -> Vec<Comment> {
        let comments = self.comments.iter().filter(|said| said.listed > 0);
        comments
            .map(|said| said.stored.comment(names, self.reader))
            .collect()
    }
}

/// Everybody and every page in `names`, as an answer has them.
pub(crate) fn shown(names: &Names) -> NamedInComments {
    let people = names.people.iter().map(|(id, name)| Person {
        user_id: *id,
        display_name: name.clone(),
    });
    let pages = names.pages.iter().map(|(id, title)| LinkedPage {
        page_id: *id,
        title: title.clone(),
    });
    NamedInComments {
        people: people.collect(),
        pages: pages.collect(),
    }
}
