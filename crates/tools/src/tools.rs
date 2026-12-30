//! Every tool, made from what the document says about the routes.

use std::sync::Arc;

use serde_json::Value;
use uuid::Uuid;
use zettel_api::TokenScope;
use zettel_ops::{Catalog, Effect, Exposure, Operation, OperationId, TokenNeed};

use crate::api::Api;
use crate::check::check;
use crate::consent::Consent;
use crate::excerpt::{self, CONTINUE};
use crate::failure::{Failure, ToolProblem};
use crate::file;
use crate::hits;
use crate::input::{Call, Fault, Input};
use crate::page;
use crate::reply::Reply;
use crate::tool_call::{Standing, ToolCall};
use crate::tree;
use crate::{Caller, JsonObject};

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
    in_space: bool,
    input: Input,
    consent: Consent,
    /// The field of its answer that has a list.
    list: Option<String>,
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
            let Some(needs) = offered(route) else {
                continue;
            };
            let not_a_tool = |fault| NotATool {
                id: route.id.clone(),
                fault,
            };
            let tool = Tool::usual(catalog, route, needs).map_err(not_a_tool)?;
            all.extend(tool.agreeing());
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

/// The scope that a route takes as a tool. `None` for one that is none.
fn offered(route: &Operation) -> Option<TokenScope> {
    match route.tool {
        Exposure::Core | Exposure::Listed => {}
        Exposure::Off(_) => return None,
    }
    match route.token {
        TokenNeed::Read => Some(TokenScope::Read),
        TokenNeed::Write => Some(TokenScope::Write),
        TokenNeed::Full => Some(TokenScope::Full),
        TokenNeed::Admin => Some(TokenScope::Admin),
        TokenNeed::NotAsked | TokenNeed::Refused => None,
    }
}

impl Tool {
    fn usual(catalog: &Catalog, route: &Operation, needs: TokenScope) -> Result<Self, Fault> {
        let input = Input::of(route, catalog.schemas())?;
        let mut tool = Self {
            name: route.id.to_string(),
            text: String::new(),
            route: route.clone(),
            effect: route.effect,
            needs,
            in_space: route.in_space,
            consent: Consent::Withheld,
            list: excerpt::list_in(route),
            input,
        };
        tool.text = tool.described();
        Ok(tool)
    }

    /// The same route with consent to a change of who can read the page, if it asks for that. It shares, so
    /// it takes a token that may.
    fn agreeing(&self) -> Option<Self> {
        if !self.input.asks_for_consent() {
            return None;
        }
        let mut tool = Self {
            name: agreeing_name(&self.route.id),
            text: String::new(),
            route: self.route.clone(),
            effect: Effect::Share,
            needs: self.needs.max(TokenScope::Full),
            in_space: false,
            consent: Consent::Given,
            list: None,
            input: self.input.clone(),
        };
        tool.text = tool.described();
        Some(tool)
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

    /// Whether it is one of the few that a model has before it all the time.
    #[must_use]
    pub fn is_core(&self) -> bool {
        self.route.tool == Exposure::Core && self.consent == Consent::Withheld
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
        let about_page = (id.as_str() == page::READ).then(|| page::ABOUT.to_owned());
        let about_tree = (id.as_str() == tree::TREE).then(|| tree::ABOUT.to_owned());
        let ours = [
            about_consent,
            about_file,
            about_hits,
            about_page,
            about_tree,
        ];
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
        // The route would refuse this one only if other people really could read the page then. So it is told
        // that the call is in vain: it refuses, and writes down that it was tried, which is what the owner of
        // the token most wants to know.
        if self.agrees_to_new_readers() && !self.is_for(api.caller) {
            if self.run_as(arguments, api, Standing::InVain).await.is_ok() {
                tracing::error!(
                    tool = self.name(),
                    "a route did what its caller may never do"
                );
            }
            let message = "this takes a token that may share, for the whole workspace";
            return Err(Failure::new(ToolProblem::NotWithThisToken, message));
        }
        self.run_as(arguments, api, Standing::Open).await
    }

    async fn run_as(
        &self,
        arguments: JsonObject,
        api: &Api<'_>,
        standing: Standing,
    ) -> Result<Reply, Failure> {
        let mut arguments = Value::Object(arguments);
        // Of several wrong ones the first is named, by the order of their names.
        arguments.sort_all_objects();
        check(self.schema(), &arguments)?;
        let Value::Object(mut arguments) = arguments else {
            return Err(Failure::internal());
        };
        if self.route.id.as_str() == tree::TREE {
            let by = ToolCall::new(self.name(), standing);
            return Ok(tree::read(self, arguments, (api, &by)).await?.into());
        }
        if self.route.id.as_str() == page::READ {
            page::ask_for_a_part(&mut arguments);
        }
        let from = arguments.remove(CONTINUE).filter(|from| !from.is_null());
        let call = self.call(arguments, api.caller.workspace_id.0)?;
        let by = ToolCall::new(self.name(), standing);
        let answer = match self.effect {
            Effect::Read => api.read(&call, &by).await,
            Effect::Add | Effect::Change | Effect::Share | Effect::Destroy => {
                api.change(&call, &by).await
            }
        };
        let answer = match self.route.id.as_str() {
            hits::SEARCH => answer.map(hits::shorten),
            page::READ | page::CREATE => answer.map(page::with_path_in_words),
            _ => answer,
        };
        match &self.list {
            Some(list) => excerpt::cut(answer?, list, from.as_ref()),
            None => answer,
        }
    }
}

fn agreeing_name(id: &OperationId) -> String {
    format!("{id}_changing_access")
}

#[cfg(test)]
#[path = "tools_tests.rs"]
mod tests;
