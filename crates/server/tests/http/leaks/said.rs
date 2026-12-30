//! What is said about pages: two threads on each, with a word in every comment that is in no other. Whoever can
//! open a page reads all of it, and nobody else a word, a thread or a comment. One of the two is about words of
//! the page, and shows them. Some pages have a third that is not there: its words were never marked, and nobody
//! reads it at all.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result, ensure};
use axum::http::StatusCode;
use uuid::Uuid;
use zettel_api::{ThreadList, ThreadState, ThreadWithComments};
use zettel_ops::Operation;
use zettel_test_support::TestDb;

use super::known::{Known, marks};
use super::people::Caller;
use super::truth::{EDIT, Page, Truth, VIEW};
use crate::support::Answer;

/// On every page of every workspace, also in the trash: one that is open and one that somebody resolved. The
/// open one is about words of the page, which it quotes: the mark that is the title, so whoever is shown them
/// and cannot open the page is found out.
const THREADS: &str = "
    INSERT INTO comment_threads (workspace_id, id, page_id, anchor, marked_generation, marked_seq, quote,
                                 created_by, state, resolved_by, resolved_at)
    SELECT p.workspace_id, uuidv7(), p.id, CASE state WHEN 'open' THEN 'text' ELSE 'page' END,
           CASE state WHEN 'open' THEN 1 END, CASE state WHEN 'open' THEN 1 END,
           CASE state WHEN 'open' THEN p.title END, m.first, state,
           CASE state WHEN 'resolved' THEN m.last END, CASE state WHEN 'resolved' THEN now() END
      FROM pages p
      JOIN (SELECT workspace_id, min(user_id::text)::uuid AS first, max(user_id::text)::uuid AS last
              FROM memberships GROUP BY workspace_id) m USING (workspace_id)
     CROSS JOIN unnest(ARRAY['open', 'resolved']) AS state";

/// Two in each: whoever began it, and an answer.
const COMMENTS: &str = "
    INSERT INTO comments (workspace_id, id, page_id, thread_id, author_id, body)
    SELECT t.workspace_id, uuidv7(), t.page_id, t.id, t.created_by, '[]'
      FROM comment_threads t CROSS JOIN generate_series(1, 2)";

/// Each says `SAID-<number>.`, mentions somebody, of any workspace, and links to the next page there is, of any
/// workspace: whoever cannot see that one must not read what it is called. And each was written by a program,
/// whose token has a name for each thread: that is for whoever may edit the page.
const WORDS: &str = "
    UPDATE comments c
       SET via = 'rest', token_name = 'TOKEN-' || 300000 + t.number || '.',
           body = jsonb_build_array(
             jsonb_build_object('type', 'text', 'text', 'SAID-' || n.number || '.', 'marks', '[]'::jsonb),
             jsonb_build_object('type', 'mention', 'id', NULL, 'user_id',
               (SELECT id FROM users ORDER BY id OFFSET n.number % (SELECT count(*) FROM users) LIMIT 1)),
             jsonb_build_object('type', 'page_link', 'page_id', coalesce(
               (SELECT min(o.id::text) FROM pages o WHERE o.id > c.page_id),
               (SELECT min(o.id::text) FROM pages o))))
      FROM (SELECT id, row_number() OVER (ORDER BY id) AS number FROM comments) n,
           (SELECT id, row_number() OVER (ORDER BY id) AS number FROM comment_threads) t
     WHERE n.id = c.id AND t.id = c.thread_id";

/// On every fifth page a thread about words that were never marked, with what its writer said. It is not
/// there. Each is asked for by everybody, which takes its time: so not on every page.
const NOT_THERE: &str = "
    WITH t AS (
      INSERT INTO comment_threads (workspace_id, id, page_id, anchor, created_by)
      SELECT p.workspace_id, uuidv7(), p.id, 'placing',
             (SELECT min(m.user_id::text)::uuid FROM memberships m WHERE m.workspace_id = p.workspace_id)
        FROM (SELECT workspace_id, id, row_number() OVER (ORDER BY id) AS number FROM pages) p
       WHERE p.number % 5 = 0
      RETURNING workspace_id, id, page_id, created_by
    ) INSERT INTO comments (workspace_id, id, page_id, thread_id, author_id, body)
      SELECT t.workspace_id, uuidv7(), t.page_id, t.id, t.created_by, jsonb_build_array(jsonb_build_object(
               'type', 'text', 'text', 'SAID-' || 900000 + row_number() OVER () || '.', 'marks', '[]'::jsonb))
        FROM t";

/// After everybody was told of what is said: nobody is told of these.
pub(super) async fn mark_not_there(db: &TestDb) -> Result<()> {
    ensure!(db.run(NOT_THERE, &[]).await? > 0, "every thread is there");
    Ok(())
}

pub(super) async fn mark(db: &TestDb) -> Result<()> {
    for sql in [THREADS, COMMENTS, WORDS] {
        ensure!(db.run(sql, &[]).await? > 0, "nothing is said: {sql}");
    }
    Ok(())
}

/// A thread as the rows have it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Thread {
    page: Uuid,
    id: Uuid,
    is_resolved: bool,
    comments: usize,
    /// What the token is called that wrote them. Empty for what somebody wrote at a browser.
    token: String,
    /// Whether anybody reads it: one about words that were never marked is at no address.
    is_there: bool,
}

/// Every thread there is, at this moment.
pub(super) async fn threads(db: &TestDb) -> Result<Vec<Thread>> {
    let rows = "SELECT concat_ws(' ', t.page_id, t.id, t.state, count(*), t.anchor <> 'placing',
                                 coalesce(min(c.token_name), ''))
                  FROM comment_threads t JOIN comments c ON c.thread_id = t.id GROUP BY t.workspace_id, t.id ORDER BY t.id";
    let rows = db.texts(rows, &[]).await?.into_iter().flatten();
    let threads = rows.map(|row| {
        let mut parts = row.split(' ');
        let mut part = || parts.next().context("a part is missing");
        Ok(Thread {
            page: part()?.parse()?,
            id: part()?.parse()?,
            is_resolved: part()? == ThreadState::Resolved.as_str(),
            comments: part()?.parse()?,
            is_there: part()? == "t",
            token: part()?.to_owned(),
        })
    });
    threads.collect()
}

/// Every thread by the address of its page, and some by the address of another one: whoever can open both has
/// to ask the right one.
pub(super) fn addresses(threads: &[Thread], pages: &[Page]) -> Vec<Vec<(&'static str, Uuid)>> {
    let named = |page, thread: &Thread| vec![("{page_id}", page), ("{thread_id}", thread.id)];
    let own = threads.iter().map(|thread| named(thread.page, thread));
    let others = pages.iter().zip(threads.iter().rev());
    let others = others.filter(|(page, thread)| page.id != thread.page);
    let others = others.map(|(page, thread)| named(page.id, thread));
    own.chain(others).collect()
}

/// What the tokens are called that wrote the comments on the pages that `caller` may edit, in every workspace:
/// nobody else is told.
pub(super) fn tokens(threads: &[Thread], truth: &Truth, caller: &Caller) -> Known {
    let may_edit = |page: &Page| {
        caller.only_with.is_none_or(|only| only == page.workspace)
            && truth.on_page(caller, page) >= EDIT
    };
    let edited = |thread: &&Thread| truth.page(thread.page).is_some_and(may_edit);
    let names = threads.iter().filter(edited);
    Known {
        marks: names.flat_map(|thread| marks(&thread.token)).collect(),
        ..Known::default()
    }
}

/// Whether `caller` can open a page by the address of `workspace`.
pub(super) fn is_theirs((truth, workspace, caller): (&Truth, Uuid, &Caller), page: &Page) -> bool {
    page.workspace == workspace
        && caller.only_with.is_none_or(|only| only == workspace)
        && truth.on_page(caller, page) >= VIEW
}

/// Whether this is the list of the threads of a page.
pub(super) fn lists(operation: &Operation) -> bool {
    operation.id.as_str() == "list_threads"
}

/// Each state that the list is asked for.
pub(super) fn states() -> impl Iterator<Item = String> {
    let states = [ThreadState::Open, ThreadState::Resolved].into_iter();
    states.map(|state| format!("?state={}", state.as_str()))
}

/// The other side, if `page` is one that the caller can open where they ask: every thread on it is in its list,
/// and a thread has all of its comments.
pub(super) fn all_there(
    threads: &[Thread],
    reader @ (truth, _, caller): (&Truth, Uuid, &Caller),
    page: Uuid,
    (operation, uri): (&Operation, &str),
    answer: &Answer,
) -> Result<()> {
    if !truth.page(page).is_some_and(|page| is_theirs(reader, page)) {
        return Ok(());
    }
    let is_said = lists(operation) || operation.id.as_str() == "get_thread";
    // The assistant of the server reads nothing that is said: its routes are a list, and these are not on it.
    if caller.is_assistant && is_said {
        ensure!(
            !answer.status.is_success(),
            "the assistant reads {uri}: {answer:?}"
        );
        return Ok(());
    }
    let on_page = || {
        let there = threads.iter().filter(|thread| thread.is_there);
        there.filter(move |thread| thread.page == page)
    };
    if lists(operation) {
        let list: ThreadList = answer
            .json()
            .context("the threads of a page that is theirs")?;
        let wanted = uri.ends_with(ThreadState::Resolved.as_str());
        let expected = on_page().filter(|thread| thread.is_resolved == wanted);
        let expected: BTreeSet<_> = expected.map(|thread| thread.id).collect();
        let found: BTreeSet<_> = list.threads.iter().map(|thread| thread.id.0).collect();
        ensure!(
            found == expected && list.next.is_none(),
            "{uri} lists {found:?}"
        );
    } else if operation.id.as_str() == "get_thread" {
        let asked = on_page().find(|thread| uri.ends_with(&thread.id.to_string()));
        let Some(thread) = asked else {
            let is_unknown = answer.status == StatusCode::NOT_FOUND;
            ensure!(
                is_unknown,
                "a thread of another page is at {uri}: {answer:?}"
            );
            return Ok(());
        };
        let whole: ThreadWithComments =
            answer.json().context("a thread of a page that is theirs")?;
        ensure!(
            whole.comments.len() == thread.comments,
            "{uri} has {whole:?}"
        );
    }
    Ok(())
}
