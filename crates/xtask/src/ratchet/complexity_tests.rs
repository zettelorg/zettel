use super::*;
use crate::ratchet::frozen::{self, Frozen};

fn file(path: &str, functions: &[(&str, u64)]) -> FileMetrics {
    FileMetrics {
        path: path.to_owned(),
        functions: functions
            .iter()
            .map(|(n, s)| ((*n).to_owned(), *s))
            .collect(),
    }
}

/// Evaluates `files` with `gate`'s caps and a scan floor of one.
fn check(gate: &Gate, files: Vec<FileMetrics>) -> Report {
    let gate = Gate {
        min_scanned: 1,
        ..*gate
    };
    let scan = Scan {
        files,
        unparsed: Vec::new(),
    };
    let mut report = Report::new("ratchet complexity", "");
    evaluate(&scan, &gate, &mut report);
    report
}

#[test]
fn exception_reasons_are_substantive() {
    for limit in [RUST.function, RUST.file, SCRIPT.function, SCRIPT.file] {
        assert!(frozen::unjustified(limit.exceptions).is_empty());
    }
}

#[test]
fn governed_cases() {
    let cases: &[(&str, Option<Lang>)] = &[
        ("crates/api/src/lib.rs", Some(Lang::Rust)),
        ("crates/server/src/routes/health.rs", Some(Lang::Rust)),
        ("crates/server/tests/it.rs", None),
        ("crates/server/build.rs", None),
        ("crates/api/src/notes.md", None),
        ("other/crates/x/src/lib.rs", None),
        ("web/src/main.tsx", Some(Lang::Script)),
        ("web/vite.config.ts", Some(Lang::Script)),
        ("web/eslint.config.js", Some(Lang::Script)),
        ("web/src/api/generated/Item.ts", None),
        ("web/src/index.css", None),
        ("scripts/tool.ts", Some(Lang::Script)),
    ];
    for (path, want) in cases {
        assert_eq!(governed(path), *want, "{path}");
    }
}

#[test]
fn duplicate_names_get_ordinals() {
    let keys = function_keys(&file("a.rs", &[("new", 1), ("run", 2), ("new", 3)]));
    let names: Vec<&str> = keys.iter().map(|m| m.key.as_str()).collect();
    assert_eq!(names, vec!["a.rs::new#1", "a.rs::run", "a.rs::new#2"]);
}

#[test]
fn each_language_has_its_own_caps() {
    let sum = |total: u64| {
        let functions = (0..total / 10).map(|i| (format!("f{i}"), 10)).collect();
        vec![FileMetrics {
            path: "big".to_owned(),
            functions,
        }]
    };
    for gate in [&RUST, &SCRIPT] {
        let (cap, file_cap) = (gate.function.cap, gate.file.cap);
        assert!(check(gate, vec![file("a", &[("f", cap)])]).ok());
        let text = check(gate, vec![file("a", &[("f", cap + 1)])]).render_failure();
        assert!(
            text.contains(&format!("{} cognitive  a::f", cap + 1)),
            "{text}"
        );
        assert!(text.contains(gate.label), "{text}");

        assert!(check(gate, sum(file_cap)).ok());
        let text = check(gate, sum(file_cap + 10)).render_failure();
        assert!(text.contains("sibling module"), "{text}");
    }
}

#[test]
fn frozen_function_semantics() {
    let frozen = |key, value| Frozen {
        key,
        value,
        reason: "a sufficiently long justification",
    };
    let exceptions = [
        frozen("a.rs::exact", 30),
        frozen("a.rs::improved", 40),
        frozen("a.rs::deleted", 40),
    ];
    let gate = Gate {
        function: Limit {
            exceptions: &exceptions,
            ..RUST.function
        },
        ..RUST
    };
    let report = check(
        &gate,
        vec![file("a.rs", &[("exact", 30), ("improved", 35)])],
    );
    let text = report.render_failure();
    assert_eq!(report.problem_count(), 2, "{text}");
    assert!(text.contains("(slack)"));
    assert!(text.contains("(unknown)"));
}

/// A broken file fails the gate in both languages, though the rest of the scan is clean.
#[test]
fn a_file_with_a_syntax_error_fails_the_gate() {
    let mut found = Found::default();
    found.add(Lang::Rust, "ok.rs".into(), "fn f() {}");
    found.add(Lang::Rust, "bad.rs".into(), "fn f() {} fn g( {");
    found.add(Lang::Script, "ok.tsx".into(), "const A = () => <p>hi</p>;");
    found.add(
        Lang::Script,
        "bad.tsx".into(),
        "const A = () => <p>hi</div;",
    );
    for (scan, gate, bad) in [
        (&found.rust, RUST, "bad.rs: syntax error at line 1"),
        (&found.script, SCRIPT, "bad.tsx: syntax error at line 1"),
    ] {
        let gate = Gate {
            min_scanned: 1,
            ..gate
        };
        let mut report = Report::new("ratchet complexity", "");
        evaluate(scan, &gate, &mut report);
        let text = report.render_failure();
        assert_eq!(report.problem_count(), 1, "{text}");
        assert!(text.contains(bad), "{text}");
    }
}

#[test]
fn a_script_that_leaves_the_rules_for_web_is_reported() {
    let mut found = Found::default();
    found.add(Lang::Script, "web/src/a.jsx".into(), "export {};");
    found.add(
        Lang::Script,
        "web/src/b.ts".into(),
        "import '../../shared/c';",
    );
    assert_eq!(found.script_escapes.len(), 2, "{:?}", found.script_escapes);
    let mut report = Report::new("ratchet complexity", "");
    report.push(script_seams::section(found.script_escapes));
    assert!(!report.ok());
}

/// Losing all of one language fails even while the other is scanned in full.
#[test]
fn an_empty_scan_of_one_language_fails() {
    for gate in [RUST, SCRIPT] {
        let mut report = Report::new("ratchet complexity", "");
        evaluate(&Scan::default(), &gate, &mut report);
        let text = report.render_failure();
        assert!(text.contains("expected at least"), "{text}");
        assert!(text.contains(gate.label), "{text}");
    }
}
