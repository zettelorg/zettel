//! `ztl export`: the archive is a file when all of it has arrived, and is nothing before.

use std::fs;
use std::os::unix::fs::symlink;
use std::pin::pin;
use std::sync::Arc;
use zettel_test_support::wait_until;

use axum::body::Body;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse as _, Response};
use rustix::process::Signal;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio::sync::Notify;
use tokio::task::JoinSet;

use crate::support::{Fake, Home, ID, error, token};

/// The smallest archive: nothing but the end of its directory.
const EMPTY: &[u8; 22] = b"PK\x05\x06\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0";

fn zip(body: impl Into<Body>) -> Response {
    let kind = [(header::CONTENT_TYPE, "application/zip")];
    (StatusCode::OK, kind, body.into()).into_response()
}

/// What is in the folder of the export, besides what `ztl` keeps for itself.
fn files(home: &Home) -> Vec<String> {
    let entries = fs::read_dir(home.path("")).unwrap();
    let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<_> = names
        .filter(|name| name != "config" && name != "run")
        .collect();
    names.sort_unstable();
    names
}

#[tokio::test]
async fn an_export_is_one_request_and_one_file() {
    let server = Fake::start(|_, _| zip(EMPTY.to_vec())).await;
    let home = Home::with_token(&server);
    let to = home.path("family.zip");
    let ran = home.run(&format!("export {}", to.display())).await;
    assert_eq!(
        ran.printed(),
        format!("file: {}\nbytes: 22\n", to.display())
    );
    assert_eq!(fs::read(&to).unwrap(), EMPTY);
    // It has what its owner can open, and nobody else on this machine reads that.
    assert_eq!(home.mode("family.zip"), 0o600);
    assert_eq!(files(&home), ["family.zip"]);
    let other = ID.replace("0192", "0193");
    for (flags, rest) in [
        ("--format html", "/export?format=html".to_owned()),
        ("--format markdown", "/export?format=markdown".to_owned()),
        (
            &format!("--space {other}"),
            format!("/spaces/{other}/export"),
        ),
        (
            &format!("--page {other} --format html"),
            format!("/pages/{other}/export?format=html"),
        ),
    ] {
        let line = format!("export --overwrite {flags} -o json {}", to.display());
        let printed = home.run(&line).await.printed().to_owned();
        assert_eq!(
            printed,
            format!("{{\"file\":{:?},\"bytes\":22}}\n", to.display().to_string())
        );
        let asked = server.lines().pop().unwrap();
        assert_eq!(asked, format!("GET /api/workspaces/{ID}{rest}"));
    }
    assert_eq!(server.changes().len(), 0);
}

/// An answer that is no archive, the code that `ztl` ends with, and words that it says.
type Refused = (fn() -> Response, i32, &'static str);

#[tokio::test]
async fn what_does_not_arrive_whole_is_not_kept() {
    let page = || {
        let kind = [(header::CONTENT_TYPE, "text/html")];
        (StatusCode::OK, kind, "<html>Sign in</html>").into_response()
    };
    let answers: [Refused; 4] = [
        (
            || error(404, "not_found", "there is no such page", None),
            5,
            "there is no such page",
        ),
        (
            || {
                error(
                    409,
                    "conflict",
                    "not enough memory to export so many pages",
                    None,
                )
            },
            6,
            "so many",
        ),
        // A proxy that answers for the server.
        (page, 1, "text/html"),
        // It ends where an archive does not.
        (|| zip(EMPTY[..21].to_vec()), 1, "not a whole archive"),
    ];
    for (answer, code, words) in answers {
        let server = Fake::start(move |_, _| answer()).await;
        let home = Home::with_token(&server);
        let ran = home
            .run(&format!("export {}", home.path("family.zip").display()))
            .await;
        let said = ran.failed(code);
        assert!(said.contains(words), "{said}");
        assert_eq!(files(&home), [""; 0], "{said}");
    }
}

/// A server that begins an archive and hangs up, as ours does when its reader has left the workspace meanwhile. Whoever
/// asks why is told `last`.
async fn begins_and_hangs_up(last: &'static str) -> (String, JoinSet<()>) {
    const BEGUN: &[u8] =
        b"HTTP/1.1 200 OK\r\ncontent-type: application/zip\r\ntransfer-encoding: chunked\r\n\r\n\
        4\r\nPK\x03\x04\r\n";
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let mut serving = JoinSet::new();
    serving.spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut asked = [0; 4096];
            let length = socket.read(&mut asked).await.unwrap_or(0);
            let asked = String::from_utf8_lossy(&asked[..length]).into_owned();
            let _ = if asked.contains("/export/state ") {
                let kind = "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nconnection: close";
                let answer = format!("{kind}\r\ncontent-length: {}\r\n\r\n{last}", last.len());
                socket.write_all(answer.as_bytes()).await
            } else {
                socket.write_all(BEGUN).await
            };
            let _ = socket.shutdown().await;
        }
    });
    (address, serving)
}

#[tokio::test]
async fn an_export_that_ends_early_is_not_kept() {
    let answers = [
        (
            r#"{"state":"broke_off","began_at":"2026-12-31T10:00:00Z","ended_at":"2026-12-31T22:00:00Z","why":"took_too_long"}"#,
            Some("an export may take twelve hours"),
        ),
        // It has forgotten this one, as a server does that was started anew.
        (r#"{"state":"never"}"#, Some("it was stopped meanwhile")),
        (
            r#"{"state":"running","began_at":"2026-12-31T10:00:00Z"}"#,
            None,
        ),
    ];
    for (last, why) in answers {
        let (address, _serving) = begins_and_hangs_up(last).await;
        let home = Home::new()
            .set("ZTL_SERVER", &address)
            .set("ZTL_TOKEN", &token())
            .set("ZTL_WORKSPACE", ID);
        let ran = home
            .run(&format!("export {}", home.path("family.zip").display()))
            .await;
        let said = ran.failed(8);
        assert!(
            said.contains("did not arrive whole, and nothing of it was kept"),
            "{said}"
        );
        assert_eq!(said.contains("The server says"), why.is_some(), "{said}");
        assert!(why.is_none_or(|why| said.contains(why)), "{said}");
        assert_eq!(files(&home), [""; 0]);
    }
}

#[tokio::test]
async fn a_file_that_is_there_stays_until_another_one_is_whole() {
    let server = Fake::start(|_, before| match before {
        0 => zip(EMPTY[..21].to_vec()),
        _ => zip(EMPTY.to_vec()),
    })
    .await;
    let home = Home::with_token(&server);
    home.write("family.zip", "from last week");
    let line = format!("export {}", home.path("family.zip").display());
    let said = home.run(&line).await.failed(2).to_owned();
    assert!(said.contains("--overwrite"), "{said}");
    assert_eq!(server.lines().len(), 0, "nothing was asked for");
    // A new one that fails does not cost the old one.
    let line = format!("{line} --overwrite");
    home.run(&line).await.failed(1);
    assert_eq!(home.read("family.zip"), "from last week");
    assert_eq!(files(&home), ["family.zip"]);
    home.run(&line).await.printed();
    assert_eq!(fs::read(home.path("family.zip")).unwrap(), EMPTY);
}

/// A server that begins an archive, and sends the rest of it when it is told to.
async fn begins_and_waits(go: Arc<Notify>) -> (String, JoinSet<()>) {
    const BEGUN: &[u8] =
        b"HTTP/1.1 200 OK\r\ncontent-type: application/zip\r\ntransfer-encoding: chunked\r\n\r\n";
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let mut serving = JoinSet::new();
    serving.spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let _ = socket.read(&mut [0; 4096]).await;
        socket.write_all(BEGUN).await.unwrap();
        socket.write_all(b"4\r\nPK\x03\x04\r\n").await.unwrap();
        go.notified().await;
        socket.write_all(b"16\r\n").await.unwrap();
        socket.write_all(EMPTY).await.unwrap();
        socket.write_all(b"\r\n0\r\n\r\n").await.unwrap();
    });
    (address, serving)
}

/// In a folder that others can write to, they know no name that the export will have while it comes in, so
/// nothing of theirs is in its way, written into, or followed.
#[tokio::test]
async fn while_it_comes_in_it_is_a_new_file_that_only_its_owner_reads() {
    let go = Arc::new(Notify::new());
    let (address, _serving) = begins_and_waits(Arc::clone(&go)).await;
    let home = waiting_at(&address);
    // What an older version called it, as a link to a file of somebody else.
    home.write("elsewhere", "theirs");
    symlink(home.path("elsewhere"), home.path("family.zip.part")).unwrap();
    let before = files(&home);
    let line = format!("export {}", home.path("family.zip").display());
    let run = home.run(&line);
    let mut run = pin!(run);
    let begun = zettel_test_support::until_some("the archive has begun", async || {
        let new = files(&home).into_iter().find(|name| !before.contains(name));
        Ok(new)
    });
    let part = tokio::select! {
        _ = &mut run => panic!("it ended before the archive did"),
        part = begun => part.unwrap(),
    };
    assert!(
        part.starts_with(".new-") && part.ends_with(".part"),
        "{part}"
    );
    // 62 bits that nobody can guess.
    let random = &part[".new-".len()..part.len() - ".part".len()];
    assert_eq!(random.len(), 16, "{part}");
    assert!(random.bytes().all(|b| b.is_ascii_hexdigit()), "{part}");
    assert_eq!(home.mode(&part), 0o600);
    go.notify_one();
    let ran = run.await;
    assert!(ran.printed().contains("bytes: 26"), "{}", ran.printed());
    assert_eq!(home.read("elsewhere"), "theirs");
    assert!(home.path("family.zip.part").is_symlink());
    assert_eq!(files(&home), ["elsewhere", "family.zip", "family.zip.part"]);
    assert_eq!(home.mode("family.zip"), 0o600);
}

/// Somebody whose export is on its way from [`begins_and_waits`].
fn waiting_at(address: &str) -> Home {
    Home::new()
        .set("ZTL_SERVER", address)
        .set("ZTL_TOKEN", &token())
        .set("ZTL_WORKSPACE", ID)
}

/// Waits until the archive is being written, and says what it is called meanwhile.
#[track_caller]
fn part_in(home: &Home) -> String {
    let part = || files(home).into_iter().find(|name| name.ends_with(".part"));
    wait_until(
        "something is being written",
        || part().is_some(),
        || format!("{:?}", files(home)),
    );
    part().expect("it is gone again")
}

/// Whoever ends the program while the archive comes in, with Ctrl-C or otherwise, finds nothing of it.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_ends_it_finds_nothing_of_the_archive() {
    for (signal, code) in [(Signal::TERM, 143), (Signal::INT, 130)] {
        let (address, _serving) = begins_and_waits(Arc::new(Notify::new())).await;
        let home = waiting_at(&address);
        let line = format!("export {}", home.path("family.zip").display());
        let mut terminal = home.at_terminal(&line);
        part_in(&home);
        terminal.gets(signal);
        assert_eq!(terminal.ends(), code);
        assert_eq!(files(&home), [""; 0]);
    }
}

/// What got the name while the export came in keeps it.
#[tokio::test(flavor = "multi_thread")]
async fn a_name_that_is_taken_meanwhile_is_not_replaced() {
    let go = Arc::new(Notify::new());
    let (address, _serving) = begins_and_waits(Arc::clone(&go)).await;
    let home = waiting_at(&address);
    let line = format!("export {}", home.path("family.zip").display());
    let mut terminal = home.at_terminal(&line);
    part_in(&home);
    home.write("family.zip", "theirs");
    go.notify_one();
    assert_eq!(terminal.ends(), 2);
    let said = terminal.screen();
    assert!(said.contains("--overwrite"), "{said}");
    assert_eq!(home.read("family.zip"), "theirs");
    assert_eq!(files(&home), ["family.zip"]);
}

/// A link where the export is to be is a file that is there: it stays without `--overwrite`, and with it the
/// export takes its place, and does not go where it leads.
#[tokio::test]
async fn a_link_is_never_followed() {
    for leads_to in ["elsewhere", "nowhere"] {
        let server = Fake::start(|_, _| zip(EMPTY.to_vec())).await;
        let home = Home::with_token(&server);
        home.write("elsewhere", "theirs");
        let to = home.path("family.zip");
        symlink(home.path(leads_to), &to).unwrap();
        let line = format!("export {}", to.display());
        let said = home.run(&line).await.failed(2).to_owned();
        assert!(said.contains("--overwrite"), "{said}");
        assert_eq!(server.lines().len(), 0, "nothing was asked for");
        assert!(to.is_symlink());
        home.run(&format!("{line} --overwrite")).await.printed();
        assert!(!to.is_symlink(), "{leads_to}");
        assert_eq!(fs::read(&to).unwrap(), EMPTY);
        assert_eq!(home.read("elsewhere"), "theirs");
        assert_eq!(files(&home), ["elsewhere", "family.zip"]);
    }
}

#[tokio::test]
async fn it_says_what_it_cannot_export() {
    let server = Fake::start(|_, _| zip(EMPTY.to_vec())).await;
    let home = Home::with_token(&server);
    let to = home.path("family.zip");
    let to = to.display();
    for (flags, words) in [
        ("--page plan", "--page takes an id"),
        ("--space ../..", "--space takes an id"),
        (&format!("--page {ID} --space {ID}"), "cannot be used with"),
        ("--format pdf", "markdown, html"),
    ] {
        let ran = home.run(&format!("export {flags} {to}")).await;
        let said = ran.failed(2);
        assert!(said.contains(words), "{said}");
    }
    assert_eq!(server.lines().len(), 0);
    assert_eq!(files(&home), [""; 0]);
}
