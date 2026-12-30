//! A tool as the protocol shows it, and which ones a client gets to see.

use rmcp::model::{Tool as Definition, ToolAnnotations};
use zettel_api::TokenScope;
use zettel_ops::{Effect, Method, Operation};
use zettel_tools::{Caller, Tool, Tools};

use crate::finder;
use crate::options::{Options, Shown};
use crate::short::in_short;

/// What `tools/list` answers: always in the same order, and by token and address alone.
pub(crate) fn listed(tools: &Tools, caller: &Caller, options: Options) -> Vec<Definition> {
    let offered = tools.all().iter().filter(|tool| tool.is_for(caller));
    let theirs = offered.filter(|tool| is_listed(tool, options.tools));
    let mut listed: Vec<_> = theirs.map(define).collect();
    listed.extend(finder::definitions(tools, caller, options.tools));
    listed.sort_by(|one, other| one.name.cmp(&other.name));
    listed
}

/// What the tools are about that no list has, by the group of their routes: few conversations need them, and the
/// longest list has no room for more (`the_lists_stay_small`). `find_tools` knows them, and the tools that run
/// others run them.
const ONLY_FOUND: [&str; 2] = ["databases", "properties"];

/// Whether a list has a tool under its own name. What it does not have is found, and run by another tool
/// (`finder::runner_of`): this is the one place that says which. The usual list has the few that are used most, and
/// what a token of more than `write` was made for: whatever shares or deletes for good takes one.
pub(crate) fn is_listed(tool: &Tool, shown: Shown) -> bool {
    let is_in = match shown {
        Shown::All => true,
        Shown::Core => {
            tool.is_core() || (tool.effect() != Effect::Read && tool.needs() > TokenScope::Write)
        }
    };
    is_in && !ONLY_FOUND.contains(&tool.route().group.as_str())
}

/// Usual enough to be in every list, but few conversations need them, and what they take is long.
const USUAL_IN_SHORT: [&str; 2] = ["change_page", "move_pages"];

/// Whether a list has everything about a tool. Those are for searching, reading, writing and making pages.
fn is_whole(tool: &Tool) -> bool {
    tool.is_core() && !USUAL_IN_SHORT.contains(&tool.name())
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
    Definition::new(name, text, schema).with_annotations(hints)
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

#[cfg(test)]
#[path = "definition_tests.rs"]
mod tests;
