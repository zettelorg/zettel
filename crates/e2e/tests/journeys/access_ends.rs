//! Access that is taken away while somebody has the page open.

use anyhow::Result;
use zettel_api::{
    ApiErrorCode, ApiTokenList, ChangePassword, SessionDevice, SessionInfo, SessionList,
    TokenScope, UpdateUser, UserChange, UserId, WorkspaceEvent,
};
use zettel_e2e::{Member, Person, Stage, password, refused, typed};
use zettel_test_support::fixtures::PASSWORD;
use zettel_test_support::socket::{Client, Heard};

/// Somebody is out: their socket has ended with `code`, no other opens, and nothing is answered.
async fn is_out(
    who: &Member,
    mut socket: Client,
    code: u16,
    refusal: (u16, ApiErrorCode),
) -> Result<()> {
    // They may hear of a last change that they could still see.
    let ended = loop {
        match socket.next().await? {
            Heard::Event(_) => {}
            ended @ (Heard::Closed(_) | Heard::Lost) => break ended,
        }
    };
    assert_eq!(ended, Heard::Closed(code));
    let (status, reason) = refusal;
    assert_eq!(who.open_socket().await?.err(), Some(status));
    assert_eq!(refused(who.tree().await)?, reason);
    Ok(())
}

const SIGNED_OUT: (u16, ApiErrorCode) = (401, ApiErrorCode::Unauthenticated);
const NOT_THERE: (u16, ApiErrorCode) = (404, ApiErrorCode::NotFound);

#[tokio::test]
async fn whoever_is_removed_from_a_workspace_is_out_at_once() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let (owner, member) = (stage.member(&a.owner)?, stage.member(&a.member)?);
    let (open, mut watching) = (member.listen().await?, owner.listen().await?);
    let secret = a.api_token(&stage.db, &a.member, TokenScope::Read).await?;
    let program = Person::program(stage.server.url(), &secret)?.member_of(a.id);
    let listening = program.listen().await?;

    owner.call("remove_member", &[&a.member.id]).done().await?;
    is_out(&member, open, 4403, NOT_THERE).await?;
    is_out(&program, listening, 4401, SIGNED_OUT).await?;
    watching.hears(WorkspaceEvent::MembersChanged).await?;
    stage.end().await
}

#[tokio::test]
async fn whoever_ends_a_session_elsewhere_signs_that_browser_out() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let there = member.elsewhere(stage.db.pool()).await?;
    let (here, there) = (stage.member(member)?, stage.member(&there)?);
    let (mut open_here, open_there) = (here.listen().await?, there.listen().await?);
    let sessions = here
        .person()
        .call("list_sessions", &[])
        .get::<SessionList>()
        .await?
        .items;
    let other = |session: &&SessionInfo| session.device == SessionDevice::Other;
    let other = sessions.iter().find(other).unwrap();
    here.person()
        .call("end_session", &[&other.id])
        .done()
        .await?;
    is_out(&there, open_there, 4401, SIGNED_OUT).await?;
    here.call("set_favorite", &[&stage.pages.root])
        .body(&serde_json::json!({ "order": { "to": "last" } }))
        .done()
        .await?;
    open_here.hears(WorkspaceEvent::FavoritesChanged).await?;
    stage.end().await
}

#[tokio::test]
async fn a_new_password_signs_out_every_other_browser() -> Result<()> {
    let stage = Stage::new().await?;
    let actor = &stage.world.a.member;
    let there = actor.elsewhere(stage.db.pool()).await?;
    let (here, there) = (stage.member(actor)?, stage.member(&there)?);
    // Somebody has a copy of the cookie.
    let copy = stage.member(actor)?;
    let (open_here, open_there) = (here.listen().await?, there.listen().await?);
    let change = ChangePassword {
        current: typed(PASSWORD)?,
        new: typed("a better horse battery")?,
    };
    let change = here.person().call("change_password", &[]).body(&change);
    change.done().await?;
    is_out(&there, open_there, 4401, SIGNED_OUT).await?;
    // The browser with the new cookie connects again, and the copy of the old one cannot.
    is_out(&copy, open_here, 1012, SIGNED_OUT).await?;
    here.listen().await?;
    let again = ChangePassword {
        current: typed(PASSWORD)?,
        new: password()?,
    };
    let old = here.person().call("change_password", &[]).body(&again);
    assert_eq!(refused(old.done().await)?, ApiErrorCode::InvalidCredentials);
    stage.end().await
}

async fn change_account(admin: &Person, user: UserId, change: UserChange) -> Result<()> {
    let change = UpdateUser { change };
    let call = admin.call("change_account", &[&user]).body(&change);
    call.get::<zettel_api::AdminUser>().await?;
    Ok(())
}

#[tokio::test]
async fn an_account_that_is_disabled_gets_nothing_until_it_is_enabled() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let admin = Person::signed_in(stage.server.url(), &stage.world.instance_admin)?;
    let secret = a.api_token(&stage.db, &a.member, TokenScope::Full).await?;
    let member = stage.member(&a.member)?;
    let program = Person::program(stage.server.url(), &secret)?.member_of(a.id);
    let (open, listening) = (member.listen().await?, program.listen().await?);
    change_account(&admin, a.member.id, UserChange::Disable).await?;
    is_out(&member, open, 4401, SIGNED_OUT).await?;
    is_out(&program, listening, 4401, SIGNED_OUT).await?;

    // The token was only asleep; the session is gone for good.
    change_account(&admin, a.member.id, UserChange::Enable).await?;
    program.tree().await?;
    let session = refused(member.tree().await)?;
    assert_eq!(session, ApiErrorCode::Unauthenticated);
    stage.end().await
}

#[tokio::test]
async fn a_token_that_is_revoked_opens_nothing_any_more() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let secret = a.api_token(&stage.db, &a.admin, TokenScope::Read).await?;
    let program = Person::program(stage.server.url(), &secret)?.member_of(a.id);
    let listening = program.listen().await?;
    let admin = stage.member(&a.admin)?;
    let tokens = admin
        .call("list_tokens", &[])
        .get::<ApiTokenList>()
        .await?
        .items;
    assert!(secret.ends_with(&tokens[0].last_four));
    admin.call("revoke_token", &[&tokens[0].id]).done().await?;
    is_out(&program, listening, 4401, SIGNED_OUT).await?;
    admin.tree().await?;
    stage.end().await
}

#[tokio::test]
async fn a_workspace_that_is_deleted_is_gone_for_everybody_in_it() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let everybody = [&a.owner, &a.admin, &a.member, &a.guest].map(|actor| stage.member(actor));
    let mut open = Vec::new();
    for member in everybody {
        let member = member?;
        open.push((member.listen().await?, member));
    }
    let elsewhere = Person::signed_in(stage.server.url(), &stage.world.b.member)?;
    let elsewhere = elsewhere.member_of(stage.world.b.id);
    let mut next_door = elsewhere.listen().await?;

    let owner = stage.member(&a.owner)?;
    let unsure = owner.call("delete_workspace", &[]).query("confirm", "b");
    assert_eq!(refused(unsure.done().await)?, ApiErrorCode::BadRequest);
    let sure = owner
        .call("delete_workspace", &[])
        .query("confirm", &a.slug);
    sure.done().await?;
    for (socket, member) in open {
        is_out(&member, socket, 4404, NOT_THERE).await?;
    }
    // The other workspace is as it was, and heard nothing.
    let both = Person::signed_in(stage.server.url(), &stage.world.both)?;
    let name = zettel_api::UpdateWorkspace {
        name: typed("Next door")?,
    };
    let rename = both.member_of(stage.world.b.id);
    let rename = rename.call("rename_workspace", &[]).body(&name);
    rename.get::<zettel_api::WorkspaceSummary>().await?;
    next_door.hears(WorkspaceEvent::WorkspaceChanged).await?;
    stage.end().await
}
