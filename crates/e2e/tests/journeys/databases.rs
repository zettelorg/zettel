//! The life of a database, as three people see it who know of different pages: an assistant makes it, a person drags a row
//! at a browser, and a shell reads it.

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use zettel_api::WorkspaceEvent::{PropertiesChanged, ValuesChanged};
use zettel_api::{
    Database, PageId, PagePropertyList, PropertyDetails, RowList, RowPage, TokenScope,
    WorkspaceEvent,
};
use zettel_e2e::{Assistant, Member, Speaks, Stage, Told, refused};

use crate::command_line::{json as answer_of, sign_in};
use crate::family::{Family, changed};
use crate::verify::verify;

/// Has an assistant run a tool that no list has, as it has found it.
async fn runs(assistant: &Assistant, tool: &str, arguments: Value) -> Result<Value> {
    let call = json!({ "name": tool, "arguments": arguments });
    match assistant.call("run_tool", call).await? {
        Told::Done(done) => Ok(done),
        other @ (Told::Refused(_) | Told::Nothing(_)) => anyhow::bail!("{tool}: {other:?}"),
    }
}

async fn rows(reader: &Member, database: PageId, body: Value) -> Result<RowList> {
    let search = reader.call("search_rows", &[&database]).body(&body);
    Ok(search.get().await?)
}

fn titles(rows: &RowList) -> Vec<&str> {
    rows.items.iter().map(|row| row.title.as_str()).collect()
}

fn values(pages: &[PageId]) -> WorkspaceEvent {
    ValuesChanged {
        page_ids: pages.to_vec(),
    }
}

#[tokio::test]
async fn a_database_is_made_in_one_call_and_everybody_who_reads_it_hears_of_it() -> Result<()> {
    let mut stage = Stage::new().await?;
    let owner = &stage.world.a.owner;
    let token = stage
        .member(owner)?
        .make_token("Claude", TokenScope::Full)
        .await?;
    let secret = token.secret.expose();
    let assistant = Assistant::connect(&stage.server.url(), secret, Speaks::Newest).await?;
    let mut family = Family::of(&stage).await?;

    // The guest reads the page that it is in, and nothing of the others.
    let made = json!({
        "title": "Garden", "parent_page_id": stage.pages.extended,
        "columns": [
            { "name": "Status", "kind": "select", "options": ["To do", "Doing", "Done"] },
            { "name": "Due", "kind": "date" },
            { "name": "Who", "kind": "person" },
        ],
    });
    let made = runs(&assistant, "create_database", made).await?;
    let database: PageId = serde_json::from_value(made["id"].clone())?;
    let new = [changed(&[database])];
    family.have_heard("made", [&new, &new, &new]).await?;

    let mut ids = Vec::new();
    for (title, status, due) in [
        ("Order seeds", "Doing", "2026-05-01"),
        ("Dig the beds", "To do", "2026-05-02/2026-05-04"),
        ("Water", "To do", ""),
    ] {
        let row = json!({ "page_id": database, "title": title, "values": { "Status": status, "Due": due, "Who": "me" } });
        let row = runs(&assistant, "create_row", row).await?;
        ids.push(serde_json::from_value::<PageId>(row["id"].clone())?);
        let new = [
            changed(&ids[ids.len() - 1..]),
            values(&ids[ids.len() - 1..]),
        ];
        family.have_heard("a row", [&new, &new, &new]).await?;
    }
    let question = json!({
        "page_id": database,
        "filters": [{ "property": "Status", "is": "any_of", "value": ["To do"] }, { "property": "Due", "is": "filled" }],
    });
    let found = runs(&assistant, "search_rows", question).await?;
    assert_eq!(found["count"], 1);
    assert_eq!(found["items"][0]["title"], "Dig the beds");

    // A member drags one into the next column of the board.
    let [_, member, guest] = &family.readers;
    let (member, guest) = (&member.member, &guest.member);
    let to = json!({ "values": { "Status": "Doing" }, "before_page_id": ids[0] });
    let moved = member.call("move_row", &[&database, &ids[1]]).body(&to);
    let moved: RowPage = moved.get().await?;
    let board = rows(guest, database, json!({ "group_by": "Status" })).await?;
    assert_eq!(titles(&board), ["Water", "Dig the beds", "Order seeds"]);
    let of_guest = guest.call("list_page_properties", &[&ids[1]]);
    let of_guest: PagePropertyList = of_guest.get().await?;
    assert_eq!(of_guest.items.len(), 3);
    let refusal = guest.call("change_page_properties", &[&ids[1]]);
    let refusal = refusal.body(&json!({ "values": { "Status": "Done" } }));
    refused(refusal.get::<Value>().await)?;
    let moved_there = [changed(&[ids[1]]), values(&[ids[1]])];
    family
        .have_heard("dragged", [&moved_there, &moved_there, &moved_there])
        .await?;
    // And back, with what the answer has said.
    let was = moved.was.context("it was moved")?;
    let member = &family.readers[1].member;
    let back = member.call("move_row", &[&database, &ids[1]]).body(&was);
    back.get::<RowPage>().await?;
    let by_hand = rows(member, database, json!({})).await?;
    assert_eq!(titles(&by_hand), ["Order seeds", "Dig the beds", "Water"]);
    family
        .have_heard("back", [&moved_there, &moved_there, &moved_there])
        .await?;

    let shell = sign_in(&stage.server, &owner.email, "a").await?;
    let line = format!("databases get {}", database.0);
    let seen: Database = answer_of(&shell, &line).await?;
    let status = seen.columns.first().context("three columns")?.id;
    let guest = &family.readers[2].member;
    let file = guest.call("download_rows", &[&database]).bytes().await?;
    let file = String::from_utf8(file)?;
    let lines: Vec<&str> = file.lines().collect();
    ensure!(
        lines.len() == 4
            && lines
                .iter()
                .any(|line| line.starts_with("Dig the beds,To do,")),
        "{file}"
    );

    // The owner deletes a column, and brings it back with all that the rows had of it.
    let owner = family.owner();
    owner.call("delete_property", &[&status]).done().await?;
    let of_all = [PropertiesChanged {
        database_ids: Some(vec![database]),
    }];
    family
        .have_heard("deleted", [&of_all, &of_all, &of_all])
        .await?;
    let restore = family.owner().call("restore_property", &[&status]);
    restore.get::<Value>().await?;
    family
        .have_heard("restored", [&of_all, &of_all, &of_all])
        .await?;
    let again = rows(family.owner(), database, json!({ "group_by": "Status" })).await?;
    let counts: Vec<_> = again.groups.iter().map(|group| group.count).collect();
    assert_eq!(counts, [2, 1, 0, 0]);

    // An option goes by one press. That the server is killed right after it takes nothing from anybody.
    let options = seen.columns.first().and_then(|it| it.options.as_ref());
    let to_do = options
        .and_then(|all| all.first())
        .context("three options")?;
    let owner = family.owner();
    let to_do = to_do.id;
    owner
        .call("delete_option", &[&status, &to_do])
        .done()
        .await?;
    let settings = stage.server.settings().clone();
    stage.server.kill().await?;
    stage.server = settings.start().await?;
    let owner = stage.member(&stage.world.a.owner)?;
    let gone: PropertyDetails = owner.call("get_property", &[&status]).get().await?;
    assert_eq!(gone.deleted_options.len(), 1);
    owner
        .call("restore_option", &[&status, &to_do])
        .get::<Value>()
        .await?;
    let again = rows(&owner, database, json!({ "group_by": "Status" })).await?;
    let counts: Vec<_> = again.groups.iter().map(|group| group.count).collect();
    assert_eq!(counts, [1, 0, 2, 0], "it is the last one now");

    let ran = verify(stage.server.settings(), &[]).await?;
    ensure!(ran.code == 0, "{ran:?}");
    ensure!(
        ran.out
            .contains("Databases: 1. All of their views can be read."),
        "{ran:?}"
    );
    stage.end().await
}
