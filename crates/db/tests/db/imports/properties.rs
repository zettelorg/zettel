//! Databases and values of an import that ends anywhere, whose steps come twice, and while others change what is there.

use std::collections::BTreeSet;
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use tokio::sync::broadcast::Receiver;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, AccessListId, BlockColor, Grantee, ImportId, ImportItemState, ImportStatus,
    ImportWarning as W, NewPropertyKind, PageId, PartOf, PropertyId, ViewId, ViewSetup,
};
use zettel_db::imports::{
    ImportJob, ImportedCell, ImportedColumn, ImportedDatabase, ImportedOption, ImportedPage,
    ImportedProperties, ImportedProperty, ImportedValue, ImportedView, NewItem, Origin,
    PageOutcome, Progress, ValueOf,
};
use zettel_db::{Committed, WorkspaceSignal};
use zettel_test_support::fixtures::{Actor, Tree, paragraph};

use super::support::{Stage, note, page_of, text};

/// All that people read of properties here, by names.
const ALL: &str = "
    SELECT 'value of ' || p.title || ': ' || t.name || ' ' || coalesce(o.name, v.text_value, target.title)
      FROM property_values v JOIN pages p ON p.id = v.page_id JOIN properties t ON t.id = v.property_id
      LEFT JOIN property_options o ON o.id = v.option_id LEFT JOIN pages target ON target.id = v.target_page_id
    UNION ALL SELECT 'column of ' || p.title || ': ' || t.name || coalesce(' to ' || target.title, '')
      FROM database_columns c JOIN pages p ON p.id = c.database_id JOIN properties t ON t.id = c.property_id
      LEFT JOIN pages target ON target.id = t.points_at
    UNION ALL SELECT 'view of ' || p.title || ': ' || v.name FROM database_views v JOIN pages p ON p.id = v.database_id
    UNION ALL SELECT 'waits: ' || values_ahead::text FROM import_items i JOIN imports g ON g.id = i.import_id
               WHERE values_ahead <> '[]' AND g.status = 'done'
     ORDER BY 1";

/// What a column of a database is called in every import: it is made of the id of the page.
fn own(database: PageId, nth: u128) -> PropertyId {
    PropertyId(Uuid::from_u128(database.0.as_u128() ^ (nth << 8)))
}

fn property(id: PropertyId, name: &str, kind: NewPropertyKind) -> Result<ImportedProperty> {
    Ok(ImportedProperty {
        id,
        name: name.to_owned().try_into()?,
        kind,
        options: Vec::new(),
        relates_to: None,
        origin: Origin::Workspace,
    })
}

fn option(name: &str) -> Result<ImportedOption> {
    Ok(ImportedOption {
        name: name.to_owned().try_into()?,
        color: BlockColor::Blue,
    })
}

/// What the page with this number has, where the pages are these: one that was a row once, the garden with its row, and the
/// house. The first names what comes later, and both databases offer the rows of each other.
fn has(nth: usize, pages: &[PageId], effort: PropertyId) -> Result<ImportedProperties> {
    let [_, garden, seeds, house] = *pages else {
        bail!("{pages:?}");
    };
    let of_garden = |nth, cell| ImportedValue {
        of: ValueOf::Column {
            id: own(garden, nth),
            database: garden,
        },
        cell,
    };
    let effort = property(effort, "Effort", NewPropertyKind::Text)?;
    let database = |page: PageId, other: PageId| -> Result<ImportedDatabase> {
        let mut goes_with = property(own(page, 1), "Goes with", NewPropertyKind::Relation)?;
        goes_with.relates_to = Some(other);
        let mut status = property(own(page, 2), "Status", NewPropertyKind::Select)?;
        status.options = vec![option("Doing")?, option("Done")?];
        Ok(ImportedDatabase {
            columns: vec![
                ImportedColumn::Own(goes_with),
                ImportedColumn::Own(status),
                ImportedColumn::Shared(effort.clone()),
            ],
            views: vec![ImportedView {
                id: ViewId::generate(),
                name: "All".to_owned().try_into()?,
                setup: ViewSetup::default(),
                folded: Vec::new(),
            }],
        })
    };
    let much = ImportedValue {
        of: ValueOf::Shared(effort.clone()),
        cell: ImportedCell::Text("Much".to_owned().try_into()?),
    };
    Ok(match nth {
        0 => ImportedProperties {
            database: None,
            values: vec![
                of_garden(1, ImportedCell::Pages(vec![seeds, house])),
                of_garden(2, ImportedCell::Select(option("Done")?)),
            ],
        },
        1 => ImportedProperties {
            database: Some(database(garden, house)?),
            values: Vec::new(),
        },
        2 => ImportedProperties {
            database: None,
            values: vec![of_garden(1, ImportedCell::Pages(vec![garden, house])), much],
        },
        _ => ImportedProperties {
            database: Some(database(house, garden)?),
            values: vec![much],
        },
    })
}

fn four() -> [NewItem; 4] {
    [
        note(0, "Before", None),
        note(1, "Garden", None),
        note(2, "Seeds", Some(1)),
        note(3, "House", None),
    ]
}

/// The next of the four pages, at most so many.
async fn next(
    stage: &Stage,
    (job, root): (&ImportJob, PageId),
    effort: PropertyId,
    most: u16,
) -> Result<Vec<ImportedPage>> {
    let places = stage.db.import_places(job).await?.places;
    let pages: Vec<PageId> = places.iter().map(|place| place.page).collect();
    let mut made = Vec::new();
    for pending in stage.db.pending_notes(job, most).await? {
        let place = places.iter().find(|it| it.ordinal == pending.ordinal);
        let place = place.context("no place")?;
        let nth = usize::try_from(place.ordinal.0)?;
        let above = place
            .parent
            .and_then(|it| pages.get(it.0 as usize).copied());
        let item = &four()[nth];
        made.push(ImportedPage {
            ordinal: place.ordinal,
            above: above.into_iter().chain([root]).collect(),
            text: text(place.page, &item.title, vec![paragraph(&item.title)])?,
            goes_on: Vec::new(),
            tags: Vec::new(),
            properties: has(nth, &pages, effort)?,
            outcome: PageOutcome::Imported,
            warnings: Vec::new(),
        });
    }
    Ok(made)
}

/// Starts an import, and makes so many pages of it, one after the other.
async fn begun(
    stage: &Stage,
    who: &Actor,
    (effort, most): (PropertyId, usize),
) -> Result<(ImportJob, PageId)> {
    let import = stage.ready(who, &four()).await?;
    let (job, root) = stage.started(who, import).await?;
    for _ in 0..most {
        let pages = next(stage, (&job, root), effort, 1).await?;
        // A step whose answer was lost is done again.
        for _ in 0..2 {
            let made = stage.db.commit_import_pages(&stage.writer, &job, &pages);
            assert_eq!(made.await?, Progress::Stored);
        }
    }
    Ok((job, root))
}

async fn whole(stage: &Stage) -> Result<ImportId> {
    let member = &stage.world.a.member;
    let (job, _) = begun(stage, member, (PropertyId::generate(), 4)).await?;
    stage.end_run(&job).await?;
    Ok(job.import_id())
}

async fn warnings(stage: &Stage, import: ImportId) -> Result<Vec<(W, u32)>> {
    let status = stage.import(&stage.world.a.member, import).await?.status;
    let ImportStatus::Done { outcome, .. } = status else {
        bail!("{status:?}");
    };
    let warnings = outcome.warnings.into_iter();
    Ok(warnings.map(|it| (it.warning, it.count)).collect())
}

/// **Wherever it ends, the next one completes it**, and what both have made is what one of them makes.
#[tokio::test]
async fn an_import_that_ends_anywhere_is_completed_by_the_next_one() -> Result<()> {
    let stage = Stage::new().await?;
    let import = whole(&stage).await?;
    assert_eq!(warnings(&stage, import).await?, []);
    let expected = stage.texts(ALL).await?;
    let of = |line: &str| expected.iter().filter(|it| it.contains(line)).count();
    assert_eq!(
        (of("value of"), of("column of"), of("view of"), of("waits")),
        (7, 6, 2, 0),
        "{expected:?}"
    );
    assert_eq!(of("Goes with to Title of"), 2, "{expected:?}");
    stage.end().await?;

    for made in 0..=4 {
        let mut stage = Stage::new().await?;
        let effort = PropertyId::generate();
        let (job, _) = begun(&stage, &stage.world.a.member, (effort, made)).await?;
        let scope = stage.scope(&stage.world.a.member).await?;
        stage.db.cancel_import(&scope, job.import_id()).await?;
        if made % 2 == 0 {
            stage = stage.restarted().await?;
        }
        stage.settle_links().await?;
        let import = whole(&stage).await?;
        // The one before has pages that name some that only this one has made.
        stage.settle_links().await?;
        assert_eq!(stage.texts(ALL).await?, expected, "after {made}");
        assert_eq!(warnings(&stage, import).await?, [], "after {made}");
        stage.end().await?;
    }
    Ok(())
}

/// Whoever gives a property another name while the import runs keeps it, and there is no second one. One that they delete is
/// not made again.
#[tokio::test]
async fn a_property_that_is_changed_meanwhile_stays_that_one() -> Result<()> {
    for (change, names, told) in [
        (
            "UPDATE properties SET name = 'Size' WHERE name = 'Effort'",
            vec!["Size"],
            vec![],
        ),
        (
            "WITH gone AS (DELETE FROM database_columns c USING properties t WHERE t.id = c.property_id AND t.name = 'Effort')
             UPDATE properties SET deleted_at = now() WHERE name = 'Effort'",
            vec![],
            // A value on the row, one on the house, and the column there.
            vec![(W::PropertiesLeftOut, 3)],
        ),
    ] {
        let stage = Stage::new().await?;
        let effort = PropertyId::generate();
        let (job, root) = begun(&stage, &stage.world.a.member, (effort, 2)).await?;
        stage.test_db.run(change, &[]).await?;
        let rest = next(&stage, (&job, root), effort, 4).await?;
        let made = stage.db.commit_import_pages(&stage.writer, &job, &rest);
        assert_eq!(made.await?, Progress::Stored);
        stage.end_run(&job).await?;
        let there = "SELECT name FROM properties WHERE database_id IS NULL AND deleted_at IS NULL AND role IS NULL";
        assert_eq!(stage.texts(there).await?, names);
        assert_eq!(warnings(&stage, job.import_id()).await?, told);
        stage.end().await?;
    }
    Ok(())
}

/// Nobody waits for ever, and nobody is left without a word.
#[tokio::test]
async fn what_never_comes_is_told_when_the_import_ends() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let import = stage.ready(member, &four()).await?;
    let (job, root) = stage.started(member, import).await?;
    let mut pages = next(&stage, (&job, root), PropertyId::generate(), 1).await?;
    let nowhere = PageId::generate();
    let page = pages.first_mut().context("no page")?;
    let mut offers = property(PropertyId::generate(), "Offers", NewPropertyKind::Relation)?;
    offers.relates_to = Some(nowhere);
    let value = |database, cell| ImportedValue {
        of: ValueOf::Column {
            id: PropertyId::generate(),
            database,
        },
        cell,
    };
    page.properties.values = vec![
        ImportedValue {
            of: ValueOf::Shared(offers),
            cell: ImportedCell::Pages(vec![nowhere, page.text.page]),
        },
        value(nowhere, ImportedCell::Ticked),
        // It is a page, and no database.
        value(stage.pages.child, ImportedCell::Ticked),
    ];
    let made = stage.db.commit_import_pages(&stage.writer, &job, &pages);
    assert_eq!(made.await?, Progress::Stored);
    let scope = stage.scope(member).await?;
    let items = stage
        .db
        .import_items(&scope, import, (None, None), PartOf::default());
    let items = items.await?.items;
    let first = items.first().context("no item")?;
    assert!(matches!(first.state, ImportItemState::Imported { .. }));
    let told = |of: &zettel_api::ImportItem| -> Vec<_> {
        of.warnings
            .iter()
            .map(|it| (it.warning, it.count))
            .collect()
    };
    assert_eq!(told(first), [(W::PropertiesLeftOut, 1)]);
    stage.end_run(&job).await?;
    let items = stage
        .db
        .import_items(&scope, import, (None, None), PartOf::default());
    let items = items.await?.items;
    assert_eq!(
        told(items.first().context("no item")?),
        [(W::RelationsLeftOut, 2), (W::PropertiesLeftOut, 2)]
    );
    let ahead = "SELECT count(*)::text FROM import_items WHERE values_ahead <> '[]'";
    assert_eq!(stage.texts(ahead).await?, ["0"]);
    stage.end().await
}

/// Whoever has become a guest since makes no property of the workspace, and does not hear which ones it has.
#[tokio::test]
async fn a_guest_brings_no_property_of_the_workspace() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let (job, root) = begun(&stage, member, (PropertyId::generate(), 0)).await?;
    // They can still write where it goes.
    let guest = "WITH g AS (INSERT INTO access_grants (workspace_id, access_list_id, user_id, level)
                   SELECT workspace_id, access_list_id, $1::uuid, 40 FROM pages WHERE id = $2::uuid)
                 UPDATE memberships SET role = 'guest' WHERE user_id = $1::uuid AND workspace_id = (SELECT workspace_id FROM pages WHERE id = $2::uuid)";
    let (who, page) = (member.id.0.to_string(), root.0.to_string());
    stage.test_db.run(guest, &[&who, &page]).await?;
    let pages = next(&stage, (&job, root), PropertyId::generate(), 4).await?;
    let made = stage.db.commit_import_pages(&stage.writer, &job, &pages);
    assert_eq!(made.await?, Progress::Stored);
    let there = "SELECT count(*)::text FROM properties WHERE database_id IS NULL";
    assert_eq!(stage.texts(there).await?, ["0"]);
    let columns = "SELECT count(*)::text FROM database_columns";
    assert_eq!(stage.texts(columns).await?, ["4"]);
    stage.end().await
}

/// A new note at the top with these values.
fn beside(item: &NewItem, root: PageId, values: Vec<ImportedValue>) -> Result<ImportedPage> {
    let mut page = page_of(item, &[root])?;
    page.properties.values = values;
    Ok(page)
}

/// What is right below a database is a row, and more of its text is none.
#[tokio::test]
async fn the_rest_of_the_text_of_a_database_is_no_row() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let import = stage.ready(member, &four()).await?;
    let (job, root) = stage.started(member, import).await?;
    let mut pages = next(&stage, (&job, root), PropertyId::generate(), 4).await?;
    for (page, title) in pages.iter_mut().zip(["Before (2)", "Garden (2)"]) {
        let rest = text(PageId::generate(), title, vec![paragraph(title)])?;
        page.goes_on.push(rest);
    }
    let made = stage.db.commit_import_pages(&stage.writer, &job, &pages);
    assert_eq!(made.await?, Progress::Stored);
    let below = "SELECT p.title || ' in ' || above.title FROM pages p JOIN pages above ON above.id = p.parent_id
                  WHERE p.title LIKE '%(2)' OR above.title LIKE '%Garden' ORDER BY 1";
    assert_eq!(
        stage.texts(below).await?,
        [
            "Before (2) in Title of Before",
            "Garden (2) in Imported from Trilium",
            "Title of Seeds in Title of Garden"
        ]
    );
    stage.end().await
}

/// The databases that are named where something is new about a property, each with its list.
fn databases_told(signals: &mut Receiver<Arc<Committed>>) -> Vec<(PageId, AccessListId)> {
    let mut told = Vec::new();
    while let Ok(committed) = signals.try_recv() {
        let Committed::Workspace { signals, .. } = &*committed else {
            continue;
        };
        for signal in signals {
            if let WorkspaceSignal::PropertiesChanged {
                databases, lists, ..
            } = signal
            {
                assert!(databases.iter().all(|(_, list)| lists.contains(list)));
                told.extend(databases.iter().copied());
            }
        }
    }
    told
}

/// An option is for whoever may edit the database, by an import as by hand.
#[tokio::test]
async fn whoever_only_reads_a_database_gives_it_no_option() -> Result<()> {
    for (level, options, told) in [
        (
            AccessLevel::View,
            "Doing, Done",
            vec![(W::PropertiesLeftOut, 1)],
        ),
        (
            AccessLevel::Edit,
            "Doing, Done, New",
            vec![(W::OptionAdded, 1)],
        ),
    ] {
        let stage = Stage::new().await?;
        whole(&stage).await?;
        let member = &stage.world.a.member;
        let tree = Tree::new(&stage.test_db, &stage.world.a);
        let garden = "SELECT id::text FROM pages WHERE title = 'Title of Garden'";
        let garden = stage.texts(garden).await?.concat().parse()?;
        let garden = PageId(garden);
        // Its row would have the list of the garden as well.
        let row = "DELETE FROM pages WHERE title = 'Title of Seeds'";
        stage.test_db.run(row, &[]).await?;
        let list = tree.restrict(garden).await?;
        let alone = Grantee::User { user_id: member.id };
        tree.grant(list, alone, level).await?;

        let items = [
            note(0, "Garden", None),
            note(1, "New", None),
            note(2, "Old", None),
        ];
        let import = stage.ready(member, &items).await?;
        let (job, root) = stage.started(member, import).await?;
        let of_garden = |name: &str| -> Result<ImportedValue> {
            Ok(ImportedValue {
                of: ValueOf::Column {
                    id: own(garden, 2),
                    database: garden,
                },
                cell: ImportedCell::Select(option(name)?),
            })
        };
        let pages = [
            beside(&items[1], root, vec![of_garden("New")?])?,
            beside(&items[2], root, vec![of_garden("DONE")?])?,
        ];
        let mut signals = stage.db.signals();
        let made = stage.db.commit_import_pages(&stage.writer, &job, &pages);
        assert_eq!(made.await?, Progress::Stored);
        // Somebody can have the garden open, and read none of these pages.
        let expected = (level == AccessLevel::Edit).then_some((garden, list));
        assert_eq!(databases_told(&mut signals), Vec::from_iter(expected));
        stage.end_run(&job).await?;
        let there = "SELECT string_agg(o.name, ', ' ORDER BY o.position) FROM property_options o
                       JOIN properties t ON t.id = o.property_id JOIN pages p ON p.id = t.database_id WHERE p.title = 'Title of Garden'";
        assert_eq!(stage.texts(there).await?, [options], "{level:?}");
        assert_eq!(warnings(&stage, import).await?, told, "{level:?}");
        let old = "SELECT o.name FROM property_values v JOIN pages p ON p.id = v.page_id
                     JOIN property_options o ON o.id = v.option_id WHERE p.title = 'Title of Old'";
        assert_eq!(stage.texts(old).await?, ["Done"]);
        stage.end().await?;
    }
    Ok(())
}

/// A relation to a hundred pages is as much work as a hundred links, and others wait meanwhile.
#[tokio::test]
async fn a_step_takes_on_no_more_than_it_can_carry() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let items = [
        note(0, "One", None),
        note(1, "Two", None),
        note(2, "Three", None),
    ];
    let import = stage.ready(member, &items).await?;
    let (job, root) = stage.started(member, import).await?;
    let relations = (0..60).map(|nth| {
        let id = PropertyId::generate();
        property(id, &format!("Relation {nth}"), NewPropertyKind::Relation)
    });
    let relations: Vec<_> = relations.collect::<Result<_>>()?;
    let mut pages = Vec::new();
    for item in &items {
        let values = relations.iter().map(|relation| ImportedValue {
            of: ValueOf::Shared(relation.clone()),
            cell: ImportedCell::Pages((0..100).map(|_| PageId::generate()).collect()),
        });
        pages.push(beside(item, root, values.collect())?);
    }
    let made = stage.db.commit_import_pages(&stage.writer, &job, &pages);
    assert_eq!(made.await?, Progress::Stored);
    let (mut steps, mut last) = (Vec::new(), None);
    while let Some(linked) = stage.db.link_import_pages(&job, last).await? {
        steps.push(linked.0);
        last = Some(linked);
    }
    assert_eq!(steps, [0, 1, 2]);
    stage.end().await
}

/// The page is there and names what never came. Whoever imports it once more is told that as well, as of a link.
#[tokio::test]
async fn what_an_earlier_import_waits_for_is_told_by_the_next_one() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let (job, _) = begun(&stage, member, (PropertyId::generate(), 1)).await?;
    let scope = stage.scope(member).await?;
    stage.db.cancel_import(&scope, job.import_id()).await?;
    stage.settle_links().await?;
    // This export has nothing but that page.
    let items = [note(0, "Before", None)];
    let import = stage.ready(member, &items).await?;
    stage.run(member, import, &items).await?;
    assert_eq!(
        warnings(&stage, import).await?,
        // Two pages, and two properties of a database that is not there.
        [(W::RelationsLeftOut, 2), (W::PropertiesLeftOut, 2)]
    );
    // Once everything is there, there is nothing to tell.
    stage.settle_links().await?;
    whole(&stage).await?;
    stage.settle_links().await?;
    let import = stage.ready(member, &four()).await?;
    stage.run(member, import, &four()).await?;
    assert_eq!(warnings(&stage, import).await?, []);
    stage.end().await
}

/// Somebody can have a page open that gets the rest of its values.
#[tokio::test]
async fn whoever_has_the_page_open_is_told_of_what_has_waited() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let (job, _) = begun(&stage, member, (PropertyId::generate(), 4)).await?;
    let mut signals = stage.db.signals();
    stage.link(&job).await?;
    let (mut pages, mut databases) = (BTreeSet::new(), BTreeSet::new());
    while let Ok(committed) = signals.try_recv() {
        let Committed::Workspace { signals, .. } = &*committed else {
            continue;
        };
        for signal in signals {
            if let WorkspaceSignal::Values { page_ids, .. } = signal {
                pages.extend(page_ids.iter().copied());
            } else if let WorkspaceSignal::PropertiesChanged {
                databases: some, ..
            } = signal
            {
                databases.extend(some.iter().map(|(page, _)| *page));
            }
        }
    }
    let titles = async |ids: BTreeSet<&PageId>| -> Result<Vec<String>> {
        let mut titles = Vec::new();
        for id in ids {
            let sql = "SELECT title FROM pages WHERE id = $1::uuid";
            let title = stage.test_db.texts(sql, &[&id.0.to_string()]).await?;
            titles.extend(title.into_iter().flatten());
        }
        titles.sort();
        Ok(titles)
    };
    let waited = ["Title of Before", "Title of Seeds"];
    assert_eq!(titles(pages.iter().collect()).await?, waited);
    // The garden offers the rows of the house now, which was made after it.
    assert_eq!(
        titles(databases.iter().collect()).await?,
        ["Title of Garden"]
    );
    stage.end().await
}
