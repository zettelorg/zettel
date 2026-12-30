//! From the document to operations.

mod content;

use serde_json::Value;
use utoipa::openapi::path::{self, PathItem};
use utoipa::openapi::{Deprecated, OpenApi};

use crate::effect::{Audience, Effect, Exposure, Level, Reason, TokenNeed, Wish};
use crate::names::{Group, OperationId, command};
use crate::operation::{Answer, Method, NOT_BUILT, Operation, PathTemplate};
use crate::problem::{Broken, Problem};
use crate::rules;
use crate::schema::Schemas;

/// What the document says, and everything that is wrong with it. Without a problem nothing is missing.
pub(crate) struct Reading {
    pub(crate) operations: Vec<Operation>,
    pub(crate) schemas: Schemas,
    pub(crate) problems: Vec<Problem>,
}

pub(crate) fn read(document: &OpenApi) -> Reading {
    let (schemas, mut problems) = Schemas::read(document.components.as_ref());
    let mut operations = Vec::new();
    for (path, item) in &document.paths.paths {
        for (method, operation) in methods(item) {
            let name = format!("{method} {path}");
            let mut route = Route {
                method,
                path: PathTemplate::new(path),
                item,
                operation,
                schemas: &schemas,
                broken: Vec::new(),
            };
            operations.extend(route.read());
            let broken = route.broken.into_iter();
            problems.extend(broken.map(|broken| Problem::new(&name, broken)));
        }
    }
    operations.sort_by(|one, other| (&one.path, one.method).cmp(&(&other.path, other.method)));
    problems.extend(rules::together(&operations));
    Reading {
        operations,
        schemas,
        problems,
    }
}

/// Every operation of a path, with its method.
fn methods(item: &PathItem) -> impl Iterator<Item = (&str, &path::Operation)> {
    let known = [
        ("GET", &item.get),
        ("PUT", &item.put),
        ("POST", &item.post),
        ("DELETE", &item.delete),
        ("OPTIONS", &item.options),
        ("HEAD", &item.head),
        ("PATCH", &item.patch),
        ("TRACE", &item.trace),
        ("QUERY", &item.query),
    ];
    let other = item.additional_operations.iter();
    known
        .into_iter()
        .filter_map(|(method, operation)| Some((method, operation.as_ref()?)))
        .chain(other.map(|(method, operation)| (method.as_str(), operation)))
}

const EXTENSIONS: [&str; 7] = [
    "x-audience",
    "x-effect",
    "x-in-space",
    "x-level",
    "x-mcp",
    NOT_BUILT,
    "x-token",
];

/// One route while it is read. What is wrong with it is collected in `broken`, and reading goes on, so
/// that its author sees everything at once.
struct Route<'a> {
    method: &'a str,
    path: PathTemplate,
    item: &'a PathItem,
    operation: &'a path::Operation,
    schemas: &'a Schemas,
    broken: Vec<Broken>,
}

impl Route<'_> {
    /// `None` for a route that no client calls, or if something is wrong with it.
    fn read(&mut self) -> Option<Operation> {
        let id = self.operation.operation_id.as_deref().unwrap_or_default();
        let summary = self.operation.summary.as_deref().unwrap_or_default();
        let summary = summary.split_whitespace().collect::<Vec<_>>().join(" ");
        self.broken.extend(rules::name(id));
        self.broken.extend(rules::summary(&summary));
        self.extensions_are_known();
        let effect = self.effect();
        // It is not for us to know what it takes: a form, for example.
        if self.extension("x-audience") == Some(&"provider".into()) {
            if format!("{} {}", self.method, self.path) != rules::PROVIDERS_ROUTE {
                self.broken.push(Broken::Provider);
            }
            return None;
        }

        let method = Method::from_name(self.method).ok_or(Broken::Method);
        let method = self.kept(method);
        let group = self.group();
        let audience = self.audience();
        let token = self.token(audience);
        let level = self.word("x-level", Level::read);
        let in_space = self.flag("x-in-space", &true.into());
        let wish = self.word("x-mcp", Wish::read);
        let is_built = !self.flag(NOT_BUILT, &true.into());
        let is_deprecated = self.operation.deprecated == Some(Deprecated::True);
        let left_out = match (is_built, is_deprecated) {
            (false, _) => Some(Reason::NotBuilt),
            (true, true) => Some(Reason::Deprecated),
            (true, false) => None,
        };

        let answer = self.kept(content::answer(self.operation, self.schemas));
        let is_redirect = matches!(answer, Some((_, Answer::Redirect)));
        let parameters = if is_redirect {
            Vec::new()
        } else {
            let documented = [&self.item.parameters, &self.operation.parameters];
            let documented = documented.into_iter().flatten().flatten();
            content::parameters(&self.path, documented, self.schemas, &mut self.broken)
        };
        let body = self.kept(content::body(self.operation, self.schemas));

        let (token, effect, group) = (token?, effect?, group?);
        let body = body?;
        let (status, answer) = answer?;
        let answer = self.kept(content::in_parts(
            answer,
            (&parameters, &body),
            self.schemas,
        ))?;
        let id = OperationId::new(id);
        let operation = Operation {
            verb: command(&id, &group),
            id,
            method: method?,
            path: self.path.clone(),
            group,
            summary,
            details: self.operation.description.clone().unwrap_or_default(),
            audience: audience?,
            token,
            level,
            effect,
            in_space,
            is_built,
            is_deprecated,
            tool: Exposure::of(token, effect, (&body, &answer), wish, left_out),
            parameters,
            body,
            status,
            answer,
            refusals: content::refusals(self.operation),
        };
        let broken = rules::alone(&operation, wish, self.schemas);
        self.broken.extend(broken);
        Some(operation)
    }

    fn kept<T>(&mut self, result: Result<T, Broken>) -> Option<T> {
        result.map_err(|broken| self.broken.push(broken)).ok()
    }

    fn group(&mut self) -> Option<Group> {
        let tags = self.operation.tags.as_deref().unwrap_or_default();
        let is_word = |tag: &str| !tag.is_empty() && tag.bytes().all(|it| it.is_ascii_lowercase());
        let group = match tags {
            [tag] if is_word(tag) => Ok(Group::new(tag)),
            _ => Err(Broken::Tag),
        };
        self.kept(group)
    }

    fn audience(&mut self) -> Option<Audience> {
        if self.extension("x-audience").is_none() {
            self.broken.push(Broken::NoAudience);
        }
        self.word("x-audience", Audience::read)
    }

    fn token(&mut self, audience: Option<Audience>) -> Option<TokenNeed> {
        let is_said = self.extension("x-token").is_some();
        if is_said == (audience? == Audience::Public) {
            self.broken.push(Broken::TokenAndAudience);
        }
        if is_said {
            self.word("x-token", TokenNeed::read)
        } else {
            Some(TokenNeed::NotAsked)
        }
    }

    fn effect(&mut self) -> Option<Effect> {
        let said = self.word("x-effect", Effect::read);
        match (self.method, self.extension("x-effect").is_some()) {
            ("GET", is_said) => {
                self.broken.extend(is_said.then_some(Broken::EffectOfGet));
                Some(Effect::Read)
            }
            (method, true) => {
                if method != "POST" && said == Some(Effect::Read) {
                    self.broken.push(Broken::ReadsByPost);
                }
                said
            }
            (_, false) => {
                self.broken.push(Broken::NoEffect);
                None
            }
        }
    }

    fn extension(&self, key: &str) -> Option<&Value> {
        self.operation.extensions.as_ref()?.get(key)
    }

    /// The value of an extension. A value that means nothing is a problem, and none is not.
    fn word<T>(&mut self, key: &'static str, read: impl Fn(&str) -> Option<T>) -> Option<T> {
        let said = self.extension(key)?;
        let word = said.as_str().and_then(read);
        let value = said.to_string();
        self.kept(word.ok_or(Broken::Word { key, value }))
    }

    /// Whether an extension is there, which can have one value only.
    fn flag(&mut self, key: &'static str, only: &Value) -> bool {
        let Some(said) = self.extension(key) else {
            return false;
        };
        let value = said.to_string();
        let said = (said == only).then_some(());
        self.kept(said.ok_or(Broken::Word { key, value })).is_some()
    }

    fn extensions_are_known(&mut self) {
        let all = self.operation.extensions.as_ref();
        let keys = all.into_iter().flat_map(|all| all.keys());
        let mut unknown: Vec<_> = keys
            .filter(|key| !EXTENSIONS.contains(&key.as_str()))
            .collect();
        unknown.sort();
        let unknown = unknown.into_iter().cloned().map(Broken::Extension);
        self.broken.extend(unknown);
    }
}

#[cfg(test)]
#[path = "../read_tests.rs"]
mod tests;
