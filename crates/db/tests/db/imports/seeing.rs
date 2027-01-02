//! Who sees what of an import.

use anyhow::Result;
use zettel_api::{
    ImportFile, ImportItemFilter, ImportItemState, ImportSkip, ImportStatus, ImportWarning,
    ImportedNote, ItemOrdinal, PartOf, ReportedLabels, WarningCount,
};
use zettel_db::imports::{NewItem, NewItemState};
use zettel_db::{DbError, Refusal};

use super::support::{Stage, note};

fn shown(title: &str, above: Option<&str>) -> ImportedNote {
    ImportedNote::Shown {
        title: title.to_owned(),
        above: above.map(str::to_owned),
        details: Vec::new(),
    }
}

fn notes() -> [NewItem; 4] {
    let mut skipped = note(1, "b", Some(0));
    skipped.state = NewItemState::Skipped(ImportSkip::UnsupportedType);
    let mut further = note(3, "a", Some(2));
    further.state = NewItemState::CloneOf(ItemOrdinal(0));
    let mut warned = note(2, "c", None);
    warned.warnings = vec![WarningCount {
        warning: ImportWarning::ColorChanged,
        count: 1,
    }];
    [note(0, "a", None), skipped, warned, further]
}

#[tokio::test]
async fn an_admin_sees_that_there_is_an_import_and_not_what_it_is_about() -> Result<()> {
    let stage = Stage::new().await?;
    let people = &stage.world.a;
    let import = stage
        .ready_with(&people.member, &notes(), &["diary"])
        .await?;
    for who in [&people.member, &people.admin, &people.owner] {
        let is_own = who.id == people.member.id;
        let scope = stage.scope(who).await?;
        let listed = stage.db.imports(&scope, PartOf::default()).await?.items;
        assert_eq!(listed, [stage.db.import(&scope, import).await?]);
        assert_eq!(
            listed[0].by.as_ref().map(|by| by.user_id),
            Some(people.member.id)
        );
        let ImportStatus::Ready { report, .. } = &listed[0].status else {
            panic!("{listed:?}");
        };
        assert_eq!(report.labels == ReportedLabels::Private, !is_own);
        let items = stage
            .db
            .import_items(&scope, import, (None, None), PartOf::default())
            .await?
            .items;
        assert_eq!(items.len(), 4);
        let private = items.iter().all(|item| item.note == ImportedNote::Private);
        assert_eq!(private, !is_own);
        let said = format!("{listed:?} {items:?}");
        assert_eq!(said.contains("Title of"), is_own, "{said}");
        assert_eq!(said.contains("diary"), is_own, "{said}");
        assert_eq!(listed[0].file == ImportFile::Private, !is_own);
        assert_eq!(said.contains(".zip"), is_own, "{said}");
    }
    // Whoever is no admin learns nothing of an import of somebody else.
    let theirs = stage.ready(&people.owner, &notes()).await?;
    for (who, hidden) in [(&people.guest, import), (&people.member, theirs)] {
        let scope = stage.scope(who).await?;
        let listed = stage.db.imports(&scope, PartOf::default()).await?.items;
        assert!(listed.iter().all(|import| import.id != hidden));
        let unknown = stage.db.import(&scope, hidden).await;
        assert!(matches!(unknown, Err(DbError::Refused(Refusal::NO_IMPORT))));
        let unknown = stage
            .db
            .import_items(&scope, hidden, (None, None), PartOf::default())
            .await;
        assert!(matches!(unknown, Err(DbError::Refused(Refusal::NO_IMPORT))));
        let cancelled = stage.db.cancel_import(&scope, hidden).await;
        assert!(cancelled.is_err());
    }
    stage.end().await
}

#[tokio::test]
async fn items_say_where_a_note_is_and_come_in_parts() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let import = stage.ready(member, &notes()).await?;
    let scope = stage.scope(member).await?;
    let items = stage
        .db
        .import_items(&scope, import, (None, None), PartOf::default())
        .await?;
    assert_eq!(items.next, None);
    let places: Vec<_> = items.items.iter().map(|item| item.note.clone()).collect();
    assert_eq!(
        places,
        [
            shown("Title of a", None),
            shown("Title of b", Some("Title of a")),
            shown("Title of c", None),
            // The note itself, in its second place.
            shown("Title of a", Some("Title of c")),
        ]
    );
    let skipped = ImportItemState::Skipped {
        reason: ImportSkip::UnsupportedType,
    };
    assert_eq!(items.items[1].state, skipped);
    assert_eq!(
        items.items[3].state,
        ImportItemState::Clone { of: ItemOrdinal(0) }
    );

    let ordinals = async |only, after| {
        let items = stage.db.import_items(&scope, import, only, after).await?;
        let ordinals = items.items.iter().map(|item| item.ordinal.0);
        anyhow::Ok(ordinals.collect::<Vec<_>>())
    };
    let pending = Some(ImportItemFilter::Pending);
    assert_eq!(ordinals((pending, None), PartOf::default()).await?, [0, 2]);
    assert_eq!(
        ordinals((pending, None), PartOf::behind(Some(ItemOrdinal(0)))).await?,
        [2]
    );
    let color = Some(ImportWarning::ColorChanged);
    assert_eq!(ordinals((None, color), PartOf::default()).await?, [2]);
    assert_eq!(
        ordinals((None, Some(ImportWarning::LayoutLost)), PartOf::default()).await?,
        [0; 0]
    );

    let owner = &stage.world.a.owner;
    let many: Vec<_> = (0..501)
        .map(|at| note(at, &format!("n{at}"), None))
        .collect();
    let import = stage.ready(owner, &many).await?;
    let scope = stage.scope(owner).await?;
    let first = stage
        .db
        .import_items(&scope, import, (None, None), PartOf::default())
        .await?;
    assert_eq!(
        (first.items.len(), first.next),
        (500, Some(ItemOrdinal(499)))
    );
    let last = stage
        .db
        .import_items(&scope, import, (None, None), PartOf::behind(first.next))
        .await?;
    assert_eq!((last.items.len(), last.next), (1, None));
    stage.end().await
}

#[tokio::test]
async fn imports_come_in_parts_newest_first() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let last = stage.ready(member, &notes()).await?;
    let old = "INSERT INTO imports (workspace_id, id, status, file_name, created_by)
               SELECT workspace_id, ('00000000-0000-7000-8000-' || lpad(n::text, 12, '0'))::uuid,
                      'cancelled', 'old.zip', created_by FROM imports, generate_series(1, 200) AS n";
    stage.test_db.run(old, &[]).await?;
    let scope = stage.scope(member).await?;
    let (mut found, mut sizes, mut after) = (Vec::new(), Vec::new(), None);
    loop {
        let part = stage.db.imports(&scope, PartOf::behind(after)).await?;
        sizes.push(part.items.len());
        found.extend(part.items.into_iter().map(|import| import.id));
        after = part.next;
        if after.is_none() {
            break;
        }
    }
    assert_eq!(sizes, [100, 100, 1]);
    assert_eq!(found[0], last);
    assert!(found.is_sorted_by(|newer, older| newer.0 > older.0));
    stage.end().await
}

/// What is lost of a further place of a note is in the report and in the result, though it gets no page.
#[tokio::test]
async fn what_is_said_of_a_further_place_counts() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let mut again = note(1, "a", None);
    again.state = NewItemState::CloneOf(ItemOrdinal(0));
    let warning = ImportWarning::PrefixLeftOut;
    again.warnings = vec![zettel_api::WarningCount { warning, count: 1 }];
    let items = [note(0, "a", None), again];
    let import = stage.ready(member, &items).await?;
    let told = |all: &[zettel_api::WarningTotal]| -> Vec<_> {
        all.iter().map(|it| (it.warning, it.count)).collect()
    };
    let ImportStatus::Ready { report, .. } = stage.import(member, import).await?.status else {
        anyhow::bail!("it is not ready");
    };
    assert_eq!(told(&report.warnings), [(warning, 1)]);
    stage.run(member, import, &items).await?;
    let ImportStatus::Done { outcome, .. } = stage.import(member, import).await?.status else {
        anyhow::bail!("it is not done");
    };
    assert_eq!(told(&outcome.warnings), [(warning, 1)]);
    stage.end().await
}
