//! The threads of comments in an export: those that its reader can read, whole, and for Zettel alone.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result};
use zettel_api::{CommentId, Inline, PageId, ThreadId, ThreadState, TokenScope, UserId};
use zettel_export::ThreadRecord;
use zettel_test_support::fixtures::{CommentWorld, Comments, words};

use super::support::{By, Stage, Unpacked};

/// The ids of the threads that an export has for a page, in its order.
fn threads_of(export: &Unpacked, page: PageId) -> Result<Vec<ThreadRecord>> {
    Ok(export.record(page)?.threads)
}

fn ids(threads: &[ThreadRecord]) -> Vec<ThreadId> {
    threads.iter().map(|thread| thread.id).collect()
}

fn comments(thread: &ThreadRecord) -> Vec<CommentId> {
    thread.comments.iter().map(|comment| comment.id).collect()
}

/// Whether the export says anything of a thread: its id, the id of its comment, or its words.
fn says_of(export: &Unpacked, (thread, comment): (ThreadId, CommentId), words: &str) -> bool {
    export.says(&thread.0.to_string()) || export.says(&comment.0.to_string()) || export.says(words)
}

/// **An export has the threads of a page only for somebody who reads that page, and it has them in the file
/// of the page for Zettel alone.** Whoever cannot open a page finds no word, no thread and no comment of it
/// anywhere in the archive, and nobody finds one of a page in the trash.
#[tokio::test]
async fn an_export_has_the_threads_that_its_reader_can_read_and_nothing_of_the_others() -> Result<()>
{
    let stage = Stage::new().await?;
    let (a, pages) = (&stage.world.a, &stage.pages);
    let told = CommentWorld::create(&stage.db, a, pages).await?;
    let program = a.api_token(&stage.db, &a.member, TokenScope::Read).await?;
    let secret = (told.secret, told.secret_comment);
    let old = (told.old, told.old_comment);
    for (who, by, reads_the_secret) in [
        ("the owner", By::Person(&a.owner), false),
        ("the admin", By::Person(&a.admin), false),
        ("the member", By::Person(&a.member), true),
        ("the member's program", By::Program(&program), true),
        ("the guest", By::Person(&a.guest), false),
    ] {
        for format in ["markdown", "html"] {
            let rest = format!("/export?format={format}");
            let export = stage.export(by, &rest).await?;
            let records = export.records()?;

            // The older thread first, with both of its comments. It is open, and the other one is resolved.
            let extended = threads_of(&export, pages.extended)?;
            assert_eq!(ids(&extended), [told.open, told.resolved], "{who}");
            let [open, resolved] = extended.as_slice() else {
                anyhow::bail!("{who}: {extended:?}");
            };
            assert_eq!(comments(open), [told.question, told.answer], "{who}");
            assert_eq!(comments(resolved), [told.resolved_comment], "{who}");
            assert_eq!(open.status.state(), ThreadState::Open);
            assert_eq!(resolved.status.state(), ThreadState::Resolved);

            // What is said about a page is in its file for Zettel, and no page of the archive shows it.
            let record = format!("zettel/pages/{}.json", pages.extended.0);
            for (name, bytes) in &export.entries {
                let text = String::from_utf8_lossy(bytes);
                let has =
                    text.contains(CommentWorld::QUESTION) || text.contains(CommentWorld::ANSWER);
                assert_eq!(has, *name == record, "{who}, {format}: {name}");
            }

            assert_eq!(
                says_of(&export, secret, CommentWorld::SECRET),
                reads_the_secret,
                "{who}, {format}: the thread of the member alone"
            );
            let has_the_page = records.contains_key(&pages.restricted);
            assert_eq!(has_the_page, reads_the_secret, "{who}");
            if reads_the_secret {
                let theirs = threads_of(&export, pages.restricted)?;
                assert_eq!(ids(&theirs), [told.secret], "{who}");
            }
            assert!(
                !says_of(&export, old, CommentWorld::OLD),
                "{who}, {format}: a thread of a page in the trash"
            );

            // Nothing else has a thread.
            let with_threads: BTreeSet<PageId> = records
                .iter()
                .filter(|(_, record)| !record.threads.is_empty())
                .map(|(page, _)| *page)
                .collect();
            let mut expected = BTreeSet::from([pages.extended]);
            expected.extend(reads_the_secret.then_some(pages.restricted));
            assert_eq!(with_threads, expected, "{who}, {format}");

            // Whoever wrote, resolved or is mentioned is among the people of the manifest, as this reader knows
            // them: all of them are in the workspace.
            let people: BTreeSet<_> = export
                .manifest()?
                .people
                .iter()
                .map(|person| person.user_id)
                .collect();
            for named in [a.owner.id, a.member.id, a.guest.id] {
                assert!(people.contains(&named), "{who}, {format}: {named:?}");
            }
        }
    }
    stage.db.close().await
}

/// These words, and a mention of somebody.
fn mentioning(text: &str, user_id: UserId) -> Vec<Inline> {
    let mut line = words(text);
    line.push(Inline::Mention { id: None, user_id });
    line
}

/// A page with more threads than one part of their list has, and a thread with more comments than one part of
/// it: all of them are there, in their order, whatever was written in parts. So are the names of the people
/// whom a comment mentions, wherever in a thread it is.
#[tokio::test]
async fn many_threads_and_long_ones_are_whole_and_in_their_order() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, pages) = (&stage.world.a, &stage.pages);
    let write = Comments::new(&stage.db, a);
    let mut in_order = Vec::new();
    for number in 0..60 {
        let line = words(&format!("Thread {number}"));
        let (thread, _) = write.thread(pages.child, &a.member, &line).await?;
        if number % 3 == 0 {
            write.resolve(thread, &a.owner).await?;
        }
        in_order.push(thread);
    }
    let (long, first) = write
        .thread(pages.root, &a.owner, &words("Comment 0"))
        .await?;
    let mut said = vec![first];
    for number in 1..=120 {
        let text = format!("Comment {number}");
        let line = match number {
            60 => mentioning(&text, a.guest.id),
            _ => words(&text),
        };
        said.push(write.answer((pages.root, long), &a.member, &line).await?);
    }
    let alone = mentioning("Alone", a.admin.id);
    let (short, one) = write.thread(pages.root, &a.owner, &alone).await?;

    let by = By::Person(&a.member);
    let page = stage
        .export(by, &format!("/pages/{}/export", pages.root.0))
        .await?;
    let on_child = threads_of(&page, pages.child)?;
    // Open ones and resolved ones together, oldest first.
    assert_eq!(ids(&on_child), in_order);
    for (number, thread) in on_child.iter().enumerate() {
        assert_eq!(thread.comments.len(), 1, "{thread:?}");
        let state = match number % 3 {
            0 => ThreadState::Resolved,
            _ => ThreadState::Open,
        };
        assert_eq!(thread.status.state(), state, "{thread:?}");
    }
    let on_root = threads_of(&page, pages.root)?;
    assert_eq!(ids(&on_root), [long, short]);
    let [whole, alone] = on_root.as_slice() else {
        anyhow::bail!("{on_root:?}");
    };
    assert_eq!(comments(whole), said);
    assert_eq!(comments(alone), [one]);
    // The admin and the guest wrote nothing here and made no page: a comment mentions each.
    let people: BTreeSet<UserId> = page
        .manifest()?
        .people
        .iter()
        .map(|person| person.user_id)
        .collect();
    let expected = BTreeSet::from([a.owner.id, a.member.id, a.admin.id, a.guest.id]);
    assert_eq!(people, expected);
    // The file of the page reads as one thing, though it was written thread by thread.
    let raw = page.bytes(&format!("zettel/pages/{}.json", pages.child.0))?;
    let read: serde_json::Value = serde_json::from_slice(raw)?;
    let threads = read["threads"].as_array().context("no threads")?;
    assert_eq!(threads.len(), 60);
    stage.db.close().await
}
