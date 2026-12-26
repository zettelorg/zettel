//! Setting the server up, signing in, and the account itself.

mod admin;
mod command_line;
mod login;
mod me;
mod setup;

use anyhow::{Context as _, Result};
use axum::http::{Method, header};
use zettel_test_support::fixtures::Actor;

use crate::support::{Answer, App};

/// The body of a sign-in.
fn typed(email: &str, password: &str) -> String {
    serde_json::json!({ "email": email, "password": password }).to_string()
}

async fn sign_in(app: &App, email: &str, password: &str) -> Result<Answer> {
    let call = app.call(Method::POST, "/api/auth/login");
    call.json(typed(email, password)).send().await
}

/// The `Cookie` header that a browser sends after `answer`.
fn cookie_from(answer: &Answer) -> Result<String> {
    let set = answer.headers.get(header::SET_COOKIE);
    let set = set.context("no cookie")?.to_str()?;
    let (pair, flags) = set.split_once(';').context("no flags")?;
    assert!(flags.contains("HttpOnly"), "{flags}");
    Ok(pair.to_owned())
}

/// Whether `cookie` is of somebody who is signed in.
async fn is_signed_in(app: &App, cookie: &str) -> Result<bool> {
    let call = app.call(Method::GET, "/api/session");
    let answer = call.header(header::COOKIE, cookie).send().await?;
    let state: zettel_api::SessionState = answer.json()?;
    Ok(matches!(
        state,
        zettel_api::SessionState::Authenticated { .. }
    ))
}

async fn is_still_signed_in(app: &App, actor: &Actor) -> Result<bool> {
    is_signed_in(app, &actor.cookie()).await
}
