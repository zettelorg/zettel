//! Cognitive complexity of TypeScript, TSX and JavaScript, by the rules in [`super::cognitive`] and
//! these:
//!
//! - A function is a declaration, an arrow or function expression, or a method. arborist alone does
//!   not count arrow functions, and parses `.tsx` with a grammar that knows no JSX.
//! - A ternary and a `catch` cost their nesting level and deepen it, as in the SonarSource
//!   definition. This is what prices a conditional nested inside JSX.
//! - In a test file, the callback of a `describe` call groups tests, it is not a function: each test
//!   in it is measured alone.

use anyhow::Result;
use arborist::LanguageProfile as _;
use arborist::languages::typescript::TypeScriptProfile;
use tree_sitter::{Language, Node, Tree};

use super::cognitive::{Profile, Rules, Scores, parse, score, text};
use crate::repo;

const FUNCTIONS: &[&str] = &[
    "function_declaration",
    "generator_function_declaration",
    "function_expression",
    "generator_function",
    "arrow_function",
    "method_definition",
];

const NESTING: &[&str] = &[
    "if_statement",
    "for_statement",
    "for_in_statement",
    "while_statement",
    "do_statement",
    "switch_statement",
    "catch_clause",
    "ternary_expression",
];

/// Parses one file. `.tsx`, `.jsx` and JavaScript use the TSX grammar; the others must not, since
/// it rejects the `<T>value` casts and `<T>() => …` generics that plain TypeScript allows.
pub(crate) fn parse_script(path: &str, source: &str) -> Result<Tree> {
    parse(source, &grammar(path))
}

fn grammar(path: &str) -> Language {
    match repo::extension(path).as_deref() {
        Some("ts" | "mts" | "cts") => TypeScriptProfile.parser_language(),
        _ => tree_sitter_typescript::LANGUAGE_TSX.into(),
    }
}

/// Scores one parsed file.
pub(crate) fn scores(path: &str, source: &str, tree: &Tree) -> Scores {
    let rules = Rules {
        profile: Profile {
            base: &TypeScriptProfile,
            grammar: grammar(path),
            functions: FUNCTIONS,
            nesting: NESTING,
        },
        name,
        is_group: if is_test_file(path) {
            is_describe_callback
        } else {
            |_, _| false
        },
    };
    score(tree, source, &rules)
}

/// `*.test.*` and `*.spec.*`, the files vitest runs.
fn is_test_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let mut parts = name.rsplit('.').skip(1);
    matches!(parts.next(), Some("test" | "spec")) && parts.next().is_some()
}

/// Whether `function` is passed to `describe(…)`, `describe.skip(…)`, `describe.each(…)(…)` and the
/// like. Goes by the function called, not by any name in the source that starts the same way.
fn is_describe_callback(function: Node, source: &str) -> bool {
    let mut callee = function
        .parent()
        .filter(|parent| parent.kind() == "arguments")
        .and_then(|arguments| arguments.parent());
    while let Some(node) = callee {
        callee = match node.kind() {
            "call_expression" => node.child_by_field_name("function"),
            "member_expression" => node.child_by_field_name("object"),
            "identifier" => return text(node, source) == "describe",
            _ => return false,
        };
    }
    false
}

/// What a reader would call `function`: its own name, else the variable, property or call it
/// is given to (`it("adds a row")`).
fn name(function: Node, source: &str) -> String {
    if let Some(name) = function.child_by_field_name("name") {
        return text(name, source);
    }
    let mut call = None;
    let mut current = function.parent();
    while let Some(node) = current {
        let field = match node.kind() {
            "variable_declarator" | "public_field_definition" => "name",
            "pair" => "key",
            "assignment_expression" => "left",
            "call_expression" => {
                call = call.or_else(|| Some(call_label(node, source)));
                current = node.parent();
                continue;
            }
            "arguments" | "parenthesized_expression" | "as_expression" | "satisfies_expression" => {
                current = node.parent();
                continue;
            }
            _ => break,
        };
        if let Some(name) = node.child_by_field_name(field) {
            return text(name, source);
        }
        break;
    }
    call.unwrap_or_else(|| "<anonymous>".to_owned())
}

/// `callee("first string argument")`, or `callee()` when the first argument is not a string.
fn call_label(call: Node, source: &str) -> String {
    let callee = call
        .child_by_field_name("function")
        .map(|f| text(f, source))
        .unwrap_or_default();
    let title = call
        .child_by_field_name("arguments")
        .and_then(|args| args.named_child(0))
        .filter(|arg| matches!(arg.kind(), "string" | "template_string"))
        .map(|arg| text(arg, source))
        .unwrap_or_default();
    format!("{callee}({title})")
}

#[cfg(test)]
#[path = "cognitive_script_tests.rs"]
mod tests;
