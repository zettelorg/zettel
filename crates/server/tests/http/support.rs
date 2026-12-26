//! Calls to the real router without a socket (`tower::ServiceExt::oneshot`).
//!
//! Helpers return `anyhow::Result`: clippy's test allowances cover `#[test]` bodies, not what they
//! call.

use anyhow::{Context as _, Result};
use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::http::{HeaderMap, HeaderName, Method, Request, StatusCode, header};
use serde::de::DeserializeOwned;
use tower::ServiceExt as _;
use zettel_api::{ApiErrorBody, ApiErrorCode};
use zettel_db::Db;
use zettel_server::{AppState, Config, NotBuilt};
use zettel_test_support::fixtures::Actor;
use zettel_test_support::{TestDb, unreachable_pool};

/// The application, served to one test.
#[derive(Debug, Clone)]
pub(crate) struct App {
    router: Router,
}

impl App {
    pub(crate) fn new(db: &TestDb) -> Self {
        Self::with_config(db, Config::for_tests())
    }

    pub(crate) fn with_config(db: &TestDb, config: Config) -> Self {
        let db = Db::from_pool(db.pool().clone());
        Self {
            router: zettel_server::router(AppState::new(db, config)),
        }
    }

    /// One whose database never answers.
    pub(crate) fn without_database() -> Result<Self> {
        let db = Db::from_pool(unreachable_pool()?);
        Ok(Self {
            router: zettel_server::router(AppState::new(db, Config::for_tests())),
        })
    }

    pub(crate) async fn get(&self, uri: &str) -> Result<Answer> {
        self.call(Method::GET, uri).send().await
    }

    /// A request to add credentials and a body to.
    pub(crate) fn call(&self, method: Method, uri: &str) -> Call {
        Call {
            router: self.router.clone(),
            method,
            uri: uri.to_owned(),
            headers: Vec::new(),
            body: String::new(),
        }
    }
}

#[derive(Debug)]
pub(crate) struct Call {
    router: Router,
    method: Method,
    uri: String,
    headers: Vec<(HeaderName, String)>,
    body: String,
}

impl Call {
    pub(crate) fn header(mut self, name: HeaderName, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    /// Signs the request in as `actor`, with the cookie for plain HTTP.
    pub(crate) fn cookie(self, actor: &Actor) -> Self {
        self.header(header::COOKIE, actor.cookie())
    }

    /// Sends `body` as JSON, whether it is or not.
    pub(crate) fn json(mut self, body: impl Into<String>) -> Self {
        self.body = body.into();
        self.header(header::CONTENT_TYPE, "application/json")
    }

    pub(crate) async fn send(self) -> Result<Answer> {
        let mut request = Request::builder().method(self.method).uri(self.uri);
        for (name, value) in self.headers {
            request = request.header(name, value);
        }
        let response = self
            .router
            .oneshot(request.body(Body::from(self.body))?)
            .await?;
        Ok(Answer {
            status: response.status(),
            is_stub: response.extensions().get::<NotBuilt>().is_some(),
            headers: response.headers().clone(),
            body: to_bytes(response.into_body(), usize::MAX).await?,
        })
    }
}

#[derive(Debug)]
pub(crate) struct Answer {
    pub(crate) status: StatusCode,
    /// Whether the handler is not written yet.
    pub(crate) is_stub: bool,
    pub(crate) headers: HeaderMap,
    pub(crate) body: Bytes,
}

impl Answer {
    /// The body of a successful answer.
    pub(crate) fn json<T: DeserializeOwned>(&self) -> Result<T> {
        anyhow::ensure!(self.status.is_success(), "unexpected failure: {self:?}");
        serde_json::from_slice(&self.body).with_context(|| format!("unexpected body: {self:?}"))
    }

    /// The body of a failure.
    pub(crate) fn error(&self) -> Result<ApiErrorBody> {
        serde_json::from_slice(&self.body).with_context(|| format!("not an API error: {self:?}"))
    }

    pub(crate) fn refused_as(&self) -> Result<(u16, ApiErrorCode)> {
        Ok((self.status.as_u16(), self.error()?.code))
    }
}
