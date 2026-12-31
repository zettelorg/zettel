//! Three tools that reach all others: a list shows only a few of them, or most of them in short. One finds them by
//! what they do, tells everything about one by its name, and if nothing fits, says what there is.
//!
//! Two of them run tools, and not one, so that a person can allow reading for good without allowing the rest.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use rmcp::model::Tool as Definition;
use serde_json::{Value, json};
use zettel_api::TokenPower;
use zettel_ops::{Effect, unknown_name};
use zettel_tools::{Api, Caller, Failure, JsonObject, Reply, Tool, ToolProblem, Tools, capped};

use crate::definition::{World, hints, is_listed, world_of_any};
use crate::options::Shown;
use crate::turned_away::NotByThis;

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
    /// Every tool that its caller may use.
    Everything,
}

const ALL: [Finder; 3] = [
    Finder::Find,
    Finder::Run(Runs::OnlyReading),
    Finder::Run(Runs::Everything),
];

/// Those that a caller has a use for: one that runs others is there if this list leaves it something to run.
pub(crate) fn definitions(
    tools: &Tools,
    caller: &Caller,
    shown: Shown,
) -> impl Iterator<Item = Definition> {
    let theirs = || tools.all().iter().filter(|tool| tool.is_for(caller));
    let is_of_use = |finder: &Finder| match finder {
        Finder::Find => true,
        Finder::Run(runs) => {
            theirs().any(|tool| !is_listed(tool, shown) && runner_of(tool) == *runs)
        }
    };
    let finders: Vec<_> = ALL.into_iter().filter(is_of_use).collect();
    let defined = finders.into_iter().map(|finder| finder.definition(tools));
    defined.collect::<Vec<_>>().into_iter()
}

impl Finder {
    pub(crate) fn named(name: &str) -> Option<Self> {
        ALL.into_iter().find(|finder| finder.name() == name)
    }

    fn name(self) -> &'static str {
        match self {
            Self::Find => "find_tools",
            Self::Run(Runs::OnlyReading) => "run_read_tool",
            Self::Run(Runs::Everything) => "run_tool",
        }
    }

    /// Its arguments, as a JSON Schema.
    fn schema(self) -> Value {
        match self {
            Self::Find => json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "What you want to do, in English: `who can see a page`. Or names of tools" },
                },
                "required": ["query"],
                "additionalProperties": false,
            }),
            Self::Run(_) => json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "From `find_tools`" },
                    "arguments": { "type": "object", "description": "As its `input_schema` says" },
                },
                "required": ["name", "arguments"],
                "additionalProperties": false,
            }),
        }
    }

    /// `tools`: all that there are, for how far one of these goes that runs them.
    fn definition(self, tools: &Tools) -> Definition {
        let (text, effect) = match self {
            Self::Find => (
                "Finds all other tools of Zettel by what they do: for versions, files, access, people, groups, \
                 notifications and more. Or tells everything about one by its name.\n\nUse it before you say that something \
                 cannot be done.",
                Effect::Read,
            ),
            Self::Run(Runs::OnlyReading) => (
                "Runs a tool that `find_tools` has found, if it only reads.",
                Effect::Read,
            ),
            Self::Run(Runs::Everything) => (
                "Runs a tool that `find_tools` has found: `{\"name\": \"duplicate_page\", \"arguments\": {\"page_id\": \"…\"}}`.",
                Effect::Change,
            ),
        };
        let mut schema = self.schema();
        // In the order that all definitions have, whatever `serde_json` keeps.
        schema.sort_all_objects();
        // It is an object, as is to be seen above.
        let schema = schema.as_object().cloned().unwrap_or_default();
        let world = match self {
            // It answers with what this server says about its tools.
            Self::Find => World::Closed,
            Self::Run(runs) => {
                let all = tools.all().iter();
                world_of_any(all.filter(|tool| may_run(runs, tool).is_ok()))
            }
        };
        let hints = hints(effect, false, world);
        Definition::new(self.name(), text, Arc::new(schema)).with_annotations(hints)
    }

    /// `shown`: the list that the caller has.
    pub(crate) async fn run(
        self,
        mut arguments: JsonObject,
        (tools, shown): (&Tools, Shown),
        api: &Api<'_>,
    ) -> Result<Reply, Failure> {
        if let Some(unknown) = unknown_name(&self.schema(), &arguments) {
            return Err(unknown.into());
        }
        match self {
            Self::Find => {
                let query = text(&arguments, "query")?;
                if query.chars().count() > QUERY_CHARS {
                    let message = format!("`query` has at most {QUERY_CHARS} characters");
                    return Err(Failure::bad_request(message, "query"));
                }
                Ok(answer(query, tools, api.caller, shown))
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
                may_run(runs, tool)
                    .and_then(|()| has_no_line_of_its_own(tool, api.caller, shown))
                    .map_err(|why| why.told(tool, &inner, api))?;
                tool.run(inner, api).await
            }
        }
    }
}

fn text<'a>(arguments: &'a JsonObject, name: &str) -> Result<&'a str, Failure> {
    let text = arguments.get(name).and_then(Value::as_str);
    text.ok_or_else(|| Failure::bad_request(format!("`{name}` has to be text"), name))
}

/// The least of the tools that run others which runs this one.
pub(crate) fn runner_of(tool: &Tool) -> Runs {
    match tool.effect() {
        Effect::Read => Runs::OnlyReading,
        Effect::Add | Effect::Change | Effect::Share | Effect::Destroy => Runs::Everything,
    }
}

/// Whoever allows the tool that only reads has allowed nothing else. What a token may not do is for the route to say.
fn may_run(runs: Runs, tool: &Tool) -> Result<(), NotByThis> {
    match (runs, runner_of(tool)) {
        (Runs::Everything, _) | (Runs::OnlyReading, Runs::OnlyReading) => Ok(()),
        (Runs::OnlyReading, Runs::Everything) => {
            let name = tool.name();
            let message =
                format!("call `run_tool` with the same arguments: `{name}` changes something");
            Err(NotByThis::because(message))
        }
    }
}

/// Whoever has set in their client that it asks before a tool changes something, or that it never runs it, has said that
/// about its name. So a tool that their list has is run by that name and not by another one, which can have been allowed for
/// good. Reading asks nobody.
fn has_no_line_of_its_own(tool: &Tool, caller: &Caller, shown: Shown) -> Result<(), NotByThis> {
    let is_in = tool.is_for(caller) && is_listed(tool, shown);
    // What the token may not do is in no list of theirs, and its route says why.
    if tool.effect() == Effect::Read || !is_in {
        return Ok(());
    }
    let message = format!(
        "`{}` is in your list: call it by its own name, with the same arguments",
        tool.name()
    );
    Err(NotByThis::because(message))
}

/// What was found, or else what there is.
fn answer(query: &str, tools: &Tools, caller: &Caller, shown: Shown) -> Reply {
    let found = named(query, tools).unwrap_or_else(|| find(query, tools));
    let mut answer = Reply::default();
    if found.is_empty() {
        let note = "nothing fits these words. `names` has all tools that this token may use: ask again with some \
                    of them, or with other words";
        answer.insert("names", json!(areas(tools, caller)));
        answer.insert("note", note);
    }
    let found = found.into_iter().take(FOUND);
    let found = found.map(|tool| described(tool, caller, shown));
    let found: Vec<_> = found.collect();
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

fn described(tool: &Tool, caller: &Caller, shown: Shown) -> Value {
    let (call, schema) = if !tool.is_for(caller) {
        (out_of_reach(tool, caller), None)
    } else {
        let schema = Some(Value::Object(tool.schema().as_ref().clone()));
        let call = if is_listed(tool, shown) {
            "by its own name, which is in your list".to_owned()
        } else {
            let runner = Finder::Run(runner_of(tool)).name();
            format!("with `{runner}`: your list does not have it")
        };
        (call, schema)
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
    let needs = tool.needs().as_str();
    let why = if tool.needs() <= caller.scope() {
        "it is about more than the one space that this token is for".to_owned()
    } else {
        match caller.power {
            TokenPower::OfScope(scope) => format!(
                "it takes a token with the scope `{needs}`, and this one has the scope `{}`",
                scope.as_str()
            ),
            TokenPower::HeldToReading => format!(
                "this token was made so that AI clients only read with it, and it takes a new one with the scope `{needs}`"
            ),
        }
    };
    format!("{}: {why}", ToolProblem::NotWithThisToken.as_str())
}

#[cfg(test)]
#[path = "finder_tests.rs"]
mod tests;
