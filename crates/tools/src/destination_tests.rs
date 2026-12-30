use serde_json::{Value, json};
use zettel_api::TokenScope;

use super::*;
use crate::testing::{FakeApi, caller, catalog_of_the_api, run};
use crate::tools::Tools;

fn id(n: usize) -> String {
    format!("00000000-0000-7000-8000-{n:012}")
}

/// `get_page` for the page 0, which is in the page 1 and so on, up to `pages` at `top`.
async fn read(scope: TokenScope, pages: usize, top: Value, audience: Value) -> (Value, usize) {
    let caller = caller(scope);
    let workspace = caller.workspace_id.0;
    let at = |path: String| format!("GET /api/workspaces/{workspace}/pages/{path}");
    let mut fake = FakeApi::default().answers(at(format!("{}/audience", id(0))), 200, audience);
    for n in 0..pages {
        let above = json!({ "at": "child", "parent_id": id(n + 1) });
        let placement = if n + 1 == pages { &top } else { &above };
        let node = json!({
            "id": id(n), "space_id": null, "placement": placement, "position": null,
            "title": format!("P{n}"), "other_names": [], "icon": null, "level": "edit",
            "updated_at": "2026-12-25T15:00:00.000000Z", "is_public": false, "kind": "page",
        });
        let page = json!({
            "node": node, "state": { "state": "live" }, "created_by": null,
            "created_at": "2026-12-25T15:00:00.000000Z",
        });
        fake = fake.answers(at(id(n)), 200, page);
    }
    let tools = Tools::read(&catalog_of_the_api()).unwrap();
    let call = ("get_page", json!({ "page_id": id(0) }));
    let answer = run(&tools, call, &caller, &fake).await.unwrap();
    (answer, fake.got().len())
}

fn family(readers: u32, guests: u32) -> Value {
    json!({ "space": "Family", "readers": readers, "guests": guests, "is_public": false })
}

#[tokio::test]
async fn whoever_may_write_reads_the_line_with_the_page() {
    let root = json!({ "at": "root" });
    let (page, asked) = read(TokenScope::Write, 2, root.clone(), family(5, 1)).await;
    let line = "Read by 5 people, 1 of them a guest: Family / P1 / P0";
    assert_eq!(page["destination"], line);
    assert_eq!((&page["node"]["title"], asked), (&json!("P0"), 4));
    // A program that only reads has no use for it, and it takes requests.
    let (page, asked) = read(TokenScope::Read, 2, root, family(5, 1)).await;
    assert!(page["destination"].is_null(), "{page}");
    assert_eq!(asked, 1);
}

/// Somebody can read a page in a space that they cannot open, below a page that they cannot see.
#[tokio::test]
async fn what_the_caller_cannot_see_is_not_named() {
    let hidden = json!({ "space": null, "readers": 3, "guests": 0, "is_public": true });
    let detached = json!({ "at": "detached" });
    let (page, _) = read(TokenScope::Write, 1, detached, hidden).await;
    let line = "Read by 3 people, and anybody with a public link: ‹a space you cannot open› / … / P0 ‹made on \
                2026-12-25 15:00:00›";
    assert_eq!(page["destination"], line);
}

/// Each title takes a request, and a page can be very far down.
#[tokio::test]
async fn a_long_path_is_cut_at_its_beginning() {
    let (page, asked) = read(TokenScope::Write, 30, json!({ "at": "root" }), family(4, 0)).await;
    let line =
        "Read by 4 people: Family / … / P4 ‹made on 2026-12-25 15:00:00› / P3 / P2 / P1 / P0";
    assert_eq!(page["destination"], line);
    assert_eq!(asked, PATH + 2);
}
