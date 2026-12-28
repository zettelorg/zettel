//! Three tools that reach all others: a list shows only a few of them, or most of them in short. One finds them by
//! what they do, tells everything about one by its name, and if nothing fits, says what there is.
//!
//! Two of them run tools, and not one, so that a person can allow reading for good without allowing the rest.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use rmcp::model::Tool as Definition;
use serde_json::{Value, json};
use zettel_api::TokenScope;
use zettel_ops::Effect;
use zettel_tools::{
    Api, Caller, Failure, JsonObject, Reached, Reply, Tool, ToolProblem, Tools, capped,
};

use crate::definition::{Words, hints, is_only_found, words_of_any};
use crate::options::Shown;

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

/// Those that a caller has a use for: a program that only reads runs nothing that changes something, and one that
/// has the tools in its list under their names runs only those that no list has.
pub(crate) fn definitions(
    tools: &Tools,
    caller: &Caller,
    shown: Shown,
) -> impl Iterator<Item = Definition> {
    let only_reads = caller.scope == TokenScope::Read;
    let only_found = |reads: bool| {
        let mut theirs = tools.all().iter().filter(|tool| tool.is_for(caller));
        theirs.any(|tool| is_only_found(tool) && (tool.effect() == Effect::Read) == reads)
    };
    let (reading, changing) = (only_found(true), only_found(false));
    let is_of_use = move |finder: &Finder| match (finder, shown) {
        (Finder::Find, _) => true,
        (Finder::Run(Runs::OnlyReading), Shown::All) => reading,
        (Finder::Run(Runs::Changes), Shown::All) => changing,
        (Finder::Run(Runs::OnlyReading), Shown::Core) => true,
        (Finder::Run(Runs::Changes), Shown::Core) => !only_reads,
    };
    let areas = areas(tools, caller).into_keys().collect::<Vec<_>>();
    let areas = areas.join(", ");
    let finders = ALL.into_iter().filter(is_of_use);
    let words = words_of_any(tools);
    finders.map(move |finder| finder.definition(&areas, words))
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

    /// `areas`: what there are tools about. `runs`: whose words the tools answer with that can be run.
    fn definition(self, areas: &str, runs: Words) -> Definition {
        let (text, effect) = match self {
            Self::Find => (
                format!(
                    "Finds tools of Zettel by what they do, also the trash and who can see a page, or tells \
                     everything about one by its name.\n\nThere are tools about: {areas}. The answer has up to \
                     8 of them, each with all it does, its arguments with their fields, and how to call it. If \
                     none fits, it has the names of all."
                ),
                Effect::Read,
            ),
            Self::Run(Runs::OnlyReading) => (
                "Runs a tool from `find_tools` that only reads. It refuses all others.".to_owned(),
                Effect::Read,
            ),
            Self::Run(Runs::Changes) => (
                "Runs a tool from `find_tools` that adds or changes something.\n\n`call_by_name`: what \
                 shares, deletes for good or changes a name that others see runs only under its own name."
                    .to_owned(),
                Effect::Change,
            ),
        };
        let mut schema = match self {
            Self::Find => json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "What you want to do, in a few English words, or names of tools" },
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
        let words = match self {
            // It answers with what this server says about its tools.
            Self::Find => Words::OfTheWorkspace,
            // Every tool that only reads runs under both.
            Self::Run(_) => runs,
        };
        let hints = hints(effect, false, words);
        Definition::new(self.name(), text, Arc::new(schema)).with_annotations(hints)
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
                Ok(answer(query, tools, api.caller))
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

/// The least of the tools that run others which runs this one. `None`: nothing but its own name does, so that a
/// person who allows a tool that runs others for good has not allowed this. That is whatever shares or deletes for
/// good, and whatever takes a token that may do more than write, but for the few that are only found.
pub(crate) fn runner_of(tool: &Tool) -> Option<Runs> {
    match (tool.effect(), tool.reached()) {
        (Effect::Share | Effect::Destroy, _) => None,
        (Effect::Read | Effect::Add | Effect::Change, Reached::ByName) if !is_only_found(tool) => {
            None
        }
        (Effect::Read, _) => Some(Runs::OnlyReading),
        (Effect::Add | Effect::Change, _) => Some(Runs::Changes),
    }
}

fn may_run(runs: Runs, tool: &Tool) -> Result<(), Failure> {
    let name = tool.name();
    let message = match (runner_of(tool), runs) {
        (None, _) => format!(
            "`{name}` shares something, deletes it for good, or changes what everybody sees, so it runs only \
             under its own name, where a person sees what they approve. If you do not have it, this token may \
             not do that"
        ),
        (Some(Runs::OnlyReading), _) | (Some(Runs::Changes), Runs::Changes) => return Ok(()),
        (Some(Runs::Changes), Runs::OnlyReading) => {
            format!("`{name}` changes something: call it by its name, or with `run_tool`")
        }
    };
    Err(Failure::new(ToolProblem::CallByName, message))
}

/// What was found, or else what there is.
fn answer(query: &str, tools: &Tools, caller: &Caller) -> Reply {
    let found = named(query, tools).unwrap_or_else(|| find(query, tools));
    let mut answer = Reply::default();
    if found.is_empty() {
        let note = "nothing fits these words. `names` has all tools that this token may use: ask again with some \
                    of them, or with other words";
        answer.insert("names", json!(areas(tools, caller)));
        answer.insert("note", note);
    }
    let found = found.into_iter().take(FOUND);
    let found: Vec<_> = found.map(|tool| described(tool, caller)).collect();
    answer.insert("tools", found);
    answer
}

/// The names of the tools that a caller may use, by what they are about.
fn areas<'a>(tools: &'a Tools, caller: &Caller) -> BTreeMap<&'a str, Vec<&'a str>> {
    let mut areas: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for tool in tools.all().iter().filter(|tool| tool.is_for(caller)) {
        let area = tool.route().group.as_str();
        areas.entry(area).or_default().push(tool.name());
    }
    areas
}

/// The tools of these names, if the query is nothing else.
fn named<'a>(query: &str, tools: &'a Tools) -> Option<Vec<&'a Tool>> {
    let names = query.split(|c: char| !c.is_alphanumeric() && c != '_');
    let names = names.filter(|name| !name.is_empty());
    let found = names.map(|name| tools.find(name));
    let found = found.collect::<Option<Vec<_>>>()?;
    (!found.is_empty()).then_some(found)
}

/// The best matches first, and by name where they are equally good.
fn find<'a>(query: &str, tools: &'a Tools) -> Vec<&'a Tool> {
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
    found.into_iter().map(|(_, tool)| tool).collect()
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
        let call = match runner_of(tool) {
            None => "only by its own name, which is in your list",
            Some(Runs::OnlyReading) => {
                "by its own name if it is in your list, or with `run_read_tool`"
            }
            Some(Runs::Changes) => "by its own name if it is in your list, or with `run_tool`",
        };
        (call.to_owned(), schema)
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
