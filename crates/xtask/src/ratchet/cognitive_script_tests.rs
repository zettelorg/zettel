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
fn functions_in_a_component_are_measured_apart() {
    let source = "
        export function List({ items }: Props) {
          useEffect(() => {
            if (items) { track(); }                          // 1
          }, [items]);
          const onClick = useCallback(() => {
            items.forEach((item) => { if (item) { go(); } }); // 1 + 1
          }, [items]);
          function onKey(e: Event) { if (e) { go(); } }      // 1
          if (!items) { return null; }                       // 1
          return <button onClick={onClick} onKeyDown={onKey} />;
        }";
    assert_eq!(
        pairs(&tsx(source)),
        [
            ("List", 1),
            ("List.useEffect()", 1),
            ("List.onClick", 2),
            ("List.onKey", 1),
        ]
    );
}

/// The reason for the rule: every function here is easy, and together they pass 15.
#[test]
fn an_ordinary_component_with_mutations_is_under_the_cap() {
    let callback = "(e) => { if (e instanceof ApiError) { show(e); } else { retry(); } }";
    let mutation =
        format!("useMutation({{ mutationFn: save, onSuccess: {callback}, onError: {callback} }})");
    let body = format!(
        "const [open, setOpen] = useState(false);
         const add = {mutation};
         const rename = {mutation};
         const remove = {mutation};
         return open ? <Form onSubmit={{{callback}}} /> : <Rows />;"
    );
    let component = tsx(&format!("export const Editor = () => {{ {body} }};"));
    assert_eq!(component.len(), 8, "{component:?}");
    assert_eq!(pairs(&component)[0], ("Editor", 1));
    assert!(
        component.iter().all(|(_, score)| *score <= 2),
        "{component:?}"
    );
    let hook = tsx(&format!("export function useEditor() {{ {body} }}"));
    assert_eq!(hook.len(), 8, "{hook:?}");
    // The same code under any other name is one function.
    let plain = tsx(&format!("export function editor() {{ {body} }}"));
    assert_eq!(plain.len(), 1, "{plain:?}");
    assert!(plain[0].1 > 15, "{plain:?}");
}

/// A handler is capped like any function, and the closures in it count toward it.
#[test]
fn a_complex_handler_is_not_hidden_in_a_component() {
    let source = "
        const Panel = () => {
          const save = () => {
            const useInner = () => { if (a) { if (b) { if (c) { go(); } } } };
            const Other = () => { if (a) { if (b) { if (c) { go(); } } } return <i />; };
          };
          return <button onClick={save} />;
        };";
    assert_eq!(pairs(&tsx(source)), [("Panel", 0), ("Panel.save", 18)]);
}

/// The component's own score does not depend on where its callbacks stand, and nothing counts twice.
#[test]
fn an_own_score_leaves_out_inner_functions_wherever_they_are() {
    let source = "
        function Rows({ a, b }) {
          if (a) { b.forEach((x) => { if (x) { go(); } }); }
          return a ? <ul onClick={() => a && go()}>{b.map((x) => (x ? <li /> : null))}</ul> : null;
        }";
    let found = tsx(source);
    let scores: Vec<u64> = found.iter().map(|(_, score)| *score).collect();
    assert_eq!(scores, [2, 1, 1, 1], "{found:?}");
}

#[test]
fn only_components_and_hooks_are_split() {
    let body = "const a = () => { if (x) { go(); } }; const b = () => { if (x) { go(); } };";
    for source in [
        // No JSX.
        format!("function Parse() {{ {body} }}"),
        // Not PascalCase.
        format!("function parse() {{ {body} return <i />; }}"),
        // Not hook names.
        format!("function user() {{ {body} }}"),
        format!("function use() {{ {body} }}"),
        // Not declared under the name.
        format!("const o = {{ useThing() {{ {body} }} }};"),
        format!("const o = {{ useThing: () => {{ {body} }} }};"),
        format!("class C {{ Render() {{ {body} return <i />; }} }}"),
        format!("const Rows = compute(() => {{ {body} return <i />; }});"),
        format!("useThing(() => {{ {body} }});"),
    ] {
        let found = tsx(&source);
        assert_eq!(found.len(), 1, "{source}: {found:?}");
        assert_eq!(found[0].1, 4, "{source}: {found:?}");
    }
    for source in [
        format!("function useThing() {{ {body} }}"),
        format!("const Row = () => {{ {body} return <i />; }};"),
        format!(
            "const Row = memo(React.forwardRef<A, B>((p, ref) => {{ {body} return <i />; }}));"
        ),
        format!("export default memo(function Row() {{ {body} return <i />; }});"),
    ] {
        let found = tsx(&source);
        assert_eq!(found.len(), 3, "{source}: {found:?}");
        assert!(found.iter().map(|(_, s)| s).eq(&[0, 1, 1]), "{found:?}");
    }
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
    assert_eq!(pairs(&tsx(mapped)), [("A", 0), ("A.a.map()", 1)]);
}

#[test]
fn nested_conditionals_add_up_in_the_callback_that_holds_them() {
    let source = "
        export const Panel = ({ q }) => {
          if (q.isPending) { return <p>loading</p>; }
          if (q.isError) { return <p>failed</p>; }
          return <ul>{q.data.map((row) => row.ok ? (
            <li>{row.a ? <b>{row.b ? <i /> : null}</b> : row.c ? <u /> : null}{row.d && <s />}</li>
          ) : null)}</ul>;
        };";
    // Two guards; then 1 + 2 + 3 + 3 for the ternaries in the `.map` callback and 1 for the `&&`.
    let want = [("Panel", 2), ("Panel.q.data.map()", 10)];
    assert_eq!(pairs(&tsx(source)), want);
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
            (r#"describe("rows")"#, 1),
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
