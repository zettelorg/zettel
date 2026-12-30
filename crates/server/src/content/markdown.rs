//! Writing the content of a page as Markdown. It is read in `reading.rs`.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use zettel_api::{
    ApiErrorCode, MarkdownVersion, PageId, WorkspaceId, WriteMarkdown, WrittenMarkdown,
};
use zettel_db::Scope;
use zettel_doc::blocks::KnownThreads;
use zettel_doc::markdown::{
    Exchange, Losses, NamesFingerprint, ParseError, Parsed, Reading, RenderError, Rewrite,
    RewriteError, Rewritten, parse_as, rewrite, weigh_markdown,
};

use super::incoming::PageText;
use super::memory::{Claim, check_new, claim, whose};
use super::names::NameBook;
use super::refused::{BODY_CHANGED, NOT_ALL_READ, TOO_LARGE};
use super::stored::Content;
use super::writing::{Change, Expected, Replaced, Wanted, Writing};
use crate::app_error::AppError;
use crate::error::Refusals;
use crate::{ApiError, AppState, Lane};

/// Writes Markdown at the end of a page, in place of all that is there, or in place of single pieces.
///
/// It answers once the change is stored. Only blocks that differ are changed, and the rest keeps its
/// colours and comments. People who have the page open see it at once, and what they type meanwhile stays.
/// `body_changed`: the page, or a title in it, is not as in `expected` any more, or `expected` is for a `replace` and does
/// not stand for all of the text. `bad_request`
/// also for a piece that does not occur exactly once. `page_trashed`: the page is in the trash.
/// `page_damaged`: its content has to be recovered first. `payload_too_large`: the request has over 8 MiB,
/// or the page would get too large. `page_busy` (429): nothing was changed, and the same can be sent again.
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
    text: PageText<WriteMarkdown>,
) -> Result<Json<WrittenMarkdown>, AppError> {
    let PageText {
        scope,
        page_id,
        text: write,
        turn: _turn,
    } = text;
    let page = Writing::begin(&state, &scope, page_id).await?;
    match write {
        WriteMarkdown::Append { markdown } => append(&state, &page, markdown).await,
        WriteMarkdown::Replace { markdown, expected } => {
            if expected.is_some_and(|read| !read.is_whole()) {
                return Err(NOT_ALL_READ.into());
            }
            rewrite_page(&state, &page, Text::Whole(markdown), expected).await
        }
        WriteMarkdown::Exchange { pieces, expected } => {
            let pieces = pieces.into_iter().map(Exchange::from).collect();
            rewrite_page(&state, &page, Text::Pieces(pieces), Some(expected)).await
        }
    }
}

async fn append(
    state: &AppState,
    page: &Writing<'_>,
    markdown: String,
) -> Result<Json<WrittenMarkdown>, AppError> {
    let Parsed { blocks, lost, .. } = parsed(state, page.scope(), markdown, Reading::Page).await?;
    let version = page.version(page.append(blocks).await?);
    Ok(Json(WrittenMarkdown {
        version: MarkdownVersion::unread(version),
        lost: lost.into_iter().collect(),
    }))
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
    fn new_bytes(&self) -> usize {
        match self {
            Self::Whole(markdown) => markdown.len(),
            Self::Pieces(pieces) => pieces.iter().map(|piece| piece.new.len()).sum(),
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
    read: Option<MarkdownVersion>,
}

/// What the answer says.
#[derive(Debug)]
struct Note {
    /// `None`: a name in the text is not the one that the author has read.
    names: Option<NamesFingerprint>,
    lost: Losses,
}

async fn rewrite_page(
    state: &AppState,
    page: &Writing<'_>,
    text: Text,
    read: Option<MarkdownVersion>,
) -> Result<Json<WrittenMarkdown>, AppError> {
    let expected = read.map_or(Expected::Any, |read| {
        Expected::Version(read.body().on(page.id()))
    });
    let change = Rewriting {
        state,
        scope: page.scope(),
        text: Arc::new(text),
        read,
    };
    let Replaced { at, note, .. } = page.replace(expected, &change).await?;
    let Note { names, lost } = note;
    let version = page.version(at);
    Ok(Json(WrittenMarkdown {
        version: match names {
            Some(names) => MarkdownVersion::new(version, names.to_bytes()),
            None => MarkdownVersion::unread(version),
        },
        lost: lost.into_iter().collect(),
    }))
}

impl Change for Rewriting<'_> {
    type Note = Note;

    fn takes(&self) -> usize {
        match &*self.text {
            Text::Whole(markdown) => weigh_markdown(markdown),
            Text::Pieces(pieces) => pieces.iter().map(|it| weigh_markdown(&it.new)).sum(),
        }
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
        let knows_names = (self.read).is_none_or(|read| read.knows(today.to_bytes()));
        match *self.text {
            Text::Whole(_) if !knows_names => return Err(BODY_CHANGED.into()),
            // Pieces are looked for in the text with the names of today.
            Text::Whole(_) | Text::Pieces(_) => {}
        }
        let Rewritten { blocks, lost, .. } = self.rewritten(current, &mut book, claim).await?;
        let names = book.names().fingerprint(&blocks);
        let note = Note {
            names: knows_names.then_some(names),
            lost,
        };
        let new_bytes = self.text.new_bytes();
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
            let rewritten = rewritten.await?.map_err(not_rewritten)?;
            // The new text can name what the old one did not.
            if !book.learn(&rewritten.blocks).await? {
                return Ok(rewritten);
            }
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
fn unreadable(error: &ParseError) -> AppError {
    match error {
        ParseError::TooLong { .. } | ParseError::TooManyBlocks { .. } => TOO_LARGE.into(),
    }
}

fn not_rewritten(error: RewriteError) -> AppError {
    match error {
        RewriteError::NotOne { .. }
        | RewriteError::Unlike { .. }
        | RewriteError::OtherEnds { .. }
        | RewriteError::Cut { .. }
        | RewriteError::TooManyPlaces { .. }
        | RewriteError::TooManyPieces { .. }
        | RewriteError::Overlap { .. } => AppError::BadRequest {
            message: error.to_string(),
            field: Some("pieces".to_owned()),
        },
        RewriteError::Parse(error) => unreadable(&error),
        RewriteError::Render(error) => no_markdown(error),
        RewriteError::Unequal { .. } => AppError::Internal(error.into()),
    }
}
