//! Reading a stored text with a share of the memory, and in no other way.
//!
//! **This is the only place where a request reads the text of a page or of a version of it.** Each function here has a
//! [`Claim`] before it asks for a text, says to the database how long that may be, and gives the text back together with
//! the claim. So whoever waits for memory holds no text meanwhile, however many of them wait. A test reads the sources and
//! has the list of files that ask for one (`text_exits_tests.rs`). It has one exception, which waits for no memory: what is
//! left of a damaged page (`recovery.rs`), one page at a time on the whole server.

use futures_util::future::BoxFuture;
use zettel_api::{Block, PageId, VersionId};
use zettel_db::body::{BodyRef, Opened, PageHistory, ProjectedBody, ReadBody, VersionText, Within};
use zettel_db::public::{SettledBlocks, Visitor};
use zettel_db::{DbError, Refusal};

use super::memory::{
    Claim, Size, Work, before_reading, claim, claim_for_visitor, most_to_read, whose,
};
use crate::app_error::AppError;
use crate::collab::{stored_bytes, weigh, weigh_stored};
use crate::content::stored::Found;
use crate::http::Network;
use crate::{AppState, Lane};

/// What there is for somebody with one claim. **Nothing here waits for memory.** Whoever may wait lets go of all that they
/// have, asks for a claim of the size that is needed, and comes again.
#[derive(Debug)]
pub(super) enum Enough<T> {
    There(T),
    /// It takes so much, and nothing of it is kept.
    Needs(usize),
}

/// What the database has of a text for somebody who has memory for so many bytes. `None`: there is none.
type Asked<'a, T> = BoxFuture<'a, Result<Option<Within<T>>, DbError>>;

/// Reads blocks that are stored as JSON, for somebody whose `share` may be enough for what they `take`. How long a text is
/// turns out only when somebody asks for it, and how much it takes only when it is there.
async fn json<'a, T>(
    share: &Claim,
    takes: impl Fn(Size) -> usize,
    (ask, text): (impl Fn(usize) -> Asked<'a, T>, fn(&T) -> &str),
) -> Result<Option<Enough<T>>, AppError> {
    let most = most_to_read(share, &takes).unwrap_or(0);
    Ok(Some(match ask(most).await? {
        None => return Ok(None),
        Some(Within::Longer(bytes)) => Enough::Needs(before_reading(Some(bytes), &takes)),
        Some(Within::Whole(stored)) => {
            let size = Size::of_json(text(&stored));
            match share.covers(takes(size)) {
                true => Enough::There(stored),
                false => {
                    let again = before_reading(Some(size.bytes), &takes);
                    Enough::Needs(takes(size).max(again))
                }
            }
        }
    }))
}

/// The blocks of a page, if those of its last entry are stored.
pub(super) async fn projected(
    state: &AppState,
    body: &BodyRef,
    share: &Claim,
    takes: impl Fn(Size) -> usize,
) -> Result<Option<Enough<ProjectedBody>>, AppError> {
    let ask =
        |most| -> Asked<'_, ProjectedBody> { Box::pin(state.db().projected_body(body, most)) };
    json(share, takes, (ask, ProjectedBody::json)).await
}

/// The document of a page as it is stored. What it takes turns out only when it is read, and how much is stored of it is
/// known before: for less than that it is not read at all.
pub(super) async fn document(
    state: &AppState,
    body: &BodyRef,
    share: &Claim,
    takes: impl Fn(Size) -> usize,
) -> Result<Found<Enough<ReadBody>>, AppError> {
    let stored = state.db().body_bytes(body).await?;
    if !share.covers(takes(Size::of_length(stored))) {
        let usually = takes(Size::of_stored(stored));
        return Ok(Found::Whole(Enough::Needs(usually)));
    }
    let (stored, size) = match read_body(state, body, share).await? {
        Found::Whole(read) => read,
        Found::Damaged(damaged) => return Ok(Found::Damaged(damaged)),
    };
    // Its length counts as well when it is read the next time.
    let needs = takes(size).max(takes(Size::of_length(size.bytes)));
    Ok(Found::Whole(match share.covers(needs) {
        true => Enough::There(stored),
        false => Enough::Needs(needs),
    }))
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
    let mut wanted = before_reading(None, takes);
    loop {
        let share = claim(state, whose, wanted).await?;
        let text = json(&share, takes, (ask, VersionText::json)).await?;
        match text.ok_or(Refusal::NO_VERSION)? {
            Enough::There(text) => return Ok((text, share)),
            Enough::Needs(more) => wanted = more,
        }
    }
}

/// The blocks of a page that a public link shows, as they were settled last. `None`: there are none yet.
pub(crate) async fn for_visitor(
    state: &AppState,
    visitor: &Visitor,
    (network, page): (Network, PageId),
) -> Result<Option<(SettledBlocks, Claim)>, AppError> {
    let whose = (visitor.workspace_id(), network);
    let ask = |most| -> Asked<'_, SettledBlocks> {
        Box::pin(state.db().visited_blocks(visitor, page, most))
    };
    let takes = |size| Work::Blocks.takes(size);
    let mut wanted = before_reading(None, takes);
    loop {
        let share = claim_for_visitor(state, whose, wanted).await?;
        match json(&share, takes, (ask, SettledBlocks::json)).await? {
            None => return Ok(None),
            Some(Enough::There(blocks)) => return Ok(Some((blocks, share))),
            Some(Enough::Needs(more)) => wanted = more,
        }
    }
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
