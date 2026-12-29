//! Threads and comments on pages, written with SQL alone.

use sqlx::PgPool;
use zettel_api::{
    CommentId, Inline, NotificationId, NotificationKind, PageId, ThreadId, WorkspaceId,
};

use super::pages::PageWorld;
use super::people::Actor;
use super::world::Fixture;
use crate::TestDb;

/// Text without marks, as the body of a comment.
#[must_use]
pub fn words(text: &str) -> Vec<Inline> {
    vec![Inline::Text {
        text: text.to_owned(),
        marks: Vec::new(),
    }]
}

/// Makes the threads and comments of one workspace.
#[derive(Debug, Clone, Copy)]
pub struct Comments<'a> {
    pool: &'a PgPool,
    workspace: WorkspaceId,
}

impl<'a> Comments<'a> {
    #[must_use]
    pub fn new(db: &'a TestDb, workspace: &Fixture) -> Self {
        Self {
            pool: db.pool(),
            workspace: workspace.id,
        }
    }

    /// A thread about the whole of `page`, which `by` begins with `line`.
    ///
    /// # Errors
    ///
    /// Fails if a statement does, like everything here.
    pub async fn thread(
        &self,
        page: PageId,
        by: &Actor,
        line: &[Inline],
    ) -> anyhow::Result<(ThreadId, CommentId)> {
        let thread = ThreadId::generate();
        sqlx::query(
            "INSERT INTO comment_threads (workspace_id, id, page_id, anchor, created_by)
             VALUES ($1, $2, $3, 'page', $4)",
        )
        .bind(self.workspace.0)
        .bind(thread.0)
        .bind(page.0)
        .bind(by.id.0)
        .execute(self.pool)
        .await?;
        Ok((thread, self.answer((page, thread), by, line).await?))
    }

    /// One more comment in a thread.
    ///
    /// # Errors
    ///
    /// Fails if the thread is not on that page.
    pub async fn answer(
        &self,
        (page, thread): (PageId, ThreadId),
        by: &Actor,
        line: &[Inline],
    ) -> anyhow::Result<CommentId> {
        let comment = CommentId::generate();
        sqlx::query(
            "INSERT INTO comments (workspace_id, id, page_id, thread_id, author_id, body)
             VALUES ($1, $2, $3, $4, $5, $6::jsonb)",
        )
        .bind(self.workspace.0)
        .bind(comment.0)
        .bind(page.0)
        .bind(thread.0)
        .bind(by.id.0)
        .bind(serde_json::to_string(line)?)
        .execute(self.pool)
        .await?;
        Ok(comment)
    }

    /// Tells `whom` of a comment that `by` wrote, with SQL alone: nobody asks here whether they can open the
    /// page, and so they may have been told of one that they cannot.
    ///
    /// # Errors
    ///
    /// Fails if `whom` is no member, or was told of this comment before.
    pub async fn tell(
        &self,
        (page, thread, comment): (PageId, ThreadId, CommentId),
        whom: &Actor,
        kind: NotificationKind,
        by: &Actor,
    ) -> anyhow::Result<NotificationId> {
        let id = sqlx::query_scalar(
            "INSERT INTO notifications
                    (workspace_id, id, user_id, kind, page_id, thread_id, comment_id, actor_id)
             VALUES ($1, uuidv7(), $2, $3, $4, $5, $6, $7) RETURNING id",
        )
        .bind(self.workspace.0)
        .bind(whom.id.0)
        .bind(kind.as_str())
        .bind(page.0)
        .bind(thread.0)
        .bind(comment.0)
        .bind(by.id.0)
        .fetch_one(self.pool)
        .await?;
        Ok(NotificationId(id))
    }

    /// `by` resolves a thread.
    ///
    /// # Errors
    ///
    /// Fails if the statement does.
    pub async fn resolve(&self, thread: ThreadId, by: &Actor) -> anyhow::Result<()> {
        sqlx::query(
            "UPDATE comment_threads SET state = 'resolved', resolved_by = $3, resolved_at = now()
              WHERE workspace_id = $1 AND id = $2",
        )
        .bind(self.workspace.0)
        .bind(thread.0)
        .bind(by.id.0)
        .execute(self.pool)
        .await?;
        Ok(())
    }
}

/// Threads on the pages of a [`PageWorld`].
///
/// ```text
/// extended     `open`: the member asks, and the guest answers
///              `resolved`: the owner mentions the guest and links to `restricted`; the member resolved it
/// restricted   `secret`: the member alone reads it, and wrote it
/// trashed      `old`: by the owner
/// ```
#[derive(Debug, Clone, Copy)]
pub struct CommentWorld {
    pub open: ThreadId,
    /// The first comment of `open`, by the member.
    pub question: CommentId,
    /// The second, by the guest.
    pub answer: CommentId,
    pub resolved: ThreadId,
    /// Its only comment, by the owner.
    pub resolved_comment: CommentId,
    pub secret: ThreadId,
    pub secret_comment: CommentId,
    pub old: ThreadId,
    pub old_comment: CommentId,
}

impl CommentWorld {
    /// What the member asks in `open`.
    pub const QUESTION: &'static str = "Is the cabin booked?";
    /// What the guest answers.
    pub const ANSWER: &'static str = "Since Tuesday.";
    /// What the owner wrote in `resolved`, before the mention and the link.
    pub const RESOLVED: &'static str = "Ask about the deposit: ";
    /// What only the member reads.
    pub const SECRET: &'static str = "Nobody hears of the raise before March.";
    /// What is on the page in the trash.
    pub const OLD: &'static str = "The ferry does not run in winter.";

    /// Comments on the pages of a workspace.
    ///
    /// # Errors
    ///
    /// Fails if a statement does.
    pub async fn create(
        db: &TestDb,
        workspace: &Fixture,
        pages: &PageWorld,
    ) -> anyhow::Result<Self> {
        let comments = Comments::new(db, workspace);
        let (owner, member, guest) = (&workspace.owner, &workspace.member, &workspace.guest);
        let extended = pages.extended;
        let (open, question) = comments
            .thread(extended, member, &words(Self::QUESTION))
            .await?;
        let answer = comments
            .answer((extended, open), guest, &words(Self::ANSWER))
            .await?;
        let mut line = words(Self::RESOLVED);
        line.push(Inline::Mention {
            id: None,
            user_id: guest.id,
        });
        line.push(Inline::PageLink {
            page_id: pages.restricted,
        });
        let (resolved, resolved_comment) = comments.thread(extended, owner, &line).await?;
        comments.resolve(resolved, member).await?;
        let (secret, secret_comment) = comments
            .thread(pages.restricted, member, &words(Self::SECRET))
            .await?;
        let (old, old_comment) = comments
            .thread(pages.trashed, owner, &words(Self::OLD))
            .await?;
        Ok(Self {
            open,
            question,
            answer,
            resolved,
            resolved_comment,
            secret,
            secret_comment,
            old,
            old_comment,
        })
    }
}
