//! Every tool, made from what the document says about the routes.

use std::fmt;
use std::sync::Arc;

use rmcp::model::{JsonObject, MetaObject, Tool as Definition, ToolAnnotations};
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;
use zettel_api::TokenScope;
use zettel_ops::{Catalog, Effect, Exposure, Method, Operation, OperationId, TokenNeed};

use crate::Caller;
use crate::api::Api;
use crate::approval::{self, Approval, Standing};
use crate::check::check;
use crate::consent::Consent;
use crate::destination;
use crate::excerpt::{self, CONTINUE};
use crate::failure::{Failure, ToolProblem};
use crate::finder;
use crate::input::{Call, Fault, Input};
use crate::options::{Options, Shown};
use crate::reply::Reply;

/// Answers about one page, with the line that a change of it has to have as its destination.
const WITH_DESTINATION: [&str; 3] = ["create_page", "get_page", "read_page"];

/// A route that no tool can be made of.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{id} cannot be a tool: {fault}")]
pub struct NotATool {
    pub id: OperationId,
    pub fault: Fault,
}

/// All tools, by name.
#[derive(Debug)]
pub(crate) struct Tools {
    all: Vec<Tool>,
}

/// One route, as a tool. A route that asks for consent is two.
#[derive(Debug)]
pub(crate) struct Tool {
    pub(crate) definition: Definition,
    pub(crate) route: Operation,
    pub(crate) effect: Effect,
    /// The least scope with which it can succeed.
    pub(crate) needs: TokenScope,
    pub(crate) reached: Reached,
    in_space: bool,
    input: Input,
    consent: Consent,
    /// The field of its answer that has a list.
    list: Option<String>,
}

/// How a client gets to a tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reached {
    /// It is in the short list.
    InCore,
    /// It is in the long list, and can be found and run from the short one.
    ByFinding,
    /// It is in both, and nothing else runs it: whoever allows a tool that runs others for good must not
    /// have allowed this.
    ByName,
}

impl Tools {
    pub(crate) fn read(catalog: &Catalog) -> Result<Self, NotATool> {
        let mut all = Vec::new();
        for route in catalog.operations() {
            let Some((reached, needs)) = reach(route) else {
                continue;
            };
            let not_a_tool = |fault| NotATool {
                id: route.id.clone(),
                fault,
            };
            let tool = Tool::usual(catalog, route, reached, needs).map_err(not_a_tool)?;
            all.extend(tool.agreeing(catalog).map_err(not_a_tool)?);
            all.push(tool);
        }
        all.sort_by(|one, other| one.name().cmp(other.name()));
        Ok(Self { all })
    }

    pub(crate) fn all(&self) -> &[Tool] {
        &self.all
    }

    pub(crate) fn find(&self, name: &str) -> Option<&Tool> {
        self.all.iter().find(|tool| tool.name() == name)
    }

    /// What `tools/list` answers: always in the same order, and by token and address alone.
    pub(crate) fn listed(&self, caller: &Caller, options: Options) -> Vec<Definition> {
        let is_shown = |tool: &&Tool| match (options.tools, tool.reached) {
            (Shown::All, _) | (Shown::Core, Reached::InCore | Reached::ByName) => true,
            (Shown::Core, Reached::ByFinding) => false,
        };
        let offered = self.all.iter().filter(|tool| tool.is_for(caller));
        let mut listed: Vec<_> = offered
            .filter(is_shown)
            .map(|tool| tool.definition.clone())
            .collect();
        match options.tools {
            Shown::All => {}
            Shown::Core => listed.extend(finder::definitions(caller)),
        }
        listed.sort_by(|one, other| one.name.cmp(&other.name));
        listed
    }
}

/// How a client gets to a route, and with which scope. `None` for one that is no tool.
fn reach(route: &Operation) -> Option<(Reached, TokenScope)> {
    let reached = match route.tool {
        Exposure::Core => Reached::InCore,
        Exposure::Listed => Reached::ByFinding,
        Exposure::ByName => Reached::ByName,
        Exposure::Off(_) => return None,
    };
    let needs = match route.token {
        TokenNeed::Read => TokenScope::Read,
        TokenNeed::Write => TokenScope::Write,
        TokenNeed::Full => TokenScope::Full,
        TokenNeed::Admin => TokenScope::Admin,
        TokenNeed::NotAsked | TokenNeed::Refused => return None,
    };
    Some((reached, needs))
}

impl Tool {
    fn usual(
        catalog: &Catalog,
        route: &Operation,
        reached: Reached,
        needs: TokenScope,
    ) -> Result<Self, Fault> {
        let input = Input::of(route, route.effect, catalog.schemas())?;
        let mut tool = Self {
            definition: Definition::default(),
            route: route.clone(),
            effect: route.effect,
            needs,
            reached,
            in_space: route.in_space,
            consent: Consent::Withheld,
            list: excerpt::list_in(route),
            input,
        };
        let text = tool.text();
        tool.define(route.id.to_string(), text);
        Ok(tool)
    }

    /// The same route with consent to a change of who can read the page, if it asks for that. It shares, so
    /// it is reached and allowed like everything that does.
    fn agreeing(&self, catalog: &Catalog) -> Result<Option<Self>, Fault> {
        if !self.input.asks_for_consent() {
            return Ok(None);
        }
        let effect = Effect::Share;
        let mut tool = Self {
            definition: Definition::default(),
            route: self.route.clone(),
            effect,
            needs: self.needs.max(TokenScope::Full),
            reached: Reached::ByName,
            in_space: false,
            consent: Consent::Given,
            list: None,
            input: Input::of(&self.route, effect, catalog.schemas())?,
        };
        let text = tool.text();
        tool.define(agreeing_name(&self.route.id), text);
        Ok(Some(tool))
    }

    pub(crate) fn name(&self) -> &str {
        &self.definition.name
    }

    /// Whether a call can succeed with this token. The route decides whether it does.
    pub(crate) fn is_for(&self, caller: &Caller) -> bool {
        self.needs <= caller.scope && (caller.reach.is_none() || self.in_space)
    }

    /// Whether it is one of the tools that only exist here, beside the one of its route.
    pub(crate) fn agrees_to_new_readers(&self) -> bool {
        self.consent == Consent::Given
    }

    /// What it does, in one sentence, and then its conditions.
    fn text(&self) -> String {
        let Operation {
            id,
            summary,
            details,
            ..
        } = &self.route;
        let about_consent = match (self.input.asks_for_consent(), self.consent) {
            (false, _) => None,
            (true, Consent::Withheld) => Some(format!(
                "It never agrees to a change of who can see the page: that takes `{}` and a token that may \
                 share.",
                agreeing_name(id)
            )),
            (true, Consent::Given) => Some(format!(
                "It is like `{id}`, but it agrees that other people can see the page afterwards."
            )),
        };
        let parts = match self.consent {
            Consent::Withheld => [Some(summary), Some(details), about_consent.as_ref()],
            Consent::Given => [Some(summary), about_consent.as_ref(), None],
        };
        let parts = parts.into_iter().flatten().filter(|part| !part.is_empty());
        let parts: Vec<&str> = parts.map(String::as_str).collect();
        parts.join("\n\n")
    }

    fn define(&mut self, name: String, text: String) {
        let is_repeatable = matches!(self.route.method, Method::Put | Method::Delete)
            && !ADDS_EACH_TIME.contains(&self.route.id.as_str());
        let hints = hints(self.effect, is_repeatable);
        let schema = Arc::new(self.input.schema.clone());
        let definition = Definition::new(name, text, schema).with_annotations(hints);
        self.definition = match self.reached {
            Reached::InCore | Reached::ByFinding => definition,
            Reached::ByName => definition.with_meta(a_person_decides()),
        };
    }

    pub(crate) fn call(&self, arguments: JsonObject, workspace: Uuid) -> Result<Call, Failure> {
        self.input
            .call(&self.route, arguments, workspace, self.consent)
    }

    /// Does what the model asked for, as `api` lets it.
    pub(crate) async fn run(&self, arguments: JsonObject, api: &Api<'_>) -> Result<Reply, Failure> {
        self.run_as(arguments, api, Standing::Open).await
    }

    /// Asks the route for something that no call can do with the token of this caller, so that it is
    /// written down where every refused attempt is. Nothing is done, and whatever comes back is not the
    /// answer: who calls this knows it already.
    pub(crate) async fn try_in_vain(&self, arguments: JsonObject, api: &Api<'_>) {
        if self.run_as(arguments, api, Standing::InVain).await.is_ok() {
            tracing::error!(
                tool = self.name(),
                "a route did what its caller may never do"
            );
        }
    }

    async fn run_as(
        &self,
        mut arguments: JsonObject,
        api: &Api<'_>,
        standing: Standing,
    ) -> Result<Reply, Failure> {
        let line = approval::argument(self.effect);
        if let Some(line) = line {
            // Without the line nothing is changed, and the answer says it. So it is no error of its own.
            arguments
                .entry(line)
                .or_insert_with(|| approval::ASK.into());
        }
        let arguments = Value::Object(arguments);
        check(&self.definition.input_schema, &arguments)?;
        let Value::Object(mut arguments) = arguments else {
            return Err(Failure::internal());
        };
        let approval = line.map(|line| {
            let said = arguments.remove(line).unwrap_or_default();
            Approval::new(self.name(), said.as_str().unwrap_or_default(), standing)
        });
        let from = arguments.remove(CONTINUE).filter(|from| !from.is_null());
        let mut call = self.call(arguments, api.caller.workspace_id.0)?;
        call.approval.clone_from(&approval);
        let page = call.page;
        let answer = api.send(call).await;
        let missing = approval.and_then(|approval| approval.missing());
        if let (Some(argument), Some(line)) = (line, missing) {
            return Err(not_approved(argument, line));
        }
        let answer = match &self.list {
            Some(list) => excerpt::cut(answer?, list, from.as_ref())?,
            None => answer?,
        };
        Ok(self.with_destination(answer, page, api).await)
    }

    /// Only for a program that may write: nobody else has a use for the line. If it cannot be had, the
    /// answer goes without it.
    async fn with_destination(
        &self,
        mut answer: Reply,
        page: Option<Uuid>,
        api: &Api<'_>,
    ) -> Reply {
        let is_wanted = api.caller.scope >= TokenScope::Write
            && WITH_DESTINATION.contains(&self.route.id.as_str());
        if !is_wanted {
            return answer;
        }
        // A new page is not in the path.
        let new = || serde_json::from_slice(answer.get("node")?).ok();
        let Some(page) = page.or_else(|| new().map(|New { id }| id)) else {
            return answer;
        };
        if let Ok(line) = destination::of_page(page, api).await {
            answer.insert("destination", line);
        }
        answer
    }
}

/// What the answer says about a page that was made just now.
#[derive(Debug, Deserialize)]
struct New {
    id: Uuid,
}

/// The change was made, looked at, and undone.
fn not_approved(argument: &str, line: String) -> Failure {
    let message = format!(
        "nothing was changed yet: `{argument}` has to say what this does. The line is in this answer. If that is \
         what the person wants, call again with it, word for word"
    );
    let failure = Failure::new(ToolProblem::DestinationChanged, message);
    failure.and("field", argument).and(argument, line)
}

/// These replace what is there, or add something to it, by what they are told. What is added twice is there twice.
const ADDS_EACH_TIME: [&str; 2] = ["write_page", "write_page_blocks"];

fn agreeing_name(id: &OperationId) -> String {
    format!("{id}_changing_access")
}

pub(crate) fn hints(effect: Effect, is_repeatable: bool) -> ToolAnnotations {
    let (reads, may_destroy) = match effect {
        Effect::Read => (true, false),
        Effect::Add => (false, false),
        Effect::Change | Effect::Share | Effect::Destroy => (false, true),
    };
    let hints = ToolAnnotations::new()
        .read_only(reads)
        .destructive(may_destroy)
        .open_world(false);
    // Without the word it is not: every definition is shorter by that.
    if is_repeatable {
        return hints.idempotent(true);
    }
    hints
}

/// Asks Claude Code for a prompt that no setting and no earlier "always" answers.
fn a_person_decides() -> MetaObject {
    let mut meta = MetaObject::new();
    meta.insert("anthropic/requiresUserInteraction".to_owned(), true.into());
    meta
}

impl fmt::Display for Reached {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InCore => "core",
            Self::ByFinding => "listed",
            Self::ByName => "by name",
        })
    }
}

#[cfg(test)]
#[path = "tools_tests.rs"]
mod tests;
