//! Somebody has their notes in a folder on their machine, and brings them in at a shell. The server is killed on the way. Later
//! they have written more, and bring the folder in once more.

use anyhow::{Context as _, Result};
use serde_json::{Value, json as value};
use zettel_api::{Import, ImportSource, ImportStatus};
use zettel_e2e::{Person, Stage};
use zettel_test_support::vault::{unpack, vault};

use super::gate::{self, close, kill_there, next_server};
use super::{done, status};
use crate::command_line::{json, sign_in};

#[tokio::test]
async fn a_folder_of_notes_comes_in_and_nothing_of_it_twice() -> Result<()> {
    let mut stage = Stage::new().await?;
    let person = stage.world.a.member.clone();
    let home = sign_in(&stage.server, &person.email, &stage.world.a.slug).await?;
    let notes = home.path("Notes");
    let mut files = vault();
    // That one stays here, and it is said.
    files.retain(|(path, _)| !path.starts_with(".trash"));
    unpack(&files, &notes)?;

    let import: Import = json(&home, &format!("import {}", notes.display())).await?;
    let ImportStatus::Ready { report, .. } = &import.status else {
        anyhow::bail!("{import:?}");
    };
    assert_eq!(report.source, ImportSource::Obsidian);
    let all = report.importable;
    let place = stage.pages.team.top();
    let start = value!({ "parent": place, "tags": ["garden"], "unlinked_attachments": "append" });
    home.write_secret("start.json", &start.to_string())?;
    let start = home.path("start.json").display().to_string();

    gate::install(&stage).await?;
    close(&stage, "pages INSERT", 1).await?;
    let line = format!("imports start {} --body {start}", import.id.0);
    json::<Value>(&home, &line).await?;
    kill_there(&mut stage).await?;
    next_server(&mut stage).await?;
    let who = Person::signed_in(stage.server.url(), &person)?.member_of(stage.world.a.id);
    done(&who, import.id).await?;
    let ImportStatus::Done {
        root_page_id,
        outcome,
        ..
    } = status(&who, import.id).await?
    else {
        anyhow::bail!("it is not done");
    };
    assert_eq!((outcome.imported, outcome.failed), (all, 0));

    // A link in one note leads to the page of the other.
    let tree = who.tree().await?;
    let find = |title: &str| {
        tree.iter()
            .find(|page| page.title.as_str() == title)
            .map(|page| page.id)
    };
    let (trip, day) = (
        find("Trip").context("no trip")?,
        find("Day one").context("no day")?,
    );
    let read: Value = who.call("read_page", &[&day]).get().await?;
    let markdown = read["markdown"].as_str().context("no text")?;
    assert!(
        markdown.contains(&format!("zettel:page/{}", trip.0)),
        "{markdown}"
    );
    let below = tree
        .iter()
        .filter(|page| page.parent_page_id == Some(root_page_id));
    assert!(below.count() > 5);

    // More was written since.
    std::fs::write(notes.join("New.md"), "Below [[Trip]].")?;
    let again: Import = json(&home, &format!("import {}", notes.display())).await?;
    let ImportStatus::Ready {
        report, existing, ..
    } = &again.status
    else {
        anyhow::bail!("{again:?}");
    };
    assert_eq!((report.importable, *existing), (all + 1, all));
    json::<Value>(
        &home,
        &format!("imports start {} --body {start}", again.id.0),
    )
    .await?;
    done(&who, again.id).await?;
    let count = |tree: &[zettel_api::PageNode], title: &str| {
        tree.iter()
            .filter(|page| page.title.as_str() == title)
            .count()
    };
    let tree = who.tree().await?;
    assert_eq!((count(&tree, "Trip"), count(&tree, "New")), (1, 1));
    stage.end().await
}
