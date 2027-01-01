//! One pass over every operation in the OpenAPI document, trying everybody who must not get in.
//!
//! What a route promises is in the document itself, as `x-audience` (who may call it), `x-token` (the
//! least scope an API token needs), `x-level` (the least level on the page or space it is about),
//! `x-in-space` (a token for one space may call it) and `x-effect` (what it does to things).
//! Each operation has one [`Case`] with ids that exist and a body that is valid, so a refusal can only
//! come from who is calling.
//!
//! A new route needs a case in the file of its area. While its handler is a stub, the route says so where it
//! is declared, with `x-not-built`: the sweep holds the mark to what the route does, both ways.

mod areas;
mod cases_assistant;
mod cases_bodies;
mod cases_comments;
mod cases_databases;
mod cases_exports;
mod cases_files;
mod cases_identity;
mod cases_imports;
mod cases_inbox;
mod cases_live;
mod cases_many;
mod cases_pages;
mod cases_previews;
mod cases_properties;
mod cases_public;
mod cases_rows;
mod cases_search;
mod cases_spaces;
mod cases_sso;
mod cases_tags;
mod cases_tenancy;
mod cases_tree;
mod cases_versions;
mod confined;
mod effects;
mod for_assistant;
mod given;
mod heard;
mod levels;
mod listed;
mod lost;
mod makers;
mod names;
mod once;
mod origin;
mod own;
mod promise;
mod rooms;
mod tools;
mod world;

use anyhow::{Context as _, Result, ensure};
use axum::http::{HeaderName, Method, StatusCode};
use serde_json::Value;
use zettel_api::{AccessLevel, ApiErrorCode, TagsOfPage, TokenScope, WorkspaceId};
use zettel_ops::{Answer as Documented, Audience, Body, Effect, Place};
use zettel_test_support::TestDb;

use self::given::{
    after_the_latest, after_the_newest, after_the_start, id_of, in_workspace, no_body, no_params,
    no_query,
};
use self::origin::Origin;
use self::promise::{Promise, promises};
use self::world::{Caller, Credential, World, swapped, tenant_rows};
use crate::described;
use crate::support::{Answer, App, Call};

/// How to call one operation so that it succeeds in workspace A.
struct Case {
    /// Method and path, as in the OpenAPI document.
    op: &'static str,
    /// Every `{parameter}` in the path.
    path: fn(&World) -> Vec<(&'static str, String)>,
    /// With its `?`, or empty.
    query: fn(&World) -> String,
    /// `null` for none. For a route that takes bytes, a string of them.
    body: fn(&World) -> Value,
    caller: Caller,
    success: StatusCode,
}

/// Their cases end in a refusal, because the world of the sweep has no provider and is claimed. The test in
/// `sso/elsewhere.rs` has each of them succeed, and so compares it with the document.
pub(crate) const SUCCEEDS_ELSEWHERE: [&str; 12] = [
    "POST /api/setup",
    "POST /api/auth/sso/{provider}/start",
    "GET /api/auth/connect",
    "POST /api/auth/connect",
    "GET /api/auth/app",
    "POST /api/auth/app",
    "DELETE /api/me/sign-in/{provider}",
    // It takes what a preview has said.
    "POST /api/admin/sso/rules",
    "POST /api/admin/sso/scim/secret",
    // Help with a text is in the memory of the server that somebody has asked: `assistant/texts.rs` asks, reads and stops.
    "GET /api/workspaces/{workspace_id}/pages/{page_id}/text-help/{help_id}",
    "POST /api/workspaces/{workspace_id}/pages/{page_id}/text-help/{help_id}/stop",
    // It takes what the page has said, about people from whom the provider's list would take something.
    "POST /api/admin/sso/scim/held",
];

/// A parameter that a route refuses beside another one, which its case sends. `the_tree_of_a_space_is_a_list_and_for_a_model_a_text` in `pages/mod.rs`
/// sends this one.
const NOT_TOGETHER: [(&str, &str); 1] = [("get_page_tree", "space_id")];

const WORKSPACE: &str = "/api/workspaces/{workspace_id}";

/// One case against one fresh world.
struct Sweep<'a> {
    case: &'a Case,
    promise: &'a Promise,
    is_built: bool,
    /// On the heap: every check holds one while it waits.
    world: Box<World>,
    db: TestDb,
    app: App,
}

impl<'a> Sweep<'a> {
    async fn new(origin: &Origin, case: &'a Case, promise: &'a Promise) -> Result<Self> {
        let (db, world) = origin.copy().await?;
        Ok(Self {
            case,
            promise,
            is_built: promise.is_built(),
            world,
            app: rooms::app_for(case.op, &db).await?,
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
        self.call_on(&self.app, params, world)
    }

    /// The same on another server with this database.
    fn call_on(&self, app: &App, params: &[(&str, String)], world: &World) -> Result<Call> {
        let sent = (self.case.body)(world);
        self.call_with(app, params, (&(self.case.query)(world), sent))
    }

    /// The same with another query and another body than the case has.
    fn call_with(
        &self,
        app: &App,
        params: &[(&str, String)],
        (query, sent): (&str, Value),
    ) -> Result<Call> {
        let (_, template) = self.case.op.split_once(' ').context("no path")?;
        let mut path = template.to_owned();
        for (name, value) in params {
            path = path.replace(&format!("{{{name}}}"), value);
        }
        ensure!(!path.contains('{'), "a parameter is missing: {path}");
        let uri = path + query;
        // The server of a provider says nothing about where its request comes from.
        let call = if self.promise.operation.is_none() {
            app.call_from_anywhere(self.method()?, &uri)
        } else {
            app.call(self.method()?, &uri)
        };
        let takes_bytes = self
            .promise
            .operation
            .is_some_and(|operation| operation.body == Body::Bytes);
        Ok(match (sent, takes_bytes) {
            (Value::Null, _) => call,
            (Value::String(bytes), true) => call.bytes(bytes),
            (json, _) => call.json(json.to_string()),
        })
    }

    fn body(&self) -> Value {
        (self.case.body)(&self.world)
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
        self.the_case_says_what_the_document_says()?;
        if !world::is_open(self.promise.audience()) {
            let nobody = &Credential::None;
            self.refuses(nobody, ApiErrorCode::Unauthenticated, "nobody")
                .await?;
            self.a_public_link_opens_nothing_else().await?;
        }
        if self.is_in_workspace() {
            self.strangers_learn_nothing().await?;
            self.ids_of_another_workspace_are_unknown().await?;
            if !self.promise.in_space() {
                confined::is_refused(self).await?;
            }
        }
        self.people_outside_the_audience_are_forbidden().await?;
        if self.promise.audience() == Some(Audience::WorkspaceMaker) {
            makers::check(self).await?;
        }
        self.tokens_need_their_scope().await?;
        own::check(self).await?;
        if self.promise.effect() == Some(Effect::Read) && !own::is_own(self.case.op) {
            self.the_whole_audience_gets_in().await?;
        }
        let caller = self.caller().await?;
        names::check(self, &caller).await?;
        let before = effects::Rows::read(&self.db).await?;
        let (known, mut told) = (heard::versions(&self.db).await?, self.app.commits());
        self.it_succeeds(&caller).await?;
        rooms::until_settled(&self.app, &self.db).await?;
        heard::check(&known, &heard::versions(&self.db).await?, &mut told).await?;
        let after = effects::Rows::read(&self.db).await?;
        effects::check(self.promise.effect(), &before, &after)
    }

    /// Whoever has the secret of a public link is nobody here, however they show it.
    async fn a_public_link_opens_nothing_else(&self) -> Result<()> {
        for credential in self.world.public.shown_as_a_credential() {
            self.refuses(&credential, ApiErrorCode::Unauthenticated, "a visitor")
                .await?;
        }
        Ok(())
    }

    /// Whether what is sent is documented, and the case sends everything that can be in the query, so that
    /// a parameter that is missing in the document is noticed. What comes back is compared in `support.rs`.
    fn the_case_says_what_the_document_says(&self) -> Result<()> {
        let Some(operation) = self.promise.operation else {
            return Ok(());
        };
        let query = (self.case.query)(&self.world);
        let query = query.trim_start_matches('?');
        let body = (self.case.body)(&self.world);
        let body = if body.is_null() {
            String::new()
        } else {
            body.to_string()
        };
        described::request(operation, query, body.as_bytes())?;
        let sent = described::names(query);
        let known = operation
            .parameters
            .iter()
            .filter(|it| it.place == Place::Query);
        for parameter in known {
            let name = parameter.name.as_str();
            let is_left_out = NOT_TOGETHER.contains(&(operation.id.as_str(), name));
            ensure!(
                sent.contains(name) != is_left_out,
                "the case does not send {name}, or need not leave it out: {query:?}"
            );
        }
        let success = self.case.success.as_u16();
        let expected = match operation.answer {
            // `oneshot` cannot upgrade.
            Documented::Socket => StatusCode::UPGRADE_REQUIRED.as_u16(),
            Documented::Nothing
            | Documented::Json(_)
            | Documented::Bytes(_)
            | Documented::Events(_)
            | Documented::Redirect => operation.status,
        };
        ensure!(
            success == expected || SUCCEEDS_ELSEWHERE.contains(&self.case.op),
            "the case ends with {success}, and the document says {expected}"
        );
        Ok(())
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
                || (self.method()? == Method::DELETE && self.had_no_such_thing(name, &answer));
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

    /// Whether a DELETE that names something in another workspace as `name` has found nothing to take away. Only a page
    /// that is asked to lose a tag is there all the same: it says what tags it has, and that they are what they were.
    fn had_no_such_thing(&self, name: &str, answer: &Answer) -> bool {
        match answer.status {
            StatusCode::NO_CONTENT => true,
            StatusCode::OK if name == "tag_id" => answer.json::<TagsOfPage>().is_ok_and(|now| {
                let page = ("page_id", now.id.0.to_string());
                now.was.is_none() && self.params().contains(&page)
            }),
            _ => false,
        }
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
        for actor in world::outside(self.promise.audience(), &self.world) {
            let who = Credential::cookie(actor);
            self.refuses(&who, ApiErrorCode::Forbidden, &actor.email)
                .await?;
        }
        let changes_something =
            !world::is_open(self.promise.audience()) && self.method()? != Method::GET;
        if changes_something {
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
        if world::is_open(self.promise.audience()) {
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

    /// The document must not promise more than the route gives. Only for what reads, a GET or a search, which
    /// can be repeated without changing what the last step finds. A token that reads is enough for either. Where more than `view` is needed on a page, being in
    /// the audience is not enough; see `levels.rs`.
    async fn the_whole_audience_gets_in(&self) -> Result<()> {
        if self.promise.level > Some(AccessLevel::View) {
            return Ok(());
        }
        let a = &self.world.a;
        let people = world::inside(self.promise.audience(), &self.world);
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

    /// Whoever the case names, with what the route wants to see of them.
    async fn caller(&self) -> Result<Credential> {
        let actor = self.case.caller.actor(&self.world);
        Ok(match (actor, self.promise.audience(), self.promise.token) {
            (None, _, _) => Credential::None,
            (Some(actor), Some(Audience::Token), Some(scope)) => {
                Credential::Token(self.world.a.api_token(&self.db, actor, scope).await?)
            }
            (Some(actor), _, _) => Credential::cookie(actor),
        })
    }

    /// Last, so that the refusals before cannot come from a wrong id or body. What the case leaves out is sent as
    /// `null`, which says the same.
    async fn it_succeeds(&self, caller: &Credential) -> Result<()> {
        let body = match self.promise.operation {
            Some(operation) => names::with_nulls(operation, self.body())?,
            None => self.body(),
        };
        let query = (self.case.query)(&self.world);
        let call = self.call_with(&self.app, &self.params(), (&query, body))?;
        let answer = caller.add_to(call).send().await?;
        if !self.is_built {
            ensure!(
                self.is_stub(&answer),
                "it does something now, so take `x-not-built` off its handler: {answer:?}"
            );
            return Ok(());
        }
        ensure!(answer.status == self.case.success, "it failed: {answer:?}");
        let operation = self.promise.operation;
        if let Some(operation) = operation.filter(|_| answer.status.is_success()) {
            let has_items = described::has_items(operation, &answer)?;
            ensure!(
                has_items,
                "an empty list shows nothing of its type: {answer:?}"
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
async fn sweep(cases: Vec<Case>) -> Result<()> {
    let promises = promises()?;
    let origin = Origin::new().await?;
    let mut problems = Vec::new();
    for case in &cases {
        let promise = promises.get(case.op).with_context(|| case.op.to_owned())?;
        let sweep = Sweep::new(&origin, case, promise).await?;
        let swept = Box::pin(sweep.run()).await;
        sweep.db.close().await?;
        let mut found = vec![swept];
        if promise.is_built() {
            found.push(Box::pin(levels::check(&origin, case, promise)).await);
            found.push(Box::pin(once::check(&origin, case, promise)).await);
            found.push(Box::pin(lost::check(&origin, case, promise)).await);
        }
        if promise.in_space() {
            found.push(Box::pin(confined::check(&origin, case, promise)).await);
        }
        found.push(Box::pin(for_assistant::check(&origin, case, promise)).await);
        for problem in found.into_iter().filter_map(Result::err) {
            problems.push(format!("{}: {problem:#}", case.op));
        }
    }
    origin.close().await?;
    ensure!(problems.is_empty(), "\n{}", problems.join("\n"));
    Ok(())
}
