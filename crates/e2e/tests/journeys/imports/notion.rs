//! Somebody leaves Notion: the ZIP that it gave them comes in at a shell, its parts packed once more, and the server is killed while it
//! makes the pages. Their databases are there, and the same ZIP once more makes nothing.

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json as value};
use zettel_api::{Import, ImportSource, ImportStatus};
use zettel_e2e::{Person, Stage};
use zettel_test_support::notion::{Packed, export, html};

use super::gate::{self, close, kill_there, next_server};
use super::{done, status};
use crate::command_line::{json, sign_in};

#[tokio::test]
async fn a_workspace_of_notion_comes_in_with_its_databases() -> Result<()> {
    let mut stage = Stage::new().await?;
    let person = stage.world.a.member.clone();
    let home = sign_in(&stage.server, &person.email, &stage.world.a.slug).await?;
    let zip = home.path("notion.zip");
    std::fs::write(&zip, export(&html(), 2, Packed::Deflated)?)?;
    let import: Import = json(&home, &format!("import {}", zip.display())).await?;
    let ImportStatus::Ready { report, .. } = &import.status else {
        anyhow::bail!("{import:?}");
    };
    ensure!(report.source == ImportSource::Notion, "{report:?}");
    let all = report.importable;

    gate::install(&stage).await?;
    close(&stage, "pages INSERT", 1).await?;
    let start =
        value!({ "parent": stage.pages.team.top(), "tags": [], "unlinked_attachments": "append" });
    home.write_secret("start.json", &start.to_string())?;
    let start = home.path("start.json").display().to_string();
    let line = format!("imports start {} --body {start}", import.id.0);
    json::<Value>(&home, &line).await?;
    kill_there(&mut stage).await?;
    next_server(&mut stage).await?;
    let who = Person::signed_in(stage.server.url(), &person)?.member_of(stage.world.a.id);
    done(&who, import.id).await?;
    let ImportStatus::Done { outcome, .. } = status(&who, import.id).await? else {
        anyhow::bail!("it is not done");
    };
    assert_eq!((outcome.imported, outcome.failed), (all, 0));

    // The database is one that can be asked.
    let found = who.tree().await?;
    let plants = found.iter().find(|page| page.title.as_str() == "Plants");
    let plants = plants.context("no database")?.id;
    let query = value!({ "filters": [{ "property": "Kind", "is": "any_of", "value": ["Fruit"] }] });
    let rows = who.call("search_rows", &[&plants]).body(&query);
    let rows: Value = rows.get().await?;
    ensure!(rows["items"][0]["title"] == "Tomato: red", "{rows}");

    let home = sign_in(&stage.server, &person.email, &stage.world.a.slug).await?;
    let zip = home.path("again.zip");
    std::fs::write(&zip, export(&html(), 1, Packed::Stored)?)?;
    let again: Import = json(&home, &format!("import {}", zip.display())).await?;
    let ImportStatus::Ready { existing, .. } = again.status else {
        anyhow::bail!("{again:?}");
    };
    assert_eq!(existing, all);
    stage.end().await
}
