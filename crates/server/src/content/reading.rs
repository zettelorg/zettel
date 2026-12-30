//! A page as Markdown, whole or in parts, with what it takes to go on from there.

use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use zettel_api::{
    AccessLevel, Block, MarkdownBody, MarkdownVersion, PageId, PageVersion, PartNumber, WorkspaceId,
};
use zettel_db::{PageAbout, PageAccess, PageFacts, Scope, Way};
use zettel_doc::markdown::{Losses, Rendered, render};

use super::markdown::no_markdown;
use super::memory::Claim;
use super::names::NameBook;
use super::stored::{self, Content};
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{PathParams, Query};
use crate::pages::{PageAddresses, PagePath};
use crate::{ApiError, AppState, Lane};

/// What can be asked for in the address.
#[derive(Debug, Deserialize)]
pub(crate) struct Wanted {
    part: Option<PartNumber>,
}

/// Reads a page as Markdown, with its title, where it is, its tags and the first 50 pages below it.
///
/// Pages, files and people are links such as `[Plan](zettel:page/<id>)`, with the title that the caller
/// can see. `loses` names what the page has and Markdown cannot say. A long page can be read in `parts`, which are cut
/// between blocks. The `version` of one of them does for `exchange`, not for `replace`. If it is another one than in the
/// part before, the page has changed since: begin again with the first. `page_damaged`: the content cannot be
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
        ("part" = Option<PartNumber>, Query, description = "One part of the text, of about 40,000 characters; 1 is the first"),
    ),
    responses(
        (status = 200, description = "The page and its content", body = MarkdownBody),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn read_page(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Query(Wanted { part }): Query<Wanted>,
) -> Result<Json<MarkdownBody>, AppError> {
    let page = state.db().page_access(&scope, page_id, AccessLevel::View);
    let page = page.await?;
    let facts = async { Ok::<_, AppError>(state.db().page_facts(&page).await?) };
    let (text, facts) = tokio::try_join!(read_text(&state, &page, part), facts)?;
    let PageFacts {
        about,
        tags,
        subpages,
    } = facts;
    let PageAbout {
        title,
        icon,
        edited_at,
        way: Way { path, workspace },
    } = about;
    let Text {
        version,
        lost,
        piece,
    } = text;
    Ok(Json(MarkdownBody {
        id: page_id,
        title,
        icon,
        path,
        url: PageAddresses::told_to(&scope, &state).of(&workspace, page_id),
        tags,
        edited_at,
        subpages,
        version,
        markdown: piece.markdown,
        part: piece.part,
        parts: piece.parts,
        loses: lost.into_iter().collect(),
    }))
}

/// The text of a page, as far as an answer has it.
#[derive(Debug)]
struct Text {
    version: MarkdownVersion,
    /// By all of the page.
    lost: Losses,
    piece: Piece,
}

/// One part of a text. Only [`Piece::whole`] and [`Piece::of`] make one, so `part` is never more than `parts`.
#[derive(Debug)]
struct Piece {
    markdown: String,
    part: PartNumber,
    parts: PartNumber,
}

impl Piece {
    fn whole(markdown: String) -> Self {
        Self {
            markdown,
            part: PartNumber::MIN,
            parts: PartNumber::MIN,
        }
    }

    fn of(rendered: &Rendered, part: PartNumber) -> Result<Self, AppError> {
        let all = rendered.parts();
        let parts = number_of(all.len()).map_err(AppError::Internal)?;
        let piece = all.get(usize::from(part.get()) - 1);
        let markdown = piece.ok_or_else(|| no_such_part(parts))?;
        Ok(Self {
            markdown: (*markdown).to_owned(),
            part,
            parts,
        })
    }

    /// The version that whoever gets this has read.
    fn version(&self, body: PageVersion, names: [u8; 8]) -> MarkdownVersion {
        if self.parts == PartNumber::MIN {
            MarkdownVersion::new(body, names)
        } else {
            MarkdownVersion::part(body, names)
        }
    }
}

/// No text that can be written has more parts than a [`PartNumber`] counts.
fn number_of(parts: usize) -> anyhow::Result<PartNumber> {
    Ok(u16::try_from(parts)?.try_into()?)
}

fn no_such_part(parts: PartNumber) -> AppError {
    let parts = parts.get();
    AppError::BadRequest {
        message: format!(
            "the last part of this page is {parts}. If there were more before, the page has changed: begin again \
             with part 1"
        ),
        field: Some("part".to_owned()),
    }
}

async fn read_text(
    state: &AppState,
    page: &PageAccess,
    part: Option<PartNumber>,
) -> Result<Text, AppError> {
    let (Content { at, blocks }, claim) = stored::read(state, page).await?;
    let made = made_of(state, page.scope(), (blocks, claim), move |rendered| {
        let piece = match part {
            None => Piece::whole(rendered.markdown),
            Some(part) => Piece::of(&rendered, part)?,
        };
        Ok::<_, AppError>((piece, rendered.lost, rendered.names))
    });
    let (piece, lost, names) = made.await??;
    let body = PageVersion::of(page.page_id(), at);
    Ok(Text {
        version: piece.version(body, names.to_bytes()),
        lost,
        piece,
    })
}

/// Blocks as Markdown, with the names that the caller may know today.
pub(super) async fn rendered(
    state: &AppState,
    scope: &Scope,
    blocks: Vec<Block>,
    claim: Claim,
) -> Result<Rendered, AppError> {
    made_of(state, scope, (blocks, claim), |rendered| rendered).await
}

/// The same for whoever makes something of the Markdown, away from the threads that answer.
async fn made_of<T: Send + 'static>(
    state: &AppState,
    scope: &Scope,
    (blocks, claim): (Vec<Block>, Claim),
    make: impl FnOnce(Rendered) -> T + Send + 'static,
) -> Result<T, AppError> {
    let mut book = NameBook::new(state.db(), scope);
    book.learn(&blocks).await?;
    let names = book.names().clone();
    let made = state.cpu().run(Lane::Interactive, move || {
        let made = render(&blocks, &names).map(make);
        drop((blocks, claim));
        made
    });
    made.await?.map_err(no_markdown)
}
