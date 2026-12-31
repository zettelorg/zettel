//! What is written where, and what never is.

use serde_json::Value;

use crate::support::{Fake, Home, ID, Ran, error, json};

/// Escape, its one-character form, delete, an override of the direction, a tag, and a line break.
const HOSTILE: &str = "\u{1b}]0;x\u{7}\u{9b}2J\u{7f}\u{202e}\u{e0041}\\nrole: owner";

fn group() -> String {
    format!(
        r#"{{"items":[{{"id":"{ID}","name":"a{}b"}}],"next":null}}"#,
        escaped()
    )
}

/// As a server writes it: only C0 as `\u`.
fn escaped() -> String {
    HOSTILE
        .replace('\u{1b}', "\\u001b")
        .replace('\u{7}', "\\u0007")
}

fn has_hidden(text: &str) -> bool {
    text.replace('\n', "")
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{e0000}'..='\u{e007f}'))
}

#[tokio::test(flavor = "multi_thread")]
async fn names_from_other_people_cannot_drive_a_terminal() {
    let server = Fake::start(|_, _| json(200, &group())).await;
    let home = Home::with_token(&server);
    let ran = home.run("groups list").await;
    let table = ran.printed();
    assert!(!has_hidden(table), "{table:?}");
    assert_eq!(table.lines().count(), 2, "{table}");
    assert!(table.contains("a]0;x2J role: ownerb"), "{table}");

    let ran = home.run("groups list -o json").await;
    let line = ran.printed();
    assert!(!has_hidden(line), "{line:?}");
    assert_eq!(line.lines().count(), 1);
    let sent: Value = serde_json::from_str(&group()).unwrap();
    assert_eq!(serde_json::from_str::<Value>(line).unwrap(), sent);

    let mut terminal = home.at_terminal("groups list");
    assert_eq!(terminal.ends(), 0);
    assert_eq!(terminal.screen(), *table);
}

#[tokio::test]
async fn messages_of_a_server_cannot_either() {
    let message = format!(
        r#"{{"code":"con{e}","message":"x{e}","field":"f{e}"}}"#,
        e = escaped()
    );
    let text = message.clone();
    let server = Fake::start(move |_, _| json(409, &text)).await;
    let home = Home::with_token(&server);
    let ran = home.run("groups list").await;
    let said = ran.failed(6);
    assert!(!has_hidden(said) && said.lines().count() == 1, "{said:?}");

    let ran = home.run("groups list -o json").await;
    let said = ran.failed(6);
    assert!(!has_hidden(said) && said.lines().count() == 1, "{said:?}");
    let sent: Value = serde_json::from_str(&message).unwrap();
    assert_eq!(serde_json::from_str::<Value>(said).unwrap(), sent);
}

#[tokio::test]
async fn what_somebody_typed_is_not_repeated_raw() {
    let ran = Home::new().run("groups \u{1b}[31mx --\u{202e}y").await;
    let said = ran.failed(2);
    assert!(!has_hidden(said), "{said:?}");
    assert!(said.starts_with("ztl: "), "{said}");
}

#[tokio::test]
async fn json_is_exactly_one_document() {
    let pretty = "{\n  \"id\": 1,\n  \"name\": \"a\\nb\"\n}\n";
    let server = Fake::always(200, pretty).await;
    let home = Home::with_token(&server).set("ZTL_OUTPUT", "json");
    let one = "{  \"id\": 1,  \"name\": \"a\\nb\"}\n";
    assert_eq!(home.run("workspaces get").await.printed(), one);
    // A flag comes before the variable.
    let text = home.run("workspaces get -o text").await;
    assert_eq!(text.printed(), "id: 1\nname: a b\n");
    let home = Home::with_token(&server).set("ZTL_OUTPUT", "yaml");
    assert_eq!(
        home.run("groups list").await.failed(2),
        "ztl: ZTL_OUTPUT is text or json, not \"yaml\"\n"
    );
}

#[tokio::test]
async fn nothing_is_printed_where_there_is_nothing() {
    let server = Fake::always(204, "").await;
    let home = Home::with_token(&server);
    for form in ["text", "json"] {
        let ran = home
            .run(&format!("pages delete {ID} --yes -o {form}"))
            .await;
        assert_eq!(ran.printed(), "");
    }
}

#[tokio::test]
async fn an_empty_list_says_so_to_people() {
    let nothing = r#"{"items":[],"next":null}"#;
    let server = Fake::always(200, nothing).await;
    let home = Home::with_token(&server);
    let ran = home.run("groups list").await;
    let note = "There is nothing in this list.\n";
    assert_eq!(
        (ran.code, ran.out.as_str(), ran.err.as_str()),
        (0, "", note)
    );
    assert_eq!(
        home.run("groups list -o json").await.printed(),
        format!("{nothing}\n")
    );
}

/// Three parts of a list. Each names the next.
async fn parts() -> Fake {
    Fake::start(|request, _| {
        let after = request
            .line
            .split_once("after=")
            .map_or("", |(_, after)| after);
        let next = |digit| ID.replace("0192", digit);
        match after {
            "" => json(
                200,
                &format!(r#"{{"items":[{{"n":1}}],"next":"{}"}}"#, next("0001")),
            ),
            first if first == next("0001") => json(
                200,
                &format!(r#"{{"items":[{{"n":2}}],"next":"{}"}}"#, next("0002")),
            ),
            _ => json(200, r#"{"items":[{"n":3}],"next":null}"#),
        }
    })
    .await
}

#[tokio::test]
async fn a_long_list_comes_in_parts() {
    let server = parts().await;
    let home = Home::with_token(&server);
    let ran = home.run("audit list").await;
    let next = ID.replace("0192", "0001");
    assert_eq!(
        ran,
        Ran {
            code: 0,
            out: "N\n1\n".to_owned(),
            err: format!("There is more: add --after {next}, or --all for everything\n"),
        }
    );
    assert_eq!(server.seen().len(), 1);
    assert_eq!(
        home.run("audit list --all").await.printed(),
        "N\n1\nN\n2\nN\n3\n"
    );
    let ran = home.run("audit list --all -o json").await;
    let lines: Vec<Value> = ran
        .printed()
        .lines()
        .map(|it| serde_json::from_str(it).unwrap())
        .collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[2]["items"][0]["n"], 3);
}

#[tokio::test]
async fn a_list_that_never_ends_is_left() {
    let endless = format!(r#"{{"items":[],"next":"{ID}"}}"#);
    let server = Fake::start(move |_, _| json(200, &endless)).await;
    let ran = Home::with_token(&server).run("audit list --all").await;
    assert_eq!(ran.code, 1);
    assert!(ran.err.contains("the same part twice"), "{ran:?}");
    assert_eq!(server.seen().len(), 2);
    let server = Fake::start(|_, before| {
        let next = ID.replace("0192", if before % 2 == 0 { "0001" } else { "0002" });
        json(200, &format!(r#"{{"items":[],"next":"{next}"}}"#))
    })
    .await;
    let ran = Home::with_token(&server).run("audit list --all").await;
    assert!(ran.err.contains("the same part twice"), "{ran:?}");
    assert_eq!(server.seen().len(), 3);
}

#[tokio::test]
async fn every_failure_has_its_exit_code() {
    for (status, code, exit) in [
        (400, "bad_request", 2),
        (401, "unauthenticated", 3),
        (403, "forbidden", 4),
        (404, "not_found", 5),
        (410, "link_invalid", 5),
        (409, "slug_taken", 6),
        (500, "internal", 1),
    ] {
        let server = Fake::start(move |_, _| error(status, code, "no", None)).await;
        let ran = Home::with_token(&server).run("groups list").await;
        assert!(
            ran.failed(exit).starts_with(&format!("ztl: {code}: no")),
            "{ran:?}"
        );
    }
}

#[tokio::test]
async fn whoever_has_seen_enough_may_leave() {
    let long = format!(
        r#"{{"items":[{}{{}}],"next":null}}"#,
        r#"{"n":"0123456789"},"#.repeat(100_000)
    );
    let server = Fake::start(move |_, _| json(200, &long)).await;
    let home = Home::with_token(&server);
    let line = format!("{} groups list | head -n 1", env!("CARGO_BIN_EXE_ztl"));
    let ran = home.shell(&line).await;
    assert_eq!(ran.printed(), "N\n");
}
