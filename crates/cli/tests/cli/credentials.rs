//! Where a token and a session go, and where they never do.

use crate::support::{Fake, Home, ID, SESSION, token};

/// A command that leaves a file behind if it is run at all.
fn token_command(home: &Home, server: &str, script: &str) {
    let mark = home.path("was-run");
    home.write(
        "config/ztl/config.toml",
        &format!(
            "default = \"home\"\n[profiles.home]\nserver = \"{server}\"\nworkspace = \"{ID}\"\n\
             token_command = [\"sh\", \"-c\", '''touch {}; {script}''']\n",
            mark.display()
        ),
    );
}

#[tokio::test]
async fn a_token_goes_only_to_the_server_of_its_profile() {
    let ours = Fake::always(200, "[1]").await;
    let other = Fake::always(200, "[1]").await;
    let home = Home::with_profile(&ours.address);
    home.keep_token(&ours.address);
    home.keep_session(&ours.address);
    home.run("groups list").await.printed();
    let sent = format!("Bearer {}", token());
    assert_eq!(ours.seen()[0].header("authorization"), Some(sent.as_str()));

    // The same machine at another port, and the same port under another name.
    let localhost = ours.address.replace("127.0.0.1", "localhost");
    for server in [&other.address, &localhost] {
        for command in ["groups list", "me list-sessions"] {
            let ran = home
                .run(&format!("{command} --server {server} --workspace {ID}"))
                .await;
            let said = ran.failed(3);
            assert!(
                said.contains(&format!("the profile home is for {}", ours.address)),
                "{said}"
            );
        }
        let home = Home::with_profile(&ours.address).set("ZTL_SERVER", server);
        home.keep_token(&ours.address);
        home.run("groups list").await.failed(3);
        // A route for anybody gets nothing to know us by.
        home.keep_session(&ours.address);
        home.run("server info").await;
    }
    assert_eq!(ours.seen().len(), 2);
    for request in ours.seen().iter().skip(1).chain(&other.seen()) {
        assert_eq!(request.line, "GET /api/info");
        assert_eq!(
            (request.header("cookie"), request.header("authorization")),
            (None, None)
        );
    }
}

#[tokio::test]
async fn a_token_command_is_not_even_started_for_another_server() {
    let ours = Fake::always(200, "[1]").await;
    let other = Fake::always(200, "[1]").await;
    let home = Home::new();
    token_command(&home, &ours.address, &format!("echo {}", token()));
    let line = format!("groups list --workspace {ID} --server {}", other.address);
    home.run(&line).await.failed(3);
    assert!(!home.path("was-run").exists());
    assert_eq!(other.seen().len(), 0);

    home.run("groups list").await.printed();
    assert!(home.path("was-run").exists());
    let sent = format!("Bearer {}", token());
    assert_eq!(ours.seen()[0].header("authorization"), Some(sent.as_str()));
}

#[tokio::test]
async fn a_changed_address_in_the_settings_takes_no_token_along() {
    let ours = Fake::always(200, "[1]").await;
    let other = Fake::always(200, "[1]").await;
    let home = Home::with_profile(&other.address);
    home.keep_token(&ours.address);
    home.keep_session(&ours.address);
    home.run("groups list").await.failed(3);
    home.run("me list-sessions").await.failed(3);
    assert_eq!(other.seen().len(), 0);
}

#[tokio::test]
async fn a_variable_comes_before_the_profile_and_a_flag_before_both() {
    let server = Fake::always(200, "[1]").await;
    let home = Home::with_profile("https://notes.example.org");
    home.keep_token("https://notes.example.org");
    let (variable, flag) = (ID.replace("0192", "0193"), ID.replace("0192", "0194"));
    let home = home
        .set("ZTL_SERVER", &server.address)
        .set("ZTL_WORKSPACE", &variable)
        .set("ZTL_TOKEN", &token());
    home.run("groups list").await.printed();
    home.run(&format!("groups list --workspace {flag}"))
        .await
        .printed();
    let groups = |workspace| format!("GET /api/workspaces/{workspace}/groups");
    assert_eq!(server.lines(), [groups(&variable), groups(&flag)]);
}

#[tokio::test]
async fn a_workspace_of_another_server_is_not_used() {
    let server = Fake::always(200, "[1]").await;
    let home = Home::with_profile("https://notes.example.org")
        .set("ZTL_SERVER", &server.address)
        .set("ZTL_TOKEN", &token());
    let ran = home.run("groups list").await;
    assert!(ran.failed(2).contains("--workspace"), "{ran:?}");
    assert_eq!(server.seen().len(), 0);
}

#[tokio::test]
async fn a_file_that_others_can_read_is_refused() {
    let server = Fake::always(200, "[1]").await;
    let home = Home::with_profile(&server.address);
    home.keep_token(&server.address);
    home.keep_session(&server.address);
    for (file, command) in [
        ("config/ztl/credentials.toml", "groups list"),
        ("run/ztl/home", "me list-sessions"),
    ] {
        for mode in [0o644, 0o640, 0o604] {
            home.allow(file, mode);
            let ran = home.run(command).await;
            assert!(ran.failed(1).contains("other people may read"), "{ran:?}");
        }
        home.allow(file, 0o600);
        home.run(command).await.printed();
    }
    for mode in [0o777, 0o770, 0o707] {
        home.allow("config/ztl", mode);
        let ran = home.run("groups list").await;
        assert!(ran.failed(1).contains("chmod 700"), "{ran:?}");
    }
    home.allow("config/ztl", 0o755);
    // Whoever can change the settings can choose what is run for a token.
    home.allow("config/ztl/config.toml", 0o664);
    let ran = home.run("groups list").await;
    assert!(ran.failed(1).contains("other people may change"), "{ran:?}");
    assert_eq!(server.seen().len(), 2);
}

#[tokio::test]
async fn no_message_repeats_a_secret() {
    let server = Fake::always(200, "[1]").await;
    let mut said = Vec::new();
    // Broken in ways whose error would quote the line.
    let home = Home::with_profile(&server.address);
    let token = token();
    for broken in [
        format!("[profiles]\nhome = \"{token}\"\n"),
        format!("[profiles.home]\nserver = 1\ntoken = \"{token}\"\n"),
        format!("[profiles.home]\ntoken = \"{token}\n"),
        format!(
            "[profiles.home]\nserver = \"{}\"\ntoken = \"{token}0\"\n",
            server.address
        ),
    ] {
        home.write_secret("config/ztl/credentials.toml", &broken);
        said.push(home.run("groups list").await.failed(1).to_owned());
    }
    home.write_secret("run/ztl/home", &format!("secret = \"{SESSION}\nserver"));
    said.push(home.run("me list-sessions").await.failed(1).to_owned());
    let almost = Home::with_profile(&server.address).set("ZTL_TOKEN", &format!("{token}0"));
    said.push(almost.run("groups list").await.failed(3).to_owned());
    let command = Home::new();
    token_command(&command, &server.address, &format!("echo x{token}"));
    said.push(command.run("groups list").await.failed(3).to_owned());
    // In the wrong place.
    for settings in [
        format!("token_command = \"echo {token}\""),
        format!("token_command = [\"{token}\"]"),
        format!("token = \"{token}\""),
        format!("workspace = [\"{token}\"]"),
        format!("token_command = [\"{token}\""),
    ] {
        let home = Home::with_profile(&server.address);
        let profile = std::fs::read_to_string(home.path("config/ztl/config.toml")).unwrap();
        let profile = profile.replace(&format!("workspace = \"{ID}\"\n"), "");
        home.write("config/ztl/config.toml", &format!("{profile}{settings}\n"));
        let ran = home.run(&format!("groups list --workspace {ID}")).await;
        assert!(ran.code == 1 || ran.code == 3, "{ran:?}");
        said.push(ran.err);
    }
    let home = Home::with_profile(&server.address);
    for words in [
        ["--profile", &token, "groups", "list"],
        ["--server", &token, "groups", "list"],
        ["groups", "list", "--workspace", &token],
        ["groups", "list", &token, "x"],
        ["groups", "create", "--token", &token],
        ["raw", "GET", &token, "--session"],
    ] {
        let ran = home.run_words(&words).await;
        assert_ne!(ran.code, 0, "{ran:?}");
        let lines = ran.err.lines().filter(|line| !line.is_empty());
        said.extend(lines.map(str::to_owned));
    }
    for text in said {
        assert_eq!(text.lines().count(), 1, "{text}");
        assert!(
            !text.contains(&token[8..40]) && !text.contains(&SESSION[..20]),
            "{text}"
        );
    }
    assert_eq!(server.seen().len(), 0);
}

#[tokio::test]
async fn a_token_command_that_fails_says_so() {
    let server = Fake::always(200, "[1]").await;
    let home = Home::new();
    // What it printed until then is not used and not shown.
    token_command(&home, &server.address, &format!("echo {}; exit 3", token()));
    let ran = home.run("groups list").await;
    let failed = "ztl: the token_command of the profile home failed: exit status: 3\n";
    assert_eq!(ran.failed(3), failed);
    assert_eq!(server.seen().len(), 0);
}

#[tokio::test]
async fn a_token_command_does_not_take_what_is_piped_in() {
    let server = Fake::always(201, "{}").await;
    let home = Home::new();
    token_command(
        &home,
        &server.address,
        &format!("cat >&2; echo {}", token()),
    );
    let ran = home
        .run_with("groups create --body -", r#"{"name":"x"}"#)
        .await;
    assert_eq!((ran.code, ran.err.as_str()), (0, ""), "{ran:?}");
    assert_eq!(server.seen()[0].body, r#"{"name":"x"}"#);
}

#[tokio::test]
async fn plain_http_leaves_this_machine_only_when_it_was_accepted() {
    let home = Home::new()
        .set("ZTL_TOKEN", &token())
        .set("ZTL_WORKSPACE", ID);
    for command in ["groups list", "server info", "raw GET /api/info"] {
        let ran = home
            .run(&format!("{command} --server http://192.0.2.1"))
            .await;
        let said = ran.failed(2);
        assert!(said.contains("ztl login --insecure-http"), "{said}");
    }
    // Nobody is at that address, so accepting it is seen by who is asked: a proxy. Whoever accepted it
    // for one server did not do so for another.
    let proxy = Fake::always(200, "[1]").await;
    let home = Home::with_profile("http://192.0.2.1").set("http_proxy", &proxy.address);
    let accepted = std::fs::read_to_string(home.path("config/ztl/config.toml")).unwrap();
    home.write(
        "config/ztl/config.toml",
        &format!("{accepted}insecure_http = true\n"),
    );
    home.keep_token("http://192.0.2.1");
    home.run("groups list").await.printed();
    home.run("server info --server http://192.0.2.2")
        .await
        .failed(2);
    assert_eq!(proxy.seen().len(), 1);
}

#[tokio::test]
async fn a_proxy_does_not_get_what_stays_on_this_machine() {
    let proxy = Fake::always(200, "[1]").await;
    let server = Fake::always(200, "[1]").await;
    let home = Home::with_token(&server).set("http_proxy", &proxy.address);
    home.run("groups list").await.printed();
    assert_eq!((proxy.seen().len(), server.seen().len()), (0, 1));
}

#[tokio::test]
async fn whoever_is_not_signed_in_is_told_how() {
    let home = Home::new();
    let ran = home.run("groups list").await;
    assert_eq!(
        ran.failed(3),
        "ztl: no server: sign in with `ztl login`, or say --server\n"
    );
    let ran = home.run("groups list --profile work").await;
    assert!(
        ran.failed(3).contains("ztl login --profile work"),
        "{ran:?}"
    );
    let ran = home.run("groups list --profile ../x").await;
    ran.failed(2);
    let server = Fake::always(200, "[1]").await;
    let home = Home::with_profile(&server.address);
    let ran = home.run("groups list").await;
    assert!(
        ran.failed(3).contains("sign in with `ztl login`"),
        "{ran:?}"
    );
    let ran = home.run("me list-sessions").await;
    assert!(ran.failed(3).contains("`ztl login --password`"), "{ran:?}");
}

#[tokio::test]
async fn settings_with_a_mistake_name_it() {
    let home = Home::new();
    home.write(
        "config/ztl/config.toml",
        "[profiles.home]\nserver = \"https://a.example\"\ntokn = 1\n",
    );
    let ran = home.run("server info").await;
    assert!(
        ran.failed(1).contains("config.toml, line 3 (tokn): "),
        "{ran:?}"
    );
}
