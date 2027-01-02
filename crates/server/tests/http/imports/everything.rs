//! The export that has everything, and what becomes of it.

use std::path::Path;

use anyhow::{Context as _, Result};
use zettel_api::{ImportItemState, ImportStatus, ImportedNote, UnlinkedChoice};
use zettel_test_support::trilium::{Expected, everything, picture};

use super::support::Stage;

/// Compares with the committed file, or writes it anew with `ZETTEL_ACCEPT=1`.
pub(super) fn compare(found: &str, name: &str) -> Result<()> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/http/imports");
    let file = folder.join(name);
    if std::env::var_os("ZETTEL_ACCEPT").is_some() {
        std::fs::write(&file, found)?;
    }
    let expected = std::fs::read_to_string(&file).context("ZETTEL_ACCEPT=1 writes it")?;
    for (number, (found, expected)) in found.lines().zip(expected.lines()).enumerate() {
        assert_eq!(found, expected, "line {}", number + 1);
    }
    assert_eq!(found.lines().count(), expected.lines().count());
    Ok(())
}

#[tokio::test]
async fn an_export_with_everything_becomes_exactly_these_pages() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let (import, report) = stage.ready(member, everything()?).await?;
    let start = (stage.pages.team.top(), ["Food"], UnlinkedChoice::Append);
    let started = stage
        .start(member, import, start.0, &start.1, start.2)
        .await?;
    assert_eq!(started.status, 200);
    let ImportStatus::Done {
        root_page_id,
        outcome,
        report: same,
        ..
    } = stage.settled(member, import).await?
    else {
        anyhow::bail!("it did not come to its end");
    };
    assert_eq!(same, report);
    // One was forgotten, and one is a picture that the page shows, kept twice.
    let others = (report.unlinked_attachments, report.copied_attachments);
    assert_eq!(others, (1, 1));
    // All of the export is somewhere.
    let of = |kind: Expected| Expected::count(|it| it == kind);
    let counted = (outcome.imported, outcome.failed, outcome.existing);
    assert_eq!(counted, (of(Expected::Page), of(Expected::Failed), 0));
    assert_eq!(outcome.skipped, report.skipped);
    let all = outcome.imported + outcome.failed + outcome.skipped;
    assert_eq!(all, report.notes_in_export);

    let items = stage.items(member, import, "").await?;
    let mut lines = vec!["What was found in the export, and became no page:".to_owned()];
    for item in &items {
        let ImportedNote::Shown { title, above, .. } = &item.note else {
            anyhow::bail!("{item:?}");
        };
        let above = above.as_deref().unwrap_or("the top");
        let why = match item.state {
            ImportItemState::Imported { .. } | ImportItemState::Failed { .. } => continue,
            ImportItemState::Skipped { reason } => format!("{reason:?}"),
            ImportItemState::Clone { of } => format!("again, it is page {}", of.0),
            ImportItemState::Pending | ImportItemState::Existing { .. } => {
                anyhow::bail!("{item:?}")
            }
        };
        lines.push(format!("{} {title:?} in {above:?}: {why}", item.note_type));
    }
    lines.push("\nWhat the report says that something is about:".to_owned());
    for item in &items {
        let ImportedNote::Shown { title, details, .. } = &item.note else {
            anyhow::bail!("{item:?}");
        };
        for about in details {
            let texts = about
                .texts
                .iter()
                .map(|it| format!("{:?} {}x", it.text, it.count));
            let texts = texts.collect::<Vec<_>>().join(", ");
            lines.push(format!("{title:?}, {:?}: {texts}", about.warning));
        }
    }
    lines.push(String::new());
    lines.extend(picture(&stage.test_db, root_page_id).await?);
    lines.push(String::new());
    compare(&lines.join("\n"), "everything.txt")?;

    // What the run says of a page is what the report has said before, but for files that turn out damaged.
    let told = |warnings: &[zettel_api::WarningTotal]| {
        let damaged = zettel_api::ImportWarning::DamagedFile;
        let warnings = warnings.iter().filter(|it| it.warning != damaged).copied();
        warnings.collect::<Vec<_>>()
    };
    assert_eq!(told(&outcome.warnings), told(&report.warnings));
    let blobs = "SELECT count(*)::text FROM blobs WHERE state <> 'ready'";
    assert_eq!(stage.count(blobs).await?, 0, "the archive is gone");
    stage.end().await
}
