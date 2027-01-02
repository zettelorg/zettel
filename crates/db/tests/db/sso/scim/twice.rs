//! Somebody has an account here with another address than at the provider. The list must not lock them out of it.

use anyhow::{Context as _, Result, bail};
use zettel_api::{ConnectionId, ScimWaitingFor, SsoFailure, UserId};
use zettel_db::sso::{
    ConfirmedBy, HeldConnection, NewPurpose, PendingSecret, SsoOutcome, SsoPurpose,
};
use zettel_db::{DbError, SecretHash, SessionPrincipal};
use zettel_test_support::fixtures::{Actor, ISSUER};

use super::Listed;
use crate::sso::support::{Claims, state, why};
use crate::support::session;

const RULES: &str = "cooks=a:member:follow cooks=b:member:follow";

fn cookie(n: u8) -> SecretHash<PendingSecret> {
    SecretHash::of(&PendingSecret::from_bytes(&[n; 32]))
}

impl Listed {
    /// `actor` is signed in, and proves at the provider that they are the person called `name` there.
    async fn asks(&self, actor: &Actor, name: &str) -> Result<(SessionPrincipal, SsoOutcome)> {
        let principal = session(&self.db, actor).await?.context("a session")?;
        let claims = Claims::of(name)?;
        let now = std::time::SystemTime::now();
        self.db
            .begin_sso(&state(7), ISSUER, NewPurpose::Link(&principal))
            .await?;
        let attempt = self.db.take_sso_attempt(&state(7), ISSUER).await?;
        let SsoPurpose::Link(connecting) = attempt.context("no attempt")?.purpose else {
            bail!("not what was asked for")
        };
        let (cookie, person) = (cookie(7), claims.person());
        let held = self.db.hold_connection(&cookie, &connecting, &person, now);
        Ok((principal, held.await?))
    }

    async fn question(&self) -> Result<HeldConnection> {
        let question = self.db.pending_connection(&cookie(7), ISSUER).await?;
        question.context("nothing is asked")
    }

    async fn yes(&self, principal: &SessionPrincipal, id: ConnectionId) -> Result<(), DbError> {
        let by = ConfirmedBy::Session(principal);
        self.db.confirm_connection(&cookie(7), ISSUER, id, by).await
    }

    async fn account_called(&self, name: &str) -> Result<UserId> {
        let sql = "SELECT id::text FROM users WHERE display_name = $1";
        let id = self.test.texts(sql, &[name]).await?.pop().flatten();
        Ok(UserId(id.context("nobody is called that")?.parse()?))
    }
}

/// The list has made a second account for her, which nobody has ever used. She is signed in to her own, and proves who she
/// is at the provider. Her own account gets the connection and all that the groups give; the other one is disabled, and
/// leaves everything that it was in.
#[tokio::test]
async fn an_account_that_nobody_used_gives_the_connection_up() -> Result<()> {
    let server = Listed::new(RULES).await?;
    let cleo = server.add("Cleo").await?;
    server.group("cooks", &[&cleo]).await?;
    server.follow().await?;
    let unused = server.account_called("Cleo").await?;
    // Somebody has put it into a group by hand, and changed its role.
    let by_hand = "UPDATE memberships SET role = 'admin' WHERE user_id = $1::text::uuid";
    server.test.run(by_hand, &[&unused.0.to_string()]).await?;

    let own = server.world.a.member.clone();
    let (principal, asked) = server.asks(&own, "Cleo").await?;
    assert_eq!(why(asked), None);
    let question = server.question().await?;
    assert!(question.replaces_unused);
    server.yes(&principal, question.id).await?;
    let connected = "SELECT user_id::text FROM identities";
    let connected = server.test.texts(connected, &[]).await?;
    assert_eq!(connected, [Some(own.id.0.to_string())]);
    server.follow().await?;
    server.db.empty_given_up().await?;
    let of = "SELECT w.slug FROM memberships m JOIN workspaces w ON w.id = m.workspace_id
               WHERE m.user_id = $1::text::uuid ORDER BY 1";
    let mine = server.test.texts(of, &[&own.id.0.to_string()]).await?;
    assert_eq!(mine, [Some("a".to_owned()), Some("b".to_owned())]);
    assert!(
        server
            .test
            .texts(of, &[&unused.0.to_string()])
            .await?
            .is_empty()
    );
    let left = "SELECT 'x' FROM sso_given_up";
    assert!(server.test.texts(left, &[]).await?.is_empty());

    let log = "SELECT action FROM instance_audit_log WHERE action IN ('sso_account_given_up', 'sso_connected')
                UNION ALL SELECT action FROM audit_log WHERE action = 'member_given_up' ORDER BY 1";
    let log: Vec<_> = server
        .test
        .texts(log, &[])
        .await?
        .into_iter()
        .flatten()
        .collect();
    assert_eq!(
        log,
        [
            "member_given_up",
            "member_given_up",
            "sso_account_given_up",
            "sso_connected"
        ]
    );
    // The list goes on with her own account.
    server.change(&cleo, &super::is_active(false)).await?;
    assert!(session(&server.db, &own).await?.is_none());
    server.test.close().await
}

/// An account that is somebody's is never taken: one that was signed in to, that has a password, that an admin made an
/// admin or has disabled, or that a person made by signing in.
#[tokio::test]
async fn an_account_of_somebody_gives_nothing_up() -> Result<()> {
    for theirs in [
        "UPDATE identities SET last_used_at = now()",
        "UPDATE identities SET made_by_list = FALSE",
        "UPDATE users SET password_hash = 'x' WHERE display_name = 'Cleo'",
        "UPDATE users SET instance_role = 'admin' WHERE display_name = 'Cleo'",
        "UPDATE users SET disabled_at = now() WHERE display_name = 'Cleo'",
        "INSERT INTO sessions (id, token_sha256, user_id, expires_at)
         SELECT gen_random_uuid(), sha256('x'), id, now() + interval '1 day' FROM users WHERE display_name = 'Cleo'",
    ] {
        let server = Listed::new("").await?;
        server.add("Cleo").await?;
        let own = server.world.a.member.clone();
        // It becomes somebody's while she reads the question.
        let (principal, asked) = server.asks(&own, "Cleo").await?;
        assert_eq!(why(asked), None);
        let question = server.question().await?;
        server.test.run(theirs, &[]).await?;
        let refused = server.yes(&principal, question.id).await;
        let code = crate::support::refused_as(refused);
        assert_eq!(code, Some(zettel_api::ApiErrorCode::Conflict), "{theirs}");
        let (_, asked) = server.asks(&own, "Cleo").await?;
        assert_eq!(why(asked), Some(SsoFailure::AlreadyLinked), "{theirs}");
        assert_eq!(server.accounts().await?.len(), 1);
        server.test.close().await?;
    }
    Ok(())
}

/// It is the only owner of a workspace, by hand. It stays there until somebody else is one.
#[tokio::test]
async fn the_only_owner_leaves_last() -> Result<()> {
    let server = Listed::new(RULES).await?;
    let cleo = server.add("Cleo").await?;
    server.group("cooks", &[&cleo]).await?;
    server.follow().await?;
    let owner = "UPDATE memberships m SET role = CASE WHEN u.display_name = 'Cleo' THEN 'owner' ELSE 'member' END
                   FROM users u, workspaces w WHERE u.id = m.user_id AND w.id = m.workspace_id AND w.slug = 'a'
                    AND (m.role = 'owner' OR u.display_name = 'Cleo')";
    server.test.run(owner, &[]).await?;
    let own = server.world.a.member.clone();
    let (principal, _) = server.asks(&own, "Cleo").await?;
    server.yes(&principal, server.question().await?.id).await?;
    server.db.empty_given_up().await?;
    let places = "SELECT w.slug FROM memberships m JOIN workspaces w ON w.id = m.workspace_id
                    JOIN users u ON u.id = m.user_id WHERE u.display_name = 'Cleo'";
    assert_eq!(
        server.test.texts(places, &[]).await?,
        [Some("a".to_owned())]
    );
    let other = "UPDATE memberships SET role = 'owner' WHERE user_id = $1::text::uuid";
    server.test.run(other, &[&own.id.0.to_string()]).await?;
    server.db.empty_given_up().await?;
    assert!(server.test.texts(places, &[]).await?.is_empty());
    server.test.close().await
}

/// Her addresses differ. She has disconnected her account on purpose, or has used a reset link, and the list goes on
/// sending her: she gets no second account, admins see why, and her own is connected again as soon as she says so.
#[tokio::test]
async fn whoever_disconnected_gets_no_second_account() -> Result<()> {
    for is_reset in [false, true] {
        let server = Listed::new("").await?;
        let own = server.world.a.member.clone();
        let (principal, _) = server.asks(&own, "Cleo").await?;
        server.yes(&principal, server.question().await?.id).await?;
        server.add("Cleo").await?;
        assert_eq!(server.accounts().await?.len(), 1);
        if is_reset {
            let link = "INSERT INTO password_resets (token_sha256, user_id, expires_at)
                        VALUES (sha256(convert_to($2, 'UTF8')), $1::uuid, now() + interval '1 day')";
            let (id, token) = (own.id.0.to_string(), "ab".repeat(32));
            server.test.run(link, &[&id, &token]).await?;
            let token = SecretHash::of(&zettel_api::ResetToken::try_from(token)?);
            let new = zettel_api::NewPassword::try_from("battery staple".to_owned())?;
            let new = zettel_db::PasswordHash::of(&new);
            server.db.reset_password(&token, &new, None).await?;
        } else {
            let policy = zettel_api::PasswordSignIn::Everyone;
            server
                .db
                .disconnect_identity(&principal, ISSUER, policy)
                .await?;
        }
        server.add("Cleo").await?;
        assert!(server.accounts().await?.is_empty());
        let access = server.access().await?;
        assert_eq!(access.waiting[0].why, ScimWaitingFor::Disconnected);
        assert_eq!(access.waiting_count, 1);
        if !is_reset {
            let (principal, asked) = server.asks(&own, "Cleo").await?;
            assert_eq!(why(asked), None);
            assert!(!server.question().await?.replaces_unused);
            server.yes(&principal, server.question().await?.id).await?;
            assert_eq!(server.access().await?.waiting_count, 0);
        }
        server.test.close().await?;
    }
    Ok(())
}

/// The list knows her groups before she connects her account, and what they give is there a moment later.
#[tokio::test]
async fn whoever_connects_later_has_the_groups_of_the_list() -> Result<()> {
    let server = Listed::new("cooks=b:member:follow").await?;
    let mut change = super::said("Cleo")?;
    let own = server.world.a.member.clone();
    change.email = Some(own.email.clone().try_into()?);
    let cleo = server.db.add_scim_person(&server.caller, &change).await?;
    server.group("cooks", &[&cleo]).await?;
    let (principal, _) = server.asks(&own, "Cleo").await?;
    server.yes(&principal, server.question().await?.id).await?;
    assert_eq!(server.follow().await?, 1);
    let stands = server.stands().await?;
    assert!(
        stands.iter().any(|line| line.starts_with("b ")),
        "{stands:?}"
    );
    server.test.close().await
}

/// It has not left everything yet, because it is the only owner of a workspace. An admin enables it for somebody: it is
/// theirs from then on, and stays wherever it is, also when somebody else owns the workspace.
#[tokio::test]
async fn an_account_that_an_admin_enables_is_not_given_up() -> Result<()> {
    let server = Listed::new(RULES).await?;
    let cleo = server.add("Cleo").await?;
    server.group("cooks", &[&cleo]).await?;
    server.follow().await?;
    let unused = server.account_called("Cleo").await?;
    let owner = "UPDATE memberships SET role = 'owner' WHERE user_id = $1::text::uuid";
    server.test.run(owner, &[&unused.0.to_string()]).await?;
    let others = "UPDATE memberships SET role = 'member' WHERE user_id <> $1::text::uuid";
    server.test.run(others, &[&unused.0.to_string()]).await?;
    let own = server.world.a.member.clone();
    let (principal, _) = server.asks(&own, "Cleo").await?;
    server.yes(&principal, server.question().await?.id).await?;
    server.db.empty_given_up().await?;
    let policy = zettel_api::PasswordSignIn::Everyone;
    let enable = zettel_api::UserChange::Enable;
    server
        .db
        .change_user(&server.root, unused, enable, policy)
        .await?;
    server.test.run(owner, &[&own.id.0.to_string()]).await?;
    server.db.empty_given_up().await?;
    let places = "SELECT 'x' FROM memberships WHERE user_id = $1::text::uuid";
    let places = server.test.texts(places, &[&unused.0.to_string()]).await?;
    assert_eq!(places.len(), 2);
    let left = "SELECT 'x' FROM sso_given_up";
    assert!(server.test.texts(left, &[]).await?.is_empty());
    server.test.close().await
}

/// An admin has deleted the account, and the provider goes on sending the person: the list makes no other one for them.
#[tokio::test]
async fn whose_account_was_deleted_gets_no_new_one_by_the_list() -> Result<()> {
    let server = Listed::new("").await?;
    server.add("Cleo").await?;
    let cleo = server.account_called("Cleo").await?;
    server.db.delete_user(&server.root, cleo).await?;
    server.add("Cleo").await?;
    assert!(server.accounts().await?.is_empty());
    assert_eq!(
        server.access().await?.waiting[0].why,
        ScimWaitingFor::Disconnected
    );
    server.test.close().await
}
