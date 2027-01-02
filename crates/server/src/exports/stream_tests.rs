use std::collections::BTreeMap;
use std::io::{Cursor, Read as _};

use anyhow::{Context as _, Result, anyhow};
use futures_util::FutureExt as _;
use zettel_api::{ApiTokenSecret, ExportFormat, LastExport, PageId, ThreadState, TokenScope};
use zettel_db::{Channel, SecretHash};
use zettel_export::{Manifest, PageRecord, Why};
use zettel_test_support::fixtures::{BodyWorld, Comments, Tree, words};

use super::super::tree::{Begun, Wanted, begin};
use super::*;
use crate::content::testing::Stage;
use crate::http::Haste;

fn told<T>(answer: Result<T, impl Into<Early>>) -> Result<T> {
    answer.map_err(|early| anyhow!(early.into().error))
}

/// The export of all that the member can open, which is looked at again before every piece.
async fn begun(stage: &Stage) -> Result<Export> {
    begun_as(stage, &stage.scope).await
}

/// The member's program, which reads what the member reads.
async fn program(stage: &Stage) -> Result<Scope> {
    let a = &stage.world.a;
    let secret = a.api_token(&stage.test_db, &a.member, TokenScope::Read);
    let secret = SecretHash::of(&ApiTokenSecret::try_from(secret.await?)?);
    let db = stage.state.db();
    let program = db.principal_by_token(&secret, Channel::Rest).await?;
    Ok(db.enter(&program.context("no token")?, a.id).await?)
}

async fn begun_as(stage: &Stage, scope: &Scope) -> Result<Export> {
    BodyWorld::create(&stage.test_db, &stage.world.a, &stage.pages).await?;
    of_the_workspace(stage, scope).await
}

async fn of_the_workspace(stage: &Stage, scope: &Scope) -> Result<Export> {
    let state = &stage.state;
    let line = Haste::default();
    let turn = told(state.exports().turn(scope.user_id(), &line).await)?;
    let mut kept = state.exports().memory();
    let wanted = (&Wanted::Workspace, ExportFormat::Markdown);
    let Begun { plan, head, .. } = told(begin(state, scope, wanted, &mut kept).await)?;
    let archive = Archive::new(plan, head);
    let mut export = Export::new(state, scope.clone(), archive, (kept, turn));
    export.look_again = Duration::ZERO;
    Ok(export)
}

/// The page that is written last.
fn last_page(export: &Export) -> Result<PageId> {
    let plan = export.archive.as_ref().context("no archive")?.plan();
    let (_, page) = plan.at(plan.len() - 1).context("no pages")?;
    Ok(page)
}

/// All that is left of an export, after `first`.
async fn rest(export: &mut Export, first: Bytes) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut all = first.to_vec();
    while let Some(piece) = told(export.next().await)? {
        assert!(piece.len() <= PIECE);
        all.extend_from_slice(&piece);
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(all))?;
    let mut entries = BTreeMap::new();
    for number in 0..archive.len() {
        let mut entry = archive.by_index(number)?;
        let name = entry.name()?.into_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        entries.insert(name, bytes);
    }
    Ok(entries)
}

fn record(entries: &BTreeMap<String, Vec<u8>>, page: PageId) -> Option<PageRecord> {
    let record = entries.get(&format!("zettel/pages/{}.json", page.0))?;
    serde_json::from_slice::<PageRecord>(record).ok()
}

/// A page is read when the bytes of those before it are taken, and not before.
#[tokio::test]
async fn the_first_bytes_are_given_out_before_the_last_page_is_read() -> Result<()> {
    let stage = Stage::new().await?;
    let mut export = begun(&stage).await?;
    let first = told(export.next().await)?.context("no bytes")?;
    let last = last_page(&export)?;
    let rename = "UPDATE pages SET title = 'Named afterwards' WHERE id = $1::uuid";
    assert_eq!(stage.test_db.run(rename, &[&last.0.to_string()]).await?, 1);
    let entries = rest(&mut export, first).await?;
    let record = record(&entries, last).context("the last page is missing")?;
    assert_eq!(record.title.as_str(), "Named afterwards");
    let manifest = entries.get("zettel/export.json").context("no manifest")?;
    assert!(
        serde_json::from_slice::<Manifest>(manifest)?
            .left_out
            .iter()
            .all(|left| left.page_id != last)
    );
    drop(export);
    stage.close().await
}

/// What an export keeps for every page is counted before it begins, and too much of it is no answer at all.
#[tokio::test]
async fn more_pages_than_there_is_memory_for_are_refused_before_the_first_byte() -> Result<()> {
    let stage = Stage::new().await?;
    let mut kept = Kept::of_nothing();
    let wanted = (&Wanted::Workspace, ExportFormat::Html);
    let begun = begin(&stage.state, &stage.scope, wanted, &mut kept).await;
    let refused = ApiError::from(begun.err().context("it began")?);
    assert_eq!(refused.code(), ApiErrorCode::Conflict);
    let words = format!("{refused:?}");
    assert!(
        words.contains("not enough memory to export so many pages"),
        "{words}"
    );
    stage.close().await
}

/// Who reads an export: the member at a browser, or their program.
#[derive(Debug, Clone, Copy)]
enum Reader {
    Person,
    Program,
}

/// Whoever stops being allowed in the middle gets what was made of the page before, and no page after it:
/// the answer breaks off, with no end of an archive and no list of what is left. It is the next page that
/// asks, not the time: here nothing would be looked at for ten seconds.
#[tokio::test]
async fn whoever_is_let_in_no_longer_gets_no_further_page() -> Result<()> {
    use ApiErrorCode::{Forbidden, NotFound, Unauthenticated};
    use Reader::{Person, Program};
    let demote = "UPDATE memberships SET role = 'guest' WHERE role = 'member'";
    for (reader, change, ends_as) in [
        (Person, "SELECT 1", None),
        (Program, "SELECT 1", None),
        // The session ended, the token revoked, the account disabled.
        (Person, "DELETE FROM sessions", Some(Unauthenticated)),
        (Program, "DELETE FROM api_tokens", Some(Unauthenticated)),
        (
            Person,
            "UPDATE users SET disabled_at = now()",
            Some(Unauthenticated),
        ),
        // Removed from the workspace, and made a guest of it.
        (
            Person,
            "DELETE FROM memberships WHERE role = 'member'",
            Some(NotFound),
        ),
        // Their tokens went with them.
        (
            Program,
            "DELETE FROM memberships WHERE role = 'member'",
            Some(Unauthenticated),
        ),
        (Person, demote, Some(Forbidden)),
        (Program, demote, Some(Forbidden)),
    ] {
        let stage = Stage::new().await?;
        let scope = match reader {
            Person => stage.scope.clone(),
            Program => program(&stage).await?,
        };
        let mut export = begun_as(&stage, &scope).await?;
        export.look_again = LOOK_AGAIN;
        told(export.next().await)?.context("no bytes")?;
        let (
            made,
            Step::Pages(next)
            | Step::Files(Files { then: next, .. })
            | Step::Threads(_, Files { then: next, .. }),
        ) = (export.ready.len(), &export.step)
        else {
            anyhow::bail!("it is over after one piece");
        };
        let next = *next;
        stage.test_db.run(change, &[]).await?;
        let (mut taken, mut ended) = (0, None);
        while ended.is_none() {
            ended = match export.next().await {
                Ok(Some(_)) => None,
                Ok(None) => Some(None),
                Err(error) => Some(Some(ApiError::from(error.error).code())),
            };
            taken += usize::from(ended.is_none());
        }
        assert_eq!(ended, Some(ends_as), "{reader:?}: {change}");
        if ends_as.is_some() {
            let files_of_the_page = matches!(export.step, Step::Files(_) | Step::Threads(..));
            assert!(taken <= made || files_of_the_page, "{reader:?}: {change}");
            let asked = match &export.step {
                Step::Pages(asked) => *asked,
                Step::Files(files) | Step::Threads(_, files) => files.then,
                Step::Closing | Step::Done => usize::MAX,
            };
            assert!(
                asked <= next + 1,
                "{reader:?}: {change}: {asked} after {next}"
            );
        }
        drop(export);
        stage.close().await?;
    }
    Ok(())
}

/// A reader who waits past the time gets nothing of what was made for them before.
#[tokio::test]
async fn what_is_ready_is_not_for_who_was_removed_while_they_waited() -> Result<()> {
    let stage = Stage::new().await?;
    let mut export = begun(&stage).await?;
    while export.ready.is_empty() {
        told(export.next().await)?.context("it is over")?;
    }
    let remove = "DELETE FROM memberships WHERE role = 'member'";
    stage.test_db.run(remove, &[]).await?;
    let refused = export.next().await.err().context("it went on")?.error;
    assert_eq!(ApiError::from(refused).code(), ApiErrorCode::NotFound);
    drop(export);
    stage.close().await
}

/// What somebody could open when they asked and cannot open when its turn comes is not in the archive, which says
/// so: they knew of it.
#[tokio::test]
async fn a_page_that_goes_away_meanwhile_is_left_out_and_named() -> Result<()> {
    let stage = Stage::new().await?;
    let mut export = begun(&stage).await?;
    let first = told(export.next().await)?.context("no bytes")?;
    let last = last_page(&export)?;
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    tree.by(&stage.world.a.owner).trash(last).await?;
    let entries = rest(&mut export, first).await?;
    assert!(record(&entries, last).is_none(), "it is there");
    let manifest = entries.get("zettel/export.json").context("no manifest")?;
    let left_out = serde_json::from_slice::<Manifest>(manifest)?.left_out;
    let gone: Vec<_> = left_out
        .iter()
        .filter(|left| left.why == Why::Gone)
        .collect();
    assert_eq!(gone.len(), 1, "{left_out:?}");
    assert_eq!(gone[0].page_id, last);
    let said = String::from_utf8(entries.get("Left out.txt").context("no list")?.clone())?;
    assert!(said.contains(&gone[0].path), "{said}");
    assert!(!entries.contains_key(&gone[0].path), "its text is there");
    drop(export);
    stage.close().await
}

#[tokio::test]
async fn whoever_hangs_up_gives_the_turn_and_the_memory_back() -> Result<()> {
    let stage = Stage::new().await?;
    let mut export = begun(&stage).await?;
    told(export.next().await)?.context("no bytes")?;
    let exports = stage.state.exports();
    let member = stage.scope.user_id();
    let line = Haste::default();
    let second = exports.turn(member, &line);
    assert!(second.now_or_never().is_none(), "two at once");
    drop(export);
    let next = exports.turn(member, &line);
    told(next.now_or_never().context("it waits")?)?;
    stage.close().await
}

/// A turn is not for as long as its reader likes: after the longest time the answer breaks off, wherever it is.
#[tokio::test]
async fn an_export_that_takes_too_long_breaks_off_and_gives_the_turn_back() -> Result<()> {
    let stage = Stage::new().await?;
    let mut export = begun(&stage).await?;
    told(export.next().await)?.context("no bytes")?;
    assert_eq!(export.longest, LONGEST);
    export.longest = export.began.elapsed();
    let refused = export.next().await.err().context("it went on")?.error;
    let said = refused.to_string();
    assert_eq!(said, TOOK_TOO_LONG);
    assert_eq!(ApiError::from(refused).code(), ApiErrorCode::RateLimited);
    drop(export);
    let exports = stage.state.exports();
    let line = Haste::default();
    let next = exports.turn(stage.scope.user_id(), &line);
    told(next.now_or_never().context("it waits")?)?;
    stage.close().await
}

/// The page of the fixtures with three threads on it: one with a single comment, and two with three.
async fn with_threads(stage: &Stage) -> Result<(PageId, [zettel_api::ThreadId; 3])> {
    let (a, page) = (&stage.world.a, stage.pages.root);
    let write = Comments::new(&stage.test_db, a);
    let (short, _) = write.thread(page, &a.member, &words("One")).await?;
    let mut long = [short; 2];
    for thread in &mut long {
        (*thread, _) = write.thread(page, &a.owner, &words("First")).await?;
        for answer in ["Second", "Third"] {
            let line = words(answer);
            write.answer((page, *thread), &a.member, &line).await?;
        }
    }
    Ok((page, [short, long[0], long[1]]))
}

/// Takes pieces until the threads of a page are next.
async fn until_threads(export: &mut Export) -> Result<Vec<u8>> {
    let mut taken = Vec::new();
    while !matches!(export.step, Step::Threads(..)) {
        let piece = told(export.next().await)?.context("no page has threads")?;
        taken.extend_from_slice(&piece);
    }
    Ok(taken)
}

/// A thread is read when its turn comes, as a page is, however short it is: what is said in it meanwhile is in
/// the archive, one that is deleted meanwhile is not, and one that is resolved meanwhile is there once, resolved.
#[tokio::test]
async fn a_thread_is_read_when_its_turn_comes() -> Result<()> {
    let stage = Stage::new().await?;
    let (page, [short, deleted, grown]) = with_threads(&stage).await?;
    let (db, a) = (&stage.test_db, &stage.world.a);
    let write = Comments::new(db, a);
    let (alone, _) = write.thread(page, &a.member, &words("Alone")).await?;
    let (asked, _) = write.thread(page, &a.member, &words("Asked")).await?;
    let mut export = begun(&stage).await?;
    let first = until_threads(&mut export).await?;
    let late = words("Said afterwards");
    let late = write.answer((page, grown), &a.owner, &late).await?;
    let answer = words("Answered afterwards");
    let answer = write.answer((page, asked), &a.owner, &answer).await?;
    write.resolve(short, &a.owner).await?;
    for gone in [deleted, alone] {
        let gone = gone.0.to_string();
        db.run("DELETE FROM comments WHERE thread_id = $1::uuid", &[&gone])
            .await?;
        let delete = "DELETE FROM comment_threads WHERE id = $1::uuid";
        assert_eq!(db.run(delete, &[&gone]).await?, 1);
    }

    let entries = rest(&mut export, first.into()).await?;
    let threads = record(&entries, page).context("no page")?.threads;
    let ids: Vec<_> = threads.iter().map(|thread| thread.id).collect();
    assert_eq!(ids, [short, grown, asked]);
    let [resolved, grown, asked] = threads.as_slice() else {
        anyhow::bail!("{threads:?}");
    };
    assert_eq!(resolved.status.state(), ThreadState::Resolved);
    for (thread, last, all) in [(grown, late, 4), (asked, answer, 2)] {
        let comments: Vec<_> = thread.comments.iter().map(|comment| comment.id).collect();
        assert_eq!((comments.last(), comments.len()), (Some(&last), all));
    }
    drop(export);
    stage.close().await
}

/// Whoever loses a page while its threads are on their way gets no further one: the answer breaks off, as it
/// does for the page itself.
#[tokio::test]
async fn whoever_loses_the_page_gets_no_further_thread_of_it() -> Result<()> {
    let stage = Stage::new().await?;
    let (page, _) = with_threads(&stage).await?;
    let mut export = begun(&stage).await?;
    until_threads(&mut export).await?;
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    tree.by(&stage.world.a.owner).trash(page).await?;
    let refused = export.next().await.err().context("it went on")?.error;
    assert_eq!(ApiError::from(refused).code(), ApiErrorCode::NotFound);
    drop(export);
    stage.close().await
}

/// What breaks off an export that has begun, and what its reader is told of it.
type Cut = (fn(&mut Export), ExportEnd);

/// The answer itself cannot say why it broke off, so the server keeps that for whoever began it.
#[tokio::test]
async fn whoever_began_an_export_is_told_why_it_broke_off() -> Result<()> {
    let stage = Stage::new().await?;
    let program = program(&stage).await?;
    let last = stage.state.exports().last().clone();
    assert_eq!(last.of(&stage.scope), LastExport::Never);
    let export = begun(&stage).await?;
    assert!(matches!(last.of(&stage.scope), LastExport::Running { .. }));
    axum::body::to_bytes(export.body(), usize::MAX).await?;
    assert!(matches!(last.of(&stage.scope), LastExport::Whole { .. }));

    let cuts: [Cut; 5] = [
        (|_| {}, ExportEnd::NotTaken),
        (|it| it.longest = Duration::ZERO, ExportEnd::TookTooLong),
        (
            |it| it.kept = Kept::of_nothing(),
            ExportEnd::NotEnoughMemory,
        ),
        (|it| it.archive = None, ExportEnd::ServerFault),
        (|it| it.state.shutdown().cancel(), ExportEnd::ServerStopped),
    ];
    let why = |last: LastExport| match last {
        LastExport::BrokeOff { why, .. } => Some(why),
        LastExport::Never | LastExport::Running { .. } | LastExport::Whole { .. } => None,
    };
    for (cut, expected) in cuts {
        let mut export = of_the_workspace(&stage, &stage.scope).await?;
        cut(&mut export);
        if expected != ExportEnd::NotTaken {
            let taken = axum::body::to_bytes(export.body(), usize::MAX).await;
            assert!(taken.is_err(), "{expected:?}");
        } else {
            drop(export);
        }
        assert_eq!(why(last.of(&stage.scope)), Some(expected));
    }
    // A program of the same person has begun none.
    assert_eq!(last.of(&program), LastExport::Never);
    stage.close().await
}

#[tokio::test]
async fn whoever_loses_what_they_export_is_told_that() -> Result<()> {
    let stage = Stage::new().await?;
    let export = begun(&stage).await?;
    let demote = "UPDATE memberships SET role = 'guest' WHERE role = 'member'";
    stage.test_db.run(demote, &[]).await?;
    let taken = axum::body::to_bytes(export.body(), usize::MAX).await;
    assert!(taken.is_err());
    let last = stage.state.exports().last().of(&stage.scope);
    let LastExport::BrokeOff { why, .. } = last else {
        anyhow::bail!("{last:?}");
    };
    assert_eq!(why, ExportEnd::NotAllowed);
    stage.close().await
}
