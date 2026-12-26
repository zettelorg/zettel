//! What a command line and an AI client are made from: the name of every operation, one sentence on what
//! it does, and what it does to things.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result};
use serde_json::Value;

/// What the name of an operation begins with.
const VERBS: [&str; 18] = [
    "change",
    "create",
    "delete",
    "duplicate",
    "get",
    "inherit",
    "list",
    "move",
    "record",
    "remove",
    "renew",
    "restore",
    "restrict",
    "revoke",
    "set",
    "take",
    "trash",
    "watch",
];

/// `x-effect`. `share`: somebody can see or do more or less than before. `change` can be put back,
/// `destroy` cannot.
const EFFECTS: [&str; 5] = ["read", "add", "change", "share", "destroy"];

/// Operations from before these rules. The test fails on one that keeps them, so the list can only get
/// shorter.
const NOT_YET: &[&str] = &[
    "DELETE /api/auth/connect",
    "DELETE /api/me/sessions",
    "DELETE /api/me/sessions/{session_id}",
    "DELETE /api/me/sign-in/{provider}",
    "DELETE /api/workspaces/{workspace_id}",
    "DELETE /api/workspaces/{workspace_id}/groups/{group_id}",
    "DELETE /api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}",
    "DELETE /api/workspaces/{workspace_id}/invites/{invite_id}",
    "DELETE /api/workspaces/{workspace_id}/members/{user_id}",
    "DELETE /api/workspaces/{workspace_id}/tokens/{token_id}",
    "GET /api/admin/audit",
    "GET /api/admin/sso",
    "GET /api/admin/users",
    "GET /api/auth/connect",
    "GET /api/auth/methods",
    "GET /api/auth/sso/{provider}/callback",
    "GET /api/health",
    "GET /api/info",
    "GET /api/me/sessions",
    "GET /api/me/sign-in",
    "GET /api/ready",
    "GET /api/session",
    "GET /api/workspaces/{workspace_id}",
    "GET /api/workspaces/{workspace_id}/audit",
    "GET /api/workspaces/{workspace_id}/groups",
    "GET /api/workspaces/{workspace_id}/invites",
    "GET /api/workspaces/{workspace_id}/members",
    "GET /api/workspaces/{workspace_id}/tokens",
    "PATCH /api/admin/users/{user_id}",
    "PATCH /api/me",
    "PATCH /api/workspaces/{workspace_id}",
    "PATCH /api/workspaces/{workspace_id}/groups/{group_id}",
    "PATCH /api/workspaces/{workspace_id}/members/{user_id}",
    "POST /api/admin/users/{user_id}/reset-link",
    "POST /api/auth/connect",
    "POST /api/auth/invites/accept",
    "POST /api/auth/invites/preview",
    "POST /api/auth/login",
    "POST /api/auth/logout",
    "POST /api/auth/password-reset",
    "POST /api/auth/sso/{provider}/logout",
    "POST /api/auth/sso/{provider}/start",
    "POST /api/setup",
    "POST /api/workspaces",
    "POST /api/workspaces/{workspace_id}/groups",
    "POST /api/workspaces/{workspace_id}/invites",
    "POST /api/workspaces/{workspace_id}/invites/{invite_id}/link",
    "POST /api/workspaces/{workspace_id}/tokens",
    "PUT /api/me/password",
    "PUT /api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}",
];

struct Operation<'a> {
    /// `GET /api/health`
    op: String,
    id: &'a str,
    summary: &'a str,
    effect: Option<&'a str>,
    token: Option<&'a str>,
    level: Option<&'a str>,
}

fn operations(document: &Value) -> Result<Vec<Operation<'_>>> {
    let mut operations = Vec::new();
    for (path, item) in document["paths"].as_object().context("no paths")? {
        for (method, operation) in item.as_object().context("not an object")? {
            operations.push(Operation {
                op: format!("{} {path}", method.to_uppercase()),
                id: operation["operationId"].as_str().unwrap_or_default(),
                summary: operation["summary"].as_str().unwrap_or_default(),
                effect: operation["x-effect"].as_str(),
                token: operation["x-token"].as_str(),
                level: operation["x-level"].as_str(),
            });
        }
    }
    Ok(operations)
}

/// Every rule that `operation` breaks.
fn problems(operation: &Operation<'_>) -> Vec<&'static str> {
    let Operation {
        op,
        id,
        summary,
        effect,
        token,
        level,
    } = operation;
    let is_named = id
        .split_once('_')
        .is_some_and(|(verb, object)| VERBS.contains(&verb) && !object.is_empty());
    let is_one_sentence = summary.ends_with('.') && !summary.replace('\n', " ").contains(". ");
    let has_effect = match effect {
        None => op.starts_with("GET "),
        Some(effect) => !op.starts_with("GET ") && EFFECTS.contains(effect),
    };
    // Whoever has full access shares and deletes for good, which a token that only writes must not.
    let is_strict = *level != Some("full")
        || op.starts_with("GET ")
        || matches!(token, Some("full" | "admin" | "none"));
    [
        (is_named, "its name is not <verb>_<object>"),
        (
            is_one_sentence && summary.chars().count() <= 200,
            "its summary is not one sentence of at most 200 characters",
        ),
        (
            has_effect,
            "it needs an x-effect, or is a GET and must not have one",
        ),
        (is_strict, "x-level full takes x-token full"),
    ]
    .into_iter()
    .filter_map(|(is_kept, problem)| (!is_kept).then_some(problem))
    .collect()
}

#[test]
fn every_operation_can_be_a_command() -> Result<()> {
    let document: Value = serde_json::from_str(&zettel_server::openapi_json()?)?;
    let operations = operations(&document)?;
    let ids: BTreeSet<&str> = operations.iter().map(|operation| operation.id).collect();
    assert_eq!(ids.len(), operations.len(), "two operations have one name");

    let mut wrong = Vec::new();
    for operation in &operations {
        let problems = problems(operation);
        match (
            NOT_YET.contains(&operation.op.as_str()),
            problems.is_empty(),
        ) {
            (true, true) => wrong.push(format!("{}: take it out of NOT_YET", operation.op)),
            (false, false) => wrong.push(format!("{}: {problems:?}", operation.op)),
            (true, false) | (false, true) => {}
        }
    }
    for op in NOT_YET {
        if !operations.iter().any(|operation| operation.op == *op) {
            wrong.push(format!("{op}: in NOT_YET, but there is no such operation"));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    Ok(())
}

#[test]
fn an_operation_that_breaks_a_rule_is_found() {
    let good = || Operation {
        op: "PATCH /api/pages".to_owned(),
        id: "change_page",
        summary: "Changes the title\nor the icon of a page.",
        effect: Some("change"),
        token: Some("write"),
        level: Some("edit"),
    };
    assert_eq!(problems(&good()), [""; 0]);
    let long = format!("{}.", "a".repeat(200));
    for bad in [
        Operation {
            id: "page",
            ..good()
        },
        Operation {
            id: "pages_by_id",
            ..good()
        },
        Operation {
            id: "change_",
            ..good()
        },
        Operation {
            summary: "",
            ..good()
        },
        Operation {
            summary: "One. Two.",
            ..good()
        },
        Operation {
            summary: "One.\nTwo.",
            ..good()
        },
        Operation {
            summary: &long,
            ..good()
        },
        Operation {
            effect: None,
            ..good()
        },
        Operation {
            effect: Some("edit"),
            ..good()
        },
        Operation {
            level: Some("full"),
            ..good()
        },
        Operation {
            op: "GET /api/pages".to_owned(),
            ..good()
        },
    ] {
        assert_eq!(problems(&bad).len(), 1, "{} {}", bad.id, bad.summary);
    }
}

/// Whoever takes away their own access gets no answer about the page any more, though the change was
/// made. So these say only that it was.
#[test]
fn a_change_of_access_answers_without_the_new_state() -> Result<()> {
    let document: Value = serde_json::from_str(&zettel_server::openapi_json()?)?;
    let mut found = 0;
    for (path, item) in document["paths"].as_object().context("no paths")? {
        if !path.ends_with("/access") && !path.contains("/access/") {
            continue;
        }
        for (method, operation) in item.as_object().context("not an object")? {
            if method == "get" {
                continue;
            }
            found += 1;
            let responses = operation["responses"].as_object().context("no responses")?;
            let successes: Vec<_> = responses.keys().filter(|s| s.starts_with('2')).collect();
            assert_eq!(successes, ["204"], "{method} {path}");
        }
    }
    assert_eq!(found, 4);
    Ok(())
}
