use super::*;

const SLEEP: &str = concat!("tokio::time::sle", "ep(MOMENT).await;");
const TIMER: &str = concat!("set", "Timeout(");

fn found(files: &[(&str, &str)]) -> Found {
    let mut found = Found::default();
    for (path, content) in files {
        found.add(path, content);
    }
    found
}

const REASON: &str = "the pace of somebody who types is what is tested";

fn entry(key: &'static str, value: u64) -> Frozen {
    Frozen {
        key,
        value,
        reason: REASON,
    }
}

#[test]
fn the_lists_say_why() {
    assert!(unjustified(ALLOWED).is_empty());
    assert!(unjustified(OWED).is_empty());
    assert!(misplaced(ALLOWED).is_empty());
    assert!(misplaced(OWED).is_empty());
}

#[test]
fn test_code_is_what_never_ships() {
    for (path, is_test) in [
        ("crates/db/tests/db/once.rs", true),
        ("crates/db/src/write_tests.rs", true),
        ("crates/server/src/collab/tests/rooms.rs", true),
        ("crates/server/src/events/socket_tests/ends.rs", true),
        ("crates/server/src/search/testing.rs", true),
        ("crates/e2e/src/wire.rs", true),
        ("crates/fetch-mock/src/lib.rs", true),
        ("crates/db/src/write/commit.rs", false),
        ("crates/server/src/attests.rs", false),
        ("web/e2e/support/app.ts", true),
        ("web/src/features/tags/page-tags.test.tsx", true),
        ("web/src/test/rest.ts", true),
        ("web/src/editor/session/testing/fake-server.ts", true),
        ("web/src/features/page/testing.tsx", true),
        ("web/src/features/tree/view-testing.ts", true),
        ("web/src/features/tree/testing-ground.ts", false),
        ("web/src/features/tags/page-tags.tsx", false),
        ("web/src/api/generated/Info.test.ts", false),
        ("docs/testing.md", false),
    ] {
        assert_eq!(is_test_path(path), is_test, "{path}");
    }
}

#[test]
fn a_sleep_counts_in_a_test_and_not_in_what_ships() {
    let source = format!("fn wait() {{\n    {SLEEP}\n}}\n");
    assert_eq!(rust_waits("crates/db/src/write/commit.rs", &source), 0);
    assert_eq!(rust_waits("crates/db/src/write_tests.rs", &source), 1);
    let with_tests =
        format!("{source}\n#[cfg(test)]\nmod tests {{\n    {SLEEP}\n    // {SLEEP}\n}}\n");
    assert_eq!(rust_waits("crates/db/src/write/commit.rs", &with_tests), 1);
    // A test module in a file of its own is declared, and what follows it ships.
    let declared = format!("#[cfg(test)]\nmod tests;\n\n{source}");
    assert_eq!(rust_waits("crates/db/src/write/commit.rs", &declared), 0);
    let in_postgres = concat!(
        "    \"SELECT pg_sle",
        "ep(2)\";\n    sle",
        "ep_until(at).await;\n"
    );
    assert_eq!(rust_waits("crates/db/tests/db/once.rs", in_postgres), 2);
}

#[test]
fn a_timer_that_a_promise_waits_for_counts_unless_it_is_for_no_time() {
    let cases: Vec<(String, u64)> = vec![
        (
            format!("await new Promise((resolve) => {TIMER}resolve, 20));"),
            1,
        ),
        (
            format!("await new Promise((resolve) => {TIMER}resolve, 0));"),
            0,
        ),
        (format!("{TIMER}() => resolve(performance.now()));"), 0),
        (
            format!("await new Promise((resolve) => {TIMER}resolve, wait(1, 2)));"),
            1,
        ),
        (
            format!("const rest = () => new Promise<void>((resolve) => {TIMER}resolve, 5));"),
            1,
        ),
        (
            format!("return new Promise((resolve) => {{\n  {TIMER}resolve, ms);\n}});"),
            1,
        ),
        (
            format!(
                "return new Promise((resolve) => {{\n  {TIMER}() => {{\n    resolve();\n  }}, 20);\n}});"
            ),
            1,
        ),
        (format!("test.{TIMER}180_000);"), 0),
        (concat!("await page.waitFor", "Timeout(500);").to_owned(), 1),
        (format!("// {TIMER}resolve, 20)"), 0),
        (
            concat!(
                "new Promise((end) => set",
                "Interval(() => look(end), 50));"
            )
            .to_owned(),
            1,
        ),
        ("clearTimeout(timer);".to_owned(), 0),
    ];
    for (line, waits) in cases {
        assert_eq!(script_waits(&line), waits, "{line}");
    }
}

#[test]
fn a_timer_that_only_runs_something_later_is_nobodys_wait() {
    let cases = [
        format!("const timer = {TIMER}() => {{"),
        format!("{TIMER}run, wait(1, 2), given);"),
        concat!("set", "Interval(() => look(), 50);").to_owned(),
        // After a promise that is made already, on one line and on three.
        format!("const one = new Promise((resolve) => resolve(1));\n{TIMER}run, 20);"),
        format!("  await new Promise((resolve) => {{\n    resolve(1);\n  }});\n  {TIMER}run, 20);"),
    ];
    for lines in cases {
        assert_eq!(script_waits(&lines), 0, "{lines}");
    }
}

#[test]
fn a_pause_counts_where_it_is_called_for_some_time() {
    let cases = [
        (concat!("await pa", "use(20);"), 1),
        (
            concat!("const delivered = () => pa", "use(AFTER_MS + 50);"),
            1,
        ),
        (concat!("await pa", "use(0);"), 0),
        (concat!("pa", "use();"), 0),
        (concat!("video.pa", "use(now);"), 0),
        (
            concat!("export function pa", "use(ms: number): Promise<void> {"),
            0,
        ),
    ];
    for (line, waits) in cases {
        assert_eq!(script_waits(line), waits, "{line}");
    }
}

#[test]
fn a_new_wait_fails_and_says_what_to_use() {
    let files = found(&[("crates/db/tests/db/once.rs", SLEEP)]);
    let report = evaluate(&files, &[], &[], (1, 0));
    let text = report.render_failure();
    assert_eq!(report.problem_count(), 1, "{text}");
    assert!(text.contains("crates/db/tests/db/once.rs"), "{text}");
    assert!(text.contains("until_at_door"), "{text}");
}

#[test]
fn a_file_has_what_it_may_keep_and_what_it_owes_and_not_one_more() {
    let both = format!("{SLEEP}\n{SLEEP}\n");
    let path = "crates/db/tests/db/once.rs";
    let files = found(&[(path, &both)]);
    let lists = (vec![entry(path, 1)], vec![entry(path, 1)]);
    assert!(evaluate(&files, &lists.0, &lists.1, (1, 0)).ok());
    // One more is a regression, and one fewer has to be written down.
    let more = found(&[(path, &format!("{both}{SLEEP}\n"))]);
    assert!(!evaluate(&more, &lists.0, &lists.1, (1, 0)).ok());
    let fewer = found(&[(path, SLEEP)]);
    let report = evaluate(&fewer, &lists.0, &lists.1, (1, 0));
    assert!(report.render_failure().contains("slack"));
}

#[test]
fn an_entry_twice_or_for_nothing_fails() {
    let path = "crates/db/tests/db/once.rs";
    let files = found(&[(path, SLEEP)]);
    let twice = [entry(path, 1), entry(path, 1)];
    assert!(!evaluate(&files, &twice, &[], (1, 0)).ok());
    let none = [entry(path, 0)];
    assert!(!evaluate(&files, &[], &none, (1, 0)).ok());
}

#[test]
fn too_few_files_fail() {
    let files = found(&[("crates/db/tests/db/once.rs", "")]);
    assert!(!evaluate(&files, &[], &[], (2, 0)).ok());
    assert!(!evaluate(&files, &[], &[], (1, 1)).ok());
}
