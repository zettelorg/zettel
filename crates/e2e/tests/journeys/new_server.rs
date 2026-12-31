//! From an empty database to a workspace with people in it.

use anyhow::{Result, ensure};
use serde_json::json;
use zettel_api::{
    AcceptInvite, ApiErrorCode, ClaimInstance, CreatedInvite, Group, GroupInput, InstanceRole,
    InviteLifetime, InviteRole, InviteeAccount, LevelSet, LoginRequest, Me, MemberList, NewInvite,
    NewInvitee, NewSpace, SessionKind, SessionState, SetupToken, Space, SpaceList, WorkspaceRole,
    WorkspaceSummary,
};
use zettel_e2e::{CallError, Person, Settings, password, refused, secret_in, typed};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::PASSWORD;

fn claim(token: SetupToken) -> Result<ClaimInstance> {
    Ok(ClaimInstance {
        token,
        email: typed("ana@example.org")?,
        display_name: typed("Ana")?,
        password: password()?,
        workspace_name: typed("Family")?,
    })
}

/// Invites somebody, who opens the link in a browser of their own and makes an account.
async fn invite(
    from: &zettel_e2e::Member,
    name: &str,
    role: InviteRole,
) -> Result<(zettel_e2e::Member, Me)> {
    let invite = NewInvite {
        role,
        label: typed(name)?,
        lifetime: InviteLifetime::Day,
    };
    let made: CreatedInvite = from.call("create_invite", &[]).body(&invite).get().await?;
    let newcomer = Person::stranger(from.person().server())?;
    let accept = AcceptInvite {
        token: secret_in(&made.link)?,
        account: InviteeAccount::New(NewInvitee {
            email: typed(&format!("{}@example.org", name.to_lowercase()))?,
            display_name: typed(name)?,
            password: password()?,
        }),
    };
    let joined = newcomer.call("accept_invite", &[]).body(&accept);
    let joined: WorkspaceSummary = joined.get().await?;
    let again = newcomer.call("accept_invite", &[]).body(&accept);
    let again = refused(again.get::<WorkspaceSummary>().await)?;
    ensure!(again == ApiErrorCode::LinkInvalid, "{again:?}");
    let me = me(&newcomer).await?;
    Ok((newcomer.member_of(joined.id), me))
}

async fn me(person: &Person) -> Result<Me> {
    match person.call("get_session", &[]).get().await? {
        SessionState::Authenticated { me } => Ok(me),
        other @ (SessionState::Anonymous | SessionState::SetupRequired) => {
            anyhow::bail!("not signed in: {other:?}")
        }
    }
}

async fn spaces(member: &zettel_e2e::Member) -> Result<Vec<String>, CallError> {
    let spaces = member
        .call("list_spaces", &[])
        .get::<SpaceList>()
        .await?
        .items;
    Ok(spaces.into_iter().map(|space| space.name.into()).collect())
}

#[tokio::test]
async fn whoever_opens_the_link_of_a_new_server_fills_it_with_people() -> Result<()> {
    let db = TestDb::left_at(None).await?;
    let settings = Settings::new(&db.url())?;
    let server = settings.start().await?;
    let old_link = server.setup_token().await?;
    server.stop().await?;
    // A server that is started again before anybody came has another link.
    let server = settings.start().await?;
    let link = server.setup_token().await?;

    let ana = Person::stranger(server.url())?;
    let state: SessionState = ana.call("get_session", &[]).get().await?;
    assert_eq!(state, SessionState::SetupRequired);
    let old = ana.call("claim_instance", &[]).body(&claim(old_link)?);
    assert_eq!(refused(old.get::<Me>().await)?, ApiErrorCode::LinkInvalid);
    let claim = claim(link)?;
    let first: Me = ana.call("claim_instance", &[]).body(&claim).get().await?;
    assert_eq!(first.instance_role, InstanceRole::Admin);
    let [family] = &first.workspaces[..] else {
        panic!("{first:?}");
    };
    assert_eq!(family.role, WorkspaceRole::Owner);
    let late = Person::stranger(server.url())?;
    let late = late.call("claim_instance", &[]).body(&claim);
    assert_eq!(refused(late.get::<Me>().await)?, ApiErrorCode::Conflict);

    // Nobody can set it up again, and Ana is still signed in.
    server.stop().await?;
    let server = settings.start().await?;
    assert!(!server.log().contains("Set up"), "{}", server.log());
    let ana = ana.member_of(family.id);
    assert_eq!(me(ana.person()).await?.user_id, first.user_id);

    let (ben, _) = invite(&ana, "Ben", InviteRole::Member).await?;
    let (cleo, cleo_is) = invite(&ana, "Cleo", InviteRole::Guest).await?;
    let members = ana
        .call("list_members", &[])
        .get::<MemberList>()
        .await?
        .items;
    let roles: Vec<_> = members
        .iter()
        .map(|member| (member.display_name.as_str(), member.role))
        .collect();
    assert_eq!(
        roles,
        [
            ("Ana", WorkspaceRole::Owner),
            ("Ben", WorkspaceRole::Member),
            ("Cleo", WorkspaceRole::Guest)
        ]
    );

    // A space for a group: Cleo gets in with the group, and Ben does not.
    let group = GroupInput {
        name: typed("Cooks")?,
    };
    let group: Group = ana.call("create_group", &[]).body(&group).get().await?;
    let space = NewSpace {
        name: typed("Kitchen")?,
        icon: None,
        everyone: None,
    };
    let space: Space = ana.call("create_space", &[]).body(&space).get().await?;
    let grant = json!({ "group_id": group.id, "level": "edit" });
    let share = ana.call("set_space_access", &[&space.id]).body(&grant);
    share.get::<LevelSet>().await?;
    assert_eq!(spaces(&cleo).await?, [""; 0]);
    let join = ana.call("add_group_member", &[&group.id, &cleo_is.user_id]);
    let joined: Group = join.get().await?;
    assert!(joined.member_ids.contains(&cleo_is.user_id));
    assert_eq!(spaces(&cleo).await?, ["Kitchen"]);
    assert!(!spaces(&ben).await?.contains(&"Kitchen".to_owned()));

    // Ben goes home, and comes back with his password.
    ben.person().call("end_current_session", &[]).done().await?;
    let out = refused(spaces(&ben).await)?;
    assert_eq!(out, ApiErrorCode::Unauthenticated);
    let mut login = LoginRequest {
        email: typed("ben@example.org")?,
        password: typed("not his password")?,
        kind: SessionKind::Browser,
    };
    let ben = ben.person();
    let wrong = ben.call("start_session", &[]).body(&login);
    let wrong = refused(wrong.get::<Me>().await)?;
    assert_eq!(wrong, ApiErrorCode::InvalidCredentials);
    login.password = typed(PASSWORD)?;
    let back: Me = ben.call("start_session", &[]).body(&login).get().await?;
    assert_eq!(back.display_name.as_str(), "Ben");
    server.stop().await?;
    db.close().await
}
