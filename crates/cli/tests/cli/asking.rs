//! Questions: when they are asked, and what happens where nobody can answer.

use crate::support::{Fake, Home, ID};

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
    assert_eq!(server.seen().len(), 0);

    let mut terminal = home.at_terminal(&format!("groups delete {ID}"));
    terminal.wait_for("Go on? [y/N] ");
    terminal.types("y\n");
    assert_eq!(terminal.ends(), 0);
    home.run(&format!("groups delete {ID} --yes"))
        .await
        .printed();
    assert_eq!(server.seen().len(), 2);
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
