//! Three tools that reach all others, for clients that show a model every definition all the time: a few
//! are enough then.
//!
//! Two of them run tools, and not one, so that a person can allow reading for good without allowing the rest.

use std::collections::BTreeSet;
use std::sync::Arc;

use rmcp::model::Tool as Definition;
use serde_json::{Value, json};
use zettel_api::TokenScope;
use zettel_ops::Effect;
use zettel_tools::{
    Api, Caller, Failure, JsonObject, Reached, Reply, Tool, ToolProblem, Tools, capped,
};

use crate::definition::hints;

/// How many tools an answer has at most.
const FOUND: usize = 8;

/// The longest query, in characters. Every word of it is compared with every tool.
const QUERY_CHARS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Finder {
    Find,
    Run(Runs),
}

/// What a tool that runs others may run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Runs {
    OnlyReading,
    /// And whatever adds or changes something.
    Changes,
}

const ALL: [Finder; 3] = [
    Finder::Find,
    Finder::Run(Runs::OnlyReading),
    Finder::Run(Runs::Changes),
];

/// Those that a caller has a use for: a program that only reads runs nothing that changes something.
pub(crate) fn definitions(caller: &Caller) -> impl Iterator<Item = Definition> + use<> {
    let only_reads = caller.scope == TokenScope::Read;
    let is_of_use = move |finder: &Finder| !(only_reads && *finder == Finder::Run(Runs::Changes));
    ALL.into_iter().filter(is_of_use).map(Finder::definition)
}

impl Finder {
    pub(crate) fn named(name: &str) -> Option<Self> {
        ALL.into_iter().find(|finder| finder.name() == name)
    }

    fn name(self) -> &'static str {
        match self {
            Self::Find => "find_tools",
            Self::Run(Runs::OnlyReading) => "run_read_tool",
            Self::Run(Runs::Changes) => "run_tool",
        }
    }

    fn definition(self) -> Definition {
        let (text, effect) = match self {
            Self::Find => (
                "Finds more tools of Zettel by what they do: members, groups, the trash, who can see a \
                 page, and more.\n\nThe answer has up to 8 of them, each with what it does, its arguments, \
                 and how to call it.",
                Effect::Read,
            ),
            Self::Run(Runs::OnlyReading) => (
                "Runs a tool from `find_tools` that only reads. It refuses all others.",
                Effect::Read,
            ),
            Self::Run(Runs::Changes) => (
                "Runs a tool from `find_tools` that adds or changes something.\n\n`call_by_name`: what \
                 shares, deletes for good or changes a name that others see runs only under its own name.",
                Effect::Change,
            ),
        };
        let mut schema = match self {
            Self::Find => json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "What you want to do, in a few English words" },
                },
                "required": ["query"],
                "additionalProperties": false,
            }),
            Self::Run(_) => json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "The name of the tool" },
                    "arguments": { "type": "object", "description": "Its arguments, as its `input_schema` says" },
                },
                "required": ["name", "arguments"],
                "additionalProperties": false,
            }),
        };
        // In the order that all definitions have, whatever `serde_json` keeps.
        schema.sort_all_objects();
        // It is an object, as is to be seen above.
        let schema = schema.as_object().cloned().unwrap_or_default();
        Definition::new(self.name(), text, Arc::new(schema)).with_annotations(hints(effect, false))
    }

    pub(crate) async fn run(
        self,
        mut arguments: JsonObject,
        tools: &Tools,
        api: &Api<'_>,
    ) -> Result<Reply, Failure> {
        let known: &[&str] = match self {
            Self::Find => &["query"],
            Self::Run(_) => &["name", "arguments"],
        };
        let unknown = arguments.keys().filter(|it| !known.contains(&it.as_str()));
        if let Some(name) = unknown.min() {
            let name = capped(name);
            let message = format!("this tool has no argument `{name}`");
            return Err(Failure::bad_request(message, &name));
        }
        match self {
            Self::Find => {
                let query = text(&arguments, "query")?;
                if query.chars().count() > QUERY_CHARS {
                    let message = format!("`query` has at most {QUERY_CHARS} characters");
                    return Err(Failure::bad_request(message, "query"));
                }
                let mut found = Reply::default();
                found.insert("tools", find(query, tools, api.caller));
                Ok(found)
            }
            Self::Run(runs) => {
                let Some(Value::Object(inner)) = arguments.remove("arguments") else {
                    return Err(Failure::bad_request(
                        "`arguments` has to be an object",
                        "arguments",
                    ));
                };
                let name = text(&arguments, "name")?;
                let Some(tool) = tools.find(name) else {
                    let name = capped(name);
                    let message = format!("there is no tool `{name}`: `find_tools` knows them all");
                    return Err(Failure::bad_request(message, "name"));
                };
                may_run(runs, tool)?;
                tool.run(inner, api).await
            }
        }
    }
}

fn text<'a>(arguments: &'a JsonObject, name: &str) -> Result<&'a str, Failure> {
    let text = arguments.get(name).and_then(Value::as_str);
    text.ok_or_else(|| Failure::bad_request(format!("`{name}` has to be text"), name))
}

fn may_run(runs: Runs, tool: &Tool) -> Result<(), Failure> {
    let name = tool.name();
    let message = match (tool.reached(), tool.effect(), runs) {
        (Reached::ByName, _, _) | (_, Effect::Share | Effect::Destroy, _) => format!(
            "`{name}` shares something, deletes it for good, or changes what everybody sees, so it runs only \
             under its own name, where a person sees what they approve. If you do not have it, this token may \
             not do that"
        ),
        (_, Effect::Read, _) | (_, Effect::Add | Effect::Change, Runs::Changes) => return Ok(()),
        (_, Effect::Add | Effect::Change, Runs::OnlyReading) => {
            format!("`{name}` changes something: call it by its name, or with `run_tool`")
        }
    };
    Err(Failure::new(ToolProblem::CallByName, message))
}

/// The best matches first, and by name where they are equally good.
fn find(query: &str, tools: &Tools, caller: &Caller) -> Vec<Value> {
    let query = words(query);
    let texts: Vec<_> = tools.all().iter().map(Text::of).collect();
    let mut found: Vec<(usize, &Tool)> = tools
        .all()
        .iter()
        .zip(&texts)
        .map(|(tool, text)| {
            let score = query
                .iter()
                .map(|word| text.weight(word) * rarity(word, &texts));
            (score.sum(), tool)
        })
        .filter(|(score, _)| *score > 0)
        .collect();
    found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    let found = found.into_iter().take(FOUND);
    found.map(|(_, tool)| described(tool, caller)).collect()
}

/// The words of a tool, by where they are.
struct Text {
    name: BTreeSet<String>,
    summary: BTreeSet<String>,
    details: BTreeSet<String>,
}

impl Text {
    fn of(tool: &Tool) -> Self {
        Self {
            name: words(tool.name()),
            summary: words(&tool.route().summary),
            details: words(&tool.route().details),
        }
    }

    fn weight(&self, word: &str) -> usize {
        let places = [(&self.name, 3), (&self.summary, 2), (&self.details, 1)];
        let weights = places.map(|(words, weight)| if words.contains(word) { weight } else { 0 });
        weights.iter().sum()
    }
}

/// How much a word tells: one that is in every other tool tells little.
fn rarity(word: &str, texts: &[Text]) -> usize {
    let with = texts.iter().filter(|text| text.weight(word) > 0).count();
    texts.len().checked_div(with).unwrap_or_default()
}

/// The words of a text without their endings, so that `sharing` finds `share`.
fn words(text: &str) -> BTreeSet<String> {
    let text = text.to_lowercase();
    let words = text.split(|c: char| !c.is_alphanumeric());
    words.filter(|word| !word.is_empty()).map(stem).collect()
}

fn stem(word: &str) -> String {
    let cut = ["ing", "ed", "es", "e", "s"].into_iter().find_map(|end| {
        let stem = word.strip_suffix(end)?;
        (stem.len() >= 3).then_some(stem)
    });
    cut.unwrap_or(word).to_owned()
}

fn described(tool: &Tool, caller: &Caller) -> Value {
    let (call, schema) = if !tool.is_for(caller) {
        (out_of_reach(tool, caller), None)
    } else {
        let schema = Some(Value::Object(tool.schema().as_ref().clone()));
        match (tool.reached(), tool.effect()) {
            (Reached::ByName, _) | (_, Effect::Share | Effect::Destroy) => (
                "only by its own name, which is in your list".to_owned(),
                None,
            ),
            (_, Effect::Read) => ("with `run_read_tool`".to_owned(), schema),
            (_, Effect::Add | Effect::Change) => ("with `run_tool`".to_owned(), schema),
        }
    };
    let mut described = json!({
        "name": tool.name(),
        "description": tool.text(),
        "effect": tool.effect().to_string(),
        "call": call,
    });
    if let Some(schema) = schema {
        described["input_schema"] = schema;
    }
    described
}

fn out_of_reach(tool: &Tool, caller: &Caller) -> String {
    let why = if tool.needs() > caller.scope {
        format!(
            "it takes a token with the scope `{}`, and one that its owner lets AI clients write with. This \
             one has the scope `{}` here",
            tool.needs().as_str(),
            caller.scope.as_str()
        )
    } else {
        "it is about more than the one space that this token is for".to_owned()
    };
    format!("{}: {why}", ToolProblem::NotWithThisToken.as_str())
}

#[cfg(test)]
#[path = "finder_tests.rs"]
mod tests;
