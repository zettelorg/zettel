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
        (Shown::All, _) | (Shown::Core, Reached::InCore | Reached::ByName) => true,
        (Shown::Core, Reached::ByFinding) => false,
    };
    let offered = tools.all().iter().filter(|tool| tool.is_for(caller));
    let mut listed: Vec<_> = offered.filter(is_shown).map(define).collect();
    listed.extend(finder::definitions(tools, caller, options.tools));
    listed.sort_by(|one, other| one.name.cmp(&other.name));
    listed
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
    let hints = hints(tool.effect(), is_repeatable(tool.route()));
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

pub(crate) fn hints(effect: Effect, is_repeatable: bool) -> ToolAnnotations {
    let (reads, may_destroy) = match effect {
        Effect::Read => (true, false),
        Effect::Add => (false, false),
        Effect::Change | Effect::Share | Effect::Destroy => (false, true),
    };
    let hints = ToolAnnotations::new()
        .read_only(reads)
        .destructive(may_destroy)
        .open_world(false);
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
