//! Who reads and writes the tables of comments. Rust cannot hold anybody to the one statement that lets a reader
//! at them, nor to naming a thread by its page, so this reads the sources.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result};

use crate::doors::sources;

/// How a statement names one of the two tables.
const TABLES: [&str; 6] = [
    "comment_threads",
    "FROM comments",
    "JOIN comments",
    "UPDATE comments",
    "INTO comments",
    "\"comments\"",
];

/// `read.rs` has the one piece of SQL that says which threads somebody reads, and whoever shows a thread or a
/// comment to anybody takes it from there. The others here read for nobody: they write under the lock of the
/// workspace after `live_page`, look through everything for `zettel verify`, or remove a workspace.
#[test]
fn the_tables_of_comments_are_named_in_these_files_alone() -> Result<()> {
    let mut found = BTreeSet::new();
    for (name, code) in sources()? {
        if TABLES.iter().any(|table| code.contains(table)) {
            found.insert(name);
        }
    }
    let listed = [
        "comments/inspect.rs",
        "comments/read.rs",
        "comments/write.rs",
        "removal.rs",
    ];
    assert_eq!(found, listed.map(str::to_owned).into());
    Ok(())
}

/// A thread is of its page and a comment of its thread. Every statement that changes or deletes one says so
/// itself, in the words that the lookups before it and the reads use, and does not rely on those lookups.
#[test]
fn what_changes_a_thread_or_a_comment_names_it_by_its_page() -> Result<()> {
    let sources = sources()?;
    let (_, code) = sources
        .iter()
        .find(|(name, _)| name == "comments/write.rs")
        .context("no such file")?;
    let mut statements = 0;
    for begin in ["UPDATE comment", "DELETE FROM comment"] {
        for (at, _) in code.match_indices(begin) {
            let statement = &code[at..];
            let end = statement
                .find(".bind(")
                .context("a statement without a value")?;
            let statement = &statement[..end];
            let is_tied = ["this_thread!(", "said_in!("]
                .iter()
                .any(|tie| statement.contains(tie));
            assert!(is_tied, "{statement}");
            statements += 1;
        }
    }
    assert_eq!(statements, 4, "each of them was looked at");
    Ok(())
}
