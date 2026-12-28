//! Who has edited a page last, and through what, for everybody who can read it.

use anyhow::{Context as _, Result, ensure};
use axum::http::Method;
use serde_json::{Value, json};
use zettel_api::{
    EditedThrough, Editor, Page, PageId, TokenScope, TreePage, VersionChange, VersionList,
};
use zettel_test_support::fixtures::Actor;

use super::support::{Stage, append, until};
use crate::tenancy::{send, uri};

impl Stage {
    async fn edited_by(&self, who: &Actor, page: PageId) -> Result<Option<Editor>> {
        let read = self.ask(who, Method::GET, (page, ""), Value::Null);
        Ok(read.await?.json::<Page>()?.node.edited_by)
    }

    /// Waits until it was `who` who has edited the page last. The date of a text moves some time after the answer.
    async fn until_edited_by(&self, who: &Actor, page: PageId) -> Result<Editor> {
        until(async || {
            let last = self.edited_by(self.member(), page).await?;
            Ok(last.is_some_and(|last| last.person.user_id == who.id))
        })
        .await?;
        let last = self.edited_by(self.member(), page).await?;
        last.context("nobody")
    }
}

#[tokio::test]
async fn a_page_says_who_edited_it_last_and_through_what() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, page) = (&stage.world.a, stage.pages.extended);
    // As somebody types, or at a browser.
    let mut mia = stage.open(page, &a.member, 7001).await?;
    mia.write("Eggs").await?;
    mia.saved().await?;
    assert_eq!(stage.until_edited_by(&a.member, page).await?.through, None);
    drop(mia);

    let secret = a.api_token(&stage.db, &a.admin, TokenScope::Write).await?;
    let name = "UPDATE api_tokens SET name = 'Shopping script' WHERE user_id = $1::uuid";
    let admin = a.admin.id.0.to_string();
    ensure!(stage.db.run(name, &[&admin]).await? > 0);
    let write = stage.ask_with(&secret, Method::PUT, (page, "/markdown"), append("Milk"));
    write.await?.json::<Value>()?;
    let last = stage.until_edited_by(&a.admin, page).await?;
    let script = Some("Shopping script".to_owned().try_into()?);
    let through = Some(EditedThrough::Rest { token: script });
    assert_eq!(last.through, through);

    // The guest may only comment, and does not learn what others call their tokens.
    let nameless = Some(EditedThrough::Rest { token: None });
    let theirs = stage.edited_by(&a.guest, page).await?;
    let theirs = theirs.context("nobody")?;
    assert_eq!((&theirs.person, &theirs.through), (&last.person, &nameless));
    let tree = uri(a, "/tree");
    let tree = send(&stage.app, &a.guest, Method::GET, &tree, Value::Null);
    let tree: TreePage = tree.await?.json()?;
    let node = tree.pages.iter().find(|node| node.id == page);
    let shown = node.context("not in the tree")?.edited_by.as_ref();
    assert_eq!(shown, Some(&theirs));

    // The versions say the same of each who has written. One is kept once nobody has the page open.
    until(async || {
        let list = stage.ask(&a.member, Method::GET, (page, "/versions"), Value::Null);
        let versions = list.await?.json::<VersionList>()?.versions;
        ensure!(versions.iter().all(|it| it.change == VersionChange::Edited));
        let mut editors = versions.iter().flat_map(|version| &version.contributors);
        Ok(editors.any(|it| it.person.user_id == a.admin.id && it.through == through))
    })
    .await?;

    // A new title is an edit as well, and an icon is none.
    let title = json!({ "edit": "set_title", "title": "Shopping" });
    let titled = stage.ask(&a.owner, Method::PATCH, (page, ""), title);
    let titled: Page = titled.await?.json()?;
    let last = titled.node.edited_by.context("nobody")?;
    assert_eq!((last.person.user_id, &last.through), (a.owner.id, &None));
    let icon = json!({ "edit": "set_icon", "icon": "\u{1f95a}" });
    let changed = stage.ask(&a.member, Method::PATCH, (page, ""), icon);
    let changed: Page = changed.await?.json()?;
    assert_eq!(changed.node.edited_by, Some(last));
    stage.close().await
}

#[tokio::test]
async fn whoever_makes_or_copies_a_page_is_its_first_editor() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, page) = (&stage.world.a, stage.pages.child);
    let secret = a.api_token(&stage.db, &a.admin, TokenScope::Write).await?;
    let copy = stage.ask_with(
        &secret,
        Method::POST,
        (page, "/duplicate"),
        json!({ "subpages": "none" }),
    );
    let copy = copy.await?.json::<zettel_api::DuplicatedPage>()?.page;
    let editor = copy.node.edited_by.context("nobody")?;
    assert_eq!(editor.person.user_id, a.admin.id);
    ensure!(
        matches!(editor.through, Some(EditedThrough::Rest { token: Some(_) })),
        "{editor:?}"
    );
    // An account that is gone has no name.
    let gone = "UPDATE pages SET edited_by = uuidv7() WHERE id = $1::uuid";
    let id = copy.node.id;
    stage.db.run(gone, &[&id.0.to_string()]).await?;
    assert_eq!(stage.edited_by(&a.member, id).await?, None);
    stage.close().await
}
