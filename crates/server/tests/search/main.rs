//! Search in a large workspace, over HTTP: whether the right page is found, and how long it takes.
//!
//! The pages and the queries are those of `zettel-search-eval`, which asks the index alone. Here they are in a
//! database, and Ana asks the server.

mod corpus;
mod quality;
mod speed;

use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, header};
use serde_json::{Value, json};
use tower::ServiceExt as _;
use zettel_api::{SearchResponse, WorkspaceId};
use zettel_test_support::fixtures::Actor;

/// Somebody who searches in a workspace.
#[derive(Debug, Clone)]
struct Asker {
    router: Router,
    workspace: WorkspaceId,
    cookie: String,
}

impl Asker {
    fn new(router: Router, workspace: WorkspaceId, who: &Actor) -> Self {
        Self {
            router,
            workspace,
            cookie: who.cookie(),
        }
    }

    /// What is found for a text that is still being typed, and how long that took.
    async fn search(&self, text: &str) -> Result<(SearchResponse, Duration)> {
        let search = json!({
            "text": text, "typing": "in_progress", "filters": [], "sort": "best", "after": null,
        });
        self.ask(&search).await
    }

    async fn ask(&self, search: &Value) -> Result<(SearchResponse, Duration)> {
        let request = Request::builder()
            .method(Method::POST)
            .uri(format!("/api/workspaces/{}/search", self.workspace.0))
            .header(header::COOKIE, &self.cookie)
            .header(header::CONTENT_TYPE, "application/json")
            .header("sec-fetch-site", "same-origin")
            .body(Body::from(search.to_string()))?;
        let began = Instant::now();
        let answer = self.router.clone().oneshot(request).await?;
        let status = answer.status();
        let body = to_bytes(answer.into_body(), usize::MAX).await?;
        let took = began.elapsed();
        ensure!(
            status.is_success(),
            "{status}: {}",
            String::from_utf8_lossy(&body)
        );
        let answer = serde_json::from_slice(&body).context("not an answer")?;
        Ok((answer, took))
    }
}

fn spread(mut times: Vec<Duration>) -> String {
    times.sort_unstable();
    let time = |percent: usize| {
        let at = times.len().saturating_sub(1) * percent / 100;
        times.get(at).copied().unwrap_or_default()
    };
    format!(
        "median {:.1?}, p95 {:.1?}, worst {:.1?}",
        time(50),
        time(95),
        time(100)
    )
}
