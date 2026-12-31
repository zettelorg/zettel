//! Where things are kept when that is not simple: several at once, and folders that nobody can write in.

use std::sync::Arc;
use std::time::Duration;
use zettel_test_support::until;

use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::login::{CONFIG, CREDENTIALS, NEW, answer, me, server, sign_in, with_session};
use crate::support::{Fake, Home, ID, json, token};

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
                // It may say that it waits for another one: it does, if the machine is busy.
                let run = home.run_with(&line, &token()).await;
                assert_eq!(run.code, 0, "{run:?}");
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
    until("the slow server is asked", async || {
        Ok(!slow.seen().is_empty())
    })
    .await
    .unwrap();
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
    until("the server is asked", async || {
        Ok(!server.seen().is_empty())
    })
    .await
    .unwrap();
    home.run_with(&sign_in(&server, ""), "x").await.printed();
    gate.add_permits(1);
    let ran = work.join_next().await.unwrap().unwrap();
    assert_eq!(ran.code, 0, "{ran:?}");
    assert!(home.read("run/ztl/home").contains(NEW));
}

/// Settings that are a link to a file next to which nobody can make another one, whoever they are: the name
/// of a new file would be too long. Other tools keep settings in places like that.
fn settings_elsewhere(home: &Home, settings: &str) {
    use std::os::unix::fs::symlink;
    /// The longest path that the system takes, without the name of the file.
    const ROOM: usize = 4080;
    let mut near = home.path("");
    let mut length = near.to_str().unwrap().trim_end_matches('/').len();
    // Each folder is reached by a link of its own: what a link says may have 1024 bytes on some file systems.
    for step in 0.. {
        let left = ROOM - length;
        if left == 0 {
            break;
        }
        // No name may be longer than 255, and none may be empty at the end.
        let name = if left > 255 { 200 } else { left - 1 };
        let folder = near.join("x".repeat(name));
        std::fs::create_dir(&folder).unwrap();
        near = home.path(&format!("far-{step}"));
        symlink(folder, &near).unwrap();
        length += name + 1;
    }
    let file = near.join("config.toml");
    std::fs::write(&file, settings).unwrap();
    std::fs::remove_file(home.path(CONFIG)).unwrap();
    symlink(file, home.path(CONFIG)).unwrap();
}

#[tokio::test]
async fn a_token_is_kept_beside_settings_that_nobody_can_change() {
    let server = server().await;
    let home = Home::with_profile(&server.address);
    let workspace = format!("workspace = \"{ID}\"\n");
    let settings = home.read(CONFIG).replace(&workspace, "");
    settings_elsewhere(&home, &settings);
    let ran = home.run_with("login --token-file -", &token()).await;
    assert_eq!(ran.code, 0, "{ran:?}");
    let note = "The workspace is not added to the settings: cannot write ";
    assert!(
        ran.err.starts_with(note) && ran.err.contains("say --workspace"),
        "{ran:?}"
    );
    assert!(home.read(CREDENTIALS).contains("ztl_pat_"));
    assert_eq!(home.read(CONFIG), settings);
    home.run(&format!("groups list --workspace {ID}"))
        .await
        .printed();
    // A profile that is not there has to be written, and without it the token has no use.
    let line = format!(
        "login --server {} --profile new --token-file -",
        server.address
    );
    home.run_with(&line, &token()).await.failed(1);
    assert!(!home.read(CREDENTIALS).contains("[profiles.new]"));
}

/// A server that takes the place of the session away while it opens one. What it answers to a sign-in has
/// this body.
async fn takes_the_place(home: &Home, body: String) -> Fake {
    let place = home.path("run/ztl/home");
    Fake::start(move |request, _| {
        if request.line != "POST /api/auth/login" {
            return answer(request);
        }
        let _ = std::fs::remove_file(&place);
        std::fs::create_dir_all(&place).unwrap();
        with_session(json(200, &body), NEW)
    })
    .await
}

#[tokio::test]
async fn a_session_that_cannot_be_kept_is_ended() {
    let home = Home::new();
    let server = takes_the_place(&home, me()).await;
    // With a session before and without one.
    for before in [false, true] {
        if before {
            let place = home.path("run/ztl/home");
            std::fs::remove_dir(place).unwrap();
            home.keep_session(&server.address);
        }
        let seen = server.seen().len();
        home.run_with(&sign_in(&server, "--profile home"), "x")
            .await
            .failed(1);
        let seen = server.seen().split_off(seen);
        let lines: Vec<_> = seen.iter().map(|request| request.line.as_str()).collect();
        assert_eq!(
            lines,
            ["POST /api/auth/login", "POST /api/auth/logout"],
            "{before}"
        );
        let cookie = format!("zettel_session={NEW}");
        assert_eq!(seen[1].header("cookie"), Some(cookie.as_str()));
    }
}

#[tokio::test]
async fn a_session_with_an_answer_that_is_not_understood_is_ended() {
    let server = Fake::start(|request, _| match request.line.as_str() {
        "POST /api/auth/login" => with_session(json(200, r#"{"new":"form"}"#), NEW),
        _ => answer(request),
    })
    .await;
    let ran = Home::new().run_with(&sign_in(&server, ""), "x").await;
    assert!(
        ran.failed(1).contains("is not what this ztl expects"),
        "{ran:?}"
    );
    assert_eq!(
        server.lines(),
        ["POST /api/auth/login", "POST /api/auth/logout"]
    );
}

#[tokio::test]
async fn what_stays_open_is_said_even_if_the_file_stays_too() {
    let gone = Fake::always(200, "").await.address;
    let home = Home::with_profile(&gone);
    home.keep_session(&gone);
    close(&home, "run/ztl");
    let ran = home.run("logout --forget").await;
    let said = ran.failed(1);
    assert!(
        said.contains("under Devices") && said.contains("no answer from"),
        "{said}"
    );
}

#[tokio::test]
async fn an_answer_is_shown_even_if_the_session_cannot_be_kept() {
    let home = Home::new();
    let place = home.path("run/ztl");
    let server = Fake::start(move |request, _| {
        if request.line == "POST /api/auth/logout" {
            return json(204, "");
        }
        let lock = place.join(".lock");
        let _ = std::fs::remove_file(&lock);
        let _ = std::fs::create_dir(lock);
        with_session(json(200, r#"{"once":"only"}"#), NEW)
    })
    .await;
    home.write(
        CONFIG,
        &format!(
            "default = \"home\"\n[profiles.home]\nserver = \"{}\"\n",
            server.address
        ),
    );
    home.keep_session(&server.address);
    for command in [
        "me change-profile --display-name Ana",
        "raw --session POST /api/new",
    ] {
        let ran = home.run(command).await;
        assert_eq!((ran.code, ran.out.as_str()), (1, "once: only\n"), "{ran:?}");
    }
}
