//! What admins of the server see of the list, and that it fits.

use anyhow::Result;
use serde_json::json;

use super::super::rig::{Browser, landed, sign_in};
use super::{Listed, SCIM};

/// The provider calls people something else on the list than in its tokens. Nothing happens to anybody, and the numbers
/// say it.
#[tokio::test]
async fn a_list_that_fits_nobody_can_be_seen() -> Result<()> {
    let mut it = Listed::new().await?;
    let who = it.rig.who.clone();
    it.rig.connect(&it.rig.ana, &who).await?;
    let mut browser = Browser::default();
    let answer = it.rig.go(&mut browser, sign_in("/"), &who).await?;
    assert_eq!(landed(&answer)?, "/");
    let access = it.access().await?;
    assert_eq!((access.last_used_at, access.people), (None, 0));

    let sent = json!({ "externalId": "ana", "userName": "ana", "active": false });
    it.ask(axum::http::Method::POST, "/Users", Some(sent))
        .await?;
    let access = it.access().await?;
    assert_eq!((access.people, access.known, access.unlisted), (1, 0, 1));
    assert!(access.last_used_at.is_some());
    assert!(it.rig.me(&mut browser).await?.is_some());
    assert!(!serde_json::to_string(&access)?.contains(&it.secret));

    // Off: nothing is left of the list, and nobody loses anything.
    it.root.delete(&it.rig.app, SCIM).await?;
    assert_eq!(it.rig.count("SELECT id::text FROM scim_people").await?, 0);
    assert!(it.rig.me(&mut browser).await?.is_some());
    it.close().await
}
