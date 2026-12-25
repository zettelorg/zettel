//! Cognitive complexity of TypeScript, TSX and JavaScript.
//!
//! The scoring is arborist's; what counts as a function is decided here, because arborist's own
//! TypeScript walk leaves most of a React codebase unmeasured:
//!
//! - it parses `.tsx` with the plain TypeScript grammar, so JSX becomes parse errors;
//! - it lists only `function` declarations and methods, so `const f = () => …` is never scored;
//! - it drops a `function` nested inside a callback or a branch and scores it nowhere.
//!
//! The rules used instead:
//!
//! - Each OUTERMOST function is measured: a declaration, an arrow or function expression, or a
//!   method. Functions inside it (hook callbacks, event handlers, `.map` callbacks) count toward
//!   it, one nesting level deeper, as in the SonarSource definition.
//! - A ternary and a `catch` cost their nesting level and deepen it, also as in that definition.
//!   This is what prices a conditional nested inside JSX.
//! - A `describe` callback groups tests, it is not a function: each test in it is measured alone.
//! - Statements outside every function are measured as [`MODULE`], so code cannot leave the budget
//!   by moving to the top level.

use anyhow::Result;
use arborist::LanguageProfile;
use arborist::languages::typescript::TypeScriptProfile;
use arborist::metrics::cognitive::compute_cognitive;
use tree_sitter::{Language, Node};

use super::cognitive::{Scores, parse};
use crate::repo;

/// The entry for code outside every function. Present only when it scores above zero.
const MODULE: &str = "<module>";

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

/// arborist's TypeScript profile with the corrections from the module docs.
struct ScriptProfile {
    grammar: Language,
}

impl LanguageProfile for ScriptProfile {
    /// Empty on purpose: the scorer skips these when nested, and nothing may be skipped.
    fn function_nodes(&self) -> &[&str] {
        &[]
    }

    fn control_flow_nodes(&self) -> &[&str] {
        TypeScriptProfile.control_flow_nodes()
    }

    fn nesting_nodes(&self) -> &[&str] {
        NESTING
    }

    fn boolean_operators(&self) -> &[&str] {
        &["&&", "||"]
    }

    fn else_if_nodes(&self) -> &[&str] {
        &[]
    }

    fn lambda_nodes(&self) -> &[&str] {
        FUNCTIONS
    }

    fn comment_nodes(&self) -> &[&str] {
        &["comment"]
    }

    fn extract_function_name(&self, node: &Node, source: &[u8]) -> Option<String> {
        TypeScriptProfile.extract_function_name(node, source)
    }

    fn parser_language(&self) -> Language {
        self.grammar.clone()
    }

    fn extensions(&self) -> &[&str] {
        &[]
    }

    fn is_method(&self, node: &Node) -> bool {
        TypeScriptProfile.is_method(node)
    }
}

/// Scores one file. `.tsx`, `.jsx` and JavaScript use the TSX grammar; the others must not, since
/// it rejects the `<T>value` casts and `<T>() => …` generics that plain TypeScript allows.
pub(crate) fn scores(path: &str, source: &str) -> Result<Scores> {
    let plain = matches!(repo::extension(path).as_deref(), Some("ts" | "mts" | "cts"));
    let grammar: Language = if plain {
        TypeScriptProfile.parser_language()
    } else {
        tree_sitter_typescript::LANGUAGE_TSX.into()
    };
    let tree = parse(source, &grammar)?;
    let scorer = Scorer {
        source,
        profile: ScriptProfile { grammar },
    };
    let mut out = Scores::new();
    scorer.scope(tree.root_node(), MODULE, &mut out);
    Ok(out)
}

struct Scorer<'s> {
    source: &'s str,
    profile: ScriptProfile,
}

impl Scorer<'_> {
    /// Measures a region that is not itself a function: the module, or a `describe` callback.
    /// Its own score is its total minus what the functions in it account for.
    fn scope(&self, node: Node, name: &str, out: &mut Scores) {
        let mut functions = Vec::new();
        outermost_functions(node, &mut functions);
        let inside: u64 = functions.iter().map(|f| self.cognitive(*f, None)).sum();
        let own = self.children(node, None).saturating_sub(inside);
        if own > 0 {
            out.push((name.to_owned(), own));
        }
        for function in functions {
            let name = self.name(function);
            if name.starts_with("describe") && is_call_argument(function) {
                self.scope(function, &name, out);
            } else {
                let score = self.children(function, Some(&name));
                out.push((name, score));
            }
        }
    }

    fn cognitive(&self, node: Node, function: Option<&str>) -> u64 {
        compute_cognitive(&node, self.source.as_bytes(), &self.profile, function)
    }

    /// The score of a node's parts. Scoring an arrow function itself would charge its body a
    /// nesting level that the body of a `function` declaration does not pay.
    fn children(&self, node: Node, function: Option<&str>) -> u64 {
        let mut cursor = node.walk();
        node.children(&mut cursor)
            .map(|child| self.cognitive(child, function))
            .sum()
    }

    /// What a reader would call `function`: its own name, else the variable, property or call it
    /// is given to (`it("adds a row")`).
    fn name(&self, function: Node) -> String {
        if let Some(name) = function.child_by_field_name("name") {
            return self.text(name);
        }
        let mut call = None;
        let mut current = function.parent();
        while let Some(node) = current {
            let field = match node.kind() {
                "variable_declarator" | "public_field_definition" => "name",
                "pair" => "key",
                "assignment_expression" => "left",
                "call_expression" => {
                    call = call.or_else(|| Some(self.call_label(node)));
                    current = node.parent();
                    continue;
                }
                "arguments"
                | "parenthesized_expression"
                | "as_expression"
                | "satisfies_expression" => {
                    current = node.parent();
                    continue;
                }
                _ => break,
            };
            if let Some(name) = node.child_by_field_name(field) {
                return self.text(name);
            }
            break;
        }
        call.unwrap_or_else(|| "<anonymous>".to_owned())
    }

    /// `callee("first string argument")`, or `callee()` when the first argument is not a string.
    fn call_label(&self, call: Node) -> String {
        let callee = call
            .child_by_field_name("function")
            .map(|f| self.text(f))
            .unwrap_or_default();
        let title = call
            .child_by_field_name("arguments")
            .and_then(|args| args.named_child(0))
            .filter(|arg| matches!(arg.kind(), "string" | "template_string"))
            .map(|arg| self.text(arg))
            .unwrap_or_default();
        format!("{callee}({title})")
    }

    /// The source text of `node`, on one line.
    fn text(&self, node: Node) -> String {
        let raw = self.source.get(node.byte_range()).unwrap_or_default();
        raw.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

/// Every function under `node` that is not inside another one, in source order.
fn outermost_functions<'t>(node: Node<'t>, out: &mut Vec<Node<'t>>) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if FUNCTIONS.contains(&child.kind()) {
            out.push(child);
        } else {
            outermost_functions(child, out);
        }
    }
}

fn is_call_argument(node: Node) -> bool {
    node.parent().is_some_and(|p| p.kind() == "arguments")
}

#[cfg(test)]
#[path = "cognitive_script_tests.rs"]
mod tests;
