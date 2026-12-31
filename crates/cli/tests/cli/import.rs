//! `ztl import`: a file goes to the server, and what it says of it comes back once it has read it.

use axum::http::header;
use serde_json::{Value, json};

use crate::support::{Fake, Home, ID, error, json as answer};

const FILE: &str = "PK and the bytes of an export";

/// An import of the caller at this stage.
fn import(status: Value) -> String {
    let file = json!({ "is": "shown", "name": "family.zip" });
    json!({ "id": ID, "file": file, "created_at": "2026-12-27T10:00:00Z", "by": null, "status": status }).to_string()
}

fn ready() -> Value {
    json!({
        "is": "ready", "existing": 0, "dropped_at": "2027-01-03T10:00:00Z",
        "room": { "files_mib": 1, "unlinked_files_mib": 0, "free_mib": 100 },
        "report": {
            "source": "zettel", "notes_in_export": 3, "importable": 3, "skipped": 0, "skipped_by": [], "clones": 0,
            "files": 1, "unlinked_attachments": 0, "copied_attachments": 0, "unresolved_links": 0,
            "kept_attributes": 0, "record_mib": 0, "by_type": [], "warnings": [],
            "labels": { "is": "shown", "tags": [{ "name": "cooking", "pages": 2, "color": "green" }] },
        },
    })
}

fn home(server: &Fake) -> Home {
    let home = Home::with_profile(&server.address);
    home.keep_session(&server.address);
    home.write("family.zip", FILE);
    home
}

#[tokio::test]
async fn an_export_is_sent_and_read_before_it_is_shown() {
    let server = Fake::start(|request, before| match before {
        0 => answer(201, &import(json!({ "is": "analysing" }))),
        1 => answer(200, &import(json!({ "is": "analysing" }))),
        _ if request.line.starts_with("GET ") => answer(200, &import(ready())),
        _ => error(500, "internal", "it is asked for too much", None),
    })
    .await;
    let home = home(&server);
    let line = format!("import {} -o json", home.path("family.zip").display());
    let ran = home.run(&line).await;
    let said: Value = serde_json::from_str(ran.printed()).unwrap();
    assert_eq!(said["status"]["report"]["source"], "zettel");
    let imports = format!("/api/workspaces/{ID}/imports");
    assert_eq!(
        server.lines(),
        [
            format!("POST {imports}?name=family.zip"),
            format!("GET {imports}/{ID}"),
            format!("GET {imports}/{ID}"),
        ]
    );
    let sent = server.changes().remove(0);
    assert_eq!(sent.body, FILE);
    assert_eq!(
        sent.header(header::CONTENT_LENGTH.as_str()),
        Some(&*FILE.len().to_string())
    );
    assert_eq!(
        sent.header("content-type"),
        Some("application/octet-stream")
    );
    assert!(sent.header("change-key").is_some());

    let line = format!(
        "import --name kitchen.zip {}",
        home.path("family.zip").display()
    );
    let _ran = home.run(&line).await;
    let last = server.changes().pop().unwrap();
    assert_eq!(last.line, format!("POST {imports}?name=kitchen.zip"));
}

#[tokio::test]
async fn a_file_that_is_no_export_fails_and_says_why() {
    let server = Fake::start(|_, _| {
        let status =
            json!({ "is": "failed", "problem": "not_an_export", "left": { "is": "nothing" } });
        answer(201, &import(status))
    })
    .await;
    let home = home(&server);
    let ran = home
        .run(&format!("import {}", home.path("family.zip").display()))
        .await;
    let said = ran.failed(1);
    assert!(said.contains("not_an_export"), "{said}");

    // Nothing is sent for a file that is not there, and nothing is asked with a token: no program gets at imports.
    let before = server.lines().len();
    home.run("import nowhere.zip").await.failed(1);
    let program = Home::with_token(&server);
    program.write("family.zip", FILE);
    let line = format!("import {}", program.path("family.zip").display());
    let said = program.run(&line).await.failed(3).to_owned();
    assert!(said.contains("ztl login --password"), "{said}");
    assert_eq!(server.lines().len(), before);
}

/// A folder is packed here. What is hidden in it stays, and so does what a link leads to.
#[tokio::test]
async fn a_folder_is_packed_and_sent() {
    let server = Fake::start(|_, _| answer(201, &import(ready()))).await;
    let home = home(&server);
    let notes = home.path("Notes");
    for (name, text) in [
        ("Trip.md", "[[Soup]]"),
        ("Kitchen/Soup.md", "Water."),
        (".obsidian/workspace.json", "what I have open"),
        (".trash/secret.md", "gone"),
    ] {
        let path = notes.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    std::os::unix::fs::symlink(home.path("family.zip"), notes.join("outside.md")).unwrap();
    let temp = home.path("temp");
    std::fs::create_dir_all(&temp).unwrap();
    let line = format!("import {}", notes.display());
    let home = home.set("TMPDIR", &temp.display().to_string());
    let ran = home.run(&line).await;
    assert!(
        ran.err
            .contains("Left out: 2 hidden files, links and the like."),
        "{}",
        ran.err
    );
    let sent = server.changes().remove(0);
    assert!(
        sent.line.ends_with("/imports?name=Notes.zip"),
        "{}",
        sent.line
    );
    for (name, is_there) in [
        ("Trip.md", true),
        ("Kitchen/Soup.md", true),
        (".obsidian/app.json", true),
        ("workspace.json", false),
        ("secret.md", false),
        ("outside.md", false),
    ] {
        assert_eq!(sent.body.contains(name), is_there, "{name}");
    }
    // Nothing of it stays on this machine.
    assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 0);
}
