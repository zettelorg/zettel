//! The lines about changes of several pages that were refused. Their addresses name no page.

use std::collections::BTreeSet;

use anyhow::Result;
use serde_json::json;
use zettel_api::TokenScope;
use zettel_ops::{Body, Catalog, Effect, Operation};

use super::Scene;
use crate::mcp::Assistant;

/// Whatever changes the pages that its body names. Each of them has to call `activity::name_pages`, and is refused below.
const CHANGES_SEVERAL: [&str; 4] = ["move_pages", "restore_pages", "tag_pages", "trash_pages"];

#[test]
fn every_change_of_several_pages_is_known_here() -> Result<()> {
    let catalog = Catalog::read(&zettel_server::document())?;
    let names_pages = |operation: &&Operation| {
        let Body::Json(body) = &operation.body else {
            return false;
        };
        let fields = catalog.schemas().fields(body);
        fields.is_some_and(|fields| fields.all.iter().any(|field| field.name == "page_ids"))
    };
    let changes = catalog.operations().iter();
    let changes = changes.filter(|operation| operation.effect != Effect::Read);
    let several: BTreeSet<_> = changes
        .filter(names_pages)
        .map(|operation| operation.id.as_str())
        .collect();
    assert_eq!(several, BTreeSet::from(CHANGES_SEVERAL));
    Ok(())
}

/// What was refused says the same as what was made, whichever of the four it was and whatever was wrong.
#[tokio::test]
async fn a_refused_line_says_which_page_or_how_many() -> Result<()> {
    let scene = Scene::new().await?;
    let (a, member) = (&scene.world.a, &scene.world.a.member);
    let token = a.api_token(&scene.db, member, TokenScope::Write).await?;
    let assistant = Assistant::new(&scene.app, &token);
    let (child, hidden) = (scene.pages.child, scene.pages.orphaned);
    let closed = json!({ "space_id": scene.pages.closed.id });
    let both = json!({ "add": ["New"], "remove": ["new"] });
    let none = json!({});
    let mut expected = Vec::new();
    for (pages, tool, wrong, code) in [
        (vec![child], "move_pages", &closed, "not_found"),
        (vec![child, hidden], "move_pages", &closed, "not_found"),
        // It says no place, or no tag, and the pages all the same.
        (vec![child], "move_pages", &none, "bad_request"),
        (vec![child, hidden], "tag_pages", &none, "bad_request"),
        (vec![child], "tag_pages", &both, "bad_request"),
        (vec![child, hidden], "trash_pages", &none, "not_found"),
        // It is not in the trash.
        (vec![child, child], "restore_pages", &none, "conflict"),
        (vec![child, hidden], "restore_pages", &none, "conflict"),
        // Of a page that the owner of the token cannot open the line has the id that the program sent, and no more.
        (vec![hidden], "trash_pages", &none, "not_found"),
    ] {
        let mut arguments = wrong.clone();
        arguments["page_ids"] = json!(pages);
        let told = assistant.call(tool, arguments).await?;
        assert_eq!(told.code(), code, "{tool} {pages:?}");
        let about = match pages.as_slice() {
            [first, others @ ..] if others.iter().all(|page| page == first) => {
                (Some(first.0.to_string()), None)
            }
            _ => (None, Some(2)),
        };
        expected.push((tool.to_owned(), about, None, None));
    }
    let refused: BTreeSet<_> = expected.iter().map(|(tool, ..)| tool.as_str()).collect();
    assert_eq!(refused, BTreeSet::from(CHANGES_SEVERAL));
    let lines = scene.settled(member).await?;
    let lines: Vec<_> = (lines.into_iter().rev())
        .map(|it| {
            let about = (it.subject, it.page_count);
            (it.operation, about, it.moved_from, it.was)
        })
        .collect();
    assert_eq!(lines, expected);
    scene.db.close().await
}
