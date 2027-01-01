//! Who reads and writes the tables of comments. Rust cannot hold anybody to the one statement that lets a reader
//! at them, nor to naming a thread by its page, so this reads the sources.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result};

use crate::doors::{sources, sources_of_all};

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
/// workspace after `live_page` (`write.rs`, and `gone.rs` for what goes), write threads together with the new page of an
/// import that they are about (`imported.rs`), make a thread about words be there
/// with its mark or take it away without one (`place.rs`), say which threads stand on words of their page
/// (`standing.rs`), look through everything for `zettel verify`, leave what is told of a thread that is not
/// there out of an inbox that is thinned (`inbox/`), have Postgres count the rows after an import (`imports/pages.rs`),
/// give the index of search what is there (`search/feed.rs`), and the model that reads for it (`meaning/read.rs`), or
/// remove a workspace.
#[test]
fn the_tables_of_comments_are_named_in_these_files_alone() -> Result<()> {
    let mut found = BTreeSet::new();
    for (name, code) in sources()? {
        if TABLES.iter().any(|table| code.contains(table)) {
            found.insert(name);
        }
    }
    let listed = [
        "comments/gone.rs",
        "comments/imported.rs",
        "comments/inspect.rs",
        "comments/place.rs",
        "comments/read.rs",
        "comments/standing.rs",
        "comments/write.rs",
        "imports/pages.rs",
        "inbox/notify.rs",
        "meaning/read.rs",
        "removal.rs",
        "search/feed.rs",
    ];
    assert_eq!(found, listed.map(str::to_owned).into());
    Ok(())
}

/// A thread is of its page and a comment of its thread. Every statement that changes or deletes one says so
/// itself, in the words that the lookups before it and the reads use, and does not rely on those lookups.
#[test]
fn what_changes_a_thread_or_a_comment_names_it_by_its_page() -> Result<()> {
    let sources = sources()?;
    // A thread that is there is named as one that is, and one that is not as one that is not: so nothing that
    // changes threads which people read can touch the half of a change that is being made, and the other way.
    let files = [
        ("comments/write.rs", &["this_thread!(", "said_in!("][..], 2),
        ("comments/gone.rs", &["this_thread!(", "said_in!("][..], 2),
        (
            "comments/place.rs",
            &["unplaced_thread!(", "not_there!("][..],
            3,
        ),
        ("comments/standing.rs", &["there!("][..], 1),
    ];
    for (file, ties, expected) in files {
        let (_, code) = sources
            .iter()
            .find(|(name, _)| name == file)
            .context("no such file")?;
        let mut statements = 0;
        for begin in [
            "UPDATE comment_threads",
            "UPDATE comments",
            "DELETE FROM comment_threads",
            "DELETE FROM comments",
        ] {
            for (at, _) in code.match_indices(begin) {
                let statement = &code[at..];
                let end = statement
                    .find(".bind(")
                    .context("a statement without a value")?;
                let statement = &statement[..end];
                assert!(
                    ties.iter().any(|tie| statement.contains(tie)),
                    "{statement}"
                );
                statements += 1;
            }
        }
        assert_eq!(statements, expected, "each of them in {file} was looked at");
    }
    Ok(())
}

/// **Within a thread a later comment has the greater id.** One function writes a comment into a thread that is there, and
/// makes its id after the newest of the thread, which it reads under the lock. Another writes whole threads with the new
/// page of an import, and makes each id after the one before it. Nobody else here makes the id of a comment.
#[test]
fn two_functions_write_comments_and_make_their_ids() -> Result<()> {
    let (mut writers, mut makers) = (Vec::new(), Vec::new());
    for (name, code) in sources()? {
        assert!(!code.contains("CommentId::generate"), "{name}");
        writers.extend(std::iter::repeat_n(
            name.clone(),
            code.matches("INTO comments").count(),
        ));
        makers.extend(std::iter::repeat_n(
            name,
            code.matches("CommentId::after(").count(),
        ));
    }
    for mut found in [writers, makers] {
        found.sort_unstable();
        assert_eq!(found, ["comments/imported.rs", "comments/write.rs"]);
    }
    Ok(())
}

/// **A server has the clock of its machine.** `Db::with_clock` is for a test that needs a clock which is
/// wrong, and what a handle with such a clock writes is in an order all the same. No source of any crate names
/// it but the one that declares it, and none makes a `Clock`: only the tests beside the sources do.
#[test]
fn only_a_test_gives_a_server_another_clock() -> Result<()> {
    let mut named = Vec::new();
    for (name, code) in sources_of_all()? {
        assert!(!code.contains("Clock::new("), "{name}");
        named.extend(std::iter::repeat_n(
            name,
            code.matches("with_clock").count(),
        ));
    }
    assert_eq!(named, ["db/src/lib.rs"]);
    Ok(())
}
