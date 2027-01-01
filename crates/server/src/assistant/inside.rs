//! How the assistant asks the routes of this server, for the person whose question it is answering.
//!
//! It is the only place that makes a request the assistant's. What it sends goes through the whole application
//! with the session of that person, and [`Channel::Assistant`] makes less of it than the person may themselves:
//! only what is on the list of `http/assistant.rs` answers, and only about what is open to the assistant. The
//! session is shown anew with every request, so whoever signs out has ended it.

use std::collections::BTreeSet;
use std::fmt;
use std::net::SocketAddr;

use axum::body::{Body, to_bytes};
use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;
use axum::http::{HeaderName, HeaderValue, Method, Request, StatusCode, header};
use axum::{Extension, Router};
use serde::de::DeserializeOwned;
use serde_json::Value;
use tower::ServiceExt as _;
use uuid::Uuid;
use zettel_api::{
    ApiErrorBody, ApiErrorCode, Database, MarkdownBody, PageId, PagePropertyList, PageTitle,
    PathStep, Property, PropertyKind, PropertyValue, RelatedPage, Row, RowList, SearchCertainty,
    SearchHit, SearchReason, SearchResponse, Subpage, WorkspaceId,
};
use zettel_db::Channel;

use crate::AppState;
use crate::app_error::AppError;

const FORWARDED_FOR: HeaderName = HeaderName::from_static("x-forwarded-for");
/// What a browser says of a page of this server. The rule for other sites holds these requests as well.
const SEC_FETCH_SITE: HeaderName = HeaderName::from_static("sec-fetch-site");

/// The most that an answer may have, in bytes: a part of a page is far below it.
const ANSWER: usize = 8 << 20;

/// The application, for the assistant. It is in the extensions of every request, and nowhere in the state, which
/// the application has inside of it.
#[derive(Clone)]
struct Inside(Router);

/// `app` with a way for the assistant into it. `app` has to be complete, with its layers.
pub(crate) fn around(app: Router) -> Router {
    let assistant = Extension(Channel::Assistant);
    let inside = Inside(app.clone().layer(assistant));
    app.layer(Extension(inside))
}

/// Whoever sent a request, as the assistant shows them: their session, and where they are.
#[derive(Clone)]
pub(crate) struct ForPerson {
    inside: Inside,
    cookies: Vec<HeaderValue>,
    proxies: Vec<HeaderValue>,
    address: Option<ConnectInfo<SocketAddr>>,
}

/// It holds a session.
impl fmt::Debug for ForPerson {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ForPerson(..)")
    }
}

impl FromRequestParts<AppState> for ForPerson {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, _: &AppState) -> Result<Self, AppError> {
        let inside = parts.extensions.get::<Inside>().cloned();
        let all = |name: HeaderName| {
            let values = parts.headers.get_all(name).iter().cloned();
            values.collect::<Vec<_>>()
        };
        let mut cookies = all(header::COOKIE);
        cookies.iter_mut().for_each(|it| it.set_sensitive(true));
        Ok(Self {
            inside: inside.ok_or_else(|| {
                AppError::Internal(anyhow::anyhow!("a request without the application"))
            })?,
            cookies,
            proxies: all(FORWARDED_FOR),
            address: parts.extensions.get().copied(),
        })
    }
}

/// What a route of this server has answered the assistant. Only [`ForPerson`] makes one.
#[derive(Debug)]
pub(super) struct Read<T>(T);

/// A page of which such an answer has said something: its title, a piece of its text or all of it. Only a [`Read`] gives
/// one, so nothing becomes the source of an answer that was not read, whatever a model says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ReadPage(PageId);

impl ReadPage {
    pub(super) fn id(self) -> PageId {
        self.0
    }
}

impl<T> Read<T> {
    pub(super) fn answer(&self) -> &T {
        &self.0
    }
}

impl Read<SearchResponse> {
    /// Each page once: those that have all that was asked for, in this spelling or in another one, then those that say the same in other words, then those that lack
    /// something. One that lacks something and says the same has the place of the latter, and what is said of it is what it
    /// lacks.
    pub(super) fn hits(&self) -> impl Iterator<Item = (ReadPage, &SearchHit)> {
        let SearchResponse { items, similar, .. } = &self.0;
        let has_all = |hit: &&SearchHit| {
            hit.certainty == SearchCertainty::Complete || hit.reason == SearchReason::Respelled
        };
        let is_similar = |hit: &&SearchHit| similar.iter().any(|it| it.id == hit.id);
        let sure = items.iter().filter(has_all);
        let others = items
            .iter()
            .filter(move |hit| !has_all(hit) && !is_similar(hit));
        let similar = similar.iter().map(|hit| {
            let by_words = items.iter().find(|it| it.id == hit.id);
            by_words.unwrap_or(hit)
        });
        let similar = similar.filter(move |hit| !has_all(hit));
        let hits = sure.chain(similar).chain(others);
        hits.map(|hit| (ReadPage(hit.id), hit))
    }
}

/// What a page that was read has of one property. The pages in it are named by that page.
#[derive(Debug, Clone, Copy)]
pub(super) struct ReadValue<'a>(&'a PropertyValue);

impl<'a> ReadValue<'a> {
    pub(super) fn value(self) -> &'a PropertyValue {
        self.0
    }

    pub(super) fn pages(self) -> impl Iterator<Item = (ReadPage, &'a RelatedPage)> {
        let pages = match self.0 {
            PropertyValue::Relation { pages, .. } => pages.as_slice(),
            PropertyValue::Text { .. }
            | PropertyValue::Url { .. }
            | PropertyValue::Number { .. }
            | PropertyValue::Checkbox { .. }
            | PropertyValue::Date { .. }
            | PropertyValue::Select { .. }
            | PropertyValue::MultiSelect { .. }
            | PropertyValue::Tags { .. }
            | PropertyValue::Person { .. } => &[],
        };
        pages.iter().map(|page| (ReadPage(page.id), page))
    }
}

/// One property beside what a page has of it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Cell<'a> {
    pub(super) name: &'a str,
    pub(super) kind: PropertyKind,
    pub(super) value: Option<ReadValue<'a>>,
}

impl Read<Database> {
    pub(super) fn page(&self) -> ReadPage {
        ReadPage(self.0.id)
    }
}

impl Read<PagePropertyList> {
    /// The properties of a page in their order, each with what the page has of it.
    pub(super) fn cells(&self) -> impl Iterator<Item = Cell<'_>> {
        self.0.items.iter().map(|it| Cell {
            name: it.name.as_str(),
            kind: it.kind,
            value: it.value.as_ref().map(ReadValue),
        })
    }
}

/// A row that was read.
#[derive(Debug, Clone, Copy)]
pub(super) struct ReadRow<'a>(&'a Row);

impl<'a> ReadRow<'a> {
    pub(super) fn page(self) -> ReadPage {
        ReadPage(self.0.id)
    }

    pub(super) fn title(self) -> &'a str {
        self.0.title.as_str()
    }

    pub(super) fn cell(self, of: &'a Property) -> Cell<'a> {
        Cell {
            name: of.name.as_str(),
            kind: of.kind,
            value: self.value(of),
        }
    }

    /// What it has of one column, if that was asked for.
    pub(super) fn value(self, of: &Property) -> Option<ReadValue<'a>> {
        let mut values = self.0.values.iter();
        let value = values.find(|value| value.property_id == of.id)?;
        value.value.as_ref().map(ReadValue)
    }
}

impl Read<RowList> {
    pub(super) fn rows(&self) -> impl Iterator<Item = ReadRow<'_>> {
        self.0.items.iter().map(ReadRow)
    }
}

/// How the address of a page is written in the Markdown of another one.
const TO_A_PAGE: &str = "(zettel:page/";

/// A piece of the text of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Piece<'a> {
    pub(super) text: &'a str,
    /// Where it begins, in bytes from the beginning of the part.
    pub(super) at: usize,
    /// It ends where the address of this page stands. The last one ends with the text.
    pub(super) page: Option<ReadPage>,
}

impl Read<MarkdownBody> {
    pub(super) fn page(&self) -> ReadPage {
        ReadPage(self.0.id)
    }

    /// The page that it is in, with its title. `None` at the top of a space, and in a page that is not there for the reader.
    pub(super) fn above(&self) -> Option<(ReadPage, &PageTitle)> {
        let above = self.0.parent_page_id?;
        match self.0.path.last()? {
            PathStep::Page { title } => Some((ReadPage(above), title)),
            PathStep::Space { .. } | PathStep::Hidden => None,
        }
    }

    /// The pages below it that it names.
    pub(super) fn below(&self) -> impl Iterator<Item = (ReadPage, &Subpage)> {
        let pages = self.0.subpages.pages.iter();
        pages.map(|below| (ReadPage(below.id), below))
    }

    /// The pages that its text links to.
    pub(super) fn linked(&self) -> BTreeSet<PageId> {
        let pages = self.pieces(0).into_iter().filter_map(|piece| piece.page);
        pages.map(ReadPage::id).collect()
    }

    /// Its text `from` a place in it, cut where it links to a page. The words of such a link are the title of that page, or
    /// what somebody has written.
    pub(super) fn pieces(&self, from: usize) -> Vec<Piece<'_>> {
        let whole = self.0.markdown.as_str();
        let mut pieces = Vec::new();
        let mut at = whole.floor_char_boundary(from);
        // Where to look for the next address: somebody can have written the beginning of one.
        let mut look = at;
        while let Some(address) = whole[look..].find(TO_A_PAGE).map(|found| look + found) {
            let id = &whole[address + TO_A_PAGE.len()..];
            let id = id.split_once(')').map(|(id, _)| id);
            let page = id.and_then(|id| Some((Uuid::try_parse(id).ok()?, id.len())));
            look = address + TO_A_PAGE.len();
            if let Some((page, length)) = page {
                pieces.push(Piece {
                    text: &whole[at..address],
                    at,
                    page: Some(ReadPage(PageId(page))),
                });
                look += length + 1;
                at = look;
            }
        }
        pieces.push(Piece {
            text: &whole[at..],
            at,
            page: None,
        });
        pieces
    }
}

/// Why something was not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum NotRead {
    /// It is not there for this person and their assistant.
    NotThere,
    /// The route says what is wrong with what it was asked. The words are for whoever asked.
    Refused(String),
    /// Nobody is to blame for it but this server, and the log says why.
    Failed,
}

impl ForPerson {
    pub(super) async fn get<T: DeserializeOwned>(
        &self,
        workspace: WorkspaceId,
        path: &str,
    ) -> Result<Read<T>, NotRead> {
        self.ask(Method::GET, workspace, path, Body::empty()).await
    }

    /// For a POST that only asks.
    pub(super) async fn search<T: DeserializeOwned>(
        &self,
        workspace: WorkspaceId,
        path: &str,
        body: &Value,
    ) -> Result<Read<T>, NotRead> {
        let body = Body::from(body.to_string());
        self.ask(Method::POST, workspace, path, body).await
    }

    async fn ask<T: DeserializeOwned>(
        &self,
        method: Method,
        workspace: WorkspaceId,
        path: &str,
        body: Body,
    ) -> Result<Read<T>, NotRead> {
        let uri = format!("/api/workspaces/{}{path}", workspace.0);
        let request = self.request(method, &uri, body).map_err(|error| {
            tracing::error!(%error, "the assistant made a request that is none");
            NotRead::Failed
        })?;
        let answer = match self.inside.0.clone().oneshot(request).await {
            Ok(answer) => answer,
            Err(never) => match never {},
        };
        let status = answer.status();
        let body = to_bytes(answer.into_body(), ANSWER).await;
        let body = body.map_err(|error| {
            tracing::error!(%error, "the assistant cannot read an answer");
            NotRead::Failed
        })?;
        if !status.is_success() {
            return Err(refused(status, &body));
        }
        serde_json::from_slice(&body).map(Read).map_err(|error| {
            // Not what it is: that is the text of a page.
            tracing::error!(line = error.line(), "an answer is not what its type says");
            NotRead::Failed
        })
    }

    fn request(
        &self,
        method: Method,
        uri: &str,
        body: Body,
    ) -> Result<Request<Body>, axum::http::Error> {
        let mut request = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(SEC_FETCH_SITE, "same-origin");
        for cookie in &self.cookies {
            request = request.header(header::COOKIE, cookie);
        }
        for proxy in &self.proxies {
            request = request.header(FORWARDED_FOR, proxy);
        }
        if let Some(address) = self.address {
            request = request.extension(address);
        }
        request.body(body)
    }
}

fn refused(status: StatusCode, body: &[u8]) -> NotRead {
    let refusal: Option<ApiErrorBody> = serde_json::from_slice(body).ok();
    match refusal {
        Some(refusal) if refusal.code == ApiErrorCode::NotFound => NotRead::NotThere,
        Some(refusal) if status.is_client_error() => NotRead::Refused(refusal.message),
        Some(_) | None => NotRead::Failed,
    }
}

#[cfg(test)]
#[path = "inside_tests.rs"]
mod tests;
