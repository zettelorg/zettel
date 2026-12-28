//! A tool as the protocol shows it, and which ones a client gets to see.

use rmcp::model::{MetaObject, Tool as Definition, ToolAnnotations};
use zettel_ops::{Effect, Method, Operation};
use zettel_tools::{Caller, Reached, Tool, Tools};

use crate::finder;
use crate::options::{Options, Shown};
use crate::short::in_short;

/// What `tools/list` answers: always in the same order, and by token and address alone.
pub(crate) fn listed(tools: &Tools, caller: &Caller, options: Options) -> Vec<Definition> {
    let is_shown = |tool: &&Tool| match (options.tools, tool.reached()) {
        (_, Reached::InCore) => true,
        (_, Reached::ByName) | (Shown::All, Reached::ByFinding) => !is_only_found(tool),
        (Shown::Core, Reached::ByFinding) => false,
    };
    let offered = tools.all().iter().filter(|tool| tool.is_for(caller));
    let mut listed: Vec<_> = offered.filter(is_shown).map(define).collect();
    listed.extend(finder::definitions(tools, caller, options.tools));
    listed.sort_by(|one, other| one.name.cmp(&other.name));
    listed
}

/// What the tools are about that no list has, by the group of their routes: few conversations need them, and the
/// longest list has no room for more (`the_lists_stay_small`). `find_tools` knows them, and the tools that run
/// others run them, as they do for the usual list. One that only its own name reaches is in every list all the
/// same: nothing else runs it.
const ONLY_FOUND: [&str; 2] = ["databases", "properties"];

/// Tools of those areas that take a token with full access and are found and run all the same, with `run_tool`.
/// They change what a page or a property is for everybody who reads it. Neither shares anything, deletes anything
/// for good, or changes a name that others see, which is what a person is promised never to allow with `run_tool`.
/// One more here is a decision about that promise. A test holds that none of them shares or deletes for good; that
/// none changes such a name is for whoever adds one to see.
const FOUND_WITH_FULL_ACCESS: [&str; 2] = ["change_page_to_database", "restore_property"];

/// Whether a tool is in no list, and is found and run.
pub(crate) fn is_only_found(tool: &Tool) -> bool {
    let is_run_by_another = match tool.reached() {
        Reached::InCore => false,
        Reached::ByFinding => true,
        Reached::ByName => FOUND_WITH_FULL_ACCESS.contains(&tool.name()),
    };
    is_run_by_another && ONLY_FOUND.contains(&tool.route().group.as_str())
}

/// Usual enough to be in every list, but few conversations need them, and what they take is long.
const USUAL_IN_SHORT: [&str; 2] = ["change_page", "move_page"];

/// Whether a list has everything about a tool. Those are for searching, reading, writing and making pages.
fn is_whole(tool: &Tool) -> bool {
    tool.reached() == Reached::InCore && !USUAL_IN_SHORT.contains(&tool.name())
}

/// A tool as it is in a list: whole, or in short.
pub(crate) fn define(tool: &Tool) -> Definition {
    let (text, schema) = if is_whole(tool) {
        (tool.text().to_owned(), tool.schema().clone())
    } else {
        in_short(tool)
    };
    let hints = hints(tool.effect(), is_repeatable(tool.route()), words_of(tool));
    let name = tool.name().to_owned();
    let definition = Definition::new(name, text, schema).with_annotations(hints);
    match tool.reached() {
        Reached::InCore | Reached::ByFinding => definition,
        Reached::ByName => definition.with_meta(a_person_decides()),
    }
}

/// These replace what is there, or add something to it, by what they are told. What is added twice is there twice.
const ADDS_EACH_TIME: [&str; 2] = ["write_page", "write_page_blocks"];

fn is_repeatable(route: &Operation) -> bool {
    matches!(route.method, Method::Put | Method::Delete)
        && !ADDS_EACH_TIME.contains(&route.id.as_str())
}

/// Whose words an answer can have in it. A client goes by the hint that is made of this when it decides how far
/// to trust what a tool gave back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Words {
    /// What people of the workspace wrote, and what the server says itself.
    OfTheWorkspace,
    /// Also what somebody wrote who has nothing to do with the workspace: another site.
    AlsoOfStrangers,
}

/// The tools that answer with text of other sites. This list decides their hint, and that their definition in
/// short keeps [`OF_STRANGERS`], which each of them says in its text.
const STRANGERS_SPEAK: [&str; 1] = ["list_previews"];

/// What such a tool says about its answer, wherever a model reads about it.
pub(crate) const OF_STRANGERS: &str =
    "The title and the description of each are words of other sites.";

pub(crate) fn words_of(tool: &Tool) -> Words {
    if STRANGERS_SPEAK.contains(&tool.name()) {
        Words::AlsoOfStrangers
    } else {
        Words::OfTheWorkspace
    }
}

/// What a tool can answer with that runs any of these.
pub(crate) fn words_of_any(tools: &Tools) -> Words {
    let mut each = tools.all().iter().map(words_of);
    if each.any(|words| words == Words::AlsoOfStrangers) {
        Words::AlsoOfStrangers
    } else {
        Words::OfTheWorkspace
    }
}

pub(crate) fn hints(effect: Effect, is_repeatable: bool, words: Words) -> ToolAnnotations {
    let (reads, may_destroy) = match effect {
        Effect::Read => (true, false),
        Effect::Add => (false, false),
        Effect::Change | Effect::Share | Effect::Destroy => (false, true),
    };
    let hints = ToolAnnotations::new()
        .read_only(reads)
        .destructive(may_destroy)
        .open_world(words == Words::AlsoOfStrangers);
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

#[cfg(test)]
#[path = "definition_tests.rs"]
mod tests;
