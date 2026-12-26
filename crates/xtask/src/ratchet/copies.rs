//! Things that have to be written down twice, held together by a test. Pinned versions have a gate
//! of their own, `ratchet pins`.

use std::collections::BTreeSet;
use std::path::PathBuf;

use super::{complexity, lines};
use crate::repo;

fn root() -> PathBuf {
    repo::root().unwrap_or_else(|e| panic!("{e:#}"))
}

fn read(path: &str) -> String {
    repo::read(&root(), path).unwrap_or_else(|e| panic!("{e:#}"))
}

/// The cells of the table row that starts with `label`.
fn row<'a>(table: &'a str, label: &str) -> Vec<&'a str> {
    table
        .lines()
        .filter_map(|line| line.strip_prefix('|')?.strip_suffix('|'))
        .map(|line| line.split('|').map(str::trim).collect::<Vec<_>>())
        .find(|cells| cells.first() == Some(&label))
        .unwrap_or_else(|| panic!("docs/ratchets.md has no table row {label:?}"))
}

/// The table is the only place outside the code that states the caps.
#[test]
fn the_documented_caps_are_the_enforced_ones() {
    let docs = read("docs/ratchets.md");
    let [rust, web] = lines::CAPS.map(|cap| cap.to_string());
    let [rust_function, script_function, rust_file, script_file] =
        complexity::CAPS.map(|cap| cap.to_string());
    for cells in [
        ["Cap", "Rust", "TypeScript, JavaScript", "CSS"],
        ["lines per file", &rust, &web, &web],
        [
            "cognitive complexity per function",
            &rust_function,
            &script_function,
            "—",
        ],
        [
            "cognitive complexity per file, as a **sum**",
            &rust_file,
            &script_file,
            "—",
        ],
    ] {
        assert_eq!(row(&docs, cells[0]), cells);
    }
}

/// Git's ignore syntax as lefthook writes it: a folder is `dir/**`, and nothing starts with `/`.
fn ignored(text: &str) -> BTreeSet<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| line.trim_start_matches('/'))
        .map(|line| match line.strip_suffix('/') {
            Some(folder) => format!("{folder}/**"),
            None => line.to_owned(),
        })
        .collect()
}

/// The hook hands oxfmt a list of files, and oxfmt fails when it ignores all of them. What git
/// ignores is never staged, so the hook need not name it.
#[test]
fn the_commit_hook_leaves_out_what_the_formatter_ignores() {
    let hooks: toml::Table =
        toml::from_str(&read(".lefthook.toml")).unwrap_or_else(|e| panic!("{e}"));
    let left_out: BTreeSet<String> = hooks["pre-commit"]["commands"]["format-oxfmt"]["exclude"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|glob| glob.as_str().map(str::to_owned))
        .collect();
    let by_git = ignored(&read(".gitignore"));
    let by_oxfmt = ignored(&read(".prettierignore"));
    assert!(!left_out.is_empty());
    assert_eq!(left_out, &by_oxfmt - &by_git);
}
