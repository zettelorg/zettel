//! Writing the content of a page as Markdown. It is read in `reading.rs`.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use zettel_api::{
    AndFiles, ApiErrorCode, Block, ExchangedPiece, MarkdownVersion, MarkdownWrite, PageId,
    WorkspaceId, WriteMarkdown, WrittenMarkdown,
};
use zettel_db::{Refusal, Scope};
use zettel_doc::blocks::{KnownThreads, held};
use zettel_doc::markdown::{
    Exchange, Exchanged, Losses, NamesFingerprint, Occurs, ParseError, Parsed, Reading,
    RenderError, Rewrite, RewriteError, Rewritten, count_places, parse_as, rewrite, weigh_markdown,
};
use zettel_doc::words::{Likeness, NotOne};

use super::incoming::PageText;
use super::memory::{Claim, check_new, claim, is_too_much, whose};
use super::names::NameBook;
use super::refused::{BODY_CHANGED, NOT_ALL_READ, TOO_LARGE, TOO_MANY_PLACES_AT_ONCE};
use super::stored::Content;
use super::with_files::{lines, ready_to_write};
use super::writing::{Change, Expected, Replaced, Wanted, Writing};
use crate::app_error::AppError;
use crate::error::Refusals;
use crate::files::not_shown;
use crate::http::AnswerBy;
use crate::{ApiError, AppState, Lane};

/// Adds text to a page, exchanges pieces of it, or replaces all of it.
///
/// A small change: `{"page_id": "…", "mode": "exchange", "pieces": [{"old": "at 9", "new": "at 10"}]}`. An `append` needs no
/// reading before. To undo it, send `undo_version_id` to `restore_version`, or exchange what you added for `""`.
/// `still_fetching`: send the same again.
///
/// `still_fetching`: one of the `files` is on its way. It answers once the change is stored. Only blocks that differ are
/// changed, and the rest keeps its colours and comments. People who have the page open see it at once, and what they type
/// meanwhile stays. If the page had the text of an `append` before, name some of the text around the new one to undo it.
/// If one of the `files` does not come, nothing is written, and the error says what to do. `body_changed`: the page, or a
/// title in it, is not as in `expected` any more, or `expected` is for a `replace` and does not stand for all of the
/// text. `bad_request` also for a piece that is not there exactly once, and for a `heading` that the page has not, or
/// more than once: the message quotes what the page has. `page_trashed`: the page is in the trash. `page_damaged`: its
/// content has to be recovered first. `payload_too_large`: the request has over 8 MiB, or the page would get too large.
/// `page_busy` (429): the text was not changed, and the same can be sent again under the same `Change-Key`. The files can be on
/// the page already: the answer has their lines then, and a request of another name shows them by those and sends no file.
#[utoipa::path(
    put,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/markdown",
    tag = "pages",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
        ("x-mcp" = json!("core")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    request_body = WriteMarkdown,
    responses(
        (status = 200, description = "The version that has the change, and what was lost", body = WrittenMarkdown),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn write_page(
    State(state): State<AppState>,
    by: AnswerBy,
    text: PageText<WriteMarkdown>,
) -> Result<Json<WrittenMarkdown>, AppError> {
    let PageText {
        scope,
        page_id,
        text: write,
        turn: _turn,
    } = text;
    let AndFiles { mut change, files } = AndFiles::try_from(write)?;
    check_read(&change)?;
    let to = (&scope, page_id);
    let (others, files) = ready_to_write(&state, to, (&mut change, files), by).await?;
    let written = written(&state, to, change, others).await;
    let lines = lines(&files);
    let written = written.map_err(|error| not_shown(&state, &scope, files, error))?;
    Ok(Json(WrittenMarkdown {
        files: lines,
        ..written
    }))
}

/// Refuses to replace a text for somebody who says themselves that they have not read all of it. No page and no file changes
/// that, so it is asked before either.
fn check_read(change: &MarkdownWrite) -> Result<(), Refusal> {
    match change {
        MarkdownWrite::Replace {
            expected: Some(read),
            ..
        } if !read.is_whole() => Err(NOT_ALL_READ),
        MarkdownWrite::Append { .. }
        | MarkdownWrite::Replace { .. }
        | MarkdownWrite::Exchange { .. } => Ok(()),
    }
}

/// Writes a text, and `others` after it. [`check_read`] has let it pass.
async fn written(
    state: &AppState,
    (scope, page_id): (&Scope, PageId),
    write: MarkdownWrite,
    others: Vec<Block>,
) -> Result<WrittenMarkdown, AppError> {
    let page = Writing::begin(state, scope, page_id).await?;
    match write {
        MarkdownWrite::Append {
            markdown,
            under,
            expected,
        } => {
            let Parsed {
                mut blocks, lost, ..
            } = parsed(state, scope, markdown, Reading::Page).await?;
            blocks.extend(others);
            let expected = expected_of(&page, expected);
            let version = page.version(page.add(blocks, under, expected).await?);
            Ok(WrittenMarkdown {
                version: MarkdownVersion::unread(version),
                undo_version_id: None,
                lost: lost.into_iter().collect(),
                pieces: Vec::new(),
                files: Vec::new(),
            })
        }
        MarkdownWrite::Replace { markdown, expected } => {
            rewrite_page(state, &page, (Text::Whole(markdown), others), expected).await
        }
        MarkdownWrite::Exchange { pieces, expected } => {
            let pieces = pieces.into_iter().map(Exchange::from).collect();
            rewrite_page(state, &page, (Text::Pieces(pieces), others), expected).await
        }
    }
}

fn expected_of(page: &Writing<'_>, read: Option<MarkdownVersion>) -> Expected {
    Expected::of(read.map(|read| read.body().on(page.id())))
}

/// New Markdown as blocks. The memory for reading it is given back: what comes next asks again, by what the text has
/// become.
pub(crate) async fn parsed(
    state: &AppState,
    scope: &Scope,
    markdown: String,
    reading: Reading,
) -> Result<Parsed, AppError> {
    let takes = weigh_markdown(&markdown);
    check_new(state, takes)?;
    let claim: Claim = claim(state, whose(scope), takes).await?;
    let (markdown, reading): (Arc<str>, _) = (markdown.into(), Arc::new(reading));
    let mut book = NameBook::new(state.db(), scope);
    loop {
        let (text, names) = (Arc::clone(&markdown), book.names().clone());
        let (claim, reading) = (claim.clone(), Arc::clone(&reading));
        let parsed = state.cpu().run(Lane::Interactive, move || {
            let _claim = claim;
            parse_as(&text, &names, &reading)
        });
        let parsed = parsed.await?.map_err(|error| unreadable(&error))?;
        // Until all that it names is known.
        if !book.learn(&parsed.blocks).await? {
            return Ok(parsed);
        }
    }
}

/// What is to become of the Markdown of a page.
#[derive(Debug)]
enum Text {
    Whole(String),
    Pieces(Vec<Exchange>),
}

impl Text {
    /// The memory that it takes to read what the page becomes, beside what it takes to read the page. `counted` says in how
    /// many places each piece is. One that nobody has counted is in one.
    fn takes(&self, counted: &[Exchanged]) -> usize {
        let places = counted.iter().map(|piece| piece.places());
        let places = places.chain(std::iter::repeat(1));
        let of = |(piece, places): (&Exchange, usize)| {
            let new = weigh_markdown(&piece.new);
            // The first place counts for itself, and each other one for what the new text has more than the old one.
            let more = new.saturating_sub(weigh_markdown(&piece.old));
            new.saturating_add(more.saturating_mul(places.saturating_sub(1)))
        };
        match self {
            Self::Whole(markdown) => weigh_markdown(markdown),
            Self::Pieces(pieces) => {
                let pieces = pieces.iter().zip(places).map(of);
                pieces.fold(0, usize::saturating_add)
            }
        }
    }

    /// The pieces, if the page alone says in how many places they are.
    fn to_count(&self) -> Option<&[Exchange]> {
        match self {
            Self::Whole(_) => None,
            Self::Pieces(pieces) => {
                let is_everywhere = |piece: &Exchange| piece.occurs == Occurs::Everywhere;
                pieces.iter().any(is_everywhere).then_some(pieces)
            }
        }
    }

    /// Whether this piece, counted from 1, is only taken away.
    fn only_takes_away(&self, piece: usize) -> bool {
        match self {
            Self::Whole(_) => false,
            Self::Pieces(pieces) => {
                let piece = piece.checked_sub(1).and_then(|at| pieces.get(at));
                piece.is_some_and(|piece| piece.new.is_empty())
            }
        }
    }

    /// How much of it is new on the page: `exchanged` says in how many places each piece is.
    fn new_bytes(&self, exchanged: &[Exchanged]) -> usize {
        match self {
            Self::Whole(markdown) => markdown.len(),
            Self::Pieces(pieces) => {
                let done = pieces.iter().zip(exchanged);
                done.map(|(piece, done)| piece.new.len() * done.places())
                    .sum()
            }
        }
    }

    fn as_rewrite(&self) -> Rewrite<'_> {
        match self {
            Self::Whole(markdown) => Rewrite::Whole(markdown),
            Self::Pieces(pieces) => Rewrite::Pieces(pieces),
        }
    }
}

/// A change of the Markdown, by somebody who has read one version of it, or does not say so.
#[derive(Debug)]
struct Rewriting<'a> {
    state: &'a AppState,
    scope: &'a Scope,
    text: Arc<Text>,
    /// What stands after it, at the end of the page.
    others: Vec<Block>,
    read: Option<MarkdownVersion>,
}

/// What the answer says.
#[derive(Debug)]
struct Note {
    /// `None`: the author has not read all of the page as it was, or has not said so.
    names: Option<NamesFingerprint>,
    lost: Losses,
    exchanged: Vec<Exchanged>,
}

async fn rewrite_page(
    state: &AppState,
    page: &Writing<'_>,
    (text, others): (Text, Vec<Block>),
    read: Option<MarkdownVersion>,
) -> Result<WrittenMarkdown, AppError> {
    let expected = expected_of(page, read);
    let change = Rewriting {
        state,
        scope: page.scope(),
        text: Arc::new(text),
        others,
        read,
    };
    let Replaced { at, kept, note } = page.replace(expected, &change).await?;
    let Note {
        names,
        lost,
        exchanged,
    } = note;
    let version = page.version(at);
    Ok(WrittenMarkdown {
        version: match names {
            Some(names) => MarkdownVersion::new(version, names.to_bytes()),
            None => MarkdownVersion::unread(version),
        },
        undo_version_id: kept,
        lost: lost.into_iter().collect(),
        pieces: exchanged.into_iter().map(counted).collect(),
        files: Vec::new(),
    })
}

/// More of them than a number can say are as many as it can.
fn counted(piece: Exchanged) -> ExchangedPiece {
    let count = |places: usize| u32::try_from(places).unwrap_or(u32::MAX);
    ExchangedPiece {
        changed: count(piece.places()),
        alike: count(piece.alike()),
    }
}

impl Change for Rewriting<'_> {
    type Note = Note;

    fn takes(&self) -> usize {
        self.text.takes(&[])
    }

    /// Only the page says how often a piece with `all` is there. So its places are counted before anything is made of
    /// them.
    async fn takes_on(&self, current: &Arc<Content>, claim: &Claim) -> Result<usize, AppError> {
        if self.text.to_count().is_none() {
            return Ok(self.takes());
        }
        let mut book = NameBook::new(self.state.db(), self.scope);
        book.learn(&current.blocks).await?;
        let (have, names) = (Arc::clone(current), book.names().clone());
        let (text, claim) = (Arc::clone(&self.text), claim.clone());
        let counted = self.state.cpu().run(Lane::Interactive, move || {
            let _claim = claim;
            count_places(&have.blocks, &names, text.to_count().unwrap_or_default())
        });
        let counted = counted.await?.map_err(|why| self.refusal(why))?;
        let takes = self.text.takes(&counted);
        if is_too_much(self.state, takes) {
            return Err(TOO_MANY_PLACES_AT_ONCE.into());
        }
        Ok(takes)
    }

    async fn make(
        &self,
        current: &Arc<Content>,
        _: &KnownThreads,
        claim: &Claim,
    ) -> Result<(Wanted, Note), AppError> {
        let mut book = NameBook::new(self.state.db(), self.scope);
        book.learn(&current.blocks).await?;
        let today = book.names().fingerprint(&current.blocks);
        let knows_all = (self.read).is_some_and(|read| read.knows(today.to_bytes()));
        match *self.text {
            Text::Whole(_) if self.read.is_some() && !knows_all => return Err(BODY_CHANGED.into()),
            // Pieces are looked for in the text with the names of today.
            Text::Whole(_) | Text::Pieces(_) => {}
        }
        let Rewritten {
            mut blocks,
            lost,
            exchanged,
        } = self.rewritten(current, &mut book, claim).await?;
        blocks.extend_from_slice(&self.others);
        let new_bytes = self.text.new_bytes(&exchanged) + held(&self.others);
        let names = book.names().fingerprint(&blocks);
        let note = Note {
            names: knows_all.then_some(names),
            lost,
            exchanged,
        };
        Ok((Wanted { blocks, new_bytes }, note))
    }
}

impl Rewriting<'_> {
    async fn rewritten(
        &self,
        current: &Arc<Content>,
        book: &mut NameBook<'_>,
        claim: &Claim,
    ) -> Result<Rewritten, AppError> {
        loop {
            let (have, text) = (Arc::clone(current), Arc::clone(&self.text));
            let names = book.names().clone();
            let claim = claim.clone();
            let rewritten = self.state.cpu().run(Lane::Interactive, move || {
                let _claim = claim;
                rewrite(&have.blocks, &names, text.as_rewrite())
            });
            let rewritten = rewritten.await?.map_err(|why| self.refusal(why))?;
            // The new text can name what the old one did not.
            if !book.learn(&rewritten.blocks).await? {
                return Ok(rewritten);
            }
        }
    }

    fn refusal(&self, error: RewriteError) -> AppError {
        let wrong = |message: String| AppError::bad_request("pieces", message);
        match error {
            // Whoever takes a text away may mean the one that they have added, and not those that were there before.
            RewriteError::NotOne {
                piece,
                why:
                    NotOne::Several {
                        how: Likeness::Exact,
                        ..
                    },
            } if !self.text.only_takes_away(piece) => wrong(format!(
                "{error}\nTo change it in every place, say `all` for this piece"
            )),
            RewriteError::NotOne { .. }
            | RewriteError::Unlike { .. }
            | RewriteError::OtherEnds { .. }
            | RewriteError::Cut { .. }
            | RewriteError::TooManyPlaces { .. }
            | RewriteError::TooManyPieces { .. }
            | RewriteError::Overlap { .. } => wrong(error.to_string()),
            RewriteError::Parse(error) => unreadable(&error),
            RewriteError::Render(error) => no_markdown(error),
            RewriteError::Unequal { .. } => AppError::Internal(error.into()),
        }
    }
}

/// For a page that has no Markdown.
pub(super) fn no_markdown(error: RenderError) -> AppError {
    match error {
        RenderError::TooLong { .. } | RenderError::TooManyFillers { .. } => AppError::refused(
            ApiErrorCode::Conflict,
            "this page is too large to be written as Markdown: read its blocks",
        ),
    }
}

/// For Markdown that is too much. All other text can be read.
pub(super) fn unreadable(error: &ParseError) -> AppError {
    match error {
        ParseError::TooLong { .. } | ParseError::TooManyBlocks { .. } => TOO_LARGE.into(),
    }
}

#[cfg(test)]
#[path = "markdown_tests.rs"]
mod tests;
