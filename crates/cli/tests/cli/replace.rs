//! A profile keeps one token, and `ztl login` does not put another one in its place without a word:
//! whatever uses the profile would go on with the new one.

use axum::response::Response;

use crate::login::{CONFIG, CREDENTIALS};
use crate::support::{Fake, Home, Seen, current_token, error, json, token};

const SPACE: &str = r#"{"kind":"space","space_id":"0192f3a4-5b6c-7d8e-9f00-112233445577"}"#;
const EVERYWHERE: &str = r#"{"kind":"workspace","mcp":"allowed"}"#;

/// Another token than the one that `Home::keep_token` keeps.
fn wide() -> String {
    let token = zettel_api::ApiTokenSecret::from_bytes(&[9; 32]);
    token.expose().to_owned()
}

/// The server knows two tokens: "Reader", which reads one space, and "Whole allowed".
fn about(request: &Seen) -> Response {
    let bearer = request.header("authorization").unwrap_or_default();
    let other = "0192f3a4-5b6c-7d8e-9f00-112233445588";
    if request.line != "GET /api/token" {
        return error(404, "not_found", "not here", None);
    }
    if bearer == format!("Bearer {}", token()) {
        let reader = current_token("read", SPACE).replace("Backup", "Reader");
        json(200, &reader)
    } else if bearer == format!("Bearer {}", wide()) {
        let wide = current_token("full", EVERYWHERE).replace("Backup", "Whole allowed");
        // Another token, so another id: the first one in the answer.
        json(200, &wide.replacen(crate::support::ID, other, 1))
    } else {
        error(401, "unauthenticated", "sign in first", None)
    }
}

const QUESTION: &str = "Put the new one in its place? [y/N] ";

#[tokio::test]
async fn a_second_token_does_not_take_the_place_of_the_first_without_a_word() {
    let server = Fake::start(|request, _| about(request)).await;
    let home = Home::with_profile(&server.address);
    home.keep_token(&server.address);
    let before = home.read(CREDENTIALS);

    let ran = home.run_with("login --token-file -", &wide()).await;
    let said = ran.failed(2);
    for part in [
        "the profile home keeps another token: Reader of Ana, now member, which may at most read",
        "one space without its restricted pages",
        "would go on with the new one: Whole allowed of Ana, now member, which may at most read, write, \
         share and delete for good",
        "say --profile with another name",
        "say --replace",
    ] {
        assert!(said.contains(part), "no {part:?} in {said}");
    }
    assert!(!said.contains("ztl_pat_"), "{said}");
    assert_eq!(
        home.read(CREDENTIALS),
        before,
        "it was replaced all the same"
    );

    // Under another name both are kept, and each profile has its own.
    let second = "login --profile whole --token-file -";
    let line = format!("{second} --server {}", server.address);
    home.run_with(&line, &wide()).await.printed();
    let kept = home.read(CREDENTIALS);
    assert!(
        kept.contains(&token()) && kept.contains(&wide()),
        "one is gone"
    );
    assert!(home.read(CONFIG).contains("[profiles.whole]"));
    // Signing in again with the token that is there asks nothing.
    home.run_with("login --token-file -", &token())
        .await
        .printed();
    home.run_with(second, &wide()).await.printed();

    // Said beforehand.
    let ran = home
        .run_with("login --replace --token-file -", &wide())
        .await;
    assert!(ran.printed().contains("name: Whole allowed"), "{ran:?}");
    assert!(!home.read(CREDENTIALS).contains(&token()));
}

#[tokio::test(flavor = "multi_thread")]
async fn somebody_at_a_terminal_is_asked_before_a_token_is_replaced() {
    let server = Fake::start(|request, _| about(request)).await;
    let home = Home::with_profile(&server.address);
    home.keep_token(&server.address);
    let before = home.read(CREDENTIALS);

    for answer in ["\n", "n\n"] {
        let mut terminal = home.at_terminal("login");
        terminal.wait_for("API token (not shown): ");
        terminal.types(&format!("{}\n", wide()));
        terminal.wait_for(QUESTION);
        let screen = terminal.screen();
        assert!(
            screen.contains("The profile home keeps another token:\n  Reader of Ana")
                && screen.contains("goes on with the new one:\n  Whole allowed of Ana")
                && screen.contains("sign in with --profile and another name"),
            "{screen}"
        );
        terminal.types(answer);
        assert_eq!(terminal.ends(), 1);
        assert!(terminal.screen().contains("ztl: nothing was done"));
        assert_eq!(home.read(CREDENTIALS), before);
    }

    let mut terminal = home.at_terminal("login");
    terminal.wait_for("API token (not shown): ");
    terminal.types(&format!("{}\n", wide()));
    terminal.wait_for(QUESTION);
    terminal.types("y\n");
    assert_eq!(terminal.ends(), 0);
    assert!(home.read(CREDENTIALS).contains(&wide()));
}

/// Nothing is lost with a token that the server does not take any more: this is how one is renewed.
#[tokio::test]
async fn a_token_that_has_ended_is_replaced_and_that_is_said() {
    let server = Fake::start(|request, _| about(request)).await;
    let home = Home::with_profile(&server.address);
    let ended = zettel_api::ApiTokenSecret::from_bytes(&[3; 32]);
    home.write_secret(
        CREDENTIALS,
        &format!(
            "[profiles.home]\nserver = \"{}\"\ntoken = \"{}\"\n",
            server.address,
            ended.expose()
        ),
    );
    let ran = home.run_with("login --token-file -", &wide()).await;
    assert_eq!(
        (ran.code, ran.err.as_str()),
        (
            0,
            "The token that the profile home kept has ended. This one takes its place.\n"
        ),
        "{ran:?}"
    );
    assert!(ran.out.contains("name: Whole allowed"), "{ran:?}");
    assert!(home.read(CREDENTIALS).contains(&wide()));
}
