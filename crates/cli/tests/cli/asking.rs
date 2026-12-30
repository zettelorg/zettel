//! Questions: when they are asked, and what happens where nobody can answer.

use axum::response::Response;
use rustix::process::Signal;

use crate::support::{Fake, Home, ID, error, json, page};

#[tokio::test(flavor = "multi_thread")]
async fn what_cannot_be_taken_back_is_asked_about() {
    let server = Fake::always(204, "").await;
    let home = Home::with_token(&server);
    for command in [
        "groups delete ID",
        "groups add-member ID ID",
        "pages delete ID",
    ] {
        let command = command.replace("ID", ID);
        let ran = home.run(&command).await;
        assert!(ran.failed(2).contains("say --yes"), "{ran:?}");

        for answer in ["\n", "n\n", "yess\n"] {
            let mut terminal = home.at_terminal(&command);
            terminal.wait_for("Go on? [y/N] ");
            let screen = terminal.screen();
            assert!(
                screen.contains(&command) && screen.contains(&server.address),
                "{screen}"
            );
            terminal.types(answer);
            assert_eq!(terminal.ends(), 1);
            assert!(
                terminal.screen().contains("ztl: nothing was done"),
                "{}",
                terminal.screen()
            );
        }
    }
    assert_eq!(server.changes().len(), 0);

    let mut terminal = home.at_terminal(&format!("groups delete {ID}"));
    terminal.wait_for("Go on? [y/N] ");
    terminal.types("y\n");
    assert_eq!(terminal.ends(), 0);
    home.run(&format!("groups delete {ID} --yes"))
        .await
        .printed();
    assert_eq!(server.changes().len(), 2);
}

/// A server that refuses whatever it has to ask about, as the real one does if other people could see the page then.
async fn shared_there() -> Fake {
    Fake::start(|request, _| {
        if request.line.starts_with("GET ") || request.body.contains(r#""access_change":"accept""#)
        {
            return json(200, &page("Soup"));
        }
        error(409, "access_would_change", "other people can see it", None)
    })
    .await
}

/// Whoever types a command may not know who reads what there. The server knows, and they are asked.
#[tokio::test(flavor = "multi_thread")]
async fn a_person_is_asked_if_other_people_could_see_a_page() {
    let server = shared_there().await;
    let home = Home::with_token(&server);
    for command in [
        format!("pages move {ID} --space-id {ID}"),
        format!("pages restore {ID} --space-id {ID}"),
    ] {
        let before = server.changes().len();
        let mut terminal = home.at_terminal(&command);
        terminal.wait_for("Go on? [y/N] ");
        let screen = terminal.screen();
        for line in [
            "This changes who can see the page.\n",
            "  page: \"Soup\"\n",
            &format!("  space-id: {ID}\n"),
        ] {
            assert!(screen.contains(line), "{line} is not in {screen}");
        }
        terminal.types("n\n");
        assert_eq!(terminal.ends(), 1);
        assert_eq!(server.changes().len(), before + 1);

        let mut terminal = home.at_terminal(&command);
        terminal.wait_for("Go on? [y/N] ");
        terminal.types("y\n");
        assert_eq!(terminal.ends(), 0);
        let sent = server.changes().split_off(before + 1);
        let [asked, agreed] = sent.as_slice() else {
            panic!("{sent:?}");
        };
        assert!(asked.body.contains(r#""access_change":"ask""#), "{asked:?}");
        assert!(agreed.body.contains(r#""access_change":"accept""#));
        // It is another change than the one that was refused.
        assert_ne!(asked.header("change-key"), agreed.header("change-key"));
    }
}

/// A script says it with either of two flags, and hears what to say if it has not.
#[tokio::test(flavor = "multi_thread")]
async fn a_script_says_that_other_people_may_see_a_page() {
    let server = shared_there().await;
    let home = Home::with_token(&server);
    let command = format!("pages move {ID} --space-id {ID}");
    let ran = home.run(&command).await;
    assert!(ran.failed(6).contains("--access-change accept"), "{ran:?}");
    for yes in ["--access-change accept", "--yes"] {
        home.run(&format!("{command} {yes}")).await.printed();
    }
    // Whoever has said `ask` has the answer, at a terminal too.
    let mut terminal = home.at_terminal(&format!("{command} --access-change ask"));
    assert_eq!(terminal.ends(), 6);
    assert_eq!(server.changes().len(), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_shows_what_is_agreed_to() {
    let server = Fake::always(204, "").await;
    let home = Home::with_profile(&server.address);
    home.keep_token(&server.address);
    home.keep_session(&server.address);
    let secret = home.path("secret");
    home.write("secret", "s3cret");
    home.write("body", r#"{ "everyone": true, "level": "full" }"#);
    let body = home.path("body");
    let (secret, body) = (secret.display(), body.display());
    for (command, lines) in [
        (
            "sharing set-page-access ID --everyone true --level full".to_owned(),
            vec!["everyone: true", "level: full"],
        ),
        (
            format!("sharing set-page-access ID --body {body}"),
            vec!["everyone: true", "level: full"],
        ),
        (
            "members change-role ID --role owner".to_owned(),
            vec!["role: owner"],
        ),
        (
            "tokens create --name Script --scope admin --lifetime year --reach.kind workspace"
                .to_owned(),
            vec![
                "scope: admin",
                "lifetime: year",
                "reach.kind: workspace",
                "name: Script",
            ],
        ),
        (
            "spaces create --name x --everyone view".to_owned(),
            vec!["everyone: view"],
        ),
        (
            "workspaces delete --confirm family".to_owned(),
            vec!["confirm: family"],
        ),
        (
            format!("session reset-password --token-file {secret} --password-file {secret}"),
            vec!["password: (not shown)", "token: (not shown)"],
        ),
        (
            format!("raw PUT /api/workspaces/W/pages/P/access --body {body}"),
            vec!["PUT /api/workspaces/W/pages/P/access", "level: full"],
        ),
        (
            format!("raw DELETE /api/new?a=b --body {body}"),
            vec![
                "DELETE /api/new?a=b",
                "everyone: (this ztl does not know what this is)",
            ],
        ),
    ] {
        let mut terminal = home.at_terminal(&command.replace("ID", ID));
        terminal.wait_for("Go on? [y/N] ");
        let screen = terminal.screen();
        for line in lines {
            assert!(
                screen.contains(&format!("  {line}\n")),
                "{line} is not in {screen}"
            );
        }
        assert!(!screen.contains("s3cret"), "{screen}");
        terminal.types("n\n");
        assert_eq!(terminal.ends(), 1);
    }
    assert_eq!(server.changes().len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_password_is_typed_twice() {
    let server = Fake::always(204, "").await;
    let home = Home::with_profile(&server.address);
    home.keep_session(&server.address);
    let mut terminal = home.at_terminal("me change-password");
    terminal.wait_for("current (not shown): ");
    // An arrow, and Ctrl-Z.
    terminal.types("hunter\u{1b}[D2\r");
    terminal.wait_for("no character. Once more.\ncurrent (not shown): ");
    terminal.types("hunter\u{1a}2\r");
    terminal.wait_for("no character. Once more.\ncurrent (not shown): \nThere was a key in it that is no character. Once more.\ncurrent (not shown): ");
    terminal.types("hunter2\r");
    terminal.wait_for("new (not shown): ");
    terminal.types("correct horse\r");
    terminal.wait_for("new again (not shown): ");
    terminal.types("corect horse\r");
    terminal.wait_for("from the beginning.\nnew (not shown): ");
    terminal.types("correct horse\r");
    terminal.wait_for("from the beginning.\nnew (not shown): \nnew again (not shown): ");
    assert_eq!(server.seen().len(), 0);
    terminal.types("correct horse\r");
    assert_eq!(terminal.ends(), 0);
    let body = r#"{"current":"hunter2","new":"correct horse"}"#;
    assert_eq!(server.seen()[0].body, body);
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_ends_it_leaves_the_terminal_as_it_was() {
    let server = Fake::always(204, "").await;
    let home = Home::with_profile(&server.address);
    home.keep_session(&server.address);
    for (signal, code) in [(Signal::TERM, 143), (Signal::INT, 130)] {
        let mut terminal = home.at_terminal("me change-password");
        terminal.wait_for("(not shown): ");
        assert!(!terminal.has_echo());
        terminal.gets(signal);
        assert_eq!(terminal.ends(), code);
        assert!(terminal.has_echo());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_names_the_page_if_it_can() {
    for (answer, want) in [
        (
            json(200, &page("Soup\u{e0041}\u{200b}")),
            "  page: \"Soup\"\n",
        ),
        (json(200, &page("")), "  page: (a page without a title)\n"),
        (error(404, "not_found", "no", None), ""),
        (json(200, "{}"), ""),
    ] {
        let (parts, body) = answer.into_parts();
        let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
        let server = Fake::start(move |request, _| match request.line.split(' ').next() {
            Some("GET") => Response::from_parts(parts.clone(), body.clone().into()),
            _ => json(204, ""),
        })
        .await;
        let home = Home::with_token(&server);
        for command in [
            format!("pages delete {ID}"),
            format!("raw DELETE /api/workspaces/{ID}/pages/{ID}"),
        ] {
            let mut terminal = home.at_terminal(&command);
            terminal.wait_for("Go on? [y/N] ");
            let screen = terminal.screen();
            assert!(screen.contains(want), "{want} is not in {screen}");
            assert_eq!(screen.contains("page: "), !want.is_empty(), "{screen}");
            assert_eq!(server.changes().len(), 0);
            terminal.types("n\n");
            assert_eq!(terminal.ends(), 1);
        }
        // Nobody reads it where nobody is asked.
        let before = server.seen().len();
        home.run(&format!("pages delete {ID} --yes"))
            .await
            .printed();
        assert_eq!(server.seen().len(), before + 1);
        home.run(&format!("pages delete {ID}")).await.failed(2);
        assert_eq!(server.seen().len(), before + 1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_does_not_wait_for_ever_for_a_title() {
    let server = Fake::start_slow(|_, _| std::future::pending()).await;
    let home = Home::with_token(&server);
    let mut terminal = home.at_terminal(&format!("pages delete {ID}"));
    terminal.wait_for("Go on? [y/N] ");
    terminal.types("n\n");
    assert_eq!(terminal.ends(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_secret_is_asked_for_without_showing_it() {
    let server = Fake::always(204, "").await;
    let home = Home::with_profile(&server.address);
    home.keep_session(&server.address);
    let mut terminal = home.at_terminal("me change-password");
    terminal.wait_for("current (not shown): ");
    assert!(!terminal.has_echo());
    // Backspace takes one character, however many bytes it has. Ctrl-U takes the line.
    terminal.types("wrong\u{15}hunter\u{fc}\u{7f}2\r");
    terminal.wait_for("new (not shown): ");
    terminal.types("correct horse\n");
    terminal.wait_for("new again (not shown): ");
    terminal.types("correct horse\n");
    assert_eq!(terminal.ends(), 0);
    assert!(terminal.has_echo());
    let screen = terminal.screen();
    assert!(
        !screen.contains("hunter") && !screen.contains("horse"),
        "{screen}"
    );
    let body = r#"{"current":"hunter2","new":"correct horse"}"#;
    assert_eq!(server.seen()[0].body, body);
}

#[tokio::test(flavor = "multi_thread")]
async fn ctrl_c_leaves_the_terminal_as_it_was() {
    let server = Fake::always(204, "").await;
    let home = Home::with_profile(&server.address);
    home.keep_session(&server.address);
    let mut terminal = home.at_terminal("me change-password");
    terminal.wait_for("(not shown): ");
    terminal.types("hunter\u{3}");
    assert_eq!(terminal.ends(), 1);
    assert!(terminal.has_echo());
    assert_eq!(server.seen().len(), 0);
}

#[tokio::test]
async fn nobody_to_ask_means_nothing_is_sent() {
    let server = Fake::always(204, "").await;
    let home = Home::with_profile(&server.address);
    home.keep_session(&server.address);
    let ran = home.run("me change-password").await;
    let want = "ztl: say --current-file <FILE>, and --new-file <FILE>\n";
    assert_eq!(ran.failed(2), want);
    let ran = home
        .run_with(
            "me change-password --current-file - --new-file /nowhere",
            "a",
        )
        .await;
    assert!(ran.failed(1).contains("cannot read /nowhere"), "{ran:?}");
    assert_eq!(server.seen().len(), 0);
}
