//! Whether a thread is there is said by every statement about threads, comments and what people were told of
//! them. Rust cannot hold a string of SQL to that, so this reads the sources: all of them, as they are found.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result};

use crate::doors::sources;

const TABLES: [&str; 3] = ["comment_threads", "comments", "notifications"];

/// The two macros by which a statement says of which threads it speaks (`comments/read.rs`).
const SAYS: [&str; 2] = ["there", "not_there"];

/// The macros that are made of one of the two, each after those that it is made of. Whoever uses one has
/// said it.
const MADE_OF_ONE: [&str; 7] = [
    "this_thread",
    "unplaced_thread",
    "readable_threads",
    "readable_comments",
    "said_in",
    "inbox_cte",
    "takes_room",
];

/// A piece of a file that names a table more often than it says of which threads it speaks: the file, the
/// function, constant or macro that has the piece, the tables that it does not say it of, and why.
type Listed = (
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static str,
);

const VERIFY: &str = "`zettel verify` looks through every row, and shows nothing to anybody";

const NEITHER: [Listed; 26] = [
    (
        "cleanup.rs",
        "text in fn clean_up",
        &["notifications"],
        "what a line in the log of the clean-up is called, and no statement",
    ),
    (
        "comments/imported.rs",
        "fn put_imported_threads",
        &["comment_threads", "comments"],
        "the INSERTs of the threads that come with a new page, which are there from their first moment",
    ),
    (
        "comments/inspect.rs",
        "macro threads",
        &["comment_threads", "comments"],
        VERIFY,
    ),
    (
        "comments/inspect.rs",
        "macro comments",
        &["comments"],
        VERIFY,
    ),
    (
        "comments/inspect.rs",
        "macro told",
        &["comments", "notifications"],
        VERIFY,
    ),
    (
        "comments/inspect.rs",
        "const THREADS",
        &["comment_threads"],
        VERIFY,
    ),
    (
        "comments/inspect.rs",
        "const COMMENTS",
        &["comments"],
        VERIFY,
    ),
    (
        "comments/inspect.rs",
        "const TOLD",
        &["notifications"],
        VERIFY,
    ),
    (
        "comments/place.rs",
        "fn place_thread_once",
        &["comment_threads"],
        "the one INSERT of a thread that is not there, which says so in its own word",
    ),
    (
        "comments/read.rs",
        "macro threads_on_readable",
        &["comment_threads"],
        "it is told which threads it means, and `readable_threads!`, the only one that asks, says `there!`",
    ),
    (
        "comments/read.rs",
        "macro threads_from",
        &["comments"],
        "it is given its threads, by `readable_threads!` or by `unplaced_thread!`, and reads their comments",
    ),
    (
        "comments/standing.rs",
        "fn store_standing",
        &["comment_threads"],
        "it reads the rows that it then writes, by their ids, and says `there!` of those that it writes",
    ),
    (
        "comments/write.rs",
        "fn add",
        &["comments"],
        "the INSERT of a comment, into a thread that `thread_on` has found there or that is written with it",
    ),
    (
        "comments/write.rs",
        "fn create_thread_once",
        &["comment_threads"],
        "the INSERT of a thread about a page, which is there from its first moment",
    ),
    (
        "comments/write.rs",
        "const TOO_MANY_COMMENTS",
        &["comments"],
        "words for a person about a thread that is full, and no statement",
    ),
    (
        "imports/pages.rs",
        "const COUNTS",
        &["comment_threads", "comments"],
        "it has Postgres count the rows of whole tables after an import, and reads none for anybody",
    ),
    (
        "inbox/forget.rs",
        "fn forget",
        &["notifications", "notifications"],
        "what was told of a thread or comment that is deleted, which its caller has found there",
    ),
    (
        "inbox/notify.rs",
        "const TELL",
        &["notifications"],
        "the INSERT of a notification: `Thinning` says whether its thread is there",
    ),
    (
        "inbox/notify.rs",
        "const ANEW",
        &["notifications"],
        "the newest id that the workspace has, whatever it is about: of what it changes it says `there!`",
    ),
    (
        "inbox/notify.rs",
        "const TOO_MANY_OF_ONE",
        &["notifications"],
        "it says it of those that it counts and of those that go, which are the two times that it reads rows",
    ),
    (
        "inbox/read.rs",
        "macro is_entry",
        &["notifications"],
        "it compares mentions in the text of a page with each other, which are about no thread",
    ),
    (
        "inbox/read.rs",
        "macro of_entry",
        &["notifications"],
        "the notification that somebody names, which `inbox_cte!` has found there",
    ),
    (
        "inbox/retell.rs",
        "const RETELL",
        &["notifications"],
        "what was told of a comment that is changed, which its caller has found in a thread that is there",
    ),
    (
        "inbox/thin.rs",
        "const TOO_OLD",
        &["notifications"],
        "by age alone: nothing is on its way to be there for that long",
    ),
    (
        "inbox/thin.rs",
        "const TOO_MANY",
        &["notifications"],
        "it says it of those that it counts up to the first one that goes. Whose inbox is crowded is asked \
         of all rows, which finds no inbox too few, and what is older than the first one goes with it",
    ),
    (
        "removal.rs",
        "const OF_PAGES",
        &["comment_threads", "comments", "notifications"],
        "everything of pages that go for good, whatever it is",
    ),
];

fn is_of_a_name(next: char) -> bool {
    next.is_ascii_alphanumeric() || next == '_'
}

/// How often `word` stands in `text` by itself, and not as a part of a longer name.
fn times(text: &str, word: &str) -> usize {
    let alone = text.match_indices(word).filter(|(at, _)| {
        let before = text[..*at].chars().next_back();
        let after = text[at + word.len()..].chars().next();
        !before.is_some_and(is_of_a_name) && !after.is_some_and(is_of_a_name)
    });
    alone.count()
}

/// The code without its comments, with everything else where it was.
fn without_comments(code: &str) -> String {
    let mut kept = String::with_capacity(code.len());
    let (mut in_string, mut is_escaped) = (false, false);
    let mut rest = code;
    while let Some(next) = rest.chars().next() {
        if !in_string && rest.starts_with("//") {
            let end = rest.find('\n').unwrap_or(rest.len());
            kept.push_str(&" ".repeat(end));
            rest = &rest[end..];
            continue;
        }
        if in_string {
            in_string = is_escaped || next != '"';
            is_escaped = !is_escaped && next == '\\';
        } else {
            in_string = next == '"';
        }
        kept.push(next);
        rest = &rest[next.len_utf8()..];
    }
    kept
}

/// Every string in `code`, with its quotes, by where it begins.
fn strings(code: &str) -> Vec<(usize, &str)> {
    let (mut found, mut begin, mut is_escaped) = (Vec::new(), None, false);
    for (at, next) in code.char_indices() {
        match begin {
            Some(from) if !is_escaped && next == '"' => {
                found.push((from, &code[from..=at]));
                begin = None;
            }
            Some(_) => is_escaped = !is_escaped && next == '\\',
            None if next == '"' => begin = Some(at),
            None => {}
        }
    }
    found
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
    let end = before.find(|next: char| !is_of_a_name(next));
    &before[..end.unwrap_or(before.len())]
}

/// Every piece of a file that a statement is made in, by what it is called and where it is: each call that
/// makes a statement, by its function, and each constant and macro.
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
            let name_end = name.find(|next: char| !is_of_a_name(next));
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

/// The tables that a piece names more often than it says of which threads it speaks. A table is named
/// wherever its name stands as a word in a string, in small letters or large, whatever comes before it.
fn short_of(text: &str, says: &[String]) -> Vec<&'static str> {
    let named: Vec<String> = strings(text)
        .iter()
        .map(|(_, string)| string.to_ascii_lowercase())
        .collect();
    let named = named.join(" ");
    let said: usize = says.iter().map(|it| times(text, it)).sum();
    let short = TABLES.iter().filter(|table| times(&named, table) > said);
    short.copied().collect()
}

/// Every piece of a file that is short of saying it, by its name, with the tables that it is short of. A
/// string that is in no statement, constant or macro is a piece by itself, and has said nothing.
fn short_in(code: &str, says: &[String]) -> Vec<(String, Vec<&'static str>)> {
    let code = without_comments(code);
    let pieces = pieces(&code);
    let in_pieces = pieces
        .iter()
        .map(|(name, at)| (name.clone(), short_of(&code[at.clone()], says)));
    let apart = strings(&code).into_iter().filter_map(|(at, string)| {
        let is_apart = !pieces.iter().any(|(_, piece)| piece.contains(&at));
        let name = format!("text in fn {}", function_before(&code, at));
        is_apart.then(|| (name, short_of(string, says)))
    });
    let all = in_pieces.chain(apart);
    all.filter(|(_, short)| !short.is_empty()).collect()
}

/// How a statement says it: with one of the two macros, or with one that is made of them, which is looked
/// at here.
fn says(sources: &[(String, String)]) -> Result<Vec<String>> {
    let mut says: Vec<String> = SAYS.iter().map(|name| format!("{name}!")).collect();
    for name in MADE_OF_ONE {
        let wanted = format!("macro {name}");
        let of = |(file, code): &(String, String)| {
            let code = without_comments(code);
            let found = pieces(&code).into_iter();
            let named = found.filter(|(piece, _)| *piece == wanted);
            let texts = named.map(|(_, at)| (file.clone(), code[at].to_owned()));
            texts.collect::<Vec<_>>()
        };
        let found: Vec<_> = sources.iter().flat_map(of).collect();
        let [(file, text)] = found.as_slice() else {
            anyhow::bail!("{name} is defined {} times", found.len());
        };
        let said: usize = says.iter().map(|it| times(text, it)).sum();
        assert!(said > 0, "{file}: {name}");
        says.push(format!("{name}!"));
    }
    Ok(says)
}

/// **Nothing of a thread that is not there is anything to anybody**, and nothing that is there is taken for
/// the half of a change. So every piece of SQL that names the tables of threads, of comments or of
/// notifications says which threads it means, with `there!` or `not_there!` or a macro that is made of one:
/// for each of the three tables, as often as it names that table. The few that do not are listed, each with
/// the tables and its reason, and a new one fails here until it says it or is listed too.
#[test]
fn every_statement_about_threads_says_whether_they_are_there() -> Result<()> {
    let sources = sources()?;
    let says = says(&sources)?;
    let mut neither = BTreeMap::new();
    for (file, code) in &sources {
        for (name, short) in short_in(code, &says) {
            let of_name: &mut Vec<&str> = neither.entry((file.as_str(), name)).or_default();
            of_name.extend(short);
            of_name.sort_unstable();
        }
    }
    let mut listed = BTreeMap::new();
    for (file, name, tables, why) in NEITHER {
        assert!(!why.is_empty(), "{file}: {name}");
        let mut tables = tables.to_vec();
        tables.sort_unstable();
        let had = listed.insert((file, name.to_owned()), tables);
        anyhow::ensure!(had.is_none(), "{file}: {name} is listed twice");
    }
    assert_eq!(neither, listed);
    let found = sources.iter().find(|(file, _)| file == "comments/read.rs");
    let (_, read) = found.context("no such file")?;
    assert!(read.contains("concat!($t, \".anchor <> 'placing'\")"));
    assert!(read.contains("concat!($t, \".anchor = 'placing'\")"));
    Ok(())
}

/// **No way of naming a table goes unseen.** A table is named wherever its name stands as a word: after any
/// keyword, after a comma, in small letters, handed to a macro, or in a string that is no statement where it
/// stands. And what a statement says of one table it has not said of the same one where it names it again.
#[test]
fn no_way_of_naming_a_table_goes_unseen() {
    let says: Vec<String> = SAYS.iter().map(|name| format!("{name}!")).collect();
    let asks = |sql: &str| {
        format!(
            "impl Db {{\n    async fn asks(&self) {{\n        sqlx::query({sql});\n    }}\n}}\n"
        )
    };
    let quoted = |sql: &str| format!("{sql:?}");
    for (sql, short) in [
        (
            quoted("DELETE FROM comment_marks_left l USING comment_threads t WHERE t.id = l.thread_id"),
            "comment_threads",
        ),
        (
            quoted("SELECT n.id FROM pages p, notifications n WHERE n.page_id = p.id"),
            "notifications",
        ),
        (quoted("select c.id from comments c"), "comments"),
        (quoted("SELECT c.id FROM ONLY comments c"), "comments"),
        (
            "threads_from!(\"comments c\", \"c.id\")".to_owned(),
            "comments",
        ),
        (
            "concat!(\"DELETE FROM notifications n USING comment_threads t WHERE \", there!(\"t\"), \
             \" AND n.id IN (SELECT id FROM notifications)\")"
                .to_owned(),
            "notifications",
        ),
    ] {
        let found = short_in(&asks(&sql), &says);
        assert_eq!(found, [("fn asks".to_owned(), vec![short])], "{sql}");
    }
    let apart = "fn sql() -> &'static str {\n    \"UPDATE comments SET body = $1\"\n}\n";
    let found = short_in(apart, &says);
    assert_eq!(found, [("text in fn sql".to_owned(), vec!["comments"])]);

    // And nothing is seen that is not there: a longer name, a comment, a statement that says it of each.
    for sql in [
        quoted("SELECT 1 FROM comment_marks_left WHERE since < now()"),
        quoted("ALTER INDEX comments_thread RENAME TO notifications_inbox_old"),
        "concat!(\"SELECT 1 FROM comments c JOIN comment_threads t ON t.id = c.thread_id WHERE \", \
         there!(\"t\"))"
            .to_owned(),
        "// The comments of the notifications.\n \"SELECT 1\"".to_owned(),
        "concat!(\"SELECT 1 FROM comment_threads t WHERE \", not_there!(\"t\"))".to_owned(),
    ] {
        assert_eq!(short_in(&asks(&sql), &says), [], "{sql}");
    }
}
