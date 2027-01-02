//! A tool as the protocol shows it, and which ones a client gets to see.

use rmcp::model::{MetaObject, Tool as Definition, ToolAnnotations};
use zettel_ops::{Effect, Method, Operation};
use zettel_tools::{Caller, JsonObject, Tool, Tools};

use crate::finder;
use crate::options::{Options, Shown};
use crate::short::in_short;
use crate::whole::whole;

/// What `tools/list` answers: always in the same order, and by token and address alone.
pub(crate) fn listed(tools: &Tools, caller: &Caller, options: Options) -> Vec<Definition> {
    let offered = tools.all().iter().filter(|tool| tool.is_for(caller));
    let theirs = offered.filter(|tool| is_listed(tool, options.tools));
    let mut listed: Vec<_> = theirs.map(define).collect();
    listed.extend(finder::definitions(tools, caller, options.tools));
    listed.sort_by(|one, other| one.name.cmp(&other.name));
    listed
}

/// What the tools are about that no list has, by the group of their routes: few conversations need them, and every
/// other tool is easier to choose without them. `find_tools` knows them, and the tools that run others run them.
const ONLY_FOUND: [&str; 8] = [
    "audit",
    "databases",
    "exports",
    "invites",
    "previews",
    "properties",
    "search",
    "workspaces",
];

/// The same for single tools of an area that the lists have. Blocks are for a program that shows a page: a model reads and
/// writes one as Markdown.
const ONLY_FOUND_ALONE: [&str; 2] = ["get_page_blocks", "write_page_blocks"];

fn is_only_found(tool: &Tool) -> bool {
    ONLY_FOUND.contains(&tool.route().group.as_str()) || ONLY_FOUND_ALONE.contains(&tool.name())
}

/// Whether a list has a tool under its own name. What it does not have is found, and run by another tool
/// (`finder::runner_of`): this is the one place that says which. The usual list has the few that are used most, which their
/// routes say of themselves (`x-mcp`).
pub(crate) fn is_listed(tool: &Tool, shown: Shown) -> bool {
    match shown {
        Shown::All => !is_only_found(tool),
        Shown::Core => tool.is_core(),
    }
}

/// What nearly every conversation about notes needs. A client that loads the definition of a tool only when somebody has
/// searched for it has these from the start, so the first call is the right one.
const ALWAYS_THERE: [&str; 8] = [
    "change_page",
    "create_page",
    "get_page_tree",
    "move_pages",
    "read_page",
    "search_pages",
    "trash_pages",
    "write_page",
];

/// How a tool says that to Claude Code (<https://code.claude.com/docs/en/mcp>). Other clients pass over it.
const ALWAYS_LOAD: &str = "anthropic/alwaysLoad";

/// A tool as it is in a list: whole, or in short.
pub(crate) fn define(tool: &Tool) -> Definition {
    let (text, schema) = if tool.is_core() {
        whole(tool)
    } else {
        in_short(tool)
    };
    let hints = hints(tool.effect(), is_repeatable(tool.route()), world_of(tool));
    let name = tool.name().to_owned();
    let mut definition = Definition::new(name, text, schema).with_annotations(hints);
    if ALWAYS_THERE.contains(&tool.name()) {
        let mark = JsonObject::from_iter([(ALWAYS_LOAD.to_owned(), true.into())]);
        definition.meta = Some(MetaObject(mark));
    }
    definition
}

/// These replace what is there, or add something to it, by what they are told. What is added twice is there twice.
const ADDS_EACH_TIME: [&str; 2] = ["write_page", "write_page_blocks"];

fn is_repeatable(route: &Operation) -> bool {
    matches!(route.method, Method::Put | Method::Delete)
        && !ADDS_EACH_TIME.contains(&route.id.as_str())
}

/// Whose words an answer can have in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Words {
    /// What people of the workspace wrote, and what the server says itself.
    OfTheWorkspace,
    /// Also what somebody wrote who has nothing to do with the workspace: another site.
    AlsoOfStrangers,
}

/// The tools that answer with text of other sites. This list decides that their definition in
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

/// How far a tool goes, for the hint by which a client decides what runs without a question and how far to trust what came
/// back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum World {
    /// It stays in this server.
    Closed,
    /// It answers with words of other sites, or has this server ask an address that the model chooses.
    Open,
}

pub(crate) fn world_of(tool: &Tool) -> World {
    match (words_of(tool), tool.asks_the_web()) {
        (Words::OfTheWorkspace, false) => World::Closed,
        (Words::AlsoOfStrangers, _) | (Words::OfTheWorkspace, true) => World::Open,
    }
}

/// How far a tool goes that runs any of these.
pub(crate) fn world_of_any<'a>(tools: impl IntoIterator<Item = &'a Tool>) -> World {
    let mut each = tools.into_iter().map(world_of);
    if each.any(|world| world == World::Open) {
        World::Open
    } else {
        World::Closed
    }
}

/// What the protocol takes for true if nothing is said is not said: every definition is shorter by that. A tool that changes
/// something can destroy, one that only reads cannot, and whether a second call changes nothing more is said if it is so.
pub(crate) fn hints(effect: Effect, is_repeatable: bool, world: World) -> ToolAnnotations {
    let hints = ToolAnnotations::new()
        .read_only(effect == Effect::Read)
        .open_world(world == World::Open);
    let hints = match effect {
        Effect::Add => hints.destructive(false),
        Effect::Read | Effect::Change | Effect::Share | Effect::Destroy => hints,
    };
    if is_repeatable {
        return hints.idempotent(true);
    }
    hints
}

#[cfg(test)]
#[path = "definition_tests.rs"]
mod tests;
