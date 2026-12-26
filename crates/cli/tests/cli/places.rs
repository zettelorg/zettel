//! Where things are kept when that is not simple: several at once, and folders that nobody can write in.

use std::sync::Arc;
use std::time::Duration;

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
