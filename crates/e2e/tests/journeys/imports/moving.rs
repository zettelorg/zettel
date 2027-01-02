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
        let mut below: Vec<_> = below.collect();
        // The list has them by their ids.
        below.sort_by_key(|page| page.sort_key.clone());
        for (nth, page) in below.into_iter().enumerate() {
            let read: Value = who.call("read_page", &[&page.id]).get().await?;
            let markdown = read["markdown"].as_str().context("no text")?;
            let way = format!("{way}/{}", page.title.as_str());
            open.push((way.clone(), page.id));
            texts.insert(way, (nth, markdown.to_owned()));
        }
    }
    Ok(texts)
}

/// What else there is below the page: a database and its rows.
const TASKS: u32 = 3;

/// A database below a page, whose rows name each other and the last day, with a board of its own.
async fn tasks(who: &Member, trip: PageId, day: PageId) -> Result<()> {
    let made = value!({
        "title": "Tasks", "parent_page_id": trip,
        "columns": [
            { "name": "Status", "kind": "select", "options": ["To do", "Done"] },
            { "name": "When", "kind": "relation" },
            { "name": "Cost", "kind": "number" },
        ],
    });
    let made: Value = who.call("create_database", &[]).body(&made).get().await?;
    let database: PageId = serde_json::from_value(made["id"].clone())?;
    for (title, values) in [
        (
            "Tickets",
            value!({ "Status": "Done", "When": [day], "Cost": 2.5 }),
        ),
        (
            "Tent",
            value!({ "Status": "To do", "When": [day, database] }),
        ),
    ] {
        let row = value!({ "title": title, "values": values });
        let row = who.call("create_row", &[&database]).body(&row);
        row.get::<Value>().await?;
    }
    let board = value!({
        "name": "Board", "layout": "board", "group_by": "Status",
        "filters": [{ "property": "When", "is": "any_of", "value": [day] }],
        "sorts": [{ "property": "Cost", "direction": "descending" }],
    });
    let board = who.call("create_view", &[&database]).body(&board);
    board.get::<Value>().await?;
    Ok(())
}

/// The database as people see it by its board: what its columns and views are called, and its rows with their values.
async fn board(who: &Member, database: PageId) -> Result<Value> {
    let found: Value = who.call("get_database", &[&database]).get().await?;
    let names = |list: &Value| -> Vec<Value> {
        let list = list.as_array().into_iter().flatten();
        list.map(|it| it["name"].clone()).collect()
    };
    let columns = &found["columns"];
    let options = names(&columns[0]["options"]);
    let search = value!({ "view_id": found["views"][1]["id"] });
    let rows = who.call("search_rows", &[&database]).body(&search);
    let rows: Value = rows.get().await?;
    let rows = rows["items"].as_array().context("no rows")?.iter();
    let rows = rows.map(|row| {
        let values = row["values"].as_array().into_iter().flatten();
        let values = values.map(|it| {
            let of = &it["value"];
            let mut pages = names_of_pages(&of["pages"]);
            pages.sort();
            value!([it["name"], of["option"]["name"], of["number"], pages])
        });
        value!([row["title"], values.collect::<Vec<_>>()])
    });
    let rows: Vec<Value> = rows.collect();
    Ok(value!([
        names(columns),
        options,
        names(&found["views"]),
        rows
    ]))
}

fn names_of_pages(pages: &Value) -> Vec<String> {
    let pages = pages.as_array().into_iter().flatten();
    pages.map(|page| page["title"].to_string()).collect()
}

/// The id of its board.
async fn board_of(who: &Member, database: PageId) -> Result<String> {
    let found: Value = who.call("get_database", &[&database]).get().await?;
    let board = found["views"][1]["id"].as_str().context("no board")?;
    Ok(board.to_owned())
}

/// The page with this title.
async fn called(who: &Member, title: &str) -> Result<PageId> {
    let tree = who.tree().await?;
    let page = tree.iter().find(|page| page.title.as_str() == title);
    Ok(page.with_context(|| format!("no {title}"))?.id)
}

/// A page with a database and many pages below it, a file, and what was said about it. Returns the page and the thread.
async fn trip(here: &Stage, who: &Member) -> Result<(PageId, Value)> {
    let trip = who.write_page(here.pages.team.top(), "Trip").await?;
    let below = ParentRef::Page { page_id: trip };
    for number in 0..DAYS {
        who.write_page(below, &format!("Day {number}")).await?;
    }
    let last = called(who, &format!("Day {}", DAYS - 1)).await?;
    tasks(who, trip, last).await?;
    // One of the days shows its board, which has another name on the other server.
    let tasks = called(who, "Tasks").await?;
    let shown = format!(
        "Packing:\n\n[x](zettel:page/{} \"database {}\")",
        tasks.0,
        board_of(who, tasks).await?
    );
    let day = called(who, "Day 7").await?;
    let shown = value!({ "mode": "replace", "markdown": shown });
    let shown = who.call("write_page", &[&day]).body(&shown);
    shown.get::<Value>().await?;
    // It comes before the days that its rows name.
    let first = value!({ "page_ids": [called(who, "Tasks").await?], "parent_page_id": trip, "position": "first" });
    who.call("move_pages", &[])
        .body(&first)
        .get::<Value>()
        .await?;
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
        (DAYS + 1 + TASKS, 1)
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
    assert_eq!((outcome.imported, outcome.failed), (DAYS + 1 + TASKS, 0));

    // Each page once, where it was, and with what was on it.
    let after = texts(&owner, root_page_id).await?;
    let before = texts(&from, page).await?;
    // The tree has the database, and not its rows.
    assert_eq!(u32::try_from(after.len())?, DAYS + 2);
    // What a page shows of the database is what the other server has made of that, and the same view of it.
    let (old, new) = (
        called(&from, "Tasks").await?,
        called(&owner, "Tasks").await?,
    );
    let names = [
        (old.0.to_string(), new.0.to_string()),
        (board_of(&from, old).await?, board_of(&owner, new).await?),
    ];
    let shown = before.get("/Day 7").map(|(_, text)| text.as_str());
    let shown = shown.context("no day")?;
    ensure!(
        names
            .iter()
            .all(|(old, new)| shown.contains(old) && old != new),
        "{shown}"
    );
    for (way, (nth, text)) in &before {
        let text = &names
            .iter()
            .fold(text.clone(), |text, (old, new)| text.replace(old, new));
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
    let found = board(&owner, called(&owner, "Tasks").await?).await?;
    assert_eq!(found, board(&from, called(&from, "Tasks").await?).await?);
    assert_eq!(found[3].as_array().map(Vec::len), Some(2), "{found}");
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
    assert_eq!(existing, DAYS + 1 + TASKS);
    let left = "SELECT id::text FROM blobs WHERE state = 'uploading'";
    assert_eq!(there.db.texts(left, &[]).await?.len(), 0);
    here.end().await?;
    there.end().await
}
