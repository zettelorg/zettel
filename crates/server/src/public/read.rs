//! What a visitor can ask for: pages, what is below them, and the files in them. Nothing here changes anything.

use axum::extract::State;
use axum::response::Response;
use serde::Deserialize;
use zettel_api::{
    Day, FileDisposition, FileId, GroupKey, PageId, PageKind, PartOf, PublicDatabase,
    PublicLinkSecret, PublicNamedValue, PublicPage, PublicPageList, PublicPageRef, PublicRowList,
    ViewId,
};
use zettel_db::Db;
use zettel_db::public::{Visited, Visitor};
use zettel_db::rows::VisitedRows;
use zettel_doc::blocks::links;

use super::text::{Known, for_visitors};
use super::values::is_for_visitors;
use super::visitor::Visiting;
use crate::app_error::AppError;
use crate::content::for_visitor;
use crate::error::PublicRefusals;
use crate::files::{Asked, Reader, Shown, answer};
use crate::http::{PathParams, Query};
use crate::{ApiError, AppState};

/// `{page_id}`, with the secret left to [`Visiting`].
#[derive(Debug, Deserialize)]
pub(crate) struct PublicPath {
    page_id: PageId,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PublicFilePath {
    page_id: PageId,
    file_id: FileId,
}

/// The page with its text, as the link shows it. What it took to make it is kept until the answer is.
async fn page(
    state: &AppState,
    Visiting {
        visitor,
        visit,
        haste,
    }: &Visiting,
    page: PageId,
) -> Result<Response, AppError> {
    let db = state.db();
    let Visited { page: itself, path } = db.visited_page(visitor, page).await?;
    let (blocks, _claim) = match for_visitor(state, visitor, (visit.network, page)).await? {
        Some((settled, claim)) => (settled.blocks().await?, Some(claim)),
        None => (Vec::new(), None),
    };
    let named = links(&blocks);
    // One after the other: a visitor takes one connection at a time, or all of them together would leave too few
    // for the people who are signed in.
    let linked = db.visited_links(visitor, &named.pages).await?;
    let people = db.visited_people(visitor, &named.people).await?;
    let files = db.visited_files(visitor, page, &named.files).await?;
    // Only what is stored: nothing is fetched from another site because a visitor reads a page. Where previews
    // are turned off there are none for anybody (`StoredPreviews`).
    let shown_links = named.previews.union(&named.embeds).cloned().collect();
    let previews = db.visited_previews(visitor, page, &shown_links).await?;
    let (database, mut values) = of_databases(db, visitor, (&itself, &path)).await?;
    let config = state.config();
    let origin = config.public_url.origin();
    values.retain(|it| is_for_visitors(&it.value, origin));
    let known = Known::new(origin, (&linked, &people, &files), previews, config.embeds)?;
    let answer = PublicPage {
        page: itself,
        path,
        shows: visitor.shows(),
        blocks: for_visitors(blocks, &known),
        linked,
        people: people.into_iter().map(|(_, name)| name).collect(),
        files,
        database,
        values,
    };
    state.unread().answer((visit.network, haste), &answer)
}

/// What the page is made of if it is a database, and what it has if it is a row of one. Nothing of either for a link that shows
/// no values.
async fn of_databases(
    db: &Db,
    visitor: &Visitor,
    (page, path): (&PublicPageRef, &[PublicPageRef]),
) -> Result<(Option<PublicDatabase>, Vec<PublicNamedValue>), AppError> {
    let database = match page.kind {
        PageKind::Database => db.visited_database(visitor, page.page_id).await?,
        PageKind::Page => None,
    };
    let above = path.last().filter(|above| above.kind == PageKind::Database);
    let values = match above {
        Some(above) => {
            db.visited_values(visitor, page.page_id, above.page_id)
                .await?
        }
        None => Vec::new(),
    };
    Ok((database, values))
}

/// Opens a public link: the page that it was made for.
///
/// Anybody who has the link can, without signing in. The text is as it was some seconds after the last edit.
/// `link_invalid`: there is no such link, or it has ended. It is the same answer to every link that does not work.
#[utoipa::path(
    get,
    path = "/api/shared/{secret}",
    tag = "public",
    extensions(("x-audience" = json!("public"))),
    params(
        ("secret" = PublicLinkSecret, Path),
    ),
    responses(
        (status = 200, description = "The page", body = PublicPage),
        PublicRefusals,
        (status = 410, response = ApiError),
    )
)]
pub(crate) async fn open_public_link(
    State(state): State<AppState>,
    visiting: Visiting,
) -> Result<Response, AppError> {
    let opened = page(&state, &visiting, visiting.visitor.page_id()).await?;
    state.db().note_opened(&visiting.visitor);
    Ok(opened)
}

/// Gets a page that a public link shows.
///
/// `not_found` for every other page, whether it exists or not. `link_invalid` as for the link itself.
#[utoipa::path(
    get,
    path = "/api/shared/{secret}/pages/{page_id}",
    tag = "public",
    extensions(("x-audience" = json!("public"))),
    params(
        ("secret" = PublicLinkSecret, Path),
        ("page_id" = PageId, Path),
    ),
    responses(
        (status = 200, description = "The page", body = PublicPage),
        PublicRefusals,
        (status = 404, response = ApiError),
        (status = 410, response = ApiError),
    )
)]
pub(crate) async fn get_public_page(
    State(state): State<AppState>,
    visiting: Visiting,
    PathParams(PublicPath { page_id }): PathParams<PublicPath>,
) -> Result<Response, AppError> {
    page(&state, &visiting, page_id).await
}

/// Lists the pages directly below one that a public link shows, in their order.
///
/// Nothing says whether there are others that the link does not show. `not_found` as for the page itself, and
/// for an `after` that is not in the list any more. `link_invalid` as for the link itself.
#[utoipa::path(
    get,
    path = "/api/shared/{secret}/pages/{page_id}/below",
    tag = "public",
    extensions(("x-audience" = json!("public"))),
    params(
        ("secret" = PublicLinkSecret, Path),
        ("page_id" = PageId, Path),
        PartOf<PublicPageList>,
    ),
    responses(
        (status = 200, description = "One part of the pages", body = PublicPageList),
        PublicRefusals,
        (status = 404, response = ApiError),
        (status = 410, response = ApiError),
    )
)]
pub(crate) async fn list_public_pages(
    State(state): State<AppState>,
    Visiting {
        visitor,
        visit,
        haste,
    }: Visiting,
    PathParams(PublicPath { page_id }): PathParams<PublicPath>,
    Query(part): Query<PartOf<PublicPageList>>,
) -> Result<Response, AppError> {
    let below = state.db().visited_below(&visitor, page_id, part);
    state
        .unread()
        .answer((visit.network, &haste), &below.await?)
}

/// `?view_id=&group=&today=`.
#[derive(Debug, Deserialize)]
pub(crate) struct OfView {
    view_id: ViewId,
    group: Option<GroupKey>,
    today: Option<Day>,
}

/// Lists the rows of a database that a public link shows, as one of its views has them.
///
/// For a link with `page_below_and_values`: the columns and the views come with the page. In groups, the answer has the first 10
/// rows of each of the first 20 groups, and each goes on by itself. Nothing says whether there are rows, or groups, that the link
/// does not show. `not_found` as for the page itself, for a page that is no database, for any other link, and for an `after` that is
/// not in the list any more. `link_invalid` as for the link itself.
#[utoipa::path(
    get,
    path = "/api/shared/{secret}/pages/{page_id}/rows",
    tag = "public",
    extensions(("x-audience" = json!("public"))),
    params(
        ("secret" = PublicLinkSecret, Path),
        ("page_id" = PageId, Path),
        ("view_id" = ViewId, Query, description = "One of the views of the database"),
        ("group" = Option<GroupKey>, Query, description = "Only the rows of this group, as an answer has named it"),
        ("today" = Option<Day>, Query, description = "The day that the filters of the view mean by `today`, for whoever asks. Left out, it is the day in UTC"),
        PartOf<PublicRowList>,
    ),
    responses(
        (status = 200, description = "One part of the rows", body = PublicRowList),
        PublicRefusals,
        (status = 404, response = ApiError),
        (status = 410, response = ApiError),
    )
)]
pub(crate) async fn list_public_rows(
    State(state): State<AppState>,
    Visiting {
        visitor,
        visit,
        haste,
    }: Visiting,
    PathParams(PublicPath { page_id }): PathParams<PublicPath>,
    Query(OfView {
        view_id: view,
        group,
        today,
    }): Query<OfView>,
    Query(part): Query<PartOf<PublicRowList>>,
) -> Result<Response, AppError> {
    let asked = VisitedRows {
        view,
        group,
        today,
        part,
    };
    let mut rows = state.db().visited_rows(&visitor, page_id, &asked).await?;
    let origin = state.config().public_url.origin();
    for row in &mut rows.items {
        row.values.retain(|it| is_for_visitors(&it.value, origin));
    }
    state.unread().answer((visit.network, &haste), &rows)
}

/// Downloads a file that is in the text of a page that a public link shows, or a part of it.
///
/// As for whoever is signed in: a `Range` header asks for a part, and `If-None-Match` for nothing if the file is
/// the same. `not_found` also for a file that is not in the text any more. The connection ends early when the
/// link does. `link_invalid` as for the link itself.
#[utoipa::path(
    get,
    path = "/api/shared/{secret}/pages/{page_id}/files/{file_id}",
    tag = "public",
    extensions(("x-audience" = json!("public"))),
    params(
        ("secret" = PublicLinkSecret, Path),
        ("page_id" = PageId, Path),
        ("file_id" = FileId, Path),
        ("disposition" = Option<FileDisposition>, Query, description = "What the browser does with it; `attachment` if left out, and always for a document and an SVG"),
    ),
    responses(
        (status = 200, description = "The file", content(("application/octet-stream"))),
        (status = 206, description = "The part that was asked for", content(("application/octet-stream"))),
        (status = 304, description = "The caller has it already"),
        PublicRefusals,
        (status = 404, response = ApiError),
        (status = 410, response = ApiError),
        (status = 416, description = "The file has no such part"),
    )
)]
pub(crate) async fn download_public_file(
    State(state): State<AppState>,
    Visiting {
        visitor,
        visit,
        haste,
    }: Visiting,
    PathParams(PublicFilePath { page_id, file_id }): PathParams<PublicFilePath>,
    Query(Shown { disposition }): Query<Shown>,
    asked: Asked,
) -> Result<Response, AppError> {
    let db = state.db();
    // Each time, also for somebody who has the file already.
    let file = db.visited_file(&visitor, page_id, file_id).await?;
    let reader = Reader::Visitor(visitor, page_id);
    let turn = async {
        // Pictures that wait must not hold up a page.
        let network = visit.network;
        drop(visit);
        state.files().visit(network, &haste).await
    };
    answer(db, (reader, file), &asked, disposition, turn).await
}
