//! What a synchronisation of authentik does to people.

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::{ScimHeldAccount, ScimWaitingFor, WorkspaceRole};
use zettel_oidc_mock::Persona;

use super::super::join::roles;
use super::super::rig::{Browser, landed, sign_in};
use super::{HELD, Listed};
use crate::support::{Answer, whole_rows};

const FAMILY: (&str, WorkspaceRole) = ("family", WorkspaceRole::Member);

/// Somebody signs in at a new browser, whom the provider knows.
async fn signs_in(it: &Listed, who: &Persona) -> Result<Browser> {
    let mut browser = Browser::default();
    let answer = it.rig.go(&mut browser, sign_in("/"), who).await?;
    assert_eq!(landed(&answer)?, "/");
    Ok(browser)
}

async fn has(it: &Listed, browser: &mut Browser) -> Result<Option<Vec<String>>> {
    let me = it.rig.me(browser).await?;
    Ok(me.map(|me| {
        roles(&me)
            .iter()
            .map(|(slug, _)| (*slug).to_owned())
            .collect()
    }))
}

/// Nobody does anything in Zettel. She has her account and her workspace before she comes, loses the workspace with the
/// group, and everything with her account at the provider. The other one notices nothing of it.
#[tokio::test]
async fn people_come_change_and_go_as_the_provider_says() -> Result<()> {
    let mut it = Listed::new().await?;
    let cleo = it.at_provider("cleo", &["family"]);
    let dan = it.at_provider("dan", &["family"]);
    it.sync_and_follow().await?;
    let members = "SELECT u.display_name FROM memberships m JOIN users u ON u.id = m.user_id
                    WHERE u.display_name LIKE '% Example'";
    assert_eq!(it.rig.count(members).await?, 2, "nobody has signed in yet");
    let (mut hers, mut his) = (signs_in(&it, &cleo).await?, signs_in(&it, &dan).await?);
    let me = it.rig.me(&mut hers).await?.context("signed in")?;
    assert_eq!(roles(&me), [FAMILY]);

    it.at_provider("cleo", &["others"]);
    it.sync_and_follow().await?;
    assert_eq!(has(&it, &mut hers).await?, Some(vec![]));
    assert_eq!(has(&it, &mut his).await?, Some(vec!["family".to_owned()]));
    let cleo = it.at_provider("cleo", &["family"]);
    it.sync_and_follow().await?;
    assert_eq!(has(&it, &mut hers).await?, Some(vec!["family".to_owned()]));

    it.rig.provider.deactivate(&cleo);
    it.sync().await?;
    assert_eq!(has(&it, &mut hers).await?, None, "with the request itself");
    assert_eq!(has(&it, &mut his).await?, Some(vec!["family".to_owned()]));
    it.rig.provider.reactivate(&cleo);
    it.sync_and_follow().await?;
    let mut back = signs_in(&it, &cleo).await?;
    assert_eq!(has(&it, &mut back).await?, Some(vec!["family".to_owned()]));

    // Her account there is deleted.
    let (rig, secret) = (&it.rig, &it.secret);
    let mut send = async |request| super::send(rig, secret, request).await;
    it.list.delete_person(&cleo, &mut send).await?;
    assert_eq!(has(&it, &mut back).await?, None);
    assert_eq!(it.rig.count(members).await?, 2, "nothing is deleted here");
    it.close().await
}

/// It is what a provider sends every few hours.
#[tokio::test]
async fn a_second_synchronisation_changes_nothing() -> Result<()> {
    let mut it = Listed::new().await?;
    it.at_provider("cleo", &["family", "others"]);
    it.at_provider("dan", &["others"]);
    it.sync_and_follow().await?;
    let without = |rows: std::collections::BTreeSet<String>| {
        // When the secret was used last is written down, and when each of them was last sent.
        let rows = rows
            .into_iter()
            .filter(|row| !row.starts_with("scim_access"));
        let rows = rows.map(|row| {
            let Some((table, values)) = row.split_once(' ') else {
                return row;
            };
            let Ok(mut values) = serde_json::from_str::<Value>(values) else {
                return row;
            };
            for when in ["sent_at", "checked_at"] {
                if let Some(values) = values.as_object_mut() {
                    values.remove(when);
                }
            }
            format!("{table} {values}")
        });
        rows.collect::<Vec<_>>()
    };
    let before = without(whole_rows(&it.rig.db).await?);
    it.sync_and_follow().await?;
    assert_eq!(without(whole_rows(&it.rig.db).await?), before);
    // The provider was set up anew, and has forgotten which ids it was given.
    it.list = zettel_oidc_mock::Listing::new();
    it.sync_and_follow().await?;
    assert_eq!(without(whole_rows(&it.rig.db).await?), before);
    it.close().await
}

/// Ana has an account here with a password, and the address that somebody has at the provider. The list does not get her
/// account, and admins see why there is none.
#[tokio::test]
async fn an_address_connects_nobody() -> Result<()> {
    let mut it = Listed::new().await?;
    let mut ana = it.at_provider("ana", &["family"]);
    ana.email = "ana@example.org".to_owned();
    it.rig.provider.welcome(ana.clone());
    it.sync_and_follow().await?;
    assert_eq!(it.rig.count("SELECT subject FROM identities").await?, 0);
    let access = it.access().await?;
    assert_eq!((access.people, access.groups, access.known), (1, 1, 0));
    let waiting = access.waiting.first().context("nobody waits")?;
    assert_eq!(waiting.why, ScimWaitingFor::Connection);
    it.rig.provider.deactivate(&ana);
    it.sync().await?;
    let mut browser = Browser::of(&it.rig.ana);
    assert!(
        it.rig.me(&mut browser).await?.is_some(),
        "it is not hers there"
    );
    it.close().await
}

/// A wrong filter at the provider: nobody is active any more. Most keep what they have, until an admin has seen it.
#[tokio::test]
async fn a_large_sweep_waits_for_an_admin() -> Result<()> {
    let answer = sweep().await?;
    assert_eq!(answer.status.as_u16(), 204);
    Ok(())
}

/// The whole of that. What the admin gets for the yes.
pub(in crate::sso) async fn sweep() -> Result<Answer> {
    let mut it = Listed::new().await?;
    let names = ["ben", "cleo", "dan", "eve", "finn"];
    let people = names.map(|name| it.at_provider(name, &["family"]));
    it.sync_and_follow().await?;
    let used = "UPDATE identities SET last_used_at = now()";
    it.rig.db.run(used, &[]).await?;
    for who in &people {
        it.rig.provider.deactivate(who);
    }
    it.sync().await?;
    let suspended = "SELECT id::text FROM users WHERE disabled_by_provider";
    assert_eq!(it.rig.count(suspended).await?, 3);
    let access = it.access().await?;
    assert_eq!(access.held_count, 2);
    let account = access.held.first().context("nobody")?.account;
    assert_eq!(account, ScimHeldAccount::IsSuspended);
    let yes = json!({ "decision": "apply", "seen": "something else" });
    let answer = it.root.post(&it.rig.app, HELD, yes).await?;
    assert_eq!(answer.status.as_u16(), 409);
    assert_eq!(it.rig.count(suspended).await?, 3);
    let yes = json!({ "decision": "apply", "seen": access.held_seen });
    let answer = it.root.post(&it.rig.app, HELD, yes).await?;
    assert_eq!(it.rig.count(suspended).await?, 5);
    it.close().await?;
    Ok(answer)
}
