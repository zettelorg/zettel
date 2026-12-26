//! One pass over every operation in the OpenAPI document, trying everybody who must not get in.
//!
//! What a route promises is in the document itself, as `x-audience` (who may call it), `x-token` (the
//! least scope an API token needs), `x-level` (the least level on the page or space it is about),
//! `x-in-space` (a token for one space may call it) and `x-effect` (what it does to things).
//! Each operation has one [`Case`] with ids that exist and a body that is valid, so a refusal can only
//! come from who is calling.
//!
//! A new route needs a case in the file of its area. While its handler is a stub, the case is also
//! in that file's `NOT_BUILT`; take it out when the handler is written.

mod cases_identity;
mod cases_live;
mod cases_pages;
mod cases_spaces;
mod cases_sso;
mod cases_tenancy;
mod confined;
mod effects;
mod levels;
mod world;

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context as _, Result, bail, ensure};
use axum::http::{HeaderName, Method, StatusCode};
use serde_json::Value;
use zettel_api::{AccessLevel, ApiErrorCode, TokenScope, WorkspaceId};
use zettel_ops::{Catalog, Effect, Operation};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::Actor;

use self::world::{Audience, Caller, Credential, World, swapped, tenant_rows};
use crate::support::{Answer, App, Call};

/// How to call one operation so that it succeeds in workspace A.
struct Case {
    /// Method and path, as in the OpenAPI document.
    op: &'static str,
    /// Every `{parameter}` in the path.
    path: fn(&World) -> Vec<(&'static str, String)>,
    /// With its `?`, or empty.
    query: fn(&World) -> String,
    /// `null` for none.
    body: fn(&World) -> Value,
    caller: Caller,
    success: StatusCode,
}

/// The cases of one area, and which of them end in a stub.
struct Area {
    cases: Vec<Case>,
    not_built: &'static [&'static str],
}

const WORKSPACE: &str = "/api/workspaces/{workspace_id}";

/// What the document says about an operation.
struct Promise {
    audience: Audience,
    token: Option<TokenScope>,
    level: Option<AccessLevel>,
    in_space: bool,
    /// `None` for a route that only the server of a sign-in provider calls.
    effect: Option<Effect>,
}

fn promises() -> Result<BTreeMap<String, Promise>> {
    let catalog = Catalog::read(&zettel_server::document())?;
    let document: Value = serde_json::from_str(&zettel_server::openapi_json()?)?;
    let mut promises = BTreeMap::new();
    for (path, item) in document["paths"].as_object().context("no paths")? {
        for (method, operation) in item.as_object().context("not an object")? {
            let method = method.to_uppercase();
            let op = format!("{method} {path}");
            let read =
                zettel_ops::Method::from_name(&method).and_then(|method| catalog.at(&method, path));
            let promise = promise(operation, read).with_context(|| op.clone())?;
            promises.insert(op, promise);
        }
    }
    Ok(promises)
}

fn promise(operation: &Value, read: Option<&Operation>) -> Result<Promise> {
    let audience = operation["x-audience"].as_str().context("no x-audience")?;
    let audience = Audience::read(audience)?;
    let token = match (operation["x-token"].as_str(), audience) {
        (None, Audience::Public | Audience::Provider) | (Some("none"), _) => None,
        (Some(scope), _) => Some(TokenScope::try_from(scope)?),
        (None, _) => bail!("no x-token"),
    };
    let level = serde_json::from_value(operation["x-level"].clone()).context("x-level")?;
    Ok(Promise {
        audience,
        token,
        level,
        in_space: read.is_some_and(|read| read.in_space),
        effect: read.map(|read| read.effect),
    })
}

/// One case against one fresh world.
struct Sweep<'a> {
    case: &'a Case,
    promise: &'a Promise,
    is_built: bool,
    world: World,
    db: TestDb,
    app: App,
}

impl<'a> Sweep<'a> {
    async fn new(case: &'a Case, promise: &'a Promise, is_built: bool) -> Result<Self> {
        let db = TestDb::new().await?;
        Ok(Self {
            case,
            promise,
            is_built,
            world: World::create(&db).await?,
            app: App::new(&db),
            db,
        })
    }
}

impl Sweep<'_> {
    fn is_in_workspace(&self) -> bool {
        self.case.op.contains(WORKSPACE)
    }

    fn method(&self) -> Result<Method> {
        let (method, _) = self.case.op.split_once(' ').context("no method")?;
        Ok(method.parse()?)
    }

    fn params(&self) -> Vec<(&'static str, String)> {
        (self.case.path)(&self.world)
    }

    /// The case with `params` in its path, sent by nobody.
    fn call(&self, params: &[(&str, String)]) -> Result<Call> {
        self.call_about(params, &self.world)
    }

    /// The same with the query and the body for `world`.
    fn call_about(&self, params: &[(&str, String)], world: &World) -> Result<Call> {
        let (_, template) = self.case.op.split_once(' ').context("no path")?;
        let mut path = template.to_owned();
        for (name, value) in params {
            path = path.replace(&format!("{{{name}}}"), value);
        }
        ensure!(!path.contains('{'), "a parameter is missing: {path}");
        let uri = path + &(self.case.query)(world);
        // The server of a provider says nothing about where its request comes from.
        let call = if self.promise.audience == Audience::Provider {
            self.app.call_from_anywhere(self.method()?, &uri)
        } else {
            self.app.call(self.method()?, &uri)
        };
        let body = (self.case.body)(world);
        Ok(if body.is_null() {
            call
        } else {
            call.json(body.to_string())
        })
    }

    async fn send_as(&self, credential: &Credential) -> Result<Answer> {
        credential.add_to(self.call(&self.params())?).send().await
    }

    /// Sends the case with `credential` and expects to be refused with `code`.
    async fn refuses(&self, credential: &Credential, code: ApiErrorCode, who: &str) -> Result<()> {
        let answer = self.send_as(credential).await?;
        let (status, got) = answer.refused_as().with_context(|| who.to_owned())?;
        ensure!(
            got == code,
            "{who}: got {status} {got:?} instead of {code:?}"
        );
        Ok(())
    }

    async fn run(&self) -> Result<()> {
        if !self.promise.audience.is_open() {
            let nobody = &Credential::None;
            self.refuses(nobody, ApiErrorCode::Unauthenticated, "nobody")
                .await?;
        }
        if self.is_in_workspace() {
            self.strangers_learn_nothing().await?;
            self.ids_of_another_workspace_are_unknown().await?;
            if !self.promise.in_space {
                confined::is_refused(self).await?;
            }
        }
        self.people_outside_the_audience_are_forbidden().await?;
        self.tokens_need_their_scope().await?;
        if self.method()? == Method::GET {
            self.the_whole_audience_gets_in().await?;
        }
        let before = effects::AccessRows::read(&self.db).await?;
        self.the_caller_succeeds().await?;
        let after = effects::AccessRows::read(&self.db).await?;
        effects::check(self.promise.effect, &before, &after)
    }

    /// Someone who is not in the workspace gets the answer they would get if it did not exist.
    async fn strangers_learn_nothing(&self) -> Result<()> {
        let nowhere = self.nowhere().await?;
        let (a, b) = (&self.world.a, &self.world.b);
        let foreign = b
            .api_token(&self.db, &self.world.both, TokenScope::Admin)
            .await?;
        for (who, credential) in [
            ("an outsider", Credential::cookie(&self.world.outsider)),
            (
                "an instance admin",
                Credential::cookie(&self.world.instance_admin),
            ),
            (
                "a member of another workspace",
                Credential::cookie(&b.owner),
            ),
            ("a token for another workspace", Credential::Token(foreign)),
        ] {
            let answer = self.send_as(&credential).await?;
            ensure!(
                answer.status == StatusCode::NOT_FOUND && answer.body == nowhere,
                "{who} is told about workspace {}: {answer:?}",
                a.slug
            );
        }
        Ok(())
    }

    /// The body for a workspace that does not exist.
    async fn nowhere(&self) -> Result<axum::body::Bytes> {
        let mut params = self.params();
        for (name, value) in &mut params {
            if *name == "workspace_id" {
                *value = WorkspaceId::generate().0.to_string();
            }
        }
        let owner = Credential::cookie(&self.world.a.owner);
        let answer = owner.add_to(self.call(&params)?).send().await?;
        ensure!(
            answer.refused_as()? == (404, ApiErrorCode::NotFound),
            "{answer:?}"
        );
        Ok(answer.body)
    }

    /// An owner of both workspaces names A in the path, and something in B after it. Nothing else
    /// would notice a query that forgets the workspace.
    async fn ids_of_another_workspace_are_unknown(&self) -> Result<()> {
        let other = swapped(&self.world);
        let foreign = (self.case.path)(&other);
        let before = tenant_rows(&self.db, &self.world.b).await?;
        for (name, value) in foreign {
            if name == "workspace_id" {
                continue;
            }
            let mut params = self.params();
            for param in &mut params {
                if param.0 == name {
                    param.1.clone_from(&value);
                }
            }
            let both = Credential::cookie(&self.world.both);
            let answer = both.add_to(self.call(&params)?).send().await?;
            let unknown = answer.status == StatusCode::NOT_FOUND
                || (self.method()? == Method::DELETE && answer.status == StatusCode::NO_CONTENT);
            ensure!(
                unknown || self.is_stub(&answer),
                "{name} of another workspace: {answer:?}"
            );
        }
        self.what_is_sent_cannot_name_another_workspace(&other)
            .await?;
        let after = tenant_rows(&self.db, &self.world.b).await?;
        ensure!(
            before == after,
            "workspace B changed: {before:?} became {after:?}"
        );
        Ok(())
    }

    /// The same for ids after the `?` and in the body: the call is refused, or finds nothing.
    async fn what_is_sent_cannot_name_another_workspace(&self, other: &World) -> Result<()> {
        let Case { query, body, .. } = self.case;
        if (query(other), body(other)) == (query(&self.world), body(&self.world)) {
            return Ok(());
        }
        let both = Credential::cookie(&self.world.both);
        let call = both.add_to(self.call_about(&self.params(), other)?);
        let answer = call.send().await?;
        let is_refused = matches!(
            answer.status,
            StatusCode::NOT_FOUND | StatusCode::BAD_REQUEST
        );
        let is_empty = answer.status == StatusCode::OK && levels::is_empty_list(&answer.body);
        ensure!(
            is_refused || is_empty || self.is_stub(&answer),
            "what was sent names something in another workspace: {answer:?}"
        );
        Ok(())
    }

    async fn people_outside_the_audience_are_forbidden(&self) -> Result<()> {
        for actor in self.promise.audience.outside(&self.world) {
            let who = Credential::cookie(actor);
            self.refuses(&who, ApiErrorCode::Forbidden, &actor.email)
                .await?;
        }
        let changes_something = !self.promise.audience.is_open() && self.method()? != Method::GET;
        if changes_something && cases_identity::CROSS_SITE_RULE_IN_FORCE {
            self.other_sites_are_refused().await?;
        }
        Ok(())
    }

    async fn other_sites_are_refused(&self) -> Result<()> {
        let caller = self.case.caller.actor(&self.world);
        let caller = Credential::cookie(caller.context("no caller")?);
        let site = HeaderName::from_static("sec-fetch-site");
        let call = caller.add_to(self.call(&self.params())?);
        let answer = call.header(site, "cross-site").send().await?;
        let refused = answer.refused_as()?;
        ensure!(refused == (403, ApiErrorCode::CrossOrigin), "{answer:?}");
        Ok(())
    }

    /// Tries every scope below the one needed, or all of them when no token may pass. The tokens
    /// belong to an owner, so only their scope can be the reason.
    async fn tokens_need_their_scope(&self) -> Result<()> {
        if self.promise.audience.is_open() {
            return Ok(());
        }
        let a = &self.world.a;
        for scope in TokenScope::ALL {
            if self.promise.token.is_some_and(|needed| *scope >= needed) {
                continue;
            }
            let secret = a.api_token(&self.db, &a.owner, *scope).await?;
            let who = format!("a token with the scope {}", scope.as_str());
            self.refuses(&Credential::Token(secret), ApiErrorCode::Forbidden, &who)
                .await?;
        }
        Ok(())
    }

    /// The document must not promise more than the route gives. Only for GET, which can be repeated
    /// without changing what the last step finds. Where more than `view` is needed on a page, being in
    /// the audience is not enough; see `levels.rs`.
    async fn the_whole_audience_gets_in(&self) -> Result<()> {
        if self.promise.level > Some(AccessLevel::View) {
            return Ok(());
        }
        let a = &self.world.a;
        let people = self.promise.audience.inside(&self.world);
        let mut callers: Vec<_> = people
            .into_iter()
            .map(|actor| (actor.email.clone(), Credential::cookie(actor)))
            .collect();
        if let Some(scope) = self.promise.token {
            let secret = a.api_token(&self.db, &a.owner, scope).await?;
            let who = format!("a token with the scope {}", scope.as_str());
            callers.push((who, Credential::Token(secret)));
        }
        for (who, credential) in callers {
            let answer = self.send_as(&credential).await?;
            let got_in = answer.status == self.case.success || self.is_stub(&answer);
            ensure!(got_in, "{who} belongs to the audience: {answer:?}");
        }
        Ok(())
    }

    /// Last, so that the refusals before cannot come from a wrong id or body.
    async fn the_caller_succeeds(&self) -> Result<()> {
        let caller = self
            .case
            .caller
            .actor(&self.world)
            .map_or(Credential::None, Credential::cookie);
        let answer = self.send_as(&caller).await?;
        if self.is_built {
            ensure!(answer.status == self.case.success, "it failed: {answer:?}");
        } else {
            ensure!(
                self.is_stub(&answer),
                "it does something now, so take it out of NOT_BUILT: {answer:?}"
            );
        }
        Ok(())
    }

    /// Whether the request got through to a handler that is not written yet.
    fn is_stub(&self, answer: &Answer) -> bool {
        !self.is_built && answer.is_stub
    }
}

/// Runs every case of one area and reports all that fail.
async fn sweep(area: Area) -> Result<()> {
    let promises = promises()?;
    let unknown: Vec<_> = area
        .not_built
        .iter()
        .filter(|op| !area.cases.iter().any(|case| case.op == **op))
        .collect();
    ensure!(unknown.is_empty(), "NOT_BUILT without a case: {unknown:?}");
    let mut problems = Vec::new();
    for case in &area.cases {
        let promise = promises.get(case.op).with_context(|| case.op.to_owned())?;
        let is_built = !area.not_built.contains(&case.op);
        let sweep = Sweep::new(case, promise, is_built).await?;
        let mut found = vec![sweep.run().await];
        sweep.db.close().await?;
        if is_built {
            found.push(levels::check(case, promise).await);
        }
        if promise.in_space {
            found.push(confined::check(case, promise, is_built).await);
        }
        for problem in found.into_iter().filter_map(Result::err) {
            problems.push(format!("{}: {problem:#}", case.op));
        }
    }
    ensure!(problems.is_empty(), "\n{}", problems.join("\n"));
    Ok(())
}

#[test]
fn every_operation_has_a_case() -> Result<()> {
    let mut left: BTreeSet<String> = promises()?.into_keys().collect();
    let areas = [
        cases_identity::area(),
        cases_tenancy::area(),
        cases_sso::area(),
        cases_spaces::area(),
        cases_pages::area(),
        cases_live::area(),
    ];
    for case in areas.iter().flat_map(|area| &area.cases) {
        assert!(
            left.remove(case.op),
            "{} is not in the OpenAPI document, or has two cases",
            case.op
        );
    }
    assert!(left.is_empty(), "no case for {left:?}");
    Ok(())
}

#[tokio::test]
async fn sweep_identity() -> Result<()> {
    sweep(cases_identity::area()).await
}

#[tokio::test]
async fn sweep_tenancy() -> Result<()> {
    sweep(cases_tenancy::area()).await
}

#[tokio::test]
async fn sweep_sso() -> Result<()> {
    sweep(cases_sso::area()).await
}

#[tokio::test]
async fn sweep_spaces() -> Result<()> {
    sweep(cases_spaces::area()).await
}

#[tokio::test]
async fn sweep_pages() -> Result<()> {
    sweep(cases_pages::area()).await
}

#[tokio::test]
async fn sweep_live() -> Result<()> {
    sweep(cases_live::area()).await
}

fn no_params(_: &World) -> Vec<(&'static str, String)> {
    Vec::new()
}

/// For a route with nothing in its path but the workspace.
fn in_workspace(world: &World) -> Vec<(&'static str, String)> {
    vec![("workspace_id", world.a.id.0.to_string())]
}

fn no_query(_: &World) -> String {
    String::new()
}

fn no_body(_: &World) -> Value {
    Value::Null
}

fn id_of(actor: &Actor) -> String {
    actor.id.0.to_string()
}
