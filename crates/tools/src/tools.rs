//! Every tool, made from what the document says about the routes.

use std::sync::Arc;

use serde_json::Value;
use uuid::Uuid;
use zettel_api::TokenScope;
use zettel_ops::{AFTER, Catalog, Effect, Exposure, LIMIT, Operation, OperationId, TokenNeed};

use crate::api::Api;
use crate::check::check;
use crate::comments;
use crate::excerpt::{self, Long};
use crate::failure::Failure;
use crate::file;
use crate::hits;
use crate::input::{Call, Fault, Input};
use crate::page;
use crate::reply::Reply;
use crate::tool_call::ToolCall;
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

/// One route, as a tool.
#[derive(Debug)]
pub struct Tool {
    text: String,
    route: Operation,
    needs: TokenScope,
    input: Input,
    /// How it gives the list that its answer is, if that can be too long.
    list: Option<Long>,
    shows_comments: bool,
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
            all.push(Tool::of(catalog, route, needs).map_err(not_a_tool)?);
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
    fn of(catalog: &Catalog, route: &Operation, needs: TokenScope) -> Result<Self, Fault> {
        let mut others = catalog.operations().iter();
        let by_address = (route.id.as_str() == file::UPLOAD)
            .then(|| others.find(|other| other.id.as_str() == file::FETCH))
            .flatten();
        let input = Input::of(route, by_address, catalog.schemas())?;
        let mut tool = Self {
            text: String::new(),
            route: route.clone(),
            needs,
            list: excerpt::list_in(route),
            shows_comments: comments::are_in(route, catalog.schemas()),
            input,
        };
        tool.text = tool.described();
        Ok(tool)
    }

    #[must_use]
    pub fn name(&self) -> &str {
        self.route.id.as_str()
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
        self.route.effect
    }

    /// The least scope with which it can succeed.
    #[must_use]
    pub fn needs(&self) -> TokenScope {
        self.needs
    }

    /// Whether it is one of the few that a model has before it all the time.
    #[must_use]
    pub fn is_core(&self) -> bool {
        self.route.tool == Exposure::Core
    }

    /// Whether its answer can have comments in it, which a model gets as Markdown alone.
    #[cfg(test)]
    pub(crate) fn shows_comments(&self) -> bool {
        self.shows_comments
    }

    /// Whether a token for one space may call it.
    #[must_use]
    pub fn in_space(&self) -> bool {
        self.route.in_space
    }

    /// Whether a call can succeed with this token. The route decides whether it does.
    #[must_use]
    pub fn is_for(&self, caller: &Caller) -> bool {
        self.needs <= caller.scope && (caller.reach.is_none() || self.in_space())
    }

    /// See [`Tool::text`].
    fn described(&self) -> String {
        let Operation {
            id,
            summary,
            details,
            ..
        } = &self.route;
        let about_file = self.input.takes_a_file().then(file::about);
        let about_hits = (id.as_str() == hits::SEARCH).then(|| hits::ABOUT.to_owned());
        let about_page = (id.as_str() == page::READ).then(|| page::ABOUT.to_owned());
        let about_tree = (id.as_str() == tree::TREE).then(|| tree::ABOUT.to_owned());
        let ours = [about_file, about_hits, about_page, about_tree];
        let ours = ours.iter().map(Option::as_ref);
        let parts = [Some(summary), Some(details)].into_iter().chain(ours);
        let parts = parts.flatten().filter(|part| !part.is_empty());
        let parts: Vec<&str> = parts.map(String::as_str).collect();
        parts.join("\n\n")
    }

    pub(crate) fn call(&self, arguments: JsonObject, workspace: Uuid) -> Result<Call, Failure> {
        self.input.call(&self.route, arguments, workspace)
    }

    /// Does what the model asked for, as `api` lets it.
    ///
    /// # Errors
    ///
    /// What the route refuses, and arguments that are not what the schema says. Both are for the model to read.
    pub async fn run(&self, arguments: JsonObject, api: &Api<'_>) -> Result<Reply, Failure> {
        let mut arguments = Value::Object(arguments);
        // Of several wrong ones the first is named, by the order of their names.
        arguments.sort_all_objects();
        check(self.schema(), &arguments)?;
        let Value::Object(mut arguments) = arguments else {
            return Err(Failure::internal());
        };
        let by = ToolCall::new(self.name());
        if self.route.id.as_str() == tree::TREE {
            return Ok(tree::read(self, arguments, (api, &by)).await?.into());
        }
        if self.route.id.as_str() == page::READ {
            page::ask_for_a_part(&mut arguments);
        }
        match self.list {
            None => self.ask(arguments, (api, &by)).await,
            Some(Long::Cut) => {
                let from = arguments.remove(AFTER).filter(|from| !from.is_null());
                excerpt::cut(self.ask(arguments, (api, &by)).await?, from.as_ref())
            }
            Some(Long::AskForFewer) => loop {
                let answer = self.ask(arguments.clone(), (api, &by)).await?;
                let Some(fewer) = excerpt::fewer(&answer) else {
                    return Ok(answer);
                };
                arguments.insert(LIMIT.to_owned(), fewer.into());
            },
        }
    }

    /// Asks the route once, for an answer as a model gets it.
    async fn ask(
        &self,
        arguments: JsonObject,
        (api, by): (&Api<'_>, &ToolCall),
    ) -> Result<Reply, Failure> {
        let call = self.call(arguments, api.caller.workspace_id.0)?;
        let answer = match self.effect() {
            Effect::Read => api.read(&call, by).await?,
            Effect::Add | Effect::Change | Effect::Share | Effect::Destroy => {
                api.change(&call, by).await?
            }
        };
        let answer = match self.route.id.as_str() {
            hits::SEARCH => hits::shorten(answer),
            _ => page::with_path_in_words(answer),
        };
        Ok(match self.shows_comments {
            true => comments::as_markdown(answer),
            false => answer,
        })
    }
}

#[cfg(test)]
#[path = "tools_tests.rs"]
mod tests;
