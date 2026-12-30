//! Every way by which somebody at the provider gets an account, a connection or a session here, for somebody whom the
//! provider's list has as gone. They can still log in at the provider, as whoever was taken out of its scope.

use anyhow::{Context as _, Result};
use axum::http::Method;
use serde_json::{Value, json};
use zettel_api::{AppSignInPurpose, NewAccounts, PasswordSignIn};
use zettel_oidc_mock::Persona;

use super::super::app::TheApp;
use super::super::join::{TOKEN, invite};
use super::super::rig::{Browser, again, landed, link, sign_in};
use super::twice::with_password;
use super::{Listed, setup};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    SignIn,
    Again,
    Invite,
    /// With the session of the account.
    Link,
    /// With its password, where only admins sign in with one.
    PasswordLink,
    App(AppSignInPurpose),
}

const WAYS: [Way; 8] = [
    Way::SignIn,
    Way::Again,
    Way::Invite,
    Way::Link,
    Way::PasswordLink,
    Way::App(AppSignInPurpose::SignIn),
    Way::App(AppSignInPurpose::Again),
    Way::App(AppSignInPurpose::Link),
];

/// When the list says that they are gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gone {
    Never,
    Before,
    /// While they are at the provider, or read a question here. For a way without a question that is before.
    OnTheWay,
}

async fn is_gone(it: &Listed, who: &Persona) -> Result<()> {
    let gone = json!({ "externalId": who.subject, "userName": who.username, "active": false });
    let answer = it.ask(Method::POST, "/Users", Some(gone)).await?;
    assert_eq!(answer.status.as_u16(), 201);
    Ok(())
}

/// Goes all of the way, as far as it leads.
async fn goes(it: &Listed, way: Way, who: &Persona, gone: Gone) -> Result<()> {
    let rig = &it.rig;
    let purpose = match way {
        Way::SignIn => sign_in("/"),
        Way::Again => again(),
        Way::Invite => invite(TOKEN),
        Way::Link => link(),
        Way::PasswordLink => with_password(),
        Way::App(purpose) => return through_the_app(it, purpose, who, gone).await,
    };
    let mut browser = match way {
        Way::Link => Browser::of(&rig.ana),
        Way::SignIn | Way::Again | Way::Invite | Way::PasswordLink | Way::App(_) => {
            Browser::default()
        }
    };
    let back = rig.at_provider(&mut browser, purpose, who).await?;
    let has_question = matches!(way, Way::Link | Way::PasswordLink);
    if gone == Gone::OnTheWay && !has_question {
        is_gone(it, who).await?;
    }
    let answer = browser.follow(&rig.app, &back).await?;
    if landed(&answer)? == "/connect" {
        if gone == Gone::OnTheWay {
            is_gone(it, who).await?;
        }
        rig.say_yes(&mut browser).await?;
    }
    Ok(())
}

async fn through_the_app(
    it: &Listed,
    purpose: AppSignInPurpose,
    who: &Persona,
    gone: Gone,
) -> Result<()> {
    let rig = &it.rig;
    let mut app = match purpose {
        AppSignInPurpose::Link => TheApp::of(&rig.ana, purpose, 1),
        AppSignInPurpose::SignIn | AppSignInPurpose::Again => TheApp::new(purpose, 1),
    };
    let mut browser = Browser::default();
    let answer = rig.go(&mut browser, app.start(), who).await?;
    // A refusal goes to the app itself.
    if landed(&answer).ok().as_deref() != Some("/app-sign-in/question") {
        return Ok(());
    }
    let question: Value = browser
        .get(&rig.app, super::super::app::QUESTION)
        .await?
        .json()?;
    let yes = json!({ "id": question["id"], "answer": "yes" });
    let answer = browser.post(&rig.app, super::super::app::QUESTION, yes);
    let url: Value = answer.await?.json()?;
    let code = app.hears(url["url"].as_str().context("no address")?)?;
    let code = code.ok().context("no code")?;
    if gone == Gone::OnTheWay && purpose != AppSignInPurpose::Link {
        is_gone(it, who).await?;
    }
    rig.claims(&mut app, &code).await?;
    if purpose == AppSignInPurpose::Link && gone != Gone::Before {
        if gone == Gone::OnTheWay {
            is_gone(it, who).await?;
        }
        rig.say_yes(&mut app.window).await?;
    }
    Ok(())
}

#[tokio::test]
async fn no_way_leads_past_the_list() -> Result<()> {
    for way in WAYS {
        for gone in [Gone::Never, Gone::Before, Gone::OnTheWay] {
            let it = Listed::with(|config| {
                setup(config);
                if way == Way::PasswordLink {
                    config.password_sign_in = PasswordSignIn::Admins;
                }
                if let Some(sso) = &mut config.sso {
                    sso.new_accounts = NewAccounts::Anyone;
                }
            })
            .await?;
            let who = it.rig.who.clone();
            if gone == Gone::Before {
                is_gone(&it, &who).await?;
            }
            // Theirs, and that of whoever connects their account in this session.
            let sessions = "SELECT id::text FROM sessions";
            let before = it.rig.count(sessions).await?;
            goes(&it, way, &who, gone).await?;
            let connected = it.rig.count("SELECT subject FROM identities").await?;
            let more = it.rig.count(sessions).await? > before;
            let what = format!("{way:?}, gone: {gone:?}");
            // Somebody who proves again who they are has an account already, or gets none.
            let leads = gone == Gone::Never;
            assert_eq!(connected, usize::from(leads), "{what}");
            let has_session = matches!(way, Way::Link | Way::App(AppSignInPurpose::Link));
            assert_eq!(more, leads && !has_session, "{what}");
            it.close().await?;
        }
    }
    Ok(())
}
