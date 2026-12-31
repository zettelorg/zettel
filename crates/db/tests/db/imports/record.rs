//! What is kept of an export, and what it counts.

use anyhow::Result;
use zettel_api::{ApiErrorCode, ImportLeft, ImportStatus};
use zettel_db::imports::Progress;

use super::support::{Stage, note};
use crate::support::refused_as;

const CHARGED: &str = "SELECT charged_bytes::text FROM workspace_storage";
const KEPT: &str = "SELECT source_id FROM import_items WHERE raw IS NOT NULL ORDER BY 1";

#[tokio::test]
async fn it_counts_until_somebody_deletes_it_and_the_pages_are_found_all_the_same() -> Result<()> {
    let stage = Stage::new().await?;
    let (member, admin) = (&stage.world.a.member, &stage.world.a.admin);
    let mut items = [note(0, "a", None), note(1, "b", None)];
    // Characters that a database would not compress.
    let long = (0..130_000_u32).map(|it| it.wrapping_mul(2_654_435_761).to_string());
    items[0].raw = Some(format!("{{\"long\": \"{}\"}}", long.collect::<String>()));
    let import = stage.ready(member, &items).await?;
    let scope = stage.scope(member).await?;
    let refused = stage.db.delete_import_record(&scope, import).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Conflict));
    // The archive counts 64 KiB.
    assert_eq!(
        stage.texts(CHARGED).await?,
        [(65_536 + (2 << 20)).to_string()]
    );
    stage.run(member, import, &items).await?;
    assert_eq!(stage.texts(CHARGED).await?, [(2 << 20).to_string()]);
    let mib = async || {
        let status = stage.import(member, import).await?.status;
        let ImportStatus::Done { report, .. } = status else {
            anyhow::bail!("{status:?}");
        };
        Ok(report.record_mib)
    };
    assert_eq!(mib().await?, 2);

    let elsewhere = stage.scope(&stage.world.a.guest).await?;
    let refused = stage.db.delete_import_record(&elsewhere, import).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Forbidden));
    let scope = stage.scope(admin).await?;
    for _ in 0..2 {
        stage.db.delete_import_record(&scope, import).await?;
        assert_eq!(stage.texts(CHARGED).await?, ["0"], "at once");
    }
    assert_eq!(mib().await?, 0);
    assert_eq!(stage.texts(KEPT).await?, ["a", "b"], "it goes in steps");
    let job = stage.job().await?;
    assert_eq!(stage.db.clear_import_record(&job).await?, Progress::Over);
    assert!(stage.texts(KEPT).await?.is_empty());
    assert!(stage.db.claim_import(&stage.writer).await?.is_none());

    // The pages are known as before, and what was deleted comes along again.
    let again = stage.ready(member, &items).await?;
    stage.run(member, again, &items).await?;
    let ImportStatus::Done { outcome, .. } = stage.import(member, again).await?.status else {
        panic!("it is not done");
    };
    assert_eq!((outcome.imported, outcome.existing), (0, 2));
    let with_page = "SELECT source_id FROM import_items n JOIN pages p ON p.id = n.page_id
                      WHERE raw IS NOT NULL ORDER BY 1";
    assert_eq!(stage.texts(with_page).await?, ["a", "b"]);
    stage.end().await
}

#[tokio::test]
async fn nothing_is_kept_of_what_was_not_started() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let import = stage.ready(member, &[note(0, "a", None)]).await?;
    let scope = stage.scope(member).await?;
    stage.db.cancel_import(&scope, import).await?;
    assert_eq!(stage.texts(CHARGED).await?, ["0"]);
    stage.end().await
}

/// Of an export of Zettel nothing is kept, and nobody is asked to delete it.
#[tokio::test]
async fn one_that_was_stopped_says_whether_something_is_kept_of_it() -> Result<()> {
    for (raw, mib) in [(Some("{\"x\": 1}"), 1), (None, 0)] {
        let stage = Stage::new().await?;
        let member = &stage.world.a.member;
        let mut items = [note(0, "a", None)];
        items[0].raw = raw.map(str::to_owned);
        let import = stage.ready(member, &items).await?;
        stage.started(member, import).await?;
        let scope = stage.scope(member).await?;
        stage.db.cancel_import(&scope, import).await?;
        let kept = async || {
            let status = stage.import(member, import).await?.status;
            let ImportStatus::Cancelled {
                left: ImportLeft::Pages { record_mib, .. },
            } = status
            else {
                anyhow::bail!("{status:?}");
            };
            Ok(record_mib)
        };
        assert_eq!(kept().await?, mib, "{raw:?}");
        stage.db.delete_import_record(&scope, import).await?;
        assert_eq!(kept().await?, 0);
        stage.end().await?;
    }
    Ok(())
}
