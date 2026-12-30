//! What the sign-in provider says by itself about people and groups, over HTTP, as authentik sends it. What follows from it
//! for accounts is in `crates/db/tests/db/sso/scim`.

mod admin;
mod days;
mod door;
mod protocol;
mod random;
pub(super) mod synced;
mod twice;
mod ways;

use anyhow::{Context as _, Result};
use axum::http::{HeaderName, Method, header};
use serde_json::{Value, json};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use zettel_api::{GroupEffect, GroupRule, InviteRole, ScimAccess, ScimSettings};
use zettel_oidc_mock::{Listing, Outgoing, Persona};
use zettel_server::{Config, follow_the_list};
use zettel_test_support::until;

use super::join::workspaces;
use super::rig::{Browser, Rig};
use crate::support::Answer;

pub(super) const SCIM: &str = "/api/admin/sso/scim";
pub(super) const SECRET: &str = "/api/admin/sso/scim/secret";
pub(super) const HELD: &str = "/api/admin/sso/scim/held";
pub(super) const BASE: &str = "/api/scim/v2";
const KIND: HeaderName = header::CONTENT_TYPE;

/// A server with a provider that keeps its list there, and with the rules `family=family:member:follow` and `wiki=wiki:guest:follow`. Nobody gets an
/// account by signing in, so whoever has one has it from the list.
struct Listed {
    rig: Rig,
    secret: String,
    root: Browser,
    list: Listing,
}

fn setup(config: &mut Config) {
    let Some(sso) = &mut config.sso else { return };
    let family = "family".to_owned().try_into().ok();
    sso.workspaces.extend(family.map(|workspace| GroupRule {
        group: "family".to_owned(),
        workspace,
        role: InviteRole::Member,
        effect: GroupEffect::Follow,
    }));
    let wiki = "wiki".to_owned().try_into().ok();
    sso.workspaces.extend(wiki.map(|workspace| GroupRule {
        group: "wiki".to_owned(),
        workspace,
        role: InviteRole::Guest,
        effect: GroupEffect::Follow,
    }));
}

async fn make_secret(rig: &Rig, root: &mut Browser, before: &str) -> Result<String> {
    let made = root
        .post(&rig.app, SECRET, json!({ "before": before }))
        .await?;
    let made: Value = made.json()?;
    Ok(made["secret"].as_str().context("no secret")?.to_owned())
}

impl Listed {
    async fn new() -> Result<Self> {
        Self::with(setup).await
    }

    async fn with(change: impl FnOnce(&mut Config)) -> Result<Self> {
        let rig = Rig::with(change).await?;
        workspaces(&rig).await?;
        let mut root = Browser::of(&rig.root);
        let secret = make_secret(&rig, &mut root, "ends_now").await?;
        Ok(Self {
            rig,
            secret,
            root,
            list: Listing::new(),
        })
    }

    /// `name`, in these groups at the provider, whose account there is active or not.
    fn at_provider(&self, name: &str, groups: &[&str]) -> Persona {
        let mut who = Persona::new(name);
        who.groups = groups.iter().map(|&group| group.to_owned()).collect();
        self.rig.provider.welcome(who.clone());
        who
    }

    /// The provider sends all that it has.
    async fn sync(&mut self) -> Result<()> {
        let everybody = self.rig.provider.everybody();
        let (rig, secret) = (&self.rig, &self.secret);
        let mut send = async |request| send(rig, secret, request).await;
        self.list.synchronise(&everybody, &mut send).await
    }

    /// The same, and the server looks at the rules for whoever that is about.
    async fn sync_and_follow(&mut self) -> Result<()> {
        self.sync().await?;
        self.follow().await
    }

    async fn follow(&self) -> Result<()> {
        follow(&self.rig).await
    }

    /// One request with the secret.
    async fn ask(&self, method: Method, path: &str, body: Option<Value>) -> Result<Answer> {
        call(&self.rig, &self.secret, (method, path, body)).await
    }

    async fn access(&mut self) -> Result<ScimAccess> {
        let settings: ScimSettings = self.root.get(&self.rig.app, SCIM).await?.json()?;
        settings.access.context("it is off")
    }

    async fn close(self) -> Result<()> {
        self.rig.db.close().await
    }
}

/// The server looks at the rules for everybody who is due.
async fn follow(rig: &Rig) -> Result<()> {
    let stop = CancellationToken::new();
    let mut server = JoinSet::new();
    server.spawn(follow_the_list(rig.state.clone(), stop.clone()));
    let due = "SELECT i.subject FROM identities i JOIN users u ON u.id = i.user_id AND u.disabled_at IS NULL
                WHERE i.follow_due_at IS NOT NULL";
    let done = until("the rules were looked at", async || {
        Ok(rig.count(due).await? == 0)
    });
    done.await?;
    stop.cancel();
    while let Some(ended) = server.join_next().await {
        ended?;
    }
    Ok(())
}

/// Without any word about where it comes from, as from a program.
async fn call(
    rig: &Rig,
    secret: &str,
    (method, path, body): (Method, &str, Option<Value>),
) -> Result<Answer> {
    let call = rig
        .app
        .call_from_anywhere(method, &format!("{BASE}{path}"))
        .header(header::AUTHORIZATION, format!("Bearer {secret}"));
    let call = match body {
        Some(body) => {
            let mut call = call.json(body.to_string());
            call = call.header(KIND, "application/scim+json");
            call
        }
        None => call,
    };
    call.send().await
}

async fn send(rig: &Rig, secret: &str, request: Outgoing) -> Result<(u16, Value)> {
    let method = Method::from_bytes(request.method.as_bytes())?;
    let answer = call(rig, secret, (method, &request.path, request.body)).await?;
    let body = if answer.body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&answer.body)?
    };
    Ok((answer.status.as_u16(), body))
}
