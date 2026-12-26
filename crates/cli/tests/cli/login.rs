//! Signing in and out, and what is kept where.

use std::sync::Arc;
use std::time::Duration;

use axum::http::header;
use axum::response::Response;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::support::{Fake, Home, ID, SESSION, Seen, current_token, error, json, token};

const EVERYWHERE: &str = r#"{"kind":"workspace","mcp":"refused"}"#;
const CONFIG: &str = "config/ztl/config.toml";
const CREDENTIALS: &str = "config/ztl/credentials.toml";

fn me() -> String {
    format!(
        r#"{{"user_id":"{ID}","email":"ana@example.org","display_name":"Ana","instance_role":"admin",
        "workspaces":[{{"id":"{ID}","name":"Family","slug":"family","role":"owner"}}]}}"#
    )
}

/// The few routes that signing in needs.
fn answer(request: &Seen) -> Response {
    match request.line.as_str() {
        "GET /api/token" if request.header("authorization").is_some() => {
            json(200, &current_token("read", EVERYWHERE))
        }
        "GET /api/session" => json(
            200,
            &format!(r#"{{"state":"authenticated","me":{}}}"#, me()),
        ),
        "POST /api/auth/login" => {
            let mut answer = json(200, &me());
            let cookies = [
                "other=1; Path=/".to_owned(),
                format!("zettel_session={SESSION}; Path=/; Max-Age=43200; HttpOnly"),
            ];
            for cookie in cookies {
                let cookie = cookie.parse().unwrap();
                answer.headers_mut().append(header::SET_COOKIE, cookie);
            }
            answer
        }
        "POST /api/auth/logout" => json(204, ""),
        line if line.ends_with("/groups") => json(200, "[1]"),
        _ => error(404, "not_found", "not here", None),
    }
}

async fn server() -> Fake {
    Fake::start(|request, _| answer(request)).await
}

#[tokio::test]
async fn a_token_is_checked_and_then_kept_for_its_server() {
    let server = server().await;
    let home = Home::new();
    let line = format!("login --server {} --token-file -", server.address);
    let ran = home.run_with(&line, &format!("{}\n", token())).await;
    assert_eq!(
        ran.printed(),
        format!(
            "profile: home\nserver: {}\nname: Backup\nof: Ana, now member\nworkspace: Family (family)\n\
             scope: read\nmay at most: read\nover MCP at most: read\nwhere: whatever its owner can open\n\
             expires: 2027-01-01 10:00 UTC\n",
            server.address
        )
    );
    assert_eq!((home.mode(CREDENTIALS), home.mode(CONFIG)), (0o600, 0o600));
    assert!(!home.read(CONFIG).contains("ztl_pat_"));
    home.run("groups list").await.printed();
    let groups = format!("GET /api/workspaces/{ID}/groups");
    assert_eq!(server.lines(), ["GET /api/token".to_owned(), groups]);
    // Nothing but the two files and the lock is left behind.
    let left = std::fs::read_dir(home.path("config/ztl")).unwrap().count();
    assert_eq!(left, 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn somebody_at_a_terminal_is_asked_for_server_and_token() {
    let server = server().await;
    let home = Home::new();
    let mut terminal = home.at_terminal("login");
    terminal.wait_for("Server, such as https://notes.example.org: ");
    terminal.types(&format!("{}\n", server.address));
    terminal.wait_for("API token (not shown): ");
    terminal.types(&format!("{}\n", token()));
    assert_eq!(terminal.ends(), 0);
    let screen = terminal.screen();
    assert!(
        !screen.contains(&token()) && screen.contains("scope: read"),
        "{screen}"
    );
}

#[tokio::test]
async fn a_token_that_is_refused_or_no_token_is_not_kept() {
    let server = Fake::start(|_, _| error(401, "unauthenticated", "sign in first", None)).await;
    let home = Home::new();
    let line = format!("login --server {} --token-file -", server.address);
    home.run_with(&line, &token()).await.failed(3);
    let ran = home.run_with(&line, "hunter2").await;
    assert!(!ran.failed(3).contains("hunter2"), "{ran:?}");
    assert_eq!(server.seen().len(), 1);
    home.run("login").await.failed(2);
    let ran = home
        .run(&format!("login --server {}", server.address))
        .await;
    assert_eq!(ran.failed(2), "ztl: say --token-file <FILE>\n");
    for file in [CONFIG, CREDENTIALS] {
        assert!(!home.path(file).exists(), "{file}");
    }
}

#[tokio::test]
async fn a_profile_stays_with_its_server_and_its_workspace() {
    let (ours, other) = (server().await, server().await);
    let home = Home::with_profile(&ours.address);
    let before = home.read(CONFIG);
    let ran = home
        .run_with(
            &format!("login --server {} --token-file -", other.address),
            &token(),
        )
        .await;
    assert!(
        ran.failed(2).contains("Say --profile with another name"),
        "{ran:?}"
    );
    assert_eq!(other.seen().len(), 0);
    home.write(CONFIG, &before.replace(ID, "work"));
    let ran = home.run_with("login --token-file -", &token()).await;
    assert!(ran.failed(2).contains("the workspace family"), "{ran:?}");
    assert!(!home.path(CREDENTIALS).exists());

    let line = format!(
        "login --server {} --profile second --token-file -",
        other.address
    );
    let mine = format!("# mine\n{before}");
    home.write(CONFIG, &mine);
    home.run_with(&line, &token()).await.printed();
    assert!(
        home.read(CONFIG).starts_with(&mine),
        "{}",
        home.read(CONFIG)
    );
    home.run("groups list --profile second").await.printed();
    assert_eq!(other.seen().len(), 2);
    home.run("groups list").await.failed(3);
    home.run_with("login --token-file -", &token())
        .await
        .printed();
    home.run("groups list").await.printed();
}

#[tokio::test]
async fn a_token_that_would_not_be_used_is_not_kept() {
    let server = server().await;
    let home = Home::with_profile(&server.address);
    home.write(
        CONFIG,
        &format!("{}token_command = [\"true\"]\n", home.read(CONFIG)),
    );
    let ran = home.run_with("login --token-file -", &token()).await;
    assert!(ran.failed(2).contains("token_command"), "{ran:?}");
    assert_eq!(server.seen().len(), 0);
}

#[tokio::test]
async fn a_password_makes_a_session_that_is_kept_until_logout() {
    let server = server().await;
    let home = Home::new();
    let line = format!(
        "login --password --server {} --workspace family --email ana@example.org --password-file -",
        server.address
    );
    let ran = home.run_with(&line, "correct horse\n").await;
    let said = ran.printed();
    assert!(
        said.contains("email: ana@example.org\n") && said.contains("12 hours"),
        "{said}"
    );
    let request = &server.seen()[0];
    assert_eq!(
        request.body,
        r#"{"email":"ana@example.org","password":"correct horse","kind":"command_line"}"#
    );
    assert_eq!(request.header("origin"), Some(server.address.as_str()));
    assert_eq!(home.mode("run/ztl/home"), 0o600);
    assert!(!home.read(CONFIG).contains(SESSION) && !home.path(CREDENTIALS).exists());

    // Its id is kept, so nobody has to ask for it again.
    home.run("groups list").await.printed();
    let groups = format!("GET /api/workspaces/{ID}/groups");
    assert_eq!(server.lines()[1..], [groups]);

    // The next one ends the one before.
    home.run_with(&line, "correct horse\n").await.printed();
    let cookie = format!("zettel_session={SESSION}");
    assert_eq!(server.seen()[2].header("cookie"), Some(cookie.as_str()));

    home.run("logout").await.printed();
    let last = server.seen().pop().unwrap();
    assert_eq!(last.line, "POST /api/auth/logout");
    assert_eq!(last.header("cookie"), Some(cookie.as_str()));
    assert!(!home.path("run/ztl/home").exists());
    home.run("groups list").await.failed(3);
}

#[tokio::test]
async fn a_session_has_nowhere_to_stay_without_a_runtime_folder() {
    let server = server().await;
    let home = Home::new().set("XDG_RUNTIME_DIR", "");
    let line = format!(
        "login --password --server {} --email a@example.org --password-file -",
        server.address
    );
    let ran = home.run_with(&line, "x").await;
    assert!(ran.failed(1).contains("XDG_RUNTIME_DIR"), "{ran:?}");
    assert_eq!(server.seen().len(), 0);
}

/// Makes a folder in which nobody can lock or write anything, whoever they are.
fn close(home: &Home, folder: &str) {
    let lock = home.path(folder).join(".lock");
    // It may be there from before.
    let _ = std::fs::remove_file(&lock);
    std::fs::create_dir(lock).unwrap();
}

#[tokio::test]
async fn a_session_without_a_place_is_not_opened() {
    let server = server().await;
    let line = sign_in(&server, "");
    // Neither the settings nor the session, and the one before goes on.
    let home = Home::new().set("XDG_CONFIG_HOME", "/proc/nowhere");
    let ran = home.run_with(&line, "x").await;
    assert!(
        ran.failed(1).contains("cannot write /proc/nowhere"),
        "{ran:?}"
    );
    let home = Home::with_profile(&server.address);
    home.keep_session(&server.address);
    close(&home, "run/ztl");
    let ran = home.run_with(&line, "x").await;
    assert!(ran.failed(1).contains("cannot write"), "{ran:?}");
    let home = Home::new();
    close(&home, "config/ztl");
    home.run_with(&line, "x").await.failed(1);
    assert_eq!(server.lines(), Vec::<String>::new());
}

#[tokio::test]
async fn settings_that_nobody_can_change_do_not_keep_anybody_out() {
    let server = server().await;
    let home = Home::with_profile(&server.address);
    close(&home, "config/ztl");
    home.run_with(&sign_in(&server, ""), "x").await.printed();
    // Without a workspace there is something to add, but nothing that is needed.
    let settings = home
        .read(CONFIG)
        .replace(&format!("workspace = \"{ID}\"\n"), "");
    home.write(CONFIG, &settings);
    let ran = home.run_with(&sign_in(&server, ""), "x").await;
    assert_eq!(ran.code, 0, "{ran:?}");
    assert!(
        ran.err
            .contains("The workspace is not added to the settings"),
        "{ran:?}"
    );
    assert_eq!(home.read(CONFIG), settings);
}

#[tokio::test]
async fn logout_ends_the_session_whatever_cannot_be_written() {
    let server = server().await;
    for line in ["logout", "logout --forget"] {
        for (folder, still_here) in [
            ("config/ztl", "The API token is still kept here."),
            ("run/ztl", "The session has ended on the server."),
        ] {
            let home = Home::with_profile(&server.address);
            home.keep_token(&server.address);
            home.keep_session(&server.address);
            close(&home, folder);
            let before = server.changes().len();
            let ran = home.run(line).await;
            assert!(ran.failed(1).contains(still_here), "{ran:?}");
            assert_eq!(server.changes().len(), before + 1);
            // The other one is forgotten.
            assert_eq!(home.path("run/ztl/home").exists(), folder == "run/ztl");
            assert_eq!(
                home.read(CREDENTIALS).contains("ztl_pat_"),
                folder == "config/ztl"
            );
        }
    }
    // Without a token there is nothing to write in the settings.
    let home = Home::with_profile(&server.address);
    home.keep_session(&server.address);
    close(&home, "config/ztl");
    home.run("logout").await.printed();
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_waits_for_another_ztl_knows_it() {
    let server = server().await;
    let home = Arc::new(Home::with_profile(&server.address));
    let held = std::fs::File::create(home.path("config/ztl/.lock")).unwrap();
    held.lock().unwrap();
    let waiting = Arc::clone(&home);
    let mut work = JoinSet::new();
    work.spawn(async move { waiting.run_with("login --token-file -", &token()).await });
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(!home.path(CREDENTIALS).exists());
    drop(held);
    let ran = work.join_next().await.unwrap().unwrap();
    assert_eq!(ran.code, 0, "{ran:?}");
    assert!(
        ran.err.contains("Another ztl is changing ") && home.path(CREDENTIALS).exists(),
        "{ran:?}"
    );
}

#[tokio::test]
async fn a_logout_without_an_answer_can_be_repeated() {
    let server = Fake::start(|_, before| match before {
        0 => error(503, "unavailable", "busy", None),
        _ => json(204, ""),
    })
    .await;
    let home = Home::with_profile(&server.address);
    home.keep_token(&server.address);
    home.keep_session(&server.address);
    let ran = home.run("logout").await;
    let said = ran.failed(8);
    assert!(
        said.contains("repeat `ztl logout`") && said.contains("under Devices"),
        "{said}"
    );
    assert!(home.path("run/ztl/home").exists());
    assert!(!home.read(CREDENTIALS).contains("ztl_pat_"));
    home.run("logout").await.printed();
    assert!(!home.path("run/ztl/home").exists());
    assert_eq!(server.seen().len(), 2);
    let ran = home.run("logout").await;
    assert_eq!(
        (ran.code, ran.err.as_str()),
        (0, "There was nothing to forget.\n")
    );
}

#[tokio::test]
async fn a_session_is_forgotten_when_somebody_says_so() {
    let gone = Fake::always(200, "").await.address;
    let home = Home::with_profile(&gone);
    home.keep_session(&gone);
    home.run("logout").await.failed(8);
    let ran = home.run("logout --forget").await;
    assert_eq!(ran.code, 0, "{ran:?}");
    assert!(ran.err.contains("under Devices"), "{ran:?}");
    assert!(!home.path("run/ztl/home").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn many_at_once_do_not_lose_what_the_others_keep() {
    let server = server().await;
    let home = Arc::new(Home::with_profile(&server.address));
    home.keep_token(&server.address);
    for round in 0..3 {
        let mut all = JoinSet::new();
        for one in 0..6 {
            let (home, address) = (Arc::clone(&home), server.address.clone());
            all.spawn(async move {
                let line =
                    format!("login --server {address} --profile p{round}{one} --token-file -");
                home.run_with(&line, &token()).await.printed();
            });
        }
        let leaving = Arc::clone(&home);
        all.spawn(async move {
            assert_eq!(leaving.run("logout").await.code, 0);
        });
        while let Some(done) = all.join_next().await {
            done.unwrap();
        }
        let (kept, settings) = (home.read(CREDENTIALS), home.read(CONFIG));
        for name in (0..=round).flat_map(|round| (0..6).map(move |one| format!("p{round}{one}"))) {
            let profile = format!("[profiles.{name}]");
            assert!(
                kept.contains(&profile) && settings.contains(&profile),
                "{name} is not in {kept}"
            );
        }
        assert!(!kept.contains("[profiles.home]"), "{kept}");
        home.run_with("login --token-file -", &token())
            .await
            .printed();
    }
}

fn sign_in(server: &Fake, more: &str) -> String {
    format!(
        "login --password --server {} --email ana@example.org --password-file - {more}",
        server.address
    )
}

#[tokio::test]
async fn a_workspace_that_is_not_mine_is_not_kept() {
    let server = server().await;
    let home = Home::new();
    let ran = home
        .run_with(&sign_in(&server, "--workspace famly"), "x")
        .await;
    assert_eq!(
        ran.failed(2),
        "ztl: you are in no workspace famly. Yours: family\n"
    );
    assert_eq!(
        server.lines(),
        ["POST /api/auth/login", "POST /api/auth/logout"]
    );
    assert!(!home.path(CONFIG).exists() && !home.path("run/ztl/home").exists());

    // One that is there already does not change without a word.
    let home = Home::with_profile(&server.address);
    home.write(CONFIG, &home.read(CONFIG).replace(ID, "famly"));
    let ran = home
        .run_with(&sign_in(&server, "--workspace family"), "x")
        .await;
    let said = ran.failed(2);
    let want = "is for the workspace famly, and not family";
    assert!(
        said.contains(want) && said.contains("config.toml"),
        "{said}"
    );
}

#[tokio::test]
async fn the_only_workspace_is_taken_and_several_are_named() {
    let server = server().await;
    let home = Home::new();
    home.run_with(&sign_in(&server, ""), "x").await.printed();
    assert!(home.read(CONFIG).contains(&format!("workspace = \"{ID}\"")));

    let two = me().replace(
        "\"workspaces\":[",
        &format!(r#""workspaces":[{{"id":"{ID}","name":"Work","slug":"work","role":"member"}},"#),
    );
    let server = Fake::start(move |request, _| match request.line.as_str() {
        "POST /api/auth/login" => with_session(json(200, &two), SESSION),
        _ => answer(request),
    })
    .await;
    let home = Home::new();
    let ran = home.run_with(&sign_in(&server, ""), "x").await;
    assert_eq!(ran.code, 0, "{ran:?}");
    assert!(ran.err.contains("--workspace work|family"), "{ran:?}");
    assert!(!home.read(CONFIG).contains("workspace"));
    home.run("groups list").await.failed(2);
}

const NEW: &str = "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd";

fn with_session(mut answer: Response, secret: &str) -> Response {
    let cookie = format!("zettel_session={secret}; Path=/").parse().unwrap();
    answer.headers_mut().append(header::SET_COOKIE, cookie);
    answer
}

/// Opens a session with whatever it answers, and ends sessions with this status.
async fn opens_a_session(ends: u16) -> Fake {
    Fake::start(move |request, _| match (request.line.as_str(), ends) {
        ("POST /api/auth/logout", 204) => json(204, ""),
        ("POST /api/auth/logout", _) => error(ends, "internal", "no", None),
        _ => with_session(json(200, "{}"), NEW),
    })
    .await
}

#[tokio::test]
async fn a_session_that_nobody_can_use_is_ended() {
    let claim = "session claim-instance --display-name Ana --email a@example.org --workspace-name Family \
                 --password-file /dev/null --token-file /dev/null";
    let accept = "invites accept --account.kind new --account.with.display-name Ana \
                  --account.with.email a@example.org --account.with.password-file /dev/null \
                  --token-file /dev/null --yes";
    for command in [claim, accept, "raw POST /api/setup --session"] {
        let server = opens_a_session(204).await;
        // Somebody else is signed in here, and stays it.
        let home = Home::with_profile(&server.address);
        home.keep_session(&server.address);
        let ran = home.run(command).await;
        assert_eq!(ran.code, 0, "{ran:?}");
        assert!(
            ran.err
                .starts_with("The account exists. Sign in with `ztl login"),
            "{ran:?}"
        );
        assert!(!ran.err.contains("Devices"), "{ran:?}");
        let seen = server.seen();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[1].line, "POST /api/auth/logout");
        let cookie = format!("zettel_session={NEW}");
        assert_eq!(seen[1].header("cookie"), Some(cookie.as_str()));
        assert!(home.read("run/ztl/home").contains(SESSION));
    }
    let server = opens_a_session(500).await;
    let ran = Home::with_profile(&server.address).run(claim).await;
    assert_eq!(ran.code, 0, "{ran:?}");
    let want = "stays open until it ends by itself, or is ended in the browser, under Devices";
    assert!(ran.err.contains(want), "{ran:?}");
}

#[tokio::test]
async fn a_session_with_a_new_secret_goes_on() {
    let server = opens_a_session(204).await;
    let home = Home::with_profile(&server.address);
    home.keep_session(&server.address);
    let change = "me change-password --current-file /dev/null --new-file /dev/null";
    assert_eq!(home.run(change).await.err, "");
    assert!(home.read("run/ztl/home").contains(NEW));
    assert_eq!(home.mode("run/ztl/home"), 0o600);
    assert_eq!(server.seen().len(), 1);
}

#[tokio::test]
async fn whoami_shows_both_and_what_is_accepted() {
    let server = server().await;
    let home = Home::with_profile(&server.address);
    home.write(
        CONFIG,
        &format!("{}insecure_http = true\n", home.read(CONFIG)),
    );
    home.run("whoami").await.failed(3);
    home.keep_token(&server.address);
    home.keep_session(&server.address);
    let ran = home.run("whoami").await;
    let said = ran.printed();
    for line in [
        "profile: home\n",
        "encryption: none, which this profile accepts\n",
        "token.scope: read\n",
        "token.of: Ana, now member\n",
        "token.expires: 2027-01-01 10:00 UTC\n",
        "session.email: ana@example.org\n",
    ] {
        assert!(said.contains(line), "{line} is not in {said}");
    }
    let ran = home.run("whoami -o json").await;
    let known: serde_json::Value = serde_json::from_str(ran.printed()).unwrap();
    assert_eq!(known["token"]["token"]["scope"], "read");
    assert_eq!(known["insecure_http"], true);
    assert!(!ran.out.contains("ztl_pat_") && !ran.out.contains(SESSION));
}

#[tokio::test]
async fn whoami_shows_what_works_and_fails_for_what_does_not() {
    let server = Fake::start(|request, _| match request.line.as_str() {
        "GET /api/session" => json(200, r#"{"state":"anonymous"}"#),
        _ => answer(request),
    })
    .await;
    let home = Home::with_profile(&server.address);
    home.keep_token(&server.address);
    home.keep_session(&server.address);
    let ran = home.run("whoami").await;
    assert_eq!(ran.code, 3);
    assert!(
        ran.out.contains("token.scope: read") && ran.err.contains("the session has ended"),
        "{ran:?}"
    );
}

#[tokio::test]
async fn a_workspace_may_be_said_by_its_address() {
    let server = server().await;
    let home = Home::with_token(&server).set("ZTL_WORKSPACE", "family");
    home.run("groups list").await.printed();
    assert_eq!(
        server.lines(),
        [
            "GET /api/token".to_owned(),
            format!("GET /api/workspaces/{ID}/groups")
        ]
    );
    let ran = home.run("groups list --workspace work").await;
    assert_eq!(
        ran.failed(2),
        "ztl: the API token is for the workspace family, not for work\n"
    );
}

#[tokio::test]
async fn login_accepts_plain_http_only_when_told() {
    let home = Home::new();
    let line = "login --server http://192.0.2.1 --token-file -";
    let ran = home.run_with(line, &token()).await;
    assert!(ran.failed(2).contains("--insecure-http"), "{ran:?}");
    let proxy = server().await;
    let home = home.set("http_proxy", &proxy.address);
    let ran = home
        .run_with(&format!("{line} --insecure-http"), &token())
        .await;
    // The proxy sees the whole address, which our server does not know.
    ran.failed(5);
    assert_eq!(proxy.lines(), ["GET http://192.0.2.1/api/token"]);
}

/// Answers like [`server`], and to `held` only when it is told to.
async fn holds(held: &'static str) -> (Fake, Arc<Semaphore>) {
    let gate = Arc::new(Semaphore::new(0));
    let wait = Arc::clone(&gate);
    let server = Fake::start_slow(move |request, _| {
        let wait = Arc::clone(&wait);
        async move {
            if request.line == held {
                wait.acquire().await.unwrap().forget();
            }
            match request.line.as_str() {
                "POST /api/auth/login" => with_session(json(200, &me()), NEW),
                _ => answer(&request),
            }
        }
    })
    .await;
    (server, gate)
}

#[tokio::test(flavor = "multi_thread")]
async fn two_that_make_one_profile_do_not_mix_it() {
    let (slow, gate) = holds("GET /api/token").await;
    let quick = server().await;
    let home = Arc::new(Home::new());
    let line = |server: &Fake| format!("login --server {} --token-file -", server.address);
    let (first, late) = (Arc::clone(&home), line(&slow));
    let mut work = JoinSet::new();
    work.spawn(async move { first.run_with(&late, &token()).await });
    while slow.seen().is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    home.run_with(&line(&quick), &token()).await.printed();
    gate.add_permits(1);
    let ran = work.join_next().await.unwrap().unwrap();
    assert!(
        ran.failed(2).contains("made for something else meanwhile"),
        "{ran:?}"
    );
    home.run("groups list").await.printed();
    assert_eq!((slow.seen().len(), quick.seen().len()), (1, 2));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_logout_leaves_a_newer_session() {
    let (server, gate) = holds("POST /api/auth/logout").await;
    let home = Arc::new(Home::with_profile(&server.address));
    home.keep_session(&server.address);
    let leaving = Arc::clone(&home);
    let mut work = JoinSet::new();
    work.spawn(async move { leaving.run("logout").await });
    while server.seen().is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    home.run_with(&sign_in(&server, ""), "x").await.printed();
    gate.add_permits(1);
    let ran = work.join_next().await.unwrap().unwrap();
    assert_eq!(ran.code, 0, "{ran:?}");
    assert!(home.read("run/ztl/home").contains(NEW));
}
