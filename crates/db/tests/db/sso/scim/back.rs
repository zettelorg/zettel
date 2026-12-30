//! Somebody falls off the list and comes back. The provider sends people first, and groups only after that.

use anyhow::Result;
use zettel_db::sso::ScimMembers;
use zettel_test_support::fixtures::ISSUER;

use super::{Listed, ids, is_active};

const RULES: &str = "cooks=a:member:follow bakers=b:guest:follow";

/// What an API token, a page that somebody shared by hand and a private space hang on: the membership is the same one.
const JOINED: &str = "SELECT m.joined_at::text FROM memberships m JOIN users u ON u.id = m.user_id
                       WHERE u.display_name = 'Cleo' ORDER BY 1";

/// The binding of the application is wrong for a while. She keeps her workspaces, whatever the server does before the
/// groups arrive, and the group that she is not in any more goes as soon as an admin of this server or the provider says so.
#[tokio::test]
async fn whoever_comes_back_loses_nothing_until_the_provider_has_named_their_groups() -> Result<()>
{
    let server = Listed::new(RULES).await?;
    let cleo = server.add("Cleo").await?;
    let cooks = server.group("cooks", &[&cleo]).await?;
    let bakers = server.group("bakers", &[&cleo]).await?;
    server.follow().await?;
    let before = server.test.texts(JOINED, &[]).await?;
    assert_eq!(before.len(), 2);

    server
        .db
        .delete_scim_person(&server.caller, cleo.id)
        .await?;
    server.follow().await?;
    assert_eq!(server.add("Cleo").await?.id, cleo.id);
    server.follow().await?;
    assert_eq!(server.accounts().await?, ["Cleo"]);
    assert_eq!(server.test.texts(JOINED, &[]).await?, before);

    // The provider compares, and finds her missing in one of them here.
    let members = server
        .members(&cooks, ScimMembers::Add(ids(&[&cleo])))
        .await?;
    assert_eq!(members.members, [cleo.id]);
    server.follow().await?;
    assert_eq!(server.test.texts(JOINED, &[]).await?, before);
    // That she has left the other one, it says when that is deleted there: it does not know her as a member here.
    server
        .db
        .delete_scim_group(&server.caller, bakers.id)
        .await?;
    server.follow().await?;
    assert_eq!(server.stands().await?, ["a Cleo member"]);
    assert_eq!(server.test.texts(JOINED, &[]).await?, before[..1]);
    server.test.close().await
}

/// A rule that was made while she was away is about people who are in the group. Whether she still is, nobody knows yet.
#[tokio::test]
async fn an_old_group_gives_nothing_new() -> Result<()> {
    let mut server = Listed::new("cooks=a:member:follow").await?;
    let cleo = server.add("Cleo").await?;
    let cooks = server.group("cooks", &[&cleo]).await?;
    server.follow().await?;
    server
        .db
        .delete_scim_person(&server.caller, cleo.id)
        .await?;
    server.rules = crate::support::group_rules("cooks=a:admin:follow cooks=b:member:follow")?;
    server.add("Cleo").await?;
    server.follow().await?;
    assert_eq!(server.stands().await?, ["a Cleo member"]);
    server
        .members(&cooks, ScimMembers::Add(ids(&[&cleo])))
        .await?;
    server.follow().await?;
    assert_eq!(server.stands().await?, ["a Cleo admin", "b Cleo member"]);
    server.test.close().await
}

/// An admin enables somebody whom the list has as not active, and then the provider deletes them. What was done by hand
/// counts until the list has them as active once.
#[tokio::test]
async fn deleting_does_not_undo_what_an_admin_did() -> Result<()> {
    let server = Listed::new("").await?;
    let cleo = server.add("Cleo").await?;
    server.all_were_here().await?;
    server.change(&cleo, &is_active(false)).await?;
    let user = "SELECT user_id::text FROM identities WHERE issuer = $1";
    let user = server.test.texts(user, &[ISSUER]).await?.pop().flatten();
    let user = zettel_api::UserId(user.unwrap_or_default().parse()?);
    let (enable, policy) = (
        zettel_api::UserChange::Enable,
        zettel_api::PasswordSignIn::Everyone,
    );
    server
        .db
        .change_user(&server.root, user, enable, policy)
        .await?;
    server
        .db
        .delete_scim_person(&server.caller, cleo.id)
        .await?;
    assert_eq!(server.accounts().await?, ["Cleo"]);
    let back = server.add("Cleo").await?;
    server.change(&back, &is_active(false)).await?;
    assert_eq!(server.accounts().await?, ["Cleo (suspended)"]);
    server.test.close().await
}
