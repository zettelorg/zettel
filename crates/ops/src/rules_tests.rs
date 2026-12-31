use serde_json::{Value, json};

use super::MAX_CORE;
use crate::testing::{
    ROUTE, answers, complaints, content, document, good, parameter, reference, with,
};
use crate::{Catalog, Exposure};

/// Types that a route must not send or show without saying so.
fn types() -> Value {
    let words = json!({ "type": "string", "enum": ["a", "b"] });
    let holds = |name: &str| json!({ "type": "object", "properties": { "it": reference(name) } });
    let secret = json!({ "type": "string", "format": "secret" });
    json!({
        "AccessLevel": words, "Grantee": words, "GivenLevel": words, "GuestLevel": words,
        "InviteRole": words, "WorkspaceRole": words,
        "Invite": { "oneOf": [holds("InviteRole"), { "type": "null" }] },
        "Link": secret,
        "LinkList": { "type": "object", "properties": {
            "items": { "type": "array", "items": reference("Link") }, "next": reference("NoNext"),
        } },
        "NoNext": { "type": "null" },
        "Created": { "type": "object", "properties": {
            "links": { "type": "array", "items": reference("Link") },
        } },
        "SignIn": { "type": "object", "properties": {
            "password": { "type": "string", "format": "password" },
        } },
    })
}

fn sends(name: &str) -> Value {
    json!({ "content": content(&reference(name)), "required": true })
}

/// What is said about the good route after these changes.
fn said(changes: &Value) -> Vec<String> {
    let said = complaints(changes, &types()).into_iter();
    said.map(|it| it.replace("PUT /api/pages/{page_id}: ", ""))
        .collect()
}

#[test]
fn a_good_route_breaks_no_rule() {
    assert_eq!(said(&json!({})), [""; 0]);
}

/// It shows what giving the role would do. Whatever says that it only reads and has another name still has to say more.
#[test]
fn a_preview_takes_a_role_and_shares_nothing() {
    let asks = |name: &str| {
        let changes = json!({
            "operationId": name, "x-effect": "read", "requestBody": sends("InviteRole"),
        });
        let said = said(&changes).into_iter();
        said.filter(|it| it.contains("the type InviteRole")).count()
    };
    assert_eq!(asks("preview_page"), 0);
    assert_eq!(asks("search_page"), 1);
}

/// Each change breaks one rule, and nothing else is said.
#[test]
fn every_rule_is_enforced() {
    let long = format!("{}.", "a".repeat(200));
    let in_query = |text: Value| {
        let mut after = parameter("query", "after", false, &reference("PageId"));
        after["description"] = text;
        json!([
            parameter("path", "page_id", true, &reference("PageId")),
            after
        ])
    };
    let level = |schema: Value| {
        let page = parameter("path", "page_id", true, &reference("PageId"));
        json!([page, parameter("query", "level", true, &schema)])
    };
    let cases = [
        (json!({ "operationId": null }), "its name is not"),
        (json!({ "operationId": "page" }), "its name is not"),
        (json!({ "operationId": "pages_by_id" }), "its name is not"),
        (json!({ "operationId": "change_" }), "its name is not"),
        (json!({ "operationId": "change_page_" }), "its name is not"),
        (json!({ "operationId": "change_Page" }), "its name is not"),
        (
            json!({ "summary": null }),
            "its summary is not one sentence",
        ),
        (
            json!({ "summary": "Changes a page" }),
            "its summary is not one sentence",
        ),
        (
            json!({ "summary": "One. Two." }),
            "its summary is not one sentence",
        ),
        (
            json!({ "summary": "One.\nTwo." }),
            "its summary is not one sentence",
        ),
        (
            json!({ "summary": long }),
            "its summary is not one sentence",
        ),
        (json!({ "x-effect": null }), "needs an `x-effect`"),
        (
            json!({ "x-effect": "edit" }),
            "`x-effect` cannot be \"edit\"",
        ),
        (json!({ "x-audience": null }), "needs `x-audience`"),
        (
            json!({ "x-audience": "all" }),
            "`x-audience` cannot be \"all\"",
        ),
        (json!({ "x-token": "all" }), "`x-token` cannot be \"all\""),
        (
            json!({ "x-token": null }),
            "`x-token` goes with every audience",
        ),
        (
            json!({ "x-audience": "public" }),
            "`x-token` goes with every audience",
        ),
        (json!({ "x-level": "none" }), "`x-level` cannot be \"none\""),
        (
            json!({ "x-in-space": false }),
            "`x-in-space` cannot be false",
        ),
        (json!({ "x-mcp": "main" }), "`x-mcp` cannot be \"main\""),
        (
            json!({ "x-not-built": false }),
            "`x-not-built` cannot be false",
        ),
        (
            json!({ "x-not-built": true, "x-mcp": "core" }),
            "`x-mcp: core` is for a route that is a tool",
        ),
        (json!({ "x-efect": "change" }), "`x-efect` means nothing"),
        (json!({ "x-level": "full" }), "`x-level: full` on a change"),
        (
            json!({ "x-level": "full", "x-token": "read" }),
            "`x-level: full` on a change",
        ),
        (
            json!({ "x-token": "read" }),
            "changes something, so `x-token`",
        ),
        (json!({ "x-effect": "read" }), "only a POST may have"),
        (
            json!({ "operationId": "delete_page" }),
            "so its `x-effect` is `destroy`",
        ),
        (
            json!({ "x-effect": "share", "x-in-space": true }),
            "`x-in-space` is for a route",
        ),
        (
            json!({ "x-effect": "destroy", "x-in-space": true }),
            "`x-in-space` is for a route",
        ),
        (
            json!({ "x-token": "none", "x-in-space": true }),
            "`x-in-space` is for a route",
        ),
        (
            json!({ "parameters": level(json!(reference("AccessLevel"))) }),
            "the type AccessLevel, so",
        ),
        (
            json!({ "x-effect": "share", "responses": answers(&reference("Created")) }),
            "has the secret Link",
        ),
        (
            json!({ "x-token": "none", "x-mcp": "core" }),
            "`x-mcp: core` is for",
        ),
        (
            json!({ "x-effect": "destroy", "x-token": "full", "x-mcp": "core" }),
            "`x-mcp: core` is for",
        ),
        (
            json!({ "x-token": "none", "x-mcp": "off" }),
            "`x-mcp: off` is for",
        ),
        (
            json!({ "parameters": in_query(json!(null)) }),
            "after: a parameter in the query",
        ),
        (
            json!({ "parameters": in_query(json!("")) }),
            "after: a parameter in the query",
        ),
        (
            json!({ "requestBody": sends("AccessLevel") }),
            "the type AccessLevel, so",
        ),
        (
            json!({ "requestBody": sends("Grantee") }),
            "the type Grantee, so",
        ),
        (
            json!({ "requestBody": sends("GivenLevel") }),
            "the type GivenLevel, so",
        ),
        (
            json!({ "requestBody": sends("GuestLevel") }),
            "the type GuestLevel, so",
        ),
        (
            json!({ "requestBody": sends("Invite") }),
            "the type InviteRole, so",
        ),
        (
            json!({ "requestBody": sends("WorkspaceRole") }),
            "the type WorkspaceRole, so",
        ),
        (
            json!({ "responses": answers(&reference("Created")) }),
            "has the secret Link",
        ),
        (
            json!({ "responses": answers(&reference("SignIn")) }),
            "has the secret SignIn",
        ),
        (
            json!({ "responses": answers(&reference("LinkList")) }),
            "has the secret Link",
        ),
        (
            json!({ "responses": answers(&json!({ "type": "array", "items": reference("Page") })) }),
            "answers with a bare list",
        ),
    ];
    for (changes, want) in cases {
        let found = said(&changes);
        assert_eq!(found.len(), 1, "{changes}: {found:?}");
        assert!(found[0].contains(want), "wanted {want:?} in {found:?}");
    }
}

/// The other side of the same rules.
#[test]
fn what_the_rules_allow() {
    let sends_level = sends("AccessLevel");
    let created = answers(&reference("Created"));
    for changes in [
        json!({ "x-effect": "share", "requestBody": sends_level }),
        json!({ "x-effect": "destroy", "requestBody": sends_level }),
        json!({ "x-token": "none", "responses": created }),
        json!({ "x-token": null, "x-audience": "public", "responses": created }),
        json!({ "x-token": "full", "x-level": "full" }),
        json!({ "x-token": "admin", "x-level": "full" }),
        json!({ "x-token": "none", "x-level": "full" }),
        json!({ "x-token": "write", "x-audience": "token" }),
        json!({ "operationId": "delete_page", "x-effect": "destroy" }),
        json!({ "x-in-space": true, "x-mcp": "core" }),
        json!({ "x-mcp": "off" }),
        json!({ "summary": format!("{}.", "a".repeat(199)) }),
    ] {
        assert_eq!(said(&changes), [""; 0], "{changes}");
    }
}

fn problems(routes: &[(&str, Value)]) -> Vec<String> {
    match Catalog::read(&document(routes, &json!({}))) {
        Ok(_) => Vec::new(),
        Err(problems) => problems.iter().map(ToString::to_string).collect(),
    }
}

#[test]
fn an_id_in_the_address_is_of_the_type_it_is_called_after() {
    let types = json!({ "ApiTokenId": { "type": "string", "format": "id" } });
    let said = |name: &str, kind: &str| {
        let parameters = json!([parameter("path", name, true, &reference(kind))]);
        let operation = with(good(), &json!({ "parameters": parameters }));
        let route = format!("put /api/pages/{{{name}}}");
        let read = Catalog::read(&document(&[(route.as_str(), operation)], &types));
        read.err().map(|it| it.to_string()).unwrap_or_default()
    };
    assert_eq!(said("page_id", "PageId"), "");
    assert_eq!(said("token_id", "ApiTokenId"), "");
    assert_eq!(said("api_token_id", "ApiTokenId"), "");
    assert_eq!(said("provider", "PageEdit"), "");
    for (name, kind) in [("page_id", "ApiTokenId"), ("user_id", "PageId")] {
        assert!(
            said(name, kind).contains("is of another type than"),
            "{name}"
        );
    }
}

#[test]
fn a_get_reads_and_does_not_say_so() {
    let get = |effect: Value| {
        let changes = json!({ "x-effect": effect, "requestBody": null });
        problems(&[("get /api/pages/{page_id}", with(good(), &changes))])
    };
    assert_eq!(get(json!(null)), [""; 0]);
    let found = get(json!("read"));
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("is a GET"), "{found:?}");
}

/// A GET that no token may call answers with no secret either, and the same answer is that of a POST.
#[test]
fn a_secret_is_the_answer_of_no_get() {
    let said = |route: &str, changes: Value| {
        let read = Catalog::read(&document(&[(route, with(good(), &changes))], &types()));
        read.err().map(|it| it.to_string()).unwrap_or_default()
    };
    let created = answers(&reference("Created"));
    let get = json!({
        "x-effect": null, "requestBody": null, "x-token": "none", "responses": created,
    });
    let found = said("get /api/pages/{page_id}", get);
    assert!(
        found.contains("is a GET, and its answer has the secret Link"),
        "{found}"
    );
    let post = json!({ "x-effect": "read", "x-token": "none", "responses": created });
    assert_eq!(said("post /api/pages/{page_id}", post), "");
}

/// It may ask for what is only for those with full access, for the people with a role, and as a POST.
#[test]
fn what_only_reads_needs_only_a_token_that_reads() {
    let page = parameter("path", "page_id", true, &reference("PageId"));
    let level = parameter("query", "level", true, &reference("AccessLevel"));
    let changes = json!({
        "x-effect": null, "requestBody": null, "x-token": "read", "x-level": "full",
        "parameters": [page, level],
    });
    let get = with(good(), &changes);
    let post = with(good(), &json!({ "x-effect": "read", "x-token": "read" }));
    for (route, operation) in [
        ("get /api/pages/{page_id}", get),
        ("post /api/pages/{page_id}", post),
    ] {
        let read = Catalog::read(&document(&[(route, operation)], &types())).unwrap();
        assert_eq!(read.operations()[0].tool, Exposure::Listed, "{route}");
    }
}

#[test]
fn a_change_of_access_answers_only_what_somebody_without_access_may_be_told() {
    let share = json!({ "x-effect": "share", "x-token": "full" });
    let nothing = json!({ "responses": { "204": { "description": "" } } });
    for path in [
        "put /api/pages/{page_id}/access",
        "put /api/pages/{page_id}/access/restrict",
    ] {
        let found = problems(&[(path, with(good(), &share))]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("changes who has access"), "{found:?}");
        assert_eq!(
            problems(&[(path, with(with(good(), &share), &nothing))]),
            [""; 0]
        );
        for answer in ["AccessChanged", "LevelSet"] {
            let changed = json!({ "responses": answers(&reference(answer)) });
            let changed = with(with(good(), &share), &changed);
            let types = json!({ answer: { "type": "object", "properties": {} } });
            assert!(Catalog::read(&document(&[(path, changed)], &types)).is_ok());
        }
    }
    let get = json!({ "x-effect": null, "requestBody": null });
    let get = with(good(), &get);
    assert_eq!(
        problems(&[("get /api/pages/{page_id}/access", get)]),
        [""; 0]
    );
}

#[test]
fn a_change_answers_with_what_there_is_now() {
    let nothing = json!({ "responses": { "204": { "description": "" } } });
    let silent = |changes: &Value| {
        let route = with(with(good(), changes), &nothing);
        problems(&[(ROUTE, route)])
    };
    for changes in [
        json!({}),
        json!({ "x-effect": "share", "x-token": "full" }),
        json!({ "x-effect": "add" }),
    ] {
        let found = silent(&changes);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("what there is now"), "{found:?}");
    }
    for changes in [
        json!({ "x-effect": "destroy", "x-token": "full" }),
        json!({ "x-token": "none" }),
        json!({ "x-not-built": true }),
    ] {
        assert_eq!(silent(&changes), [""; 0], "{changes}");
    }
}

#[test]
fn names_and_commands_are_there_once() {
    let twice = [(ROUTE, good()), ("post /api/pages/{page_id}", good())];
    let found = problems(&twice);
    assert_eq!(
        found,
        [
            "POST /api/pages/{page_id}: has the same name as PUT /api/pages/{page_id}",
            "POST /api/pages/{page_id}: has the same command as PUT /api/pages/{page_id}",
        ]
    );
    // The word of the group is left out of `change_page`, and is not there in `change`.
    let same = json!({ "operationId": "change_pages" });
    let found = problems(&[
        (ROUTE, good()),
        ("post /api/pages/{page_id}", with(good(), &same)),
    ]);
    assert_eq!(
        found,
        ["POST /api/pages/{page_id}: has the same command as PUT /api/pages/{page_id}"]
    );
}

#[test]
fn only_so_many_tools_are_in_the_first_list() {
    let paths: Vec<_> = (0..=MAX_CORE)
        .map(|n| format!("put /api/pages/{{page_id}}/{n}"))
        .collect();
    let routes: Vec<_> = (paths.iter().enumerate())
        .map(|(n, path)| {
            let core = json!({ "operationId": format!("change_{n}"), "x-mcp": "core" });
            (path.as_str(), with(good(), &core))
        })
        .collect();
    assert_eq!(problems(&routes[1..]), [""; 0]);
    let found = problems(&routes);
    assert_eq!(
        found,
        ["the document: 16 routes are `x-mcp: core`; at most 15 may be"]
    );
}

/// Whoever reads the document for the first time is not told of it, and could never call the route.
#[test]
fn nothing_that_is_deprecated_is_needed() {
    let page = parameter("path", "page_id", true, &reference("PageId"));
    let old = |required: bool| {
        let mut old = parameter("query", "old", required, &reference("PageId"));
        old["deprecated"] = true.into();
        complaints(&json!({ "parameters": [page, old] }), &json!({}))
    };
    assert_eq!(old(false), Vec::<String>::new());
    assert!(
        old(true)[0].contains("old is deprecated"),
        "{:?}",
        old(true)
    );
    let field = |required: Value| {
        let old = json!({ "type": "string", "deprecated": true });
        let edit = json!({ "type": "object", "properties": { "set": old }, "required": required });
        complaints(&json!({}), &json!({ "PageEdit": edit }))
    };
    assert_eq!(field(json!([])), Vec::<String>::new());
    assert!(field(json!(["set"]))[0].contains("set is deprecated"));
}
