use serde_json::json;

use super::*;
use crate::{document, tree};

const ID: &str = "0192f3a4-5b6c-7d8e-9f00-112233445566";

/// The body that a command line makes, or what it says instead. `+` is a space in an argument.
fn made(line: &str) -> Result<Option<Value>, String> {
    let catalog = document::catalog().unwrap();
    let words = std::iter::once("ztl").chain(line.split(' '));
    let words = words.map(|word| word.replace('+', " ").replace("ID", ID));
    let matches = tree::command(&catalog).try_get_matches_from(words);
    let matches = matches.map_err(|error| error.to_string())?;
    let (group, inner) = matches.subcommand().unwrap();
    let (verb, inner) = inner.subcommand().unwrap();
    let mut operations = catalog.operations().iter();
    let operation = operations
        .find(|it| it.group.as_str() == group && it.verb == verb)
        .unwrap();
    Draft::new(&catalog, operation, inner)
        .and_then(Draft::complete)
        .map(|body| body.map(|body| serde_json::from_str(&body).unwrap()))
        .map_err(|problem| problem.to_string())
}

fn refused(line: &str) -> String {
    made(line).expect_err(line)
}

#[test]
fn flags_make_the_body_that_the_route_takes() {
    for (line, body) in [
        (
            "pages create --parent.in page --parent.page-id ID --order.to last --title New+page --no-icon",
            json!({ "parent": { "in": "page", "page_id": ID }, "order": { "to": "last" }, "title": "New page", "icon": null }),
        ),
        (
            "pages change ID --edit set_title --title Money",
            json!({ "edit": "set_title", "title": "Money" }),
        ),
        (
            "pages change ID --edit set_title --title Money --expected Budget --expected=",
            json!({ "edit": "set_title", "title": "Money", "expected": ["Budget", ""] }),
        ),
        (
            "pages move ID --parent.in space --parent.space-id ID --order.to first --access-change ask",
            json!({ "parent": { "in": "space", "space_id": ID }, "order": { "to": "first" }, "access_change": "ask" }),
        ),
        (
            "pages restore ID --to original",
            json!({ "to": "original" }),
        ),
        (
            "pages restore ID --to into --parent.in space --parent.space-id ID --access-change accept",
            json!({ "to": "into", "parent": { "in": "space", "space_id": ID }, "access_change": "accept" }),
        ),
        (
            "spaces create --name Kitchen --no-icon --everyone edit",
            json!({ "name": "Kitchen", "icon": null, "everyone": "edit" }),
        ),
        (
            "spaces set-access ID --grantee.kind user --grantee.user-id ID --change.change set --change.level view",
            json!({ "grantee": { "kind": "user", "user_id": ID }, "change": { "change": "set", "level": "view" } }),
        ),
        (
            "favorites set ID --order.to before --order.page-id ID",
            json!({ "order": { "to": "before", "page_id": ID } }),
        ),
        (
            "tokens create --name Script --scope read --reach.kind workspace --reach.mcp refused --lifetime month",
            json!({ "name": "Script", "scope": "read", "reach": { "kind": "workspace", "mcp": "refused" }, "lifetime": "month" }),
        ),
        (
            "invites create --role member --label= --lifetime week",
            json!({ "role": "member", "label": "", "lifetime": "week" }),
        ),
        (
            "groups rename ID --name Parents",
            json!({ "name": "Parents" }),
        ),
    ] {
        assert_eq!(made(line), Ok(Some(body)), "{line}");
    }
    assert_eq!(made("groups list"), Ok(None));
}

#[test]
fn what_was_not_said_is_asked_for_and_not_filled_in() {
    for (line, want) in [
        ("groups create", "say --name <NAME>"),
        (
            "spaces create --name Kitchen --everyone edit",
            "say --icon <ICON> or --no-icon",
        ),
        (
            "pages change ID",
            "say --edit <set_title|set_icon|clear_icon|set_other_names>",
        ),
        ("pages change ID --edit set_title", "say --title <TITLE>"),
        (
            "pages create --title x --no-icon --order.to last --parent.in space",
            "say --parent.space-id <SPACE> (`ztl spaces list` shows its id)",
        ),
        (
            "pages move ID --parent.in page --order.to last",
            "say --access-change <ask|accept>, and --parent.page-id <PAGE> (`ztl pages list-tree` shows its id)",
        ),
        (
            "tokens create --name Script --scope read --lifetime month",
            "say --reach.kind <space|workspace>",
        ),
        // Nobody is at a terminal here, so nobody can type it.
        (
            "session claim-instance --display-name Ana --email a@b --workspace-name x --token-file /dev/null",
            "say --password-file <FILE>",
        ),
    ] {
        assert_eq!(refused(line), want, "{line}");
    }
}

#[test]
fn flags_that_do_not_go_together_are_refused() {
    for (line, want) in [
        (
            "pages change ID --edit set_title --title Money --icon 🌳",
            "--icon does not go with --edit set_title",
        ),
        (
            "tokens create --name S --scope read --lifetime month --reach.kind workspace \
             --reach.mcp allowed --reach.space-id ID",
            "--reach.space-id does not go with --reach.kind workspace",
        ),
        (
            "pages restore ID --to original --parent.in space",
            "--parent.in does not go with --to original",
        ),
        (
            "spaces create --name Kitchen --icon 🌳 --no-icon --no-everyone",
            "say --icon <ICON> or --no-icon, not both",
        ),
    ] {
        assert_eq!(refused(line), want, "{line}");
    }
}

#[test]
fn a_value_of_the_wrong_kind_is_refused() {
    for line in [
        "pages change 0192 --edit clear_icon",
        "pages change ID --edit paint",
        "pages change ../../me --edit clear_icon",
        "members change-role ID --role king",
    ] {
        assert!(refused(line).starts_with("error: invalid value"), "{line}");
    }
}

/// A file that is gone after the test.
struct Input(std::path::PathBuf);

impl Input {
    fn new(content: &str) -> Self {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap();
        let name = format!("ztl-{}-{}", std::process::id(), now.as_nanos());
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, content).unwrap();
        Self(path)
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl std::fmt::Display for Input {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.display().fmt(f)
    }
}

#[test]
fn a_whole_body_takes_the_place_of_the_flags() {
    let body = Input::new(r#"{ "name": "Parents", "of": [1] }"#);
    let whole = made(&format!("groups create --body {body}"));
    assert_eq!(whole, Ok(Some(json!({ "name": "Parents", "of": [1] }))));
    assert_eq!(
        refused(&format!("groups create --name x --body {body}")),
        "--body is the whole body, so leave out --name"
    );
    let broken = Input::new("{ name");
    let broken = refused(&format!("groups create --body {broken}"));
    assert!(broken.contains("is not JSON"), "{broken}");
    assert!(refused("groups create --body /nowhere").contains("cannot read /nowhere"));
}

#[test]
fn a_secret_comes_from_a_file_without_its_last_line_break() {
    for content in ["correct horse ", "correct horse \n", "correct horse \r\n"] {
        let file = Input::new(content);
        let line = format!("session reset-password --token-file /dev/null --password-file {file}");
        let body = json!({ "token": "", "password": "correct horse " });
        assert_eq!(made(&line), Ok(Some(body)), "{content:?}");
    }
    assert_eq!(
        refused("me change-password --current-file - --new-file -"),
        "only one value can come from standard input"
    );
    let shown = refused("me change-password --new=hunter2");
    assert!(!shown.contains("hunter2"), "{shown}");
}
