//! What `zettel` does for whoever runs it, at a shell of the machine it is on.

use anyhow::{Result, ensure};
use zettel_api::{
    ApiErrorCode, InstanceRole, LoginRequest, Me, PasswordResetDone, ResetAccount, ResetPassword,
    ResetToken, SessionKind,
};
use zettel_e2e::{Person, Settings, refused, typed};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, ISSUER, PASSWORD};

/// Where the provider is now. Nobody asks it anything.
const NEW_ISSUER: &str = "https://auth.example.org/";

fn with_provider(settings: Settings) -> Settings {
    settings
        .set("ZETTEL_PUBLIC_URL", "https://notes.example.org")
        .set("ZETTEL_OIDC_ISSUER", NEW_ISSUER)
        .set("ZETTEL_OIDC_CLIENT_ID", "zettel")
        .set("ZETTEL_OIDC_CLIENT_SECRET", "hunter2")
}

/// By a server for another database, for example. Somebody still gets the link, and is told what is wrong.
#[tokio::test]
async fn a_server_whose_address_is_taken_says_so() -> Result<()> {
    let db = TestDb::new().await?;
    let settings = Settings::new(&db.url())?;
    let server = settings.start().await?;
    let other = TestDb::new().await?;
    let second = settings.clone().set("DATABASE_URL", other.url());
    let second = second.run(&[]).await?;
    ensure!(second.code == 1, "{second:?}");
    let said = &second.err;
    let address = settings.address();
    assert!(said.contains(&format!("binding {address}")), "{said}");
    assert!(said.contains("/setup#"), "{said}");
    server.stop().await?;
    other.close().await?;
    db.close().await
}

/// Otherwise a stricter setting would only count once old sessions expire.
#[tokio::test]
async fn at_startup_sessions_end_that_the_settings_no_longer_allow() -> Result<()> {
    let db = TestDb::new().await?;
    let root = Actor::create(db.pool(), "Root", InstanceRole::Admin).await?;
    Actor::create(db.pool(), "Ana", InstanceRole::User).await?;
    let settings = Settings::new(&db.url())?;
    let left = "SELECT user_id::text FROM sessions";
    settings.start().await?.stop().await?;
    assert_eq!(db.texts(left, &[]).await?.len(), 2);

    let strict = with_provider(settings).set("ZETTEL_PASSWORD_SIGN_IN", "admins");
    let server = strict.start().await?;
    let root = Some(root.id.0.to_string());
    assert_eq!(db.texts(left, &[]).await?, [root]);
    let said = server.log();
    assert!(
        said.contains("cannot sign in") && said.contains("accounts=1"),
        "{said}"
    );
    assert!(!said.contains("ana@"), "{said}");
    server.stop().await?;
    db.close().await
}

#[tokio::test]
async fn whoever_is_locked_out_gets_a_link_from_the_command_line() -> Result<()> {
    let db = TestDb::new().await?;
    let ana = Actor::create(db.pool(), "Ana", InstanceRole::Admin).await?;
    let settings = Settings::new(&db.url())?;
    // While the server is running, as it usually is.
    let server = settings.start().await?;
    let made = settings.run(&["reset-link", "Ana@example.org"]).await?;
    ensure!(made.code == 0, "{made:?}");
    assert!(!made.err.contains("Set up"), "{made:?}");
    let before = format!("{}/reset#", server.url());
    let token = made.out.trim_end().strip_prefix(&before);
    let token: ResetToken = typed(token.unwrap())?;

    let old = Person::signed_in(server.url(), &ana)?;
    let browser = Person::stranger(server.url())?;
    let new = "a better horse battery";
    let reset = ResetPassword {
        token,
        password: typed(new)?,
    };
    let done = browser.call("reset_password", &[]).body(&reset);
    let done: PasswordResetDone = done.get().await?;
    assert_eq!(done.account, ResetAccount::Enabled);
    let again = browser.call("reset_password", &[]).body(&reset);
    let again = refused(again.get::<PasswordResetDone>().await)?;
    assert_eq!(again, ApiErrorCode::LinkInvalid);
    let sessions = old.call("list_sessions", &[]);
    let sessions = refused(sessions.get::<Vec<zettel_api::SessionInfo>>().await)?;
    assert_eq!(sessions, ApiErrorCode::Unauthenticated);
    let login = |password: &str| {
        anyhow::Ok(LoginRequest {
            email: typed(&ana.email)?,
            password: typed(password)?,
            kind: SessionKind::Browser,
        })
    };
    let wrong = browser.call("start_session", &[]).body(&login(PASSWORD)?);
    let wrong = refused(wrong.get::<Me>().await)?;
    assert_eq!(wrong, ApiErrorCode::InvalidCredentials);
    let right = browser.call("start_session", &[]).body(&login(new)?);
    right.get::<Me>().await?;

    for (arguments, why) in [
        (&["reset-link", "ben@example.org"][..], "no such account"),
        (&["reset-link", "ben"], "email address"),
        (&["reset-link"], "zettel reset-link <email>"),
        (&["reset-link", "a@b.c", "x"], "zettel reset-link <email>"),
        (&["--halp"], "zettel reset-link <email>"),
    ] {
        let failed = settings.run(arguments).await?;
        let said = failed.failed(1);
        assert!(said.contains(why), "{arguments:?}: {said}");
    }
    server.stop().await?;
    db.close().await
}

/// What it is asked for is no mistake, and needs no setting.
#[tokio::test]
async fn the_program_says_what_it_can_do_and_which_version_it_is() -> Result<()> {
    let settings = Settings::new("")?;
    for option in ["--help", "-h"] {
        let ran = settings.run(&[option]).await?;
        assert!(ran.printed().starts_with("usage: zettel,"), "{ran:?}");
    }
    let ran = settings.run(&["--version"]).await?;
    assert!(ran.printed().starts_with("zettel "), "{ran:?}");
    Ok(())
}

/// An older server may be running, which would find its tables changed.
#[tokio::test]
async fn a_command_that_changes_accounts_leaves_an_older_database_alone() -> Result<()> {
    let first = zettel_test_support::MIGRATOR.iter().next();
    let first = first.map(|migration| migration.version);
    let db = TestDb::left_at(first).await?;
    let settings = with_provider(Settings::new(&db.url())?);
    let reference = include_str!("../../../../docs/configuration.md");
    for arguments in [
        &["reset-link", "ana@example.org"][..],
        &["sso-move-issuer", ISSUER, NEW_ISSUER],
    ] {
        let ran = settings.run(arguments).await?;
        let said = ran.failed(1).lines().find(|it| it.starts_with("Error: "));
        assert!(said.is_some_and(|said| reference.contains(said)), "{ran:?}");
    }
    let applied = "SELECT version::text FROM _sqlx_migrations";
    let applied = db.texts(applied, &[]).await?;
    assert_eq!(applied, [first.map(|version| version.to_string())]);
    db.close().await
}

#[tokio::test]
async fn people_stay_connected_when_the_provider_gets_a_new_address() -> Result<()> {
    let db = TestDb::new().await?;
    let ana = Actor::create(db.pool(), "Ana", InstanceRole::User).await?;
    ana.connect(db.pool(), ISSUER, None).await?;
    let connected = async || db.texts("SELECT issuer FROM identities", &[]).await;
    let nowhere = Settings::new(&db.url())?;
    let settings = with_provider(nowhere.clone());

    // To an address that the next start would take for another provider.
    let without_slash = NEW_ISSUER.trim_end_matches('/');
    for (settings, to) in [(&settings, without_slash), (&nowhere, NEW_ISSUER)] {
        let refused = settings.run(&["sso-move-issuer", ISSUER, to]).await?;
        let said = refused.failed(1);
        assert!(said.contains("is not ZETTEL_OIDC_ISSUER"), "{said}");
        assert_eq!(connected().await?, [Some(ISSUER.to_owned())]);
    }
    let from = ISSUER.trim_end_matches('/');
    let wrong = settings.run(&["sso-move-issuer", from, NEW_ISSUER]).await?;
    assert!(wrong.failed(1).contains("nobody is connected"), "{wrong:?}");

    let moved = settings
        .run(&["sso-move-issuer", ISSUER, NEW_ISSUER])
        .await?;
    ensure!(moved.code == 0, "{moved:?}");
    assert_eq!(moved.out, format!("Accounts moved to {NEW_ISSUER}: 1\n"));
    assert_eq!(connected().await?, [Some(NEW_ISSUER.to_owned())]);
    db.close().await
}
