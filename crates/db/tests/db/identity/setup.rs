//! Claiming the server.

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{
    AccessLevel, ApiErrorCode, DisplayName, EmailAddress, InstanceRole, NewPassword, PasswordInput,
    SessionKind, SetupToken, WorkspaceName, WorkspaceRole,
};
use zettel_db::{
    ClientInfo, Committed, Db, DbError, NewAccount, NewSession, PasswordHash, Readers, SecretHash,
    SessionPrincipal, SessionSecret, SetupState, WorkspaceSignal,
};
use zettel_test_support::{Stored, TestDb};

use super::still_waits;
use crate::support::{handle, refused_as};

const STORED: &str = "SELECT encode(setup_token_sha256, 'hex') FROM instance_settings";

fn token(byte: u8) -> SecretHash<SetupToken> {
    SecretHash::of(&SetupToken::from_bytes(&[byte; 32]))
}

/// Somebody who claims the server.
struct Claim {
    email: EmailAddress,
    name: DisplayName,
    password: PasswordHash,
    session: SecretHash<SessionSecret>,
}

impl Claim {
    fn by(name: &str) -> Result<Self> {
        let byte = name.bytes().next().context("no name")?;
        Ok(Self {
            email: format!("{name}@example.org").try_into()?,
            name: name.to_owned().try_into()?,
            password: PasswordHash::of(&NewPassword::try_from("correct horse".to_owned())?),
            session: SecretHash::of(&SessionSecret::from_bytes(&[byte; 32])),
        })
    }

    async fn send(
        &self,
        db: &Db,
        token: &SecretHash<SetupToken>,
    ) -> Result<zettel_api::Me, DbError> {
        let account = NewAccount {
            email: &self.email,
            display_name: &self.name,
            password_hash: &self.password,
        };
        let session = NewSession {
            token: &self.session,
            ip: None,
            user_agent: None,
            kind: SessionKind::Browser,
        };
        let workspace = WorkspaceName::try_from("Smith Family".to_owned());
        let workspace = workspace.map_err(|error| DbError::Internal(error.into()))?;
        db.claim_instance(token, account, &workspace, session, None)
            .await
    }
}

async fn signed_in(db: &Db, claim: &Claim) -> Result<SessionPrincipal> {
    let client = ClientInfo::default();
    let session = db.principal_by_session(&claim.session, client).await?;
    session.context("signed in")
}

/// How many accounts, workspaces and sessions there are, and lines in either log.
async fn count(db: &TestDb) -> Result<String> {
    let sql =
        "SELECT concat_ws(' ', (SELECT count(*) FROM users), (SELECT count(*) FROM workspaces),
                      (SELECT count(*) FROM sessions), (SELECT count(*) FROM instance_audit_log),
                      (SELECT count(*) FROM audit_log))";
    db.texts(sql, &[]).await?.remove(0).context("no counts")
}

#[tokio::test]
async fn a_new_setup_token_replaces_the_old_one_until_somebody_claims_the_server() -> Result<()> {
    let test_db = TestDb::new().await?;
    let db = handle(&test_db);
    for byte in [1, 2] {
        assert_eq!(
            db.replace_setup_token(&token(byte)).await?,
            SetupState::Unclaimed
        );
    }
    let old = db.check_setup_link(&token(1)).await;
    assert_eq!(refused_as(old), Some(ApiErrorCode::LinkInvalid));
    db.check_setup_link(&token(2)).await?;

    let claim = "UPDATE instance_settings SET claimed_at = now(), setup_token_sha256 = NULL";
    test_db.run(claim, &[]).await?;
    assert_eq!(
        db.replace_setup_token(&token(3)).await?,
        SetupState::Claimed
    );
    assert_eq!(test_db.texts(STORED, &[]).await?, [None]);
    test_db.close().await
}

/// As for signing in: the account is read before the `COMMIT`, or the server would be claimed and say that it
/// cannot answer.
#[tokio::test]
async fn claiming_is_answered_when_the_database_is_lost_with_the_commit() -> Result<()> {
    let test_db = TestDb::new().await?;
    let db = handle(&test_db);
    db.replace_setup_token(&token(1)).await?;
    let ana = Claim::by("ana")?;
    test_db.lose_after(Stored::Session).await?;
    let me = ana.send(&db, &token(1)).await?;
    assert!(test_db.is_lost().await?, "nothing was stored");
    assert_eq!(me.workspaces.len(), 1);

    test_db.find_again().await?;
    assert_eq!(db.me(&signed_in(&db, &ana).await?).await?, me);
    test_db.close().await
}

#[tokio::test]
async fn claiming_makes_an_admin_with_a_workspace_who_is_signed_in() -> Result<()> {
    let test_db = TestDb::new().await?;
    let db = handle(&test_db);
    db.replace_setup_token(&token(1)).await?;
    let mut signals = db.signals();
    let ana = Claim::by("ana")?;
    let me = ana.send(&db, &token(1)).await?;

    assert_eq!((&me.email, &me.display_name), (&ana.email, &ana.name));
    assert_eq!(me.instance_role, InstanceRole::Admin);
    let [workspace] = &me.workspaces[..] else {
        anyhow::bail!("not one workspace: {me:?}");
    };
    assert_eq!(workspace.name.as_str(), "Smith Family");
    assert_eq!(workspace.slug.as_str(), "smith-family");
    assert_eq!(workspace.role, WorkspaceRole::Owner);

    assert_eq!(db.me(&signed_in(&db, &ana).await?).await?, me);
    let (user, hash) = db.password_hash(&ana.email).await?.context("an account")?;
    assert_eq!(user, me.user_id);
    let typed = PasswordInput::try_from("correct horse".to_owned())?;
    assert!(hash.verify(&typed).is_some());

    let log = "SELECT action || ' ' || (actor_id = $1::uuid) FROM instance_audit_log ORDER BY id";
    let log = test_db.texts(log, &[&me.user_id.0.to_string()]).await?;
    let lines = ["instance_claimed true", "workspace_created true"];
    assert_eq!(log, lines.map(|line| Some(line.to_owned())));
    let joined = Committed::Workspace {
        id: workspace.id,
        signals: vec![
            WorkspaceSignal::MembersChanged,
            WorkspaceSignal::AccessChanged(Readers::People(vec![me.user_id])),
        ],
    };
    assert_eq!(*signals.try_recv()?, joined);
    let owner = db
        .enter(&signed_in(&db, &ana).await?.into(), workspace.id)
        .await?;
    let spaces = db.spaces(&owner).await?;
    let names: Vec<_> = spaces
        .iter()
        .map(|space| (space.name.as_str(), space.level))
        .collect();
    let full = AccessLevel::Full;
    assert_eq!(names, [("General", full), ("Private", full)]);
    assert_eq!(test_db.texts(STORED, &[]).await?, [None]);
    assert_eq!(db.setup_state().await?, SetupState::Claimed);

    // Whatever the token: that somebody was first is no secret.
    for byte in [1, 9] {
        let late = Claim::by("ben")?.send(&db, &token(byte)).await;
        assert_eq!(refused_as(late), Some(ApiErrorCode::Conflict));
        let late = db.check_setup_link(&token(byte)).await;
        assert_eq!(refused_as(late), Some(ApiErrorCode::Conflict));
    }
    assert_eq!(count(&test_db).await?, "1 1 1 2 1");
    test_db.close().await
}

#[tokio::test]
async fn a_wrong_token_claims_nothing() -> Result<()> {
    let test_db = TestDb::new().await?;
    let db = handle(&test_db);
    // Before the server has made a token, no token is right either.
    for made in [false, true] {
        if made {
            db.replace_setup_token(&token(1)).await?;
        }
        let wrong = Claim::by("eve")?.send(&db, &token(2)).await;
        assert_eq!(refused_as(wrong), Some(ApiErrorCode::LinkInvalid));
    }
    assert_eq!(count(&test_db).await?, "0 0 0 0 0");
    Claim::by("ana")?.send(&db, &token(1)).await?;
    test_db.close().await
}

#[tokio::test]
async fn two_claims_at_once_make_one_admin() -> Result<()> {
    let test_db = TestDb::new().await?;
    let db = handle(&test_db);
    db.replace_setup_token(&token(1)).await?;
    // Both have to wait, so both have begun before one of them is first.
    let mut holding = test_db.pool().begin().await?;
    sqlx::query("SELECT 1 FROM instance_settings FOR UPDATE")
        .execute(&mut *holding)
        .await?;
    let mut both = JoinSet::new();
    for name in ["ana", "ben"] {
        let (db, claim) = (db.clone(), Claim::by(name)?);
        both.spawn(async move { claim.send(&db, &token(1)).await });
    }
    still_waits(&test_db, &mut both, 2).await?;
    holding.rollback().await?;

    let mut refused = Vec::new();
    while let Some(done) = both.join_next().await {
        refused.extend(refused_as(done?));
    }
    assert_eq!(refused, [ApiErrorCode::Conflict]);
    assert_eq!(count(&test_db).await?, "1 1 1 2 1");
    test_db.close().await
}
