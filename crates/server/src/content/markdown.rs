//! The content of a page as Markdown.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use zettel_api::{
    AccessLevel, ApiErrorCode, Block, ExchangedPiece, MarkdownBody, MarkdownVersion, MarkdownWrite,
    PageId, PageVersion, WorkspaceId, WriteMarkdown, WrittenMarkdown,
};
use zettel_db::Scope;
use zettel_doc::blocks::KnownThreads;
use zettel_doc::markdown::{
    Exchange, Exchanged, Losses, NamesFingerprint, ParseError, Parsed, RenderError, Rendered,
    Rewrite, RewriteError, Rewritten, parse, render, rewrite, weigh_markdown,
};
use zettel_doc::words::{Likeness, NotOne};

use super::incoming::PageText;
use super::memory::{Claim, Size, check_new, claim, whose};
use super::names::NameBook;
use super::refused::{BODY_CHANGED, TOO_LARGE};
use super::stored::{self, Content};
use super::writing::{Change, Expected, Replaced, Wanted, Writing};
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::PathParams;
use crate::pages::PagePath;
use crate::{ApiError, AppState, Lane};

/// Reads the content of a page as Markdown.
///
/// Pages, files and people are links such as `[Plan](zettel:page/<id>)`, with the title that the caller
/// can see. `loses` names what the page has and Markdown cannot say. `page_damaged`: the content cannot be
/// read; the last version that can is at `recovery`. `conflict`: the page is too large for Markdown.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/markdown",
    tag = "pages",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
        ("x-mcp" = json!("core")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    responses(
        (status = 200, description = "The content", body = MarkdownBody),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn read_page(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
) -> Result<Json<MarkdownBody>, AppError> {
    let page = state.db().page_access(&scope, page_id, AccessLevel::View);
    let (Content { at, blocks }, claim) = stored::read(&state, &page.await?).await?;
    let Rendered {
        markdown,
        lost,
        names,
    } = rendered(&state, &scope, blocks, claim).await?;
    Ok(Json(MarkdownBody {
        version: MarkdownVersion::new(PageVersion::of(page_id, at), names.to_bytes()),
        markdown,
        loses: lost.into_iter().collect(),
    }))
}

/// Blocks as Markdown, with the names that the caller may know today.
pub(super) async fn rendered(
    state: &AppState,
    scope: &Scope,
    blocks: Vec<Block>,
    claim: Claim,
) -> Result<Rendered, AppError> {
    let mut book = NameBook::new(state.db(), scope);
    book.learn(&blocks).await?;
    let names = book.names().clone();
    let rendered = state.cpu().run(Lane::Interactive, move || {
        let rendered = render(&blocks, &names);
        drop((blocks, claim));
        rendered
    });
    rendered.await?.map_err(no_markdown)
}

/// Writes Markdown at the end of a page or under a heading, in place of all that is there, or in place of single pieces.
///
/// `append` adds `markdown`, `replace` makes it all there is, and `exchange` puts the `new` of each of the `pieces` where
/// its `old` is: prefer that for a small change. It answers once the change is stored. Only blocks that differ are
/// changed, and the rest keeps its colours and comments. People who have the page open see it at once, and what they
/// type meanwhile stays. What was there is kept as the version `undo_version_id`: restore it to undo a `replace` or an
/// `exchange`. An `append` is undone by exchanging the new text for `""`.
/// `body_changed`: the page, or a title in it, is not as in `expected` any more: read it again. `bad_request`
/// also for a piece that is not there exactly once, and for a `heading` that the page has not, or more than once: the
/// message quotes what the page has. `page_trashed`: the page is in the trash.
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
    let write = MarkdownWrite::try_from(write)?;
    let page = Writing::begin(&state, &scope, page_id).await?;
    match write {
        MarkdownWrite::Append {
            markdown,
            under,
            expected,
        } => {
            let Parsed { blocks, lost } = parsed(&state, &scope, markdown).await?;
            let expected = expected_of(&page, expected);
            let version = page.version(page.add(blocks, under, expected).await?);
            Ok(Json(WrittenMarkdown {
                version: MarkdownVersion::unread(version),
                undo_version_id: None,
                lost: lost.into_iter().collect(),
                pieces: Vec::new(),
            }))
        }
        MarkdownWrite::Replace { markdown, expected } => {
            rewrite_page(&state, &page, Text::Whole(markdown), expected).await
        }
        MarkdownWrite::Exchange { pieces, expected } => {
            let pieces = pieces.into_iter().map(Exchange::from).collect();
            rewrite_page(&state, &page, Text::Pieces(pieces), expected).await
        }
    }
}

fn expected_of(page: &Writing<'_>, read: Option<MarkdownVersion>) -> Expected {
    Expected::of(read.map(|read| read.body().on(page.id())))
}

/// New Markdown as blocks. The memory for reading it is given back: what comes next asks again, by what the text has
/// become.
pub(super) async fn parsed(
    state: &AppState,
    scope: &Scope,
    markdown: String,
) -> Result<Parsed, AppError> {
    let takes = weigh_markdown(&markdown);
    check_new(state, takes)?;
    let claim: Claim = claim(state, whose(scope), takes).await?;
    let markdown: Arc<str> = markdown.into();
    let mut book = NameBook::new(state.db(), scope);
    loop {
        let (text, names) = (Arc::clone(&markdown), book.names().clone());
        let claim = claim.clone();
        let parsed = state.cpu().run(Lane::Interactive, move || {
            let _claim = claim;
            parse(&text, &names)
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
    /// The memory that it takes to read what a page of this size becomes, beside what it takes to read the page.
    fn takes(&self, page: Size) -> usize {
        let of = |piece: &Exchange| {
            let new = weigh_markdown(&piece.new);
            // The first place counts for itself, and each other one for what the new text has more than the old one.
            let more = new.saturating_sub(weigh_markdown(&piece.old));
            new + more.saturating_mul(piece.most_places(page.bytes) - 1)
        };
        match self {
            Self::Whole(markdown) => weigh_markdown(markdown),
            Self::Pieces(pieces) => pieces.iter().map(of).fold(0, usize::saturating_add),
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
    text: Text,
    read: Option<MarkdownVersion>,
) -> Result<Json<WrittenMarkdown>, AppError> {
    let expected = expected_of(page, read);
    let change = Rewriting {
        state,
        scope: page.scope(),
        text: Arc::new(text),
        read,
    };
    let Replaced { at, kept, note } = page.replace(expected, &change).await?;
    let Note {
        names,
        lost,
        exchanged,
    } = note;
    let version = page.version(at);
    Ok(Json(WrittenMarkdown {
        version: match names {
            Some(names) => MarkdownVersion::new(version, names.to_bytes()),
            None => MarkdownVersion::unread(version),
        },
        undo_version_id: kept,
        lost: lost.into_iter().collect(),
        pieces: exchanged.into_iter().map(counted).collect(),
    }))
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

    fn takes(&self, page: Size) -> usize {
        self.text.takes(page)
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
        let knows_all = (self.read).is_some_and(|read| read.names() == today.to_bytes());
        match *self.text {
            Text::Whole(_) if self.read.is_some() && !knows_all => return Err(BODY_CHANGED.into()),
            // Pieces are looked for in the text with the names of today.
            Text::Whole(_) | Text::Pieces(_) => {}
        }
        let Rewritten {
            blocks,
            lost,
            exchanged,
        } = self.rewritten(current, &mut book, claim).await?;
        let new_bytes = self.text.new_bytes(&exchanged);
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
            let rewritten = rewritten.await?.map_err(not_rewritten)?;
            // The new text can name what the old one did not.
            if !book.learn(&rewritten.blocks).await? {
                return Ok(rewritten);
            }
        }
    }
}

/// For a page that has no Markdown.
fn no_markdown(error: RenderError) -> AppError {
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
    let wrong = |message: String| AppError::BadRequest {
        message,
        field: Some("pieces".to_owned()),
    };
    match error {
        RewriteError::NotOne {
            why:
                NotOne::Several {
                    how: Likeness::Exact,
                    ..
                },
            ..
        } => wrong(format!(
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
