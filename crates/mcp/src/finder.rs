//! Three tools that reach all others: a list shows only a few of them, or most of them in short. One finds them by
//! what they do, tells everything about one by its name, and if nothing fits, says what there is.
//!
//! Two of them run tools, and not one, so that a person can allow reading for good without allowing the rest.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use rmcp::model::Tool as Definition;
use serde_json::{Value, json};
use zettel_ops::Effect;
use zettel_tools::{
    Api, Caller, Failure, JsonObject, Reached, Reply, Tool, ToolProblem, Tools, capped,
};

use crate::definition::{Words, a_person_decides, hints, is_listed, words_of_any};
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

/// What a tool is that only its own name runs where a list has it (`Reached::ByName`), in the words of whatever
/// says so. A test holds it to the rule that makes such tools.
const GRAVE: &str =
    "shares, deletes for good, or changes something with a token that may do more than write";

/// Those that a caller has a use for: one that runs others is there if this list leaves it something to run.
/// It carries the mark of a tool that asks a person if it runs one that would carry it under its own name.
pub(crate) fn definitions(
    tools: &Tools,
    caller: &Caller,
    shown: Shown,
) -> impl Iterator<Item = Definition> {
    let theirs = || tools.all().iter().filter(|tool| tool.is_for(caller));
    let run_by = |runs: Runs| theirs().filter(move |tool| runner_of(tool, shown) == Some(runs));
    let is_of_use = |finder: &Finder| match finder {
        Finder::Find => true,
        Finder::Run(runs) => run_by(*runs).next().is_some(),
    };
    let asks_a_person = |finder: Finder| match finder {
        Finder::Find => false,
        Finder::Run(runs) => run_by(runs).any(|tool| tool.reached() == Reached::ByName),
    };
    let areas = areas(tools, caller).into_keys().collect::<Vec<_>>();
    let areas = areas.join(", ");
    let words = words_of_any(tools);
    let finders: Vec<_> = ALL.into_iter().filter(is_of_use).collect();
    let defined = finders.into_iter().map(|finder| {
        let definition = finder.definition(&areas, words, shown);
        if asks_a_person(finder) {
            definition.with_meta(a_person_decides())
        } else {
            definition
        }
    });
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
            Self::Run(Runs::Changes) => "run_tool",
        }
    }

    /// `areas`: what there are tools about. `runs`: whose words the tools answer with that can be run. `shown`:
    /// the list that it is in, which decides what it runs.
    fn definition(self, areas: &str, runs: Words, shown: Shown) -> Definition {
        let which = match shown {
            Shown::Core => "",
            Shown::All => " and is not in your list",
        };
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
                format!(
                    "Runs a tool from `find_tools` that only reads{which}. It refuses all others."
                ),
                Effect::Read,
            ),
            Self::Run(Runs::Changes) => {
                let why = match shown {
                    Shown::Core => format!(": it {GRAVE}"),
                    Shown::All => String::new(),
                };
                let text = format!(
                    "Runs a tool from `find_tools` that adds or changes something{which}.\n\n\
                     `call_by_name`: the tool is in your list, and runs only under its own name{why}."
                );
                (text, Effect::Change)
            }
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

    /// `shown`: the list that the caller has, which decides what a tool that runs others runs for it.
    pub(crate) async fn run(
        self,
        mut arguments: JsonObject,
        (tools, shown): (&Tools, Shown),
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
                may_run(runs, tool, shown)?;
                tool.run(inner, api).await
            }
        }
    }
}

fn text<'a>(arguments: &'a JsonObject, name: &str) -> Result<&'a str, Failure> {
    let text = arguments.get(name).and_then(Value::as_str);
    text.ok_or_else(|| Failure::bad_request(format!("`{name}` has to be text"), name))
}

/// The least of the tools that run others which runs this one for a caller with this list. `None`: nothing but
/// its own name does, so that a person who allows a tool that runs others for good has not allowed this.
///
/// That is what the list of `all` has, every tool of it: there each has a name to be allowed by. And in the usual
/// list it is whatever shares, deletes for good, or changes something with a token that may do more than write.
/// What a list does not have is run by another, or nobody could call it.
pub(crate) fn runner_of(tool: &Tool, shown: Shown) -> Option<Runs> {
    let has_only_its_name = match shown {
        Shown::All => true,
        Shown::Core => tool.reached() == Reached::ByName,
    };
    if is_listed(tool, shown) && has_only_its_name {
        return None;
    }
    match tool.effect() {
        Effect::Read => Some(Runs::OnlyReading),
        Effect::Add | Effect::Change => Some(Runs::Changes),
        // In every list, and so never here: a test holds that.
        Effect::Share | Effect::Destroy => None,
    }
}

fn may_run(runs: Runs, tool: &Tool, shown: Shown) -> Result<(), Failure> {
    let name = tool.name();
    let message = match (runner_of(tool, shown), runs) {
        (None, _) if tool.reached() == Reached::ByName => format!(
            "`{name}` {GRAVE}, so it runs only under its own name, where a person sees what they approve. If \
             you do not have it, this token may not do that"
        ),
        (None, _) => format!(
            "`{name}` is in your list: call it by its name. This runs only what the list does not have"
        ),
        (Some(Runs::OnlyReading), _) | (Some(Runs::Changes), Runs::Changes) => return Ok(()),
        (Some(Runs::Changes), Runs::OnlyReading) => {
            format!("`{name}` changes something: `run_tool` runs it")
        }
    };
    Err(Failure::new(ToolProblem::CallByName, message))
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
        let by_name = "by its own name, which is in your list";
        let runner = runner_of(tool, shown).map(|runs| Finder::Run(runs).name());
        let call = match (is_listed(tool, shown), runner) {
            (_, None) => format!("only {by_name}"),
            (true, Some(runner)) => format!("{by_name}, or with `{runner}`"),
            (false, Some(runner)) => format!("with `{runner}`: your list does not have it"),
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
