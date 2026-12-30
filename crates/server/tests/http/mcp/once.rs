//! A call that arrives twice, as `ztl mcp` sends it: with a key for the message.

use anyhow::Result;
use serde_json::{Value, json};
use zettel_api::{ChangeKey, TokenScope};
use zettel_test_support::fixtures::PageWorld;

use super::{Assistant, Told};
use crate::tenancy::world;

/// The question what a change would do is undone, so it uses no key up.
#[tokio::test]
async fn a_call_with_one_key_is_done_once_and_says_what_it_made() -> Result<()> {
    let (db, world, app) = world().await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let token = world
        .a
        .api_token(&db, &world.a.member, TokenScope::Write)
        .await?;
    let assistant = Assistant::new(&app, &token).with_key(ChangeKey::generate());
    let mut page = json!({ "parent": { "in": "page", "page_id": pages.root },
                           "order": { "to": "last" }, "title": "Soup", "icon": null });
    let made = assistant
        .insist("create_page", page.clone())
        .await?
        .done()?;
    // The words that it goes by are not a part of what is compared.
    page["destination"] = "?".into();
    let Told::Refused(again) = assistant.call("create_page", page).await? else {
        anyhow::bail!("it was done twice");
    };
    let id = &made["node"]["id"];
    let expected = json!({ "kind": "page", "page_id": id });
    assert_eq!(
        (&again["code"], &again["made"]),
        (&json!("already_done"), &expected)
    );

    // Reading has no use for the key.
    let read = assistant.call("get_page", json!({ "page_id": id })).await?;
    assert_eq!(read.done()?["node"]["title"], "Soup");
    let soups = "SELECT id::text FROM pages WHERE title = 'Soup'";
    assert_eq!(
        db.texts(soups, &[]).await?,
        [id.as_str().map(str::to_owned)]
    );
    let without = Assistant::new(&app, &token);
    let change = json!({ "page_id": id, "body": { "edit": "set_title", "title": "Stew" } });
    for _ in 0..2 {
        let changed: Value = without
            .insist("change_page", change.clone())
            .await?
            .done()?;
        assert_eq!(changed["node"]["title"], "Stew");
    }
    db.close().await
}
