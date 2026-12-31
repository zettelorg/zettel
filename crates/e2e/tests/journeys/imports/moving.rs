//! Somebody moves pages from one server to another, at a shell: `ztl export` here, `ztl import` there. The other server is
//! killed again and again on the way.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json as value};
use zettel_api::{Import, ImportSource, ImportStatus, PageId, ParentRef};
use zettel_e2e::{Member, Stage};

use super::gate::{self, close, kill_there, next_server};
use super::{done, ready, status};
use crate::command_line::{json, sign_in};
use crate::files::{CHUNK, content, upload};

const DAYS: u32 = 60;

/// The Markdown of the pages below one, by the titles on the way to each, with its number among its siblings.
async fn texts(who: &Member, root: PageId) -> Result<BTreeMap<String, (usize, String)>> {
    let tree = who.tree().await?;
    let mut texts = BTreeMap::new();
    let mut open = vec![(String::new(), root)];
    while let Some((way, above)) = open.pop() {
        let below = tree
            .iter()
            .filter(|page| page.parent_page_id == Some(above));
        for (nth, page) in below.enumerate() {
            let read: Value = who.call("read_page", &[&page.id]).get().await?;
            let markdown = read["markdown"].as_str().context("no text")?;
            let way = format!("{way}/{}", page.title.as_str());
            open.push((way.clone(), page.id));
            texts.insert(way, (nth, markdown.to_owned()));
        }
    }
    Ok(texts)
}

/// A page with many below it, a file, and what was said about it. Returns the page and the thread.
async fn trip(here: &Stage, who: &Member) -> Result<(PageId, Value)> {
    let trip = who.write_page(here.pages.team.top(), "Trip").await?;
    let below = ParentRef::Page { page_id: trip };
    for number in 0..DAYS {
        who.write_page(below, &format!("Day {number}")).await?;
    }
    upload(who, trip, content(CHUNK + 1)).await?;
    let says = value!({ "text": [{ "type": "text", "text": "Who drives?", "marks": [] }] });
    let says: zettel_api::NewThread = serde_json::from_value(says)?;
    let thread = who
        .call("create_thread", &[&trip])
        .body(&says)
        .get()
        .await?;
    Ok((trip, thread))
}

#[tokio::test]
async fn pages_move_from_one_server_to_another() -> Result<()> {
    let (here, mut there) = (Stage::new().await?, Stage::new().await?);
    let from = here.member(&here.world.a.member)?;
    let (page, thread) = trip(&here, &from).await?;

    let person = &here.world.a.member;
    let home = sign_in(&here.server, &person.email, &here.world.a.slug).await?;
    let file = home.path("trip.zip");
    let line = format!("export --page {} {}", page.0, file.display());
    json::<Value>(&home, &line).await?;

    // Another account, on another server.
    let b = &there.world.b;
    let newcomer = sign_in(&there.server, &b.owner.email, &b.slug).await?;
    let into = zettel_test_support::fixtures::PageWorld::create(&there.db, b)
        .await?
        .team;
    let import: Import = json(&newcomer, &format!("import {}", file.display())).await?;
    let ImportStatus::Ready { report, .. } = &import.status else {
        anyhow::bail!("{import:?}");
    };
    ensure!(report.source == ImportSource::Zettel, "{report:?}");
    assert_eq!(
        (report.importable, report.unlinked_attachments),
        (DAYS + 1, 1)
    );
    let start = value!({ "parent": into.top(), "tags": [], "unlinked_attachments": "append" });
    newcomer.write_secret("start.json", &start.to_string())?;

    // A few pages are there, then it ends in the middle of the next ones, and once more a little later.
    gate::install(&there).await?;
    close(&there, "pages INSERT", 2).await?;
    let line = format!(
        "imports start {} --body {}",
        import.id.0,
        newcomer.path("start.json").display()
    );
    json::<Value>(&newcomer, &line).await?;
    kill_there(&mut there).await?;
    close(&there, "import_items UPDATE", 0).await?;
    next_server(&mut there).await?;
    kill_there(&mut there).await?;
    next_server(&mut there).await?;
    let owner = zettel_e2e::Person::signed_in(there.server.url(), &there.world.b.owner)?;
    let owner = owner.member_of(there.world.b.id);
    done(&owner, import.id).await?;
    let ImportStatus::Done {
        root_page_id,
        outcome,
        ..
    } = status(&owner, import.id).await?
    else {
        anyhow::bail!("it is not done");
    };
    assert_eq!((outcome.imported, outcome.failed), (DAYS + 1, 0));

    // Each page once, where it was, and with what was on it.
    let after = texts(&owner, root_page_id).await?;
    let before = texts(&from, page).await?;
    assert_eq!(u32::try_from(after.len())?, DAYS + 1);
    for (way, (nth, text)) in &before {
        let (at, found) = after
            .get(&format!("/Trip{way}"))
            .with_context(|| format!("no {way}"))?;
        assert_eq!((at, found), (nth, text), "{way}");
    }
    let tree = owner.tree().await?;
    let new = tree
        .iter()
        .find(|page| page.parent_page_id == Some(root_page_id));
    let new = new.context("no trip")?.id;
    let threads: Value = owner.call("list_threads", &[&new]).get().await?;
    let first = &threads["items"][0];
    // In the name of whoever brought it, who is another person here.
    assert_eq!(
        first["first"]["said"]["markdown"],
        "**member-a:** Who drives?"
    );
    assert_eq!(first["first"]["created_at"], thread["first"]["created_at"]);
    assert_ne!(first["id"], thread["id"]);
    let files: Value = owner.call("list_files", &[&new]).get().await?;
    assert_eq!(files["items"][0]["size_bytes"], CHUNK + 1);

    // Once more, and nothing is there twice.
    gate::open(&there).await?;
    let newcomer = sign_in(
        &there.server,
        &there.world.b.owner.email,
        &there.world.b.slug,
    )
    .await?;
    let again: Import = json(&newcomer, &format!("import {}", file.display())).await?;
    ready(&owner, again.id).await?;
    let ImportStatus::Ready { existing, .. } = status(&owner, again.id).await? else {
        anyhow::bail!("{again:?}");
    };
    assert_eq!(existing, DAYS + 1);
    let left = "SELECT id::text FROM blobs WHERE state = 'uploading'";
    assert_eq!(there.db.texts(left, &[]).await?.len(), 0);
    here.end().await?;
    there.end().await
}
