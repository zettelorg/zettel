use std::collections::BTreeMap;
use std::io::{Cursor, Read as _};

use anyhow::{Context as _, Result, anyhow};
use futures_util::FutureExt as _;
use zettel_api::{ExportFormat, PageId};
use zettel_export::{Manifest, PageRecord, Why};
use zettel_test_support::fixtures::{BodyWorld, Tree};

use super::super::tree::{Begun, Wanted, begin};
use super::*;
use crate::content::testing::Stage;

fn told<T>(answer: Result<T, AppError>) -> Result<T> {
    answer.map_err(|error| anyhow!(error))
}

/// The export of all that the member can open, which is looked at again before every piece.
async fn begun(stage: &Stage) -> Result<Export> {
    BodyWorld::create(&stage.test_db, &stage.world.a, &stage.pages).await?;
    let (state, scope) = (&stage.state, &stage.scope);
    let turn = told(state.exports().turn(scope.user_id()).await)?;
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
    PageRecord::read(record).ok()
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
        Manifest::read(manifest)?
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

#[tokio::test]
async fn an_export_ends_when_its_reader_is_no_member_any_more() -> Result<()> {
    for (change, is_over) in [
        ("SELECT 1", false),
        // Signed out, removed, disabled.
        ("DELETE FROM sessions", true),
        ("DELETE FROM memberships WHERE role = 'member'", true),
        ("UPDATE users SET disabled_at = now()", true),
    ] {
        let stage = Stage::new().await?;
        let mut export = begun(&stage).await?;
        told(export.next().await)?.context("no bytes")?;
        stage.test_db.run(change, &[]).await?;
        let mut ended = None;
        while ended.is_none() {
            ended = match export.next().await {
                Ok(Some(_)) => None,
                Ok(None) => Some(false),
                Err(error) => Some(matches!(error, AppError::Database(DbError::Refused(_)))),
            };
        }
        assert_eq!(ended, Some(is_over), "{change}");
        drop(export);
        stage.close().await?;
    }
    Ok(())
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
    let left_out = Manifest::read(manifest)?.left_out;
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
    assert!(exports.turn(member).now_or_never().is_none(), "two at once");
    drop(export);
    told(exports.turn(member).now_or_never().context("it waits")?)?;
    stage.close().await
}

/// The queries are for exports that go on for a while, not for every piece.
#[tokio::test]
async fn it_is_looked_at_only_now_and_then() -> Result<()> {
    let stage = Stage::new().await?;
    let mut export = begun(&stage).await?;
    export.look_again = LOOK_AGAIN;
    let first = told(export.next().await)?.context("no bytes")?;
    stage.test_db.run("DELETE FROM sessions", &[]).await?;
    let entries = rest(&mut export, first).await?;
    assert!(entries.contains_key("zettel/export.json"));
    drop(export);
    stage.close().await
}
