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
        ("Kitchen/a\\b.md", "odd"),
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
        ran.err.contains("Left out: 1 hidden files and folders."),
        "{}",
        ran.err
    );
    // What somebody would miss is named.
    assert!(
        ran.err
            .contains("names that no ZIP can have: Kitchen/a\\b.md, outside.md."),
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

/// Whoever ends it while the ZIP is on its way finds nothing of all their notes in the folder for such files.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_of_a_folder_stays_after_ctrl_c() {
    let server = Fake::start(|_, _| answer(201, &import(json!({ "is": "analysing" })))).await;
    let home = home(&server);
    let notes = home.path("Notes");
    std::fs::create_dir_all(&notes).unwrap();
    std::fs::write(notes.join("a.md"), "mine").unwrap();
    let temp = home.path("temp");
    std::fs::create_dir_all(&temp).unwrap();
    let home = home.set("TMPDIR", &temp.display().to_string());
    let mut terminal = home.at_terminal(&format!("import {}", notes.display()));
    // Before it is sent it says how much that is.
    terminal.wait_for("1 file, ");
    terminal.wait_for("The server reads the file");
    assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 1);
    terminal.gets(rustix::process::Signal::INT);
    assert_eq!(terminal.ends(), 130);
    assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 0);
}

/// A file that cannot be read is named, and nothing is sent.
#[tokio::test]
async fn a_file_that_cannot_be_packed_is_named() {
    let server = Fake::start(|_, _| answer(201, &import(ready()))).await;
    let home = home(&server);
    let folder = home.path("Notes/Kitchen");
    std::fs::create_dir_all(&folder).unwrap();
    let secret = folder.join("Soup.md");
    std::fs::write(&secret, "Water.").unwrap();
    std::fs::set_permissions(&secret, std::os::unix::fs::PermissionsExt::from_mode(0o0)).unwrap();
    if std::fs::read(&secret).is_ok() {
        return; // Whoever is root reads everything.
    }
    let ran = home
        .run(&format!("import {}", home.path("Notes").display()))
        .await;
    let said = ran.failed(1);
    assert!(said.contains("Kitchen/Soup.md"), "{said}");
    assert!(server.changes().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_was_imported_before_is_a_question() {
    let server = Fake::start(|_, _| {
        let mut status = ready();
        let needs = |existing: u32| json!({ "existing": existing, "new_files": 0, "room": status["room"] });
        status["earlier"] = json!({
            "import_id": ID, "at": "2026-12-03T10:00:00Z", "proposal": "go_on", "go_on": needs(2), "as_new": needs(0),
        });
        answer(201, &import(status))
    })
    .await;
    let home = home(&server);
    let line = format!("import {}", home.path("family.zip").display());
    let mut terminal = home.at_terminal(&line);
    terminal.wait_for("imported on 2026-12-03");
    terminal.wait_for("--earlier-folder as_new");
    assert_eq!(terminal.ends(), 0);
}
