//! Connections to providers of language models, from what an admin enters to what a member is asked. The provider is
//! a made-up one on this machine.

mod connections;
mod conversations;
mod reads;
mod workspace;

use std::time::Duration;

use anyhow::{Context as _, Result};
use axum::http::Method;
use serde_json::{Value, json};
use zettel_ai_mock::MockModels;
use zettel_api::{AiCheck, AiConnection, AiConnectionId, AiOverview};
use zettel_server::{Config, SecretKey};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, World};

use crate::support::{Answer, App};

const OVERVIEW: &str = "/api/admin/assistant";
const CONNECTIONS: &str = "/api/admin/assistant/connections";

struct Rig {
    db: TestDb,
    world: World,
    app: App,
}

/// A server with this secret key, or none.
fn server(db: &TestDb, secret_key: Option<&str>) -> Result<App> {
    let mut config = Config::for_tests();
    let key = secret_key.map(|digits| SecretKey::parse("ZETTEL_SECRET_KEY", &digits.repeat(32)));
    config.secret_key = key.transpose()?;
    Ok(App::with_config(db, config))
}

impl Rig {
    async fn new() -> Result<Self> {
        let db = TestDb::new().await?;
        Ok(Self {
            world: World::create(&db).await?,
            app: server(&db, Some("ab"))?,
            db,
        })
    }

    async fn send(&self, by: &Actor, method: Method, uri: &str, body: Value) -> Result<Answer> {
        let call = self.app.call(method, uri).cookie(by);
        let call = if body.is_null() {
            call
        } else {
            call.json(body.to_string())
        };
        call.send().await
    }

    /// As the admin of the server.
    async fn as_root(&self, method: Method, uri: &str, body: Value) -> Result<Answer> {
        let root = &self.world.instance_admin;
        self.send(root, method, uri, body).await
    }

    async fn overview(&self) -> Result<AiOverview> {
        let answer = self.as_root(Method::GET, OVERVIEW, Value::Null).await?;
        answer.json()
    }

    async fn add(&self, input: Value) -> Result<AiConnection> {
        let answer = self.as_root(Method::POST, CONNECTIONS, input).await?;
        answer.json()
    }

    async fn change(&self, id: AiConnectionId, input: Value) -> Result<Answer> {
        let uri = format!("{CONNECTIONS}/{}", id.0);
        self.as_root(Method::PUT, &uri, input).await
    }

    /// Checks a connection, and waits for what comes of it.
    async fn check(&self, id: AiConnectionId, model: Option<&str>) -> Result<AiCheck> {
        let uri = format!("{CONNECTIONS}/{}/check", id.0);
        let body = json!({ "model": model });
        let answer = self.as_root(Method::POST, &uri, body).await?;
        anyhow::ensure!(answer.status == 204, "{answer:?}");
        for _ in 0..2400 {
            let overview = self.overview().await?;
            let mut connections = overview.connections.into_iter();
            let connection = connections.find(|it| it.id == id).context("it is gone")?;
            if connection.check != AiCheck::Running {
                return Ok(connection.check);
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        anyhow::bail!("the check does not end")
    }
}

/// What an admin enters for `provider`, with this change of the key.
fn input(provider: &MockModels, key: Value) -> Value {
    json!({
        "name": "Made up",
        "provider": "compatible",
        "address": provider.address(),
        "key": key,
        "models": [],
        "reach": { "to": "made_by_admins" },
        "person_daily_tokens": 300_000,
        "workspace_daily_tokens": 3_000_000,
    })
}

fn set(key: &str) -> Value {
    json!({ "change": "set", "key": key })
}

fn with(mut input: Value, field: &str, value: impl Into<Value>) -> Value {
    input[field] = value.into();
    input
}
