//! Who reads and writes the table of notifications. Rust cannot hold anybody to the one statement that
//! shows a person their inbox, nor to the one that makes a notification, so this reads the sources.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result};

use crate::doors::sources;

/// How a statement names the table.
const TABLE: [&str; 5] = [
    "FROM notifications",
    "JOIN notifications",
    "UPDATE notifications",
    "INTO notifications",
    "\"notifications\"",
];

fn source(name: &str) -> Result<String> {
    let sources = sources()?;
    let found = sources.into_iter().find(|(file, _)| file == name);
    Ok(found.context("no such file")?.1)
}

/// `read.rs` has `inbox_cte!`, the one piece of SQL by which a person gets at what they were told, and
/// `mark.rs` begins with it too. The others read for nobody: they write or delete under the lock of the
/// workspace (`retell.rs` changes what a row says after its comment was changed), thin, look through everything for `zettel verify`, or remove a workspace.
#[test]
fn the_table_of_notifications_is_named_in_these_files_alone() -> Result<()> {
    let mut found = BTreeSet::new();
    for (name, code) in sources()? {
        if TABLE.iter().any(|table| code.contains(table)) {
            found.insert(name);
        }
    }
    let listed = [
        "comments/inspect.rs",
        "inbox/forget.rs",
        "inbox/mark.rs",
        "inbox/notify.rs",
        "inbox/read.rs",
        "inbox/retell.rs",
        "inbox/thin.rs",
        "removal.rs",
    ];
    assert_eq!(found, listed.map(str::to_owned).into());
    Ok(())
}

/// One statement makes a notification, and `notify.rs` has it.
#[test]
fn one_statement_makes_a_notification() -> Result<()> {
    let mut makers = Vec::new();
    for (name, code) in sources()? {
        let made = code.matches("INTO notifications").count();
        makers.extend(std::iter::repeat_n(name, made));
    }
    assert_eq!(makers, ["inbox/notify.rs"]);
    Ok(())
}

/// Every statement that shows somebody their notifications, counts them or marks them goes through
/// `inbox_cte!`, and so through what lets a reader at a page and at its comments.
#[test]
fn whatever_reads_an_inbox_begins_with_the_one_statement() -> Result<()> {
    let read = source("inbox/read.rs")?;
    let (rule, statements) = read
        .split_once("pub(super) use inbox_cte;")
        .context("no rule")?;
    for piece in [
        "readable_cte!()",
        "readable_comments!(\"$5\")",
        "p.trashed_at IS NULL",
    ] {
        assert!(rule.contains(piece), "{piece}");
    }
    assert_eq!(rule.matches("notifications n").count(), 1);
    // After the rule, the table is not named again: the workspaces of a person come from their memberships.
    assert_eq!(statements.matches("FROM notifications").count(), 0);
    assert_eq!(statements.matches("JOIN notifications").count(), 0);
    assert_eq!(
        statements.matches("inbox_cte!()").count(),
        2,
        "the list and the count"
    );

    let mark = source("inbox/mark.rs")?;
    let updates = mark.matches("UPDATE notifications").count();
    assert!(updates > 0);
    assert_eq!(mark.matches("FROM notifications").count(), 0);
    assert_eq!(
        mark.matches("FROM inbox").count(),
        updates + 1,
        "each, and the look before one"
    );
    Ok(())
}
