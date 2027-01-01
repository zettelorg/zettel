//! The operations that cannot succeed in the sweep.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result, ensure};
use axum::http::Method;
use serde_json::{Value, json};
use zettel_api::{AppSignInPurpose, SetupToken};
use zettel_db::{Db, SecretHash};
use zettel_test_support::TestDb;

use super::app::{QUESTION, TheApp};
use super::rig::{Browser, CONNECT, Rig, START, link};
use super::{rules, scim};
use crate::assistant::texts;
use crate::described;
use crate::support::{Answer, App};
use crate::sweep::SUCCEEDS_ELSEWHERE;

/// Which operations have succeeded.
#[derive(Default)]
struct Seen(BTreeSet<String>);

impl Seen {
    fn success(&mut self, method: &Method, path: &str, answer: &Answer) -> Result<()> {
        ensure!(answer.status.is_success(), "{method} {path}: {answer:?}");
        let operation = described::operation(method, path)?.context("no such operation")?;
        let name = format!("{} {}", operation.method, operation.path);
        self.0.insert(name);
        Ok(())
    }
}

#[tokio::test]
async fn what_cannot_succeed_in_the_sweep_succeeds_here() -> Result<()> {
    let mut seen = Seen::default();
    claim(&mut seen).await?;

    let rig = Rig::new().await?;
    let mut ana = Browser::of(&rig.ana);
    let answer = ana.post(&rig.app, START, link()).await?;
    seen.success(&Method::POST, START, &answer)?;
    rig.go(&mut ana, link(), &rig.who).await?;
    let answer = ana.get(&rig.app, CONNECT).await?;
    seen.success(&Method::GET, CONNECT, &answer)?;
    let question: Value = answer.json()?;
    let yes = json!({ "id": question["id"] });
    let answer = ana.post(&rig.app, CONNECT, yes).await?;
    seen.success(&Method::POST, CONNECT, &answer)?;
    let connection = "/api/me/sign-in/oidc";
    let answer = ana.delete(&rig.app, connection).await?;
    seen.success(&Method::DELETE, connection, &answer)?;
    let mut root = Browser::of(&rig.root);
    let edit = rules::joins("family", "nowhere", "member", "follow");
    let (seen_by_root, answer) = rules::set(&rig, &mut root, &edit).await?;
    assert_eq!(seen_by_root["place"], "no_workspace");
    seen.success(&Method::POST, rules::RULES, &answer)?;
    let secret = json!({ "before": "ends_now" });
    let answer = root.post(&rig.app, scim::SECRET, secret).await?;
    seen.success(&Method::POST, scim::SECRET, &answer)?;
    let app = TheApp::new(AppSignInPurpose::SignIn, 1);
    rig.connect(&rig.root, &rig.who).await?;
    rig.go(&mut ana, app.start(), &rig.who).await?;
    let answer = ana.get(&rig.app, QUESTION).await?;
    seen.success(&Method::GET, QUESTION, &answer)?;
    let question: Value = answer.json()?;
    let yes = json!({ "id": question["id"], "answer": "yes" });
    let answer = ana.post(&rig.app, QUESTION, yes).await?;
    seen.success(&Method::POST, QUESTION, &answer)?;
    rig.db.close().await?;
    seen.success(&Method::POST, scim::HELD, &scim::synced::sweep().await?)?;
    for (method, path, answer) in texts::read_and_stopped().await? {
        seen.success(&method, &path, &answer)?;
    }

    assert_eq!(seen.0, SUCCEEDS_ELSEWHERE.map(str::to_owned).into());
    Ok(())
}

async fn claim(seen: &mut Seen) -> Result<()> {
    let db = TestDb::new().await?;
    let token = SetupToken::from_bytes(&[1; 32]);
    let waiting = Db::from_pool(db.pool().clone());
    waiting.replace_setup_token(&SecretHash::of(&token)).await?;
    let body = json!({
        "token": token.expose(), "email": "ana@example.org", "display_name": "Ana",
        "password": "correct horse", "workspace_name": "Smith Family",
    });
    let path = "/api/setup";
    let call = App::new(&db).call(Method::POST, path);
    let answer = call.json(body.to_string()).send().await?;
    seen.success(&Method::POST, path, &answer)?;
    db.close().await
}
