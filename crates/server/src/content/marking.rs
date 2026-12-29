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
use zettel_db::approval::Marked;
use zettel_db::comments::{LeftInText, PlacedThread};
use zettel_db::{DbError, Scope};
use zettel_doc::engine::{Anchor, TextRange};

use super::memory::turn_of;
use super::refused::{Reached, cannot_write, no_place, not_marked, refused};
use crate::AppState;
use crate::app_error::AppError;
use crate::collab::OpenPage;

/// About what the mark of one thread takes where it is stored: two ends for each piece of text that has it.
const MARK_BYTES: usize = WIRE_LIMITS.comment_range_texts * 200;

/// The words of a page that a new thread is about, as whoever asks has named them. The two places are read
/// here, once, into what a room takes.
#[derive(Debug, Clone)]
pub(crate) enum Words {
    /// What lies between two places of a document. Whether this page has them, its room says.
    Between(TextRange),
    /// One of the two is no place in any document.
    Nowhere,
}

impl Words {
    /// `None` for a thread about the whole page.
    pub(crate) fn of(target: &ThreadTarget) -> Option<Self> {
        let place = |anchor: &DocAnchor| {
            let bytes = hex::decode(anchor.as_str()).ok()?;
            Anchor::decode(&bytes).ok()
        };
        match target {
            ThreadTarget::Page => None,
            ThreadTarget::Text { start, end } => Some(match (place(start), place(end)) {
                (Some(start), Some(end)) => Self::Between(TextRange { start, end }),
                (None, _) | (_, None) => Self::Nowhere,
            }),
        }
    }
}

/// How many words these pieces of text are, and how many characters: a text without spaces is one word.
fn count(pieces: &[String]) -> Marked {
    let words = pieces.iter().map(|piece| piece.split_whitespace().count());
    let characters = pieces.iter().map(|piece| piece.chars().count());
    Marked {
        words: u32::try_from(words.sum::<usize>()).unwrap_or(u32::MAX),
        characters: u32::try_from(characters.sum::<usize>()).unwrap_or(u32::MAX),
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
    let made = tasks.spawn(async move { start(&state, &scope, page, &says, words).await });
    made.await.map_err(|gone| AppError::Internal(gone.into()))?
}

async fn start(
    state: &AppState,
    scope: &Scope,
    page: PageId,
    says: &CommentBody,
    words: Words,
) -> Result<Thread, AppError> {
    let db = state.db();
    // Who may not comment here hears that, and nothing about the places that they sent.
    let access = db.page_to_comment(scope, page).await?;
    let range = match words {
        Words::Between(range) => range,
        Words::Nowhere => return Err(no_place()),
    };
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
    // Places that take no comment are refused before anything is written, and whoever has to agree to what a
    // program does is told how much text gets the mark.
    let marked = count(&room.words(range.clone()).await.map_err(not_marked)?);
    let spent = room.spend(MARK_BYTES);
    spent.map_err(|wait| AppError::RateLimited { wait })?;
    let placed = match db.place_thread(scope, page, (says, marked)).await {
        Ok(placed) => placed,
        Err(error) => {
            room.give_back(MARK_BYTES);
            return Err(error.into());
        }
    };
    let beside = match db.threads_beside(&placed).await {
        Ok(beside) => beside,
        Err(error) => {
            withdraw(state, &room, placed).await;
            return Err(error.into());
        }
    };
    let (tell, told) = oneshot::channel();
    let plan = Plan::mark(placed.id(), range, beside, receipt, move |planned| {
        // Whoever asked waits for the room first.
        let _ = tell.send(planned);
    });
    let answer = room.edit(plan).await;
    // Whoever stored the mark has said that the thread is there, and nobody else can.
    let placed = match db.marked(placed) {
        Ok(thread) => return Ok(thread),
        Err(placed) => placed,
    };
    let was_made = matches!(told.await, Ok(Planned::Made));
    match answer {
        Err(refusal) if !was_made || !matches!(refusal, EditRefused::Ended(_)) => {
            // The page is as if nobody had asked, so the thread is never there.
            withdraw(state, &room, placed).await;
            Err(not_marked(refusal))
        }
        // The room is gone with the mark on its way, or it is stored and nothing says so yet. If it was
        // stored, the thread is there, and whoever stored it tells everybody. If not, it is taken away once
        // nothing can store it any more. The thread is dropped as it is: nobody here waits for it.
        Err(refusal) => Err(refused(refusal, Reached::Save)),
        Ok(_) => {
            let unknown =
                anyhow::anyhow!("a mark is stored, and nothing says that its thread is there");
            Err(DbError::OutcomeUnknown(unknown).into())
        }
    }
}

/// Takes a thread away whose mark the room has refused: it is certain that nothing was stored for it.
async fn withdraw(state: &AppState, room: &OpenPage, placed: PlacedThread) {
    room.give_back(MARK_BYTES);
    let page = placed.page().0;
    if let Err(error) = state.db().withdraw_thread(placed).await {
        let error = anyhow::Error::from(error);
        tracing::warn!(
            ?error,
            ?page,
            "a thread that was not marked is taken away later"
        );
    }
}

/// Takes the mark of a thread that was deleted off the words of its page, and waits for that. The thread is
/// gone in any case, and that its mark is to go is written down with it: if it cannot go now, or nobody
/// waits here any longer, the rooms take it off later.
pub(crate) async fn take_off(state: &AppState, left: LeftInText) {
    let rooms = state.collab().clone();
    let taken = state
        .sockets()
        .clone()
        .spawn(async move { rooms.take_off(left).await });
    if let Err(error) = taken.await {
        let error = anyhow::Error::from(error);
        tracing::warn!(
            ?error,
            "the mark of a deleted comment thread is taken off the text later"
        );
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn target(start: &str, end: &str) -> ThreadTarget {
        let target = json!({ "on": "text", "start": start, "end": end });
        serde_json::from_value(target).unwrap()
    }

    /// The two places are read once, where they come in, into what a room takes: afterwards there are no
    /// bytes that could be read in another way.
    #[test]
    fn the_places_of_a_target_are_read_once() {
        const START: &str = "010764656661756c7441";
        const END: &str = "010764656661756c7400";
        assert!(Words::of(&ThreadTarget::Page).is_none());
        let all = Words::of(&target(START, END));
        let Some(Words::Between(range)) = all else {
            panic!("{all:?}");
        };
        assert_eq!(range, TextRange::everything());
        for (start, end) in [("ff", END), (START, "0102"), ("ff", "0102")] {
            let nowhere = Words::of(&target(start, end));
            assert!(matches!(nowhere, Some(Words::Nowhere)), "{nowhere:?}");
        }
    }

    /// Whoever agrees to a mark is told how many words and characters it is on, and not which.
    #[test]
    fn the_words_of_a_mark_are_counted_piece_by_piece() {
        let pieces = [
            "Two words".to_owned(),
            " and".to_owned(),
            "\u{1f525}".to_owned(),
        ];
        let marked = count(&pieces);
        assert_eq!((marked.words, marked.characters), (4, 14));
        let nothing = count(&[]);
        assert_eq!((nothing.words, nothing.characters), (0, 0));
    }
}
