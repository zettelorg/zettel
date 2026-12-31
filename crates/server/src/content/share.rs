//! Reading a stored text with a share of the memory, and in no other way.
//!
//! **This is the only place where a request reads the text of a page or of a version of it.** Each function here has a
//! [`Claim`] before it asks for a text, says to the database how long that may be, and gives the text back together with
//! the claim. So whoever waits for memory holds no text meanwhile, however many of them wait. A test reads the sources and
//! has the list of files that ask for one (`text_exits_tests.rs`).

use futures_util::future::BoxFuture;
use zettel_api::{Block, VersionId};
use zettel_db::body::{BodyRef, Opened, PageHistory, ProjectedBody, ReadBody, VersionText, Within};
use zettel_db::{DbError, Refusal};

use super::memory::{Claim, Size, Whose, Work, before_reading, claim, most_to_read, whose};
use crate::app_error::AppError;
use crate::collab::{stored_bytes, weigh, weigh_stored};
use crate::content::stored::Found;
use crate::{AppState, Lane};

/// What the database has of a text for somebody who has memory for so many bytes. `None`: there is none.
type Asked<'a, T> = BoxFuture<'a, Result<Option<Within<T>>, DbError>>;

/// Reads blocks that are stored as JSON, with memory for what they `take`. `have` is what the caller has already: nobody
/// waits for a claim with another one in hand. How long a text is turns out only when somebody asks for it, and how much
/// it takes only when it is there. If the claim is not enough for that, text and claim both go, and it is read again with a
/// larger one.
async fn json<'a, T>(
    state: &AppState,
    whose: Whose,
    have: Option<Claim>,
    takes: impl Fn(Size) -> usize,
    (ask, text): (impl Fn(usize) -> Asked<'a, T>, fn(&T) -> &str),
) -> Result<(Option<T>, Claim), AppError> {
    let mut share = match have {
        Some(claim) => claim,
        None => claim(state, whose, before_reading(None, &takes)).await?,
    };
    loop {
        let most = most_to_read(&share, &takes).unwrap_or(0);
        let wanted = match ask(most).await? {
            None => return Ok((None, share)),
            Some(Within::Longer(bytes)) => before_reading(Some(bytes), &takes),
            Some(Within::Whole(stored)) => {
                let size = Size::of_json(text(&stored));
                if share.covers(takes(size)) {
                    return Ok((Some(stored), share));
                }
                takes(size).max(before_reading(Some(size.bytes), &takes))
            }
        };
        // What was read has gone, and so has the claim.
        drop(share);
        share = claim(state, whose, wanted).await?;
    }
}

/// The blocks of a page, if those of its last entry are stored.
pub(super) async fn projected(
    state: &AppState,
    (whose, body): (Whose, &BodyRef),
    have: Option<Claim>,
    takes: impl Fn(Size) -> usize,
) -> Result<(Option<ProjectedBody>, Claim), AppError> {
    let ask =
        |most| -> Asked<'_, ProjectedBody> { Box::pin(state.db().projected_body(body, most)) };
    json(state, whose, have, takes, (ask, ProjectedBody::json)).await
}

/// The document of a page as it is stored. What it takes turns out only when it is read, and how much is stored of it is
/// known before. So it is read when there is a claim for what that usually takes. If it takes more, what was read goes away
/// while it waits, and is read again then.
pub(super) async fn document(
    state: &AppState,
    (whose, body): (Whose, &BodyRef),
    mut have: Option<Claim>,
    takes: impl Fn(Size) -> usize,
) -> Result<Found<(ReadBody, Claim)>, AppError> {
    let stored = state.db().body_bytes(body).await?;
    let mut wanted = takes(Size::of_stored(stored));
    loop {
        let share = match have.take().filter(|claim| claim.covers(wanted)) {
            Some(claim) => claim,
            None => claim(state, whose, wanted).await?,
        };
        let (stored, size) = match read_body(state, body, &share).await? {
            Found::Whole(read) => read,
            Found::Damaged(damaged) => return Ok(Found::Damaged(damaged)),
        };
        wanted = takes(size);
        if share.covers(wanted) {
            return Ok(Found::Whole((stored, share)));
        }
    }
}

/// With what the document takes when it is loaded.
async fn read_body(
    state: &AppState,
    body: &BodyRef,
    _: &Claim,
) -> Result<Found<(ReadBody, Size)>, AppError> {
    let stored = match state.db().read_body(body).await? {
        Opened::Body(stored) => stored,
        Opened::Damaged(damaged) => return Ok(Found::Damaged(damaged)),
        Opened::Gone => return Err(Refusal::NO_PAGE.into()),
    };
    let bytes = stored_bytes(&stored.content);
    let of = |stored: &ReadBody| weigh_stored(&stored.content);
    let (stored, weight) = weigh(state.cpu(), Lane::Interactive, stored, bytes, of).await?;
    Ok(Found::Whole((stored, Size { weight, bytes })))
}

/// An older version of a page, with the memory to make something of it.
pub(super) async fn version(
    state: &AppState,
    page: &PageHistory,
    version: VersionId,
) -> Result<(VersionText, Claim), AppError> {
    let whose = whose(page.page().scope());
    let ask = |most| -> Asked<'_, VersionText> {
        Box::pin(async move {
            let text = state.db().version_text(page, version, most);
            text.await.map(Some)
        })
    };
    let takes = |size| Work::Blocks.takes(size);
    let (text, claim) = json(state, whose, None, takes, (ask, VersionText::json)).await?;
    Ok((text.ok_or(Refusal::NO_VERSION)?, claim))
}

/// An older version that was weighed, and is read when there is memory for it and for whatever else is needed with it. It
/// never becomes another one.
#[derive(Debug, Clone, Copy)]
pub(super) struct Weighed {
    version: VersionId,
    size: Size,
}

impl Weighed {
    /// Reads it once, with memory for it alone, and lets go of it.
    pub(super) async fn of(
        state: &AppState,
        page: &PageHistory,
        version: VersionId,
    ) -> Result<Self, AppError> {
        let (text, _claim) = self::version(state, page, version).await?;
        let size = Size::of_json(text.json());
        Ok(Self { version, size })
    }

    /// The memory that it takes to read it and to make something of it.
    pub(super) fn takes(&self) -> usize {
        Work::Blocks.takes(self.size)
    }

    /// Reads it for somebody whose claim has [room for it](Self::takes).
    pub(super) async fn blocks(
        &self,
        state: &AppState,
        page: &PageHistory,
        _: &Claim,
    ) -> Result<Vec<Block>, AppError> {
        let text = state.db().version_text(page, self.version, self.size.bytes);
        let text = text.await?.whole().ok_or(Refusal::NO_VERSION)?;
        Ok(text.blocks().await?)
    }
}
