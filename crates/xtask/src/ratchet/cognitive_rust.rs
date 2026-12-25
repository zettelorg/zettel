//! Cognitive complexity of Rust, by the rules in [`super::cognitive`].

use anyhow::Result;
use arborist::LanguageProfile as _;
use arborist::languages::rust::RustProfile;
use tree_sitter::Node;

use super::cognitive::{Inner, Profile, Rules, Scores, parse, score, text};

const FUNCTIONS: &[&str] = &["function_item", "closure_expression"];

const NESTING: &[&str] = &[
    "if_expression",
    "for_expression",
    "while_expression",
    "loop_expression",
    "match_expression",
];

/// Scores one file.
pub(crate) fn scores(source: &str) -> Result<Scores> {
    let grammar = RustProfile.parser_language();
    let tree = parse(source, &grammar)?;
    let rules = Rules {
        profile: Profile {
            base: &RustProfile,
            grammar,
            functions: FUNCTIONS,
            nesting: NESTING,
            skip_nested: false,
        },
        name,
        inner: |_, _| Inner::Counted,
    };
    Ok(score(&tree, source, &rules))
}

/// The name of a `fn`, or of the `static` or `const` a closure initializes.
fn name(function: Node, source: &str) -> String {
    let mut current = Some(function);
    while let Some(node) = current {
        if matches!(node.kind(), "function_item" | "static_item" | "const_item") {
            return node
                .child_by_field_name("name")
                .map(|name| text(name, source))
                .unwrap_or_default();
        }
        current = node.parent();
    }
    "<closure>".to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(source: &str) -> Vec<(String, u64)> {
        scores(source).unwrap_or_else(|e| panic!("{e:#}\n{source}"))
    }

    fn arborist_total(source: &str) -> u64 {
        arborist::analyze_source(source, arborist::Language::Rust)
            .unwrap()
            .file_cognitive
    }

    fn named(name: &str, score: u64) -> (String, u64) {
        (name.to_owned(), score)
    }

    #[test]
    fn plain_functions_score_as_arborist_scores_them() {
        let source = "fn f(x: u8) -> u8 { match x { 0 => 1, 1 => 2, 2 => 3, 3 => 4, _ => 0 } }\n\
                      impl T { fn g(a: bool, b: bool) -> u8 { if a { if b { 1 } else { 2 } } else { 3 } } }\n\
                      mod tests { fn h(v: &[u8]) { v.iter().for_each(|x| { if *x > 1 { h(v); } }); } }";
        let report = arborist::analyze_source(source, arborist::Language::Rust).unwrap();
        let theirs: Vec<(String, u64)> = report
            .functions
            .into_iter()
            .map(|f| (f.name, f.cognitive))
            .collect();
        assert_eq!(pairs(source), theirs);
        assert_eq!(theirs[0], named("f", 1));
    }

    #[test]
    fn a_fn_in_a_branch_or_a_closure_counts_toward_its_function() {
        let inner = "fn inner(x: u8) { if x > 1 { if x > 2 { stop(); } } }";
        let branch = format!("fn outer(a: bool) {{ if a {{ {inner} inner(1); }} }}");
        // 1 for the `if`, then 3 + 4 two levels down: the branch and the inner function.
        assert_eq!(pairs(&branch), [named("outer", 8)]);
        assert_eq!(arborist_total(&branch), 1, "arborist still drops it");
        let closure = format!("fn outer() {{ let f = || {{ {inner} inner(1); }}; f(); }}");
        assert_eq!(pairs(&closure), [named("outer", 7)]);
        assert_eq!(arborist_total(&closure), 0, "arborist still drops it");
    }

    #[test]
    fn a_closure_in_a_static_is_scored_under_its_name() {
        let source = "static TABLE: LazyLock<u8> = LazyLock::new(|| { if a() { if b() { 1 } else { 2 } } else { 3 } });\n\
                      const PICK: fn(bool) -> u8 = |a| if a { 1 } else { 2 };";
        assert_eq!(pairs(source), [named("TABLE", 5), named("PICK", 2)]);
        assert_eq!(arborist_total(source), 0, "arborist still drops them");
    }

    #[test]
    fn code_outside_every_function_is_the_module() {
        let source = "const MAX: u8 = if cfg!(test) { 1 } else { 2 };\nfn f() {}";
        assert_eq!(pairs(source), [named("<module>", 2), named("f", 0)]);
    }

    /// Valid Rust this grammar cannot parse, named in docs/ratchets.md. When a grammar upgrade makes
    /// this fail, delete it and the note there.
    #[test]
    fn known_grammar_gaps() {
        assert!(scores("fn f(raw: u8) { g(&raw); }").is_err());
        assert!(scores("fn f(id: u8) { g(&id); }").is_ok());
    }

    /// The documented limit. If this fails, macro bodies are parsed now: update docs/ratchets.md.
    #[test]
    fn macro_bodies_are_not_measured() {
        let source = "async fn f() { tokio::select! { x = g() => { if x { if y { h(); } } } } }";
        assert_eq!(pairs(source), [named("f", 0)]);
    }

    /// The guard is needed: arborist alone accepts the same text without a word.
    #[test]
    fn a_syntax_error_is_refused_not_scored() {
        let broken = "fn ok() {}\nfn f( { if a { if b { } }\n";
        assert!(arborist::analyze_source(broken, arborist::Language::Rust).is_ok());
        let err = scores(broken).unwrap_err().to_string();
        assert!(err.contains("syntax error at line"), "{err}");
    }
}
