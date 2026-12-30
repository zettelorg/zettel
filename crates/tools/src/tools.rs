//! Every tool, made from what the document says about the routes.

use std::fmt;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;
use zettel_api::TokenScope;
use zettel_ops::{Catalog, Effect, Exposure, Operation, OperationId, TokenNeed};

use crate::api::Api;
use crate::approval::{self, Approval, Standing};
use crate::check::check;
use crate::consent::Consent;
use crate::destination;
use crate::excerpt::{self, CONTINUE};
use crate::failure::{Failure, ToolProblem};
use crate::file;
use crate::hits;
use crate::input::{Call, Fault, Input};
use crate::reply::Reply;
use crate::tree;
use crate::{Caller, JsonObject};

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
pub struct Tools {
    all: Vec<Tool>,
}

/// One route, as a tool. A route that asks for consent is two.
#[derive(Debug)]
pub struct Tool {
    name: String,
    text: String,
    route: Operation,
    effect: Effect,
    needs: TokenScope,
    reached: Reached,
    in_space: bool,
    input: Input,
    consent: Consent,
    /// The field of its answer that has a list.
    list: Option<String>,
}

/// How a client gets to a tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reached {
    /// It is one of the few that a model has before it all the time.
    InCore,
    /// There are too many of these to show them all. It can be found, and be run by another tool.
    ByFinding,
    /// Whatever shares, deletes for good, or changes something with a token that may do more than write. A
    /// person decides about each call of it: whoever allows a tool that runs others for good must not have
    /// allowed this. So a list shows it under its own name, with a mark that says so, and where `zettel-mcp`
    /// leaves one out of its short list, the tool that runs it there has the mark.
    ByName,
}

impl Tools {
    /// A tool for every route that takes an API token.
    ///
    /// # Errors
    ///
    /// If a route cannot be made into one.
    pub fn read(catalog: &Catalog) -> Result<Self, NotATool> {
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

    /// By name.
    #[must_use]
    pub fn all(&self) -> &[Tool] {
        &self.all
    }

    #[must_use]
    pub fn find(&self, name: &str) -> Option<&Tool> {
        self.all.iter().find(|tool| tool.name() == name)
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
            name: route.id.to_string(),
            text: String::new(),
            route: route.clone(),
            effect: route.effect,
            needs,
            reached,
            in_space: route.in_space,
            consent: Consent::Withheld,
            list: excerpt::list_in(route),
            input,
        };
        tool.text = tool.described();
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
            name: agreeing_name(&self.route.id),
            text: String::new(),
            route: self.route.clone(),
            effect,
            needs: self.needs.max(TokenScope::Full),
            reached: Reached::ByName,
            in_space: false,
            consent: Consent::Given,
            list: None,
            input: Input::of(&self.route, effect, catalog.schemas())?,
        };
        tool.text = tool.described();
        Ok(Some(tool))
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// What it does, for a model: in one sentence, and then its conditions.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Its arguments, as a JSON Schema. The fields of every object are in the order of their names.
    #[must_use]
    pub fn schema(&self) -> &Arc<JsonObject> {
        &self.input.schema
    }

    #[must_use]
    pub fn route(&self) -> &Operation {
        &self.route
    }

    #[must_use]
    pub fn effect(&self) -> Effect {
        self.effect
    }

    /// The least scope with which it can succeed.
    #[must_use]
    pub fn needs(&self) -> TokenScope {
        self.needs
    }

    #[must_use]
    pub fn reached(&self) -> Reached {
        self.reached
    }

    /// Whether a token for one space may call it.
    #[must_use]
    pub fn in_space(&self) -> bool {
        self.in_space
    }

    /// Whether a call can succeed with this token. The route decides whether it does.
    #[must_use]
    pub fn is_for(&self, caller: &Caller) -> bool {
        self.needs <= caller.scope && (caller.reach.is_none() || self.in_space)
    }

    /// Whether it is one of the tools that only exist here, beside the one of its route.
    #[must_use]
    pub fn agrees_to_new_readers(&self) -> bool {
        self.consent == Consent::Given
    }

    /// See [`Tool::text`].
    fn described(&self) -> String {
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
        let about_file = self.input.takes_a_file().then(file::about);
        let about_hits = (id.as_str() == hits::SEARCH).then(|| hits::ABOUT.to_owned());
        let about_tree = (id.as_str() == tree::TREE).then(|| tree::ABOUT.to_owned());
        let ours = [about_consent, about_file, about_hits, about_tree];
        let ours = ours.iter().map(Option::as_ref);
        let details = match self.consent {
            Consent::Withheld => Some(details),
            Consent::Given => None,
        };
        let parts = [Some(summary), details].into_iter().chain(ours);
        let parts = parts.flatten().filter(|part| !part.is_empty());
        let parts: Vec<&str> = parts.map(String::as_str).collect();
        parts.join("\n\n")
    }

    pub(crate) fn call(&self, arguments: JsonObject, workspace: Uuid) -> Result<Call, Failure> {
        self.input
            .call(&self.route, arguments, workspace, self.consent)
    }

    /// Does what the model asked for, as `api` lets it.
    ///
    /// # Errors
    ///
    /// What the route refuses, and arguments that are not what the schema says. Both are for the model to read.
    pub async fn run(&self, arguments: JsonObject, api: &Api<'_>) -> Result<Reply, Failure> {
        self.run_as(arguments, api, Standing::Open).await
    }

    /// Asks the route for something that no call can do with the token of this caller, so that it is
    /// written down where every refused attempt is. Nothing is done, and whatever comes back is not the
    /// answer: who calls this knows it already.
    pub async fn try_in_vain(&self, arguments: JsonObject, api: &Api<'_>) {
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
            // Many programs send what they leave out as `null`.
            let said = arguments.entry(line).or_insert(Value::Null);
            if said.is_null() {
                *said = approval::ASK.into();
            }
        }
        let mut arguments = Value::Object(arguments);
        // Of several wrong ones the first is named, by the order of their names.
        arguments.sort_all_objects();
        check(self.schema(), &arguments)?;
        let Value::Object(mut arguments) = arguments else {
            return Err(Failure::internal());
        };
        if self.route.id.as_str() == tree::TREE {
            return Ok(tree::read(self, arguments, api).await?.into());
        }
        let approval = line.map(|line| {
            let said = arguments.remove(line).unwrap_or_default();
            Approval::new(self.name(), said.as_str().unwrap_or_default(), standing)
        });
        let from = arguments.remove(CONTINUE).filter(|from| !from.is_null());
        let mut call = self.call(arguments, api.caller.workspace_id.0)?;
        call.approval.clone_from(&approval);
        let page = call.page;
        let answer = api.send(call).await;
        let is_question = approval.as_ref().is_some_and(Approval::is_question);
        let missing = approval.and_then(|approval| approval.missing());
        if let (Some(argument), Some(line)) = (line, missing) {
            return Err(not_approved(argument, line, is_question));
        }
        let answer = if self.route.id.as_str() == hits::SEARCH {
            answer.map(hits::shorten)
        } else {
            answer
        };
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
fn not_approved(argument: &str, line: String, is_question: bool) -> Failure {
    let (problem, why) = if is_question {
        (
            ToolProblem::DestinationNeeded,
            "this is what the change does",
        )
    } else {
        (
            ToolProblem::DestinationChanged,
            "what was sent is not what the change does, or not any more",
        )
    };
    let message = format!(
        "nothing was changed yet: {why}. The line is in this answer, as `{argument}`. If that is what the person \
         wants, call again with it, word for word"
    );
    let failure = Failure::new(problem, message);
    failure.and("field", argument).and(argument, line)
}

fn agreeing_name(id: &OperationId) -> String {
    format!("{id}_changing_access")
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
