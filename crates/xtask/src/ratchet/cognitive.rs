//! Measuring cognitive complexity: one source text in, `(function name, score)` pairs out.
//!
//! `arborist` does the scoring. Which functions exist is decided here, because its own walk leaves
//! code unmeasured in both languages: a function nested in a branch, a closure or a callback is
//! skipped and scored nowhere, and so is a closure or an arrow function outside every function.
//!
//! The rules used instead:
//!
//! - Each OUTERMOST function is measured (for Rust: a `fn`, or a closure outside every `fn`, as in
//!   `LazyLock::new(|| …)`). Functions inside it count toward it, one nesting level deeper, as in
//!   the SonarSource definition.
//! - Code outside every function is measured as [`MODULE`], so it cannot leave the budget by moving
//!   to the top level or into a constant.
//! - What a macro is given (`tokio::select! { … }`, a `macro_rules!` body) is only tokens to the
//!   parser, so its control flow is NOT measured.
//!
//! `arborist` also never reports a parse error: tree-sitter recovers, the broken region yields no
//! function nodes, and the file scores too low, down to 0. So a tree holding any error is refused.

use anyhow::{Result, anyhow, bail};
use arborist::LanguageProfile;
use arborist::metrics::cognitive::compute_cognitive;
use tree_sitter::{Language, Node, Parser, Tree};

/// The entry for code outside every function. Present only when it scores above zero.
pub(crate) const MODULE: &str = "<module>";

/// The measured functions of one file, in order of appearance.
pub(crate) type Scores = Vec<(String, u64)>;

/// Parses `source`, refusing a tree with any error in it.
pub(crate) fn parse(source: &str, grammar: &Language) -> Result<Tree> {
    let mut parser = Parser::new();
    parser.set_language(grammar)?;
    let tree = parser
        .parse(source, None)
        .ok_or_else(|| anyhow!("tree-sitter returned no tree"))?;
    if let Some(line) = first_error(tree.root_node()) {
        bail!("syntax error at line {line}");
    }
    Ok(tree)
}

/// 1-based line of the first node tree-sitter could not parse or had to invent.
fn first_error(node: Node) -> Option<usize> {
    if !node.has_error() {
        return None;
    }
    if node.is_error() || node.is_missing() {
        return Some(node.start_position().row + 1);
    }
    let mut cursor = node.walk();
    node.children(&mut cursor).find_map(first_error)
}

/// The source text of `node`, on one line.
pub(crate) fn text(node: Node, source: &str) -> String {
    let raw = source.get(node.byte_range()).unwrap_or_default();
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What the scorer has to know about one language.
pub(crate) struct Rules {
    pub(crate) profile: Profile,
    /// What a reader would call the function at a node.
    pub(crate) name: fn(Node, &str) -> String,
    /// Whether the function at a node only groups others, each to be measured alone.
    pub(crate) is_group: fn(Node, &str) -> bool,
}

/// An arborist profile with its function and nesting nodes replaced.
pub(crate) struct Profile {
    pub(crate) base: &'static dyn LanguageProfile,
    pub(crate) grammar: Language,
    pub(crate) functions: &'static [&'static str],
    pub(crate) nesting: &'static [&'static str],
}

impl LanguageProfile for Profile {
    /// Empty on purpose: arborist skips these when nested, and nothing may be skipped.
    fn function_nodes(&self) -> &[&str] {
        &[]
    }

    fn control_flow_nodes(&self) -> &[&str] {
        self.base.control_flow_nodes()
    }

    fn nesting_nodes(&self) -> &[&str] {
        self.nesting
    }

    fn boolean_operators(&self) -> &[&str] {
        self.base.boolean_operators()
    }

    fn else_if_nodes(&self) -> &[&str] {
        self.base.else_if_nodes()
    }

    fn lambda_nodes(&self) -> &[&str] {
        self.functions
    }

    fn comment_nodes(&self) -> &[&str] {
        self.base.comment_nodes()
    }

    fn extract_function_name(&self, node: &Node, source: &[u8]) -> Option<String> {
        self.base.extract_function_name(node, source)
    }

    fn parser_language(&self) -> Language {
        self.grammar.clone()
    }

    fn extensions(&self) -> &[&str] {
        self.base.extensions()
    }

    fn is_method(&self, node: &Node) -> bool {
        self.base.is_method(node)
    }
}

/// Scores every function of a parsed file.
pub(crate) fn score(tree: &Tree, source: &str, rules: &Rules) -> Scores {
    let mut out = Scores::new();
    Scorer { source, rules }.scope(tree.root_node(), MODULE, &mut out);
    out
}

struct Scorer<'s> {
    source: &'s str,
    rules: &'s Rules,
}

impl Scorer<'_> {
    /// Measures a region that is not itself a function: the module, or a group. Its own score is
    /// its total minus what the functions in it account for.
    fn scope(&self, node: Node, name: &str, out: &mut Scores) {
        let mut functions = Vec::new();
        self.outermost_functions(node, &mut functions);
        let inside: u64 = functions.iter().map(|f| self.cognitive(*f, None)).sum();
        let own = self.children(node, None).saturating_sub(inside);
        if own > 0 {
            out.push((name.to_owned(), own));
        }
        for function in functions {
            let name = (self.rules.name)(function, self.source);
            if (self.rules.is_group)(function, self.source) {
                self.scope(function, &name, out);
            } else {
                let score = self.children(function, Some(&name));
                out.push((name, score));
            }
        }
    }

    /// Every function under `node` that is not inside another one, in source order.
    fn outermost_functions<'t>(&self, node: Node<'t>, out: &mut Vec<Node<'t>>) {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if self.rules.profile.functions.contains(&child.kind()) {
                out.push(child);
            } else {
                self.outermost_functions(child, out);
            }
        }
    }

    fn cognitive(&self, node: Node, function: Option<&str>) -> u64 {
        compute_cognitive(&node, self.source.as_bytes(), &self.rules.profile, function)
    }

    /// The score of a node's parts. Scoring the function node itself would charge its body the
    /// nesting level that only an inner function pays.
    fn children(&self, node: Node, function: Option<&str>) -> u64 {
        let mut cursor = node.walk();
        node.children(&mut cursor)
            .map(|child| self.cognitive(child, function))
            .sum()
    }
}
