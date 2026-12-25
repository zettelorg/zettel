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
//!   the SonarSource definition. React components and hooks are measured apart from the functions
//!   in them: see `cognitive_script`.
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
    /// What becomes of the functions inside the function at a node.
    pub(crate) inner: fn(Node, &str) -> Inner,
}

/// How the functions written directly inside an outermost function are measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Inner {
    /// They count toward it, one nesting level deeper.
    Counted,
    /// Each is a function of its own, with nesting starting at zero. What is left is the outer
    /// function's own score.
    Apart,
    /// The outer function only groups others: they are measured as if they stood beside it.
    Group,
}

/// An arborist profile with its function and nesting nodes replaced.
#[derive(Clone)]
pub(crate) struct Profile {
    pub(crate) base: &'static dyn LanguageProfile,
    pub(crate) grammar: Language,
    pub(crate) functions: &'static [&'static str],
    pub(crate) nesting: &'static [&'static str],
    /// Whether to leave out functions that are nested in control flow or in another function.
    /// Only [`Scorer::own`] does, and accounts for them itself.
    pub(crate) skip_nested: bool,
}

impl LanguageProfile for Profile {
    /// arborist skips these when nested, so there are none while everything has to count.
    fn function_nodes(&self) -> &[&str] {
        if self.skip_nested {
            self.functions
        } else {
            &[]
        }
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
    let scorer = Scorer {
        source,
        rules,
        without_nested: Profile {
            skip_nested: true,
            ..rules.profile.clone()
        },
    };
    scorer.region(tree.root_node(), MODULE, &mut out);
    out
}

struct Scorer<'s> {
    source: &'s str,
    rules: &'s Rules,
    without_nested: Profile,
}

impl Scorer<'_> {
    /// Measures a region that is not itself a function, the module or a group, and the functions
    /// in it.
    fn region(&self, node: Node, name: &str, out: &mut Scores) {
        let functions = self.functions_in(node);
        let own = self.own(node, &functions, None);
        if own > 0 {
            out.push((name.to_owned(), own));
        }
        for function in functions {
            let name = (self.rules.name)(function, self.source);
            match (self.rules.inner)(function, self.source) {
                Inner::Counted => out.push((name.clone(), self.whole(function, &name))),
                Inner::Apart => self.apart(function, &name, out),
                Inner::Group => self.region(function, &name, out),
            }
        }
    }

    /// Measures a function apart from the ones directly inside it. Those are measured whole,
    /// whatever they are called, so nothing is split twice.
    fn apart(&self, function: Node, name: &str, out: &mut Scores) {
        let inner = self.functions_in(function);
        out.push((name.to_owned(), self.own(function, &inner, Some(name))));
        for function in inner {
            let inner_name = (self.rules.name)(function, self.source);
            let score = self.whole(function, &inner_name);
            out.push((format!("{name}.{inner_name}"), score));
        }
    }

    /// Every function under `node` that is not inside another one, in source order.
    fn functions_in<'t>(&self, node: Node<'t>) -> Vec<Node<'t>> {
        let mut found = Vec::new();
        self.collect(node, &mut found);
        found
    }

    fn collect<'t>(&self, node: Node<'t>, out: &mut Vec<Node<'t>>) {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if self.rules.profile.functions.contains(&child.kind()) {
                out.push(child);
            } else {
                self.collect(child, out);
            }
        }
    }

    /// The score of a function with everything in it.
    fn whole(&self, function: Node, name: &str) -> u64 {
        self.parts(function, &self.rules.profile, Some(name))
    }

    /// The score of `node` without the `functions` in it. arborist leaves out those inside control
    /// flow; the rest it scores at nesting zero, as it does here to take them off again.
    fn own(&self, node: Node, functions: &[Node], name: Option<&str>) -> u64 {
        let profile = &self.without_nested;
        let kept: u64 = functions
            .iter()
            .filter(|function| !self.is_in_control_flow(**function, node))
            .map(|function| compute_cognitive(function, self.source.as_bytes(), profile, name))
            .sum();
        self.parts(node, profile, name).saturating_sub(kept)
    }

    fn is_in_control_flow(&self, function: Node, region: Node) -> bool {
        std::iter::successors(function.parent(), Node::parent)
            .take_while(|node| *node != region)
            .any(|node| self.rules.profile.nesting.contains(&node.kind()))
    }

    /// The score of a node's parts. Scoring the function node itself would charge its body the
    /// nesting level that only an inner function pays.
    fn parts(&self, node: Node, profile: &Profile, name: Option<&str>) -> u64 {
        let mut cursor = node.walk();
        node.children(&mut cursor)
            .map(|child| compute_cognitive(&child, self.source.as_bytes(), profile, name))
            .sum()
    }
}
