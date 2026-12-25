//! Cognitive complexity of TypeScript, TSX and JavaScript, by the rules in [`super::cognitive`] and
//! these:
//!
//! - A function is a declaration, an arrow or function expression, or a method. arborist alone does
//!   not count arrow functions, and parses `.tsx` with a grammar that knows no JSX.
//! - A ternary and a `catch` cost their nesting level and deepen it, as in the SonarSource
//!   definition. This is what prices a conditional nested inside JSX.
//! - In a test file, the callback of a `describe` call groups tests, it is not a function: each test
//!   in it is measured alone.
//! - A React component or custom hook ([`is_component`], [`is_hook`]) is measured apart from the
//!   functions written directly in it: each handler, effect or `.map` callback is a function of its
//!   own, since a component is one function only because its handlers need its state. SonarSource's
//!   JavaScript rule (S3776) goes further: it caps every function on its own score, in a component
//!   or not. Inside such a function everything counts as usual, so the split goes one level deep.

use anyhow::Result;
use arborist::LanguageProfile as _;
use arborist::languages::typescript::TypeScriptProfile;
use tree_sitter::{Language, Node, Tree};

use super::cognitive::{Inner, Profile, Rules, Scores, parse, score, text};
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
            skip_nested: false,
        },
        name,
        inner: if is_test_file(path) {
            inner_in_a_test_file
        } else {
            inner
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

fn inner_in_a_test_file(function: Node, source: &str) -> Inner {
    if is_describe_callback(function, source) {
        Inner::Group
    } else {
        inner(function, source)
    }
}

fn inner(function: Node, source: &str) -> Inner {
    match declared_name(function, source) {
        Some(name) if is_hook(&name) || is_component(&name, function) => Inner::Apart,
        Some(_) | None => Inner::Counted,
    }
}

/// `useThing`: the names React's own lint rule takes for hooks.
fn is_hook(name: &str) -> bool {
    name.strip_prefix("use")
        .and_then(|rest| rest.chars().next())
        .is_some_and(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

/// A capitalized function with JSX in it. The name alone would let any function be split.
fn is_component(name: &str, function: Node) -> bool {
    name.starts_with(|c: char| c.is_ascii_uppercase()) && contains_jsx(function)
}

fn contains_jsx(node: Node) -> bool {
    let mut cursor = node.walk();
    matches!(node.kind(), "jsx_element" | "jsx_self_closing_element")
        || node.children(&mut cursor).any(contains_jsx)
}

/// The name `function` is declared with: `function Name() {}`, or `const Name = …` with nothing
/// between the two but React's `memo` and `forwardRef`. A method, a property or a callback of any
/// other call has none.
fn declared_name(function: Node, source: &str) -> Option<String> {
    if function.kind() == "method_definition" {
        return None;
    }
    if let Some(name) = function.child_by_field_name("name") {
        return Some(text(name, source));
    }
    let mut parent = function.parent()?;
    loop {
        match parent.kind() {
            "variable_declarator" => {
                return parent
                    .child_by_field_name("name")
                    .map(|name| text(name, source));
            }
            "arguments" | "parenthesized_expression" | "as_expression" | "satisfies_expression" => {
            }
            "call_expression" if is_react_wrapper(parent, source) => {}
            _ => return None,
        }
        parent = parent.parent()?;
    }
}

fn is_react_wrapper(call: Node, source: &str) -> bool {
    call.child_by_field_name("function").is_some_and(|callee| {
        let callee = text(callee, source);
        let name = callee.strip_prefix("React.").unwrap_or(&callee);
        matches!(name.split('<').next(), Some("memo" | "forwardRef"))
    })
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
