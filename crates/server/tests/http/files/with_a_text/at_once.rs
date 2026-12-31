//! What is refused whatever the files are. Nobody is asked for one then, and none is on the page.

use anyhow::Result;
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, ChangeKey};

use super::{Web, make, note, picture, site, write};

#[tokio::test]
async fn what_is_wrong_with_the_request_is_said_at_once() -> Result<()> {
    let web = Web::new(site).await?;
    let page = web.pages.child;
    let map = picture("map");
    let many = vec![map.clone(); 11];
    for (body, field) in [
        (
            json!({ "markdown": "![](file:1)", "files": [map] }),
            "markdown",
        ),
        (json!({ "markdown": "![](file:0)" }), "markdown"),
        (json!({ "files": [map, {}] }), "files[1].url"),
        (
            json!({ "files": [map, { "content": "aGk=" }] }),
            "files[1].name",
        ),
        (
            json!({ "files": [{ "content": "no base64!", "name": "a" }] }),
            "files[0].content",
        ),
        (
            json!({ "files": [{ "url": "file:///etc/passwd" }] }),
            "files[0].url",
        ),
        (json!({ "files": many }), "files"),
    ] {
        for refused in [
            write(&web, page, &body, ChangeKey::generate()).await?,
            make(&web, "Trip", &body, ChangeKey::generate()).await?,
        ] {
            assert_eq!(
                refused.refused_as()?,
                (400, ApiErrorCode::BadRequest),
                "{body}"
            );
            assert_eq!(refused.error()?.field.as_deref(), Some(field), "{body}");
        }
    }
    let piece = json!({ "old": "x", "new": "[a](file:0)" });
    let pieces = json!({ "pieces": [{ "old": "y", "new": "" }, piece] });
    let refused = write(&web, page, &pieces, ChangeKey::generate()).await?;
    assert_eq!(refused.error()?.field.as_deref(), Some("pieces[1].new"));
    // Nor for whoever may not write there.
    let body = json!({ "files": [map] });
    let trashed = write(&web, web.pages.trashed, &body, ChangeKey::generate()).await?;
    assert_eq!(trashed.refused_as()?, (409, ApiErrorCode::PageTrashed));
    let nowhere = json!({ "parent_page_id": web.pages.trashed, "files": [map] });
    let nowhere = make(&web, "Trip", &nowhere, ChangeKey::generate()).await?;
    assert_eq!(nowhere.refused_as()?, (409, ApiErrorCode::PageTrashed));
    // Nor for a text that no page would take: one instead of a page of which its writer says that they have not read all.
    let added = json!({ "mode": "append", "markdown": "Bread" });
    let added: Value = write(&web, page, &added, ChangeKey::generate())
        .await?
        .json()?;
    let replace = json!({
        "mode": "replace", "markdown": "![](file:0)", "expected": added["version"], "files": [map, note("plan")],
    });
    let unread = write(&web, page, &replace, ChangeKey::generate()).await?;
    assert_eq!(unread.refused_as()?, (409, ApiErrorCode::BodyChanged));
    let pieces = vec![json!({ "old": "Bread", "new": "![](file:0)" }); 51];
    let pieces = json!({ "pieces": pieces, "files": [note("plan")] });
    let refused = write(&web, page, &pieces, ChangeKey::generate()).await?;
    assert_eq!(refused.error()?.field.as_deref(), Some("pieces"));
    assert!(web.files(page).await?.is_empty());
    assert!(web.internet.connected().is_empty());
    web.close().await
}
