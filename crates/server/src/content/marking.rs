//! The mark of a comment thread on words of a page: the server puts it on for whoever starts the thread, and
//! takes it off when the thread is deleted.
//!
//! It is the one thing that somebody who may comment and not edit causes in the text of a page, and they choose
//! nothing of it but the two places that it lies between. The plan is [`Plan::mark`], which is one mark with
//! the limits of a comment and nothing else, in the server's own name: no row of the page has them for an
//! author, and the page is not edited by it.
//!
//! **A thread about words and its mark are one change.** [`start_thread_on`] is the one function that makes it:
//! the thread is written as one that is not there, the room marks the words, and what stores the mark makes
//! the thread be there in the same transaction ([`zettel_db::comments::PlacedThread`]). So afterwards both
//! are there or neither is, whoever stops waiting and whatever fails in between. The name of the change is
//! stored with the mark, so a request that comes twice marks once.

use tokio::sync::oneshot;
use zettel_api::{CommentBody, DocAnchor, PageId, Thread, ThreadTarget, WIRE_LIMITS};
use zettel_collab::{EditRefused, Plan, Planned};
use zettel_db::Scope;
use zettel_db::comments::LeftInText;
use zettel_doc::engine::{Anchor, TextRange};

use super::memory::turn_of;
use super::refused::{Reached, cannot_write, no_place, not_marked, refused};
use crate::AppState;
use crate::app_error::AppError;

/// About what the mark of one thread takes where it is stored: two ends for each piece of text that has it.
const MARK_BYTES: usize = WIRE_LIMITS.comment_range_texts * 200;

/// The words of a page that a new thread is about, as whoever asks has named them.
#[derive(Debug, Clone)]
pub(crate) struct Words {
    start: DocAnchor,
    end: DocAnchor,
}

impl Words {
    /// `None` for a thread about the whole page.
    pub(crate) fn of(target: &ThreadTarget) -> Option<Self> {
        match target {
            ThreadTarget::Page => None,
            ThreadTarget::Text { start, end } => Some(Self {
                start: start.clone(),
                end: end.clone(),
            }),
        }
    }

    /// The text between the two places, if they are places in a document at all. Whether this page has them,
    /// and what lies between them, its room says when it marks.
    fn range(&self) -> Result<TextRange, AppError> {
        let place = |anchor: &DocAnchor| Anchor::decode(&anchor.bytes()).ok();
        match (place(&self.start), place(&self.end)) {
            (Some(start), Some(end)) => Ok(TextRange { start, end }),
            (None, _) | (_, None) => Err(no_place()),
        }
    }
}

/// Starts a thread about words of a page with its first comment, for whoever may comment there, and returns
/// it once its words are marked and that is stored.
///
/// It goes on to its end when whoever asked stops waiting, so no thread is left that waits for a mark which
/// nobody asks for.
///
/// # Errors
///
/// As for [`zettel_db::Db::create_thread`]; `bad_request` about `target` for places that are none, for a range
/// without text that takes a comment and for more text than a comment may be about; `conflict` for places
/// that the page does not have, and for words that have as many threads as words may have. Then nothing was
/// stored. `outcome_unknown` if the page was closed while the mark was on its way.
pub(crate) async fn start_thread_on(
    state: &AppState,
    scope: &Scope,
    page: PageId,
    says: &CommentBody,
    words: Words,
) -> Result<Thread, AppError> {
    let (state, scope, says) = (state.clone(), scope.clone(), says.clone());
    // What waits for the last sockets when the server stops waits for this as well.
    let tasks = state.sockets().clone();
    let made = tasks.spawn(async move { start(&state, &scope, page, &says, &words).await });
    made.await.map_err(|gone| AppError::Internal(gone.into()))?
}

async fn start(
    state: &AppState,
    scope: &Scope,
    page: PageId,
    says: &CommentBody,
    words: &Words,
) -> Result<Thread, AppError> {
    let db = state.db();
    // Who may not comment here hears that, and nothing about the places that they sent.
    let access = db.page_to_comment(scope, page).await?;
    let range = words.range()?;
    if state.collab().store().is_none() {
        return Err(cannot_write());
    }
    let mut receipt = scope.receipt();
    if let Some(name) = receipt.name {
        receipt.turn = Some(Box::new(turn_of(state, name).await?));
    }
    let room = state.collab().open(access.body(), scope.user_id()).await;
    let room = room.map_err(|why| refused(why, Reached::Nothing))?;
    // Not before the page is open: that waits for a save which an earlier room, or server, has begun.
    db.is_new_edit(scope).await?;
    let spent = room.spend(MARK_BYTES);
    spent.map_err(|wait| AppError::RateLimited { wait })?;
    let placed = match db.place_thread(scope, page, says).await {
        Ok(placed) => placed,
        Err(error) => {
            room.give_back(MARK_BYTES);
            return Err(error.into());
        }
    };
    let (tell, told) = oneshot::channel();
    let plan = Plan::mark(placed.id(), range, receipt, move |planned| {
        // Whoever asked waits for the room first.
        let _ = tell.send(planned);
    });
    let refusal = match room.edit(plan).await {
        Ok(at) => return Ok(db.tell_placed(placed, at).0),
        Err(refusal) => refusal,
    };
    let was_made = matches!(told.await, Ok(Planned::Made));
    if was_made && matches!(refusal, EditRefused::Ended(_)) {
        // The room is gone with the mark on its way. If it was stored, the thread is there, and if not, it is
        // taken away once nothing can store it any more.
        return Err(refused(refusal, Reached::Save));
    }
    // The page is as if nobody had asked, so the thread is never there.
    room.give_back(MARK_BYTES);
    if let Err(error) = db.withdraw_thread(placed).await {
        let error = anyhow::Error::from(error);
        tracing::warn!(?error, page = ?page.0, "a thread that was not marked waits to be cleaned up");
    }
    Err(not_marked(refusal))
}

/// Takes the mark of a thread that was deleted off the words of its page, and waits for that. The thread is
/// gone in any case: if this fails, the mark stays as the mark of no thread, which nobody is shown anything
/// for, and the failure is logged.
pub(crate) async fn take_off(state: &AppState, scope: &Scope, left: LeftInText) {
    let (body, thread) = match left {
        LeftInText::Nothing => return,
        LeftInText::Mark { body, thread } => (body, thread),
    };
    let (rooms, author) = (state.clone(), scope.user_id());
    let taken = state.sockets().clone().spawn(async move {
        let room = rooms.collab().open(body, author).await?;
        room.edit(Plan::unmark(thread)).await
    });
    let page = body.page_id().0;
    match taken.await {
        Ok(Ok(_)) => {}
        Ok(Err(error)) => {
            let error = anyhow::Error::from(error);
            tracing::warn!(
                ?error,
                ?page,
                "the mark of a deleted comment thread stays in the text"
            );
        }
        Err(error) => {
            let error = anyhow::Error::from(error);
            tracing::warn!(
                ?error,
                ?page,
                "the mark of a deleted comment thread stays in the text"
            );
        }
    }
}
