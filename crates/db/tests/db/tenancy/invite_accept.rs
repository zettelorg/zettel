//! Using an invite link.

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{
    ApiErrorCode, DisplayName, EmailAddress, InvitePreviewGrant, InviteRole, InviteViewer,
    NewPassword, SessionKind, WorkspaceRole,
};
use zettel_db::{
    ClientInfo, Db, DbError, Invitee, NewAccount, NewSession, PasswordHash, SecretHash,
    SessionSecret,
};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::Actor;

use super::invites::{invite, link, made};
use super::{DISABLE, ENABLE, announced, code, log, people_changed, until_waiting};
use crate::support::{handle, run, scope, session, world};

const INVALID: Option<ApiErrorCode> = Some(ApiErrorCode::LinkInvalid);

/// Somebody who fills in the form of an invite.
pub(super) struct Newcomer {
    email: EmailAddress,
    display_name: DisplayName,
    password_hash: PasswordHash,
    pub(super) session: SecretHash<SessionSecret>,
}

impl Newcomer {
    pub(super) fn new(email: &str) -> Result<Self> {
        let password = NewPassword::try_from("correct horse".to_owned())?;
        Ok(Self {
            email: EmailAddress::try_from(email.to_owned())?,
            display_name: DisplayName::try_from("Ana".to_owned())?,
            password_hash: PasswordHash::of(&password),
            session: SecretHash::of(&SessionSecret::from_bytes(&[9; 32])),
        })
    }

    pub(super) fn with_session(self, n: u8) -> Self {
        let session = SecretHash::of(&SessionSecret::from_bytes(&[n; 32]));
        Self { session, ..self }
    }

    pub(super) fn invitee(&self) -> Invitee<'_> {
        Invitee::New {
            account: NewAccount {
                email: &self.email,
                display_name: &self.display_name,
                password_hash: &self.password_hash,
            },
            session: NewSession {
                token: &self.session,
                ip: None,
                user_agent: Some("test"),
                kind: SessionKind::Browser,
            },
            change: None,
        }
    }
}

async fn count(db: &TestDb, sql: &'static str) -> Result<i64> {
    Ok(sqlx::query_scalar(sql).fetch_one(db.pool()).await?)
}

const PEOPLE: &str = "SELECT (SELECT count(*) FROM users) * 10000
    + (SELECT count(*) FROM sessions) * 100 + (SELECT count(*) FROM memberships)";

#[tokio::test]
async fn a_preview_says_what_the_link_is_and_who_looks_at_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let token = made(&world.a.invite_token)?;
    let shown = db.preview_invite(&token, None).await?;
    assert_eq!(shown.workspace_name.as_str(), "Workspace a");
    let role = InviteRole::Member;
    assert_eq!(shown.grant, InvitePreviewGrant::Workspace { role });
    let by = shown.invited_by.context("nobody")?;
    assert_eq!(
        (by.as_str(), shown.viewer),
        ("admin-a", InviteViewer::Anonymous)
    );

    let display_name = DisplayName::try_from("Outsider".to_owned())?;
    let slug = zettel_api::WorkspaceSlug::try_from("a".to_owned())?;
    for (actor, viewer) in [
        (&world.outsider, InviteViewer::SignedIn { display_name }),
        (&world.a.guest, InviteViewer::Member { slug }),
    ] {
        let viewing = session(&db, actor).await?;
        let shown = db.preview_invite(&token, viewing.as_ref()).await?;
        assert_eq!(shown.viewer, viewer);
    }
    test_db.close().await
}

#[tokio::test]
async fn a_new_account_joins_and_is_signed_in() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let token = made(&world.a.invite_token)?;
    let ana = Newcomer::new("ana@example.org")?;
    let mut signals = db.signals();
    let joined = db.accept_invite(&token, ana.invitee()).await?;
    assert_eq!((joined.id, joined.slug.as_str()), (world.a.id, "a"));
    assert_eq!(joined.role, WorkspaceRole::Member);
    let session = db
        .principal_by_session(&ana.session, ClientInfo::default())
        .await?
        .context("not signed in")?;
    let me = db.me(&session).await?;
    assert_eq!(
        (me.email, me.display_name),
        (ana.email.clone(), ana.display_name.clone())
    );
    assert_eq!(me.workspaces, [joined]);
    assert!(session.instance_admin().is_none());
    assert_eq!(
        announced(&mut signals),
        [people_changed(world.a.id, me.user_id)]
    );
    assert_eq!(log(&test_db, world.a.id).await?, ["member_joined member"]);

    // The link is used up, also for whoever used it. Bob's session is not the one that Ana has: nothing
    // but the invite can be what keeps him out.
    let bob = Newcomer {
        session: SecretHash::of(&SessionSecret::from_bytes(&[8; 32])),
        ..Newcomer::new("bob@example.org")?
    };
    let before = count(&test_db, PEOPLE).await?;
    assert_eq!(code(db.accept_invite(&token, bob.invitee()).await), INVALID);
    let again = db.accept_invite(&token, Invitee::Current(&session)).await;
    assert_eq!(code(again), INVALID);
    assert_eq!(count(&test_db, PEOPLE).await?, before);
    test_db.close().await
}

#[tokio::test]
async fn the_account_that_is_signed_in_joins_with_the_role_of_the_invite() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    invite(&db, &owner, InviteRole::Admin, 1).await?;
    let outsider = session(&db, &world.outsider).await?.context("signed in")?;
    let sessions = count(&test_db, "SELECT count(*) FROM sessions").await?;
    let joined = db
        .accept_invite(&link(1), Invitee::Current(&outsider))
        .await?;
    assert_eq!(joined.role, WorkspaceRole::Admin);
    let now = scope(&db, &world.outsider, world.a.id).await?;
    assert_eq!(now.shown_role(), WorkspaceRole::Admin);
    assert_eq!(
        count(&test_db, "SELECT count(*) FROM sessions").await?,
        sessions
    );
    let used_by: Option<uuid::Uuid> =
        sqlx::query_scalar("SELECT accepted_by FROM invites WHERE accepted_at IS NOT NULL")
            .fetch_one(test_db.pool())
            .await?;
    assert_eq!(used_by, Some(world.outsider.id.0));
    test_db.close().await
}

/// Nothing is used up by somebody who does not get in.
#[tokio::test]
async fn a_member_and_a_taken_email_leave_the_invite_open() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let token = made(&world.a.invite_token)?;
    let before = count(&test_db, PEOPLE).await?;
    let mut signals = db.signals();
    let guest = session(&db, &world.a.guest).await?.context("signed in")?;
    let twice = db.accept_invite(&token, Invitee::Current(&guest)).await;
    assert_eq!(code(twice), Some(ApiErrorCode::Conflict));
    let still = scope(&db, &world.a.guest, world.a.id).await?;
    assert_eq!(still.shown_role(), WorkspaceRole::Guest);

    let taken = Newcomer::new(&world.outsider.email)?;
    let taken = db.accept_invite(&token, taken.invitee()).await;
    assert_eq!(code(taken), Some(ApiErrorCode::EmailTaken));
    assert_eq!(count(&test_db, PEOPLE).await?, before);
    assert!(announced(&mut signals).is_empty());
    assert!(log(&test_db, world.a.id).await?.is_empty());

    let ana = Newcomer::new("ana@example.org")?;
    db.accept_invite(&token, ana.invitee()).await?;
    test_db.close().await
}

/// Both answers of a link, which have to agree.
async fn answers(
    db: &Db,
    token: &SecretHash<zettel_api::InviteToken>,
) -> Result<[Option<ApiErrorCode>; 2]> {
    let ana = Newcomer::new("ana@example.org")?;
    let shown = db.preview_invite(token, None).await;
    let accepted = db.accept_invite(token, ana.invitee()).await;
    if let (Err(shown), Err(accepted)) = (&shown, &accepted) {
        assert_eq!(shown.to_string(), accepted.to_string());
        assert_eq!(
            shown.to_string(),
            DbError::from(zettel_db::Refusal::LINK_INVALID).to_string()
        );
    }
    Ok([code(shown), code(accepted)])
}

#[tokio::test]
async fn an_invite_works_only_while_its_creator_could_make_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let token = made(&world.a.invite_token)?;
    let admin = &world.a.admin;
    for (end, undo) in [
        (DISABLE, ENABLE),
        (
            "UPDATE memberships SET role = 'member' WHERE user_id = $1",
            "UPDATE memberships SET role = 'admin' WHERE user_id = $1",
        ),
        (
            "UPDATE memberships SET role = 'guest' WHERE user_id = $1",
            "UPDATE memberships SET role = 'owner' WHERE user_id = $1",
        ),
    ] {
        run(test_db.pool(), end, admin).await?;
        assert_eq!(answers(&db, &token).await?, [INVALID; 2], "{end}");
        run(test_db.pool(), undo, admin).await?;
        db.preview_invite(&token, None).await?;
    }
    // Neither row says so: the membership is gone, or the account.
    run(
        test_db.pool(),
        "DELETE FROM memberships WHERE user_id = $1",
        admin,
    )
    .await?;
    assert_eq!(answers(&db, &token).await?, [INVALID; 2]);
    run(test_db.pool(), "DELETE FROM users WHERE id = $1", admin).await?;
    assert_eq!(answers(&db, &token).await?, [INVALID; 2]);
    test_db.close().await
}

#[tokio::test]
async fn every_other_link_is_refused_in_the_same_words() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let token = made(&world.a.invite_token)?;
    assert_eq!(answers(&db, &link(1)).await?, [INVALID; 2], "made up");
    for sql in [
        "UPDATE invites SET expires_at = now() WHERE created_by = $1",
        "UPDATE invites SET accepted_at = now(), expires_at = now() + interval '1 day'
          WHERE created_by = $1",
        "DELETE FROM invites WHERE created_by = $1",
    ] {
        run(test_db.pool(), sql, &world.a.admin).await?;
        assert_eq!(answers(&db, &token).await?, [INVALID; 2], "{sql}");
    }
    test_db.close().await
}

/// Starts to accept workspace A's invite while somebody holds the lock of the workspace, does
/// `meanwhile`, and lets go.
async fn accept_while(
    test_db: &TestDb,
    invitee: Option<&Actor>,
    meanwhile: &'static str,
    whom: &Actor,
    world: &zettel_test_support::fixtures::World,
) -> Result<Option<ApiErrorCode>> {
    let mut lock = test_db.pool().begin().await?;
    sqlx::query("SELECT 1 FROM workspaces WHERE id = $1 FOR NO KEY UPDATE")
        .bind(world.a.id.0)
        .execute(&mut *lock)
        .await?;
    let db = handle(test_db);
    let token = made(&world.a.invite_token)?;
    let current = match invitee {
        Some(actor) => Some(session(&db, actor).await?.context("signed in")?),
        None => None,
    };
    let mut accepting = JoinSet::new();
    let ana = Newcomer::new("ana@example.org")?;
    accepting.spawn(async move {
        let invitee = current.as_ref().map_or(ana.invitee(), Invitee::Current);
        anyhow::Ok(code(db.accept_invite(&token, invitee).await))
    });
    until_waiting(test_db, 1).await?;
    run(test_db.pool(), meanwhile, whom).await?;
    lock.commit().await?;
    accepting.join_next().await.context("no task")??
}

#[tokio::test]
async fn an_invite_ends_with_its_creator_also_while_somebody_accepts_it() -> Result<()> {
    let (test_db, world, _) = world().await?;
    let before = count(&test_db, PEOPLE).await?;
    let refused = accept_while(&test_db, None, DISABLE, &world.a.admin, &world).await?;
    assert_eq!(refused, INVALID);
    assert_eq!(count(&test_db, PEOPLE).await?, before);
    test_db.close().await
}

#[tokio::test]
async fn somebody_whose_session_ends_while_they_wait_does_not_join() -> Result<()> {
    let (test_db, world, _) = world().await?;
    let outsider = &world.outsider;
    let signed_out = Some(ApiErrorCode::Unauthenticated);
    for ended in [DISABLE, "DELETE FROM sessions WHERE user_id = $1"] {
        let refused = accept_while(&test_db, Some(outsider), ended, outsider, &world).await?;
        assert_eq!(refused, signed_out, "{ended}");
        // For the second round.
        run(test_db.pool(), ENABLE, outsider).await?;
    }
    test_db.close().await
}

/// The creator is found to be enabled, and then the acceptance waits for somebody who signs up with the
/// same address. Disabling the creator meanwhile has to wait for its end.
#[tokio::test]
async fn a_creator_stays_enabled_until_the_acceptance_is_over() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let mut same_address = test_db.pool().begin().await?;
    sqlx::query(
        "INSERT INTO users (id, email, display_name) VALUES (uuidv7(), 'ana@example.org', 'Ana')",
    )
    .execute(&mut *same_address)
    .await?;
    let token = made(&world.a.invite_token)?;
    let mut accepting = JoinSet::new();
    let ana = Newcomer::new("ana@example.org")?;
    accepting.spawn(async move { anyhow::Ok(db.accept_invite(&token, ana.invitee()).await?) });
    until_waiting(&test_db, 1).await?;
    let mut disabling = JoinSet::new();
    let (pool, admin) = (test_db.pool().clone(), world.a.admin.clone());
    disabling.spawn(async move { run(&pool, DISABLE, &admin).await });
    until_waiting(&test_db, 2).await?;
    same_address.rollback().await?;
    accepting.join_next().await.context("no task")???;
    disabling.join_next().await.context("no task")???;
    test_db.close().await
}

/// Like two servers with one database: with one handle they would queue before they reach Postgres.
#[tokio::test]
async fn one_link_lets_one_person_in() -> Result<()> {
    let (test_db, world, one) = world().await?;
    let two = handle(&test_db);
    let owner = scope(&one, &world.a.owner, world.a.id).await?;
    let mut people = count(&test_db, "SELECT count(*) FROM memberships").await?;
    for n in 1..=20 {
        invite(&one, &owner, InviteRole::Guest, n).await?;
        let [ana, bob] = ["ana", "bob"].map(|name| {
            let secret =
                SessionSecret::from_bytes(&[n, name.as_bytes()[0]].repeat(16).try_into().unwrap());
            let newcomer = Newcomer::new(&format!("{name}{n}@example.org")).unwrap();
            Newcomer {
                session: SecretHash::of(&secret),
                ..newcomer
            }
        });
        let token = link(n);
        let (a, b) = tokio::join!(
            one.accept_invite(&token, ana.invitee()),
            two.accept_invite(&token, bob.invitee()),
        );
        assert!(a.is_ok() ^ b.is_ok(), "round {n}");
        assert_eq!(code(a).or(code(b)), INVALID, "round {n}");
        people += 1;
        assert_eq!(
            count(&test_db, "SELECT count(*) FROM memberships").await?,
            people
        );
    }
    test_db.close().await
}
