//! Databases, their columns and views, and what pages have values of: out of one workspace and into another one.

mod archive;
mod dice;
mod limits;
mod others;
mod picture;

use anyhow::{Result, ensure};
use proptest::prelude::*;
use proptest::test_runner::{Config, TestCaseError, TestRunner};
use serde_json::json;
use zettel_api::{ImportStatus, ImportWarning as W, ParentRef};
use zettel_test_support::fixtures::{DatabaseWorld, Tree};

use self::dice::Dice;
use self::picture::{Picture, picture};
use super::from_zettel::{export, run, upload};
use super::support::Stage;

/// Brings an archive into the second workspace, below a page of its own, and says what an export of that has then, and what the
/// report says of the pages.
async fn there(
    stage: &Stage,
    into: ParentRef,
    zip: Vec<u8>,
) -> Result<(Vec<u8>, Picture, Vec<(W, u32)>)> {
    let both = &stage.world.both;
    let import = upload(stage, both, zip).await?;
    let (root, done) = run(stage, both, &import, into).await?;
    let ImportStatus::Done { outcome, .. } = done.status else {
        anyhow::bail!("{done:?}");
    };
    ensure!(outcome.failed == 0, "{outcome:?}");
    let of = format!("/pages/{}", root.0);
    let zip = export(stage, both, stage.world.b.id, &of).await?;
    let picture = picture(&zip)?;
    let told = outcome.warnings.iter().map(|it| (it.warning, it.count));
    Ok((zip, picture, told.collect()))
}

/// A place in the second workspace.
async fn somewhere(stage: &Stage) -> Result<ParentRef> {
    let both = &stage.world.both;
    let tree = Tree::new(&stage.test_db, &stage.world.b).by(both);
    Ok(tree.private_space(both).await?.top())
}

/// **The way out and back in**, as people have it: a database with a column of every kind, views, and rows, and pages beside it
/// with values of the workspace's own properties.
#[tokio::test]
async fn databases_come_back_as_they_were() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, both) = (&stage.test_db, &stage.world.a, &stage.world.both);
    DatabaseWorld::create(db, a, &stage.pages).await?;
    // Whoever imports it stands in a value of their own.
    db.run(
        "UPDATE property_values SET person_id = $1::uuid, slot = $1::uuid WHERE person_id IS NOT NULL",
        &[&both.id.0.to_string()],
    )
    .await?;
    let before = export(&stage, both, a.id, "").await?;
    let mut expected = picture(&before)?;
    let (_, mut found, told) = there(&stage, somewhere(&stage).await?, before).await?;
    // What they could not open is in no export, and that something was there is told.
    let related = &mut expected.page("Order seeds")?["values"]["Goes with"]["value"];
    assert_eq!(related["has_hidden"], json!(true));
    related["has_hidden"] = json!(false);
    for title in [
        "Tasks",
        "Order seeds",
        "Dig the beds",
        "Reading list",
        "A long novel",
    ] {
        assert_eq!(found.page(title)?, expected.page(title)?, "{title}");
    }
    let told = told
        .into_iter()
        .filter(|(word, _)| is_about_properties(*word));
    assert_eq!(told.collect::<Vec<_>>(), [(W::RelationsLeftOut, 1)]);
    // The rows are where they were, and nothing is a row that was none.
    let rows = "SELECT count(*)::text FROM pages p JOIN databases d ON d.page_id = p.parent_id
                 WHERE p.trashed_at IS NULL AND p.workspace_id = (SELECT id FROM workspaces WHERE id = d.workspace_id)
                 GROUP BY p.workspace_id ORDER BY 1";
    assert_eq!(stage.texts(rows).await?, ["3", "5"]);
    stage.end().await
}

fn is_about_properties(word: W) -> bool {
    [
        W::PeopleInValuesLeftOut,
        W::RelationsLeftOut,
        W::PropertyTaken,
        W::PropertyWithoutDatabase,
        W::OptionAdded,
        W::PropertiesLeftOut,
        W::ViewPartsLeftOut,
    ]
    .contains(&word)
}

/// Whatever a database is made of, it is the same after an import and an export, and once more after that, when the properties
/// of the workspace are there already.
#[tokio::test(flavor = "multi_thread")]
async fn whatever_a_database_is_it_comes_back() -> Result<()> {
    let stage = Stage::new().await?;
    let importer = stage.world.both.id;
    let config = Config {
        cases: 16,
        max_shrink_iters: 60,
        failure_persistence: None,
        ..Config::default()
    };
    let into = somewhere(&stage).await?;
    let mut runner = TestRunner::new(config);
    let runtime = tokio::runtime::Handle::current();
    let nth = std::cell::Cell::new(0);
    let throws = prop::collection::vec(any::<u32>(), 0..600);
    let run = runner.run(&throws, |throws| {
        // The workspace has the properties of every case before.
        nth.set(nth.get() + 1);
        let zip = dice::garden(&mut Dice::new(&throws), (nth.get(), importer));
        let work = async {
            let zip = zip?;
            let expected = picture(&zip)?;
            let (once, found, told) = there(&stage, into, zip).await?;
            ensure!(found == expected, "{}", found.unlike(&expected));
            let told: Vec<_> = told
                .into_iter()
                .filter(|(it, _)| is_about_properties(*it))
                .collect();
            ensure!(told.is_empty(), "{told:?}");
            let (_, again, told) = there(&stage, into, once).await?;
            ensure!(again == expected, "again: {}", again.unlike(&expected));
            let told: Vec<_> = told
                .into_iter()
                .filter(|(it, _)| is_about_properties(*it))
                .collect();
            ensure!(told.is_empty(), "again: {told:?}");
            Ok(())
        };
        // One that has failed is tried again, smaller, and nobody waits for the import that it has left.
        let clear = "UPDATE imports SET status = 'cancelled', archive_id = NULL, finished_at = now() WHERE status = 'ready'";
        let done: Result<()> = tokio::task::block_in_place(|| {
            let done = runtime.block_on(work);
            runtime.block_on(stage.test_db.run(clear, &[]))?;
            done
        });
        done.map_err(|error| TestCaseError::fail(format!("{error:#}")))
    });
    run.map_err(|error| anyhow::anyhow!("{error}"))?;
    stage.end().await
}

/// A later export of the same database: its rows are left as they are, whatever was changed on either side, and a new one is a row
/// beside them.
#[tokio::test]
async fn a_new_row_comes_to_the_database_that_is_there() -> Result<()> {
    let stage = Stage::new().await?;
    let both = &stage.world.both;
    let row = |number, title, text: &str| {
        archive::page(number, Some(1), title).value(
            &archive::property(20, "Notes", "text").of(1),
            json!({ "text": text }),
        )
    };
    let zip = |rows: Vec<archive::Page>| {
        let columns = [archive::property(20, "Notes", "text").of(1)];
        let garden = archive::page(1, None, "Garden").database(&columns, &[]);
        archive::zip([vec![garden], rows].concat())
    };
    let first = upload(&stage, both, zip(vec![row(2, "Seeds", "Ask Ana")])?).await?;
    let into = somewhere(&stage).await?;
    let (_, _) = run(&stage, both, &first, into).await?;
    stage
        .test_db
        .run("UPDATE property_values SET text_value = 'Mine'", &[])
        .await?;
    let zip = zip(vec![row(2, "Seeds", "Ask Ben"), row(3, "Beds", "Dig")])?;
    let second = upload(&stage, both, zip).await?;
    let (_, _) = run(&stage, both, &second, into).await?;
    let values = "SELECT p.title || ': ' || v.text_value || ' of ' || d.title FROM property_values v
                    JOIN pages p ON p.id = v.page_id JOIN pages d ON d.id = p.parent_id
                    JOIN database_columns c ON c.property_id = v.property_id AND c.database_id = d.id ORDER BY 1";
    let expected = ["Beds: Dig of Garden", "Seeds: Mine of Garden"];
    assert_eq!(stage.texts(values).await?, expected);
    stage.end().await
}
