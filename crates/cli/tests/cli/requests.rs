//! What is sent, how often, and what an answer means.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use axum::http::{StatusCode, header};
use axum::response::IntoResponse as _;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio::task::JoinSet;

use crate::support::{Fake, Home, ID, SESSION, error, json, token};

#[tokio::test]
async fn a_command_is_one_request_with_the_token() {
    let server = Fake::always(201, r#"{"id":"1","name":"Parents"}"#).await;
    let home = Home::with_token(&server);
    let ran = home.run("groups create --name Parents").await;
    assert_eq!(ran.printed(), "id: 1\nname: Parents\n");
    let seen = server.seen();
    let [request] = seen.as_slice() else {
        panic!("{seen:?}");
    };
    assert_eq!(request.line, format!("POST /api/workspaces/{ID}/groups"));
    assert_eq!(request.body, r#"{"name":"Parents"}"#);
    let token = format!("Bearer {}", token());
    assert_eq!(request.header("authorization"), Some(token.as_str()));
    assert_eq!(request.header("content-type"), Some("application/json"));
    assert_eq!(request.header("user-agent"), Some("ztl/0.0.0-dev"));
    assert_eq!(request.header("cookie"), None);
    assert_eq!(request.header("origin"), None);
}

#[tokio::test]
async fn a_route_that_refuses_tokens_gets_the_session() {
    let server = Fake::always(204, "").await;
    let home = Home::with_profile(&server.address);
    home.keep_token(&server.address);
    home.keep_session(&server.address);
    assert_eq!(home.run("me end-other-sessions").await.printed(), "");
    let seen = server.seen();
    let cookie = format!("zettel_session={SESSION}");
    assert_eq!(seen[0].header("cookie"), Some(cookie.as_str()));
    assert_eq!(seen[0].header("origin"), Some(server.address.as_str()));
    assert_eq!(seen[0].header("authorization"), None);
}

#[tokio::test]
async fn parameters_go_into_the_address() {
    let server = Fake::always(200, "[1]").await;
    let home = Home::with_token(&server);
    let other = ID.replace("0192", "0193");
    home.run(&format!("pages list --ids {ID} --ids {other}"))
        .await
        .printed();
    let pages = format!("GET /api/workspaces/{ID}/pages?ids={ID}%2C{other}");
    assert_eq!(server.lines(), [pages]);
}

#[tokio::test]
async fn a_path_leads_to_the_route_that_was_meant_or_nowhere() {
    let server = Fake::always(204, "").await;
    let home = Home::with_profile(&server.address);
    home.keep_token(&server.address);
    home.keep_session(&server.address);
    for value in [
        "..", ".", "", ".\n.", ".\t.", "goo\tgle", "google\n", "a/../b", "%2e%2e", "a?b", "a#b",
        "a\\b",
    ] {
        let ran = home
            .run_words(&["me", "disconnect-provider", value, "--yes"])
            .await;
        let said = ran.failed(2);
        assert!(
            said.contains("cannot be a part of an address"),
            "{value:?}: {said}"
        );
    }
    let group = format!("/api/workspaces/{ID}/groups");
    for path in [
        format!("{group}/G/members/../../G2"),
        format!("{group}/G/members/%2e%2e/%2E%2e/G2"),
        format!("{group}/G/.\t./G2"),
        format!("{group}/G2\n"),
        format!("{group}//G2"),
        format!("{group}/G\\..\\G2"),
        format!("{group}/G2#x"),
        format!("{group}/G2?a=\nb"),
    ] {
        let ran = home.run_words(&["raw", "DELETE", &path, "--yes"]).await;
        ran.failed(2);
    }
    assert_eq!(server.lines(), Vec::<String>::new());
    home.run("me disconnect-provider google --yes")
        .await
        .printed();
    assert_eq!(server.lines(), ["DELETE /api/me/sign-in/google"]);
}

/// A server that takes a request and closes the connection.
async fn takes_and_closes() -> (String, JoinSet<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let mut serving = JoinSet::new();
    serving.spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let _ = socket.read(&mut [0; 4096]).await;
        }
    });
    (address, serving)
}

#[tokio::test]
async fn a_lost_answer_says_whether_to_look_first() {
    let (address, _serving) = takes_and_closes().await;
    let home = Home::new()
        .set("ZTL_SERVER", &address)
        .set("ZTL_TOKEN", &token())
        .set("ZTL_WORKSPACE", ID);
    let look = "It may have been done: check first, and do not simply repeat it";
    for (command, want) in [
        (
            "groups create --name x",
            format!("{look}. See `ztl groups list`\n"),
        ),
        (
            "pages trash ID",
            format!("{look}. See `ztl pages get {ID}`\n"),
        ),
        ("raw PUT /api/new", format!("{look}\n")),
        (
            "raw PUT /api/workspaces/W/pages/P/access",
            format!("{look}. See `ztl sharing page-access P`\n"),
        ),
        ("raw GET /api/new", ". Try again\n".to_owned()),
        ("groups list", ". Try again\n".to_owned()),
    ] {
        let command = command.replace("ID", ID);
        let ran = home
            .run(&format!(
                "{command}{}",
                if command.contains("access") {
                    " --yes"
                } else {
                    ""
                }
            ))
            .await;
        let said = ran.failed(8);
        assert!(
            said.starts_with(&format!("ztl: no answer from {address}")),
            "{said}"
        );
        assert!(said.ends_with(&want), "{command}: {said}");
    }
    // A server or a proxy that gives up may have begun.
    for (status, body) in [
        (503, r#"{"code":"unavailable","message":"no","field":null}"#),
        (500, r#"{"code":"internal","message":"no","field":null}"#),
        (504, "<html>"),
        (201, "<html>"),
    ] {
        let server = Fake::always(status, body).await;
        let ran = Home::with_token(&server)
            .run("groups create --name x")
            .await;
        assert!(ran.err.contains(look), "{status}: {ran:?}");
    }
    // Whoever says no has done nothing.
    for (status, body) in [
        (409, r#"{"code":"conflict","message":"no","field":null}"#),
        (404, "<html>"),
    ] {
        let server = Fake::always(status, body).await;
        let ran = Home::with_token(&server)
            .run("groups create --name x")
            .await;
        assert!(!ran.err.contains(look), "{status}: {ran:?}");
    }
}

#[tokio::test]
async fn an_answer_that_nobody_read_is_no_success_after_a_change() {
    let long = format!(r#"{{"secret":"{}"}}"#, "x".repeat(1024 * 1024));
    let server = Fake::start(move |_, _| json(201, &long)).await;
    let home = Home::with_profile(&server.address);
    home.keep_token(&server.address);
    home.keep_session(&server.address);
    let ztl = env!("CARGO_BIN_EXE_ztl");
    let made = "tokens create --name x --scope read --lifetime week --reach.kind workspace \
                --reach.mcp refused --yes";
    for command in [made, "raw POST /api/new"] {
        // The code of `ztl`, and not that of `true`.
        let line = format!("{{ {ztl} {command}; echo $? >&2; }} | true");
        let ran = home.shell(&line).await;
        assert!(
            ran.err
                .starts_with("ztl: it was done, but its answer is lost: "),
            "{ran:?}"
        );
        assert!(ran.err.ends_with("\n1\n"), "{ran:?}");
        assert_eq!(
            ran.err.contains("See `ztl tokens list`"),
            command == made,
            "{ran:?}"
        );
    }
    let ran = home
        .shell(&format!(
            "{{ {ztl} raw GET /api/new; echo $? >&2; }} | true"
        ))
        .await;
    assert_eq!(ran.err, "0\n");
}

#[tokio::test]
async fn a_session_does_where_there_is_no_token() {
    let server = Fake::always(200, "[1]").await;
    let home = Home::with_profile(&server.address);
    home.keep_session(&server.address);
    home.run("groups list").await.printed();
    let cookie = format!("zettel_session={SESSION}");
    assert_eq!(server.seen()[0].header("cookie"), Some(cookie.as_str()));
    // The token can do less, so it comes first.
    home.keep_token(&server.address);
    home.run("groups list").await.printed();
    assert_eq!(server.seen()[1].header("cookie"), None);
    assert!(server.seen()[1].header("authorization").is_some());
}

#[tokio::test]
async fn an_answer_without_end_is_left() {
    let endless = "x".repeat(64 * 1024 * 1024 + 1);
    let body = axum::body::Bytes::from(endless);
    let server = Fake::start(move |_, _| body.clone().into_response()).await;
    let ran = Home::with_token(&server).run("groups list").await;
    assert!(
        ran.failed(1).contains("larger than 67108864 bytes"),
        "{ran:?}"
    );
}

#[tokio::test]
async fn a_server_that_talks_for_ever_is_cut_short() {
    let message = "long ".repeat(10_000);
    let server = Fake::start(move |_, _| error(409, "conflict", &message, None)).await;
    let ran = Home::with_token(&server).run("groups list").await;
    let said = ran.failed(6);
    assert!(said.len() < 1100 && said.ends_with("…\n"), "{said}");
    let message = "long ".repeat(100_000);
    let server = Fake::start(move |_, _| error(409, "conflict", &message, None)).await;
    let ran = Home::with_token(&server).run("groups list -o json").await;
    assert!(ran.failed(1).contains("larger than 65536 bytes"), "{ran:?}");
}

#[tokio::test]
async fn too_fast_is_tried_again_after_the_pause_that_the_server_asks_for() {
    let server = Fake::start(|_, before| match before {
        0 | 1 => {
            let mut answer = error(429, "rate_limited", "too many attempts", None);
            let headers = answer.headers_mut();
            headers.insert(header::RETRY_AFTER, before.to_string().parse().unwrap());
            answer
        }
        _ => json(201, r#"{"id":"1"}"#),
    })
    .await;
    let home = Home::with_token(&server);
    let started = Instant::now();
    home.run("groups create --name Parents").await.printed();
    assert!(started.elapsed() >= Duration::from_secs(1));
    assert_eq!(server.seen().len(), 3);
}

#[tokio::test]
async fn a_long_pause_is_not_waited_for() {
    let server = Fake::start(|_, _| {
        let mut answer = error(429, "rate_limited", "too many attempts", None);
        answer
            .headers_mut()
            .insert(header::RETRY_AFTER, "600".parse().unwrap());
        answer
    })
    .await;
    let ran = Home::with_token(&server).run("groups list").await;
    assert_eq!(
        ran.failed(7),
        "ztl: rate_limited: too many attempts. Try again later\n"
    );
    assert_eq!(server.seen().len(), 1);
}

#[tokio::test]
async fn only_a_request_that_reads_is_sent_again_when_the_server_is_busy() {
    let server = Fake::start(|_, before| match before {
        0 => error(503, "unavailable", "the database does not answer", None),
        _ => json(200, "[1]"),
    })
    .await;
    let home = Home::with_token(&server);
    home.run("groups list").await.printed();
    assert_eq!(server.seen().len(), 2);

    let server = Fake::start(|_, _| error(503, "unavailable", "it is down", None)).await;
    let ran = Home::with_token(&server)
        .run("groups create --name x")
        .await;
    assert_eq!(
        ran.failed(8),
        "ztl: unavailable: it is down. It may have been done: check first, and do not simply repeat it. \
         See `ztl groups list`\n"
    );
    assert_eq!(server.seen().len(), 1);

    let server = Fake::start(|_, _| error(504, "outcome_unknown", "no answer in time", None)).await;
    let ran = Home::with_token(&server)
        .run("groups create --name x")
        .await;
    assert!(ran.failed(8).contains("It may have been done: check first"));
    assert_eq!(server.seen().len(), 1);
}

#[tokio::test]
async fn a_page_of_a_proxy_is_one_line_and_not_the_page() {
    let page = "<html><body>\u{1b}[31mBad gateway</body></html>";
    let html = move |status: u16| {
        move |_: &_, _| {
            let kind = [(header::CONTENT_TYPE, "text/html; charset=utf-8")];
            (StatusCode::from_u16(status).unwrap(), kind, page).into_response()
        }
    };
    // A 404 of a proxy does not say that a group is gone, and its 200 is no success.
    for (status, name, code) in [
        (502, "502 Bad Gateway", 8),
        (404, "404 Not Found", 1),
        (401, "401 Unauthorized", 1),
        (200, "200 OK", 1),
    ] {
        let server = Fake::start(html(status)).await;
        let home = Home::with_token(&server);
        for command in ["groups list", "groups create --name x", "pages trash ID"] {
            let ran = home.run(&command.replace("ID", ID)).await;
            let want = format!(
                "ztl: {} answered {name} with something that is not from Zettel (text/html). Check \
                 the address, and the proxy in front of it if there is one",
                server.address
            );
            let said = ran.failed(code);
            assert!(
                said.starts_with(&want) && said.lines().count() == 1,
                "{said}"
            );
        }
    }
}

#[tokio::test]
async fn a_redirect_is_not_followed_and_gets_no_token() {
    let elsewhere = Fake::always(200, "[1]").await;
    let to = format!("{}/api/x?y", elsewhere.address);
    for status in [301, 302, 303, 307, 308] {
        let to = to.clone();
        let server = Fake::start(move |_, _| {
            let status = StatusCode::from_u16(status).unwrap();
            (status, [(header::LOCATION, to.clone())]).into_response()
        })
        .await;
        let ran = Home::with_token(&server).run("groups list").await;
        let said = ran.failed(1);
        assert!(
            said.contains(&format!("points to {}, but", elsewhere.address)),
            "{said}"
        );
        assert_eq!(server.seen().len(), 1);
    }
    assert_eq!(elsewhere.seen().len(), 0);
}

#[tokio::test]
async fn an_older_server_is_named_with_its_version() {
    for (status, code) in [(404, "unknown_route"), (405, "method_not_allowed")] {
        let server = Fake::start(move |request, _| match request.line.as_str() {
            "GET /api/info" => json(200, r#"{"name":"zettel","version":"0.3.0"}"#),
            _ => error(status, code, "no such route", None),
        })
        .await;
        let ran = Home::with_token(&server).run("groups list").await;
        assert_eq!(
            ran.failed(9),
            "ztl: the server is version 0.3.0 and does not have this command; this ztl is version \
             0.0.0-dev. Update the server, or use the ztl of its version\n"
        );
        let seen = server.seen();
        assert_eq!(seen.len(), 2);
    }
}

#[tokio::test]
async fn an_error_names_the_flag_that_has_to_change() {
    for (command, field, how) in [
        ("groups create --name x", "name", "--name"),
        ("groups rename ID --name x", "group_id", "<GROUP>"),
        ("audit list", "before", "--before"),
        ("groups list", "workspace_id", "--workspace"),
        (
            "pages move ID --parent.in page --parent.page-id ID --order.to last --access-change ask",
            "parent.page_id",
            "--parent.page-id",
        ),
        ("groups list", "something.new", "something.new"),
    ] {
        let server =
            Fake::start(move |_, _| error(409, "conflict", "it clashes", Some(field))).await;
        let ran = Home::with_token(&server)
            .run(&command.replace("ID", ID))
            .await;
        assert_eq!(
            ran.failed(6),
            format!("ztl: conflict: it clashes ({how})\n"),
            "{command}"
        );
    }
}

#[tokio::test]
async fn a_newer_server_is_understood_as_far_as_possible() {
    let server = Fake::start(|_, _| error(409, "page_locked", "somebody edits it", None)).await;
    let ran = Home::with_token(&server).run("groups list").await;
    let said = ran.failed(6);
    assert!(
        said.starts_with("ztl: page_locked: somebody edits it. "),
        "{said}"
    );
    let server = Fake::always(200, r#"[{"id":1,"colour":{"new":[1]}}]"#).await;
    let ran = Home::with_token(&server).run("groups list").await;
    assert_eq!(ran.printed(), "ID  COLOUR.NEW\n1   1\n");
}

#[tokio::test]
async fn no_answer_says_so() {
    // Nobody listens there: the port was free a moment ago.
    let gone = Fake::always(200, "[1]").await.address;
    let home = Home::new()
        .set("ZTL_SERVER", &gone)
        .set("ZTL_TOKEN", &token());
    let ran = home.run(&format!("groups list --workspace {ID}")).await;
    let said = ran.failed(8);
    assert!(
        said.starts_with(&format!("ztl: no answer from {gone}: ")),
        "{said}"
    );
    assert_eq!(said.lines().count(), 1, "{said}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_is_not_shown_at_a_terminal() {
    let file = Fake::start(|_, _| {
        let kind = [(header::CONTENT_TYPE, "application/octet-stream")];
        (kind, "\u{1b}[31mx").into_response()
    })
    .await;
    let home = Home::with_token(&file);
    let mut terminal = home.at_terminal("raw GET /api/new");
    assert_eq!(terminal.ends(), 1);
    let screen = terminal.screen();
    assert!(
        !screen.contains('\u{1b}') && screen.contains("> FILE"),
        "{screen}"
    );
}

#[tokio::test]
async fn raw_reaches_what_no_command_does() {
    let server = Fake::always(200, r#"{"a":1}"#).await;
    let home = Home::with_token(&server);
    assert_eq!(
        home.run("raw get /api/new/thing?a=b").await.printed(),
        "a: 1\n"
    );
    let body = home
        .run_with("raw POST /api/new/thing --body -", "{ \"b\": 2 }")
        .await;
    body.printed();
    let seen = server.seen();
    assert_eq!(
        server.lines(),
        ["GET /api/new/thing?a=b", "POST /api/new/thing"]
    );
    assert_eq!(seen[1].body, r#"{"b":2}"#);
    for elsewhere in [
        "//192.0.2.1/api/x",
        "/\\192.0.2.1/api/x",
        "http://192.0.2.1/api/x",
        "/x",
    ] {
        let ran = home.run(&format!("raw GET {elsewhere}")).await;
        assert!(ran.failed(2).contains("begins with /api/"), "{ran:?}");
    }
    // A page of a proxy is no answer, and a file is written as it is.
    let html =
        Fake::start(|_, _| ([(header::CONTENT_TYPE, "text/html")], "<html>").into_response()).await;
    let ran = Home::with_token(&html).run("raw GET /api/new").await;
    assert!(
        ran.failed(1).contains("not from Zettel (text/html)"),
        "{ran:?}"
    );
    let file = Fake::start(|_, _| {
        let kind = [(header::CONTENT_TYPE, "application/octet-stream")];
        (kind, "\u{1b}[31mx").into_response()
    })
    .await;
    let ran = Home::with_token(&file).run("raw GET /api/new").await;
    assert_eq!(ran.printed(), "\u{1b}[31mx");
    // A known route asks for what its command asks for.
    let group = format!("/api/workspaces/{ID}/groups/{ID}");
    let ran = home.run(&format!("raw DELETE {group}")).await;
    assert!(ran.failed(2).contains("--yes"), "{ran:?}");
    let ran = home.run("raw GET /api/me/sessions").await;
    assert!(ran.failed(3).contains("ztl login --password"), "{ran:?}");
    assert_eq!(server.seen().len(), 2);
}

#[tokio::test]
async fn completions_know_the_routes() {
    for shell in ["bash", "fish", "zsh"] {
        let ran = Home::new().run(&format!("completions {shell}")).await;
        assert!(ran.printed().contains("add-member"), "{shell}");
    }
}

/// Nobody else asks for anything in it: a server of another test may have had the same port a moment ago, and what
/// still looks for that one arrives here too.
const ELSEWHERE: &str = "0192f3a4-5b6c-7d8e-9f00-665544332211";

/// A server whose first connection for [`ELSEWHERE`] breaks after the request has arrived. How many there were.
async fn breaks_once() -> (String, Arc<AtomicUsize>, JoinSet<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let count = Arc::new(AtomicUsize::new(0));
    let connections = Arc::clone(&count);
    let mut serving = JoinSet::new();
    serving.spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0; 4096];
            let read = socket.read(&mut request).await.unwrap_or(0);
            if !String::from_utf8_lossy(&request[..read]).contains(ELSEWHERE) {
                continue;
            }
            let before = connections.fetch_add(1, Ordering::SeqCst);
            if before > 0 {
                let answer = "HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\n[]";
                socket.write_all(answer.as_bytes()).await.unwrap();
            }
        }
    });
    (address, count, serving)
}

#[tokio::test]
async fn a_connection_that_breaks_is_tried_again_only_for_reading() {
    for (command, code, connections) in [("groups list", 0, 2), ("groups create --name x", 8, 1)] {
        let (address, count, _serving) = breaks_once().await;
        let home = Home::new()
            .set("ZTL_SERVER", &address)
            .set("ZTL_TOKEN", &token())
            .set("ZTL_WORKSPACE", ELSEWHERE);
        let ran = home.run(command).await;
        assert_eq!(ran.code, code, "{ran:?}");
        assert_eq!(count.load(Ordering::SeqCst), connections, "{command}");
    }
}

#[tokio::test]
async fn help_is_a_result_and_needs_no_server() {
    let home = Home::new();
    for line in ["--help", "groups --help", "groups create -h", "--version"] {
        assert!(home.run(line).await.printed().contains("ztl"), "{line}");
    }
    let ran = home.run("groups create --name -x").await;
    assert!(ran.failed(2).contains("--name=-x"), "{ran:?}");
    assert!(
        home.run("help groups")
            .await
            .printed()
            .contains("add-member")
    );
    for line in ["", "groups", "nothing", "groups create --nam x"] {
        assert!(home.run(line).await.failed(2).contains("ztl"), "{line}");
    }
}
