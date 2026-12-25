use super::*;

fn measure(path: &str, source: &str) -> Result<Scores> {
    Ok(scores(path, source, &parse_script(path, source)?))
}

fn tsx(source: &str) -> Scores {
    measure("a.tsx", source).unwrap_or_else(|e| panic!("{e:#}\n{source}"))
}

fn pairs(scores: &[(String, u64)]) -> Vec<(&str, u64)> {
    scores.iter().map(|(n, s)| (n.as_str(), *s)).collect()
}

/// Why this module exists. If one of these fails after an arborist upgrade, simplify the module.
#[test]
fn arborist_alone_misses_react_code() {
    let count = |source| {
        arborist::analyze_source(source, arborist::Language::TypeScript)
            .unwrap()
            .file_cognitive
    };
    assert_eq!(count("const f = (a: boolean) => { if (a) { g(); } };"), 0);
    let nested = "function F() { useEffect(() => { function g() { if (a) { b(); } } }); }";
    assert_eq!(count(nested), 0);
    assert!(parse("const a = <p>hi</p>;", &TypeScriptProfile.parser_language()).is_err());
}

#[test]
fn arrows_score_like_declarations() {
    let body = "{ if (a) { for (const x of a) { g(x); } } }";
    let source = format!(
        "function one(a) {body}\nconst two = (a) => {body};\nexport const three = function (a) {body};\n\
         class C {{ four(a) {body} five = (a) => {body}; }}\nconst o = {{ six: (a) => {body}, seven(a) {body} }};"
    );
    let want = ["one", "two", "three", "four", "five", "six", "seven"].map(|n| (n, 3));
    assert_eq!(pairs(&tsx(&source)), want);
}

#[test]
fn an_expression_bodied_arrow_is_scored() {
    assert_eq!(pairs(&tsx("const f = (a, b) => a && b;")), [("f", 1)]);
    assert_eq!(pairs(&tsx("const f = (a) => (a ? 1 : 2);")), [("f", 1)]);
}

#[test]
fn wrapped_components_take_the_variable_name() {
    let source = "export const Row = memo(forwardRef((p, ref) => { if (p.a) { return null; } return <i ref={ref} />; }));";
    assert_eq!(pairs(&tsx(source)), [("Row", 1)]);
}

#[test]
fn hooks_and_nested_callbacks_count_toward_the_component() {
    let source = "
        export function List({ items }: Props) {
          useEffect(() => {
            if (items) { track(); }                          // 1 + 1
          }, [items]);
          const onClick = useCallback(() => {
            items.forEach((item) => { if (item) { go(); } }); // 1 + 2
          }, [items]);
          function onKey(e: Event) { if (e) { go(); } }      // 1 + 1
          return <button onClick={onClick} onKeyDown={onKey} />;
        }";
    assert_eq!(pairs(&tsx(source)), [("List", 7)]);
}

#[test]
fn jsx_conditionals_are_scored_and_nesting_costs_more() {
    let flat = "const A = ({ a }) => <p>{a ? <b /> : null}</p>;";
    assert_eq!(pairs(&tsx(flat)), [("A", 1)]);
    let and = "const A = ({ a }) => <p>{a && <b />}</p>;";
    assert_eq!(pairs(&tsx(and)), [("A", 1)]);
    let nested = "const A = ({ a, b }) => <p>{a ? <i>{b ? <b /> : null}</i> : null}</p>;";
    assert_eq!(pairs(&tsx(nested)), [("A", 3)]);
    let mapped = "const A = ({ a }) => <ul>{a.map((x) => (x ? <li /> : null))}</ul>;";
    assert_eq!(pairs(&tsx(mapped)), [("A", 2)]);
}

#[test]
fn a_component_past_the_cap_scores_past_the_cap() {
    let source = "
        export const Panel = ({ q }) => {
          if (q.isPending) { return <p>loading</p>; }
          if (q.isError) { return <p>failed</p>; }
          return <ul>{q.data.map((row) => row.ok ? (
            <li>{row.a ? <b>{row.b ? <i /> : null}</b> : row.c ? <u /> : null}{row.d && <s />}</li>
          ) : null)}</ul>;
        };";
    // Two guards, 2 + 3 + 4 + 4 for the ternaries inside the `.map` callback, 1 for the `&&`.
    assert_eq!(pairs(&tsx(source)), [("Panel", 16)]);
}

#[test]
fn describe_groups_and_its_tests_are_measured_alone() {
    let source = r#"
        describe("rows", () => {
          for (const n of [1, 2]) { it(`adds ${n}`, () => { if (n) { go(); } }); }
          it("removes", async () => { if (a) { go(); } });
          describe("nested", () => { it("sorts", () => {}); });
          describe.each([1])("each %i", () => { it("runs", () => {}); });
        });"#;
    assert_eq!(
        pairs(&measure("src/rows.test.tsx", source).unwrap()),
        [
            // The loop, plus the level it adds to the test inside it.
            (r#"describe("rows")"#, 2),
            ("it(`adds ${n}`)", 1),
            (r#"it("removes")"#, 1),
            (r#"it("sorts")"#, 0),
            (r#"it("runs")"#, 0),
        ]
    );
}

/// Production code gets no such split: not for its own `describe`, and in no file for a name that
/// only starts like it.
#[test]
fn nothing_else_splits_into_its_inner_functions() {
    let body =
        "() => { const a = () => { if (x) { go(); } }; const b = () => { if (x) { go(); } }; }";
    for (path, source) in [
        ("src/a.ts", format!("describe({body});")),
        ("src/test.ts", format!("describe({body});")),
        ("src/a.test.ts", format!("describeRow({body});")),
        (
            "src/a.test.ts",
            format!("export const describeRow = memo({body});"),
        ),
        ("src/a.test.ts", format!("rows.describe({body});")),
    ] {
        let found = measure(path, &source).unwrap();
        assert_eq!(found.len(), 1, "{path}: {source}: {found:?}");
        assert_eq!(found[0].1, 4, "{path}: {source}: {found:?}");
    }
}

#[test]
fn top_level_code_is_scored_as_the_module() {
    let source =
        "const root = document.body;\nif (!root) { throw new Error('x'); }\nconst f = () => 1;";
    assert_eq!(pairs(&tsx(source)), [("<module>", 1), ("f", 0)]);
}

#[test]
fn modern_syntax_parses() {
    let ts = "import { type A, b } from './a';\n\
              import data from './a.json' with { type: 'json' };\n\
              const m = { a: 1 } as const satisfies Record<string, number>;\n\
              const id = <const T,>(x: T): T => x;\n\
              abstract class C { declare readonly x: number; #y = 1; accessor z = 2; static { b(); } }\n\
              function check(x: unknown): asserts x is string {}\n\
              type I<T> = T extends [infer U extends string, ...rest: number[]] ? `a${U}` : never;\n\
              const files = import.meta.glob('./*.ts');\nusing u = b();\nexport default m;";
    for path in ["a.ts", "a.mts", "a.tsx"] {
        measure(path, ts).unwrap_or_else(|e| panic!("{path}: {e}"));
    }
    // A cast that only the plain grammar accepts.
    assert!(measure("a.ts", "const x = <number>y;").is_ok());
}

/// Valid TypeScript this grammar cannot parse, named in docs/ratchets.md. When a grammar upgrade
/// makes this fail, delete it and the note there.
#[test]
fn known_grammar_gaps() {
    for source in ["export type * from './b';", "type T<in out A> = A;"] {
        assert!(measure("a.ts", source).is_err(), "{source}");
    }
}

#[test]
fn a_syntax_error_is_refused_not_scored() {
    for (path, source) in [
        ("a.ts", "const ok = 1;\nfunction f( { if (a) { } }"),
        (
            "a.tsx",
            "const ok = 1;\nconst A = () => <p>{a ? <b /> : }</p>;",
        ),
        ("a.js", "const ok = 1;\nconst f = () => { if (a { g(); } };"),
    ] {
        let err = measure(path, source).unwrap_err().to_string();
        assert!(err.contains("syntax error at line 2"), "{path}: {err}");
    }
}
