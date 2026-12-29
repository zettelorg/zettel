//! Whether a thread is there is said by every statement about threads, comments and what people were told of
//! them. Rust cannot hold a string of SQL to that, so this reads the sources: all of them, as they are found.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result};

use crate::doors::sources;

const TABLES: [&str; 3] = ["comment_threads", "comments", "notifications"];

/// What a statement says about the thread that it is about (`comments/read.rs`).
const SAYS: [&str; 2] = ["there!(", "not_there!("];

/// The macros that are made of one of the two, each after those that it is made of. Whoever uses one has
/// said it.
const MADE_OF_ONE: [&str; 6] = [
    "this_thread",
    "unplaced_thread",
    "readable_threads",
    "readable_comments",
    "said_in",
    "inbox_cte",
];

/// The pieces of SQL that name one of the tables and say neither: the file, the function, constant or macro
/// that has them, how many they are there, and why.
const NEITHER: [(&str, &str, usize, &str); 16] = [
    (
        "comments/inspect.rs",
        "macro threads",
        1,
        "`zettel verify` looks through every row, and shows nothing to anybody",
    ),
    ("comments/inspect.rs", "macro comments", 1, "the same"),
    ("comments/inspect.rs", "macro told", 1, "the same"),
    ("comments/inspect.rs", "const THREADS", 1, "the same"),
    ("comments/inspect.rs", "const COMMENTS", 1, "the same"),
    ("comments/inspect.rs", "const TOLD", 1, "the same"),
    (
        "comments/place.rs",
        "fn place_thread_once",
        1,
        "the one INSERT of a thread that is not there, which says so in its own word",
    ),
    (
        "comments/read.rs",
        "macro threads_on_readable",
        1,
        "it is told which threads it means, and `readable_threads!`, the only one that asks, says `there!`",
    ),
    (
        "comments/read.rs",
        "macro threads_from",
        1,
        "it is given its threads, by `readable_threads!` or by `unplaced_thread!`, and reads their comments",
    ),
    (
        "comments/write.rs",
        "fn add",
        1,
        "the INSERT of a comment, into a thread that `thread_on` has found there or that is written with it",
    ),
    (
        "comments/write.rs",
        "fn create_thread_once",
        1,
        "the INSERT of a thread about a page, which is there from its first moment",
    ),
    (
        "inbox/forget.rs",
        "fn forget",
        2,
        "what was told of a thread or comment that is deleted, which its caller has found there",
    ),
    (
        "inbox/notify.rs",
        "const TELL",
        1,
        "the INSERT of a notification: `Thinning` says whether its thread is there",
    ),
    (
        "inbox/retell.rs",
        "const RETELL",
        1,
        "what was told of a comment that is changed, which its caller has found in a thread that is there",
    ),
    (
        "inbox/thin.rs",
        "const TOO_OLD",
        1,
        "by age alone: nothing is on its way to be there for that long",
    ),
    (
        "removal.rs",
        "const OF_PAGES",
        1,
        "everything of pages that go for good, whatever it is",
    ),
];

/// Whether SQL names one of the tables as a table: after a word that a table follows, or by itself as what a
/// macro makes a statement about.
fn names_a_table(text: &str) -> bool {
    let is_table = |word: &str| {
        let rest = TABLES.iter().filter_map(|table| word.strip_prefix(table));
        let ends =
            |rest: &str| !rest.starts_with(|next: char| next.is_alphanumeric() || next == '_');
        rest.into_iter().any(ends)
    };
    let words: Vec<&str> = text.split_whitespace().collect();
    let after_keyword = words.windows(2).any(|pair| {
        let keyword = pair[0].trim_start_matches(['(', '"']);
        ["FROM", "JOIN", "UPDATE", "INTO"].contains(&keyword) && is_table(pair[1])
    });
    after_keyword
        || TABLES
            .iter()
            .any(|table| text.contains(&format!("\"{table}\"")))
}

/// Where the piece that begins at the start of `text` ends: at `close`, outside every string and every pair
/// of brackets that opens in it.
fn end_of(text: &str, close: char) -> usize {
    let (mut depth, mut in_string, mut is_escaped) = (0_usize, false, false);
    for (at, next) in text.char_indices() {
        if in_string {
            in_string = is_escaped || next != '"';
            is_escaped = !is_escaped && next == '\\';
            continue;
        }
        match next {
            '"' => in_string = true,
            _ if next == close && depth == 0 => return at,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    text.len()
}

/// The last function that begins before `at`.
fn function_before(code: &str, at: usize) -> &str {
    let before = code[..at].rsplit("fn ").next().unwrap_or_default();
    let end = before.find(|next: char| !next.is_alphanumeric() && next != '_');
    &before[..end.unwrap_or(before.len())]
}

/// Every piece of a file that can have SQL in it, by what it is called and where it is: each call that makes
/// a statement, by its function, and each constant and macro.
fn pieces(code: &str) -> Vec<(String, std::ops::Range<usize>)> {
    let mut found = Vec::new();
    for (at, _) in code.match_indices("sqlx::query") {
        let rest = &code[at..];
        let call = ["(", "_as(", "_scalar(", "_as::<", "_scalar::<"];
        if !call
            .iter()
            .any(|next| rest["sqlx::query".len()..].starts_with(next))
        {
            continue;
        }
        let begin = at + rest.find('(').unwrap_or(rest.len()) + 1;
        let end = begin + end_of(&code[begin.min(code.len())..], ')');
        found.push((format!("fn {}", function_before(code, at)), begin..end));
    }
    for (kind, word, close) in [
        ("const", "const ", ';'),
        ("const", "static ", ';'),
        ("macro", "macro_rules! ", '}'),
    ] {
        for (at, _) in code.match_indices(word) {
            let begin = at + word.len();
            let name = &code[begin..];
            let name_end = name.find(|next: char| !next.is_alphanumeric() && next != '_');
            let name = &name[..name_end.unwrap_or(name.len())];
            let is_constant = name.chars().all(|it| it.is_uppercase() || it == '_');
            if kind == "const" && (!is_constant || name.is_empty()) {
                continue;
            }
            let begin = match close {
                ';' => begin,
                _ => begin + code[begin..].find('{').unwrap_or(0) + 1,
            };
            let end = begin + end_of(&code[begin.min(code.len())..], close);
            found.push((format!("{kind} {name}"), begin..end));
        }
    }
    found
}

/// **Nothing of a thread that is not there is anything to anybody**, and nothing that is there is taken for
/// the half of a change. So every piece of SQL that names the tables of threads, of comments or of
/// notifications says which threads it means, with `there!` or `not_there!` or a macro that is made of one. The
/// few that say neither are listed, each with its reason, and a new one fails here until it says one or is
/// listed too.
#[test]
fn every_statement_about_threads_says_whether_they_are_there() -> Result<()> {
    let sources = sources()?;
    let all = |name: &str| {
        let of = |(file, code): &(String, String)| {
            let found = pieces(code).into_iter();
            let named = found.filter(|(piece, _)| piece == name);
            let texts = named.map(|(_, at)| (file.clone(), code[at].to_owned()));
            texts.collect::<Vec<_>>()
        };
        sources.iter().flat_map(of).collect::<Vec<_>>()
    };
    let mut says: Vec<String> = SAYS.map(str::to_owned).into();
    for name in MADE_OF_ONE {
        let found = all(&format!("macro {name}"));
        let [(file, text)] = found.as_slice() else {
            anyhow::bail!("{name} is defined {} times", found.len());
        };
        assert!(says.iter().any(|it| text.contains(it)), "{file}: {name}");
        says.push(format!("{name}!("));
    }

    let mut neither = BTreeMap::new();
    for (file, code) in &sources {
        let pieces = pieces(code);
        let mut outside = code.clone();
        for (name, at) in &pieces {
            let text = &code[at.clone()];
            outside.replace_range(at.clone(), &" ".repeat(at.len()));
            if names_a_table(text) && !says.iter().any(|it| text.contains(it)) {
                *neither.entry((file.as_str(), name.clone())).or_insert(0) += 1;
            }
        }
        assert!(!names_a_table(&outside), "{file} names a table elsewhere");
    }
    let mut listed = BTreeMap::new();
    for (file, name, count, why) in NEITHER {
        assert!(!why.is_empty());
        let had = listed.insert((file, name.to_owned()), count);
        anyhow::ensure!(had.is_none(), "{file}: {name} is listed twice");
    }
    assert_eq!(neither, listed);
    let found = sources.iter().find(|(file, _)| file == "comments/read.rs");
    let (_, read) = found.context("no such file")?;
    assert!(read.contains("concat!($t, \".anchor <> 'placing'\")"));
    assert!(read.contains("concat!($t, \".anchor = 'placing'\")"));
    Ok(())
}
