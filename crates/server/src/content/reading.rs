//! A page as Markdown, whole or in parts, with what it takes to go on from there.

use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use zettel_api::{
    AccessLevel, Block, HeadingWords, MarkdownBody, MarkdownExtent, MarkdownVersion, PageId,
    PageVersion, PartNumber, WorkspaceId, with_place,
};
use zettel_db::{PageAccess, PageFacts, Scope, Way};
use zettel_doc::markdown::{Losses, Names, Rendered, render};
use zettel_doc::words::{headings, under};

use super::markdown::no_markdown;
use super::memory::Claim;
use super::names::NameBook;
use super::refused::{CHANGED_BETWEEN_PARTS, HeadingFor, goes_on, no_heading};
use super::stored::{self, Content};
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{PathParams, Query};
use crate::pages::PagePath;
use crate::{ApiError, AppState, Lane};

/// What can be asked for in the address.
#[derive(Debug, Deserialize)]
pub(crate) struct Wanted {
    part: Option<PartNumber>,
    /// Only what stands under it.
    heading: Option<HeadingWords>,
    /// The version that came with the part before.
    expected: Option<MarkdownVersion>,
}

/// Reads a page as Markdown, with its title, place, tags and the first 50 pages below it.
///
/// Pages, files and people are links such as `[Plan](zettel:page/<id>)`, with the title that the caller can see. `loses`
/// names what the page has and Markdown cannot say. A long page can be read in `parts`, which are cut between blocks, of
/// about 40,000 characters each. With `heading` the text is that heading and all that stands under it, in parts of its own if
/// it is long: send the `heading` again with each `part`. The first of several parts has the `headings` of the text. A `count`
/// of 1000 `subpages` stands for that many or more: `get_page_tree` has all of
/// them. The `version` of a part, or of a heading, does for `exchange`, not for `replace`. Send it as `expected` with the next
/// part: `body_changed` says then that the page has changed since, and that the parts do not fit together. `bad_request`: the
/// page has no such `heading`, or several, and the message lists those that it has, or `expected` is of the page and you ask
/// for a `heading`, or the other way round. `page_damaged`: the
/// content cannot be read; the last version that can is at `recovery`. `conflict`: the page is too large for Markdown.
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
        ("part" = Option<PartNumber>, Query, description = "Of a long text, from 1"),
        ("heading" = Option<HeadingWords>, Query, description = "Only what is under it. Send it with each `part`"),
        ("expected" = Option<MarkdownVersion>, Query, description = "`version` of the part before: refused if the page changed"),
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
    Query(wanted): Query<Wanted>,
) -> Result<Json<MarkdownBody>, AppError> {
    let page = state.db().page_access(&scope, page_id, AccessLevel::View);
    let page = page.await?;
    let facts = async { Ok::<_, AppError>(state.db().page_facts(&page).await?) };
    let (text, facts) = tokio::try_join!(read_text(&state, &page, wanted), facts)?;
    let PageFacts {
        title,
        icon,
        state,
        edited_at,
        place,
        way: Way { path, url },
        tags,
        subpages,
    } = facts;
    let Text {
        version,
        lost,
        piece,
    } = text;
    Ok(Json(with_place!(place; MarkdownBody {
        id: page_id,
        title,
        icon,
        state,
        path,
        url,
        tags,
        edited_at,
        subpages,
        version,
        markdown: piece.markdown,
        part: piece.part,
        parts: piece.parts,
        headings: piece.headings,
        loses: lost.into_iter().collect(),
    })))
}

/// The text of a page, as far as an answer has it.
#[derive(Debug)]
struct Text {
    version: MarkdownVersion,
    /// By all of the page.
    lost: Losses,
    piece: Piece,
}

/// Which text of a page was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked {
    Page,
    UnderHeading,
}

/// One part of a text. Only [`Piece::whole`] and [`Piece::of`] make one, so `part` is never more than `parts`.
#[derive(Debug)]
struct Piece {
    markdown: String,
    part: PartNumber,
    parts: PartNumber,
    /// Of the whole text, if this is the first of several parts. Whoever reads the others has them.
    headings: Vec<String>,
}

impl Piece {
    fn whole(markdown: String) -> Self {
        Self {
            markdown,
            part: PartNumber::MIN,
            parts: PartNumber::MIN,
            headings: Vec::new(),
        }
    }

    /// `headings` are asked for only if this is the first part and there are others.
    fn of(
        rendered: &Rendered,
        part: PartNumber,
        headings: impl FnOnce() -> Vec<String>,
    ) -> Result<Self, AppError> {
        let all = rendered.parts();
        let parts = number_of(all.len()).map_err(AppError::Internal)?;
        let piece = all.get(usize::from(part.get()) - 1);
        let markdown = piece.ok_or_else(|| no_such_part(parts))?;
        Ok(Self {
            markdown: (*markdown).to_owned(),
            part,
            parts,
            headings: if part == PartNumber::MIN && parts != PartNumber::MIN {
                headings()
            } else {
                Vec::new()
            },
        })
    }

    /// What whoever gets this has read. Only somebody who has all of the page may put another text in its place.
    fn extent(&self, of: Asked) -> MarkdownExtent {
        match of {
            Asked::Page if self.parts == PartNumber::MIN => MarkdownExtent::Page,
            Asked::Page => MarkdownExtent::PartOfPage,
            Asked::UnderHeading => MarkdownExtent::Section,
        }
    }
}

/// No text that can be written has more parts than a [`PartNumber`] counts.
fn number_of(parts: usize) -> anyhow::Result<PartNumber> {
    Ok(u16::try_from(parts)?.try_into()?)
}

fn no_such_part(parts: PartNumber) -> AppError {
    let parts = parts.get();
    let message = format!(
        "the last part of this text is {parts}. If there were more before, the page has changed: begin again with part 1"
    );
    AppError::bad_request("part", message)
}

async fn read_text(
    state: &AppState,
    page: &PageAccess,
    Wanted {
        part,
        heading,
        expected,
    }: Wanted,
) -> Result<Text, AppError> {
    if let Some(before) = expected {
        goes_on(before.extent(), heading.as_ref())?;
    }
    let (Content { at, blocks }, claim) = stored::read(state, page).await?;
    let body = PageVersion::of(page.page_id(), at);
    let made = made_of(
        state,
        page.scope(),
        (blocks, claim),
        move |rendered, (blocks, known)| {
            let names = rendered.names.to_bytes();
            let now = MarkdownVersion::part(body, names);
            // First, because there may be fewer parts by now.
            if expected.is_some_and(|before| !before.is_of_the_text_of(now)) {
                return Err(CHANGED_BETWEEN_PARTS.into());
            }
            let (asked, rendered, blocks) = match heading {
                None => (Asked::Page, rendered, blocks),
                Some(heading) => {
                    let found = under(blocks, known, heading.as_str());
                    let found = found.map_err(|why| no_heading(&why, HeadingFor::Reading))?;
                    let blocks = found.of(blocks);
                    (Asked::UnderHeading, rendered.only(&found), blocks)
                }
            };
            let piece = match part {
                None => Piece::whole(rendered.markdown),
                Some(part) => Piece::of(&rendered, part, || headings(blocks, known))?,
            };
            Ok(Text {
                version: MarkdownVersion::given(piece.extent(asked), body, names),
                lost: rendered.lost,
                piece,
            })
        },
    );
    made.await?
}

/// Blocks as Markdown, with the names that the caller may know today.
pub(super) async fn rendered(
    state: &AppState,
    scope: &Scope,
    blocks: Vec<Block>,
    claim: Claim,
) -> Result<Rendered, AppError> {
    made_of(state, scope, (blocks, claim), |rendered, _| rendered).await
}

/// The same for whoever makes something of the Markdown and of what it was made of, away from the threads that answer.
async fn made_of<T: Send + 'static>(
    state: &AppState,
    scope: &Scope,
    (blocks, claim): (Vec<Block>, Claim),
    make: impl FnOnce(Rendered, (&[Block], &Names)) -> T + Send + 'static,
) -> Result<T, AppError> {
    let mut book = NameBook::new(state.db(), scope);
    book.learn(&blocks).await?;
    let names = book.names().clone();
    let made = state.cpu().run(Lane::Interactive, move || {
        let made = render(&blocks, &names).map(|rendered| make(rendered, (&blocks, &names)));
        drop((blocks, claim));
        made
    });
    made.await?.map_err(no_markdown)
}
