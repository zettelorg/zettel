//! Signing in to the desktop app: the browser goes through the provider for it, and the app comes for the session.
//! What the app itself does is tested in `desktop/`; here it is whoever sends what it sends.

use anyhow::{Context as _, Result, bail, ensure};
use serde_json::json;
use zettel_api::{
    AnswerAppSignIn, ApiErrorCode, AppSignIn, AppSignInAddress, AppSignInAnswer, AppSignInCode,
    AppSignInEnd, AppSignInPurpose, AppSignInQuestion, ClaimAppSession, SsoFailure, SsoRedirect,
    StartSso,
};
use zettel_e2e::{Person, Provider, Settings, refused, typed};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::World;

use crate::sso::me;

/// What the app keeps to itself, and its SHA-256, which it shows the browser.
const VERIFIER: &str = "abababababababababababababababababababababababababababababababab";
const CHALLENGE: &str = "271a413bd339c5709fdceaec41f14f11e9fbfb5042d72d331c65f32b284cd09a";
const STATE: &str = "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd";
const PORT: u16 = 49_152;

/// Somebody at a browser signs in at the provider for the app, and gets to the question.
async fn to_question(provider: &Provider, browser: &Person, name: &str) -> Result<()> {
    let app: AppSignIn = serde_json::from_value(json!({
        "purpose": "sign_in", "challenge": CHALLENGE, "state": STATE, "port": PORT,
    }))?;
    let start = browser.call("start_sso_sign_in", &[&"oidc"]);
    let SsoRedirect { url } = start.body(&StartSso::App { app }).get().await?;
    let landed = provider.log_in(browser, &url, name).await?;
    ensure!(landed.ends_with("/app-sign-in/question"), "{landed}");
    Ok(())
}

async fn says_yes(browser: &Person) -> Result<AppSignInCode> {
    let question: AppSignInQuestion = browser.call("get_app_sign_in", &[]).get().await?;
    let yes = AnswerAppSignIn {
        id: question.id,
        answer: AppSignInAnswer::Yes,
    };
    let answer = browser.call("answer_app_sign_in", &[]).body(&yes);
    let AppSignInAddress { url } = answer.get().await?;
    let known = format!("http://127.0.0.1:{PORT}/?state={STATE}&code=");
    let code = url.strip_prefix(&known);
    typed(code.with_context(|| format!("another place: {url}"))?)
}

/// The desktop app of somebody, which is let in through this browser.
pub(super) async fn signs_in_to_the_app(
    server: String,
    (provider, name): (&Provider, &str),
    browser: &Person,
) -> Result<Person> {
    let app = Person::stranger(server)?;
    to_question(provider, browser, name).await?;
    let code = says_yes(browser).await?;
    ensure!(brings(&app, &code).await? == AppSignInEnd::SignedIn);
    Ok(app)
}

async fn brings(app: &Person, code: &AppSignInCode) -> Result<AppSignInEnd> {
    let claim = ClaimAppSession {
        purpose: AppSignInPurpose::SignIn,
        code: code.clone(),
        verifier: typed(VERIFIER)?,
    };
    let claim = app.call("claim_app_session", &[]).body(&claim);
    Ok(claim.get().await?)
}

/// The server is stopped while the person looks at the question, and killed while the code is on its way.
#[tokio::test]
async fn the_app_gets_in_through_a_browser_whatever_the_server_goes_through_meanwhile() -> Result<()>
{
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let settings = Settings::new(&db.url())?;
    let mut provider = Provider::start(&settings, &["cleo:cooks"]).await?;
    let settings = provider
        .known_to(settings)
        .set("ZETTEL_OIDC_NEW_ACCOUNTS", "anyone")
        .set("ZETTEL_OIDC_SCOPES", "openid profile email groups")
        .set("ZETTEL_OIDC_WORKSPACES", "cooks=a:member:follow");
    let expired = AppSignInEnd::Refused {
        why: SsoFailure::Expired,
    };

    let server = settings.start().await?;
    let (browser, app) = (
        Person::stranger(server.url())?,
        Person::stranger(server.url())?,
    );
    to_question(&provider, &browser, "cleo").await?;
    server.stop().await?;

    let mut server = settings.start().await?;
    let code = says_yes(&browser).await?;
    server.kill().await?;

    let server = settings.start().await?;
    assert_eq!(brings(&app, &code).await?, AppSignInEnd::SignedIn);
    let she = me(&app).await?.context("signed in")?;
    let workspaces: Vec<_> = she.workspaces.iter().map(|it| it.id).collect();
    // Her groups were read when she was at the provider, and count when she comes in.
    assert_eq!(workspaces, [world.a.id]);
    assert_eq!(
        me(&browser).await?,
        None,
        "the browser is signed in to nothing"
    );
    let thief = Person::stranger(server.url())?;
    assert_eq!(brings(&thief, &code).await?, expired);
    assert_eq!(me(&thief).await?, None);

    // Another code is on its way when she logs out at the provider. That ends the app's session, with its page
    // open, and the code as well.
    to_question(&provider, &browser, "cleo").await?;
    let code = says_yes(&browser).await?;
    let app = app.member_of(world.a.id);
    let mut open = app.listen().await?;
    provider.log_out("cleo", &settings).await?;
    open.ends_with(4401).await?;
    drop(open);
    assert_eq!(refused(app.tree().await)?, ApiErrorCode::Unauthenticated);
    let late = brings(app.person(), &code).await?;
    if late != expired {
        bail!("a code outlived its login: {late:?}");
    }
    server.stop().await?;
    db.close().await
}
