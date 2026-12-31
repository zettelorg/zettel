//! A server that is not of the version of this `ztl`.

use crate::support::{Fake, Home, error, json};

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

/// What one version calls `parent` is `parent_page_id` for another. Whoever has two versions cannot know that.
#[tokio::test]
async fn a_server_of_another_version_that_does_not_take_a_request_is_named() {
    for (version, hint) in [
        (
            "0.3.0",
            ". The server is another version, 0.3.0, and this ztl is 0.0.0-dev: they may not say the same in the same \
             way. Use the ztl of the server's version",
        ),
        ("0.0.0-dev", ""),
    ] {
        let server = Fake::start(move |request, _| match request.line.as_str() {
            "GET /api/info" => json(
                200,
                &format!(r#"{{"name":"zettel","version":"{version}"}}"#),
            ),
            _ => error(400, "bad_request", "`nam` is not known here", Some("nam")),
        })
        .await;
        let ran = Home::with_token(&server)
            .run("groups create --name x")
            .await;
        assert_eq!(
            ran.failed(2),
            format!("ztl: bad_request: `nam` is not known here (nam){hint}\n")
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
    let server = Fake::always(
        200,
        r#"{"items":[{"id":1,"colour":{"new":[1]}}],"next":null}"#,
    )
    .await;
    let ran = Home::with_token(&server).run("groups list").await;
    assert_eq!(ran.printed(), "ID  COLOUR.NEW\n1   1\n");
}

/// Before a list had one shape for all, some were bare. What is there is shown.
#[tokio::test]
async fn a_list_of_an_older_server_is_shown() {
    let server = Fake::always(200, r#"[{"id":1}]"#).await;
    let ran = Home::with_token(&server).run("groups list").await;
    assert_eq!(ran.printed(), "ID\n1\n");
}
