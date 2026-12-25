//! Measuring cognitive complexity: one source text in, `(function name, score)` pairs out.
//!
//! `arborist` never reports a parse error: tree-sitter recovers, the broken region yields no
//! function nodes, and the file scores too low, down to 0. So every file is first parsed here with
//! the same grammar, and a tree holding any error is refused.

use anyhow::{Result, anyhow, bail};
use arborist::LanguageProfile as _;
use arborist::languages::rust::RustProfile;
use tree_sitter::{Language, Node, Parser, Tree};

use super::cognitive_script;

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

/// Scores Rust: every `fn`, with its closures counted toward it.
pub(crate) fn rust(source: &str) -> Result<Scores> {
    parse(source, &RustProfile.parser_language())?;
    let report = arborist::analyze_source(source, arborist::Language::Rust)?;
    Ok(report
        .functions
        .into_iter()
        .map(|f| (f.name, f.cognitive))
        .collect())
}

/// Scores TypeScript or JavaScript. See [`cognitive_script`] for what counts as a function.
pub(crate) fn script(path: &str, source: &str) -> Result<Scores> {
    cognitive_script::scores(path, source)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_match_scores_low() {
        let source = "fn f(x: u8) -> u8 { match x { 0 => 1, 1 => 2, 2 => 3, 3 => 4, _ => 0 } }\n\
                      fn g(a: bool, b: bool) -> u8 { if a { if b { 1 } else { 2 } } else { 3 } }\n";
        let scores = rust(source).unwrap();
        assert_eq!(scores.len(), 2, "{scores:?}");
        assert!(scores.iter().all(|(_, s)| *s <= 5), "{scores:?}");
    }

    /// The guard is needed: arborist alone accepts the same text without a word.
    #[test]
    fn a_syntax_error_is_refused_not_scored() {
        let broken = "fn ok() {}\nfn f( { if a { if b { } }\n";
        assert!(arborist::analyze_source(broken, arborist::Language::Rust).is_ok());
        let err = rust(broken).unwrap_err().to_string();
        assert!(err.contains("syntax error at line"), "{err}");
    }
}
