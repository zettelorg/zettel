//! What the warnings about a note are about: pieces of private notes.

use anyhow::Result;
use zettel_api::{
    ImportId, ImportStatus, ImportWarning, ImportedNote, PartOf, WarningCount, WarningDetails,
    WarningText,
};
use zettel_db::imports::{NewItem, ReadNote};
use zettel_test_support::fixtures::Actor;

use super::support::{Stage, note, read_note};

const REMOVED: ImportWarning = ImportWarning::LinkRemoved;

/// A note with so many links that were removed, of which these are known.
fn lacks(item: &NewItem, count: u32, texts: &[&str]) -> ReadNote {
    let texts = texts.iter().map(|text| WarningText {
        text: (*text).to_owned(),
        count: 1,
    });
    ReadNote {
        warnings: vec![WarningCount {
            warning: REMOVED,
            count,
        }],
        details: vec![(REMOVED, texts.collect())],
        ..read_note(item)
    }
}

/// What `who` sees of the details of each note. `None`: that the note is private.
async fn seen(
    stage: &Stage,
    who: &Actor,
    import: ImportId,
) -> Result<Vec<Option<Vec<WarningDetails>>>> {
    let scope = stage.scope(who).await?;
    let items = stage
        .db
        .import_items(&scope, import, (None, None), PartOf::default());
    let notes = items.await?.items.into_iter().map(|item| match item.note {
        ImportedNote::Shown { details, .. } => Some(details),
        ImportedNote::Private => None,
    });
    Ok(notes.collect())
}

#[tokio::test]
async fn whoever_imports_sees_them_until_the_record_is_deleted() -> Result<()> {
    let stage = Stage::new().await?;
    let (member, admin) = (&stage.world.a.member, &stage.world.a.admin);
    let mut item = note(0, "a", None);
    item.raw = None;
    let items = [item];
    let read = [lacks(&items[0], 5, &["file:///secret", "odd:b"])];
    let import = stage.ready_from(member, (&items, &read), &[]).await?;
    let all = |more| {
        [Some(vec![WarningDetails {
            warning: REMOVED,
            texts: read[0].details[0].1.clone(),
            more,
        }])]
    };
    assert_eq!(seen(&stage, member, import).await?, all(3));
    assert_eq!(seen(&stage, admin, import).await?, [None]);

    // The pages that are made here count no warnings.
    stage.run(member, import, &items).await?;
    assert_eq!(seen(&stage, member, import).await?, all(0));
    // They count for the workspace, and so somebody can delete them, also of an export without any other record.
    let charged = "SELECT charged_bytes::text FROM workspace_storage";
    assert_eq!(stage.texts(charged).await?, ["65536"]);
    let scope = stage.scope(member).await?;
    stage.db.delete_import_record(&scope, import).await?;
    assert_eq!(stage.texts(charged).await?, ["0"]);
    assert_eq!(
        seen(&stage, member, import).await?,
        [Some(vec![])],
        "at once"
    );
    let job = stage.job().await?;
    let _over = stage.db.clear_import_record(&job).await?;
    let kept = "SELECT details::text FROM import_items WHERE details <> '[]'";
    assert!(stage.texts(kept).await?.is_empty());
    assert!(stage.db.claim_import(&stage.writer).await?.is_none());
    stage.end().await
}

/// A file can be made so that every note has as many as there may be.
#[tokio::test]
async fn an_import_keeps_only_so_many() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let items: Vec<NewItem> = (0..400)
        .map(|at| note(at, &format!("n{at}"), None))
        .collect();
    let texts: Vec<String> = (0..20)
        .map(|at| format!("{at}{}", "\u{1F332}".repeat(198)))
        .collect();
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    let read: Vec<ReadNote> = items.iter().map(|item| lacks(item, 20, &texts)).collect();
    let import = stage.ready_from(member, (&items, &read), &[]).await?;
    let weight = "SELECT coalesce(sum(octet_length(details::text)), 0)::text FROM import_items WHERE details <> '[]'";
    let weight: u64 = stage.texts(weight).await?[0].parse()?;
    assert!((3 << 20..5 << 20).contains(&weight), "{weight}");
    // All are counted, and the first ones say what they are about.
    let seen = seen(&stage, member, import).await?;
    assert_eq!(seen.len(), 400);
    assert_eq!(seen[0].as_ref().map(|it| it[0].texts.len()), Some(20));
    assert_eq!(seen[399].as_ref().map(Vec::len), Some(0));
    let ImportStatus::Ready { report, .. } = stage.import(member, import).await?.status else {
        anyhow::bail!("it is not ready");
    };
    assert_eq!(report.warnings[0].count, 8_000);
    assert!(
        (1..=6).contains(&report.record_mib),
        "{}",
        report.record_mib
    );
    stage.end().await
}
